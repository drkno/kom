use crate::types::{HourRecordFlux, MonthRecordFlux, RoomRecordFlux, RoomSeriesFlux};
use crate::{ApiError, ServerState};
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
|> sort(columns: ["_time"])
|> aggregateWindow(every: 1h, fn: mean, createEmpty: false)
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

pub(crate) fn build_range_flux(
    bucket: &str,
    location: &LocationFilter,
    start: &str,
    end: &str,
) -> String {
    let loc = location.flux();
    format!(
        r#"import "date"
import "math"

// Start two days early so that hours with missing values at the start of the
// range can be filled from the last real reading, rather than defaulting to 0.
readings = from(bucket: "{bucket}")
|> range(start: date.sub(d: 2d, from: time(v: "{start}")), stop: time(v: "{end}"))
|> filter(fn: (r) => r._measurement == "weather"){loc}
|> filter(fn: (r) =>
r._field == "tempc" or r._field == "tempinc" or r._field == "humidity" or r._field == "humidityin" or
r._field == "windspeedkph" or r._field == "windgustkph" or r._field == "winddir" or r._field == "rainratemm" or
r._field == "totalrainmm" or r._field == "uv" or r._field == "solarradiation")
// Merge series from different tag values (e.g. the gateway's submitted_by IP changing) so each hour
// is returned once rather than once per tag set.
|> group(columns: ["_measurement", "_field"])
|> sort(columns: ["_time"])

// An hour's gust is its strongest one; averaging would hide the peaks.
gusts = readings
|> filter(fn: (r) => r._field == "windgustkph")
|> aggregateWindow(every: 1h, fn: max, createEmpty: false)

// Directions wrap around, so average them as unit vectors: a plain mean of
// 350° and 10° would give 180°. Stamped with the hour's end like the others.
directions = readings
|> filter(fn: (r) => r._field == "winddir")
|> window(every: 1h, createEmpty: false)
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

means = readings
|> filter(fn: (r) => r._field != "windgustkph" and r._field != "winddir")
|> aggregateWindow(every: 1h, fn: mean, createEmpty: false)

// The streams carry different _start/_stop (query range vs each hour), so
// regroup without them or pivot would keep their hours on separate rows.
union(tables: [means, gusts, directions])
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
|> fill(column: "totalrainmm", usePrevious: true)
|> fill(column: "totalrainmm", value: 0.0)
|> fill(column: "uv", usePrevious: true)
|> fill(column: "uv", value: 0.0)
|> fill(column: "solarradiation", usePrevious: true)
|> fill(column: "solarradiation", value: 0.0)
|> filter(fn: (r) => r._time > time(v: "{start}"))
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
    start: &str,
    end: &str,
) -> String {
    let loc = location.flux();
    format!(
        r#"maximums = from(bucket: "{bucket}")
|> range(start: time(v: "{start}"), stop: time(v: "{end}"))
|> filter(fn: (r) => r._measurement == "weather"){loc}
|> filter(fn: (r) =>
r._field == "tempc" or r._field == "tempinc" or r._field == "humidity" or r._field == "humidityin" or
r._field == "uv" or r._field == "solarradiation")
|> aggregateWindow(every: 1mo, fn: max, createEmpty: false, timeSrc: "_start")
// Merge series of one field with different tags (location, gateway
// address). Aggregating each series first keeps the query pushed down.
|> group(columns: ["_measurement", "_field"])
|> aggregateWindow(every: 1mo, fn: max, createEmpty: false, timeSrc: "_start")
|> group(columns: ["_time"])
|> pivot(rowKey:["_time"], columnKey:["_field"], valueColumn:"_value")
|> sort(columns:["_time"])
|> drop(columns: ["_model", "_field", "_start", "_stop", "_value", "_measurement", "submitted_by"])

mean_maximums = from(bucket: "{bucket}")
|> range(start: time(v: "{start}"), stop: time(v: "{end}"))
|> filter(fn: (r) => r._measurement == "weather"){loc}
|> filter(fn: (r) =>
r._field == "tempc" or r._field == "tempinc" or r._field == "humidity" or r._field == "humidityin" or
r._field == "uv" or r._field == "solarradiation")
|> aggregateWindow(every: 1d, fn: max, createEmpty: false, timeSrc: "_start")
// Merge series of one field with different tags (location, gateway
// address). Aggregating each series first keeps the query pushed down.
|> group(columns: ["_measurement", "_field"])
|> aggregateWindow(every: 1d, fn: max, createEmpty: false, timeSrc: "_start")
|> aggregateWindow(every: 1mo, fn: mean, createEmpty: false, timeSrc: "_start")
|> group(columns: ["_time"])
|> pivot(rowKey:["_time"], columnKey:["_field"], valueColumn:"_value")
|> sort(columns:["_time"])
|> drop(columns: ["_model", "_field", "_start", "_stop", "_value", "_measurement", "submitted_by"])

averages = from(bucket: "{bucket}")
|> range(start: time(v: "{start}"), stop: time(v: "{end}"))
|> filter(fn: (r) => r._measurement == "weather"){loc}
|> filter(fn: (r) =>
r._field == "tempc" or r._field == "tempinc" or r._field == "humidity" or r._field == "humidityin" or
r._field == "solarradiation")
|> aggregateWindow(every: 1mo, fn: mean, createEmpty: false, timeSrc: "_start")
// Merge series of one field with different tags (location, gateway
// address). Aggregating each series first keeps the query pushed down.
|> group(columns: ["_measurement", "_field"])
|> aggregateWindow(every: 1mo, fn: mean, createEmpty: false, timeSrc: "_start")
|> group(columns: ["_time"])
|> pivot(rowKey:["_time"], columnKey:["_field"], valueColumn:"_value")
|> sort(columns:["_time"])
|> drop(columns: ["_model", "_field", "_start", "_stop", "_value", "_measurement", "submitted_by"])

mean_minimums = from(bucket: "{bucket}")
|> range(start: time(v: "{start}"), stop: time(v: "{end}"))
|> filter(fn: (r) => r._measurement == "weather"){loc}
|> filter(fn: (r) =>
r._field == "tempc" or r._field == "tempinc" or r._field == "humidity" or r._field == "humidityin" or
r._field == "solarradiation")
|> aggregateWindow(every: 1d, fn: min, createEmpty: false, timeSrc: "_start")
// Merge series of one field with different tags (location, gateway
// address). Aggregating each series first keeps the query pushed down.
|> group(columns: ["_measurement", "_field"])
|> aggregateWindow(every: 1d, fn: min, createEmpty: false, timeSrc: "_start")
|> aggregateWindow(every: 1mo, fn: mean, createEmpty: false, timeSrc: "_start")
|> group(columns: ["_time"])
|> pivot(rowKey:["_time"], columnKey:["_field"], valueColumn:"_value")
|> sort(columns:["_time"])
|> drop(columns: ["_model", "_field", "_start", "_stop", "_value", "_measurement", "submitted_by"])

minimums = from(bucket: "{bucket}")
|> range(start: time(v: "{start}"), stop: time(v: "{end}"))
|> filter(fn: (r) => r._measurement == "weather"){loc}
|> filter(fn: (r) =>
r._field == "tempc" or r._field == "tempinc" or r._field == "humidity" or r._field == "humidityin" or
r._field == "solarradiation")
|> aggregateWindow(every: 1mo, fn: min, createEmpty: false, timeSrc: "_start")
// Merge series of one field with different tags (location, gateway
// address). Aggregating each series first keeps the query pushed down.
|> group(columns: ["_measurement", "_field"])
|> aggregateWindow(every: 1mo, fn: min, createEmpty: false, timeSrc: "_start")
|> group(columns: ["_time"])
|> pivot(rowKey:["_time"], columnKey:["_field"], valueColumn:"_value")
|> sort(columns:["_time"])
|> drop(columns: ["_model", "_field", "_start", "_stop", "_value", "submitted_by"])

rainy_days = from(bucket: "{bucket}")
|> range(start: time(v: "{start}"), stop: time(v: "{end}"))
|> filter(fn: (r) => r._measurement == "weather"){loc}
|> filter(fn: (r) => r._field == "totalrainmm")
|> difference(nonNegative: true)
|> aggregateWindow(every: 1d, fn: sum, timeSrc: "_start")
|> fill(value: 0.0)
|> group(columns: ["_time"])
|> max(column: "_value")
|> group()

total_rain = rainy_days
|> aggregateWindow(every: 1mo, fn: sum, createEmpty: false, timeSrc: "_start")
|> rename(columns: {{ _value: "totalrainmm" }})
|> drop(columns: ["_model", "_field", "_start", "_stop", "_value", "_measurement", "submitted_by", "model"])

rainy_days_count = rainy_days
|> map(fn: (r) => ({{ r with _value: if r._value > 0 then 1 else 0 }}))
|> aggregateWindow(every: 1mo, fn: sum, createEmpty: false, timeSrc: "_start")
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
