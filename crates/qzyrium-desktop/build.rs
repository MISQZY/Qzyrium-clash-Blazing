#[cfg(windows)]
fn main() {
    let mut res = winres::WindowsResource::new();
    res.set_icon("../../resources/icon.ico");
    res.set("ProductName", "Qzyrium-clash");
    res.set("FileDescription", "Qzyrium-clash");
    res.set("CompanyName", "MISQZY");
    res.set("LegalCopyright", "Copyright (C) 2026 MISQZY");
    res.set("OriginalFilename", "qzyrium-vpn.exe");
    res.set("ProductVersion", "0.5.3");
    res.set("FileVersion", "0.5.3");
    let _ = res.compile();
}

#[cfg(not(windows))]
fn main() {}
