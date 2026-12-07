//! The locations kom shows, and everything that differs between them:
//! name, coordinates, time zone, indoor sensor name and radar.
//!
//! Locations come from a TOML file (`KOM_CONFIG`) with one `[[locations]]`
//! table each. Without one, the older single-location environment variables
//! (`LOCATION`, `LAT`, `LONG`, `SITE_NAME`, `RADAR_ID`, ...) describe one.

use crate::flux::LocationFilter;
use crate::radar::{self, RadarCache};
use crate::zone::Zone;
use serde::Deserialize;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use sunrise::Coordinates;

/// One location as written in `kom.toml`.
#[derive(Debug, Clone, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub(crate) struct LocationConfig {
    /// The `location` tag kom-ingest writes for it.
    pub(crate) id: String,
    /// Place name for the header and location picker.
    #[serde(default)]
    pub(crate) name: String,
    pub(crate) lat: f64,
    pub(crate) long: f64,
    /// IANA zone its days are counted and shown in, e.g. "Australia/Melbourne".
    /// Defaults to the server's own zone.
    #[serde(default)]
    pub(crate) timezone: Option<String>,
    /// Name of the weather station console's own indoor sensor.
    #[serde(default)]
    pub(crate) indoor_name: Option<String>,
    /// BOM radar product, e.g. "IDR023". Unset hides the Radar tab.
    #[serde(default)]
    pub(crate) radar_id: Option<String>,
    #[serde(default)]
    pub(crate) radar_name: Option<String>,
    /// Also show points with no location tag (written before kom-ingest).
    #[serde(default)]
    pub(crate) include_untagged: bool,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct ConfigFile {
    locations: Vec<LocationConfig>,
}

/// Parses `kom.toml`.
pub(crate) fn parse_config(text: &str) -> Result<Vec<LocationConfig>, String> {
    let file: ConfigFile = toml::from_str(text).map_err(|e| e.to_string())?;
    Ok(file.locations)
}

/// A location ready to serve.
pub(crate) struct Site {
    /// Empty only for the env-configured "everything in the bucket" site.
    pub(crate) id: String,
    pub(crate) name: String,
    pub(crate) filter: LocationFilter,
    pub(crate) coordinates: Coordinates,
    pub(crate) timezone: Zone,
    pub(crate) indoor_name: String,
    pub(crate) radar: Option<(Arc<RadarCache>, String)>,
}

/// Checks every location and builds the sites, in file order (the first is
/// the default). Locations on the same radar share one cache of its images.
pub(crate) fn build_sites(
    locations: Vec<LocationConfig>,
    default_timezone: &str,
) -> Result<Vec<Site>, String> {
    if locations.is_empty() {
        return Err("no locations configured".into());
    }
    let mut seen = HashSet::new();
    let mut radars: HashMap<String, Arc<RadarCache>> = HashMap::new();
    let mut sites = Vec::with_capacity(locations.len());
    let single = locations.len() == 1;
    for location in locations {
        let id = location.id.clone();
        // Only a lone env-configured location may leave the id empty, which
        // means "every point in the bucket".
        let everything = id.is_empty() && single;
        if !everything && !kom::ingest::config::is_valid_location(&id) {
            return Err(format!(
                "location id {id:?} may only contain letters, digits, '-', '_' and '.'"
            ));
        }
        if !seen.insert(id.clone()) {
            return Err(format!("location {id:?} is listed twice"));
        }
        let coordinates = Coordinates::new(location.lat, location.long)
            .ok_or_else(|| format!("location {id:?}: lat/long out of range"))?;
        let zone_name = location
            .timezone
            .clone()
            .unwrap_or_else(|| default_timezone.to_string());
        let timezone = Zone::get(&zone_name)
            .ok_or_else(|| format!("location {id:?}: unknown time zone {zone_name:?}"))?;
        let radar = match location.radar_id.filter(|r| !r.is_empty()) {
            Some(radar_id) if !radar::is_valid_radar_id(&radar_id) => {
                return Err(format!(
                    "location {id:?}: radar_id must be a BOM radar id such as IDR023"
                ));
            }
            Some(radar_id) => {
                let cache = radars
                    .entry(radar_id.clone())
                    .or_insert_with(|| Arc::new(RadarCache::new(radar_id)))
                    .clone();
                Some((cache, location.radar_name.unwrap_or_default()))
            }
            None => None,
        };
        let filter = if id.is_empty() {
            LocationFilter::All
        } else {
            LocationFilter::Only {
                id: id.clone(),
                include_untagged: location.include_untagged,
            }
        };
        sites.push(Site {
            id,
            name: location.name,
            filter,
            coordinates,
            timezone,
            indoor_name: location
                .indoor_name
                .filter(|n| !n.is_empty())
                .unwrap_or_else(|| "Inside".to_string()),
            radar,
        });
    }
    Ok(sites)
}

#[cfg(test)]
mod tests {
    use super::*;

    const TWO: &str = r#"
[[locations]]
id = "home"
name = "Melbourne"
lat = -37.81
long = 144.96
timezone = "Australia/Melbourne"
radar_id = "IDR023"
radar_name = "Melbourne (Laverton) 128 km"

[[locations]]
id = "beach"
name = "Beach house"
lat = -34.9
long = 138.6
timezone = "Australia/Adelaide"
radar_id = "IDR643"
"#;

    #[test]
    fn parses_and_builds_each_location_with_its_own_settings() {
        let sites = build_sites(parse_config(TWO).unwrap(), "UTC").unwrap();
        assert_eq!(sites.len(), 2);
        assert_eq!(sites[0].id, "home");
        assert_eq!(sites[0].timezone, Zone::get("Australia/Melbourne").unwrap());
        assert_eq!(
            sites[0].radar.as_ref().unwrap().1,
            "Melbourne (Laverton) 128 km"
        );
        assert_eq!(sites[0].indoor_name, "Inside");
        assert_eq!(sites[1].timezone, Zone::get("Australia/Adelaide").unwrap());
        assert!(matches!(&sites[1].filter, LocationFilter::Only { id, .. } if id == "beach"));
    }

    #[test]
    fn locations_on_one_radar_share_its_cache() {
        let text = TWO.replace("IDR643", "IDR023");
        let sites = build_sites(parse_config(&text).unwrap(), "UTC").unwrap();
        let (a, b) = (
            &sites[0].radar.as_ref().unwrap().0,
            &sites[1].radar.as_ref().unwrap().0,
        );
        assert!(Arc::ptr_eq(a, b));
    }

    #[test]
    fn missing_timezone_uses_the_default() {
        let text = TWO.replace("timezone = \"Australia/Adelaide\"\n", "");
        let sites = build_sites(parse_config(&text).unwrap(), "Australia/Perth").unwrap();
        assert_eq!(sites[1].timezone, Zone::get("Australia/Perth").unwrap());
    }

    #[test]
    fn rejects_bad_config() {
        let bad = |text: String| build_sites(parse_config(&text).unwrap(), "UTC").is_err();
        assert!(bad(TWO.replace("\"beach\"", "\"home\"")), "duplicate id");
        assert!(bad(TWO.replace("\"beach\"", "\"a b\"")), "invalid id");
        assert!(
            bad(TWO.replace("Australia/Adelaide", "Mars/Olympus")),
            "unknown zone"
        );
        assert!(bad(TWO.replace("IDR643", "../etc")), "bad radar id");
        assert!(bad(TWO.replace("lat = -34.9", "lat = -134.9")), "bad lat");
        assert!(
            parse_config("[[locations]]\nid = \"x\"\nlat = 1\nlong = 2\ncolour = 3\n").is_err()
        );
        assert!(build_sites(Vec::new(), "UTC").is_err());
    }
}
