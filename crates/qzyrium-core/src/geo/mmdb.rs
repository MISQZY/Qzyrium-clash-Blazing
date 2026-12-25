use super::countries::lookup_country_center;
use crate::models::GlobePoint;
use std::net::IpAddr;
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock, RwLock};
use std::time::SystemTime;

/// Cached parsed `LocalGeoIp` keyed by (path, mtime) so we NEVER re-read Country.mmdb on every poll!
type CachedGeoIp = (PathBuf, Option<SystemTime>, Arc<LocalGeoIp>);
static CACHED_GEOIP: OnceLock<RwLock<Option<CachedGeoIp>>> = OnceLock::new();

type MmdbSource = Vec<u8>;

pub struct LocalGeoIp {
    reader: Option<maxminddb::Reader<MmdbSource>>,
}

impl LocalGeoIp {
    pub fn open(mmdb_path: &Path) -> Self {
        let reader = maxminddb::Reader::open_readfile(mmdb_path).ok();
        Self { reader }
    }

    /// Drop the cached GeoIP database.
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
        #[derive(serde::Deserialize)]
        struct CountryField<'a> {
            iso_code: Option<&'a str>,
        }
        #[derive(serde::Deserialize)]
        struct CountryOnly<'a> {
            #[serde(borrow)]
            country: Option<CountryField<'a>>,
        }

        let reader = self.reader.as_ref()?;
        let record = reader.lookup(ip).ok()?.decode::<CountryOnly>().ok()??;
        record
            .country
            .and_then(|c| c.iso_code)
            .filter(|s| !s.is_empty())
            .map(|s| s.to_ascii_uppercase())
    }

    pub fn lookup_ip(&self, ip_str: &str) -> Option<GlobePoint> {
        let ip: IpAddr = ip_str.trim().parse().ok()?;
        let reader = self.reader.as_ref()?;
        let lookup = reader.lookup(ip).ok()?;

        if let Ok(Some(city)) = lookup.decode::<maxminddb::geoip2::City>() {
            let code = city.country.iso_code.map(|s| s.to_ascii_uppercase());
            let country_name = city.country.names.english.map(str::to_string);
            let city_name = city.city.names.english.map(str::to_string);

            let coords = city
                .location
                .latitude
                .zip(city.location.longitude)
                .map(|(lat, lon)| (lat as f32, lon as f32))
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

        if let Ok(Some(country)) = lookup.decode::<maxminddb::geoip2::Country>() {
            let code = country.country.iso_code.map(|s| s.to_ascii_uppercase())?;
            let (lat, lon) = lookup_country_center(&code)?;
            let label = country
                .country
                .names
                .english
                .map(str::to_string)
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
