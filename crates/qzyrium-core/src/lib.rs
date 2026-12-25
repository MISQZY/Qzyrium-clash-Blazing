//! Qzyrium Core Library
//! Platform-agnostic VPN, Mihomo client, subscription, GeoIP, rule editor, backup & updater engine.

pub mod api_client;
pub mod atomic;
pub mod background;
pub mod backup;
pub mod config_builder;
pub mod constants;
pub mod converter;
pub mod error_i18n;
pub mod geo;
pub mod log_format;
pub mod models;
pub mod net;
pub mod pac;
pub mod process;
pub mod profile_manager;
pub mod qr;
pub mod rule_editor;
pub mod service_check;
pub mod settings;
pub mod themes;
pub mod updater;

pub use api_client::MihomoApiClient;
#[cfg(feature = "image-sanitize")]
pub use background::{
    background_url_cache_path, download_and_sanitize_background, sanitize_background_image_bytes,
    validate_background_url,
};
#[cfg(not(feature = "image-sanitize"))]
pub use background::{background_url_cache_path, validate_background_url};
pub use config_builder::{parse_yaml_to_json, ActiveConfigBuilder};
pub use converter::{
    compute_hwid_header, compute_subscription_health, convert_subscription,
    convert_subscription_with_options, download_emoji_svg, download_profile_logo, emoji_cache_path,
    is_deep_link_url, is_probable_subscription_url, logo_cache_path, parse_clash_deep_link,
    parse_metadata, parse_offline_proxies, parse_proxy_uri, split_emoji_segments,
    SubscriptionConvertOptions, SubscriptionMetadata, DEEP_LINK_SCHEMES,
};
pub use models::*;
pub use profile_manager::{fetch_remote_subscription, ProfileFetchOptions, ProfileManager};
pub use settings::{
    SettingService, DEFAULT_CONTROLLER_PORT, DEFAULT_DELAY_TEST_URL, DEFAULT_MIXED_PORT,
    DEFAULT_SUBSCRIPTION_USER_AGENT, DEFAULT_SYSPROXY_BYPASS,
};
pub use themes::{
    active_seasonal_theme_on, active_seasonal_theme_today, is_seasonal_theme_id,
    seasonal_theme_by_id, CustomLocalizationStore, CustomThemePack, MonthDay, SeasonalEffect,
    SeasonalThemeSpec, ThemeStore, AUTUMN_THEME, AUTUMN_THEME_ID, HALLOWEEN_THEME,
    HALLOWEEN_THEME_ID, NEW_YEAR_THEME, NEW_YEAR_THEME_ID, SEASONAL_THEMES, SPRING_BLOSSOM_THEME,
    SPRING_BLOSSOM_THEME_ID, SUMMER_SOLSTICE_THEME, SUMMER_SOLSTICE_THEME_ID, VALENTINES_THEME,
    VALENTINES_THEME_ID,
};
pub use updater::AppReleaseTarget;

pub fn core_version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}
