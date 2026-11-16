use base64::Engine;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

const MAX_ICON_CACHE: usize = 80;

pub struct ProcessIconCache {
    cache: Mutex<HashMap<String, String>>,
}

impl ProcessIconCache {
    pub fn new() -> Self {
        Self {
            cache: Mutex::new(HashMap::new()),
        }
    }

    pub fn get(&self, path: &str) -> Option<String> {
        let guard = self.cache.lock().ok()?;
        guard.get(path).cloned()
    }

    pub fn insert(&self, path: String, data_url: String) {
        if let Ok(mut guard) = self.cache.lock() {
            if guard.len() >= MAX_ICON_CACHE {
                if let Some(oldest) = guard.keys().next().cloned() {
                    guard.remove(&oldest);
                }
            }
            guard.insert(path, data_url);
        }
    }

    pub fn clear(&self) {
        if let Ok(mut guard) = self.cache.lock() {
            guard.clear();
        }
    }
}

pub fn get_process_icon(cache: &ProcessIconCache, process_path: &str) -> Option<String> {
    let trimmed = process_path.trim();
    if trimmed.is_empty() {
        return None;
    }

    #[cfg(windows)]
    {
        // Disallow UNC paths, network shares, namespaces, and control characters to prevent SMB/NTLM probe
        if trimmed.starts_with(r"\\") || trimmed.starts_with("//") || trimmed.starts_with(r"\\?\") || trimmed.contains('\0') {
            return None;
        }
    }

    if let Some(cached) = cache.get(trimmed) {
        return Some(cached);
    }

    let resolved_path = resolve_executable_path(trimmed)?;
    let icon_data = extract_icon_data_url(&resolved_path)?;

    cache.insert(trimmed.to_string(), icon_data.clone());
    Some(icon_data)
}

pub fn resolve_executable_path(input: &str) -> Option<PathBuf> {
    let lower = input.to_lowercase();
    if lower.contains("qzyrium") || lower == "qzyrium-clash.exe" || lower == "qzyrium-clash" {
        if let Ok(cur) = std::env::current_exe() {
            return Some(cur);
        }
    }

    let path = PathBuf::from(input);
    if path.is_absolute() && path.exists() {
        return Some(path);
    }

    let file_name = path.file_name()?.to_str()?;
    if !file_name.to_lowercase().ends_with(".exe") {
        return None;
    }

    let stem = file_name.strip_suffix(".exe").unwrap_or(file_name);

    #[cfg(windows)]
    {
        let win_dir = std::env::var("SystemRoot").unwrap_or_else(|_| "C:\\Windows".to_string());
        let sys32 = Path::new(&win_dir).join("System32").join(file_name);
        if sys32.exists() {
            return Some(sys32);
        }

        if let Ok(local) = std::env::var("LOCALAPPDATA") {
            let p1 = Path::new(&local).join(stem).join(file_name);
            if p1.exists() {
                return Some(p1);
            }
            let p2 = Path::new(&local).join("Programs").join(stem).join(file_name);
            if p2.exists() {
                return Some(p2);
            }

            // Squirrel versioned folders
            let squirrel_root = Path::new(&local).join(stem);
            if squirrel_root.exists() {
                if let Ok(entries) = std::fs::read_dir(&squirrel_root) {
                    for entry in entries.flatten() {
                        if let Ok(name) = entry.file_name().into_string() {
                            if name.to_lowercase().starts_with("app-") {
                                let cand = entry.path().join(file_name);
                                if cand.exists() {
                                    return Some(cand);
                                }
                            }
                        }
                    }
                }
            }
        }

        for pf_var in ["ProgramFiles", "ProgramFiles(x86)"] {
            if let Ok(pf) = std::env::var(pf_var) {
                let p = Path::new(&pf).join(stem).join(file_name);
                if p.exists() {
                    return Some(p);
                }
            }
        }

        // Check Windows Registry App Paths
        use winreg::enums::*;
        use winreg::RegKey;

        for root_hkey in [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE] {
            let root = RegKey::predef(root_hkey);
            for sub in [
                format!("Software\\Microsoft\\Windows\\CurrentVersion\\App Paths\\{file_name}"),
                format!("Software\\WOW6432Node\\Microsoft\\Windows\\CurrentVersion\\App Paths\\{file_name}"),
            ] {
                if let Ok(key) = root.open_subkey(&sub) {
                    if let Ok(val) = key.get_value::<String, _>("") {
                        let clean = val.trim().trim_matches('"');
                        let p = PathBuf::from(clean);
                        if p.exists() {
                            return Some(p);
                        }
                    }
                }
            }
        }
    }

    None
}

#[cfg(windows)]
fn extract_icon_data_url(path: &Path) -> Option<String> {
    use std::os::windows::ffi::OsStrExt;
    use windows::Win32::Foundation::HWND;
    use windows::Win32::Graphics::Gdi::*;
    use windows::Win32::UI::Shell::*;
    use windows::Win32::UI::WindowsAndMessaging::*;

    let mut path_wide: Vec<u16> = path.as_os_str().encode_wide().collect();
    path_wide.push(0);

    let mut sfi = SHFILEINFOW::default();
    let res = unsafe {
        SHGetFileInfoW(
            windows::core::PCWSTR(path_wide.as_ptr()),
            windows::Win32::Storage::FileSystem::FILE_FLAGS_AND_ATTRIBUTES(0),
            Some(&mut sfi as *mut SHFILEINFOW),
            std::mem::size_of::<SHFILEINFOW>() as u32,
            SHGFI_ICON | SHGFI_LARGEICON,
        )
    };

    if res == 0 || sfi.hIcon.is_invalid() {
        return None;
    }

    let hicon = sfi.hIcon;
    let width = 32i32;
    let height = 32i32;

    let bmp_bytes = unsafe {
        let screen_dc = GetDC(HWND(std::ptr::null_mut()));
        let mem_dc = CreateCompatibleDC(screen_dc);

        let bi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width,
                biHeight: -height, // Top-down
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };

        let mut bits: *mut std::ffi::c_void = std::ptr::null_mut();
        let hbitmap = CreateDIBSection(
            mem_dc,
            &bi,
            DIB_RGB_COLORS,
            &mut bits,
            windows::Win32::Foundation::HANDLE(std::ptr::null_mut()),
            0,
        ).ok()?;

        let old_bmp = SelectObject(mem_dc, hbitmap);

        let _ = DrawIconEx(
            mem_dc,
            0,
            0,
            hicon,
            width,
            height,
            0,
            HBRUSH(std::ptr::null_mut()),
            DI_NORMAL,
        );

        let pixel_bytes_len = (width * height * 4) as usize;
        let mut pixels = vec![0u8; pixel_bytes_len];
        if !bits.is_null() {
            std::ptr::copy_nonoverlapping(bits as *const u8, pixels.as_mut_ptr(), pixel_bytes_len);
        }

        let _ = SelectObject(mem_dc, old_bmp);
        let _ = DeleteObject(hbitmap);
        let _ = DeleteDC(mem_dc);
        let _ = ReleaseDC(HWND(std::ptr::null_mut()), screen_dc);
        let _ = DestroyIcon(hicon);

        // Build 32-bit BMP file
        let file_header_size = 14u32;
        let info_header_size = 40u32;
        let offset = file_header_size + info_header_size;
        let file_size = offset + pixel_bytes_len as u32;

        let mut file = Vec::with_capacity(file_size as usize);
        // BMP File Header
        file.extend_from_slice(b"BM");
        file.extend_from_slice(&file_size.to_le_bytes());
        file.extend_from_slice(&0u32.to_le_bytes()); // Reserved
        file.extend_from_slice(&offset.to_le_bytes());

        // DIB Header (BITMAPINFOHEADER)
        file.extend_from_slice(&info_header_size.to_le_bytes());
        file.extend_from_slice(&width.to_le_bytes());
        file.extend_from_slice(&(-height).to_le_bytes()); // Top-down
        file.extend_from_slice(&1u16.to_le_bytes()); // Planes
        file.extend_from_slice(&32u16.to_le_bytes()); // Bit count
        file.extend_from_slice(&0u32.to_le_bytes()); // Compression BI_RGB
        file.extend_from_slice(&(pixel_bytes_len as u32).to_le_bytes());
        file.extend_from_slice(&2835u32.to_le_bytes()); // XPelsPerMeter
        file.extend_from_slice(&2835u32.to_le_bytes()); // YPelsPerMeter
        file.extend_from_slice(&0u32.to_le_bytes()); // ClrUsed
        file.extend_from_slice(&0u32.to_le_bytes()); // ClrImportant

        file.extend_from_slice(&pixels);
        file
    };

    let b64 = base64::engine::general_purpose::STANDARD.encode(&bmp_bytes);
    Some(format!("data:image/bmp;base64,{b64}"))
}

#[cfg(not(windows))]
fn extract_icon_data_url(_path: &Path) -> Option<String> {
    None
}
