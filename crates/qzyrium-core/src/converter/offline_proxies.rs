use crate::models::{ProxyGroup, ProxyNode};
use regex::RegexBuilder;
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::path::Path;

fn compile_proxy_filter(pattern: Option<&str>) -> Option<regex::Regex> {
    let raw = pattern?.trim();
    if raw.is_empty() || raw.len() > 500 {
        return None;
    }
    let case_insensitive = raw.contains("(?i)");
    let cleaned = raw.replace("(?i)", "");
    RegexBuilder::new(&cleaned)
        .case_insensitive(case_insensitive)
        .size_limit(256 * 1024)
        .build()
        .ok()
}

/// Parse proxy groups and nodes directly from an active profile's YAML (plus cached proxy-provider files)
/// so the Proxies page displays groups & allows node selection even when Mihomo is offline.
/// Ported 1-to-1 from Electron `src/main/utils/offline-proxies.ts`.
pub fn parse_offline_proxies(
    yaml_str: &str,
    mihomo_run_dir: &Path,
    selected: &HashMap<String, String>,
) -> (Vec<ProxyGroup>, Vec<ProxyNode>) {
    let cleaned = yaml_str.strip_prefix('\u{feff}').unwrap_or(yaml_str);
    let Ok(root) = crate::config_builder::parse_yaml_to_json(cleaned) else {
        return (Vec::new(), Vec::new());
    };
    let Some(root_obj) = root.as_object() else {
        return (Vec::new(), Vec::new());
    };

    let mut nodes_map: HashMap<String, ProxyNode> = HashMap::new();
    let mut inline_names: Vec<String> = Vec::new();
    let mut real_names: Vec<String> = Vec::new();

    let mut add_node =
        |item: &serde_json::Map<String, Value>, prefix: &str, suffix: &str| -> Option<String> {
            let base_name = item.get("name")?.as_str()?;
            let node_type = item.get("type")?.as_str()?;
            if base_name.is_empty() {
                return None;
            }
            let full_name = if prefix.is_empty() && suffix.is_empty() {
                base_name.to_string()
            } else {
                format!("{}{}{}", prefix, base_name, suffix)
            };
            let udp = item.get("udp").and_then(|v| v.as_bool()).unwrap_or(true);
            let icon = item
                .get("icon")
                .and_then(|v| v.as_str())
                .map(String::from);
            if !nodes_map.contains_key(&full_name) {
                real_names.push(full_name.clone());
            }
            nodes_map.insert(
                full_name.clone(),
                ProxyNode {
                    name: full_name.clone(),
                    node_type: node_type.to_ascii_uppercase(),
                    delay: None,
                    udp,
                    icon,
                    hidden: false,
                },
            );
            Some(full_name)
        };

    if let Some(arr) = root_obj.get("proxies").and_then(|v| v.as_array()) {
        for item in arr {
            if let Some(obj) = item.as_object() {
                if let Some(name) = add_node(obj, "", "") {
                    inline_names.push(name);
                }
            }
        }
    }

    // Parse proxy-providers (inline payload + already-downloaded provider YAML under mihomo_run_dir)
    let mut providers_map: HashMap<String, Vec<String>> = HashMap::new();
    if let Some(prov_obj) = root_obj.get("proxy-providers").and_then(|v| v.as_object()) {
        for (prov_name, prov_val) in prov_obj {
            let Some(p_map) = prov_val.as_object() else {
                continue;
            };
            let override_map = p_map.get("override").and_then(|v| v.as_object());
            let prefix = override_map
                .and_then(|o| o.get("additional-prefix"))
                .and_then(|v| v.as_str())
                .unwrap_or("");
            let suffix = override_map
                .and_then(|o| o.get("additional-suffix"))
                .and_then(|v| v.as_str())
                .unwrap_or("");

            let mut prov_nodes: Vec<String> = Vec::new();
            if let Some(payload) = p_map.get("payload").and_then(|v| v.as_array()) {
                for item in payload {
                    if let Some(obj) = item.as_object() {
                        if let Some(n) = add_node(obj, prefix, suffix) {
                            prov_nodes.push(n);
                        }
                    }
                }
            }

            if !mihomo_run_dir.as_os_str().is_empty() {
                if let Some(rel_path) = p_map.get("path").and_then(|v| v.as_str()) {
                    let rel = Path::new(rel_path);
                    let has_traversal = rel.is_absolute()
                        || rel.components().any(|c| {
                            matches!(
                                c,
                                std::path::Component::ParentDir
                                    | std::path::Component::RootDir
                                    | std::path::Component::Prefix(_)
                            )
                        });
                    if !has_traversal {
                        let candidate = mihomo_run_dir.join(rel);
                        let confined = match (
                            std::fs::canonicalize(mihomo_run_dir),
                            std::fs::canonicalize(&candidate),
                        ) {
                            (Ok(base), Ok(target)) => target.starts_with(&base),
                            _ => false,
                        };
                        if confined {
                            if let Ok(meta) = std::fs::metadata(&candidate) {
                                if meta.len() <= 8 * 1024 * 1024 {
                                    if let Ok(raw) = std::fs::read_to_string(&candidate) {
                                        if let Ok(parsed) =
                                            crate::config_builder::parse_yaml_to_json(&raw)
                                        {
                                            if let Some(arr) =
                                                parsed.get("proxies").and_then(|v| v.as_array())
                                            {
                                                for item in arr {
                                                    if let Some(obj) = item.as_object() {
                                                        if let Some(n) =
                                                            add_node(obj, prefix, suffix)
                                                        {
                                                            prov_nodes.push(n);
                                                        }
                                                    }
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }

            providers_map.insert(prov_name.clone(), prov_nodes);
        }
    }

    // Built-in outbounds
    for (name, typ) in [
        ("DIRECT", "Direct"),
        ("REJECT", "Reject"),
        ("REJECT-DROP", "Reject"),
        ("PASS", "Pass"),
        ("COMPATIBLE", "Compatible"),
    ] {
        nodes_map.insert(
            name.to_string(),
            ProxyNode {
                name: name.to_string(),
                node_type: typ.to_string(),
                delay: None,
                udp: true,
                icon: None,
                hidden: false,
            },
        );
    }

    let raw_groups: Vec<&serde_json::Map<String, Value>> = root_obj
        .get("proxy-groups")
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|v| v.as_object())
                .filter(|g| g.get("name").and_then(|n| n.as_str()).is_some())
                .collect()
        })
        .unwrap_or_default();

    let group_names: Vec<String> = raw_groups
        .iter()
        .filter_map(|g| g.get("name").and_then(|n| n.as_str()).map(String::from))
        .collect();

    let mut available: HashSet<String> = nodes_map.keys().cloned().collect();
    for gn in &group_names {
        available.insert(gn.clone());
    }

    let mut groups: Vec<ProxyGroup> = Vec::with_capacity(raw_groups.len() + 1);
    let mut has_global = false;

    for g in raw_groups {
        let Some(name) = g.get("name").and_then(|v| v.as_str()).map(String::from) else {
            continue;
        };
        if name.eq_ignore_ascii_case("GLOBAL") {
            has_global = true;
        }
        let raw_type = g.get("type").and_then(|v| v.as_str()).unwrap_or("select");
        let group_type = match raw_type.to_ascii_lowercase().as_str() {
            "select" => "Selector".to_string(),
            "url-test" => "URLTest".to_string(),
            "fallback" => "Fallback".to_string(),
            "load-balance" => "LoadBalance".to_string(),
            "relay" => "Relay".to_string(),
            _ => raw_type.to_string(),
        };

        let include_all = g
            .get("include-all")
            .and_then(|v| v.as_bool())
            .unwrap_or(false);
        let include_all_providers = g
            .get("include-all-providers")
            .and_then(|v| v.as_bool())
            .unwrap_or(false);
        let include_all_proxies = g
            .get("include-all-proxies")
            .and_then(|v| v.as_bool())
            .unwrap_or(false);

        let mut candidates: Vec<String> = Vec::new();
        if include_all || include_all_providers {
            for plist in providers_map.values() {
                candidates.extend(plist.iter().cloned());
            }
        } else if let Some(use_arr) = g.get("use").and_then(|v| v.as_array()) {
            for u in use_arr {
                if let Some(pname) = u.as_str() {
                    if let Some(plist) = providers_map.get(pname) {
                        candidates.extend(plist.iter().cloned());
                    }
                }
            }
        }
        if include_all || include_all_proxies {
            candidates.extend(inline_names.iter().cloned());
        }

        let inc_re = compile_proxy_filter(g.get("filter").and_then(|v| v.as_str()));
        let exc_re = compile_proxy_filter(g.get("exclude-filter").and_then(|v| v.as_str()));
        let exclude_types: Vec<String> = g
            .get("exclude-type")
            .and_then(|v| v.as_str())
            .map(|s| {
                s.split('|')
                    .map(|p| p.trim().to_ascii_lowercase())
                    .filter(|p| !p.is_empty())
                    .collect()
            })
            .unwrap_or_default();

        let mut seen: HashSet<String> = HashSet::new();
        let mut all: Vec<String> = Vec::new();

        if let Some(explicit) = g.get("proxies").and_then(|v| v.as_array()) {
            for item in explicit {
                if let Some(cname) = item.as_str() {
                    if cname != name
                        && available.contains(cname)
                        && seen.insert(cname.to_string())
                    {
                        all.push(cname.to_string());
                    }
                }
            }
        }

        for cand in candidates {
            if cand == name || !available.contains(&cand) {
                continue;
            }
            if let Some(ref re) = inc_re {
                if !re.is_match(&cand) {
                    continue;
                }
            }
            if let Some(ref re) = exc_re {
                if re.is_match(&cand) {
                    continue;
                }
            }
            if !exclude_types.is_empty() {
                let ctype = nodes_map
                    .get(&cand)
                    .map(|n| n.node_type.to_ascii_lowercase())
                    .unwrap_or_default();
                if exclude_types.iter().any(|et| et == &ctype) {
                    continue;
                }
            }
            if seen.insert(cand.clone()) {
                all.push(cand);
            }
        }

        let now = selected
            .get(&name)
            .filter(|sel| all.iter().any(|x| x == *sel))
            .cloned()
            .or_else(|| all.first().cloned())
            .unwrap_or_default();

        let hidden = g.get("hidden").and_then(|v| v.as_bool()).unwrap_or(false);
        let icon = g
            .get("icon")
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(String::from);

        groups.push(ProxyGroup {
            name,
            group_type,
            now,
            all,
            icon,
            hidden,
        });
    }

    if !has_global && (!group_names.is_empty() || !real_names.is_empty()) {
        let mut all: Vec<String> = Vec::new();
        let mut seen = HashSet::new();
        for n in group_names.into_iter().chain(real_names) {
            if seen.insert(n.clone()) {
                all.push(n);
            }
        }
        if seen.insert("DIRECT".to_string()) {
            all.push("DIRECT".to_string());
        }
        let now = selected
            .get("GLOBAL")
            .filter(|sel| all.iter().any(|x| x == *sel))
            .cloned()
            .or_else(|| all.first().cloned())
            .unwrap_or_else(|| "DIRECT".to_string());
        groups.push(ProxyGroup {
            name: "GLOBAL".to_string(),
            group_type: "Selector".to_string(),
            now,
            all,
            icon: None,
            hidden: false,
        });
    }

    let nodes: Vec<ProxyNode> = nodes_map.into_values().collect();
    (groups, nodes)
}
