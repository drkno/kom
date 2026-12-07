//! `kom-ingest` configuration: a TOML file listing data sources.
//!
//! ```toml
//! [[sources]]
//! kind = "ecowitt"
//! location = "home"
//! listen = "0.0.0.0:8090"
//!
//! [[sources]]
//! kind = "echonet"
//! location = "home"
//! room = "Living room"
//! host = "192.168.1.50"
//! ```
//!
//! Every source names the location it measures, which is written as the
//! `location` tag so one bucket can hold several sites.

use serde::Deserialize;
use std::collections::HashSet;
use std::net::{IpAddr, SocketAddr};
use std::path::PathBuf;
use std::time::Duration;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum ConfigError {
    #[error("cannot read {path}: {source}")]
    Read {
        path: String,
        source: std::io::Error,
    },
    #[error("invalid config: {0}")]
    Parse(#[from] toml::de::Error),
    #[error("invalid config: {0}")]
    Invalid(String),
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct IngestConfig {
    /// Local address ECHONET Lite replies are received on. Devices always
    /// reply to port 3610, so the port should stay 3610 (and be reachable:
    /// in a container, publish 3610/udp).
    #[serde(default = "default_echonet_bind")]
    pub echonet_bind: SocketAddr,

    #[serde(default)]
    pub sources: Vec<SourceConfig>,
}

#[derive(Debug, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase", deny_unknown_fields)]
pub enum SourceConfig {
    Ecowitt(EcowittConfig),
    Echonet(EchonetConfig),
}

/// Receives the "Customized" upload of an Ecowitt gateway (GW1000, GW1100,
/// GW2000, ...), set to the Ecowitt protocol.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EcowittConfig {
    pub location: String,
    /// Address and port to listen on, e.g. "0.0.0.0:8090".
    pub listen: SocketAddr,
    /// Only accept uploads from these addresses. Empty accepts anyone who
    /// can reach the port.
    #[serde(default)]
    pub allow: Vec<IpAddr>,
    /// Only accept uploads carrying this PASSKEY (shown in the gateway's
    /// own uploads; a hash of its MAC address).
    #[serde(default)]
    pub passkey: Option<String>,
    /// Measurement to write to.
    #[serde(default = "default_weather_measurement")]
    pub measurement: String,
    /// File keeping the gauge's last running rain total, so the rain since
    /// the last reading before a restart is still counted. Must be writable.
    #[serde(default)]
    pub state_file: Option<PathBuf>,
}

/// Polls an ECHONET Lite home air conditioner (e.g. a Mitsubishi Wi-Fi
/// adapter with ECHONET Lite turned on) for its room temperature and state.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EchonetConfig {
    pub location: String,
    /// Room name, shown in the UI.
    pub room: String,
    pub host: IpAddr,
    /// ECHONET object to query, as 6 hex digits. 013001 is the first home
    /// air conditioner on the device.
    #[serde(default = "default_eoj")]
    pub object: String,
    #[serde(
        default = "default_interval",
        deserialize_with = "deserialize_duration"
    )]
    pub interval: Duration,
    /// Only accept replies whose source address is `host`. Leave off if NAT
    /// or a proxy in front of kom-ingest changes the sender's address.
    #[serde(default)]
    pub strict_sender: bool,
}

fn default_echonet_bind() -> SocketAddr {
    SocketAddr::from(([0, 0, 0, 0], 3610))
}

fn default_weather_measurement() -> String {
    "weather".to_string()
}

fn default_eoj() -> String {
    "013001".to_string()
}

/// Parses durations such as "60s", "2m", "1h" or "1m30s" (whole numbers of
/// hours, minutes and seconds).
pub fn parse_duration(text: &str) -> Option<Duration> {
    let mut total = 0u64;
    let mut number = String::new();
    let mut any = false;
    for c in text.trim().chars() {
        if c.is_ascii_digit() {
            number.push(c);
            continue;
        }
        let unit = match c {
            'h' => 3600,
            'm' => 60,
            's' => 1,
            _ => return None,
        };
        let value: u64 = number.parse().ok()?;
        total = total.checked_add(value.checked_mul(unit)?)?;
        number.clear();
        any = true;
    }
    (any && number.is_empty()).then(|| Duration::from_secs(total))
}

fn deserialize_duration<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Duration, D::Error> {
    let text = String::deserialize(d)?;
    parse_duration(&text).ok_or_else(|| {
        serde::de::Error::custom(format!(
            "invalid duration {text:?}; use e.g. \"60s\", \"2m\" or \"1m30s\""
        ))
    })
}

fn default_interval() -> Duration {
    Duration::from_secs(60)
}

impl EchonetConfig {
    /// The configured object as its three bytes (class group, class, instance).
    pub fn object_bytes(&self) -> Result<[u8; 3], ConfigError> {
        parse_eoj(&self.object)
    }
}

fn parse_eoj(text: &str) -> Result<[u8; 3], ConfigError> {
    let invalid = || ConfigError::Invalid(format!("object {text:?} must be 6 hex digits"));
    if text.len() != 6 {
        return Err(invalid());
    }
    let mut out = [0u8; 3];
    for (i, byte) in out.iter_mut().enumerate() {
        *byte = u8::from_str_radix(text.get(i * 2..i * 2 + 2).ok_or_else(invalid)?, 16)
            .map_err(|_| invalid())?;
    }
    Ok(out)
}

/// Location ids end up in Flux queries in the web server, so keep them plain.
pub fn is_valid_location(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == '.')
}

impl IngestConfig {
    pub fn load(path: &str) -> Result<Self, ConfigError> {
        let text = std::fs::read_to_string(path).map_err(|source| ConfigError::Read {
            path: path.to_string(),
            source,
        })?;
        Self::parse(&text)
    }

    pub fn parse(text: &str) -> Result<Self, ConfigError> {
        let config: IngestConfig = toml::from_str(text)?;
        config.validate()?;
        Ok(config)
    }

    fn validate(&self) -> Result<(), ConfigError> {
        if self.sources.is_empty() {
            return Err(ConfigError::Invalid("no [[sources]] configured".into()));
        }
        let mut listens = HashSet::new();
        let mut state_files = HashSet::new();
        let mut rooms = HashSet::new();
        for source in &self.sources {
            let location = match source {
                SourceConfig::Ecowitt(c) => {
                    if !listens.insert(c.listen) {
                        return Err(ConfigError::Invalid(format!(
                            "two ecowitt sources listen on {}",
                            c.listen
                        )));
                    }
                    if c.measurement.trim().is_empty() {
                        return Err(ConfigError::Invalid("measurement must not be empty".into()));
                    }
                    if let Some(path) = &c.state_file
                        && !state_files.insert(path)
                    {
                        return Err(ConfigError::Invalid(format!(
                            "two ecowitt sources share the state file {}",
                            path.display()
                        )));
                    }
                    &c.location
                }
                SourceConfig::Echonet(c) => {
                    c.object_bytes()?;
                    if c.room.trim().is_empty() {
                        return Err(ConfigError::Invalid("room must not be empty".into()));
                    }
                    if c.interval < Duration::from_secs(10) {
                        return Err(ConfigError::Invalid(format!(
                            "interval for {} must be at least 10s",
                            c.room
                        )));
                    }
                    if !rooms.insert((c.location.clone(), c.room.clone())) {
                        return Err(ConfigError::Invalid(format!(
                            "room {:?} is configured twice for {}",
                            c.room, c.location
                        )));
                    }
                    &c.location
                }
            };
            if !is_valid_location(location) {
                return Err(ConfigError::Invalid(format!(
                    "location {location:?} may only contain letters, digits, '-', '_' and '.'"
                )));
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_full_example() {
        let config = IngestConfig::parse(
            r#"
            [[sources]]
            kind = "ecowitt"
            location = "home"
            listen = "0.0.0.0:8090"
            allow = ["192.168.1.10"]

            [[sources]]
            kind = "echonet"
            location = "home"
            room = "Living room"
            host = "192.168.1.50"
            interval = "2m"
            "#,
        )
        .unwrap();
        assert_eq!(config.sources.len(), 2);
        assert_eq!(config.echonet_bind.port(), 3610);
        let SourceConfig::Echonet(echonet) = &config.sources[1] else {
            panic!("expected echonet");
        };
        assert_eq!(echonet.interval, Duration::from_secs(120));
        assert_eq!(echonet.object_bytes().unwrap(), [0x01, 0x30, 0x01]);
    }

    #[test]
    fn parses_durations() {
        assert_eq!(parse_duration("60s"), Some(Duration::from_secs(60)));
        assert_eq!(parse_duration("2m"), Some(Duration::from_secs(120)));
        assert_eq!(parse_duration("1h"), Some(Duration::from_secs(3600)));
        assert_eq!(parse_duration(" 1m30s "), Some(Duration::from_secs(90)));
        for bad in [
            "",
            "60",
            "s",
            "1.5m",
            "-1s",
            "1 m",
            "5d",
            "99999999999999999999h",
        ] {
            assert_eq!(parse_duration(bad), None, "accepted {bad:?}");
        }
    }

    #[test]
    fn rejects_bad_configs() {
        for bad in [
            "",
            r#"[[sources]]
               kind = "ecowitt"
               location = "bad location"
               listen = "0.0.0.0:1""#,
            r#"[[sources]]
               kind = "echonet"
               location = "home"
               room = "A"
               host = "10.0.0.1"
               object = "01300""#,
            r#"[[sources]]
               kind = "echonet"
               location = "home"
               room = "A"
               host = "10.0.0.1"
               interval = "1s""#,
            r#"[[sources]]
               kind = "nope"
               location = "home""#,
            r#"[[sources]]
               kind = "ecowitt"
               location = "home"
               listen = "0.0.0.0:1"
               typo = 1"#,
        ] {
            assert!(IngestConfig::parse(bad).is_err(), "accepted: {bad}");
        }
    }
}
