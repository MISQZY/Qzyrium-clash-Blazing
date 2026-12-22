//! Shared default constants across `qzyrium-core` modules to avoid drift.

pub const DEFAULT_FALLBACK_DNS: &str = "77.88.8.8";
pub const DEFAULT_GH_MIRROR: &str = "https://ghfast.top";
pub const DEFAULT_MIXED_PORT: u16 = 7895;
pub const DEFAULT_CONTROLLER_PORT: u16 = 9095;
pub const MAX_OFFLINE_PROVIDER_BYTES: u64 = 8 * 1024 * 1024;
