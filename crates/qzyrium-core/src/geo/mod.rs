mod countries;
#[cfg(feature = "geo-mmdb")]
mod globe;
#[cfg(feature = "geo-mmdb")]
mod mmdb;
mod profile_header;

pub use countries::{guess_country_from_name, lookup_country_center};
#[cfg(feature = "geo-mmdb")]
pub use globe::{
    fetch_direct_origin, fetch_direct_origin_via, is_cached_origin_fresh, load_cached_globe_origin,
    resolve_globe_chains, resolve_globe_locations_for_mode, save_cached_globe_origin,
    CachedGlobeOrigin, GLOBE_ORIGIN_CACHE_FILE, GLOBE_ORIGIN_CACHE_TTL,
};
#[cfg(feature = "geo-mmdb")]
pub use mmdb::LocalGeoIp;
pub use profile_header::{parse_profile_header_fast, CachedProfileHeader};

use std::path::Path;

/// Canonical GeoIP / GeoSite database filenames used by Mihomo.
pub const GEO_FILES: &[&str] = &["country.mmdb", "geoip.dat", "geosite.dat"];

/// Default public GeoIP lookup endpoint for origin and proxy exit IP checks.
pub const DEFAULT_GEOIP_LOOKUP_URL: &str = "https://ipwho.is/";

/// Maximum allowed size of a single GeoIP / GeoSite database file copied by [`sync_geo_file`].
pub const MAX_GEO_FILE_BYTES: u64 = crate::updater::MAX_GEO_FILE_BYTES as u64;

fn is_reparse_or_symlink(meta: &std::fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0400;
        meta.file_type().is_symlink()
            || (meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT) != 0
    }
    #[cfg(not(windows))]
    {
        meta.file_type().is_symlink()
    }
}

fn sync_geo_file_with_limit(src: &Path, dst: &Path, max_bytes: u64) -> std::io::Result<bool> {
    let src_meta = std::fs::symlink_metadata(src)?;
    if is_reparse_or_symlink(&src_meta) || !src_meta.is_file() {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            format!(
                "Geo source is not a regular file (or is a symlink/reparse point): {}",
                src.display()
            ),
        ));
    }
    if src_meta.len() > max_bytes {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            format!(
                "Geo source exceeds maximum size limit ({} bytes): {}",
                max_bytes,
                src.display()
            ),
        ));
    }

    let src_mtime = src_meta.modified().ok();
    let needs_copy = match std::fs::symlink_metadata(dst) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => true,
        Err(e) => return Err(e),
        Ok(dst_meta) => {
            if is_reparse_or_symlink(&dst_meta) {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::InvalidInput,
                    format!(
                        "Geo destination is a symlink/reparse point: {}",
                        dst.display()
                    ),
                ));
            }
            dst_meta.len() == 0
                || matches!((src_mtime, dst_meta.modified().ok()), (Some(s), Some(d)) if s > d)
        }
    };
    if !needs_copy {
        return Ok(false);
    }

    #[cfg(feature = "geo-mmdb")]
    if dst
        .file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|n| n.eq_ignore_ascii_case("country.mmdb"))
    {
        LocalGeoIp::clear_cache();
    }

    crate::atomic::copy_file_atomic_with_limit(src, dst, max_bytes, None, false)
        .map_err(std::io::Error::other)?;
    if let Some(mtime) = src_mtime {
        if std::fs::symlink_metadata(dst).is_ok_and(|m| !is_reparse_or_symlink(&m) && m.is_file()) {
            if let Ok(file) = std::fs::OpenOptions::new().write(true).open(dst) {
                let _ = file.set_modified(mtime);
            }
        }
    }
    Ok(true)
}

/// Atomically copy a geo database file from `src` to `dst` if `dst` is missing, empty, or older
/// than `src`. Preserves `src`'s mtime on `dst` so repeated calls are idempotent and user-updated
/// newer geo databases are never clobbered by older bundled copies. Returns `Ok(true)` if a copy
/// occurred or `Ok(false)` if `dst` was already up to date.
pub fn sync_geo_file(src: &Path, dst: &Path) -> std::io::Result<bool> {
    sync_geo_file_with_limit(src, dst, MAX_GEO_FILE_BYTES)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, SystemTime};

    #[test]
    fn geo_files_contains_expected_databases() {
        assert_eq!(GEO_FILES, &["country.mmdb", "geoip.dat", "geosite.dat"]);
    }

    fn set_mtime(path: &Path, mtime: SystemTime) {
        std::fs::OpenOptions::new()
            .write(true)
            .open(path)
            .unwrap()
            .set_modified(mtime)
            .unwrap();
    }

    #[test]
    fn sync_geo_file_copies_when_missing_empty_or_src_newer_and_preserves_newer_dst() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("src").join("geoip.dat");
        let dst = dir.path().join("dst").join("geoip.dat");
        std::fs::create_dir_all(src.parent().unwrap()).unwrap();

        let t0 = SystemTime::now() - Duration::from_secs(300);
        let t1 = t0 + Duration::from_secs(60);
        let t2 = t0 + Duration::from_secs(120);

        std::fs::write(&src, b"geoip-bundled-v1").unwrap();
        set_mtime(&src, t0);

        // Missing destination -> copies
        assert!(sync_geo_file(&src, &dst).unwrap());
        assert_eq!(std::fs::read(&dst).unwrap(), b"geoip-bundled-v1");

        // Identical mtime -> skips
        assert!(!sync_geo_file(&src, &dst).unwrap());

        // User updates dst with newer file and different length -> older bundled src must NEVER overwrite dst
        std::fs::write(&dst, b"geoip-user-updated-much-newer-payload").unwrap();
        set_mtime(&dst, t1);
        assert!(!sync_geo_file(&src, &dst).unwrap());
        assert_eq!(
            std::fs::read(&dst).unwrap(),
            b"geoip-user-updated-much-newer-payload"
        );

        // Newer bundled src (t2 > t1) -> copies over older dst
        std::fs::write(&src, b"geoip-bundled-v2").unwrap();
        set_mtime(&src, t2);
        assert!(sync_geo_file(&src, &dst).unwrap());
        assert_eq!(std::fs::read(&dst).unwrap(), b"geoip-bundled-v2");
        assert!(!sync_geo_file(&src, &dst).unwrap());

        // Empty (0-byte) dst -> overwritten even if dst has a newer mtime
        std::fs::write(&dst, b"").unwrap();
        set_mtime(&dst, t2 + Duration::from_secs(60));
        assert!(sync_geo_file(&src, &dst).unwrap());
        assert_eq!(std::fs::read(&dst).unwrap(), b"geoip-bundled-v2");
    }

    #[test]
    fn sync_geo_file_enforces_size_limit_and_rejects_reparse_points() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("geoip.dat");
        let dst = dir.path().join("dst-geoip.dat");
        std::fs::write(&src, b"0123456789abcdef0").unwrap();

        let err = sync_geo_file_with_limit(&src, &dst, 16).unwrap_err();
        assert_eq!(err.kind(), std::io::ErrorKind::InvalidData);
        assert!(!dst.exists());

        assert!(sync_geo_file_with_limit(&src, &dst, 32).unwrap());
        assert_eq!(std::fs::read(&dst).unwrap(), b"0123456789abcdef0");

        #[cfg(windows)]
        {
            let target = dir.path().join("target-dir");
            let junction = dir.path().join("junction");
            std::fs::create_dir_all(&target).unwrap();
            let status =
                crate::process::hidden_std_command(crate::process::system32_binary("cmd.exe"))
                    .args([
                        "/C",
                        "mklink",
                        "/J",
                        &junction.to_string_lossy(),
                        &target.to_string_lossy(),
                    ])
                    .status()
                    .unwrap();
            assert!(status.success());

            assert_eq!(
                sync_geo_file(&junction, &dst).unwrap_err().kind(),
                std::io::ErrorKind::InvalidInput
            );
            assert_eq!(
                sync_geo_file(&src, &junction).unwrap_err().kind(),
                std::io::ErrorKind::InvalidInput
            );
            std::fs::remove_dir(&junction).unwrap();
        }

        #[cfg(unix)]
        {
            let link = dir.path().join("link-geoip.dat");
            std::os::unix::fs::symlink(&src, &link).unwrap();
            assert_eq!(
                sync_geo_file(&link, &dst).unwrap_err().kind(),
                std::io::ErrorKind::InvalidInput
            );
            assert_eq!(
                sync_geo_file(&src, &link).unwrap_err().kind(),
                std::io::ErrorKind::InvalidInput
            );
        }
    }
}
