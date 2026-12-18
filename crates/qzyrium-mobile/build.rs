fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    let target_os = std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    let target_arch = std::env::var("CARGO_CFG_TARGET_ARCH").unwrap_or_default();

    // Android 15+ (API 35) 16 KB page-size compatibility requires 16 KB ELF LOAD segment
    // alignment (0x4000) for 64-bit Android shared libraries (arm64-v8a and x86_64).
    if target_os == "android" && matches!(target_arch.as_str(), "aarch64" | "x86_64") {
        println!("cargo:rustc-cdylib-link-arg=-Wl,-z,max-page-size=16384");
        println!("cargo:rustc-cdylib-link-arg=-Wl,-z,common-page-size=16384");
    }
}
