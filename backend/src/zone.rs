//! A location's IANA time zone, from a copy of the time zone database built
//! into the binary (container images often have none).

use chrono::{DateTime, Datelike, FixedOffset, NaiveDate, Utc};
use jiff::tz::TimeZone;

#[derive(Clone, Debug)]
pub(crate) struct Zone {
    /// The database's name for it, e.g. "Australia/Melbourne".
    name: String,
    tz: TimeZone,
}

impl PartialEq for Zone {
    fn eq(&self, other: &Self) -> bool {
        self.name == other.name
    }
}

impl Zone {
    /// The zone named `name`, if the database has it.
    pub(crate) fn get(name: &str) -> Option<Self> {
        let tz = TimeZone::get(name).ok()?;
        let name = tz.iana_name()?.to_string();
        Some(Self { name, tz })
    }

    pub(crate) fn name(&self) -> &str {
        &self.name
    }

    /// Seconds east of UTC at `at`.
    pub(crate) fn offset_seconds(&self, at: DateTime<Utc>) -> i32 {
        let timestamp = jiff::Timestamp::from_second(at.timestamp())
            .expect("chrono and jiff cover the same years");
        self.tz.to_offset(timestamp).seconds()
    }

    /// `at` as the zone's local time.
    pub(crate) fn local(&self, at: DateTime<Utc>) -> DateTime<FixedOffset> {
        let offset = FixedOffset::east_opt(self.offset_seconds(at))
            .expect("zone offsets are less than a day");
        at.with_timezone(&offset)
    }

    /// The first moment of `date` in the zone: midnight, or later where a
    /// change of offset skips it.
    pub(crate) fn start_of_day(&self, date: NaiveDate) -> DateTime<FixedOffset> {
        let start = i16::try_from(date.year())
            .ok()
            .and_then(|year| {
                jiff::civil::Date::new(year, date.month() as i8, date.day() as i8).ok()
            })
            .and_then(|date| date.to_zoned_datetime(self.tz.clone()).ok())
            .and_then(|zoned| zoned.start_of_day().ok())
            .expect("the dates kom shows are within jiff's range");
        let utc =
            DateTime::from_timestamp(start.timestamp().as_second(), 0).expect("a valid timestamp");
        self.local(utc)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn utc(text: &str) -> DateTime<Utc> {
        DateTime::parse_from_rfc3339(text).unwrap().to_utc()
    }

    #[test]
    fn knows_names_offsets_and_local_days() {
        assert!(Zone::get("Mars/Olympus").is_none());
        let sydney = Zone::get("Australia/Sydney").unwrap();
        assert_eq!(sydney.name(), "Australia/Sydney");
        assert_eq!(
            sydney.offset_seconds(utc("2026-07-01T00:00:00Z")),
            10 * 3600
        );
        assert_eq!(
            sydney.offset_seconds(utc("2026-12-01T00:00:00Z")),
            11 * 3600
        );
        assert_eq!(
            sydney.local(utc("2026-12-07T09:00:00Z")).to_rfc3339(),
            "2026-12-07T20:00:00+11:00"
        );
        let date = NaiveDate::from_ymd_opt(2026, 10, 4).unwrap();
        assert_eq!(
            sydney.start_of_day(date).to_rfc3339(),
            "2026-10-04T00:00:00+10:00"
        );
        let adelaide = Zone::get("Australia/Adelaide").unwrap();
        assert_eq!(
            adelaide.offset_seconds(utc("2026-07-01T00:00:00Z")),
            9 * 3600 + 1800
        );
    }
}
