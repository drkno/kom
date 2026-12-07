use crate::types::{CurrentFlux, HourRecordFlux, MonthRecordFlux, RoomRecordFlux, RoomSeriesFlux};
use crate::{ApiError, ServerState};
use chrono::{DateTime, Offset, SecondsFormat, TimeDelta, TimeZone, Utc};
use chrono_tz::Tz;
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

/// Hourly mean of each room's readings, stamped like the weather rows with
/// the end of the hour. Hours without readings are left out, not filled.
pub(crate) fn build_rooms_hourly_flux(
    bucket: &str,
    location: &LocationFilter,
    tz: Tz,
    start: DateTime<Utc>,
    end: DateTime<Utc>,
) -> String {
    let zone = zone_preamble(tz);
    let rooms = in_storage(
        bucket,
        "indoor",
        location,
        tz,
        start,
        end,
        &["tempc", "humidity"],
        "mean",
        "1h",
        &["room", "_field"],
    );
    format!(
        r#"{zone}
{rooms}
|> aggregateWindow(every: 1h, fn: mean, createEmpty: false, location: tz)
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
fn zone_preamble(tz: Tz) -> String {
    format!(
        "import \"timezone\"\n\ntz = timezone.location(name: \"{}\")\n",
        tz.name()
    )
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
    tz: Tz,
    start: DateTime<Utc>,
    end: DateTime<Utc>,
) -> Vec<(DateTime<Utc>, DateTime<Utc>, i32)> {
    let offset = |t: DateTime<Utc>| {
        tz.offset_from_utc_datetime(&t.naive_utc())
            .fix()
            .local_minus_utc()
    };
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
/// `func` to the site's local hours or days (`every`: "1h" or "1d"), stamped
/// with each window's start, and grouped by `group`, sorted by time. Grouping
/// by measurement and field merges series (the gateway's address and tags
/// have changed over time); no columns keeps each series apart. Either way a
/// series can still have two rows for one local window, where daylight saving
/// split it.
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
    tz: Tz,
    start: DateTime<Utc>,
    end: DateTime<Utc>,
    fields: &[&str],
    func: &str,
    every: &str,
    group: &[&str],
) -> String {
    let period = match every {
        "1h" => 3600,
        "1d" => 86400,
        _ => unreachable!("windows are hours or days"),
    };
    let loc = location.flux();
    let fields = fields
        .iter()
        .map(|f| format!("r._field == \"{f}\""))
        .collect::<Vec<_>>()
        .join(" or ");
    let group = if group.is_empty() {
        // Each series, with the pieces' differing bounds left out of the key.
        r#"columns: ["_start", "_stop", "_time", "_value"], mode: "except""#.to_string()
    } else {
        let columns = group
            .iter()
            .map(|c| format!("\"{c}\""))
            .collect::<Vec<_>>()
            .join(", ");
        format!("columns: [{columns}]")
    };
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
|> group({group})
|> sort(columns: ["_time"])"#
    )
}

/// Rain that fell in each of the site's local hours or days (`every`) from
/// `start` to `end`, one table per series, stamped with each window's start
/// (daylight saving can split a window in two).
///
/// `totalrainmm` is a running total that can go back to zero at any time,
/// so rain is how much it rose, from the window's first reading to its last
/// and since the previous window's last. Where it fell, it was reset and
/// counted up again from zero: the rain is then the rise to the highest
/// reading before the reset plus the value after it. Series are kept apart
/// so two of them reporting in one window (as when the gateway's address
/// changed) aren't compared with each other.
fn rain_steps(
    bucket: &str,
    location: &LocationFilter,
    tz: Tz,
    start: DateTime<Utc>,
    end: DateTime<Utc>,
    every: &str,
) -> String {
    let stored = |func: &str| {
        let readings = in_storage(
            bucket,
            "weather",
            location,
            tz,
            start,
            end,
            &["totalrainmm"],
            func,
            every,
            &[],
        );
        format!("{readings}\n    |> set(key: \"_field\", value: \"{func}\")")
    };
    let (first, last, max) = (stored("first"), stored("last"), stored("max"));
    format!(
        r#"union(tables: [
    {first},
    {last},
    {max},
])
|> group(columns: ["_start", "_stop", "_time", "_value", "_field"], mode: "except")
|> pivot(rowKey: ["_time"], columnKey: ["_field"], valueColumn: "_value")
|> sort(columns: ["_time"])
|> duplicate(column: "last", as: "step")
|> difference(columns: ["step"], keepFirst: true)
|> map(fn: (r) => {{
    // A series' first window has no previous one. Rebuilt from the step, the
    // previous reading can be off by rounding, so a drop only counts as a
    // reset beyond the gauge's resolution (0.1 mm or more).
    previous = if exists r.step then r.last - r.step else r.first
    since = if previous - r.first > 0.01 then r.first
        else if r.first > previous then r.first - previous
        else 0.0
    within = if r.max - r.last > 0.01 then r.max - r.first + r.last else r.last - r.first
    return {{r with _value: since + within}}
}})
|> keep(columns: ["_time", "_value"])"#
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
pub(crate) const CURRENT_WINDOW_MINUTES: u32 = 10;

/// Current conditions as of `end`: the latest reading of each field in the
/// last day, except wind, which is the mean speed, strongest gust and
/// vector-mean direction over the last [`CURRENT_WINDOW_MINUTES`]. Also
/// `observed`, the time of the latest reading (Unix seconds). One row, or
/// none if the station hasn't reported for a day.
pub(crate) fn build_current_flux(bucket: &str, location: &LocationFilter, end: &str) -> String {
    let loc = location.flux();
    format!(
        r#"import "date"
import "math"

windowStart = date.sub(d: {CURRENT_WINDOW_MINUTES}m, from: time(v: "{end}"))

readings = from(bucket: "{bucket}")
|> range(start: date.sub(d: 1d, from: time(v: "{end}")), stop: time(v: "{end}"))
|> filter(fn: (r) => r._measurement == "weather"){loc}
|> filter(fn: (r) =>
r._field == "tempc" or r._field == "tempinc" or r._field == "humidity" or r._field == "humidityin" or
r._field == "windspeedkph" or r._field == "windgustkph" or r._field == "winddir" or r._field == "rainratemm" or
r._field == "uv" or r._field == "solarradiation")
|> group(columns: ["_measurement", "_field"])
|> sort(columns: ["_time"])

latest = readings
|> filter(fn: (r) => r._field != "windspeedkph" and r._field != "windgustkph" and r._field != "winddir")
|> last()

wind = readings |> filter(fn: (r) => r._time >= windowStart)

speed = wind |> filter(fn: (r) => r._field == "windspeedkph") |> mean()

gust = wind |> filter(fn: (r) => r._field == "windgustkph") |> max()

observed = readings
|> filter(fn: (r) => r._field == "tempc")
|> last()
|> map(fn: (r) => ({{r with _field: "observed", _value: float(v: uint(v: r._time)) / 1000000000.0}}))

direction = wind
|> filter(fn: (r) => r._field == "winddir")
|> reduce(
    identity: {{x: 0.0, y: 0.0}},
    fn: (r, accumulator) => ({{
        x: accumulator.x + math.cos(x: r._value * math.pi / 180.0),
        y: accumulator.y + math.sin(x: r._value * math.pi / 180.0),
    }}),
)
|> map(fn: (r) => ({{r with _value: math.mod(x: math.atan2(y: r.y, x: r.x) * 180.0 / math.pi + 360.0, y: 360.0)}}))

union(tables: [latest, speed, gust, direction, observed])
|> keep(columns: ["_measurement", "_field", "_value"])
|> group()
|> pivot(rowKey: ["_measurement"], columnKey: ["_field"], valueColumn: "_value")
"#
    )
}

pub(crate) async fn query_current(
    state: &Arc<ServerState>,
    flux: &str,
) -> Result<Vec<CurrentFlux>, ApiError> {
    Ok(state.client.query(flux).await?)
}

pub(crate) fn build_range_flux(
    bucket: &str,
    location: &LocationFilter,
    tz: Tz,
    start: DateTime<Utc>,
    end: DateTime<Utc>,
) -> String {
    let loc = location.flux();
    let zone = zone_preamble(tz);
    // Start two days early so that hours with missing values at the start of
    // the range can be filled from the last real reading, rather than 0.
    let early = start - TimeDelta::days(2);
    // `merge` combines one hour's values from different series.
    let hourly = |fields: &[&str], func: &str, merge: &str| {
        format!(
            "{}\n|> aggregateWindow(every: 1h, fn: {merge}, createEmpty: false, location: tz)",
            in_storage(
                bucket,
                "weather",
                location,
                tz,
                early,
                end,
                fields,
                func,
                "1h",
                &["_measurement", "_field"],
            )
        )
    };
    let gusts = hourly(&["windgustkph"], "max", "max");
    let highs = hourly(&["tempc", "tempinc", "uv"], "max", "max");
    let lows = hourly(&["tempc", "tempinc"], "min", "min");
    let rain = rain_steps(bucket, location, tz, early, end, "1h");
    let means = hourly(
        &[
            "tempc",
            "tempinc",
            "humidity",
            "humidityin",
            "windspeedkph",
            "rainratemm",
            "uv",
            "solarradiation",
        ],
        "mean",
        "mean",
    );
    let (early, start, end) = (flux_time(early), flux_time(start), flux_time(end));
    format!(
        r#"import "math"
{zone}
// An hour's gust is its strongest one; averaging would hide the peaks.
gusts = {gusts}

// Directions wrap around, so average them as unit vectors: a plain mean of
// 350° and 10° would give 180°. That needs every reading. Stamped with the
// hour's end like the others.
directions = from(bucket: "{bucket}")
|> range(start: {early}, stop: {end})
|> filter(fn: (r) => r._measurement == "weather"){loc}
|> filter(fn: (r) => r._field == "winddir")
|> group(columns: ["_measurement", "_field"])
|> window(every: 1h, createEmpty: false, location: tz)
|> reduce(
    identity: {{x: 0.0, y: 0.0}},
    fn: (r, accumulator) => ({{
        x: accumulator.x + math.cos(x: r._value * math.pi / 180.0),
        y: accumulator.y + math.sin(x: r._value * math.pi / 180.0),
    }}),
)
|> map(fn: (r) => ({{r with
    _time: r._stop,
    _value: math.mod(x: math.atan2(y: r.y, x: r.x) * 180.0 / math.pi + 360.0, y: 360.0),
}}))
|> drop(columns: ["x", "y"])

// Each hour's extremes, so daily highs, lows and peak UV are real readings
// rather than the highest hourly average.
highs = {highs}
|> map(fn: (r) => ({{r with _field: r._field + "max"}}))

lows = {lows}
|> map(fn: (r) => ({{r with _field: r._field + "min"}}))

// Rain that fell in each hour, summed over series.
rain = {rain}
|> group()
|> aggregateWindow(every: 1h, fn: sum, createEmpty: false, location: tz)
|> set(key: "_measurement", value: "weather")
|> set(key: "_field", value: "rainmm")

means = {means}

// The streams carry different _start/_stop (query range vs each hour), so
// regroup without them or pivot would keep their hours on separate rows.
union(tables: [means, gusts, directions, highs, lows, rain])
|> group(columns: ["_measurement", "_field"])
|> pivot(rowKey:["_time"], columnKey:["_field"], valueColumn:"_value")
|> sort(columns:["_time"])
|> fill(column: "tempc", usePrevious: true)
|> fill(column: "tempc", value: 0.0)
|> fill(column: "tempinc", usePrevious: true)
|> fill(column: "tempinc", value: 0.0)
|> fill(column: "humidity", usePrevious: true)
|> fill(column: "humidity", value: 0.0)
|> fill(column: "humidityin", usePrevious: true)
|> fill(column: "humidityin", value: 0.0)
|> fill(column: "windspeedkph", usePrevious: true)
|> fill(column: "windspeedkph", value: 0.0)
|> fill(column: "windgustkph", usePrevious: true)
|> fill(column: "windgustkph", value: 0.0)
|> fill(column: "winddir", usePrevious: true)
|> fill(column: "winddir", value: 0.0)
|> fill(column: "rainratemm", usePrevious: true)
|> fill(column: "rainratemm", value: 0.0)
|> fill(column: "rainmm", value: 0.0)
|> fill(column: "uv", usePrevious: true)
|> fill(column: "uv", value: 0.0)
|> fill(column: "solarradiation", usePrevious: true)
|> fill(column: "solarradiation", value: 0.0)
|> filter(fn: (r) => r._time > {start})
|> rename(columns: {{_measurement: "_field"}})
|> set(key: "_value", value: "weather")
"#
    )
}

pub(crate) async fn query_flux(
    state: &Arc<ServerState>,
    flux: &str,
) -> Result<Vec<HourRecordFlux>, ApiError> {
    Ok(state.client.query(flux).await?)
}

pub(crate) fn build_monthly_flux(
    bucket: &str,
    location: &LocationFilter,
    tz: Tz,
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
    let daily_rain = rain_steps(
        bucket,
        location,
        tz,
        start - TimeDelta::days(1),
        end,
        "1d",
    );
    let tidy = r#"|> group(columns: ["_time"])
|> pivot(rowKey:["_time"], columnKey:["_field"], valueColumn:"_value")
|> sort(columns:["_time"])"#;
    let dropped = r#"|> drop(columns: ["_model", "_field", "_start", "_stop", "_value", "_measurement", "submitted_by"])"#;
    let start = flux_time(start);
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

// Rain on each day, from a day early so rain between the last reading
// before the range and the first in it is counted.
rainy_days = {daily_rain}
|> filter(fn: (r) => r._time >= {start})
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

all_stats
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
