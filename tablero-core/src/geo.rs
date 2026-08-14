use std::collections::BTreeMap;
use std::net::IpAddr;
use std::path::Path;
use std::sync::Arc;

use maxminddb::{MaxMindDbError, Reader};
use serde::Deserialize;
use tracing::debug;

/// `GeoIP` lookup result containing country, region, and city.
#[derive(Debug, Clone, Default)]
pub struct GeoLookup {
    pub country_code: Option<String>,
    pub region: Option<String>,
    pub city: Option<String>,
}

/// Wrapper around a `maxminddb::Reader` for `GeoIP` lookups.
///
/// The reader is backed by a memory-mapped `.mmdb` file and is safe to
/// share across threads via `Arc`.
#[derive(Clone)]
pub struct GeoIpReader {
    reader: Arc<Reader<Vec<u8>>>,
}

// Internal deserialization types matching the GeoLite2 mmdb schema.
// Using owned `String` values avoids lifetime complexity with the reader.
#[derive(Deserialize, Debug)]
struct GeoIpRecord {
    country: Option<CountryRecord>,
    subdivisions: Option<Vec<SubdivisionRecord>>,
    city: Option<CityRecord>,
}

#[derive(Deserialize, Debug)]
struct CountryRecord {
    iso_code: Option<String>,
}

#[derive(Deserialize, Debug)]
struct SubdivisionRecord {
    names: Option<BTreeMap<String, String>>,
}

#[derive(Deserialize, Debug)]
struct CityRecord {
    names: Option<BTreeMap<String, String>>,
}

impl GeoIpReader {
    /// Open a `MaxMind` `.mmdb` file from disk.
    ///
    /// # Errors
    ///
    /// Returns `MaxMindDbError` if the file cannot be read or is not a valid
    /// `MaxMind` DB.
    pub fn open(path: &Path) -> Result<Self, MaxMindDbError> {
        let reader = Reader::open_readfile(path)?;
        Ok(Self {
            reader: Arc::new(reader),
        })
    }

    /// Look up the ISO 3166-1 alpha-2 country code for an IP address string.
    ///
    /// Returns `None` if the IP cannot be parsed, is not found in the database,
    /// or the record has no country code.
    #[must_use]
    pub fn lookup_country(&self, ip: &str) -> Option<String> {
        let addr: IpAddr = ip.parse().ok()?;
        let record: GeoIpRecord = match self.reader.lookup(addr).and_then(|r| r.decode()) {
            Ok(Some(r)) => r,
            Ok(None) => {
                debug!(ip = %ip, "geoip_country_lookup_miss");
                return None;
            }
            Err(e) => {
                debug!(ip = %ip, error = %e, "geoip_country_lookup_miss");
                return None;
            }
        };
        record.country.and_then(|c| c.iso_code)
    }

    /// Look up country code, region, and city for an IP address string.
    ///
    /// Returns `None` if the IP cannot be parsed or is not in the database.
    /// Individual fields within the result may be `None` if the database
    /// lacks that level of detail (e.g., a Country-only database).
    #[must_use]
    pub fn lookup_city(&self, ip: &str) -> Option<GeoLookup> {
        let addr: IpAddr = ip.parse().ok()?;
        let record: GeoIpRecord = match self.reader.lookup(addr).and_then(|r| r.decode()) {
            Ok(Some(r)) => r,
            Ok(None) => {
                debug!(ip = %ip, "geoip_city_lookup_miss");
                return None;
            }
            Err(e) => {
                debug!(ip = %ip, error = %e, "geoip_city_lookup_miss");
                return None;
            }
        };

        let country_code = record.country.and_then(|c| c.iso_code);

        let region = record
            .subdivisions
            .and_then(|subs| subs.into_iter().next())
            .and_then(|s| s.names)
            .and_then(|mut n: BTreeMap<String, String>| n.remove("en"));

        let city = record
            .city
            .and_then(|c| c.names)
            .and_then(|mut n: BTreeMap<String, String>| n.remove("en"));

        Some(GeoLookup {
            country_code,
            region,
            city,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn invalid_ip_does_not_parse() {
        let result: Option<IpAddr> = "not-an-ip".parse().ok();
        assert!(result.is_none());
    }

    #[test]
    fn empty_ip_does_not_parse() {
        let result: Option<IpAddr> = "".parse().ok();
        assert!(result.is_none());
    }

    #[test]
    fn geo_lookup_default_is_all_none() {
        let lookup = GeoLookup::default();
        assert!(lookup.country_code.is_none());
        assert!(lookup.region.is_none());
        assert!(lookup.city.is_none());
    }
}
