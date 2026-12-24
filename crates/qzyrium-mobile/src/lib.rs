//! Mobile adapter and JNI bridge for Android

// Mobile shared libraries rely on `catch_unwind` at JNI boundaries.
// Building with `panic = "abort"` (e.g. `--release` instead of `--profile mobile-release`)
// silently turns any Rust panic into SIGABRT in the host app.
#[cfg(all(panic = "abort", target_os = "android"))]
compile_error!(
    "qzyrium-mobile must be built with panic = \"unwind\" (use --profile mobile-release)"
);

pub mod android;
pub mod bridge;
pub mod process_fd;
