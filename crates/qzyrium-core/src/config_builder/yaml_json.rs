use anyhow::{bail, Result};
use serde_json::Value as Json;

const MAX_YAML_ANCHORS_AND_ALIASES: usize = 512;
const MAX_YAML_MERGE_KEYS: usize = 128;
const MAX_YAML_DEPTH: usize = 64;
const MAX_JSON_NODES: usize = 250_000;

/// Reject YAML payloads with excessive anchors, aliases, or merge keys before
/// invoking `serde_yaml::Value::apply_merge()` to mitigate YAML-bomb DoS.
pub(crate) fn precheck_yaml_limits(cleaned: &str) -> Result<()> {
    let mut anchors_and_aliases = 0usize;
    let mut merge_keys = 0usize;

    for raw_line in cleaned.lines() {
        let trimmed = raw_line.trim_start();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        if trimmed.starts_with("<<:") || trimmed.starts_with("<< :") {
            merge_keys += 1;
            if merge_keys > MAX_YAML_MERGE_KEYS {
                bail!("YAML exceeds maximum allowed merge key count ({MAX_YAML_MERGE_KEYS})");
            }
        }
        let bytes = trimmed.as_bytes();
        let mut in_single = false;
        let mut in_double = false;
        let mut escaped = false;
        let mut i = 0usize;
        while i < bytes.len() {
            let b = bytes[i];
            if in_double {
                if escaped {
                    escaped = false;
                } else if b == b'\\' {
                    escaped = true;
                } else if b == b'"' {
                    in_double = false;
                }
                i += 1;
                continue;
            }
            if in_single {
                if b == b'\'' {
                    if bytes.get(i + 1) == Some(&b'\'') {
                        i += 2;
                        continue;
                    }
                    in_single = false;
                }
                i += 1;
                continue;
            }
            match b {
                b'#' => {
                    // Comment begins only at start or after whitespace.
                    if i == 0 || bytes[i - 1].is_ascii_whitespace() {
                        break;
                    }
                }
                b'"' => in_double = true,
                b'\'' => in_single = true,
                b'&' | b'*' => {
                    let prev_ok = i == 0
                        || matches!(
                            bytes[i - 1],
                            b' ' | b'\t' | b':' | b'-' | b'[' | b'{' | b','
                        );
                    let next_ok = bytes
                        .get(i + 1)
                        .is_some_and(|n| n.is_ascii_alphanumeric() || *n == b'_' || *n == b'-');
                    if prev_ok && next_ok {
                        anchors_and_aliases += 1;
                        if anchors_and_aliases > MAX_YAML_ANCHORS_AND_ALIASES {
                            bail!(
                                "YAML exceeds maximum allowed anchor/alias count ({MAX_YAML_ANCHORS_AND_ALIASES})"
                            );
                        }
                    }
                }
                _ => {}
            }
            i += 1;
        }
    }
    Ok(())
}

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
    precheck_yaml_limits(cleaned)?;
    let mut doc: serde_yaml::Value = serde_yaml::from_str(cleaned)?;
    doc.apply_merge()?;
    let mut nodes = 0usize;
    yaml_value_to_json(doc, 0, &mut nodes)
}

fn yaml_key_to_string(key: serde_yaml::Value, depth: usize) -> Result<String> {
    if depth > MAX_YAML_DEPTH {
        bail!("YAML exceeds maximum nesting depth ({MAX_YAML_DEPTH})");
    }
    Ok(match key {
        serde_yaml::Value::String(s) => s,
        serde_yaml::Value::Bool(b) => b.to_string(),
        serde_yaml::Value::Number(n) => n.to_string(),
        serde_yaml::Value::Null => "null".to_string(),
        serde_yaml::Value::Tagged(tagged) => yaml_key_to_string(tagged.value, depth + 1)?,
        other => serde_yaml::to_string(&other)
            .unwrap_or_default()
            .trim()
            .to_string(),
    })
}

fn yaml_value_to_json(val: serde_yaml::Value, depth: usize, nodes: &mut usize) -> Result<Json> {
    if depth > MAX_YAML_DEPTH {
        bail!("YAML exceeds maximum nesting depth ({MAX_YAML_DEPTH})");
    }
    *nodes += 1;
    if *nodes > MAX_JSON_NODES {
        bail!("YAML exceeds maximum allowed node count ({MAX_JSON_NODES})");
    }
    Ok(match val {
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
            let mut arr = Vec::with_capacity(seq.len());
            for item in seq {
                arr.push(yaml_value_to_json(item, depth + 1, nodes)?);
            }
            Json::Array(arr)
        }
        serde_yaml::Value::Mapping(map) => {
            let mut obj = serde_json::Map::with_capacity(map.len());
            for (k, v) in map {
                let key = yaml_key_to_string(k, depth + 1)?;
                let value = yaml_value_to_json(v, depth + 1, nodes)?;
                obj.insert(key, value);
            }
            Json::Object(obj)
        }
        serde_yaml::Value::Tagged(tagged) => yaml_value_to_json(tagged.value, depth + 1, nodes)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_yaml_rejects_yaml_bomb_merge_expansion() {
        let mut bomb = String::from("a: &a { k1: v1, k2: v2 }\n");
        for i in 0..=MAX_YAML_MERGE_KEYS {
            bomb.push_str(&format!("m{i}:\n  <<: *a\n"));
        }
        assert!(parse_yaml_to_json(&bomb).is_err());
    }

    #[test]
    fn parse_yaml_rejects_excessive_nesting() {
        let deep = "[".repeat(MAX_YAML_DEPTH + 4) + &"]".repeat(MAX_YAML_DEPTH + 4);
        assert!(parse_yaml_to_json(&deep).is_err());
    }

    #[test]
    fn parse_yaml_allows_normal_anchors_and_merges() {
        let yaml = "base: &b\n  type: ss\n  port: 443\nnode:\n  <<: *b\n  name: test\n";
        let json = parse_yaml_to_json(yaml).expect("valid yaml");
        assert_eq!(json["node"]["type"], "ss");
        assert_eq!(json["node"]["name"], "test");
    }
}
