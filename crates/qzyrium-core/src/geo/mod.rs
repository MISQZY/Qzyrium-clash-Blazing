mod countries;
mod globe;
mod mmdb;
mod profile_header;

pub use countries::{guess_country_from_name, lookup_country_center};
pub use globe::{fetch_direct_origin, resolve_globe_chains, resolve_globe_locations_for_mode};
pub use mmdb::LocalGeoIp;
pub use profile_header::{parse_profile_header_fast, CachedProfileHeader};

use std::path::Path;

/// Canonical GeoIP / GeoSite database filenames used by Mihomo.
pub const GEO_FILES: &[&str] = &["country.mmdb", "geoip.dat", "geosite.dat"];

/// Atomically copy a geo database file from `src` to `dst` if `dst` is missing or its size/mtime
/// differs from `src`. Preserves `src`'s mtime on `dst` so repeated calls are idempotent and
/// returns `Ok(true)` if a copy occurred or `Ok(false)` if `dst` was already up to date.
pub fn sync_geo_file(src: &Path, dst: &Path) -> std::io::Result<bool> {
    let src_meta = std::fs::metadata(src)?;
    if !src_meta.is_file() {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            format!("Geo source is not a regular file: {}", src.display()),
        ));
    }

    let src_mtime = src_meta.modified().ok();
    let needs_copy = match std::fs::metadata(dst) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => true,
        Err(e) => return Err(e),
        Ok(dst_meta) => {
            dst_meta.len() != src_meta.len() || src_mtime != dst_meta.modified().ok()
        }
    };
    if !needs_copy {
        return Ok(false);
    }

    if dst
        .file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|n| n.eq_ignore_ascii_case("country.mmdb"))
    {
        LocalGeoIp::clear_cache();
    }

    let bytes = std::fs::read(src)?;
    crate::atomic::write_atomic(dst, &bytes, false).map_err(std::io::Error::other)?;
    if let Some(mtime) = src_mtime {
        if let Ok(file) = std::fs::OpenOptions::new().write(true).open(dst) {
            let _ = file.set_modified(mtime);
        }
    }
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, SystemTime};

    #[test]
    fn geo_files_contains_expected_databases() {
        assert_eq!(GEO_FILES, &["country.mmdb", "geoip.dat", "geosite.dat"]);
    }

    #[test]
    fn sync_geo_file_copies_on_missing_size_or_mtime_diff_and_skips_when_identical() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("src").join("geoip.dat");
        let dst = dir.path().join("dst").join("geoip.dat");
        std::fs::create_dir_all(src.parent().unwrap()).unwrap();
        std::fs::write(&src, b"geoip-v1").unwrap();

        // Missing destination -> copies
        assert!(sync_geo_file(&src, &dst).unwrap());
        assert_eq!(std::fs::read(&dst).unwrap(), b"geoip-v1");

        // Identical size and mtime -> skips
        assert!(!sync_geo_file(&src, &dst).unwrap());

        // Different size -> copies
        std::fs::write(&src, b"geoip-v2-longer").unwrap();
        assert!(sync_geo_file(&src, &dst).unwrap());
        assert_eq!(std::fs::read(&dst).unwrap(), b"geoip-v2-longer");
        assert!(!sync_geo_file(&src, &dst).unwrap());

        // Same size, different mtime -> copies
        std::fs::write(&src, b"geoip-v3-longer").unwrap();
        let newer = SystemTime::now() + Duration::from_secs(60);
        std::fs::OpenOptions::new()
            .write(true)
            .open(&src)
            .unwrap()
            .set_modified(newer)
            .unwrap();
        assert!(sync_geo_file(&src, &dst).unwrap());
        assert_eq!(std::fs::read(&dst).unwrap(), b"geoip-v3-longer");
        assert!(!sync_geo_file(&src, &dst).unwrap());
    }
}
