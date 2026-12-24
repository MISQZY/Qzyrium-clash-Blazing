//! Localization engine loading all 10 QzyriumVPN message namespaces for `en` and `ru`,
//! plus custom localization pack overrides.

use crate::assets::EmbeddedAssets;
use gpui::{App, Global};

use std::collections::HashMap;
use std::sync::Arc;

const NAMESPACES: &[&str] = &[
    "app",
    "common",
    "connections",
    "dashboard",
    "logs",
    "networksettings",
    "profileconfig",
    "profiles",
    "proxies",
    "rules",
];

#[derive(Debug, Clone)]
pub struct I18n {
    pub locale: String,
    en: Arc<HashMap<String, HashMap<String, String>>>,
    ru: Arc<HashMap<String, HashMap<String, String>>>,
    custom: Arc<HashMap<String, HashMap<String, String>>>,
}

impl Global for I18n {}

type Catalog = HashMap<String, HashMap<String, qzyrium_core::models::LocalizationMessage>>;

fn catalog(lang: &str) -> Catalog {
    NAMESPACES
        .iter()
        .filter_map(|ns| {
            let file = EmbeddedAssets::get(&format!("locales/{lang}/{ns}.json"))?;
            Some((ns.to_string(), serde_json::from_slice(&file.data).ok()?))
        })
        .collect()
}

pub fn localization_example(lang: &str) -> String {
    serde_json::to_string_pretty(&serde_json::json!({
        "id": "custom-localization", "name": "Custom localization",
        "locale": lang, "baseLanguage": lang, "messages": catalog_with_shared(lang)
    }))
    .expect("serializable translation catalog")
}

fn flatten(messages: Catalog) -> HashMap<String, HashMap<String, String>> {
    use qzyrium_core::models::LocalizationMessage;
    messages
        .into_iter()
        .map(|(ns, messages)| {
            let mut entries = HashMap::new();
            for (key, message) in messages {
                match message {
                    LocalizationMessage::Text(text) => {
                        entries.insert(key, text);
                    }
                    LocalizationMessage::Plural(forms) => {
                        if let Some(other) = forms
                            .get("other")
                            .or_else(|| forms.get("many"))
                            .or_else(|| forms.get("one"))
                        {
                            entries.insert(key.clone(), other.clone());
                        }
                        for (form, text) in forms {
                            entries.insert(format!("{key}.{form}"), text);
                        }
                    }
                }
            }
            (ns, entries)
        })
        .collect()
}

fn catalog_with_shared(lang: &str) -> Catalog {
    let mut map = catalog(lang);
    if let Some(file) = EmbeddedAssets::get(&format!("locales/shared/{lang}.json")) {
        if let Ok(shared) = serde_json::from_slice(&file.data) {
            map.insert("shared".to_string(), shared);
        }
    }
    map
}

impl I18n {
    pub fn new(locale: &str) -> Self {
        Self {
            locale: locale.to_string(),
            en: Arc::new(flatten(catalog_with_shared("en"))),
            ru: Arc::new(flatten(catalog_with_shared("ru"))),
            custom: Arc::new(HashMap::new()),
        }
    }

    pub fn set_locale(&mut self, locale: &str) {
        self.locale = locale.to_string();
    }

    pub fn set_custom_overrides(&mut self, overrides: Catalog) {
        self.custom = Arc::new(flatten(overrides));
    }

    pub fn has_key(&self, ns: &str, key: &str) -> bool {
        self.en.get(ns).and_then(|m| m.get(key)).is_some()
            || self.ru.get(ns).and_then(|m| m.get(key)).is_some()
    }

    pub fn has_key_in_locale(&self, lang: &str, ns: &str, key: &str) -> bool {
        let table = if lang.starts_with("ru") {
            &self.ru
        } else {
            &self.en
        };
        table.get(ns).and_then(|m| m.get(key)).is_some()
    }

    pub fn t(&self, ns: &str, key: &str) -> String {
        if let Some(v) = self.custom.get(ns).and_then(|m| m.get(key)) {
            return v.clone();
        }
        let primary = if self.locale.starts_with("ru") {
            &self.ru
        } else {
            &self.en
        };
        if let Some(v) = primary.get(ns).and_then(|m| m.get(key)) {
            return v.clone();
        }
        if let Some(v) = self.en.get(ns).and_then(|m| m.get(key)) {
            return v.clone();
        }
        key.to_string()
    }

    pub fn t_args(&self, ns: &str, key: &str, args: &[(&str, &str)]) -> String {
        let mut out = self.t(ns, key);
        for (k, v) in args {
            out = out.replace(&format!("{{{{{}}}}}", k), v);
            out = out.replace(&format!("{{{}}}", k), v);
        }
        out
    }

    pub fn t_plural(&self, ns: &str, key: &str, count: usize) -> String {
        let form = if self.locale.starts_with("ru") {
            let mod100 = count % 100;
            let mod10 = count % 10;
            if mod10 == 1 && mod100 != 11 {
                "one"
            } else if (2..=4).contains(&mod10) && !(12..=14).contains(&mod100) {
                "few"
            } else {
                "many"
            }
        } else if count == 1 {
            "one"
        } else {
            "other"
        };
        let count_s = count.to_string();
        let specific_key = format!("{}.{}", key, form);
        let custom = self.custom.get(ns);
        if custom.is_some_and(|m| m.contains_key(key) && !m.contains_key(&specific_key)) {
            return self.t_args(ns, key, &[("count", &count_s)]);
        }
        if custom.is_some_and(|m| m.contains_key(&specific_key))
            || self.has_key_in_locale(&self.locale, ns, &specific_key)
        {
            self.t_args(ns, &specific_key, &[("count", &count_s)])
        } else {
            self.t_args(ns, key, &[("count", &count_s)])
        }
    }

    pub fn init(cx: &mut App, locale: &str) {
        cx.set_global(Self::new(locale));
    }
}

pub trait ActiveI18n {
    fn i18n(&self) -> &I18n;
    fn locale(&self) -> &str {
        &self.i18n().locale
    }
    fn t(&self, ns: &str, key: &str) -> String {
        self.i18n().t(ns, key)
    }
    fn t_args(&self, ns: &str, key: &str, args: &[(&str, &str)]) -> String {
        self.i18n().t_args(ns, key, args)
    }
    fn t_plural(&self, ns: &str, key: &str, count: usize) -> String {
        self.i18n().t_plural(ns, key, count)
    }
}

impl ActiveI18n for App {
    fn i18n(&self) -> &I18n {
        self.global::<I18n>()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use qzyrium_core::CustomLocalizationPack;

    #[test]
    fn examples_include_every_namespace_and_can_be_loaded() {
        for lang in ["ru", "en"] {
            let pack: CustomLocalizationPack =
                serde_json::from_str(&localization_example(lang)).unwrap();
            assert_eq!(pack.base_language, lang);
            for ns in NAMESPACES {
                assert!(!pack.overrides[*ns].is_empty());
            }
        }
    }

    #[test]
    fn has_key_in_locale_checks_each_catalog_independently() {
        let mut i18n = I18n::new("en");
        Arc::make_mut(&mut i18n.en)
            .entry("test_ns".to_string())
            .or_default()
            .insert("only_en".to_string(), "Hello".to_string());
        Arc::make_mut(&mut i18n.ru)
            .entry("test_ns".to_string())
            .or_default()
            .insert("only_ru".to_string(), "Привет".to_string());
        assert!(i18n.has_key_in_locale("en", "test_ns", "only_en"));
        assert!(!i18n.has_key_in_locale("ru", "test_ns", "only_en"));
        assert!(i18n.has_key_in_locale("ru", "test_ns", "only_ru"));
        assert!(!i18n.has_key_in_locale("en", "test_ns", "only_ru"));
        assert!(i18n.has_key("test_ns", "only_en"));
        assert!(i18n.has_key("test_ns", "only_ru"));
    }

    #[test]
    fn original_and_legacy_translations_fall_back_to_base_language() {
        let mut i18n = I18n::new("ru");
        let fallback = i18n.t("networksettings", "language");
        for key in ["messages", "overrides"] {
            let pack: CustomLocalizationPack = serde_json::from_value(serde_json::json!({
                "id":"test", "name":"Test", "baseLanguage":"ru",
                (key): {"app":{"title":"Title","items":{"one":"single","few":"few","other":"other"}}}
            })).unwrap();
            i18n.set_custom_overrides(pack.overrides);
            assert_eq!(i18n.t("app", "title"), "Title");
            assert_eq!(i18n.t_plural("app", "items", 2), "few");
            assert_eq!(i18n.t_plural("app", "items", 12), "other");
            assert_eq!(i18n.t("networksettings", "language"), fallback);
        }
    }
}
