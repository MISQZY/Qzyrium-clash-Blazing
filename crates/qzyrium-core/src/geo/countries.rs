use std::collections::HashMap;
use std::sync::OnceLock;

const COUNTRY_CENTERS_JSON: &str = include_str!("../../assets/country-centers.json");

static COUNTRY_CENTERS: OnceLock<HashMap<String, (f32, f32)>> = OnceLock::new();

fn country_centers() -> &'static HashMap<String, (f32, f32)> {
    COUNTRY_CENTERS.get_or_init(|| {
        let parsed: HashMap<String, [f32; 2]> =
            serde_json::from_str(COUNTRY_CENTERS_JSON).unwrap_or_default();
        // country-centers.json is [lon, lat]; store as (lat, lon)
        parsed
            .into_iter()
            .map(|(code, pair)| (code.to_ascii_uppercase(), (pair[1], pair[0])))
            .collect()
    })
}

pub fn lookup_country_center(code: &str) -> Option<(f32, f32)> {
    let up = code.trim().to_ascii_uppercase();
    country_centers().get(&up).copied()
}

const COUNTRY_KEYWORD_PATTERNS: &[(&[&str], &str)] = &[
    (
        &["GERMANY", "FRANKFURT", "BERLIN", "MUNICH", "ГЕРМАН"],
        "DE",
    ),
    (&["NETHERLANDS", "AMSTERDAM", "HOLLAND", "НИДЕРЛАНД"], "NL"),
    (
        &[
            "UNITED STATES",
            "USA",
            "NEW YORK",
            "LOS ANGELES",
            "DALLAS",
            "MIAMI",
            "SEATTLE",
            "ASHBURN",
            "США",
        ],
        "US",
    ),
    (&["UNITED KINGDOM", "LONDON", "BRITAIN", "ВЕЛИКОБРИТ"], "GB"),
    (&["FINLAND", "HELSINKI", "ФИНЛЯНД"], "FI"),
    (&["SWEDEN", "STOCKHOLM", "ШВЕЦ"], "SE"),
    (&["NORWAY", "OSLO", "НОРВЕГ"], "NO"),
    (&["FRANCE", "PARIS", "ФРАНЦ"], "FR"),
    (&["SINGAPORE", "СИНГАПУР"], "SG"),
    (&["JAPAN", "TOKYO", "OSAKA", "ЯПОН"], "JP"),
    (&["HONG KONG", "ГОНКОНГ"], "HK"),
    (&["KOREA", "SEOUL", "КОРЕ"], "KR"),
    (&["TURKEY", "ISTANBUL", "ТУРЦ"], "TR"),
    (&["POLAND", "WARSAW", "ПОЛЬШ"], "PL"),
    (&["SWITZERLAND", "ZURICH", "ШВЕЙЦАР"], "CH"),
    (&["AUSTRIA", "VIENNA", "АВСТР"], "AT"),
    (&["CANADA", "TORONTO", "MONTREAL", "КАНАД"], "CA"),
    (&["ESTONIA", "TALLINN", "ЭСТОН"], "EE"),
    (&["LATVIA", "RIGA", "ЛАТВ"], "LV"),
    (&["LITHUANIA", "VILNIUS", "ЛИТВ"], "LT"),
    (&["CZECH", "PRAGUE", "ЧЕХ"], "CZ"),
    (&["ITALY", "MILAN", "ROME", "ИТАЛ"], "IT"),
    (&["SPAIN", "MADRID", "ИСПАНИ"], "ES"),
    (&["KAZAKHSTAN", "ALMATY", "КАЗАХСТАН"], "KZ"),
    (&["RUSSIA", "MOSCOW", "SPB", "РОССИ"], "RU"),
    (&["UKRAINE", "KYIV", "УКРАИН"], "UA"),
    (&["UNITED ARAB EMIRATES", "DUBAI", "ОАЭ"], "AE"),
    (&["ISRAEL", "TEL AVIV", "ИЗРАИЛ"], "IL"),
    (&["INDIA", "MUMBAI", "ИНДИ"], "IN"),
    (&["AUSTRALIA", "SYDNEY", "АВСТРАЛ"], "AU"),
    (&["BRAZIL", "SAO PAULO", "БРАЗИЛ"], "BR"),
    (&["TAIWAN", "TAIPEI", "ТАЙВАН"], "TW"),
    (&["VIETNAM", "ВЬЕТНАМ"], "VN"),
    (&["THAILAND", "BANGKOK", "ТАИЛАНД"], "TH"),
    (&["ROMANIA", "BUCHAREST", "РУМЫН"], "RO"),
    (&["BULGARIA", "SOFIA", "БОЛГАР"], "BG"),
    (&["IRELAND", "DUBLIN", "ИРЛАНД"], "IE"),
    (&["BELGIUM", "BRUSSELS", "БЕЛЬГ"], "BE"),
    (&["DENMARK", "COPENHAGEN", "ДАНИ"], "DK"),
    (&["PORTUGAL", "LISBON", "ПОРТУГАЛ"], "PT"),
    (&["HUNGARY", "BUDAPEST", "ВЕНГР"], "HU"),
    (&["SERBIA", "BELGRADE", "СЕРБ"], "RS"),
    (&["MOLDOVA", "МОЛДОВ"], "MD"),
    (&["GEORGIA", "TBILISI", "ГРУЗ"], "GE"),
    (&["ARMENIA", "YEREVAN", "АРМЕН"], "AM"),
];

const ISO2_STOP_TOKENS: &[&str] = &[
    "V2", "SS", "IP", "WS", "H2", "UP", "OK", "NO", "ON", "TV", "AI", "IN", "AT", "TO", "BY", "IS",
    "IT", "MY", "ME", "AM", "DO", "ID", "BE", "SO", "OR", "AS", "OF", "IF", "AN", "GO",
];

/// Extract ISO-2 country code from regional indicator flag emoji (e.g. 🇩🇪 -> DE) or proxy name keywords.
/// Uses pre-lowercased patterns with zero inner-loop heap allocations.
pub fn guess_country_from_name(name: &str) -> Option<String> {
    use unicode_segmentation::UnicodeSegmentation;
    if name
        .chars()
        .any(|c| ('\u{1f1e6}'..='\u{1f1ff}').contains(&c))
    {
        for code in name.graphemes(true).filter_map(crate::converter::flag_code) {
            if lookup_country_center(&code).is_some() {
                return Some(code);
            }
        }
    }

    // 2. Check common country / city keywords (case-insensitive via single uppercase pass)
    let upper = name.to_uppercase();
    for (keys, code) in COUNTRY_KEYWORD_PATTERNS {
        if keys.iter().any(|k| upper.contains(k)) {
            return Some((*code).to_string());
        }
    }

    // 3. Check standalone ISO-2 tokens like "DE-1", "[NL]", "US 01"
    for token in upper.split(|c: char| !c.is_ascii_alphanumeric()) {
        if token.len() == 2
            && lookup_country_center(token).is_some()
            && !ISO2_STOP_TOKENS.contains(&token)
        {
            return Some(token.to_string());
        }
    }
    None
}
