use anyhow::Result;
use serde_json::Value as Json;

pub(super) fn merge_non_null_fields<'a>(
    target: &mut serde_json::Map<String, Json>,
    source: &'a serde_json::Map<String, Json>,
    mut map_key: impl FnMut(&'a str) -> Option<&'a str>,
) {
    for (k, v) in source {
        if !v.is_null() {
            if let Some(dst_key) = map_key(k.as_str()) {
                target.insert(dst_key.to_string(), v.clone());
            }
        }
    }
}

/// Parse YAML into `serde_json::Value` after stripping UTF-8 BOM, expanding YAML
/// merge keys (`<<: *anchor`), and converting non-string mapping keys to strings.
pub fn parse_yaml_to_json(raw: &str) -> Result<Json> {
    let cleaned = raw.strip_prefix('\u{feff}').unwrap_or(raw);
    let mut doc: serde_yaml::Value = serde_yaml::from_str(cleaned)?;
    doc.apply_merge()?;
    Ok(yaml_value_to_json(doc))
}

fn yaml_key_to_string(key: serde_yaml::Value) -> String {
    match key {
        serde_yaml::Value::String(s) => s,
        serde_yaml::Value::Bool(b) => b.to_string(),
        serde_yaml::Value::Number(n) => n.to_string(),
        serde_yaml::Value::Null => "null".to_string(),
        serde_yaml::Value::Tagged(tagged) => yaml_key_to_string(tagged.value),
        other => serde_yaml::to_string(&other)
            .unwrap_or_default()
            .trim()
            .to_string(),
    }
}

fn yaml_value_to_json(val: serde_yaml::Value) -> Json {
    match val {
        serde_yaml::Value::Null => Json::Null,
        serde_yaml::Value::Bool(b) => Json::Bool(b),
        serde_yaml::Value::Number(n) => {
            if let Some(i) = n.as_i64() {
                Json::Number(i.into())
            } else if let Some(u) = n.as_u64() {
                Json::Number(u.into())
            } else if let Some(f) = n.as_f64() {
                serde_json::Number::from_f64(f)
                    .map(Json::Number)
                    .unwrap_or(Json::Null)
            } else {
                Json::Null
            }
        }
        serde_yaml::Value::String(s) => Json::String(s),
        serde_yaml::Value::Sequence(seq) => {
            Json::Array(seq.into_iter().map(yaml_value_to_json).collect())
        }
        serde_yaml::Value::Mapping(map) => {
            let mut obj = serde_json::Map::with_capacity(map.len());
            for (k, v) in map {
                obj.insert(yaml_key_to_string(k), yaml_value_to_json(v));
            }
            Json::Object(obj)
        }
        serde_yaml::Value::Tagged(tagged) => yaml_value_to_json(tagged.value),
    }
}
