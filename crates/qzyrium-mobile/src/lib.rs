//! Mobile adapter and FFI bridge for Android and iOS

pub mod android;
pub mod bridge;
#[cfg(not(target_os = "android"))]
pub mod ios;

#[cfg(not(target_os = "android"))]
pub use ios::*;
