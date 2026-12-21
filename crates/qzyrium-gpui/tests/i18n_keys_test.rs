use qzyrium_gpui::I18n;
use std::fs;
use std::path::Path;

fn collect_rs_files(dir: &Path, out: &mut Vec<std::path::PathBuf>) {
    if let Ok(entries) = fs::read_dir(dir) {
        for entry in entries.flatten() {
            let p = entry.path();
            if p.is_dir() {
                collect_rs_files(&p, out);
            } else if p.extension().and_then(|e| e.to_str()) == Some("rs") {
                out.push(p);
            }
        }
    }
}

/// Scans every `.t("ns", "key")` and `.t_args("ns", "key", ...)` call across `crates/qzyrium-gpui/src`
/// and verifies that 100% of referenced translation keys exist in both English and Russian i18n catalogs.
#[test]
fn test_all_i18n_keys_exist() {
    let i18n = I18n::new("en");
    let src_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut files = Vec::new();
    collect_rs_files(&src_dir, &mut files);
    assert!(!files.is_empty());

    let mut missing = Vec::new();
    for file in files {
        let content = fs::read_to_string(&file).unwrap_or_default();
        let bytes = content.as_bytes();
        for needle in ["cx.t(\"", "cx.t_args(\"", "i18n.t(\"", "i18n.t_args(\""] {
            let mut pos = 0;
            while let Some(idx) = content[pos..].find(needle) {
                let start = pos + idx + needle.len();
                let rest = &content[start..];
                if let Some(ns_end) = rest.find('"') {
                    let ns = &rest[..ns_end];
                    let after_ns = rest[ns_end + 1..].trim_start();
                    if let Some(after_comma) = after_ns.strip_prefix(',') {
                        let after_comma = after_comma.trim_start();
                        if let Some(after_quote) = after_comma.strip_prefix('"') {
                            if let Some(key_end) = after_quote.find('"') {
                                let key = &after_quote[..key_end];
                                // Skip synthetic test key in i18n.rs unit test
                                if file.ends_with("i18n.rs") && ns == "app" && key == "title" {
                                    pos = start.min(bytes.len());
                                    continue;
                                }
                                if !i18n.has_key_in_locale("en", ns, key) {
                                    missing.push(format!(
                                        "{}: missing in en: {}:{}",
                                        file.display(),
                                        ns,
                                        key
                                    ));
                                }
                                if !i18n.has_key_in_locale("ru", ns, key) {
                                    missing.push(format!(
                                        "{}: missing in ru: {}:{}",
                                        file.display(),
                                        ns,
                                        key
                                    ));
                                }
                            }
                        }
                    }
                }
                pos = start.min(bytes.len());
            }
        }
    }

    assert!(
        missing.is_empty(),
        "Missing i18n keys found:\n{}",
        missing.join("\n")
    );
}
