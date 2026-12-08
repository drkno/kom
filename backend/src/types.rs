use chrono::{DateTime, FixedOffset};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// A room's readings in one row of the rooms queries.
#[derive(Debug, Deserialize, Clone)]
pub(crate) struct RoomRecordFlux {
    #[serde(alias = "_time")]
    pub(crate) time: DateTime<FixedOffset>,
    pub(crate) room: String,
    // A field nobody reported is a missing column, so default to None.
    #[serde(default)]
    pub(crate) tempc: Option<f64>,
    #[serde(default)]
    pub(crate) humidity: Option<f64>,
}

/// One (room, field) pair that has reported recently.
#[derive(Debug, Deserialize, Clone)]
pub(crate) struct RoomSeriesFlux {
    pub(crate) room: String,
    #[serde(rename = "_field")]
    pub(crate) field: String,
}

/// A room's reading for one hour.
#[derive(Debug, Serialize, Deserialize, Clone, Default, PartialEq)]
pub(crate) struct RoomReading {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) tempc: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) humidity: Option<f64>,
}

/// A room today: its latest reading and the day's range.
#[derive(Debug, Serialize, Deserialize, Clone, Default, PartialEq)]
pub(crate) struct RoomToday {
    pub(crate) time: Option<DateTime<FixedOffset>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) tempc: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) humidity: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) mintemp: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) maxtemp: Option<f64>,
}

/// One value of one field: a reading, or a statistic (`stat`) of an hour's
/// readings.
#[derive(Debug, Deserialize, Clone)]
pub(crate) struct FieldValueFlux {
    #[serde(rename = "_time")]
    pub(crate) time: DateTime<FixedOffset>,
    #[serde(rename = "_field")]
    pub(crate) field: String,
    #[serde(default)]
    pub(crate) stat: String,
    #[serde(rename = "_value")]
    pub(crate) value: f64,
}

/// Current conditions; a field with no reading in the window is None.
#[derive(Debug, Clone, Default)]
pub(crate) struct CurrentFlux {
    pub(crate) tempc: Option<f64>,
    pub(crate) tempinc: Option<f64>,
    pub(crate) humidity: Option<f64>,
    pub(crate) humidityin: Option<f64>,
    pub(crate) windspeedkph: Option<f64>,
    pub(crate) windgustkph: Option<f64>,
    pub(crate) winddir: Option<f64>,
    pub(crate) rainratemm: Option<f64>,
    pub(crate) uv: Option<f64>,
    pub(crate) solarradiation: Option<f64>,
    /// When the latest reading was taken, in Unix seconds.
    pub(crate) observed: Option<f64>,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub(crate) struct HourRecordFlux {
    #[serde(alias = "_time")]
    pub(crate) time: DateTime<FixedOffset>,
    pub(crate) tempc: f64,
    pub(crate) tempinc: f64,
    pub(crate) humidity: f64,
    pub(crate) humidityin: f64,
    pub(crate) windspeedkph: f64,
    pub(crate) windgustkph: f64,
    /// The hour's mean gust: how gusty it typically was.
    pub(crate) windgustmeankph: f64,
    pub(crate) winddir: f64,
    pub(crate) rainratemm: f64,
    /// Rain that fell in the hour.
    pub(crate) rainmm: f64,
    pub(crate) uv: f64,
    pub(crate) solarradiation: f64,
    // The hour's extremes; absent from rows that only exist to seed fills.
    #[serde(default)]
    pub(crate) tempcmax: Option<f64>,
    #[serde(default)]
    pub(crate) tempcmin: Option<f64>,
    #[serde(default)]
    pub(crate) tempincmax: Option<f64>,
    #[serde(default)]
    pub(crate) tempincmin: Option<f64>,
    #[serde(default)]
    pub(crate) uvmax: Option<f64>,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub(crate) struct HourRecordWithDerivedTypes {
    pub(crate) time: DateTime<FixedOffset>,
    pub(crate) tempc: f64,
    pub(crate) tempinc: f64,
    pub(crate) humidity: f64,
    pub(crate) humidityin: f64,
    pub(crate) windspeedkph: f64,
    pub(crate) windgustkph: f64,
    /// The hour's mean gust: how gusty it typically was.
    pub(crate) windgustmeankph: f64,
    pub(crate) winddir: f64,
    pub(crate) rainratemm: f64,
    pub(crate) totalrainmm: f64,
    pub(crate) uv: f64,
    pub(crate) solarradiation: f64,
    pub(crate) feelslike: f64,
    pub(crate) feelslikein: f64,
    /// Highest and lowest outdoor temperature reading in the hour.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) tempcmax: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) tempcmin: Option<f64>,
    /// Highest UV index reading in the hour.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) uvmax: Option<f64>,
    /// Extra indoor rooms by name; empty when there are none.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub(crate) rooms: BTreeMap<String, RoomReading>,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub(crate) struct TodayDataWithDerivedTypes {
    pub(crate) time: DateTime<FixedOffset>,
    pub(crate) tempc: f64,
    pub(crate) tempinc: f64,
    pub(crate) humidity: f64,
    pub(crate) humidityin: f64,
    pub(crate) windspeedkph: f64,
    pub(crate) windgustkph: f64,
    pub(crate) winddir: f64,
    pub(crate) rainratemm: f64,
    pub(crate) totalrainmm: f64,
    pub(crate) uv: f64,
    pub(crate) mintemp: f64,
    pub(crate) maxtemp: f64,
    pub(crate) mintempin: f64,
    pub(crate) maxtempin: f64,
    pub(crate) sunrise: String,
    pub(crate) sunset: String,
    pub(crate) maxuv: f64,
    pub(crate) solarradiation: f64,
    pub(crate) feelslike: f64,
    pub(crate) feelslikein: f64,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub(crate) rooms: BTreeMap<String, RoomToday>,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub(crate) struct MonthRecordFlux {
    #[serde(alias = "_time")]
    pub(crate) time: DateTime<FixedOffset>,
    pub(crate) humidity: f64,
    pub(crate) humidity_absolute_max: f64,
    pub(crate) humidity_absolute_min: f64,
    pub(crate) humidity_mean_max: f64,
    pub(crate) humidity_mean_min: f64,
    pub(crate) humidityin: f64,
    pub(crate) humidityin_absolute_max: f64,
    pub(crate) humidityin_absolute_min: f64,
    pub(crate) humidityin_mean_max: f64,
    pub(crate) humidityin_mean_min: f64,
    pub(crate) solarradiation: f64,
    pub(crate) solarradiation_absolute_max: f64,
    pub(crate) solarradiation_absolute_min: f64,
    pub(crate) solarradiation_mean_max: f64,
    pub(crate) solarradiation_mean_min: f64,
    pub(crate) tempc: f64,
    pub(crate) tempc_absolute_max: f64,
    pub(crate) tempc_absolute_min: f64,
    pub(crate) tempc_mean_max: f64,
    pub(crate) tempc_mean_min: f64,
    pub(crate) tempinc: f64,
    pub(crate) tempinc_absolute_max: f64,
    pub(crate) tempinc_absolute_min: f64,
    pub(crate) tempinc_mean_max: f64,
    pub(crate) tempinc_mean_min: f64,
    pub(crate) totalrainmm: f64,
    pub(crate) raindayscount: i64,
    pub(crate) uv_absolute: f64,
    pub(crate) uv_mean: f64,
}

impl Default for HourRecordFlux {
    fn default() -> Self {
        Self {
            time: chrono::prelude::DateTime::from_timestamp(0_i64, 0_u32)
                .unwrap()
                .with_timezone(&FixedOffset::east_opt(0).unwrap()),
            tempc: 0_f64,
            tempinc: 0_f64,
            humidity: 0_f64,
            humidityin: 0_f64,
            windspeedkph: 0_f64,
            windgustkph: 0_f64,
            windgustmeankph: 0_f64,
            winddir: 0_f64,
            rainratemm: 0_f64,
            rainmm: 0_f64,
            uv: 0_f64,
            solarradiation: f64::MIN,
            tempcmax: None,
            tempcmin: None,
            tempincmax: None,
            tempincmin: None,
            uvmax: None,
        }
    }
}

impl Default for HourRecordWithDerivedTypes {
    fn default() -> Self {
        Self {
            time: chrono::prelude::DateTime::from_timestamp(0_i64, 0_u32)
                .unwrap()
                .with_timezone(&FixedOffset::east_opt(0).unwrap()),
            tempc: 0_f64,
            tempinc: 0_f64,
            humidity: 0_f64,
            humidityin: 0_f64,
            windspeedkph: 0_f64,
            windgustkph: 0_f64,
            windgustmeankph: 0_f64,
            winddir: 0_f64,
            rainratemm: 0_f64,
            totalrainmm: 0_f64,
            uv: 0_f64,
            solarradiation: f64::MIN,
            feelslike: f64::MIN,
            feelslikein: f64::MIN,
            tempcmax: None,
            tempcmin: None,
            uvmax: None,
            rooms: BTreeMap::new(),
        }
    }
}

impl From<HourRecordFlux> for HourRecordWithDerivedTypes {
    fn from(flux_record: HourRecordFlux) -> HourRecordWithDerivedTypes {
        let mut new_record = HourRecordWithDerivedTypes::default();
        new_record.time = flux_record.time;
        new_record.tempc = flux_record.tempc;
        new_record.tempinc = flux_record.tempinc;
        new_record.humidity = flux_record.humidity;
        new_record.humidityin = flux_record.humidityin;
        new_record.windspeedkph = flux_record.windspeedkph;
        new_record.windgustkph = flux_record.windgustkph;
        new_record.windgustmeankph = flux_record.windgustmeankph;
        new_record.winddir = flux_record.winddir;
        new_record.rainratemm = flux_record.rainratemm;
        new_record.totalrainmm = flux_record.rainmm;
        new_record.uv = flux_record.uv;
        new_record.solarradiation = flux_record.solarradiation;
        new_record.tempcmax = flux_record.tempcmax;
        new_record.tempcmin = flux_record.tempcmin;
        new_record.uvmax = flux_record.uvmax;
        new_record
    }
}

impl Default for TodayDataWithDerivedTypes {
    fn default() -> Self {
        Self {
            time: chrono::prelude::DateTime::from_timestamp(0_i64, 0_u32)
                .unwrap()
                .with_timezone(&FixedOffset::east_opt(0).unwrap()),
            tempc: 0_f64,
            tempinc: 0_f64,
            humidity: 0_f64,
            humidityin: 0_f64,
            windspeedkph: 0_f64,
            windgustkph: 0_f64,
            winddir: 0_f64,
            rainratemm: 0_f64,
            totalrainmm: 0_f64,
            uv: 0_f64,
            mintemp: f64::MAX,
            maxtemp: f64::MIN,
            mintempin: f64::MAX,
            maxtempin: f64::MIN,
            sunrise: "".to_string(),
            sunset: "".to_string(),
            maxuv: f64::MIN,
            solarradiation: f64::MIN,
            feelslike: f64::MIN,
            feelslikein: f64::MIN,
            rooms: BTreeMap::new(),
        }
    }
}

impl Default for MonthRecordFlux {
    fn default() -> Self {
        Self {
            time: chrono::prelude::DateTime::from_timestamp(0_i64, 0_u32)
                .unwrap()
                .with_timezone(&FixedOffset::east_opt(0).unwrap()),
            humidity: 0_f64,
            humidity_absolute_max: 0_f64,
            humidity_absolute_min: 0_f64,
            humidity_mean_max: 0_f64,
            humidity_mean_min: 0_f64,
            humidityin: 0_f64,
            humidityin_absolute_max: 0_f64,
            humidityin_absolute_min: 0_f64,
            humidityin_mean_max: 0_f64,
            humidityin_mean_min: 0_f64,
            solarradiation: 0_f64,
            solarradiation_absolute_max: 0_f64,
            solarradiation_absolute_min: 0_f64,
            solarradiation_mean_max: 0_f64,
            solarradiation_mean_min: 0_f64,
            tempc: 0_f64,
            tempc_absolute_max: 0_f64,
            tempc_absolute_min: 0_f64,
            tempc_mean_max: 0_f64,
            tempc_mean_min: 0_f64,
            tempinc: 0_f64,
            tempinc_absolute_max: 0_f64,
            tempinc_absolute_min: 0_f64,
            tempinc_mean_max: 0_f64,
            tempinc_mean_min: 0_f64,
            totalrainmm: 0_f64,
            raindayscount: 0_i64,
            uv_absolute: 0_f64,
            uv_mean: 0_f64,
        }
    }
}
