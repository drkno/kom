mod flux;
mod influx;
mod radar;
mod types;

use axum::{
    Json, Router,
    extract::{Query, State},
    http::{HeaderName, HeaderValue, StatusCode, header},
    response::IntoResponse,
    routing::get,
};
use chrono::{DateTime, Local, NaiveTime, TimeDelta};
use clap::Parser;
use dotenvy::dotenv;
use serde::Deserialize;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use sunrise::{Coordinates, SolarDay, SolarEvent};
use thiserror::Error;
use tokio::signal;
use tower::limit::GlobalConcurrencyLimitLayer;
use tower_http::services::{ServeDir, ServeFile};
use tower_http::set_header::SetResponseHeaderLayer;
use tower_http::timeout::TimeoutLayer;
use tracing_subscriber::EnvFilter;

use crate::flux::{build_monthly_flux, build_range_flux, query_flux, query_flux_month_records};
use crate::influx::InfluxClient;
use crate::radar::RadarCache;
use crate::types::{HourRecordWithDerivedTypes, TodayDataWithDerivedTypes};

#[derive(Parser, Debug)]
#[command(version, about, long_about = None)]
struct Config {
    /// Latitude
    #[arg(long, env = "LAT")]
    lat: f64,

    /// Longitude
    #[arg(long, env = "LONG")]
    long: f64,

    /// InfluxDB URL
    #[arg(long, env = "INFLUX_URL")]
    influx_url: String,

    /// InfluxDB Token
    #[arg(long, env = "INFLUX_TOKEN", hide_env_values = true)]
    influx_token: String,

    /// InfluxDB Bucket
    #[arg(long, env = "INFLUX_BUCKET")]
    influx_bucket: String,

    /// InfluxDB Organization
    #[arg(long, env = "INFLUX_ORG", default_value = "default")]
    influx_org: String,

    /// Hostname to bind to
    #[arg(long, env = "HOSTNAME", default_value = "0.0.0.0")]
    host_name: String,

    /// Port number to bind to
    #[arg(long, env = "PORTNUMBER", default_value = "5000")]
    port_number: String,
}

/// Longest range `/api/past` will query (hourly rows).
const MAX_PAST_RANGE: TimeDelta = TimeDelta::days(92);
/// Longest range `/api/monthly` will query (monthly aggregates).
const MAX_MONTHLY_RANGE: TimeDelta = TimeDelta::days(11 * 366);
/// How long a `/api/monthly` result is reused before re-querying Influx.
const MONTHLY_CACHE_TTL: Duration = Duration::from_secs(15 * 60);
/// Upper bound on distinct cached `/api/monthly` ranges.
const MONTHLY_CACHE_MAX_ENTRIES: usize = 64;
/// Maximum time any API request may take before it is abandoned.
const API_TIMEOUT: Duration = Duration::from_secs(30);
/// Maximum number of API requests handled at once; the rest queue.
const API_MAX_CONCURRENCY: usize = 8;

const CONTENT_SECURITY_POLICY: &str = "default-src 'self'; \
script-src 'self'; \
style-src 'self' 'unsafe-inline'; \
img-src 'self' data: blob:; \
font-src 'self' data:; \
connect-src 'self'; \
object-src 'none'; \
base-uri 'self'; \
form-action 'self'; \
frame-ancestors 'none'";

type MonthlyCache = Mutex<HashMap<(String, String), (Instant, serde_json::Value)>>;

struct ServerState {
    client: InfluxClient,
    bucket: String,
    coordinates: Coordinates,
    radar: Arc<RadarCache>,
    monthly_cache: MonthlyCache,
}

#[derive(Debug, Error)]
enum ApiError {
    #[error("Bad request: {0}")]
    BadRequest(&'static str),

    #[error("No data available")]
    NoData,

    #[error("Influx query failed: {0}")]
    Influx(#[from] influx::InfluxError),

    #[error("Upstream error: {0}")]
    Upstream(String),

    #[error("Unexpected error: {0}")]
    Internal(String),
}

impl IntoResponse for ApiError {
    fn into_response(self) -> axum::response::Response {
        // Full detail goes to the server log only; clients get a generic
        // message so internal hostnames, queries and upstream errors don't leak.
        eprintln!("API error: {}", self);
        let (status, message) = match &self {
            ApiError::BadRequest(reason) => (StatusCode::BAD_REQUEST, *reason),
            ApiError::NoData => (StatusCode::SERVICE_UNAVAILABLE, "No data available"),
            ApiError::Upstream(_) => (StatusCode::BAD_GATEWAY, "Upstream service unavailable"),
            ApiError::Influx(_) | ApiError::Internal(_) => {
                (StatusCode::INTERNAL_SERVER_ERROR, "Internal server error")
            }
        };
        (status, Json(serde_json::json!({ "error": message }))).into_response()
    }
}

fn to_json<T: serde::Serialize>(value: T) -> Result<Json<serde_json::Value>, ApiError> {
    serde_json::to_value(value)
        .map(Json)
        .map_err(|e| ApiError::Internal(e.to_string()))
}

fn feels_like_temperature(tempc: f64, humidity: f64, windspeedkph: f64) -> f64 {
    // Australian Apparent Temperature (BOM)
    // Ref: http://www.bom.gov.au/info/thermal_comfort/
    // AT = Ta + 0.33×e − 0.70×ws − 4.00
    // Ta = Dry bulb temperature (°C)
    // e = Water vapour pressure (hPa)
    // ws = Wind speed (m/s) at an elevation of 10 meters

    let ta = tempc;
    let ws_ms = windspeedkph / 3.6;

    // Vapour Pressure (hPa) using Magnus formula approximation
    // e = (rh / 100) * 6.105 * exp((17.27 * Ta) / (237.7 + Ta))
    let e = (humidity / 100.0) * 6.105 * ((17.27 * ta) / (237.7 + ta)).exp();

    ta + (0.33 * e) - (0.70 * ws_ms) - 4.00
}

#[derive(Deserialize)]
struct RangeParams {
    start: String,
    end: String,
}

/// Validates a requested range and returns it re-serialised in canonical
/// RFC 3339 form. Only these re-serialised strings are ever interpolated into
/// Flux, never the raw query parameters.
fn parse_range(params: &RangeParams, max_range: TimeDelta) -> Result<(String, String), ApiError> {
    let start = DateTime::parse_from_rfc3339(&params.start)
        .map_err(|_| ApiError::BadRequest("Invalid start time"))?;
    let end = DateTime::parse_from_rfc3339(&params.end)
        .map_err(|_| ApiError::BadRequest("Invalid end time"))?;

    if end < start {
        return Err(ApiError::BadRequest("End must not be before start"));
    }
    if end.signed_duration_since(start) > max_range {
        return Err(ApiError::BadRequest("Requested range is too long"));
    }

    Ok((start.to_rfc3339(), end.to_rfc3339()))
}

async fn past(
    State(state): State<Arc<ServerState>>,
    Query(params): Query<RangeParams>,
) -> Result<Json<Vec<HourRecordWithDerivedTypes>>, ApiError> {
    let (start, end) = parse_range(&params, MAX_PAST_RANGE)?;
    // The first row only seeds the rainfall delta and is dropped below, so
    // query one extra hour to return every hour in the requested range.
    let seed_start = (DateTime::parse_from_rfc3339(&start).expect("parse_range returns RFC 3339")
        - TimeDelta::hours(1))
    .to_rfc3339();

    let flux = build_range_flux(&state.bucket, &seed_start, &end);
    let mut data = query_flux(&state, &flux).await?;
    data.sort_by_key(|r| r.time);

    let Some(first) = data.first() else {
        return Ok(Json(Vec::new()));
    };
    let mut last_total_rain = first.totalrainmm.max(0_f64);
    let mut result: Vec<HourRecordWithDerivedTypes> = Vec::new();
    for datum in data {
        let next_total_rain = datum.totalrainmm.max(0_f64);
        let delta = (next_total_rain - last_total_rain).max(0_f64);
        last_total_rain = next_total_rain;

        let mut result_datum = HourRecordWithDerivedTypes::from(datum);
        result_datum.totalrainmm = delta;
        result_datum.feelslike = feels_like_temperature(
            result_datum.tempc,
            result_datum.humidity,
            result_datum.windspeedkph,
        );
        result_datum.feelslikein =
            feels_like_temperature(result_datum.tempinc, result_datum.humidityin, 0_f64);
        result.push(result_datum);
    }
    // The first row only seeds the rain delta.
    result.remove(0);

    Ok(Json(result))
}

async fn today(State(state): State<Arc<ServerState>>) -> Result<Json<serde_json::Value>, ApiError> {
    let end = Local::now();
    let start = end
        .with_time(NaiveTime::from_hms_opt(0, 0, 0).unwrap())
        .unwrap();
    let flux = build_range_flux(&state.bucket, &start.to_rfc3339(), &end.to_rfc3339());
    let mut data = query_flux(&state, &flux).await?;
    data.sort_by_key(|r| r.time);

    // Shortly after midnight there may be no readings for today yet.
    let (Some(first), Some(last)) = (data.first(), data.last()) else {
        return Err(ApiError::NoData);
    };
    let mut result = TodayDataWithDerivedTypes::default();

    result.time = last.time;
    result.tempc = last.tempc;
    result.tempinc = last.tempinc;
    result.humidity = last.humidity;
    result.humidityin = last.humidityin;
    result.windspeedkph = last.windspeedkph;
    result.windgustkph = last.windgustkph;
    result.winddir = last.winddir.clone();
    result.rainratemm = last.rainratemm;
    result.totalrainmm = last.totalrainmm - first.totalrainmm;
    result.uv = last.uv;
    let solar_day = SolarDay::new(state.coordinates, Local::now().date_naive());
    // No sunrise/sunset exists during polar day or night.
    result.sunrise = solar_day
        .event_time(SolarEvent::Sunrise)
        .map(|t| t.with_timezone(&Local).to_rfc3339())
        .unwrap_or_default();
    result.sunset = solar_day
        .event_time(SolarEvent::Sunset)
        .map(|t| t.with_timezone(&Local).to_rfc3339())
        .unwrap_or_default();
    result.solarradiation = last.solarradiation;
    result.feelslike = feels_like_temperature(result.tempc, result.humidity, result.windspeedkph);
    result.feelslikein = feels_like_temperature(result.tempinc, result.humidityin, 0_f64);
    for datum in data {
        result.mintemp = result.mintemp.min(datum.tempc);
        result.maxtemp = result.maxtemp.max(datum.tempc);
        result.mintempin = result.mintempin.min(datum.tempinc);
        result.maxtempin = result.maxtempin.max(datum.tempinc);
        result.maxuv = result.maxuv.max(datum.uv);
    }

    to_json(result)
}

async fn monthly(
    State(state): State<Arc<ServerState>>,
    Query(params): Query<RangeParams>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let (start, end) = parse_range(&params, MAX_MONTHLY_RANGE)?;
    let key = (start, end);

    if let Some((fetched_at, cached)) = state.monthly_cache.lock().unwrap().get(&key)
        && fetched_at.elapsed() < MONTHLY_CACHE_TTL
    {
        return Ok(Json(cached.clone()));
    }

    let flux = build_monthly_flux(&state.bucket, &key.0, &key.1);
    let mut data = query_flux_month_records(&state, &flux).await?;
    data.sort_by_key(|r| r.time);
    let Json(value) = to_json(data)?;

    let mut cache = state.monthly_cache.lock().unwrap();
    cache.retain(|_, (fetched_at, _)| fetched_at.elapsed() < MONTHLY_CACHE_TTL);
    if cache.len() >= MONTHLY_CACHE_MAX_ENTRIES
        && let Some(oldest) = cache
            .iter()
            .min_by_key(|(_, (fetched_at, _))| *fetched_at)
            .map(|(k, _)| k.clone())
    {
        cache.remove(&oldest);
    }
    cache.insert(key, (Instant::now(), value.clone()));

    Ok(Json(value))
}

async fn radar(State(state): State<Arc<ServerState>>) -> Result<Json<serde_json::Value>, ApiError> {
    let manifest = state.radar.manifest().await.map_err(ApiError::Upstream)?;

    to_json(manifest)
}

async fn radar_image(
    State(state): State<Arc<ServerState>>,
    axum::extract::Path(name): axum::extract::Path<String>,
) -> impl IntoResponse {
    match state.radar.image(&name) {
        Some(bytes) => (
            StatusCode::OK,
            [(header::CONTENT_TYPE, "image/png")],
            bytes.to_vec(),
        )
            .into_response(),
        None => StatusCode::NOT_FOUND.into_response(),
    }
}

fn security_header(name: HeaderName, value: &'static str) -> SetResponseHeaderLayer<HeaderValue> {
    SetResponseHeaderLayer::if_not_present(name, HeaderValue::from_static(value))
}

async fn shutdown_signal() {
    let ctrl_c = async {
        signal::ctrl_c()
            .await
            .expect("Failed to install Ctrl+C handler");
    };

    let terminate = async {
        signal::unix::signal(signal::unix::SignalKind::terminate())
            .expect("Failed to install signal handler")
            .recv()
            .await;
    };

    tokio::select! {
        _ = ctrl_c => {},
        _ = terminate => {},
    }
}

#[tokio::main]
async fn main() {
    // Real environment variables take precedence over a .env file.
    dotenv().ok();
    tracing_subscriber::fmt()
        .with_env_filter(EnvFilter::from_default_env())
        .init();

    let config = Config::parse();

    let coordinates = Coordinates::new(config.lat, config.long).unwrap();

    let binding_address = format!("{}:{}", config.host_name, config.port_number);

    println!(
        "Connecting to InfluxDB server={} org={} bucket={}",
        config.influx_url, config.influx_org, config.influx_bucket
    );
    let client = InfluxClient::new(&config.influx_url, &config.influx_org, &config.influx_token)
        .expect("Failed to create InfluxDB client");
    let state = Arc::new(ServerState {
        client,
        bucket: config.influx_bucket,
        coordinates,
        radar: Arc::new(RadarCache::default()),
        monthly_cache: Mutex::new(HashMap::new()),
    });

    println!("Starting server on {}", binding_address);
    let static_files = ServeDir::new("frontend").fallback(ServeFile::new("frontend/index.html"));
    let api = Router::new()
        .route("/api/past", get(past))
        .route("/api/today", get(today))
        .route("/api/monthly", get(monthly))
        .route("/api/radar", get(radar))
        .route("/api/radar/image/{name}", get(radar_image))
        // Layers apply bottom-up: the timeout wraps the concurrency limit,
        // so time spent queued also counts towards the deadline.
        .layer(GlobalConcurrencyLimitLayer::new(API_MAX_CONCURRENCY))
        .layer(TimeoutLayer::with_status_code(
            StatusCode::SERVICE_UNAVAILABLE,
            API_TIMEOUT,
        ));
    let router = api
        .fallback_service(static_files)
        .with_state(state)
        .layer(security_header(
            header::CONTENT_SECURITY_POLICY,
            CONTENT_SECURITY_POLICY,
        ))
        .layer(security_header(header::X_CONTENT_TYPE_OPTIONS, "nosniff"))
        .layer(security_header(header::X_FRAME_OPTIONS, "DENY"))
        .layer(security_header(header::REFERRER_POLICY, "same-origin"));
    let listener = tokio::net::TcpListener::bind(binding_address)
        .await
        .unwrap();
    axum::serve(listener, router)
        .with_graceful_shutdown(shutdown_signal())
        .await
        .unwrap();
}

#[cfg(test)]
mod tests {
    use super::*;

    fn range(start: &str, end: &str) -> RangeParams {
        RangeParams {
            start: start.to_string(),
            end: end.to_string(),
        }
    }

    #[test]
    fn parse_range_canonicalises_valid_input() {
        let (start, end) = parse_range(
            &range("2026-12-03T00:00:00.000+11:00", "2026-12-04T00:00:00+11:00"),
            MAX_PAST_RANGE,
        )
        .unwrap();
        assert_eq!(start, "2026-12-03T00:00:00+11:00");
        assert_eq!(end, "2026-12-04T00:00:00+11:00");
    }

    #[test]
    fn parse_range_rejects_injection_and_garbage() {
        for bad in [
            r#"2026-12-03T00:00:00Z") |> drop() //"#,
            "2026-12-03",
            "",
            "now",
        ] {
            assert!(parse_range(&range(bad, "2026-12-04T00:00:00Z"), MAX_PAST_RANGE).is_err());
            assert!(parse_range(&range("2026-12-03T00:00:00Z", bad), MAX_PAST_RANGE).is_err());
        }
    }

    #[test]
    fn parse_range_enforces_order_and_length() {
        assert!(
            parse_range(
                &range("2026-12-04T00:00:00Z", "2026-12-03T00:00:00Z"),
                MAX_PAST_RANGE
            )
            .is_err()
        );
        assert!(
            parse_range(
                &range("2026-01-01T00:00:00Z", "2026-12-01T00:00:00Z"),
                MAX_PAST_RANGE
            )
            .is_err()
        );
        assert!(
            parse_range(
                &range("2016-01-01T00:00:00Z", "2026-12-31T23:59:59Z"),
                MAX_MONTHLY_RANGE
            )
            .is_ok()
        );
        assert!(
            parse_range(
                &range("0001-01-01T00:00:00Z", "9999-12-31T00:00:00Z"),
                MAX_MONTHLY_RANGE
            )
            .is_err()
        );
    }
}
