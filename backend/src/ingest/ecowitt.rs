//! Receives Ecowitt gateway uploads ("Customized" server, Ecowitt protocol).
//!
//! The gateway POSTs a form in imperial units. Readings are converted to
//! metric and renamed the same way the `ecowitt_listener` container did
//! (`tempf` -> `tempc`, `windspeedmph` -> `windspeedkph`, `rainratein` ->
//! `rainratemm`, `baromrelin` -> `baromrelhpa`, ...), so data written before
//! and after the switch lines up in one series. Fields whose names carry no
//! unit (`tf_ch1`, `rrain_piezo`, `vpd`, ...) keep their names but are still
//! converted (to °C, mm and kPa).
//!
//! Each upload with a running rain total (`totalrainmm`) also gets `rainmm`,
//! the rain since the previous upload (see [`super::rain`]), and each with a
//! wind direction gets it as a unit vector, `winddir_east` and
//! `winddir_north`, which InfluxDB can average (a mean of 350° and 10° must
//! be 0°, not 180°).

use super::config::EcowittConfig;
use super::line::{FieldValue, Point, now_ns};
use super::rain::RainCounter;
use super::writer::Writer;
use axum::{
    Router,
    body::Bytes,
    extract::{ConnectInfo, DefaultBodyLimit, State},
    http::StatusCode,
    routing::any,
};
use std::collections::HashMap;
use std::net::{IpAddr, SocketAddr};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Form fields that describe the upload rather than a reading.
const METADATA: [&str; 5] = ["PASSKEY", "stationtype", "dateutc", "freq", "model"];
const MAX_BODY_BYTES: usize = 64 * 1024;
/// A gateway with every sensor sends well under 200 fields.
const MAX_FIELDS: usize = 200;
const MAX_KEY_LEN: usize = 64;
/// Gateways upload at most every 16 s; anything faster is dropped.
const MIN_UPLOAD_GAP: Duration = Duration::from_secs(5);
const MAX_TRACKED_SENDERS: usize = 1024;

const KPH_PER_MPH: f64 = 1.609344;
const MM_PER_INCH: f64 = 25.4;
const HPA_PER_INHG: f64 = 33.8639;
const KPA_PER_INHG: f64 = HPA_PER_INHG / 10.0;

struct Listener {
    config: EcowittConfig,
    writer: Writer,
    last_upload: Mutex<HashMap<IpAddr, Instant>>,
    rain: Mutex<RainCounter>,
}

impl Listener {
    /// False when `sender` uploaded less than `MIN_UPLOAD_GAP` ago.
    fn admit(&self, sender: IpAddr) -> bool {
        let now = Instant::now();
        let mut seen = self.last_upload.lock().unwrap_or_else(|e| e.into_inner());
        if seen.len() >= MAX_TRACKED_SENDERS {
            seen.retain(|_, at| now.duration_since(*at) < MIN_UPLOAD_GAP);
        }
        match seen.get(&sender) {
            Some(at) if now.duration_since(*at) < MIN_UPLOAD_GAP => false,
            _ => {
                if seen.len() < MAX_TRACKED_SENDERS {
                    seen.insert(sender, now);
                }
                true
            }
        }
    }
}

/// Field names become Influx schema, so keep them plain and short.
fn is_valid_key(key: &str) -> bool {
    !key.is_empty()
        && key.len() <= MAX_KEY_LEN
        && key.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// Converts one upload into a point. `None` when it holds no readings.
pub fn to_point(
    form: &[(String, String)],
    measurement: &str,
    location: &str,
    sender: &str,
    timestamp_ns: i128,
) -> Option<Point> {
    let model = form
        .iter()
        .find(|(k, _)| k == "model")
        .map(|(_, v)| v.as_str())
        .unwrap_or_default();
    let mut point = Point::new(measurement, timestamp_ns)
        .tag("location", location)
        .tag("model", model)
        .tag("submitted_by", sender);
    let mut count = 0;
    for (key, value) in form {
        if METADATA.contains(&key.as_str()) || !is_valid_key(key) {
            continue;
        }
        // Non-finite values are skipped here so they don't count towards the cap.
        let Some(raw) = value.trim().parse::<f64>().ok().filter(|v| v.is_finite()) else {
            continue;
        };
        if count == MAX_FIELDS {
            break;
        }
        count += 1;
        let (name, converted) = convert(key, raw);
        point = point.float(&name, converted);
    }
    let direction = point.fields().iter().find_map(|(name, value)| match value {
        FieldValue::Float(v) if name == "winddir" => Some(*v),
        _ => None,
    });
    if let Some(degrees) = direction {
        let (east, north) = degrees.to_radians().sin_cos();
        point = point
            .float("winddir_east", east)
            .float("winddir_north", north);
    }
    point.has_fields().then_some(point)
}

/// Maps an Ecowitt field to its metric name and value.
fn convert(key: &str, value: f64) -> (String, f64) {
    // Temperatures: tempf, tempinf, temp1f..temp8f.
    if key.starts_with("temp") && key.ends_with('f') {
        let name = format!("{}c", &key[..key.len() - 1]);
        return (name, fahrenheit_to_celsius(value));
    }
    // Soil (WN34, tf_ch1..8) and CO2 sensor (WH45, tf_co2) temperatures.
    if key.starts_with("tf_") && !key.contains("batt") {
        return (key.to_string(), fahrenheit_to_celsius(value));
    }
    // Piezo gauge (WS90) rain amounts and rate; srain_piezo is a raining flag.
    if key.ends_with("rain_piezo") && key != "srain_piezo" {
        return (key.to_string(), value * MM_PER_INCH);
    }
    if key == "vpd" {
        return (key.to_string(), value * KPA_PER_INHG);
    }
    if key == "maxdailygust" {
        return ("maxdailygustkph".to_string(), value * KPH_PER_MPH);
    }
    if key.contains("mph") {
        return (key.replacen("mph", "kph", 1), value * KPH_PER_MPH);
    }
    if key.starts_with("barom") && key.ends_with("in") {
        let name = format!("{}hpa", &key[..key.len() - 2]);
        return (name, value * HPA_PER_INHG);
    }
    if key.contains("rain") && key.ends_with("in") {
        let name = format!("{}mm", &key[..key.len() - 2]);
        return (name, value * MM_PER_INCH);
    }
    (key.to_string(), value)
}

/// Adds `rainmm`, the rain since the last upload, to a point carrying the
/// running total. The first upload has nothing to compare with and gets none.
pub fn add_rain(point: Point, counter: &mut RainCounter) -> Point {
    let total = point.fields().iter().find_map(|(name, value)| match value {
        FieldValue::Float(v) if name == "totalrainmm" => Some(*v),
        _ => None,
    });
    match total.and_then(|total| counter.next(total)) {
        Some(rain) => point.float("rainmm", rain),
        None => point,
    }
}

fn fahrenheit_to_celsius(value: f64) -> f64 {
    (value - 32.0) * 5.0 / 9.0
}

async fn receive(
    State(listener): State<Arc<Listener>>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    body: Bytes,
) -> StatusCode {
    let sender = peer.ip().to_canonical();
    let config = &listener.config;
    if !config.allow.is_empty() && !config.allow.contains(&sender) {
        tracing::warn!(%sender, "ecowitt upload from an address not in `allow`; ignored");
        return StatusCode::FORBIDDEN;
    }
    if !listener.admit(sender) {
        tracing::debug!(%sender, "ecowitt upload too soon after the last; ignored");
        return StatusCode::TOO_MANY_REQUESTS;
    }
    let Ok(form) = serde_urlencoded::from_bytes::<Vec<(String, String)>>(&body) else {
        tracing::warn!(%sender, "ecowitt upload is not a form; ignored");
        return StatusCode::BAD_REQUEST;
    };
    if let Some(expected) = &config.passkey {
        let given = form.iter().find(|(k, _)| k == "PASSKEY").map(|(_, v)| v);
        if given != Some(expected) {
            tracing::warn!(%sender, "ecowitt upload with the wrong PASSKEY; ignored");
            return StatusCode::FORBIDDEN;
        }
    }
    let Some(point) = to_point(
        &form,
        &config.measurement,
        &config.location,
        &sender.to_string(),
        now_ns(),
    ) else {
        return StatusCode::BAD_REQUEST;
    };
    let point = add_rain(
        point,
        &mut listener.rain.lock().unwrap_or_else(|e| e.into_inner()),
    );
    tracing::debug!(%sender, fields = point.fields().len(), "ecowitt upload");
    listener.writer.send(vec![point]);
    StatusCode::OK
}

/// Serves uploads on `config.listen` until the process exits. The gateway's
/// configured path doesn't matter: any path is accepted.
pub async fn run(config: EcowittConfig, writer: Writer) -> std::io::Result<()> {
    let address = config.listen;
    let rain = Mutex::new(RainCounter::load(config.state_file.clone()));
    let listener = Arc::new(Listener {
        config,
        writer,
        last_upload: Mutex::new(HashMap::new()),
        rain,
    });
    let app = Router::new()
        .fallback(any(receive))
        .layer(DefaultBodyLimit::max(MAX_BODY_BYTES))
        .with_state(listener);
    let socket = tokio::net::TcpListener::bind(address).await?;
    tracing::info!(%address, "listening for ecowitt uploads");
    axum::serve(
        socket,
        app.into_make_service_with_connect_info::<SocketAddr>(),
    )
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    fn field(point: &Point, name: &str) -> f64 {
        match point.fields().iter().find(|(k, _)| k == name) {
            Some((_, FieldValue::Float(v))) => *v,
            other => panic!("{name}: {other:?}"),
        }
    }

    #[test]
    fn converts_a_gw1100_upload_like_the_old_listener() {
        let body = "PASSKEY=ABC&stationtype=GW1100C_V2.4.3&runtime=77288&heap=24220&dateutc=2026-12-05+03:38:03\
            &tempinf=80.24&humidityin=62&baromrelin=29.483&baromabsin=29.483&tempf=78.44&humidity=64\
            &vpd=0.353&winddir=147&winddir_avg10m=142&windspeedmph=3.34&windgustmph=5.70&maxdailygust=7.78\
            &solarradiation=941.59&uv=9&rainratein=0.000&eventrainin=0.118&hourlyrainin=0.000\
            &dailyrainin=0.000&weeklyrainin=0.248&monthlyrainin=0.118&yearlyrainin=28.157\
            &totalrainin=28.157&wh65batt=0&freq=433M&model=GW1100C&interval=60";
        let form: Vec<(String, String)> = serde_urlencoded::from_str(body).unwrap();
        let point = to_point(&form, "weather", "home", "192.168.1.10", 1).unwrap();

        assert_eq!(point.measurement(), "weather");
        let mut tags = point.tags().to_vec();
        tags.sort();
        assert_eq!(
            tags,
            vec![
                ("location".into(), "home".into()),
                ("model".into(), "GW1100C".into()),
                ("submitted_by".into(), "192.168.1.10".into()),
            ]
        );
        let names: Vec<&str> = point.fields().iter().map(|(k, _)| k.as_str()).collect();
        for expected in [
            "tempc",
            "tempinc",
            "humidity",
            "humidityin",
            "baromrelhpa",
            "baromabshpa",
            "windspeedkph",
            "windgustkph",
            "maxdailygustkph",
            "winddir",
            "winddir_avg10m",
            "rainratemm",
            "eventrainmm",
            "hourlyrainmm",
            "dailyrainmm",
            "weeklyrainmm",
            "monthlyrainmm",
            "yearlyrainmm",
            "totalrainmm",
            "solarradiation",
            "uv",
            "vpd",
            "wh65batt",
            "heap",
            "runtime",
            "interval",
        ] {
            assert!(names.contains(&expected), "missing {expected}: {names:?}");
        }
        for dropped in ["PASSKEY", "stationtype", "dateutc", "freq", "model"] {
            assert!(!names.contains(&dropped), "kept {dropped}");
        }
        assert!((field(&point, "tempc") - 25.8).abs() < 1e-9);
        assert!((field(&point, "tempinc") - 26.8).abs() < 1e-9);
        assert!((field(&point, "eventrainmm") - 2.9972).abs() < 1e-9);
        assert!((field(&point, "windspeedkph") - 5.375).abs() < 1e-3);
        assert!((field(&point, "baromrelhpa") - 998.41).abs() < 0.01);
        assert_eq!(field(&point, "humidity"), 64.0);
        // winddir=147: south-east, so east and south.
        assert!((field(&point, "winddir_east") - 147f64.to_radians().sin()).abs() < 1e-12);
        assert!(field(&point, "winddir_north") < 0.0);
    }

    #[test]
    fn converts_every_imperial_field_including_unitless_names() {
        let body = "tempf=64.4&baromrelin=29.851&vpd=0.268&windspeedmph=6.93&windgustmph=10.29\
            &maxdailygust=25.05&windspdmph_avg10m=5&tf_ch1=68.0&tf_co2=50&tf_batt1=1.5\
            &rrain_piezo=0.1&last24hrain_piezo=1&srain_piezo=1&model=GW1100C";
        let form: Vec<(String, String)> = serde_urlencoded::from_str(body).unwrap();
        let point = to_point(&form, "weather", "home", "192.168.1.10", 1).unwrap();

        // 11.2 m/s on the gateway's own display is 25.05 mph.
        assert!((field(&point, "maxdailygustkph") - 40.314).abs() < 1e-3);
        assert!((field(&point, "windspeedkph") - 11.153).abs() < 1e-3);
        assert!((field(&point, "windgustkph") - 16.560).abs() < 1e-3);
        assert!((field(&point, "windspdkph_avg10m") - 8.047).abs() < 1e-3);
        assert!((field(&point, "baromrelhpa") - 1010.87).abs() < 0.01);
        assert!((field(&point, "vpd") - 0.9076).abs() < 1e-4);
        assert!((field(&point, "tf_ch1") - 20.0).abs() < 1e-9);
        assert!((field(&point, "tf_co2") - 10.0).abs() < 1e-9);
        assert!((field(&point, "rrain_piezo") - 2.54).abs() < 1e-9);
        assert!((field(&point, "last24hrain_piezo") - 25.4).abs() < 1e-9);
        assert_eq!(field(&point, "tf_batt1"), 1.5);
        assert_eq!(field(&point, "srain_piezo"), 1.0);
    }

    #[test]
    fn drops_values_and_keys_influx_would_reject() {
        let body = "tempf=NaN&humidity=inf&uv=-inf&=5&bad%5C=1&a%3Db=1&good=2&x%20y=3";
        let form: Vec<(String, String)> = serde_urlencoded::from_str(body).unwrap();
        let point = to_point(&form, "weather", "home", "1.2.3.4", 1).unwrap();
        let names: Vec<&str> = point.fields().iter().map(|(k, _)| k.as_str()).collect();
        assert_eq!(names, vec!["good"]);
    }

    #[test]
    fn caps_fields_per_upload() {
        let form: Vec<(String, String)> = (0..1000)
            .map(|i| (format!("f{i}"), "1".to_string()))
            .collect();
        let point = to_point(&form, "weather", "home", "1.2.3.4", 1).unwrap();
        assert_eq!(point.fields().len(), MAX_FIELDS);
    }

    #[test]
    fn adds_the_rain_since_the_last_upload() {
        let upload = |total: &str| {
            let form: Vec<(String, String)> =
                serde_urlencoded::from_str(&format!("totalrainin={total}&tempf=60")).unwrap();
            to_point(&form, "weather", "home", "1.2.3.4", 1).unwrap()
        };
        let rain = |point: &Point| {
            point.fields().iter().find_map(|(k, v)| match v {
                FieldValue::Float(v) if k == "rainmm" => Some(*v),
                _ => None,
            })
        };
        let mut counter = RainCounter::load(None);
        assert_eq!(rain(&add_rain(upload("1.000"), &mut counter)), None);
        let after = add_rain(upload("1.010"), &mut counter);
        assert!((rain(&after).unwrap() - 0.254).abs() < 1e-9);
        // Reset: 0.02 in counted since.
        let reset = add_rain(upload("0.020"), &mut counter);
        assert!((rain(&reset).unwrap() - 0.508).abs() < 1e-9);
        // Uploads without the total are left alone.
        let form = vec![("tempf".to_string(), "60".to_string())];
        let point = to_point(&form, "weather", "home", "1.2.3.4", 1).unwrap();
        assert_eq!(rain(&add_rain(point, &mut counter)), None);
    }

    #[test]
    fn upload_without_readings_is_rejected() {
        let form = vec![("PASSKEY".to_string(), "x".to_string())];
        assert!(to_point(&form, "weather", "home", "1.2.3.4", 1).is_none());
    }
}
