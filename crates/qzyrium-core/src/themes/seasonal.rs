//! Optional date-driven seasonal (event) themes with highest resolution priority.
//!
//! Each [`SeasonalThemeSpec`] defines an inclusive calendar window (`start`..=`end`, supporting
//! cross-year wrap-around such as `01.12`..=`31.01`), a curated semantic token palette, and an
//! optional UI visual effect (such as falling snow). Adding future seasonal events only requires
//! appending an entry to [`SEASONAL_THEMES`].

use super::CustomThemePack;
use chrono::Datelike;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// Inclusive calendar day (`month`: `1..=12`, `day`: `1..=31`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct MonthDay {
    pub month: u8,
    pub day: u8,
}

impl MonthDay {
    pub const fn new(month: u8, day: u8) -> Self {
        Self { month, day }
    }

    /// Returns `true` if `self` represents a valid calendar month/day (allowing Feb 29).
    pub const fn is_valid(self) -> bool {
        let max_day = match self.month {
            1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
            4 | 6 | 9 | 11 => 30,
            2 => 29,
            _ => 0,
        };
        self.day >= 1 && self.day <= max_day
    }

    const fn ordinal_key(self) -> u16 {
        (self.month as u16) * 100 + (self.day as u16)
    }

    /// Inclusive calendar window check. Handles cross-year wrap-around windows such as
    /// December 1 (`12-01`) through January 31 (`01-31`).
    pub const fn is_in_range(self, start: MonthDay, end: MonthDay) -> bool {
        if !self.is_valid() || !start.is_valid() || !end.is_valid() {
            return false;
        }
        let cur = self.ordinal_key();
        let s = start.ordinal_key();
        let e = end.ordinal_key();
        if s <= e {
            cur >= s && cur <= e
        } else {
            cur >= s || cur <= e
        }
    }

    /// Local system calendar month and day.
    pub fn today() -> Self {
        let now = chrono::Local::now().date_naive();
        Self {
            month: now.month() as u8,
            day: now.day() as u8,
        }
    }
}

/// Optional ambient UI overlay effect bundled with a seasonal theme.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum SeasonalEffect {
    Snow,
    Hearts,
    Sakura,
    Fireflies,
    Leaves,
    Spooky,
}

/// Static specification of a built-in seasonal/event theme.
#[derive(Debug, Clone, Copy)]
pub struct SeasonalThemeSpec {
    pub id: &'static str,
    pub name_en: &'static str,
    pub name_ru: &'static str,
    pub greeting_title_en: &'static str,
    pub greeting_title_ru: &'static str,
    pub greeting_body_en: &'static str,
    pub greeting_body_ru: &'static str,
    pub base: &'static str, // "dark" | "light"
    pub start: MonthDay,
    pub end: MonthDay,
    pub effect: Option<SeasonalEffect>,
    pub tokens: &'static [(&'static str, &'static str)],
}

impl SeasonalThemeSpec {
    pub const fn is_active_on(&self, date: MonthDay) -> bool {
        date.is_in_range(self.start, self.end)
    }

    pub fn localized_name(&self, locale: &str) -> &'static str {
        if locale.to_ascii_lowercase().starts_with("ru") {
            self.name_ru
        } else {
            self.name_en
        }
    }

    pub fn localized_greeting(&self, locale: &str) -> (&'static str, &'static str) {
        if locale.to_ascii_lowercase().starts_with("ru") {
            (self.greeting_title_ru, self.greeting_body_ru)
        } else {
            (self.greeting_title_en, self.greeting_body_en)
        }
    }

    /// Stable per-season dismissal key (e.g. `"seasonal-new-year-2026"`).
    /// Cross-year windows (like Dec 1 – Jan 31) share a single season year so dismissing in
    /// December stays dismissed through January, then greets fresh next December.
    pub fn season_dismiss_key(&self, year: i32, month: u8) -> String {
        let season_year = if self.start.month > self.end.month && month <= self.end.month {
            year - 1
        } else {
            year
        };
        format!("{}-{season_year}", self.id)
    }

    pub fn current_dismiss_key(&self) -> String {
        let now = chrono::Local::now().date_naive();
        self.season_dismiss_key(now.year(), now.month() as u8)
    }

    pub fn date_range_label(&self, locale: &str) -> String {
        if locale.to_ascii_lowercase().starts_with("ru") {
            format!(
                "{:02}.{:02}–{:02}.{:02}",
                self.start.day, self.start.month, self.end.day, self.end.month
            )
        } else {
            format!(
                "{} {} – {} {}",
                month_short_en(self.start.month),
                self.start.day,
                month_short_en(self.end.month),
                self.end.day
            )
        }
    }

    pub fn to_pack(&self) -> CustomThemePack {
        let mut tokens = HashMap::with_capacity(self.tokens.len());
        for &(k, v) in self.tokens {
            tokens.insert(k.to_string(), v.to_string());
        }
        CustomThemePack {
            id: self.id.to_string(),
            name: self.name_en.to_string(),
            base: self.base.to_string(),
            tokens,
        }
    }
}

const fn month_short_en(month: u8) -> &'static str {
    match month {
        1 => "Jan",
        2 => "Feb",
        3 => "Mar",
        4 => "Apr",
        5 => "May",
        6 => "Jun",
        7 => "Jul",
        8 => "Aug",
        9 => "Sep",
        10 => "Oct",
        11 => "Nov",
        12 => "Dec",
        _ => "?",
    }
}

pub const NEW_YEAR_THEME_ID: &str = "seasonal-new-year";
pub const VALENTINES_THEME_ID: &str = "seasonal-valentines";
pub const SPRING_BLOSSOM_THEME_ID: &str = "seasonal-spring-blossom";
pub const SUMMER_SOLSTICE_THEME_ID: &str = "seasonal-summer-solstice";
pub const AUTUMN_THEME_ID: &str = "seasonal-autumn";
pub const HALLOWEEN_THEME_ID: &str = "seasonal-halloween";

const NEW_YEAR_TOKENS: &[(&str, &str)] = &[
    ("--background", "#0a111d"),
    ("--foreground", "#eef5ff"),
    ("--card", "#111b2b"),
    ("--popover", "#152236"),
    ("--primary", "#56ccf2"),
    ("--primary-foreground", "#061522"),
    ("--secondary", "#1a2940"),
    ("--muted", "#152235"),
    ("--muted-foreground", "#93acc8"),
    ("--accent", "#17344d"),
    ("--accent-foreground", "#bae6fd"),
    ("--border", "#243650"),
    ("--input", "#293e5c"),
    ("--sidebar", "#080e18"),
    ("--sidebar-accent", "#132033"),
    ("--success", "#34d399"),
    ("--warning", "#fbbf24"),
    ("--destructive", "#f87171"),
    ("--info", "#7dd3fc"),
    ("--radius", "10px"),
];

const VALENTINES_TOKENS: &[(&str, &str)] = &[
    ("--background", "#140b12"),
    ("--foreground", "#fdf2f8"),
    ("--card", "#1f111c"),
    ("--popover", "#261522"),
    ("--primary", "#f472b6"),
    ("--primary-foreground", "#1f0714"),
    ("--secondary", "#2d1828"),
    ("--muted", "#251421"),
    ("--muted-foreground", "#c79eb8"),
    ("--accent", "#3b1a30"),
    ("--accent-foreground", "#fbcfe8"),
    ("--border", "#44223a"),
    ("--input", "#4d2742"),
    ("--sidebar", "#0f080e"),
    ("--sidebar-accent", "#23131f"),
    ("--success", "#34d399"),
    ("--warning", "#fbbf24"),
    ("--destructive", "#fb7185"),
    ("--info", "#e879f9"),
    ("--radius", "10px"),
];

const SPRING_BLOSSOM_TOKENS: &[(&str, &str)] = &[
    ("--background", "#0f0d18"),
    ("--foreground", "#f5f0ff"),
    ("--card", "#181426"),
    ("--popover", "#1f1a31"),
    ("--primary", "#f9a8d4"),
    ("--primary-foreground", "#1c0b16"),
    ("--secondary", "#251f38"),
    ("--muted", "#1e192e"),
    ("--muted-foreground", "#b4a7cc"),
    ("--accent", "#32223d"),
    ("--accent-foreground", "#fce7f3"),
    ("--border", "#362c4f"),
    ("--input", "#3f335c"),
    ("--sidebar", "#0b0912"),
    ("--sidebar-accent", "#1b162a"),
    ("--success", "#34d399"),
    ("--warning", "#fcd34d"),
    ("--destructive", "#fb7185"),
    ("--info", "#c4b5fd"),
    ("--radius", "10px"),
];

const SUMMER_SOLSTICE_TOKENS: &[(&str, &str)] = &[
    ("--background", "#091311"),
    ("--foreground", "#ecfdf5"),
    ("--card", "#10201d"),
    ("--popover", "#152a26"),
    ("--primary", "#2dd4bf"),
    ("--primary-foreground", "#041a17"),
    ("--secondary", "#18312c"),
    ("--muted", "#132622"),
    ("--muted-foreground", "#8eb8ae"),
    ("--accent", "#173832"),
    ("--accent-foreground", "#99f6e4"),
    ("--border", "#22423b"),
    ("--input", "#284d45"),
    ("--sidebar", "#070e0d"),
    ("--sidebar-accent", "#122320"),
    ("--success", "#4ade80"),
    ("--warning", "#fbbf24"),
    ("--destructive", "#f87171"),
    ("--info", "#38bdf8"),
    ("--radius", "10px"),
];

const AUTUMN_TOKENS: &[(&str, &str)] = &[
    ("--background", "#140f0c"),
    ("--foreground", "#fef3e8"),
    ("--card", "#1f1712"),
    ("--popover", "#281e18"),
    ("--primary", "#f59e0b"),
    ("--primary-foreground", "#1c0e02"),
    ("--secondary", "#2e221b"),
    ("--muted", "#251c16"),
    ("--muted-foreground", "#bfa690"),
    ("--accent", "#3b2718"),
    ("--accent-foreground", "#fde68a"),
    ("--border", "#443225"),
    ("--input", "#503b2c"),
    ("--sidebar", "#0f0b09"),
    ("--sidebar-accent", "#231a14"),
    ("--success", "#4ade80"),
    ("--warning", "#fbbf24"),
    ("--destructive", "#ef4444"),
    ("--info", "#fb923c"),
    ("--radius", "10px"),
];

const HALLOWEEN_TOKENS: &[(&str, &str)] = &[
    ("--background", "#100b17"),
    ("--foreground", "#f5f0ff"),
    ("--card", "#191224"),
    ("--popover", "#211730"),
    ("--primary", "#fb923c"),
    ("--primary-foreground", "#1d0c02"),
    ("--secondary", "#261b38"),
    ("--muted", "#1f162e"),
    ("--muted-foreground", "#afa0c9"),
    ("--accent", "#341f4a"),
    ("--accent-foreground", "#fed7aa"),
    ("--border", "#3a2954"),
    ("--input", "#443163"),
    ("--sidebar", "#0b0711"),
    ("--sidebar-accent", "#1d142b"),
    ("--success", "#4ade80"),
    ("--warning", "#fbbf24"),
    ("--destructive", "#f43f5e"),
    ("--info", "#c084fc"),
    ("--radius", "10px"),
];

pub const NEW_YEAR_THEME: SeasonalThemeSpec = SeasonalThemeSpec {
    id: NEW_YEAR_THEME_ID,
    name_en: "New Year",
    name_ru: "Новогодняя",
    greeting_title_en: "Happy New Year!",
    greeting_title_ru: "С Новым годом!",
    greeting_body_en: "Wishing you fast and steady connections all year.",
    greeting_body_ru: "Пусть год будет быстрым и стабильным!",
    base: "dark",
    start: MonthDay::new(12, 1),
    end: MonthDay::new(1, 31),
    effect: Some(SeasonalEffect::Snow),
    tokens: NEW_YEAR_TOKENS,
};

pub const VALENTINES_THEME: SeasonalThemeSpec = SeasonalThemeSpec {
    id: VALENTINES_THEME_ID,
    name_en: "Valentine's Day",
    name_ru: "День всех влюблённых",
    greeting_title_en: "Happy Valentine's Day!",
    greeting_title_ru: "С Днём влюблённых!",
    greeting_body_en: "Stay close to the ones who matter.",
    greeting_body_ru: "Тёплого дня и близких всегда на связи!",
    base: "dark",
    start: MonthDay::new(2, 12),
    end: MonthDay::new(2, 16),
    effect: Some(SeasonalEffect::Hearts),
    tokens: VALENTINES_TOKENS,
};

pub const SPRING_BLOSSOM_THEME: SeasonalThemeSpec = SeasonalThemeSpec {
    id: SPRING_BLOSSOM_THEME_ID,
    name_en: "Spring Blossom",
    name_ru: "Весеннее цветение",
    greeting_title_en: "Happy Spring!",
    greeting_title_ru: "С весной!",
    greeting_body_en: "Fresh breeze and bright days ahead.",
    greeting_body_ru: "Лёгкого бриза и яркого настроения!",
    base: "dark",
    start: MonthDay::new(3, 20),
    end: MonthDay::new(4, 5),
    effect: Some(SeasonalEffect::Sakura),
    tokens: SPRING_BLOSSOM_TOKENS,
};

pub const SUMMER_SOLSTICE_THEME: SeasonalThemeSpec = SeasonalThemeSpec {
    id: SUMMER_SOLSTICE_THEME_ID,
    name_en: "Summer Solstice",
    name_ru: "Летнее солнцестояние",
    greeting_title_en: "Happy Summer!",
    greeting_title_ru: "С приходом лета!",
    greeting_body_en: "Warm nights and open horizons.",
    greeting_body_ru: "Тёплых вечеров и свободного интернета!",
    base: "dark",
    start: MonthDay::new(6, 20),
    end: MonthDay::new(6, 30),
    effect: Some(SeasonalEffect::Fireflies),
    tokens: SUMMER_SOLSTICE_TOKENS,
};

pub const AUTUMN_THEME: SeasonalThemeSpec = SeasonalThemeSpec {
    id: AUTUMN_THEME_ID,
    name_en: "Golden Autumn",
    name_ru: "Золотая осень",
    greeting_title_en: "Cozy Autumn!",
    greeting_title_ru: "Уютной осени!",
    greeting_body_en: "Warm evenings and smooth tunnels.",
    greeting_body_ru: "Тёплых вечеров и надёжной сети!",
    base: "dark",
    start: MonthDay::new(9, 22),
    end: MonthDay::new(10, 10),
    effect: Some(SeasonalEffect::Leaves),
    tokens: AUTUMN_TOKENS,
};

pub const HALLOWEEN_THEME: SeasonalThemeSpec = SeasonalThemeSpec {
    id: HALLOWEEN_THEME_ID,
    name_en: "Halloween",
    name_ru: "Хэллоуин",
    greeting_title_en: "Happy Halloween!",
    greeting_title_ru: "С Хэллоуином!",
    greeting_body_en: "Zero spooky connection drops tonight.",
    greeting_body_ru: "Никаких призрачных обрывов сети!",
    base: "dark",
    start: MonthDay::new(10, 24),
    end: MonthDay::new(11, 3),
    effect: Some(SeasonalEffect::Spooky),
    tokens: HALLOWEEN_TOKENS,
};

/// Ordered registry of built-in international seasonal themes.
/// Calendar windows are strictly non-overlapping.
pub const SEASONAL_THEMES: &[SeasonalThemeSpec] = &[
    NEW_YEAR_THEME,
    VALENTINES_THEME,
    SPRING_BLOSSOM_THEME,
    SUMMER_SOLSTICE_THEME,
    AUTUMN_THEME,
    HALLOWEEN_THEME,
];

pub fn seasonal_theme_by_id(id: &str) -> Option<&'static SeasonalThemeSpec> {
    SEASONAL_THEMES
        .iter()
        .find(|spec| spec.id.eq_ignore_ascii_case(id))
}

pub fn is_seasonal_theme_id(id: &str) -> bool {
    seasonal_theme_by_id(id).is_some() || id.trim().to_ascii_lowercase().starts_with("seasonal-")
}

/// Returns the active seasonal theme for the given calendar `(month, day)`, if any.
pub fn active_seasonal_theme_on(date: MonthDay) -> Option<&'static SeasonalThemeSpec> {
    SEASONAL_THEMES.iter().find(|spec| spec.is_active_on(date))
}

/// Returns the active seasonal theme for today's local calendar date, if any.
pub fn active_seasonal_theme_today() -> Option<&'static SeasonalThemeSpec> {
    active_seasonal_theme_on(MonthDay::today())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::themes::palette::SemanticPalette;

    #[test]
    fn new_year_window_boundaries_inclusive_and_wraps_year() {
        // Just before Dec 1 -> inactive
        assert!(active_seasonal_theme_on(MonthDay::new(11, 30)).is_none());
        // Dec 1 -> active
        let dec1 = active_seasonal_theme_on(MonthDay::new(12, 1)).expect("Dec 1 active");
        assert_eq!(dec1.id, NEW_YEAR_THEME_ID);
        assert_eq!(dec1.effect, Some(SeasonalEffect::Snow));
        // Mid-December & Dec 31 -> active
        assert_eq!(
            active_seasonal_theme_on(MonthDay::new(12, 25)).map(|s| s.id),
            Some(NEW_YEAR_THEME_ID)
        );
        assert_eq!(
            active_seasonal_theme_on(MonthDay::new(12, 31)).map(|s| s.id),
            Some(NEW_YEAR_THEME_ID)
        );
        // Jan 1 & Jan 31 -> active
        assert_eq!(
            active_seasonal_theme_on(MonthDay::new(1, 1)).map(|s| s.id),
            Some(NEW_YEAR_THEME_ID)
        );
        assert_eq!(
            active_seasonal_theme_on(MonthDay::new(1, 31)).map(|s| s.id),
            Some(NEW_YEAR_THEME_ID)
        );
        // Feb 1 & mid-year -> inactive
        assert!(active_seasonal_theme_on(MonthDay::new(2, 1)).is_none());
        assert!(active_seasonal_theme_on(MonthDay::new(7, 15)).is_none());
    }

    #[test]
    fn non_wrapping_month_day_range_checks() {
        let start = MonthDay::new(10, 25);
        let end = MonthDay::new(11, 3);
        assert!(!MonthDay::new(10, 24).is_in_range(start, end));
        assert!(MonthDay::new(10, 25).is_in_range(start, end));
        assert!(MonthDay::new(10, 31).is_in_range(start, end));
        assert!(MonthDay::new(11, 3).is_in_range(start, end));
        assert!(!MonthDay::new(11, 4).is_in_range(start, end));
        // Invalid calendar dates never match
        assert!(!MonthDay::new(2, 30).is_in_range(MonthDay::new(1, 1), MonthDay::new(12, 31)));
        assert!(!MonthDay::new(0, 1).is_in_range(MonthDay::new(1, 1), MonthDay::new(12, 31)));
    }

    #[test]
    fn seasonal_theme_overrides_all_user_themes_when_enabled() {
        let custom = CustomThemePack {
            id: "my-custom".into(),
            name: "My Custom".into(),
            base: "light".into(),
            tokens: HashMap::from([("--primary".into(), "#db2777".into())]),
        };
        let dec25 = MonthDay::new(12, 25);
        let feb10 = MonthDay::new(2, 10);

        for pref in ["dark", "light", "system", "my-custom"] {
            let p_on = SemanticPalette::resolve_with_seasonal_on(
                pref,
                false,
                std::slice::from_ref(&custom),
                true,
                dec25,
            );
            assert_eq!(p_on.id, NEW_YEAR_THEME_ID);
            assert_eq!(p_on.seasonal_effect, Some(SeasonalEffect::Snow));

            let p_off = SemanticPalette::resolve_with_seasonal_on(
                pref,
                false,
                std::slice::from_ref(&custom),
                false,
                dec25,
            );
            assert_ne!(p_off.id, NEW_YEAR_THEME_ID);
            assert_eq!(p_off.seasonal_effect, None);

            let p_out_of_season = SemanticPalette::resolve_with_seasonal_on(
                pref,
                false,
                std::slice::from_ref(&custom),
                true,
                feb10,
            );
            assert_ne!(p_out_of_season.id, NEW_YEAR_THEME_ID);
            assert_eq!(p_out_of_season.seasonal_effect, None);
        }
    }

    #[test]
    fn seasonal_date_labels_localized() {
        assert_eq!(NEW_YEAR_THEME.localized_name("ru"), "Новогодняя");
        assert_eq!(NEW_YEAR_THEME.localized_name("en"), "New Year");
        assert_eq!(NEW_YEAR_THEME.date_range_label("ru"), "01.12–31.01");
        assert_eq!(NEW_YEAR_THEME.date_range_label("en"), "Dec 1 – Jan 31");
        assert_eq!(HALLOWEEN_THEME.localized_name("ru"), "Хэллоуин");
        assert_eq!(HALLOWEEN_THEME.date_range_label("ru"), "24.10–03.11");
    }

    #[test]
    fn all_seasonal_themes_have_non_overlapping_windows_and_valid_boundaries() {
        // Verify zero overlaps across all 366 valid calendar days (including Feb 29).
        for month in 1..=12u8 {
            for day in 1..=31u8 {
                let md = MonthDay::new(month, day);
                if !md.is_valid() {
                    continue;
                }
                let matches: Vec<&str> = SEASONAL_THEMES
                    .iter()
                    .filter(|s| s.is_active_on(md))
                    .map(|s| s.id)
                    .collect();
                assert!(
                    matches.len() <= 1,
                    "Overlapping seasonal themes on {:02}.{:02}: {:?}",
                    day,
                    month,
                    matches
                );
            }
        }

        // Verify each international theme activates on its exact start/end dates and is inactive outside.
        let checks = [
            (MonthDay::new(2, 11), None),
            (MonthDay::new(2, 12), Some(VALENTINES_THEME_ID)),
            (MonthDay::new(2, 16), Some(VALENTINES_THEME_ID)),
            (MonthDay::new(2, 17), None),
            (MonthDay::new(3, 19), None),
            (MonthDay::new(3, 20), Some(SPRING_BLOSSOM_THEME_ID)),
            (MonthDay::new(4, 5), Some(SPRING_BLOSSOM_THEME_ID)),
            (MonthDay::new(4, 6), None),
            (MonthDay::new(6, 19), None),
            (MonthDay::new(6, 20), Some(SUMMER_SOLSTICE_THEME_ID)),
            (MonthDay::new(6, 30), Some(SUMMER_SOLSTICE_THEME_ID)),
            (MonthDay::new(7, 1), None),
            (MonthDay::new(9, 21), None),
            (MonthDay::new(9, 22), Some(AUTUMN_THEME_ID)),
            (MonthDay::new(10, 10), Some(AUTUMN_THEME_ID)),
            (MonthDay::new(10, 11), None),
            (MonthDay::new(10, 23), None),
            (MonthDay::new(10, 24), Some(HALLOWEEN_THEME_ID)),
            (MonthDay::new(11, 3), Some(HALLOWEEN_THEME_ID)),
            (MonthDay::new(11, 4), None),
        ];
        for (date, expected) in checks {
            assert_eq!(
                active_seasonal_theme_on(date).map(|s| s.id),
                expected,
                "Unexpected seasonal theme on {:02}.{:02}",
                date.day,
                date.month
            );
        }
    }

    #[test]
    fn seasonal_effect_wire_serialization_is_kebab_case() {
        for (eff, expected) in [
            (SeasonalEffect::Snow, "\"snow\""),
            (SeasonalEffect::Hearts, "\"hearts\""),
            (SeasonalEffect::Sakura, "\"sakura\""),
            (SeasonalEffect::Fireflies, "\"fireflies\""),
            (SeasonalEffect::Leaves, "\"leaves\""),
            (SeasonalEffect::Spooky, "\"spooky\""),
        ] {
            let wire = serde_json::to_string(&eff).unwrap();
            assert_eq!(wire, expected);
            let roundtrip: SeasonalEffect = serde_json::from_str(&wire).unwrap();
            assert_eq!(roundtrip, eff);
        }
    }

    #[test]
    fn season_dismiss_key_groups_cross_year_window() {
        assert_eq!(
            NEW_YEAR_THEME.season_dismiss_key(2026, 12),
            "seasonal-new-year-2026"
        );
        assert_eq!(
            NEW_YEAR_THEME.season_dismiss_key(2027, 1),
            "seasonal-new-year-2026"
        );
        assert_eq!(
            NEW_YEAR_THEME.season_dismiss_key(2027, 12),
            "seasonal-new-year-2027"
        );
        assert_eq!(
            HALLOWEEN_THEME.season_dismiss_key(2026, 10),
            "seasonal-halloween-2026"
        );
        let (title_ru, body_ru) = HALLOWEEN_THEME.localized_greeting("ru");
        let (title_en, body_en) = HALLOWEEN_THEME.localized_greeting("en");
        assert!(!title_ru.is_empty() && !body_ru.is_empty());
        assert!(!title_en.is_empty() && !body_en.is_empty());
    }
}
