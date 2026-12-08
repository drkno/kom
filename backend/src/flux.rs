use crate::types::{
    CurrentFlux, FieldValueFlux, HourRecordFlux, MonthRecordFlux, RoomRecordFlux, RoomSeriesFlux,
};
use crate::zone::Zone;
use crate::{ApiError, ServerState};
use chrono::{DateTime, SecondsFormat, TimeDelta, Utc};
use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

/// Which location's readings to read. Points written by `kom-ingest` carry a
/// `location` tag; points from before it existed have none.
#[derive(Debug, Clone)]
pub(crate) enum LocationFilter {
    /// Every point in the bucket, tagged or not.
    All,
    /// Points tagged with this location, plus untagged ones if asked.
    Only { id: String, include_untagged: bool },
}

impl LocationFilter {
    /// A Flux filter step, or nothing. The id is validated at startup
    /// (`kom::ingest::config::is_valid_location`), so it can't break out of
    /// the string literal.
    pub(crate) fn flux(&self) -> String {
        match self {
            LocationFilter::All => String::new(),
            LocationFilter::Only {
                id,
                include_untagged: false,
            } => format!("\n|> filter(fn: (r) => r.location == \"{id}\")"),
            LocationFilter::Only {
                id,
                include_untagged: true,
            } => format!("\n|> filter(fn: (r) => not exists r.location or r.location == \"{id}\")"),
        }
    }
}

/// Mean of each room's readings per `step_minutes` window, stamped like the
/// weather rows with the end of the window. Windows without readings are
/// left out, not filled.
pub(crate) fn build_rooms_hourly_flux(
    bucket: &str,
    location: &LocationFilter,
    tz: &Zone,
    start: DateTime<Utc>,
    end: DateTime<Utc>,
    step_minutes: u32,
) -> String {
    let zone = zone_preamble(tz);
    let every = window(step_minutes);
    let rooms = in_storage(
        bucket,
        "indoor",
        location,
        tz,
        start,
        end,
        &["tempc", "humidity"],
        "mean",
        &every,
        &["room", "_field"],
    );
    format!(
        r#"{zone}
{rooms}
|> aggregateWindow(every: {every}, fn: mean, createEmpty: false, location: tz)
|> pivot(rowKey: ["_time", "room"], columnKey: ["_field"], valueColumn: "_value")
|> group()
|> sort(columns: ["_time"])
"#
    )
}

/// Every reading of each room in a range, for today's current/min/max.
pub(crate) fn build_rooms_raw_flux(
    bucket: &str,
    location: &LocationFilter,
    start: &str,
    end: &str,
) -> String {
    let loc = location.flux();
    format!(
        r#"from(bucket: "{bucket}")
|> range(start: time(v: "{start}"), stop: time(v: "{end}"))
|> filter(fn: (r) => r._measurement == "indoor"){loc}
|> filter(fn: (r) => r._field == "tempc" or r._field == "humidity")
|> group(columns: ["room", "_field"])
|> pivot(rowKey: ["_time", "room"], columnKey: ["_field"], valueColumn: "_value")
|> group()
|> sort(columns: ["_time"])
"#
    )
}

/// Which rooms have reported, and which fields, in the last `days` days.
pub(crate) fn build_room_list_flux(bucket: &str, location: &LocationFilter, days: u32) -> String {
    let loc = location.flux();
    format!(
        r#"from(bucket: "{bucket}")
|> range(start: -{days}d)
|> filter(fn: (r) => r._measurement == "indoor"){loc}
|> filter(fn: (r) => r._field == "tempc" or r._field == "humidity")
|> group(columns: ["room", "_field"])
|> last()
|> group()
|> keep(columns: ["room", "_field"])
"#
    )
}

pub(crate) async fn query_rooms(
    state: &Arc<ServerState>,
    flux: &str,
) -> Result<Vec<RoomRecordFlux>, ApiError> {
    Ok(state.client.query(flux).await?)
}

pub(crate) async fn query_room_series(
    state: &Arc<ServerState>,
    flux: &str,
) -> Result<Vec<RoomSeriesFlux>, ApiError> {
    Ok(state.client.query(flux).await?)
}

/// Flux defining `tz`, the site's zone, for the windows that must follow
/// its days, months and (in zones with half-hour offsets) hours.
///
/// Only windows given `location: tz` use it. Setting Flux's global
/// `location` option instead stops InfluxDB from aggregating in storage,
/// which made long ranges many times slower.
fn zone_preamble(tz: &Zone) -> String {
    format!(
        "import \"timezone\"\n\ntz = timezone.location(name: \"{}\")\n",
        tz.name()
    )
}

/// The Flux duration of a `step_minutes` window: "1h" for an hour.
fn window(step_minutes: u32) -> String {
    debug_assert!(step_minutes > 0 && 60 % step_minutes == 0);
    if step_minutes == 60 {
        "1h".to_string()
    } else {
        format!("{step_minutes}m")
    }
}

fn flux_time(t: DateTime<Utc>) -> String {
    format!(
        "time(v: \"{}\")",
        t.to_rfc3339_opts(SecondsFormat::AutoSi, true)
    )
}

/// Splits `[start, end)` where `tz` changes its UTC offset (daylight saving),
/// returning each piece with its offset in seconds east of UTC.
pub(crate) fn offset_spans(
    tz: &Zone,
    start: DateTime<Utc>,
    end: DateTime<Utc>,
) -> Vec<(DateTime<Utc>, DateTime<Utc>, i32)> {
    let offset = |t: DateTime<Utc>| tz.offset_seconds(t);
    let mut spans = Vec::new();
    let (mut from, mut current) = (start, offset(start));
    let mut day = start;
    while day < end {
        let next = (day + TimeDelta::days(1)).min(end);
        if offset(next) != current {
            // Find the first second with the new offset; zones change at most
            // once a day, on a whole second.
            let (mut lo, mut hi) = (day.timestamp(), next.timestamp());
            while hi - lo > 1 {
                let mid = lo + (hi - lo) / 2;
                let at = DateTime::from_timestamp(mid, 0).expect("between two valid times");
                if offset(at) == current {
                    lo = mid;
                } else {
                    hi = mid;
                }
            }
            let hi = DateTime::from_timestamp(hi, 0).expect("between two valid times");
            if hi < end {
                spans.push((from, hi, current));
                (from, current) = (hi, offset(hi));
            }
        }
        day = next;
    }
    spans.push((from, end, current));
    spans
}

/// Points of `fields` in `measurement` between `start` and `end`, reduced by
/// `func` to the site's local days, hours or minutes (`every`: "1d", "1h" or
/// a whole number of minutes dividing an hour, such as "10m"), stamped
/// with each window's start, and merged across series (the gateway's address
/// and tags have changed over time), sorted by time. A series can still have
/// two rows for one local window, where daylight saving split it.
///
/// InfluxDB aggregates in storage, without sending each reading to the
/// query engine, only for fixed windows. So the range is cut where the
/// offset changes and each piece windowed with its own offset; later
/// windows with `location: tz` (over far fewer rows) finish the job.
#[allow(clippy::too_many_arguments)]
fn in_storage(
    bucket: &str,
    measurement: &str,
    location: &LocationFilter,
    tz: &Zone,
    start: DateTime<Utc>,
    end: DateTime<Utc>,
    fields: &[&str],
    func: &str,
    every: &str,
    group: &[&str],
) -> String {
    let period: i64 = match every {
        "1h" => 3600,
        "1d" => 86400,
        minutes => {
            60 * minutes
                .strip_suffix('m')
                .and_then(|m| m.parse::<i64>().ok())
                .expect("windows are days, hours or minutes")
        }
    };
    let loc = location.flux();
    let fields = fields
        .iter()
        .map(|f| format!("r._field == \"{f}\""))
        .collect::<Vec<_>>()
        .join(" or ");
    let group = group
        .iter()
        .map(|c| format!("\"{c}\""))
        .collect::<Vec<_>>()
        .join(", ");
    let pieces = offset_spans(tz, start, end)
        .into_iter()
        .map(|(from, to, offset)| {
            // Local windows begin at UTC-aligned ones minus the offset.
            let shift = i64::from(-offset).rem_euclid(period);
            format!(
                r#"from(bucket: "{bucket}")
    |> range(start: {}, stop: {})
    |> filter(fn: (r) => r._measurement == "{measurement}"){loc}
    |> filter(fn: (r) => {fields})
    |> aggregateWindow(every: {every}, offset: {shift}s, fn: {func}, createEmpty: false, timeSrc: "_start")"#,
                flux_time(from),
                flux_time(to),
            )
            .replace("\n|> filter(fn: (r) => r.location", "\n    |> filter(fn: (r) => r.location")
            .replace("\n|> filter(fn: (r) => not exists", "\n    |> filter(fn: (r) => not exists")
        })
        .collect::<Vec<_>>();
    let tables = if pieces.len() == 1 {
        pieces[0].clone()
    } else {
        format!("union(tables: [\n    {},\n])", pieces.join(",\n    "))
    };
    format!(
        r#"{tables}
|> group(columns: [{group}])
|> sort(columns: ["_time"])"#
    )
}

/// An IANA zone name such as "Australia/Melbourne": safe to put in Flux.
pub(crate) fn is_valid_timezone(tz: &str) -> bool {
    !tz.is_empty()
        && tz.len() <= 64
        && tz
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '/' | '_' | '-' | '+'))
}

/// How far back "current" conditions look. Ten minutes is the standard
/// averaging period for reported wind (WMO, and what BOM publishes).
pub(crate) const CURRENT_WINDOW_MINUTES: i64 = 10;

/// Fields whose current value is their latest reading.
const LATEST_FIELDS: [&str; 7] = [
    "tempc",
    "tempinc",
    "humidity",
    "humidityin",
    "rainratemm",
    "uv",
    "solarradiation",
];

fn field_filter(fields: &[&str]) -> String {
    fields
        .iter()
        .map(|f| format!("r._field == \"{f}\""))
        .collect::<Vec<_>>()
        .join(" or ")
}

/// How long a reading still counts as current. After this long without one,
/// there are no current conditions.
pub(crate) const CURRENT_FOR: TimeDelta = TimeDelta::hours(12);

/// The latest reading of each [`LATEST_FIELDS`] field in the
/// [`CURRENT_FOR`] before `end`, per series. Reduced in storage.
fn build_latest_flux(bucket: &str, location: &LocationFilter, end: DateTime<Utc>) -> String {
    format!(
        r#"from(bucket: "{bucket}")
|> range(start: {}, stop: {})
|> filter(fn: (r) => r._measurement == "weather"){}
|> filter(fn: (r) => {})
|> last()
|> keep(columns: ["_time", "_field", "_value"])
"#,
        flux_time(end - CURRENT_FOR),
        flux_time(end),
        location.flux(),
        field_filter(&LATEST_FIELDS),
    )
}

/// Every reading of `fields` from `start` to `end`.
fn build_readings_flux(
    bucket: &str,
    location: &LocationFilter,
    fields: &[&str],
    start: DateTime<Utc>,
    end: DateTime<Utc>,
) -> String {
    format!(
        r#"from(bucket: "{bucket}")
|> range(start: {}, stop: {})
|> filter(fn: (r) => r._measurement == "weather"){}
|> filter(fn: (r) => {})
|> keep(columns: ["_time", "_field", "_value"])
"#,
        flux_time(start),
        flux_time(end),
        location.flux(),
        field_filter(fields),
    )
}

/// Running sums of unit vectors, for averaging directions: they wrap
/// around, so a plain mean of 350° and 10° would give 180°.
#[derive(Debug, Default, Clone, Copy)]
struct Bearing {
    east: f64,
    north: f64,
}

impl Bearing {
    fn add(&mut self, degrees: f64) {
        let (east, north) = degrees.to_radians().sin_cos();
        self.east += east;
        self.north += north;
    }

    fn mean(&self) -> f64 {
        self.east.atan2(self.north).to_degrees().rem_euclid(360.0)
    }
}

/// Current conditions as of `end`: the latest reading of each field in the
/// last [`CURRENT_FOR`], except wind, which is the mean speed, strongest gust and
/// vector-mean direction over the last [`CURRENT_WINDOW_MINUTES`]. A field
/// with no reading is None.
pub(crate) async fn query_current(
    state: &Arc<ServerState>,
    location: &LocationFilter,
    end: DateTime<Utc>,
) -> Result<CurrentFlux, ApiError> {
    let latest = build_latest_flux(&state.bucket, location, end);
    let wind = build_readings_flux(
        &state.bucket,
        location,
        &["windspeedkph", "windgustkph", "winddir"],
        end - TimeDelta::minutes(CURRENT_WINDOW_MINUTES),
        end,
    );
    let (latest, wind): (Vec<FieldValueFlux>, Vec<FieldValueFlux>) =
        tokio::try_join!(state.client.query(&latest), state.client.query(&wind))?;
    Ok(current_from(latest, wind))
}

fn current_from(latest: Vec<FieldValueFlux>, wind: Vec<FieldValueFlux>) -> CurrentFlux {
    // A field can have several series (its tags have changed over time).
    let mut newest: HashMap<String, FieldValueFlux> = HashMap::new();
    for row in latest {
        if newest.get(&row.field).is_none_or(|n| row.time > n.time) {
            newest.insert(row.field.clone(), row);
        }
    }
    let value = |field: &str| newest.get(field).map(|r| r.value);

    let (mut speed, mut speeds, mut gust, mut bearing, mut bearings) =
        (0.0, 0u32, None::<f64>, Bearing::default(), 0u32);
    for row in wind {
        match row.field.as_str() {
            "windspeedkph" => (speed, speeds) = (speed + row.value, speeds + 1),
            "windgustkph" => gust = Some(gust.map_or(row.value, |g| g.max(row.value))),
            "winddir" => (bearing.add(row.value), bearings += 1).1,
            _ => {}
        }
    }
    CurrentFlux {
        tempc: value("tempc"),
        tempinc: value("tempinc"),
        humidity: value("humidity"),
        humidityin: value("humidityin"),
        windspeedkph: (speeds > 0).then(|| speed / f64::from(speeds)),
        windgustkph: gust,
        winddir: (bearings > 0).then(|| bearing.mean()),
        rainratemm: value("rainratemm"),
        uv: value("uv"),
        solarradiation: value("solarradiation"),
        observed: newest
            .get("tempc")
            .map(|r| r.time.timestamp_micros() as f64 / 1e6),
    }
}

/// How far back an hourly query starts reading before its range, so that
/// hours missing a reading at the start can take the last one before.
const FILL_LOOKBACK: TimeDelta = TimeDelta::days(2);

/// Each series' statistics for the site's local `step_minutes` windows
/// (hours, for 60) from `start` (less [`FILL_LOOKBACK`]) to `end`, reduced
/// in storage: one row per series, field, statistic (`stat`) and window,
/// stamped with the window's start.
/// [`assemble_hours`] merges the series and puts the hours together; doing
/// that in Flux made the query several times slower.
pub(crate) fn build_range_flux(
    bucket: &str,
    location: &LocationFilter,
    tz: &Zone,
    start: DateTime<Utc>,
    end: DateTime<Utc>,
    step_minutes: u32,
) -> String {
    let early = start - FILL_LOOKBACK;
    let every = window(step_minutes);
    let hourly = |fields: &[&str], func: &str, stat: &str| {
        format!(
            "{}\n    |> set(key: \"stat\", value: \"{stat}\")",
            in_storage(
                bucket,
                "weather",
                location,
                tz,
                early,
                end,
                fields,
                func,
                &every,
                &["_measurement", "_field"],
            )
            .replace('\n', "\n    ")
        )
    };
    let means = hourly(
        &[
            "tempc",
            "tempinc",
            "humidity",
            "humidityin",
            "windspeedkph",
            // The typical gust: on a gusty day the mean speed keeps falling
            // back towards calm, so it understates how windy it felt.
            "windgustkph",
            "rainratemm",
            "uv",
            "solarradiation",
            // Directions wrap around (350° and 10° average to 0°, not 180°),
            // so they are averaged as unit vectors, which kom-ingest writes.
            "winddir_east",
            "winddir_north",
        ],
        "mean",
        "mean",
    );
    // An hour's peak gust is its strongest one.
    let gusts = hourly(&["windgustkph"], "max", "max");
    // Each hour's extremes, so daily highs, lows and peak UV are real
    // readings rather than the highest hourly average. The peak rain rate
    // tells a downpour from drizzle; the mean only repeats the hour's rain.
    let highs = hourly(&["tempc", "tempinc", "uv", "rainratemm"], "max", "max");
    let lows = hourly(&["tempc", "tempinc"], "min", "min");
    // `rainmm` is the rain since the previous reading (see
    // kom::ingest::rain), so an hour's rain is its sum.
    let rain = hourly(&["rainmm"], "sum", "sum");
    format!(
        r#"union(tables: [
    {means},
    {gusts},
    {highs},
    {lows},
    {rain},
])
|> keep(columns: ["_time", "_field", "stat", "_value"])
"#
    )
}

/// Records of each `step_minutes` window (hours, for 60) from `start` to
/// `end` (see [`assemble_hours`]).
pub(crate) async fn query_hours(
    state: &Arc<ServerState>,
    location: &LocationFilter,
    tz: &Zone,
    start: DateTime<Utc>,
    end: DateTime<Utc>,
    step_minutes: u32,
) -> Result<Vec<HourRecordFlux>, ApiError> {
    let flux = build_range_flux(&state.bucket, location, tz, start, end, step_minutes);
    let stats: Vec<FieldValueFlux> = state.client.query(&flux).await?;
    Ok(assemble_hours(stats, start, end, step_minutes))
}

/// Puts each window's statistics (`stats`, stamped with the window's start;
/// windows are `step_minutes` long, an hour for 60) together into records,
/// stamped with the end of the window (or `end`, for the unfinished one).
/// "Hour" below means such a window. Wind direction is the direction of the hour's mean
/// unit vector (`winddir_east`, `winddir_north`). Only hours
/// ending after `start` are kept: earlier ones only seed the fills. Several
/// series' values for one hour are combined. An hour missing a reading takes
/// the last one before it (or 0, with none); rain and the hour's extremes are
/// never carried over.
pub(crate) fn assemble_hours(
    stats: Vec<FieldValueFlux>,
    start: DateTime<Utc>,
    end: DateTime<Utc>,
    step_minutes: u32,
) -> Vec<HourRecordFlux> {
    /// One field's statistic for one hour, over every series.
    struct Merged {
        value: f64,
        count: u32,
    }
    let mut hours: BTreeMap<i64, HashMap<(String, String), Merged>> = BTreeMap::new();
    for row in stats {
        let merged = hours
            .entry(row.time.timestamp())
            .or_default()
            .entry((row.field, row.stat.clone()))
            .or_insert(Merged {
                value: row.value,
                count: 0,
            });
        merged.value = match row.stat.as_str() {
            _ if merged.count == 0 => row.value,
            "max" => merged.value.max(row.value),
            "min" => merged.value.min(row.value),
            _ => merged.value + row.value,
        };
        merged.count += 1;
    }
    let mut last: HashMap<&'static str, f64> = HashMap::new();
    let mut records = Vec::new();
    for (hour_start, hour) in hours {
        let get = |field: &str, stat: &str| {
            hour.get(&(field.to_string(), stat.to_string()))
                .map(|m| match stat {
                    "mean" => m.value / f64::from(m.count),
                    _ => m.value,
                })
        };
        let mut carried = |field: &'static str, value: Option<f64>| match value {
            Some(v) => *last.entry(field).insert_entry(v).get(),
            None => last.get(field).copied().unwrap_or(0.0),
        };
        let direction = match (get("winddir_east", "mean"), get("winddir_north", "mean")) {
            (Some(east), Some(north)) => Some(Bearing { east, north }.mean()),
            _ => None,
        };
        let hour_end = DateTime::from_timestamp(hour_start + 60 * i64::from(step_minutes), 0)
            .expect("a valid time");
        let time = hour_end.min(end);
        let record = HourRecordFlux {
            time: time.fixed_offset(),
            tempc: carried("tempc", get("tempc", "mean")),
            tempinc: carried("tempinc", get("tempinc", "mean")),
            humidity: carried("humidity", get("humidity", "mean")),
            humidityin: carried("humidityin", get("humidityin", "mean")),
            windspeedkph: carried("windspeedkph", get("windspeedkph", "mean")),
            windgustkph: carried("windgustkph", get("windgustkph", "max")),
            windgustmeankph: carried("windgustmeankph", get("windgustkph", "mean")),
            winddir: carried("winddir", direction),
            rainratemm: carried("rainratemm", get("rainratemm", "mean")),
            rainmm: get("rainmm", "sum").unwrap_or(0.0),
            uv: carried("uv", get("uv", "mean")),
            solarradiation: carried("solarradiation", get("solarradiation", "mean")),
            tempcmax: get("tempc", "max"),
            tempcmin: get("tempc", "min"),
            tempincmax: get("tempinc", "max"),
            tempincmin: get("tempinc", "min"),
            uvmax: get("uv", "max"),
            peakrainratemm: get("rainratemm", "max"),
        };
        if time > start {
            records.push(record);
        }
    }
    records
}

pub(crate) fn build_monthly_flux(
    bucket: &str,
    location: &LocationFilter,
    tz: &Zone,
    start: DateTime<Utc>,
    end: DateTime<Utc>,
) -> String {
    let zone = zone_preamble(tz);
    let with_uv = [
        "tempc",
        "tempinc",
        "humidity",
        "humidityin",
        "uv",
        "solarradiation",
    ];
    let without_uv = &with_uv[..4]
        .iter()
        .chain(&with_uv[5..])
        .copied()
        .collect::<Vec<_>>();
    let stored = |start, fields: &[&str], func: &str, every: &str| {
        in_storage(
            bucket,
            "weather",
            location,
            tz,
            start,
            end,
            fields,
            func,
            every,
            &["_measurement", "_field"],
        )
    };
    let daily_max = stored(start, &with_uv, "max", "1d");
    let daily_min = stored(start, without_uv, "min", "1d");
    let hourly_mean = stored(start, without_uv, "mean", "1h");
    // A day earlier, so the first day's rain has a counter to start from.
    let daily_rain = stored(start, &["rainmm"], "sum", "1d");
    let tidy = r#"|> group(columns: ["_time"])
|> pivot(rowKey:["_time"], columnKey:["_field"], valueColumn:"_value")
|> sort(columns:["_time"])"#;
    let dropped = r#"|> drop(columns: ["_model", "_field", "_start", "_stop", "_value", "_measurement", "submitted_by"])"#;
    format!(
        r#"{zone}
daily_max = {daily_max}
|> aggregateWindow(every: 1d, fn: max, createEmpty: false, timeSrc: "_start", location: tz)

daily_min = {daily_min}
|> aggregateWindow(every: 1d, fn: min, createEmpty: false, timeSrc: "_start", location: tz)

maximums = daily_max
|> aggregateWindow(every: 1mo, fn: max, createEmpty: false, timeSrc: "_start", location: tz)
{tidy}
{dropped}

mean_maximums = daily_max
|> aggregateWindow(every: 1mo, fn: mean, createEmpty: false, timeSrc: "_start", location: tz)
{tidy}
{dropped}

// The mean of hourly means, so each hour counts the same however many
// readings got through: uploads drop out more at night than by day.
averages = {hourly_mean}
|> aggregateWindow(every: 1mo, fn: mean, createEmpty: false, timeSrc: "_start", location: tz)
{tidy}
{dropped}

mean_minimums = daily_min
|> aggregateWindow(every: 1mo, fn: mean, createEmpty: false, timeSrc: "_start", location: tz)
{tidy}
{dropped}

minimums = daily_min
|> aggregateWindow(every: 1mo, fn: min, createEmpty: false, timeSrc: "_start", location: tz)
{tidy}
|> drop(columns: ["_model", "_field", "_start", "_stop", "_value", "submitted_by"])

// Rain on each day: `rainmm` is the rain since the previous reading.
rainy_days = {daily_rain}
|> group()
|> aggregateWindow(every: 1d, fn: sum, timeSrc: "_start", location: tz)
|> fill(value: 0.0)

total_rain = rainy_days
|> aggregateWindow(every: 1mo, fn: sum, createEmpty: false, timeSrc: "_start", location: tz)
|> rename(columns: {{ _value: "totalrainmm" }})
|> drop(columns: ["_model", "_field", "_start", "_stop", "_value", "_measurement", "submitted_by", "model"])

rainy_days_count = rainy_days
|> map(fn: (r) => ({{ r with _value: if r._value > 0 then 1 else 0 }}))
|> aggregateWindow(every: 1mo, fn: sum, createEmpty: false, timeSrc: "_start", location: tz)
|> rename(columns: {{ _value: "raindayscount" }})
|> drop(columns: ["model", "_field", "_start", "_stop", "_value", "_measurement", "submitted_by"])

rain = join(
    tables: {{left: total_rain, right: rainy_days_count}},
    on: ["_time"],
    method: "inner"
)

max_mmax = join(
  tables: {{absolute: maximums, mean: mean_maximums}},
  on: ["_time"],
  method: "inner"
)

min_mmin = join(
  tables: {{absolute: minimums, mean: mean_minimums}},
  on: ["_time"],
  method: "inner"
)

min_max = join(
  tables: {{min: min_mmin, max: max_mmax}},
  on: ["_time"],
  method: "inner"
)

max_and_avgs = join(
  tables: {{abs: min_max, avg: averages}},
  on: ["_time"],
  method: "inner"
)

all_stats = join(
    tables: {{left: max_and_avgs, right: rain}},
    on: ["_time"],
    method: "inner"
)

// The day of each month's record high and low, and its wettest day.
hottest_days = daily_max
|> filter(fn: (r) => r._field == "tempc")
|> window(every: 1mo, location: tz)
|> max()
|> map(fn: (r) => ({{ _time: r._start, tempc_absolute_max_day: r._time }}))
|> group(columns: ["_time"])

coldest_days = daily_min
|> filter(fn: (r) => r._field == "tempc")
|> window(every: 1mo, location: tz)
|> min()
|> map(fn: (r) => ({{ _time: r._start, tempc_absolute_min_day: r._time }}))
|> group(columns: ["_time"])

wettest_days = rainy_days
|> window(every: 1mo, location: tz)
|> max()
|> map(fn: (r) => ({{ _time: r._start, rain_max_day: r._time, rain_max_day_mm: r._value }}))
|> group(columns: ["_time"])

extreme_days = join(
    tables: {{hot: hottest_days, cold: coldest_days}},
    on: ["_time"],
    method: "inner"
)

dated_extremes = join(
    tables: {{temp: extreme_days, rain: wettest_days}},
    on: ["_time"],
    method: "inner"
)

join(
    tables: {{stats: all_stats, days: dated_extremes}},
    on: ["_time"],
    method: "inner"
)
  |> sort(columns: ["_time"])
  |> map(fn: (r) => ({{
      r with
          _field: "placeholder",
          _value: "placeholder"
}}))
    "#
    )
}

pub(crate) async fn query_flux_month_records(
    state: &Arc<ServerState>,
    flux: &str,
) -> Result<Vec<MonthRecordFlux>, ApiError> {
    Ok(state.client.query(flux).await?)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(time: &str, field: &str, stat: &str, value: f64) -> FieldValueFlux {
        FieldValueFlux {
            time: DateTime::parse_from_rfc3339(time).unwrap(),
            field: field.into(),
            stat: stat.into(),
            value,
        }
    }

    fn utc(t: &str) -> DateTime<Utc> {
        DateTime::parse_from_rfc3339(t).unwrap().to_utc()
    }

    #[test]
    fn assembles_hours_carrying_readings_but_not_rain_or_extremes() {
        let (start, end) = (utc("2026-12-07T01:00:00Z"), utc("2026-12-07T03:20:00Z"));
        // An hour's mean unit vector, from directions in degrees.
        let east = |d: &[f64]| d.iter().map(|d| d.to_radians().sin()).sum::<f64>() / d.len() as f64;
        let north =
            |d: &[f64]| d.iter().map(|d| d.to_radians().cos()).sum::<f64>() / d.len() as f64;
        // Stamped with their hour's start.
        let stats = vec![
            // Ends at `start`, so only seeds the carried values.
            row("2026-12-07T00:00:00Z", "tempc", "mean", 20.0),
            row("2026-12-07T00:00:00Z", "tempc", "max", 21.0),
            row("2026-12-07T00:00:00Z", "rainmm", "sum", 5.0),
            row("2026-12-07T01:00:00Z", "humidity", "mean", 60.0),
            // A second series in the same hour is merged.
            row("2026-12-07T01:00:00Z", "humidity", "mean", 70.0),
            row("2026-12-07T01:00:00Z", "windgustkph", "max", 30.0),
            row("2026-12-07T01:00:00Z", "windgustkph", "max", 25.0),
            row("2026-12-07T01:00:00Z", "windgustkph", "mean", 12.0),
            row("2026-12-07T02:00:00Z", "tempc", "mean", 22.0),
            row("2026-12-07T02:00:00Z", "rainmm", "sum", 0.4),
            row("2026-12-07T02:00:00Z", "rainmm", "sum", 0.1),
            row("2026-12-07T02:00:00Z", "rainratemm", "max", 18.0),
            row("2026-12-07T02:00:00Z", "rainratemm", "max", 24.0),
            row("2026-12-07T02:00:00Z", "rainratemm", "mean", 0.5),
            row("2026-12-07T03:00:00Z", "rainmm", "sum", 0.2),
            row(
                "2026-12-07T00:00:00Z",
                "winddir_east",
                "mean",
                east(&[90.0]),
            ),
            row(
                "2026-12-07T00:00:00Z",
                "winddir_north",
                "mean",
                north(&[90.0]),
            ),
            // Either side of north averages to north, not south.
            row(
                "2026-12-07T02:00:00Z",
                "winddir_east",
                "mean",
                east(&[350.0, 20.0]),
            ),
            row(
                "2026-12-07T02:00:00Z",
                "winddir_north",
                "mean",
                north(&[350.0, 20.0]),
            ),
        ];
        let hours = assemble_hours(stats, start, end, 60);
        let times: Vec<String> = hours.iter().map(|h| h.time.to_rfc3339()).collect();
        // Stamped with the hour's end; the unfinished hour with `end`.
        assert_eq!(
            times,
            [
                "2026-12-07T02:00:00+00:00",
                "2026-12-07T03:00:00+00:00",
                "2026-12-07T03:20:00+00:00"
            ]
        );
        let (two, three, now) = (&hours[0], &hours[1], &hours[2]);
        assert_eq!(two.tempc, 20.0, "carried");
        assert_eq!(two.humidity, 65.0, "mean of both series");
        assert_eq!(two.windgustkph, 30.0, "strongest of both series");
        assert_eq!(two.windgustmeankph, 12.0, "typical gust, not the peak");
        assert_eq!(two.rainmm, 0.0, "rain isn't carried");
        assert_eq!(two.tempcmax, None, "extremes aren't carried");
        assert_eq!(two.peakrainratemm, None, "extremes aren't carried");
        assert_eq!(three.peakrainratemm, Some(24.0), "hardest of both series");
        assert_eq!(three.rainratemm, 0.5, "mean kept for current conditions");
        assert!((two.winddir - 90.0).abs() < 1e-9, "carried");
        assert_eq!(three.tempc, 22.0);
        assert!((three.rainmm - 0.5).abs() < 1e-9, "both series' rain");
        assert!((three.winddir - 5.0).abs() < 1e-9, "{}", three.winddir);
        assert_eq!(three.solarradiation, 0.0, "nothing to carry");
        assert_eq!(three.windgustmeankph, 12.0, "carried");
        assert_eq!(now.rainmm, 0.2);
        assert_eq!(now.tempc, 22.0);
    }

    #[test]
    fn assembles_shorter_windows_stamped_with_their_end() {
        let (start, end) = (utc("2026-12-07T02:00:00Z"), utc("2026-12-07T02:25:00Z"));
        let stats = vec![
            row("2026-12-07T02:00:00Z", "tempc", "mean", 20.0),
            row("2026-12-07T02:00:00Z", "rainmm", "sum", 0.4),
            row("2026-12-07T02:20:00Z", "tempc", "mean", 21.0),
        ];
        let windows = assemble_hours(stats, start, end, 10);
        let times: Vec<String> = windows.iter().map(|w| w.time.to_rfc3339()).collect();
        assert_eq!(
            times,
            ["2026-12-07T02:10:00+00:00", "2026-12-07T02:25:00+00:00"]
        );
        assert_eq!(windows[0].rainmm, 0.4);
        assert_eq!(windows[1].tempc, 21.0);
    }

    #[test]
    fn current_conditions_take_the_newest_series_and_average_wind() {
        let latest = vec![
            row("2026-12-07T00:00:00Z", "tempc", "", 18.0),
            row("2026-12-07T01:00:30Z", "tempc", "", 19.0),
            row("2026-12-07T01:00:00Z", "humidity", "", 50.0),
        ];
        let wind = vec![
            row("2026-12-07T00:55:00Z", "windspeedkph", "", 10.0),
            row("2026-12-07T00:56:00Z", "windspeedkph", "", 20.0),
            row("2026-12-07T00:55:00Z", "windgustkph", "", 30.0),
            row("2026-12-07T00:56:00Z", "windgustkph", "", 25.0),
            row("2026-12-07T00:55:00Z", "winddir", "", 340.0),
            row("2026-12-07T00:56:00Z", "winddir", "", 10.0),
        ];
        let now = current_from(latest, wind);
        assert_eq!(now.tempc, Some(19.0));
        assert_eq!(now.humidity, Some(50.0));
        assert_eq!(now.uv, None);
        assert_eq!(now.windspeedkph, Some(15.0));
        assert_eq!(now.windgustkph, Some(30.0));
        assert!((now.winddir.unwrap() - 355.0).abs() < 1e-9);
        assert_eq!(
            now.observed,
            Some(utc("2026-12-07T01:00:30Z").timestamp() as f64)
        );
        let calm = current_from(Vec::new(), Vec::new());
        assert_eq!((calm.windspeedkph, calm.winddir), (None, None));
    }
}
