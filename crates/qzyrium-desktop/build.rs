#[cfg(windows)]
fn main() {
    let mut res = winres::WindowsResource::new();
    res.set_icon("../../resources/icon.ico");
    res.set("ProductName", "Qzyrium - Clash (Blaze)");
    res.set("FileDescription", "Qzyrium - Clash (Blaze)");
    res.set("CompanyName", "MISQZY");
    res.set("LegalCopyright", "Copyright (C) 2026 MISQZY");
    res.set("OriginalFilename", "qzyrium-vpn.exe");
    res.set("ProductVersion", env!("CARGO_PKG_VERSION"));
    res.set("FileVersion", env!("CARGO_PKG_VERSION"));
    res.compile().expect("Failed to embed Windows application resources");
}

#[cfg(not(windows))]
fn main() {}
