//! Localization engine loading all 10 QzyriumVPN message namespaces for `en` and `ru`,
//! plus custom localization pack overrides.

use crate::assets::EmbeddedAssets;
use gpui::{App, Global};
use serde_json::Value;
use std::collections::HashMap;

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
    en: HashMap<String, HashMap<String, String>>,
    ru: HashMap<String, HashMap<String, String>>,
    custom: HashMap<String, HashMap<String, String>>,
}

impl Global for I18n {}

fn load_locale_dir(lang: &str) -> HashMap<String, HashMap<String, String>> {
    let mut map = HashMap::new();
    for ns in NAMESPACES {
        let path = format!("locales/{}/{}.json", lang, ns);
        if let Some(file) = EmbeddedAssets::get(&path) {
            if let Ok(Value::Object(obj)) = serde_json::from_slice::<Value>(&file.data) {
                let mut entries = HashMap::new();
                for (k, v) in obj {
                    if let Some(s) = v.as_str() {
                        entries.insert(k, s.to_string());
                    } else if let Some(plural_obj) = v.as_object() {
                        if let Some(other) = plural_obj
                            .get("other")
                            .or_else(|| plural_obj.get("many"))
                            .or_else(|| plural_obj.get("one"))
                            .and_then(|x| x.as_str())
                        {
                            entries.insert(k.clone(), other.to_string());
                        }
                        for (form, val) in plural_obj {
                            if let Some(s) = val.as_str() {
                                entries.insert(format!("{}.{}", k, form), s.to_string());
                            }
                        }
                    }
                }
                map.insert((*ns).to_string(), entries);
            }
        }
    }
    map
}

impl I18n {
    pub fn new(locale: &str) -> Self {
        Self {
            locale: locale.to_string(),
            en: load_locale_dir("en"),
            ru: load_locale_dir("ru"),
            custom: HashMap::new(),
        }
    }

    pub fn set_locale(&mut self, locale: &str) {
        self.locale = locale.to_string();
    }

    pub fn set_custom_overrides(&mut self, overrides: HashMap<String, HashMap<String, String>>) {
        self.custom = overrides;
    }

    pub fn has_key(&self, ns: &str, key: &str) -> bool {
        self.en.get(ns).and_then(|m| m.get(key)).is_some()
            || self.ru.get(ns).and_then(|m| m.get(key)).is_some()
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
        if self.has_key(ns, &specific_key) {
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
