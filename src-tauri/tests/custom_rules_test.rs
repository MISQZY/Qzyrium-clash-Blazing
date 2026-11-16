use qzyrium_clash_lib::{
    core::{rule_validation::validate_rules, ActiveConfigBuilder},
    profile::CustomRuleItem,
};
use serde_json::{json, Value};

fn builder() -> ActiveConfigBuilder {
    ActiveConfigBuilder::new(27895, 29095, None, false)
}
fn rules(value: Value) -> Vec<CustomRuleItem> {
    serde_json::from_value(value).unwrap()
}
fn rendered(profile: &str, overrides: Value) -> Value {
    serde_yaml::from_str(
        &builder()
            .with_rules(rules(overrides))
            .render(profile)
            .unwrap(),
    )
    .unwrap()
}

#[test]
fn editor_rules_roundtrip_and_legacy_names_are_supported() {
    let value = json!({"id":"rule-1", "type":"IP-CIDR", "payload":"192.0.2.0/24", "proxy":"DIRECT",
        "position":"bottom", "offset":3, "sourceRule":"IP-CIDR,192.0.2.0/24,DIRECT",
        "sourceOccurrence":2, "replacementRule":"IP-CIDR,192.0.2.0/24,REJECT", "additionalParams":["no-resolve"]});
    let parsed: CustomRuleItem = serde_json::from_value(value.clone()).unwrap();
    assert!(parsed.enabled, "omitted enabled defaults to true");
    let saved = serde_json::to_value(&parsed).unwrap();
    for (key, value) in value.as_object().unwrap() {
        assert_eq!(&saved[key], value, "field {key}");
    }
    let old: CustomRuleItem = serde_json::from_value(json!({"id":"old", "ruleType":"DOMAIN", "payload":"example.com", "target":"DIRECT", "enabled":true})).unwrap();
    assert_eq!(serde_json::to_value(old).unwrap()["type"], "DOMAIN");
}

#[test]
fn prepend_append_disabled_and_additional_parameters() {
    let doc = rendered(
        "rules: [\"DOMAIN,base.example,DIRECT\", \"MATCH,DIRECT\"]",
        json!([
            {"id":"top", "type":"DOMAIN", "payload":"top.example", "proxy":"REJECT"},
            {"id":"bottom", "type":"IP-CIDR", "payload":"192.0.2.0/24", "proxy":"DIRECT", "position":"bottom", "additionalParams":["no-resolve"]},
            {"id":"disabled", "type":"DOMAIN", "payload":"disabled.example", "proxy":"REJECT", "enabled":false},
            {"id":"invalid", "type":"INVALID", "payload":"bad", "proxy":"DIRECT", "validationError":"invalid rule"}
        ]),
    );
    assert_eq!(
        doc["rules"],
        json!([
            "DOMAIN,top.example,REJECT",
            "DOMAIN,base.example,DIRECT",
            "IP-CIDR,192.0.2.0/24,DIRECT,no-resolve",
            "MATCH,DIRECT"
        ])
    );
}

#[test]
fn duplicate_occurrences_replace_and_delete_independently() {
    let profile = "rules: [\"DOMAIN,duplicate.example,DIRECT\", \"DOMAIN,duplicate.example,DIRECT\", \"MATCH,DIRECT\"]";
    let overrides = rules(json!([
        {"id":"edit-first", "type":"DOMAIN", "payload":"duplicate.example", "proxy":"REJECT", "sourceRule":"DOMAIN,duplicate.example,DIRECT", "sourceOccurrence":0, "replacementRule":"DOMAIN,duplicate.example,REJECT", "offset":0},
        {"id":"delete-second", "type":"DOMAIN", "payload":"duplicate.example", "proxy":"DIRECT", "sourceRule":"DOMAIN,duplicate.example,DIRECT", "sourceOccurrence":1, "isDeleted":true}
    ]));
    let (content, ids) = builder()
        .with_rules(overrides)
        .render_with_rule_ids(profile)
        .unwrap();
    let doc: Value = serde_yaml::from_str(&content).unwrap();
    assert_eq!(
        doc["rules"],
        json!(["DOMAIN,duplicate.example,REJECT", "MATCH,DIRECT"])
    );
    assert_eq!(ids, vec![Some("edit-first".into()), None]);
}

#[test]
fn offsets_and_logical_rules_preserve_the_editor_order() {
    let doc = rendered(
        "rules: [\"DOMAIN,one.example,DIRECT\", \"DOMAIN,two.example,DIRECT\", \"MATCH,DIRECT\"]",
        json!([
            {"id":"insert", "type":"DOMAIN", "payload":"insert.example", "proxy":"REJECT", "position":"top", "offset":1}
        ]),
    );
    assert_eq!(
        doc["rules"],
        json!([
            "DOMAIN,one.example,DIRECT",
            "DOMAIN,insert.example,REJECT",
            "DOMAIN,two.example,DIRECT",
            "MATCH,DIRECT"
        ])
    );
    assert_eq!(
        qzyrium_clash_lib::core::rules::split_rule_fields(
            "AND,((DOMAIN,example.com),(NETWORK,TCP)),DIRECT"
        ),
        vec!["AND", "((DOMAIN,example.com),(NETWORK,TCP))", "DIRECT"]
    );
}

#[tokio::test]
async fn real_core_quarantines_only_user_errors_and_recovers_fixed_rules() {
    let binary =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../resources/sidecar/mihomo.exe");
    if !binary.exists() {
        eprintln!("SKIP: Mihomo executable unavailable");
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let overrides = rules(json!([
        {"id":"bad-type", "type":"INVALID-RULE-TYPE", "payload":"example.com", "proxy":"DIRECT"},
        {"id":"bad-target", "type":"DOMAIN", "payload":"example.com", "proxy":"MISSING-GROUP"},
        {"id":"valid", "type":"DOMAIN", "payload":"valid.example", "proxy":"DIRECT"}
    ]));
    let checked = validate_rules(
        &builder(),
        "rules: [\"MATCH,DIRECT\"]",
        overrides,
        &binary,
        dir.path(),
    )
    .await
    .unwrap();
    assert!(checked[0].validation_error.is_some());
    assert!(checked[1].validation_error.is_some());
    assert!(checked[2].validation_error.is_none());
    let doc: Value = serde_yaml::from_str(
        &builder()
            .with_rules(checked.clone())
            .render("rules: [\"MATCH,DIRECT\"]")
            .unwrap(),
    )
    .unwrap();
    assert_eq!(
        doc["rules"],
        json!(["DOMAIN,valid.example,DIRECT", "MATCH,DIRECT"])
    );
    let mut fixed = checked;
    fixed[0].rule_type = "DOMAIN".into();
    fixed[1].target = "DIRECT".into();
    let fixed = validate_rules(
        &builder(),
        "rules: [\"MATCH,DIRECT\"]",
        fixed,
        &binary,
        dir.path(),
    )
    .await
    .unwrap();
    assert!(fixed.iter().all(|rule| rule.validation_error.is_none()));
    assert!(validate_rules(
        &builder(),
        "rules: [\"INVALID-BASE,x,DIRECT\"]",
        Vec::new(),
        &binary,
        dir.path()
    )
    .await
    .is_err());
    assert_eq!(
        std::fs::read_dir(dir.path()).unwrap().count(),
        0,
        "validation files cleaned up"
    );
}
