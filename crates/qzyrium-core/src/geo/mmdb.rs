use super::countries::lookup_country_center;
use crate::models::GlobePoint;
use std::net::IpAddr;
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock, RwLock};
use std::time::SystemTime;

/// Cached parsed `LocalGeoIp` keyed by (path, mtime) so we NEVER re-read Country.mmdb on every poll!
type CachedGeoIp = (PathBuf, Option<SystemTime>, Arc<LocalGeoIp>);
static CACHED_GEOIP: OnceLock<RwLock<Option<CachedGeoIp>>> = OnceLock::new();

#[cfg(unix)]
type MmdbSource = maxminddb::Mmap;
#[cfg(not(unix))]
type MmdbSource = Vec<u8>;

pub struct LocalGeoIp {
    reader: Option<maxminddb::Reader<MmdbSource>>,
}

impl LocalGeoIp {
    pub fn open(mmdb_path: &Path) -> Self {
        #[cfg(unix)]
        let reader = maxminddb::Reader::open_mmap(mmdb_path).ok();
        #[cfg(not(unix))]
        let reader = maxminddb::Reader::open_readfile(mmdb_path).ok();
        Self { reader }
    }

    /// Drop the cached memory-mapped GeoIP database (releases file handle & mapped pages).
    pub fn clear_cache() {
        if let Some(lock) = CACHED_GEOIP.get() {
            if let Ok(mut guard) = lock.write() {
                *guard = None;
            }
        }
    }

    /// Return a cached `Arc<LocalGeoIp>` for `mmdb_path`, reloading only if path or mtime changed.
    pub fn open_cached(mmdb_path: &Path) -> Arc<Self> {
        let mtime = std::fs::metadata(mmdb_path).and_then(|m| m.modified()).ok();
        let lock = CACHED_GEOIP.get_or_init(|| RwLock::new(None));
        if let Ok(guard) = lock.read() {
            if let Some((ref p, ref mt, ref geo)) = *guard {
                if p == mmdb_path && *mt == mtime {
                    return geo.clone();
                }
            }
        }
        let fresh = Arc::new(Self::open(mmdb_path));
        if let Ok(mut guard) = lock.write() {
            *guard = Some((mmdb_path.to_path_buf(), mtime, fresh.clone()));
        }
        fresh
    }

    pub fn is_available(&self) -> bool {
        self.reader.is_some()
    }

    /// Look up the ISO country code directly from `Country`/`City` MMDB without requiring
    /// centroid coordinates in `lookup_country_center` (supports codes like `EU`/`AP`).
    pub fn lookup_country_code(&self, ip: IpAddr) -> Option<String> {
        let reader = self.reader.as_ref()?;

        if let Ok(country) = reader.lookup::<maxminddb::geoip2::Country>(ip) {
            if let Some(code) = country
                .country
                .as_ref()
                .and_then(|c| c.iso_code)
                .filter(|s| !s.is_empty())
                .map(|s| s.to_ascii_uppercase())
            {
                return Some(code);
            }
        }

        if let Ok(city) = reader.lookup::<maxminddb::geoip2::City>(ip) {
            if let Some(code) = city
                .country
                .as_ref()
                .and_then(|c| c.iso_code)
                .filter(|s| !s.is_empty())
                .map(|s| s.to_ascii_uppercase())
            {
                return Some(code);
            }
        }

        None
    }

    pub fn lookup_ip(&self, ip_str: &str) -> Option<GlobePoint> {
        let ip: IpAddr = ip_str.trim().parse().ok()?;
        let reader = self.reader.as_ref()?;

        if let Ok(city) = reader.lookup::<maxminddb::geoip2::City>(ip) {
            let code = city
                .country
                .as_ref()
                .and_then(|c| c.iso_code)
                .map(|s| s.to_ascii_uppercase());
            let country_name = city
                .country
                .as_ref()
                .and_then(|c| c.names.as_ref())
                .and_then(|n| n.get("en"))
                .map(|s| (*s).to_string());
            let city_name = city
                .city
                .as_ref()
                .and_then(|c| c.names.as_ref())
                .and_then(|n| n.get("en"))
                .map(|s| (*s).to_string());

            let coords = city
                .location
                .as_ref()
                .and_then(|loc| Some((loc.latitude? as f32, loc.longitude? as f32)))
                .or_else(|| code.as_deref().and_then(lookup_country_center));

            if let Some((lat, lon)) = coords {
                let label = match (&city_name, &country_name, &code) {
                    (Some(ci), Some(co), _) => format!("{}, {}", ci, co),
                    (None, Some(co), _) => co.clone(),
                    (_, None, Some(cc)) => cc.clone(),
                    _ => ip_str.to_string(),
                };
                return Some(GlobePoint {
                    lat,
                    lon,
                    label,
                    country_code: code,
                    city: city_name,
                });
            }
        }

        if let Ok(country) = reader.lookup::<maxminddb::geoip2::Country>(ip) {
            let code = country
                .country
                .as_ref()
                .and_then(|c| c.iso_code)
                .map(|s| s.to_ascii_uppercase())?;
            let (lat, lon) = lookup_country_center(&code)?;
            let label = country
                .country
                .as_ref()
                .and_then(|c| c.names.as_ref())
                .and_then(|n| n.get("en"))
                .map(|s| (*s).to_string())
                .unwrap_or_else(|| code.clone());
            return Some(GlobePoint {
                lat,
                lon,
                label,
                country_code: Some(code),
                city: None,
            });
        }

        None
    }
}
