#[cfg(windows)]
use gpui::Styled;
use gpui::{px, App, Hsla, IntoElement, RenderOnce, Window};

#[derive(IntoElement)]
struct ProcessIcon {
    path: String,
    size: f32,
    tint: Hsla,
}

pub fn process_icon(path: &str, name: &str, size: f32, tint: Hsla) -> impl IntoElement + use<> {
    ProcessIcon {
        path: if path.is_empty() { name } else { path }.to_owned(),
        size,
        tint,
    }
}

impl RenderOnce for ProcessIcon {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        #[cfg(windows)]
        if let Some(image) = native::get_or_load(&self.path, window, cx) {
            return gpui::img(image)
                .size(px(self.size))
                .flex_shrink_0()
                .into_any_element();
        }
        #[cfg(not(windows))]
        let _ = (window, cx, self.path);
        super::lucide_icon("app-window", px(self.size * 0.78), self.tint).into_any_element()
    }
}

#[cfg(windows)]
mod native {
    use gpui::{App, RenderImage, Window};
    use std::{
        cell::RefCell,
        collections::{HashMap, HashSet},
        path::{Path, PathBuf},
        sync::Arc,
    };
    use windows::core::HSTRING;
    use windows::Win32::Graphics::Gdi::*;
    use windows::Win32::UI::Shell::ExtractIconExW;
    use windows::Win32::UI::WindowsAndMessaging::{DestroyIcon, DrawIconEx, DI_NORMAL, HICON};

    const MAX_ENTRIES: usize = 64;

    struct IconCache {
        entries: HashMap<String, (Option<Arc<RenderImage>>, u64)>,
        in_flight: HashSet<String>,
        pending_drop: Vec<Arc<RenderImage>>,
        tick: u64,
    }

    impl IconCache {
        fn new() -> Self {
            Self {
                entries: HashMap::new(),
                in_flight: HashSet::new(),
                pending_drop: Vec::new(),
                tick: 0,
            }
        }

        fn insert(&mut self, key: String, image: Option<Arc<RenderImage>>) {
            self.in_flight.remove(&key);
            self.tick = self.tick.wrapping_add(1);
            if let Some((Some(old), _)) = self.entries.insert(key, (image, self.tick)) {
                self.pending_drop.push(old);
            }
            while self.entries.len() > MAX_ENTRIES {
                let oldest = self
                    .entries
                    .iter()
                    .min_by_key(|(_, (_, t))| *t)
                    .map(|(k, _)| k.clone());
                let Some(evict_key) = oldest else {
                    break;
                };
                if let Some((Some(old), _)) = self.entries.remove(&evict_key) {
                    self.pending_drop.push(old);
                }
            }
        }
    }

    thread_local! {
        static CACHE: RefCell<IconCache> = RefCell::new(IconCache::new());
    }

    pub fn get_or_load(path: &str, window: &mut Window, cx: &mut App) -> Option<Arc<RenderImage>> {
        let to_drop = CACHE.with(|c| std::mem::take(&mut c.borrow_mut().pending_drop));
        for img in to_drop {
            let _ = window.drop_image(img);
        }

        let (hit, should_spawn) = CACHE.with(|c| {
            let mut cache = c.borrow_mut();
            if cache.entries.contains_key(path) {
                cache.tick = cache.tick.wrapping_add(1);
                let next_tick = cache.tick;
                if let Some((img, last_tick)) = cache.entries.get_mut(path) {
                    *last_tick = next_tick;
                    return (img.clone(), false);
                }
            }
            let spawn = cache.in_flight.insert(path.to_owned());
            (None, spawn)
        });

        if should_spawn {
            let key = path.to_owned();
            let key_bg = key.clone();
            let task = cx
                .background_executor()
                .spawn(async move { extract(&key_bg).map(Arc::new) });
            cx.spawn(async move |cx| {
                let image = task.await;
                CACHE.with(|c| c.borrow_mut().insert(key, image));
                cx.update(|cx| cx.refresh_windows());
            })
            .detach();
        }
        hit
    }

    fn resolve_name(name: &str) -> Option<PathBuf> {
        use winreg::{
            enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE},
            RegKey,
        };
        let stem = Path::new(name).file_stem()?;
        if name.contains(['/', '\\', ':', '\0']) || !name.to_ascii_lowercase().ends_with(".exe") {
            return None;
        }
        let key = format!(r"Software\Microsoft\Windows\CurrentVersion\App Paths\{name}");
        for root in [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE] {
            if let Ok(value) = RegKey::predef(root)
                .open_subkey(&key)
                .and_then(|k| k.get_value::<String, _>(""))
            {
                return Some(PathBuf::from(value.trim_matches('"')));
            }
        }
        for (root, subdir) in [
            ("SystemRoot", "System32"),
            ("LOCALAPPDATA", "Programs"),
            ("LOCALAPPDATA", ""),
            ("ProgramFiles", ""),
            ("ProgramFiles(x86)", ""),
        ] {
            let Some(base) = std::env::var_os(root) else {
                continue;
            };
            let mut dir = PathBuf::from(base).join(subdir);
            if root != "SystemRoot" {
                dir.push(stem);
            }
            let candidate = dir.join(name);
            if candidate.is_file() {
                return Some(candidate);
            }
            if root == "LOCALAPPDATA" && subdir.is_empty() {
                if let Ok(files) = dir.read_dir() {
                    let latest = files
                        .flatten()
                        .filter(|f| f.file_name().to_string_lossy().starts_with("app-"))
                        .map(|f| f.path().join(name))
                        .filter(|p| p.is_file())
                        .max();
                    if latest.is_some() {
                        return latest;
                    }
                }
            }
        }
        None
    }

    fn extract(path: &str) -> Option<RenderImage> {
        let path = Path::new(path.trim_matches('"'));
        let resolved;
        let path = if path.components().count() == 1 {
            resolved = resolve_name(path.to_str()?)?;
            resolved.as_path()
        } else {
            path
        };
        // Only read local executable resources. Never resolve a supplied UNC path.
        if !matches!(path.components().next(), Some(std::path::Component::Prefix(p))
            if matches!(p.kind(), std::path::Prefix::Disk(_) | std::path::Prefix::VerbatimDisk(_)))
            || !path.is_absolute()
            || !path.extension()?.eq_ignore_ascii_case("exe")
        {
            return None;
        }
        let mut icon = HICON::default();
        unsafe {
            if ExtractIconExW(
                &HSTRING::from(path.as_os_str()),
                0,
                Some(&mut icon),
                None,
                1,
            ) != 1
                || icon.is_invalid()
            {
                return None;
            }
            let result = rasterize(icon);
            let _ = DestroyIcon(icon);
            result
        }
    }

    fn rasterize(icon: HICON) -> Option<RenderImage> {
        const SIZE: i32 = 32;
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: SIZE,
                biHeight: -SIZE,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        unsafe {
            let dc = CreateCompatibleDC(None);
            if dc.is_invalid() {
                return None;
            }
            let mut bits = std::ptr::null_mut();
            let bitmap = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut bits, None, 0);
            let result = bitmap.ok().and_then(|bitmap| {
                let old = SelectObject(dc, bitmap);
                let frame = if !old.is_invalid() && !bits.is_null() {
                    let len = (SIZE * SIZE * 4) as usize;
                    bits.cast::<u8>().write_bytes(0, len);
                    let drawn = DrawIconEx(dc, 0, 0, icon, SIZE, SIZE, 0, None, DI_NORMAL);
                    let _ = GdiFlush();
                    // A top-down Windows DIB and GPUI RenderImage both use BGRA.
                    let pixels = std::slice::from_raw_parts(bits.cast::<u8>(), len);
                    let image = drawn.ok().and_then(|_| {
                        image::RgbaImage::from_raw(SIZE as u32, SIZE as u32, pixels.to_vec())
                    });
                    image.map(image::Frame::new)
                } else {
                    None
                };
                if !old.is_invalid() {
                    SelectObject(dc, old);
                }
                let _ = DeleteObject(bitmap);
                frame
            });
            let _ = DeleteDC(dc);
            result.map(|frame| RenderImage::new(vec![frame]))
        }
    }

    #[test]
    fn loads_local_icon_and_rejects_network_paths() {
        let exe =
            std::path::PathBuf::from(std::env::var_os("SystemRoot").unwrap()).join("explorer.exe");
        assert!(extract(exe.to_str().unwrap()).is_some());
        assert!(extract(r"\\server\share\file.exe").is_none());
    }
}
