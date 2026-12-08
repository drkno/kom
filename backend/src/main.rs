mod flux;

mod radar;
mod sites;
mod types;
mod zone;

use axum::{
    Json, Router,
    extract::{Query, State},
    http::{HeaderName, HeaderValue, StatusCode, header},
    response::IntoResponse,
    routing::get,
};
use chrono::{DateTime, FixedOffset, TimeDelta, Utc};
use clap::Parser;
use dotenvy::dotenv;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use sunrise::{SolarDay, SolarEvent};
use thiserror::Error;
use tokio::signal;
use tower::limit::GlobalConcurrencyLimitLayer;
use tower_http::services::{ServeDir, ServeFile};
use tower_http::set_header::SetResponseHeaderLayer;
use tower_http::timeout::TimeoutLayer;
use tracing_subscriber::EnvFilter;

use crate::flux::{
    build_monthly_flux, build_room_list_flux, build_rooms_hourly_flux, build_rooms_raw_flux,
    is_valid_timezone, query_current, query_flux_month_records, query_hours, query_room_series,
    query_rooms,
};
use crate::sites::{LocationConfig, Site};
use crate::types::{
    CurrentFlux, HourRecordFlux, HourRecordWithDerivedTypes, RoomReading, RoomRecordFlux,
    RoomToday, TodayDataWithDerivedTypes,
};
use kom::influx::{self, InfluxClient};

#[derive(Parser, Debug)]
#[command(version, about, long_about = None)]
struct Config {
    /// Locations to show, as a TOML file of `[[locations]]` (see
    /// kom.example.toml). Without it, LOCATION/LAT/LONG/SITE_NAME/RADAR_ID
    /// and friends describe a single location.
    #[arg(long, env = "KOM_CONFIG")]
    config: Option<std::path::PathBuf>,

    /// Latitude (single-location setup)
    #[arg(long, env = "LAT", allow_negative_numbers = true)]
    lat: Option<f64>,

    /// Longitude (single-location setup)
    #[arg(long, env = "LONG", allow_negative_numbers = true)]
    long: Option<f64>,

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

    /// Location to show: the `location` tag kom-ingest writes. Unset shows
    /// every point in the bucket.
    #[arg(long, env = "LOCATION")]
    location: Option<String>,

    /// Also show points with no location tag (written before kom-ingest)
    #[arg(long, env = "LOCATION_INCLUDE_UNTAGGED", action = clap::ArgAction::Set, default_value_t = false)]
    location_include_untagged: bool,

    /// Place name shown in the header, e.g. "Melbourne"
    #[arg(long, env = "SITE_NAME", default_value = "")]
    site_name: String,

    /// Name of the weather station console's own indoor sensor
    #[arg(long, env = "INDOOR_NAME", default_value = "Inside")]
    indoor_name: String,

    /// BOM radar product id, e.g. IDR023. Unset hides the Radar tab.
    #[arg(long, env = "RADAR_ID")]
    radar_id: Option<String>,

    /// Radar description shown beside the loop, e.g. "Melbourne (Laverton) 128 km"
    #[arg(long, env = "RADAR_NAME", default_value = "")]
    radar_name: String,
}

/// Longest range `/api/past` will query (hourly rows): years, so all of a
/// station's history can be shown. Only a guard against absurd requests.
const MAX_PAST_RANGE: TimeDelta = TimeDelta::days(11 * 366);
/// Longest range `/api/past` will query in windows shorter than an hour.
/// The frontend uses them for up to 7 days, and asks from one window early;
/// this only bounds the rows returned.
const MAX_FINE_PAST_RANGE: TimeDelta = TimeDelta::days(8);
/// Shortest window `/api/past` will average over, in minutes. Gateways
/// upload about once a minute, so shorter windows are mostly noise.
const MIN_PAST_STEP_MINUTES: u32 = 5;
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
/// Rooms that reported within this many days are listed by `/api/site`.
const ROOM_LIST_DAYS: u32 = 30;
/// How long the room list is reused before re-querying Influx.
const ROOM_LIST_TTL: Duration = Duration::from_secs(5 * 60);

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
    /// Every location shown, the default first.
    sites: Vec<SiteState>,
}

/// A location and the results cached for it.
struct SiteState {
    site: Site,
    monthly_cache: MonthlyCache,
    room_list: Mutex<Option<(Instant, Vec<RoomInfo>)>>,
}

impl std::ops::Deref for SiteState {
    type Target = Site;
    fn deref(&self) -> &Site {
        &self.site
    }
}

impl ServerState {
    /// The requested location, or the default one when none is given.
    fn site(&self, id: Option<&str>) -> Result<&SiteState, ApiError> {
        match id.filter(|id| !id.is_empty()) {
            None => Ok(&self.sites[0]),
            Some(id) => self
                .sites
                .iter()
                .find(|s| s.id == id)
                .ok_or(ApiError::BadRequest("Unknown location")),
        }
    }
}

/// `?location=` on every API call; absent means the default location.
#[derive(Deserialize)]
struct LocationParams {
    location: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
struct RoomInfo {
    name: String,
    humidity: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct SiteInfo {
    /// The location these settings are for.
    id: String,
    name: String,
    /// IANA zone to show its times and days in.
    timezone: String,
    indoor_name: String,
    rooms: Vec<RoomInfo>,
    radar: Option<RadarInfo>,
    /// Every location, for the picker.
    locations: Vec<LocationInfo>,
}

#[derive(Serialize)]
struct LocationInfo {
    id: String,
    name: String,
}

#[derive(Serialize)]
struct RadarInfo {
    name: String,
}

#[derive(Debug, Error)]
enum ApiError {
    #[error("Bad request: {0}")]
    BadRequest(&'static str),

    #[error("No data available")]
    NoData,

    #[error("Not configured")]
    NotConfigured,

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
            ApiError::NotConfigured => (StatusCode::NOT_FOUND, "Not configured"),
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
    #[serde(default)]
    location: Option<String>,
    /// Window length in minutes; an hour when absent.
    #[serde(default)]
    step: Option<u32>,
}

/// The window length asked for, in minutes: a whole number of them that
/// divides an hour, from [`MIN_PAST_STEP_MINUTES`] to 60.
fn parse_step(params: &RangeParams) -> Result<u32, ApiError> {
    match params.step.unwrap_or(60) {
        m if (MIN_PAST_STEP_MINUTES..=60).contains(&m) && 60 % m == 0 => Ok(m),
        _ => Err(ApiError::BadRequest("Invalid step")),
    }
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

/// A time [`parse_range`] has already validated, in UTC.
fn utc(rfc3339: &str) -> DateTime<Utc> {
    DateTime::parse_from_rfc3339(rfc3339)
        .expect("parse_range returns RFC 3339")
        .to_utc()
}

async fn past(
    State(state): State<Arc<ServerState>>,
    Query(params): Query<RangeParams>,
) -> Result<Json<Vec<HourRecordWithDerivedTypes>>, ApiError> {
    let step = parse_step(&params)?;
    let max_range = if step < 60 {
        MAX_FINE_PAST_RANGE
    } else {
        MAX_PAST_RANGE
    };
    let (start, end) = parse_range(&params, max_range)?;
    let site = state.site(params.location.as_deref())?;
    let (start, end) = (utc(&start), utc(&end));
    let rooms_flux = build_rooms_hourly_flux(
        &state.bucket,
        &site.filter,
        &site.timezone,
        start,
        end,
        step,
    );
    // Every window ending after `start` (each row is stamped with its end).
    let (data, rooms) = tokio::join!(
        query_hours(&state, &site.filter, &site.timezone, start, end, step),
        room_rows(&state, &rooms_flux),
    );
    let data = data?;

    let mut result: Vec<HourRecordWithDerivedTypes> = Vec::new();
    for datum in data {
        let mut result_datum = HourRecordWithDerivedTypes::from(datum);
        result_datum.feelslike = feels_like_temperature(
            result_datum.tempc,
            result_datum.humidity,
            result_datum.windspeedkph,
        );
        result_datum.feelslikein =
            feels_like_temperature(result_datum.tempinc, result_datum.humidityin, 0_f64);
        result.push(result_datum);
    }

    let mut rooms = hourly_rooms(rooms);
    for record in &mut result {
        if let Some(hour) = rooms.remove(&record.time) {
            record.rooms = hour;
        }
    }

    Ok(Json(result))
}

async fn today(
    State(state): State<Arc<ServerState>>,
    Query(params): Query<LocationParams>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let site = state.site(params.location.as_deref())?;
    // "Today" is the location's own day, whatever zone the server is in.
    let now = site.timezone.local(Utc::now());
    let midnight = site.timezone.start_of_day(now.date_naive());
    let (start, end) = (midnight.to_rfc3339(), now.to_rfc3339());
    let rooms_flux = build_rooms_raw_flux(&state.bucket, &site.filter, &start, &end);
    // Independent queries, so run them together.
    let (hours, current, rooms) = tokio::join!(
        query_hours(
            &state,
            &site.filter,
            &site.timezone,
            midnight.to_utc(),
            now.to_utc(),
            60,
        ),
        query_current(&state, &site.filter, now.to_utc()),
        room_rows(&state, &rooms_flux),
    );
    let current = current
        .inspect_err(|e| eprintln!("Current conditions query failed: {e}"))
        .ok();
    let mut result = today_from(&hours?, current.as_ref()).ok_or(ApiError::NoData)?;

    let solar_day = SolarDay::new(site.coordinates, now.date_naive());
    // No sunrise/sunset exists during polar day or night.
    result.sunrise = solar_day
        .event_time(SolarEvent::Sunrise)
        .map(|t| site.timezone.local(t).to_rfc3339())
        .unwrap_or_default();
    result.sunset = solar_day
        .event_time(SolarEvent::Sunset)
        .map(|t| site.timezone.local(t).to_rfc3339())
        .unwrap_or_default();
    result.feelslike = feels_like_temperature(result.tempc, result.humidity, result.windspeedkph);
    result.feelslikein = feels_like_temperature(result.tempinc, result.humidityin, 0_f64);
    result.rooms = today_rooms(rooms);

    to_json(result)
}

/// Today's conditions from its hours so far and the current conditions
/// (None if they couldn't be read). None when there is nothing to show: no
/// reading in the last [`flux::CURRENT_FOR`], or no hours of today and no
/// current conditions.
///
/// Shortly after midnight, or while the station is offline, today may have
/// no readings yet. The latest one then stands for today's so far: its
/// temperature is both the low and the high, and no rain has fallen.
fn today_from(
    hours: &[HourRecordFlux],
    current: Option<&CurrentFlux>,
) -> Option<TodayDataWithDerivedTypes> {
    match current {
        Some(current) if current.observed.is_none() => return None,
        None if hours.is_empty() => return None,
        _ => {}
    }
    let mut result = TodayDataWithDerivedTypes::default();
    if let Some(last) = hours.last() {
        result.time = last.time;
        result.tempc = last.tempc;
        result.tempinc = last.tempinc;
        result.humidity = last.humidity;
        result.humidityin = last.humidityin;
        result.windspeedkph = last.windspeedkph;
        result.windgustkph = last.windgustkph;
        result.winddir = last.winddir;
        result.rainratemm = last.rainratemm;
        result.uv = last.uv;
        result.solarradiation = last.solarradiation;
    }
    result.totalrainmm = hours.iter().map(|r| r.rainmm).sum();
    // Replace the hour-so-far averages with what is happening now.
    if let Some(current) = current {
        apply_current(&mut result, current);
    }

    for hour in hours {
        result.mintemp = result.mintemp.min(hour.tempcmin.unwrap_or(hour.tempc));
        result.maxtemp = result.maxtemp.max(hour.tempcmax.unwrap_or(hour.tempc));
        result.mintempin = result
            .mintempin
            .min(hour.tempincmin.unwrap_or(hour.tempinc));
        result.maxtempin = result
            .maxtempin
            .max(hour.tempincmax.unwrap_or(hour.tempinc));
        result.maxuv = result.maxuv.max(hour.uvmax.unwrap_or(hour.uv));
    }
    if hours.is_empty() {
        (result.mintemp, result.maxtemp) = (result.tempc, result.tempc);
        (result.mintempin, result.maxtempin) = (result.tempinc, result.tempinc);
        result.maxuv = result.uv;
    }
    Some(result)
}

/// Overwrites the current-condition fields that have a recent reading.
fn apply_current(result: &mut TodayDataWithDerivedTypes, now: &CurrentFlux) {
    let pairs = [
        (&mut result.tempc, now.tempc),
        (&mut result.tempinc, now.tempinc),
        (&mut result.humidity, now.humidity),
        (&mut result.humidityin, now.humidityin),
        (&mut result.windspeedkph, now.windspeedkph),
        (&mut result.windgustkph, now.windgustkph),
        (&mut result.winddir, now.winddir),
        (&mut result.rainratemm, now.rainratemm),
        (&mut result.uv, now.uv),
        (&mut result.solarradiation, now.solarradiation),
    ];
    for (field, value) in pairs {
        if let Some(value) = value {
            *field = value;
        }
    }
    // The hourly rows are stamped with the end of their window, which for
    // the current hour is "now" even if the station has stopped reporting.
    if let Some(time) = now
        .observed
        .and_then(|secs| DateTime::from_timestamp_millis((secs * 1000.0).round() as i64))
    {
        result.time = time.fixed_offset();
    }
}

async fn monthly(
    State(state): State<Arc<ServerState>>,
    Query(params): Query<RangeParams>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let (start, end) = parse_range(&params, MAX_MONTHLY_RANGE)?;
    let site = state.site(params.location.as_deref())?;
    let key = (start, end);

    if let Some((fetched_at, cached)) = site.monthly_cache.lock().unwrap().get(&key)
        && fetched_at.elapsed() < MONTHLY_CACHE_TTL
    {
        return Ok(Json(cached.clone()));
    }

    let flux = build_monthly_flux(
        &state.bucket,
        &site.filter,
        &site.timezone,
        utc(&key.0),
        utc(&key.1),
    );
    let mut data = query_flux_month_records(&state, &flux).await?;
    data.sort_by_key(|r| r.time);
    let Json(value) = to_json(data)?;

    let mut cache = site.monthly_cache.lock().unwrap();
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

/// Rooms rows for a query, or none if it fails: a room going missing
/// shouldn't take the weather down with it.
async fn room_rows(state: &Arc<ServerState>, flux: &str) -> Vec<RoomRecordFlux> {
    query_rooms(state, flux).await.unwrap_or_else(|e| {
        eprintln!("Room query failed: {e}");
        Vec::new()
    })
}

fn hourly_rooms(
    rows: Vec<RoomRecordFlux>,
) -> HashMap<DateTime<FixedOffset>, BTreeMap<String, RoomReading>> {
    let mut hours: HashMap<_, BTreeMap<String, RoomReading>> = HashMap::new();
    for row in rows {
        if row.tempc.is_none() && row.humidity.is_none() {
            continue;
        }
        hours.entry(row.time).or_default().insert(
            row.room,
            RoomReading {
                tempc: row.tempc,
                humidity: row.humidity,
            },
        );
    }
    hours
}

/// Latest reading and range of each room. `rows` must be in time order.
fn today_rooms(rows: Vec<RoomRecordFlux>) -> BTreeMap<String, RoomToday> {
    let mut rooms: BTreeMap<String, RoomToday> = BTreeMap::new();
    for row in rows {
        let room = rooms.entry(row.room).or_default();
        if let Some(t) = row.tempc {
            room.time = Some(row.time);
            room.tempc = Some(t);
            room.mintemp = Some(room.mintemp.map_or(t, |m| m.min(t)));
            room.maxtemp = Some(room.maxtemp.map_or(t, |m| m.max(t)));
        }
        if let Some(h) = row.humidity {
            room.time = Some(row.time);
            room.humidity = Some(h);
        }
    }
    rooms.retain(|_, room| room.time.is_some());
    rooms
}

async fn room_list(state: &Arc<ServerState>, site: &SiteState) -> Vec<RoomInfo> {
    if let Some((fetched_at, rooms)) = site.room_list.lock().unwrap().as_ref()
        && fetched_at.elapsed() < ROOM_LIST_TTL
    {
        return rooms.clone();
    }
    let flux = build_room_list_flux(&state.bucket, &site.filter, ROOM_LIST_DAYS);
    let series = match query_room_series(state, &flux).await {
        Ok(series) => series,
        Err(e) => {
            eprintln!("Room list query failed: {e}");
            return Vec::new();
        }
    };
    let mut rooms: BTreeMap<String, RoomInfo> = BTreeMap::new();
    for s in series {
        let room = rooms.entry(s.room.clone()).or_insert(RoomInfo {
            name: s.room,
            humidity: false,
        });
        room.humidity |= s.field == "humidity";
    }
    let rooms: Vec<RoomInfo> = rooms.into_values().collect();
    *site.room_list.lock().unwrap() = Some((Instant::now(), rooms.clone()));
    rooms
}

async fn site(
    State(state): State<Arc<ServerState>>,
    Query(params): Query<LocationParams>,
) -> Result<Json<SiteInfo>, ApiError> {
    let site = state.site(params.location.as_deref())?;
    Ok(Json(SiteInfo {
        id: site.id.clone(),
        name: site.name.clone(),
        timezone: site.timezone.name().to_string(),
        indoor_name: site.indoor_name.clone(),
        rooms: room_list(&state, site).await,
        radar: site
            .radar
            .as_ref()
            .map(|(_, name)| RadarInfo { name: name.clone() }),
        locations: state
            .sites
            .iter()
            .map(|s| LocationInfo {
                id: s.id.clone(),
                name: if s.name.is_empty() {
                    s.id.clone()
                } else {
                    s.name.clone()
                },
            })
            .collect(),
    }))
}

async fn radar(
    State(state): State<Arc<ServerState>>,
    Query(params): Query<LocationParams>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let site = state.site(params.location.as_deref())?;
    let Some((radar, _)) = &site.radar else {
        return Err(ApiError::NotConfigured);
    };
    let manifest = radar.manifest().await.map_err(ApiError::Upstream)?;

    to_json(manifest)
}

async fn radar_image(
    State(state): State<Arc<ServerState>>,
    Query(params): Query<LocationParams>,
    axum::extract::Path(name): axum::extract::Path<String>,
) -> impl IntoResponse {
    let image = state
        .site(params.location.as_deref())
        .ok()
        .and_then(|site| site.radar.as_ref())
        .and_then(|(radar, _)| radar.image(&name));
    match image {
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

/// The zone the site's days are counted in: `TZ` (as Docker images set it),
/// else the system's zone, else UTC.
fn site_timezone() -> String {
    let from_env = std::env::var("TZ")
        .ok()
        .map(|tz| tz.trim_start_matches(':').to_string());
    from_env
        .into_iter()
        .chain(iana_time_zone::get_timezone().ok())
        .find(|tz| is_valid_timezone(tz))
        .unwrap_or_else(|| "UTC".to_string())
}

/// The single location described by the older environment variables.
fn env_location(config: &Config) -> Result<Vec<LocationConfig>, String> {
    let (Some(lat), Some(long)) = (config.lat, config.long) else {
        return Err("set KOM_CONFIG, or LAT and LONG for a single location".into());
    };
    // Compose passes unset variables as empty strings; treat those as unset.
    let present = |value: &Option<String>| value.clone().filter(|v| !v.is_empty());
    Ok(vec![LocationConfig {
        id: present(&config.location).unwrap_or_default(),
        name: config.site_name.clone(),
        lat,
        long,
        timezone: None,
        indoor_name: Some(config.indoor_name.clone()),
        radar_id: present(&config.radar_id),
        radar_name: Some(config.radar_name.clone()),
        include_untagged: config.location_include_untagged,
    }])
}

#[tokio::main]
async fn main() {
    // Real environment variables take precedence over a .env file.
    dotenv().ok();
    tracing_subscriber::fmt()
        .with_env_filter(EnvFilter::from_default_env())
        .init();

    let config = Config::parse();

    let binding_address = format!("{}:{}", config.host_name, config.port_number);

    println!(
        "Connecting to InfluxDB server={} org={} bucket={}",
        config.influx_url, config.influx_org, config.influx_bucket
    );
    let client = InfluxClient::new(&config.influx_url, &config.influx_org, &config.influx_token)
        .expect("Failed to create InfluxDB client");
    let default_timezone = site_timezone();
    let locations = match &config.config {
        Some(path) => std::fs::read_to_string(path)
            .map_err(|e| format!("can't read {}: {e}", path.display()))
            .and_then(|text| sites::parse_config(&text)),
        None => env_location(&config),
    };
    let sites = locations
        .and_then(|locations| sites::build_sites(locations, &default_timezone))
        .unwrap_or_else(|e| {
            eprintln!("Bad location settings: {e}");
            std::process::exit(2);
        });
    for site in &sites {
        println!(
            "Location {:?} ({}), days counted in {}",
            site.id,
            site.name,
            site.timezone.name()
        );
    }
    let state = Arc::new(ServerState {
        client,
        bucket: config.influx_bucket,
        sites: sites
            .into_iter()
            .map(|site| SiteState {
                site,
                monthly_cache: Mutex::new(HashMap::new()),
                room_list: Mutex::new(None),
            })
            .collect(),
    });

    println!("Starting server on {}", binding_address);
    let static_files = ServeDir::new("frontend").fallback(ServeFile::new("frontend/index.html"));
    let api = Router::new()
        .route("/api/past", get(past))
        .route("/api/today", get(today))
        .route("/api/site", get(site))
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
    use crate::flux::{LocationFilter, build_range_flux, offset_spans};
    use crate::zone::Zone;

    fn range(start: &str, end: &str) -> RangeParams {
        RangeParams {
            start: start.to_string(),
            end: end.to_string(),
            location: None,
            step: None,
        }
    }

    #[test]
    fn parse_step_accepts_divisors_of_an_hour() {
        let with = |step| RangeParams {
            step,
            ..range("2026-12-04T00:00:00Z", "2026-12-05T00:00:00Z")
        };
        assert_eq!(parse_step(&with(None)).unwrap(), 60);
        assert_eq!(parse_step(&with(Some(10))).unwrap(), 10);
        assert_eq!(parse_step(&with(Some(15))).unwrap(), 15);
        for bad in [0, 1, 7, 45, 90, 120] {
            assert!(parse_step(&with(Some(bad))).is_err(), "{bad}");
        }
    }

    #[test]
    fn ten_minute_windows_follow_the_site_zone() {
        let all = LocationFilter::All;
        // Chatham Islands: +13:45 in summer, so local 10-minute windows
        // start 5 minutes into UTC-aligned ones.
        let zone = Zone::get("Pacific/Chatham").unwrap();
        let (start, end) = (utc("2026-12-07T00:00:00Z"), utc("2026-12-08T00:00:00Z"));
        let flux = build_range_flux("weather", &all, &zone, start, end, 10);
        assert!(flux.contains("every: 10m, offset: 300s"), "{flux}");
        assert!(!flux.contains("every: 1h"), "{flux}");
        let rooms = build_rooms_hourly_flux("weather", &all, &zone, start, end, 10);
        assert!(rooms.contains("every: 10m, offset: 300s"), "{rooms}");
        assert!(
            rooms.contains(
                "aggregateWindow(every: 10m, fn: mean, createEmpty: false, location: tz)"
            ),
            "{rooms}"
        );
    }

    fn room_row(
        time: &str,
        room: &str,
        tempc: Option<f64>,
        humidity: Option<f64>,
    ) -> RoomRecordFlux {
        RoomRecordFlux {
            time: DateTime::parse_from_rfc3339(time).unwrap(),
            room: room.to_string(),
            tempc,
            humidity,
        }
    }

    #[test]
    fn today_rooms_tracks_latest_and_range() {
        let rooms = today_rooms(vec![
            room_row("2026-12-05T00:00:00Z", "Living room", Some(24.0), None),
            room_row("2026-12-05T01:00:00Z", "Living room", Some(28.0), None),
            room_row("2026-12-05T02:00:00Z", "Living room", Some(26.0), None),
            room_row("2026-12-05T02:30:00Z", "Bedroom", None, Some(55.0)),
            room_row("2026-12-05T03:00:00Z", "Living room", None, None),
            room_row("2026-12-05T03:00:00Z", "Attic", None, None),
        ]);
        let living = &rooms["Living room"];
        assert_eq!(living.tempc, Some(26.0));
        assert_eq!(living.mintemp, Some(24.0));
        assert_eq!(living.maxtemp, Some(28.0));
        assert_eq!(
            living.time.unwrap().to_rfc3339(),
            "2026-12-05T02:00:00+00:00"
        );
        assert_eq!(rooms["Bedroom"].humidity, Some(55.0));
        assert_eq!(rooms["Bedroom"].tempc, None);
        // A room with no readings at all is left out.
        assert!(!rooms.contains_key("Attic"));
    }

    #[test]
    fn hourly_rooms_groups_by_time() {
        let hours = hourly_rooms(vec![
            room_row("2026-12-05T01:00:00Z", "A", Some(20.0), None),
            room_row("2026-12-05T01:00:00Z", "B", Some(21.0), Some(50.0)),
            room_row("2026-12-05T02:00:00Z", "A", None, None),
        ]);
        assert_eq!(hours.len(), 1);
        let hour = &hours[&DateTime::parse_from_rfc3339("2026-12-05T01:00:00Z").unwrap()];
        assert_eq!(hour["A"].tempc, Some(20.0));
        assert_eq!(hour["B"].humidity, Some(50.0));
    }

    #[test]
    fn location_filter_flux() {
        assert_eq!(LocationFilter::All.flux(), "");
        let only = LocationFilter::Only {
            id: "home".into(),
            include_untagged: false,
        };
        assert_eq!(
            only.flux(),
            "\n|> filter(fn: (r) => r.location == \"home\")"
        );
        let legacy = LocationFilter::Only {
            id: "home".into(),
            include_untagged: true,
        };
        assert!(
            legacy
                .flux()
                .contains("not exists r.location or r.location == \"home\"")
        );
        let flux = build_monthly_flux(
            "weather",
            &only,
            &Zone::get("Australia/Melbourne").unwrap(),
            utc("2026-01-01T00:00:00Z"),
            utc("2026-02-01T00:00:00Z"),
        );
        // Every read in the monthly script: daily highs, lows and rain, and
        // hourly means.
        assert_eq!(flux.matches("r.location == \"home\"").count(), 4);
    }

    fn hour(time: &str, tempc: f64, rainmm: f64) -> HourRecordFlux {
        HourRecordFlux {
            time: DateTime::parse_from_rfc3339(time).unwrap(),
            tempc,
            tempinc: 22.0,
            humidity: 50.0,
            humidityin: 50.0,
            windspeedkph: 5.0,
            windgustkph: 9.0,
            windgustmeankph: 7.0,
            winddir: 90.0,
            rainratemm: 0.0,
            rainmm,
            uv: 1.0,
            solarradiation: 10.0,
            tempcmax: Some(tempc + 1.0),
            tempcmin: Some(tempc - 1.0),
            tempincmax: None,
            tempincmin: None,
            uvmax: Some(2.0),
            peakrainratemm: None,
        }
    }

    fn reading_at(observed: &str, tempc: f64) -> CurrentFlux {
        CurrentFlux {
            tempc: Some(tempc),
            tempinc: Some(23.0),
            uv: Some(0.0),
            observed: Some(utc(observed).timestamp() as f64),
            ..CurrentFlux::default()
        }
    }

    #[test]
    fn today_uses_its_hours_and_the_latest_reading() {
        let hours = [
            hour("2026-12-07T14:00:00+00:00", 18.0, 0.2),
            hour("2026-12-07T14:20:00+00:00", 17.0, 0.3),
        ];
        let today = today_from(&hours, Some(&reading_at("2026-12-07T14:19:00Z", 16.5))).unwrap();
        assert_eq!(today.tempc, 16.5, "now, not the hour's mean");
        assert_eq!(today.time.to_utc(), utc("2026-12-07T14:19:00Z"));
        assert_eq!((today.mintemp, today.maxtemp), (16.0, 19.0));
        assert!((today.totalrainmm - 0.5).abs() < 1e-9);
        assert_eq!(today.maxuv, 2.0);
    }

    #[test]
    fn just_after_midnight_the_latest_reading_stands_for_today() {
        // No hour of today has a reading yet; the latest is from 23:59.
        let today = today_from(&[], Some(&reading_at("2026-12-07T12:59:30Z", 17.2))).unwrap();
        assert_eq!(today.tempc, 17.2);
        assert_eq!((today.mintemp, today.maxtemp), (17.2, 17.2));
        assert_eq!((today.mintempin, today.maxtempin), (23.0, 23.0));
        assert_eq!(today.maxuv, 0.0);
        assert_eq!(today.totalrainmm, 0.0);
        assert_eq!(today.time.to_utc(), utc("2026-12-07T12:59:30Z"));
    }

    #[test]
    fn today_is_no_data_without_a_current_reading() {
        let hours = [hour("2026-12-07T14:00:00+00:00", 18.0, 0.0)];
        // No reading in the last 12 hours, even if today has some.
        assert!(today_from(&hours, Some(&CurrentFlux::default())).is_none());
        assert!(today_from(&[], Some(&CurrentFlux::default())).is_none());
        // If current conditions couldn't be read, today's hours still show.
        let today = today_from(&hours, None).unwrap();
        assert_eq!(today.tempc, 18.0);
        assert_eq!(today.time.to_utc(), utc("2026-12-07T14:00:00Z"));
        assert!(today_from(&[], None).is_none());
    }

    #[test]
    fn queries_window_in_the_site_zone_without_disabling_pushdown() {
        let all = LocationFilter::All;
        // Adelaide: +10:30 in summer, +9:30 from 5 April 2026.
        let zone = Zone::get("Australia/Adelaide").unwrap();
        let (start, end) = (utc("2026-03-01T00:00:00Z"), utc("2026-05-01T00:00:00Z"));
        for flux in [
            build_monthly_flux("weather", &all, &zone, start, end),
            build_range_flux("weather", &all, &zone, start, end, 60),
            build_rooms_hourly_flux("weather", &all, &zone, start, end, 60),
        ] {
            // The global option makes InfluxDB skip in-storage aggregation.
            assert!(!flux.contains("option location"));
            // Anything windowed by Flux itself uses the site's zone.
            if flux.contains("location: tz") {
                assert!(flux.contains("timezone.location(name: \"Australia/Adelaide\")"));
            }
            // Every read is aggregated in storage with a fixed offset,
            // apart from wind direction, which needs each reading.
            let reads = flux.matches("from(bucket:").count();
            let stored = flux.matches(", offset: ").count();
            let raw = flux.matches("r._field == \"winddir\")\n").count();
            assert_eq!(reads, stored + raw, "{flux}");
            // Hours start on the half hour in UTC; days at 13:30 (+10:30)
            // until 5 April, then 14:30 (+9:30).
            if flux.contains("every: 1h, offset:") {
                assert!(flux.contains("every: 1h, offset: 1800s"), "{flux}");
            }
            if flux.contains("every: 1d, offset:") {
                assert!(flux.contains("every: 1d, offset: 48600s"), "{flux}");
                assert!(flux.contains("every: 1d, offset: 52200s"), "{flux}");
            }
            // Everything after the storage step follows the zone.
            for line in flux
                .lines()
                .filter(|l| l.contains("aggregateWindow(") || l.contains("|> window("))
            {
                assert!(
                    line.contains("offset:") || line.contains("location: tz"),
                    "{line}"
                );
            }
        }
    }

    #[test]
    fn offset_spans_split_at_daylight_saving_changes() {
        let sydney = Zone::get("Australia/Sydney").unwrap();
        // Clocks went forward at 2am on 4 October 2026 (16:00 UTC the day before).
        let spans = offset_spans(
            &sydney,
            utc("2026-10-01T00:00:00Z"),
            utc("2026-10-10T00:00:00Z"),
        );
        assert_eq!(
            spans,
            vec![
                (
                    utc("2026-10-01T00:00:00Z"),
                    utc("2026-10-03T16:00:00Z"),
                    36000
                ),
                (
                    utc("2026-10-03T16:00:00Z"),
                    utc("2026-10-10T00:00:00Z"),
                    39600
                ),
            ]
        );
        // Two years: two changes a year.
        let spans = offset_spans(
            &sydney,
            utc("2025-01-01T00:00:00Z"),
            utc("2027-01-01T00:00:00Z"),
        );
        assert_eq!(spans.len(), 5);
        assert!(
            spans
                .windows(2)
                .all(|w| w[0].1 == w[1].0 && w[0].2 != w[1].2)
        );
        // No changes at all.
        let brisbane = offset_spans(
            &Zone::get("Australia/Brisbane").unwrap(),
            utc("2025-01-01T00:00:00Z"),
            utc("2027-01-01T00:00:00Z"),
        );
        assert_eq!(brisbane.len(), 1);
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
        // Years of history are fine; centuries are not.
        assert!(
            parse_range(
                &range("2024-01-01T00:00:00Z", "2026-12-01T00:00:00Z"),
                MAX_PAST_RANGE
            )
            .is_ok()
        );
        assert!(
            parse_range(
                &range("1900-01-01T00:00:00Z", "2026-12-01T00:00:00Z"),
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
