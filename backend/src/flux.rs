use crate::types::{HourRecordFlux, MonthRecordFlux};
use crate::{ApiError, ServerState};
use influxdb2::models::Query as InfluxQuery;
use std::sync::Arc;

pub(crate) fn build_range_flux(bucket: &str, start: &str, end: &str) -> String {
    format!(
        r#"import "date"

// Start two days early so that hours with missing values at the start of the
// range can be filled from the last real reading, rather than defaulting to 0.
from(bucket: "{bucket}")
|> range(start: date.sub(d: 2d, from: time(v: "{start}")), stop: time(v: "{end}"))
|> filter(fn: (r) => r._measurement == "weather")
|> filter(fn: (r) =>
r._field == "tempc" or r._field == "tempinc" or r._field == "humidity" or r._field == "humidityin" or
r._field == "windspeedkph" or r._field == "windgustkph" or r._field == "winddir" or r._field == "rainratemm" or
r._field == "totalrainmm" or r._field == "uv" or r._field == "solarradiation")
// Merge series from different tag values (e.g. the gateway's submitted_by IP changing) so each hour
// is returned once rather than once per tag set.
|> group(columns: ["_measurement", "_field"])
|> sort(columns: ["_time"])
|> aggregateWindow(every: 1h, fn: mean, createEmpty: false)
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
    let query = InfluxQuery::new(flux.to_owned());
    let result = state.client.query::<HourRecordFlux>(Some(query)).await;

    match result {
        Ok(value) => Ok(value),
        Err(err) => Err(ApiError::Influx(err)),
    }
}

pub(crate) fn build_monthly_flux(bucket: &str, start: &str, end: &str) -> String {
    format!(
        r#"maximums = from(bucket: "{bucket}")
|> range(start: time(v: "{start}"), stop: time(v: "{end}"))
|> filter(fn: (r) => r._measurement == "weather")
|> filter(fn: (r) =>
r._field == "tempc" or r._field == "tempinc" or r._field == "humidity" or r._field == "humidityin" or
r._field == "uv" or r._field == "solarradiation")
|> aggregateWindow(every: 1mo, fn: max, createEmpty: false, timeSrc: "_start")
|> group(columns: ["_time"])
|> pivot(rowKey:["_time"], columnKey:["_field"], valueColumn:"_value")
|> sort(columns:["_time"])
|> drop(columns: ["_model", "_field", "_start", "_stop", "_value", "_measurement", "submitted_by"])

mean_maximums = from(bucket: "{bucket}")
|> range(start: time(v: "{start}"), stop: time(v: "{end}"))
|> filter(fn: (r) => r._measurement == "weather")
|> filter(fn: (r) =>
r._field == "tempc" or r._field == "tempinc" or r._field == "humidity" or r._field == "humidityin" or
r._field == "uv" or r._field == "solarradiation")
|> aggregateWindow(every: 1d, fn: max, createEmpty: false, timeSrc: "_start")
|> aggregateWindow(every: 1mo, fn: mean, createEmpty: false, timeSrc: "_start")
|> group(columns: ["_time"])
|> pivot(rowKey:["_time"], columnKey:["_field"], valueColumn:"_value")
|> sort(columns:["_time"])
|> drop(columns: ["_model", "_field", "_start", "_stop", "_value", "_measurement", "submitted_by"])

averages = from(bucket: "{bucket}")
|> range(start: time(v: "{start}"), stop: time(v: "{end}"))
|> filter(fn: (r) => r._measurement == "weather")
|> filter(fn: (r) =>
r._field == "tempc" or r._field == "tempinc" or r._field == "humidity" or r._field == "humidityin" or
r._field == "solarradiation")
|> aggregateWindow(every: 1mo, fn: mean, createEmpty: false, timeSrc: "_start")
|> group(columns: ["_time"])
|> pivot(rowKey:["_time"], columnKey:["_field"], valueColumn:"_value")
|> sort(columns:["_time"])
|> drop(columns: ["_model", "_field", "_start", "_stop", "_value", "_measurement", "submitted_by"])

mean_minimums = from(bucket: "{bucket}")
|> range(start: time(v: "{start}"), stop: time(v: "{end}"))
|> filter(fn: (r) => r._measurement == "weather")
|> filter(fn: (r) =>
r._field == "tempc" or r._field == "tempinc" or r._field == "humidity" or r._field == "humidityin" or
r._field == "solarradiation")
|> aggregateWindow(every: 1d, fn: min, createEmpty: false, timeSrc: "_start")
|> aggregateWindow(every: 1mo, fn: mean, createEmpty: false, timeSrc: "_start")
|> group(columns: ["_time"])
|> pivot(rowKey:["_time"], columnKey:["_field"], valueColumn:"_value")
|> sort(columns:["_time"])
|> drop(columns: ["_model", "_field", "_start", "_stop", "_value", "_measurement", "submitted_by"])

minimums = from(bucket: "{bucket}")
|> range(start: time(v: "{start}"), stop: time(v: "{end}"))
|> filter(fn: (r) => r._measurement == "weather")
|> filter(fn: (r) =>
r._field == "tempc" or r._field == "tempinc" or r._field == "humidity" or r._field == "humidityin" or
r._field == "solarradiation")
|> aggregateWindow(every: 1mo, fn: min, createEmpty: false, timeSrc: "_start")
|> group(columns: ["_time"])
|> pivot(rowKey:["_time"], columnKey:["_field"], valueColumn:"_value")
|> sort(columns:["_time"])
|> drop(columns: ["_model", "_field", "_start", "_stop", "_value", "submitted_by"])

rainy_days = from(bucket: "{bucket}")
|> range(start: time(v: "{start}"), stop: time(v: "{end}"))
|> filter(fn: (r) => r._measurement == "weather")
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
    let query = InfluxQuery::new(flux.to_owned());
    let result = state.client.query::<MonthRecordFlux>(Some(query)).await;

    match result {
        Ok(value) => Ok(value),
        Err(err) => Err(ApiError::Influx(err)),
    }
}
