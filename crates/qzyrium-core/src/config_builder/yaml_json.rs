use anyhow::{bail, Result};
use serde::de::{DeserializeSeed, MapAccess, SeqAccess, Visitor};
use serde::Deserializer;
use serde_json::Value as Json;
use std::fmt;

const MAX_YAML_ANCHORS_AND_ALIASES: usize = 512;
const MAX_YAML_MERGE_KEYS: usize = 128;
const MAX_YAML_DEPTH: usize = 64;
const MAX_JSON_NODES: usize = 250_000;

/// Reject YAML payloads with excessive anchors, aliases, or merge keys before
/// deserializing to mitigate YAML-bomb DoS.
pub(crate) fn precheck_yaml_limits(cleaned: &str) -> Result<()> {
    let mut anchors_and_aliases = 0usize;
    let mut merge_keys = 0usize;

    for raw_line in cleaned.lines() {
        let trimmed = raw_line.trim_start();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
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
                b'<' if bytes.get(i + 1) == Some(&b'<') => {
                    let prev_ok =
                        i == 0 || matches!(bytes[i - 1], b' ' | b'\t' | b'{' | b',' | b'-');
                    let mut j = i + 2;
                    while matches!(bytes.get(j), Some(b' ' | b'\t')) {
                        j += 1;
                    }
                    if prev_ok && bytes.get(j) == Some(&b':') {
                        merge_keys += 1;
                        if merge_keys > MAX_YAML_MERGE_KEYS {
                            bail!(
                                "YAML exceeds maximum allowed merge key count ({MAX_YAML_MERGE_KEYS})"
                            );
                        }
                        i = j + 1;
                        continue;
                    }
                }
                b'&' | b'*' => {
                    let prev_ok = i == 0
                        || matches!(
                            bytes[i - 1],
                            b' ' | b'\t' | b':' | b'-' | b'[' | b'{' | b','
                        );
                    let next_ok = bytes.get(i + 1).is_some_and(|n| {
                        !n.is_ascii_whitespace() && !matches!(n, b',' | b'[' | b']' | b'{' | b'}')
                    });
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

struct BoundedBudget {
    nodes: usize,
    depth: usize,
}

impl BoundedBudget {
    fn tick(&mut self) -> Result<()> {
        self.nodes += 1;
        if self.nodes > MAX_JSON_NODES {
            bail!("YAML exceeds maximum allowed node count ({MAX_JSON_NODES})");
        }
        Ok(())
    }
}

struct BoundedJsonSeed<'a>(&'a mut BoundedBudget);

impl<'de> DeserializeSeed<'de> for BoundedJsonSeed<'_> {
    type Value = Json;

    fn deserialize<D>(self, deserializer: D) -> std::result::Result<Self::Value, D::Error>
    where
        D: Deserializer<'de>,
    {
        if self.0.depth > MAX_YAML_DEPTH {
            return Err(serde::de::Error::custom(format!(
                "YAML exceeds maximum nesting depth ({MAX_YAML_DEPTH})"
            )));
        }
        self.0.tick().map_err(serde::de::Error::custom)?;
        deserializer.deserialize_any(BoundedJsonVisitor(self.0))
    }
}

struct BoundedJsonVisitor<'a>(&'a mut BoundedBudget);

impl<'de> Visitor<'de> for BoundedJsonVisitor<'_> {
    type Value = Json;

    fn expecting(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
        formatter.write_str("any valid YAML value")
    }

    fn visit_bool<E>(self, v: bool) -> std::result::Result<Json, E> {
        Ok(Json::Bool(v))
    }

    fn visit_i64<E>(self, v: i64) -> std::result::Result<Json, E> {
        Ok(Json::Number(v.into()))
    }

    fn visit_u64<E>(self, v: u64) -> std::result::Result<Json, E> {
        Ok(Json::Number(v.into()))
    }

    fn visit_f64<E>(self, v: f64) -> std::result::Result<Json, E> {
        Ok(serde_json::Number::from_f64(v)
            .map(Json::Number)
            .unwrap_or(Json::Null))
    }

    fn visit_str<E>(self, v: &str) -> std::result::Result<Json, E> {
        Ok(Json::String(v.to_string()))
    }

    fn visit_string<E>(self, v: String) -> std::result::Result<Json, E> {
        Ok(Json::String(v))
    }

    fn visit_none<E>(self) -> std::result::Result<Json, E> {
        Ok(Json::Null)
    }

    fn visit_unit<E>(self) -> std::result::Result<Json, E> {
        Ok(Json::Null)
    }

    fn visit_some<D>(self, deserializer: D) -> std::result::Result<Json, D::Error>
    where
        D: Deserializer<'de>,
    {
        deserializer.deserialize_any(self)
    }

    fn visit_seq<A>(self, mut seq: A) -> std::result::Result<Json, A::Error>
    where
        A: SeqAccess<'de>,
    {
        self.0.depth += 1;
        if self.0.depth > MAX_YAML_DEPTH {
            return Err(serde::de::Error::custom(format!(
                "YAML exceeds maximum nesting depth ({MAX_YAML_DEPTH})"
            )));
        }
        let mut arr = Vec::new();
        while let Some(elem) = seq.next_element_seed(BoundedJsonSeed(self.0))? {
            arr.push(elem);
        }
        self.0.depth -= 1;
        Ok(Json::Array(arr))
    }

    fn visit_map<A>(self, mut map: A) -> std::result::Result<Json, A::Error>
    where
        A: MapAccess<'de>,
    {
        self.0.depth += 1;
        if self.0.depth > MAX_YAML_DEPTH {
            return Err(serde::de::Error::custom(format!(
                "YAML exceeds maximum nesting depth ({MAX_YAML_DEPTH})"
            )));
        }
        let mut obj = serde_json::Map::new();
        let mut merges: Vec<serde_json::Map<String, Json>> = Vec::new();
        while let Some(raw_key) = map.next_key_seed(BoundedJsonSeed(self.0))? {
            let key = json_key_to_string(raw_key);
            let value = map.next_value_seed(BoundedJsonSeed(self.0))?;
            if key == "<<" {
                match value {
                    Json::Object(m) => merges.push(m),
                    Json::Array(items) => {
                        for item in items {
                            if let Json::Object(m) = item {
                                merges.push(m);
                            }
                        }
                    }
                    other => {
                        obj.insert(key, other);
                    }
                }
            } else {
                obj.insert(key, value);
            }
        }
        // Apply YAML merge keys without overwriting keys defined directly on the mapping.
        for merged in merges {
            for (k, v) in merged {
                if !obj.contains_key(&k) {
                    self.0.tick().map_err(serde::de::Error::custom)?;
                    obj.insert(k, v);
                }
            }
        }
        self.0.depth -= 1;
        Ok(Json::Object(obj))
    }
}

fn json_key_to_string(key: Json) -> String {
    match key {
        Json::String(s) => s,
        Json::Bool(b) => b.to_string(),
        Json::Number(n) => n.to_string(),
        Json::Null => "null".to_string(),
        other => other.to_string(),
    }
}

/// Parse YAML directly into `serde_json::Value` with streaming node-count and nesting-depth
/// enforcement during alias expansion, stripping UTF-8 BOM and expanding YAML merge keys (`<<:`).
pub fn parse_yaml_to_json(raw: &str) -> Result<Json> {
    let cleaned = raw.strip_prefix('\u{feff}').unwrap_or(raw);
    precheck_yaml_limits(cleaned)?;
    let deserializer = serde_yaml::Deserializer::from_str(cleaned);
    let mut budget = BoundedBudget { nodes: 0, depth: 0 };
    let val = BoundedJsonSeed(&mut budget).deserialize(deserializer)?;
    Ok(val)
}

const MAX_SKIPPED_YAML_EVENTS: usize = 2_000_000;

struct SkippedBudget {
    events: usize,
    depth: usize,
}

impl SkippedBudget {
    fn tick<E: serde::de::Error>(&mut self) -> std::result::Result<(), E> {
        self.events = self.events.saturating_add(1);
        if self.events > MAX_SKIPPED_YAML_EVENTS {
            return Err(E::custom("Skipped YAML section exceeds event limit"));
        }
        Ok(())
    }

    fn enter<E: serde::de::Error>(&mut self) -> std::result::Result<(), E> {
        self.depth = self.depth.saturating_add(1);
        if self.depth > MAX_YAML_DEPTH {
            return Err(E::custom(
                "Skipped YAML section exceeds nesting depth limit",
            ));
        }
        self.tick()
    }

    fn exit(&mut self) {
        self.depth = self.depth.saturating_sub(1);
    }
}

struct BoundedIgnoredSeed<'a>(&'a mut SkippedBudget);

impl<'de> DeserializeSeed<'de> for BoundedIgnoredSeed<'_> {
    type Value = ();

    fn deserialize<D>(self, deserializer: D) -> std::result::Result<(), D::Error>
    where
        D: Deserializer<'de>,
    {
        deserializer.deserialize_any(self)
    }
}

impl<'de> Visitor<'de> for BoundedIgnoredSeed<'_> {
    type Value = ();

    fn expecting(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
        formatter.write_str("any bounded YAML value")
    }

    fn visit_bool<E: serde::de::Error>(self, _: bool) -> std::result::Result<(), E> {
        self.0.tick()
    }
    fn visit_i64<E: serde::de::Error>(self, _: i64) -> std::result::Result<(), E> {
        self.0.tick()
    }
    fn visit_u64<E: serde::de::Error>(self, _: u64) -> std::result::Result<(), E> {
        self.0.tick()
    }
    fn visit_f64<E: serde::de::Error>(self, _: f64) -> std::result::Result<(), E> {
        self.0.tick()
    }
    fn visit_str<E: serde::de::Error>(self, _: &str) -> std::result::Result<(), E> {
        self.0.tick()
    }
    fn visit_string<E: serde::de::Error>(self, _: String) -> std::result::Result<(), E> {
        self.0.tick()
    }
    fn visit_bytes<E: serde::de::Error>(self, _: &[u8]) -> std::result::Result<(), E> {
        self.0.tick()
    }
    fn visit_none<E: serde::de::Error>(self) -> std::result::Result<(), E> {
        self.0.tick()
    }
    fn visit_unit<E: serde::de::Error>(self) -> std::result::Result<(), E> {
        self.0.tick()
    }
    fn visit_some<D: Deserializer<'de>>(self, d: D) -> std::result::Result<(), D::Error> {
        self.deserialize(d)
    }
    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> std::result::Result<(), A::Error> {
        self.0.enter()?;
        while seq.next_element_seed(BoundedIgnoredSeed(self.0))?.is_some() {}
        self.0.exit();
        Ok(())
    }
    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> std::result::Result<(), A::Error> {
        self.0.enter()?;
        while map.next_key_seed(BoundedIgnoredSeed(self.0))?.is_some() {
            map.next_value_seed(BoundedIgnoredSeed(self.0))?;
        }
        self.0.exit();
        Ok(())
    }
}

struct RootKeySeed<'a>(&'a mut SkippedBudget);

impl<'de> DeserializeSeed<'de> for RootKeySeed<'_> {
    type Value = Option<String>;

    fn deserialize<D: Deserializer<'de>>(
        self,
        deserializer: D,
    ) -> std::result::Result<Self::Value, D::Error> {
        struct RootKeyVisitor<'a>(&'a mut SkippedBudget);
        impl<'de> Visitor<'de> for RootKeyVisitor<'_> {
            type Value = Option<String>;
            fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
                f.write_str("a YAML mapping key")
            }
            fn visit_str<E: serde::de::Error>(
                self,
                v: &str,
            ) -> std::result::Result<Option<String>, E> {
                Ok(Some(v.to_string()))
            }
            fn visit_string<E: serde::de::Error>(
                self,
                v: String,
            ) -> std::result::Result<Option<String>, E> {
                Ok(Some(v))
            }
            fn visit_bool<E: serde::de::Error>(
                self,
                _: bool,
            ) -> std::result::Result<Option<String>, E> {
                Ok(None)
            }
            fn visit_i64<E: serde::de::Error>(
                self,
                _: i64,
            ) -> std::result::Result<Option<String>, E> {
                Ok(None)
            }
            fn visit_u64<E: serde::de::Error>(
                self,
                _: u64,
            ) -> std::result::Result<Option<String>, E> {
                Ok(None)
            }
            fn visit_f64<E: serde::de::Error>(
                self,
                _: f64,
            ) -> std::result::Result<Option<String>, E> {
                Ok(None)
            }
            fn visit_none<E: serde::de::Error>(self) -> std::result::Result<Option<String>, E> {
                Ok(None)
            }
            fn visit_unit<E: serde::de::Error>(self) -> std::result::Result<Option<String>, E> {
                Ok(None)
            }
            fn visit_seq<A: SeqAccess<'de>>(
                self,
                mut seq: A,
            ) -> std::result::Result<Option<String>, A::Error> {
                self.0.enter()?;
                while seq.next_element_seed(BoundedIgnoredSeed(self.0))?.is_some() {}
                self.0.exit();
                Ok(None)
            }
            fn visit_map<A: MapAccess<'de>>(
                self,
                mut map: A,
            ) -> std::result::Result<Option<String>, A::Error> {
                self.0.enter()?;
                while map.next_key_seed(BoundedIgnoredSeed(self.0))?.is_some() {
                    map.next_value_seed(BoundedIgnoredSeed(self.0))?;
                }
                self.0.exit();
                Ok(None)
            }
        }
        deserializer.deserialize_any(RootKeyVisitor(self.0))
    }
}

struct FilteredRootMapVisitor<'a> {
    allowed_keys: &'a [&'a str],
    budget: &'a mut BoundedBudget,
    skipped: &'a mut SkippedBudget,
}

impl<'de> Visitor<'de> for FilteredRootMapVisitor<'_> {
    type Value = Json;

    fn expecting(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
        formatter.write_str("a YAML mapping or null document")
    }

    fn visit_none<E>(self) -> std::result::Result<Json, E> {
        Ok(Json::Null)
    }

    fn visit_unit<E>(self) -> std::result::Result<Json, E> {
        Ok(Json::Null)
    }

    fn visit_some<D>(self, deserializer: D) -> std::result::Result<Json, D::Error>
    where
        D: Deserializer<'de>,
    {
        deserializer.deserialize_any(self)
    }

    fn visit_map<A>(self, mut map: A) -> std::result::Result<Json, A::Error>
    where
        A: MapAccess<'de>,
    {
        let mut obj = serde_json::Map::new();
        while let Some(maybe_key) = map.next_key_seed(RootKeySeed(self.skipped))? {
            if let Some(key) = maybe_key {
                if self.allowed_keys.iter().any(|a| *a == key) {
                    let value = map.next_value_seed(BoundedJsonSeed(self.budget))?;
                    obj.insert(key, value);
                    continue;
                }
            }
            map.next_value_seed(BoundedIgnoredSeed(self.skipped))?;
        }
        Ok(Json::Object(obj))
    }
}

/// Parse only the specified top-level mapping keys from a YAML document into `serde_json::Value`,
/// skipping all other keys (such as massive `rules:` arrays) with zero heap allocation and bounded
/// event/depth budgets to prevent Billion-Laughs alias bombs in skipped sections.
pub(crate) fn parse_yaml_top_keys_to_json(raw: &str, allowed_keys: &[&str]) -> Result<Json> {
    let cleaned = raw.strip_prefix('\u{feff}').unwrap_or(raw);
    precheck_yaml_limits(cleaned)?;
    let deserializer = serde_yaml::Deserializer::from_str(cleaned);
    let mut budget = BoundedBudget { nodes: 0, depth: 0 };
    let mut skipped = SkippedBudget {
        events: 0,
        depth: 0,
    };
    let val = deserializer.deserialize_any(FilteredRootMapVisitor {
        allowed_keys,
        budget: &mut budget,
        skipped: &mut skipped,
    })?;
    Ok(val)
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
    fn parse_yaml_rejects_billion_laughs_alias_bomb() {
        // Only ~80 anchors/aliases and 0 merge keys, yet expands exponentially without streaming budget.
        let bomb = "\
a: &a [1,1,1,1,1,1,1,1,1,1]
b: &b [*a,*a,*a,*a,*a,*a,*a,*a,*a,*a]
c: &c [*b,*b,*b,*b,*b,*b,*b,*b,*b,*b]
d: &d [*c,*c,*c,*c,*c,*c,*c,*c,*c,*c]
e: &e [*d,*d,*d,*d,*d,*d,*d,*d,*d,*d]
f: &f [*e,*e,*e,*e,*e,*e,*e,*e,*e,*e]
g: &g [*f,*f,*f,*f,*f,*f,*f,*f,*f,*f]
h: [*g,*g,*g,*g,*g,*g,*g,*g,*g,*g]
";
        assert!(parse_yaml_to_json(bomb).is_err());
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

    #[test]
    fn parse_yaml_rejects_flow_style_merge_keys_over_limit() {
        let mut bomb = String::from("a: &a { k1: v1 }\n");
        for i in 0..=MAX_YAML_MERGE_KEYS {
            bomb.push_str(&format!("m{i}: {{<<: *a}}\n"));
        }
        assert!(parse_yaml_to_json(&bomb).is_err());
    }

    #[test]
    fn parse_yaml_top_keys_rejects_alias_bomb_in_skipped_section() {
        let bomb = "\
a: &a [1,1,1,1,1,1,1,1,1,1]
b: &b [*a,*a,*a,*a,*a,*a,*a,*a,*a,*a]
c: &c [*b,*b,*b,*b,*b,*b,*b,*b,*b,*b]
d: &d [*c,*c,*c,*c,*c,*c,*c,*c,*c,*c]
e: &e [*d,*d,*d,*d,*d,*d,*d,*d,*d,*d]
f: &f [*e,*e,*e,*e,*e,*e,*e,*e,*e,*e]
g: &g [*f,*f,*f,*f,*f,*f,*f,*f,*f,*f]
h: &h [*g,*g,*g,*g,*g,*g,*g,*g,*g,*g]
rules: [*h,*h,*h,*h,*h,*h,*h,*h,*h,*h]
proxies: []
";
        assert!(parse_yaml_top_keys_to_json(bomb, &["proxies"]).is_err());
    }

    #[test]
    fn parse_yaml_top_keys_skips_non_string_root_keys() {
        let yaml = "123: foo\ntrue: bar\nproxies:\n  - name: n1\n";
        let val = parse_yaml_top_keys_to_json(yaml, &["proxies"]).expect("valid");
        assert_eq!(val["proxies"][0]["name"], "n1");
    }

    #[test]
    fn parse_yaml_counts_non_alnum_anchors_and_aliases() {
        let mut bomb = String::from("a: &.a 1\n");
        for i in 0..=MAX_YAML_ANCHORS_AND_ALIASES {
            bomb.push_str(&format!("k{i}: *.a\n"));
        }
        assert!(parse_yaml_top_keys_to_json(&bomb, &["proxies"]).is_err());
    }

    #[test]
    fn parse_yaml_top_keys_shares_skipped_budget_across_complex_root_keys() {
        let mut yaml = String::from(
            "a: &a [1,1,1,1,1,1,1,1,1,1]\n\
             b: &b [*a,*a,*a,*a,*a,*a,*a,*a,*a,*a]\n\
             c: &c [*b,*b,*b,*b,*b,*b,*b,*b,*b,*b]\n\
             d: &d [*c,*c,*c,*c,*c,*c,*c,*c,*c,*c]\n\
             e: &e [*d,*d,*d,*d,*d,*d,*d,*d,*d,*d]\n",
        );
        for i in 0..250 {
            yaml.push_str(&format!("? *e\n: {i}\n"));
        }
        assert!(parse_yaml_top_keys_to_json(&yaml, &["proxies"]).is_err());
    }

    #[test]
    fn parse_yaml_top_keys_handles_more_than_max_depth_complex_root_keys() {
        let mut yaml = String::new();
        for i in 0..(MAX_YAML_DEPTH + 16) {
            yaml.push_str(&format!("? [k{i}]\n: {i}\n"));
        }
        yaml.push_str("proxies:\n  - name: ok\n");
        let val = parse_yaml_top_keys_to_json(&yaml, &["proxies"]).expect("valid complex keys");
        assert_eq!(val["proxies"][0]["name"], "ok");
    }
}
