#[cfg(windows)]
fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=Cargo.toml");
    println!("cargo:rerun-if-changed=../../resources/icon.ico");

    let pkg_ver = env!("CARGO_PKG_VERSION");
    let mut res = winres::WindowsResource::new();
    res.set_icon("../../resources/icon.ico");
    res.set("ProductName", "Qzyrium - Clash (Blaze)");
    res.set("FileDescription", "Qzyrium - Clash (Blaze)");
    res.set("CompanyName", "MISQZY");
    res.set("LegalCopyright", "Copyright (C) 2026 MISQZY");
    res.set("InternalName", "Qzyrium - Clash (Blaze)");
    res.set("OriginalFilename", "Qzyrium - Clash (Blaze).exe");
    res.set("ProductVersion", pkg_ver);
    res.set("FileVersion", pkg_ver);
    res.compile()
        .expect("Failed to embed Windows application resources");
}

#[cfg(not(windows))]
fn main() {}
