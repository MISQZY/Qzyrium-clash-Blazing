//! Mobile adapter and FFI bridge for Android and iOS

pub mod android;
pub mod bridge;
pub mod ios;

pub use ios::*;
