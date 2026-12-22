//! Mobile adapter and FFI bridge for Android and iOS

// Mobile shared/static libraries rely on `catch_unwind` at FFI/JNI boundaries.
// Building with `panic = "abort"` (e.g. `--release` instead of `--profile mobile-release`)
// silently turns any Rust panic into SIGABRT in the host app.
#[cfg(all(panic = "abort", any(target_os = "android", target_os = "ios")))]
compile_error!(
    "qzyrium-mobile must be built with panic = \"unwind\" (use --profile mobile-release)"
);

pub mod android;
pub mod bridge;
pub mod process_fd;
#[cfg(not(target_os = "android"))]
pub mod ios;

#[cfg(not(target_os = "android"))]
pub use ios::*;
