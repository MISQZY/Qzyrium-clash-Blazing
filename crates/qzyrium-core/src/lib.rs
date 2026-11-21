//! Qzyrium Core Library
//! Platform-agnostic VPN, Mihomo client, and subscription management engine.

pub mod api_client;
pub mod config_builder;
pub mod converter;
pub mod models;
pub mod profile_manager;
pub mod settings;
pub mod traits;

pub use api_client::MihomoApiClient;
pub use config_builder::ActiveConfigBuilder;
pub use converter::{convert_subscription, parse_metadata, parse_proxy_uri, SubscriptionMetadata};
pub use models::*;
pub use profile_manager::ProfileManager;
pub use settings::SettingService;
pub use traits::{SysProxyDriver, VpnTunnelDriver};

pub fn core_version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}
