use crate::atomic::write_atomic_executable;
use anyhow::{bail, Context, Result};
use std::io::Read;
use std::path::Path;

const MAX_CORE_BINARY_BYTES: usize = 200 * 1024 * 1024;
const MAX_CORE_ZIP_ENTRIES: usize = 256;

fn is_non_binary_zip_entry(name_lower: &str) -> bool {
    if name_lower.ends_with('/') {
        return true;
    }
    let base = name_lower.rsplit('/').next().unwrap_or(name_lower);
    base.ends_with(".txt")
        || base.ends_with(".md")
        || base.ends_with(".json")
        || base.ends_with(".yaml")
        || base.ends_with(".yml")
        || base.ends_with(".sha256")
        || base.ends_with(".sig")
        || base.ends_with(".asc")
        || base.starts_with("readme")
        || base.starts_with("license")
        || base.starts_with("notice")
}

pub(super) fn unpack_core_archive(
    bytes: Vec<u8>,
    is_zip: bool,
    pref_lower: &str,
    dest: &Path,
) -> Result<()> {
    if is_zip {
        let cursor = std::io::Cursor::new(bytes);
        let mut archive = zip::ZipArchive::new(cursor).context("Invalid core zip archive")?;
        if archive.len() > MAX_CORE_ZIP_ENTRIES {
            bail!(
                "Core zip archive contains too many entries (max {})",
                MAX_CORE_ZIP_ENTRIES
            );
        }
        // Pick best candidate index (Windows: first non-dir .exe; Unix: binary matching prefix or largest non-doc file)
        let mut chosen_idx: Option<usize> = None;
        let mut best_score: (u8, u64) = (0, 0);
        for i in 0..archive.len() {
            let entry = archive.by_index(i)?;
            if entry.is_dir() {
                continue;
            }
            let name_lower = entry.name().to_ascii_lowercase();
            if cfg!(windows) {
                if name_lower.ends_with(".exe") {
                    chosen_idx = Some(i);
                    break;
                }
            } else if !is_non_binary_zip_entry(&name_lower) {
                let base = name_lower.rsplit('/').next().unwrap_or(&name_lower);
                let rank = if base.starts_with(pref_lower)
                    || base.contains("mihomo")
                    || base.contains("prizrak")
                {
                    2u8
                } else {
                    1u8
                };
                let score = (rank, entry.size());
                if score > best_score {
                    best_score = score;
                    chosen_idx = Some(i);
                }
            }
        }
        let idx = chosen_idx.context("No executable found inside core zip archive")?;
        let entry = archive.by_index(idx)?;
        if entry.size() > MAX_CORE_BINARY_BYTES as u64 {
            bail!("Core binary inside archive exceeds size limit");
        }
        let cap = usize::try_from(entry.size())
            .unwrap_or(32 * 1024 * 1024)
            .min(32 * 1024 * 1024);
        let mut bin_bytes = Vec::with_capacity(cap);
        entry
            .take((MAX_CORE_BINARY_BYTES + 1) as u64)
            .read_to_end(&mut bin_bytes)?;
        if bin_bytes.len() > MAX_CORE_BINARY_BYTES {
            bail!("Core binary inside archive exceeds size limit");
        }
        write_atomic_executable(dest, &bin_bytes, true)
    } else {
        let cursor = std::io::Cursor::new(bytes);
        let mut decoder = flate2::read::GzDecoder::new(cursor);
        let mut bin_bytes = Vec::with_capacity(32 * 1024 * 1024);
        decoder
            .by_ref()
            .take((MAX_CORE_BINARY_BYTES + 1) as u64)
            .read_to_end(&mut bin_bytes)
            .context("Failed to decompress core .gz archive")?;
        if bin_bytes.is_empty() {
            bail!("Decompressed core .gz archive is empty");
        }
        if bin_bytes.len() > MAX_CORE_BINARY_BYTES {
            bail!("Decompressed core binary exceeds size limit");
        }
        write_atomic_executable(dest, &bin_bytes, true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unpack_core_archive_caps_zip_entries_and_skips_directories() {
        use std::io::Write;
        use zip::write::SimpleFileOptions;

        let dir = tempfile::tempdir().unwrap();
        let dest = dir.path().join("mihomo.exe");

        // 1. Archive with > MAX_CORE_ZIP_ENTRIES is rejected
        let mut too_many_buf = std::io::Cursor::new(Vec::new());
        {
            let mut zw = zip::ZipWriter::new(&mut too_many_buf);
            let opts = SimpleFileOptions::default();
            for i in 0..=MAX_CORE_ZIP_ENTRIES {
                zw.start_file(format!("file-{i}.txt"), opts).unwrap();
                zw.write_all(b"x").unwrap();
            }
            zw.finish().unwrap();
        }
        let err = unpack_core_archive(too_many_buf.into_inner(), true, "mihomo", &dest)
            .unwrap_err();
        assert!(err.to_string().contains("too many entries"), "{err}");

        // 2. Directory entry named `fake.exe/` must be skipped; real binary must be extracted
        let mut dir_entry_buf = std::io::Cursor::new(Vec::new());
        {
            let mut zw = zip::ZipWriter::new(&mut dir_entry_buf);
            let opts = SimpleFileOptions::default();
            zw.add_directory("fake.exe/", opts).unwrap();
            zw.start_file("mihomo.exe", opts).unwrap();
            zw.write_all(b"MZ-real-binary").unwrap();
            zw.finish().unwrap();
        }
        unpack_core_archive(dir_entry_buf.into_inner(), true, "mihomo", &dest).unwrap();
        assert_eq!(std::fs::read(&dest).unwrap(), b"MZ-real-binary");

        // 3. Archive with ONLY directory entry `fake.exe/` fails
        let mut only_dir_buf = std::io::Cursor::new(Vec::new());
        {
            let mut zw = zip::ZipWriter::new(&mut only_dir_buf);
            let opts = SimpleFileOptions::default();
            zw.add_directory("fake.exe/", opts).unwrap();
            zw.finish().unwrap();
        }
        assert!(unpack_core_archive(only_dir_buf.into_inner(), true, "mihomo", &dest).is_err());
    }
}
