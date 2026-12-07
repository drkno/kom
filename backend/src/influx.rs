//! Minimal InfluxDB v2 client.
//!
//! Replaces the unmaintained `influxdb2` crate. Our Flux queries already
//! pivot each result row into a complete record, so all we need is to POST
//! the query and deserialize each CSV row into a struct with serde. Writes
//! take pre-formatted line protocol (see `crate::ingest::line`).

use serde::de::DeserializeOwned;
use std::time::Duration;
use thiserror::Error;

/// Upper bound on a single Influx query, below the API request timeout.
const QUERY_TIMEOUT: Duration = Duration::from_secs(25);

#[derive(Debug, Error)]
pub enum InfluxError {
    #[error("request failed: {0}")]
    Request(#[from] reqwest::Error),

    #[error("HTTP {status}: {body}")]
    Http {
        status: reqwest::StatusCode,
        body: String,
    },

    #[error("query error: {0}")]
    Query(String),

    #[error("invalid token: {0}")]
    Token(#[from] reqwest::header::InvalidHeaderValue),

    #[error("invalid InfluxDB URL: {0}")]
    BadUrl(String),

    #[error("invalid CSV response: {0}")]
    Csv(#[from] csv::Error),
}

pub struct InfluxClient {
    http: reqwest::Client,
    base_url: String,
    org: String,
    query_url: reqwest::Url,
    auth_header: reqwest::header::HeaderValue,
}

impl InfluxClient {
    pub fn new(url: &str, org: &str, token: &str) -> Result<Self, InfluxError> {
        let http = reqwest::Client::builder().timeout(QUERY_TIMEOUT).build()?;
        let base_url = url.trim_end_matches('/').to_string();
        let query_url =
            reqwest::Url::parse_with_params(&format!("{base_url}/api/v2/query"), [("org", org)])
                .map_err(|e| InfluxError::BadUrl(e.to_string()))?;
        let mut auth_header = reqwest::header::HeaderValue::from_str(&format!("Token {token}"))?;
        auth_header.set_sensitive(true);
        Ok(Self {
            http,
            base_url,
            org: org.to_string(),
            query_url,
            auth_header,
        })
    }

    /// Writes line protocol (one point per line, nanosecond timestamps) to
    /// `bucket`. Influx rejects the whole batch if any line is malformed.
    pub async fn write(&self, bucket: &str, lines: &str) -> Result<(), InfluxError> {
        let url = reqwest::Url::parse_with_params(
            &format!("{}/api/v2/write", self.base_url),
            [
                ("org", self.org.as_str()),
                ("bucket", bucket),
                ("precision", "ns"),
            ],
        )
        .map_err(|e| InfluxError::BadUrl(e.to_string()))?;
        let response = self
            .http
            .post(url)
            .header(reqwest::header::AUTHORIZATION, self.auth_header.clone())
            .header(reqwest::header::CONTENT_TYPE, "text/plain; charset=utf-8")
            .body(lines.to_string())
            .send()
            .await?;
        let status = response.status();
        if !status.is_success() {
            let body = response.text().await.unwrap_or_default();
            return Err(InfluxError::Http { status, body });
        }
        Ok(())
    }

    /// Runs a Flux query and deserializes every result row into `T`.
    /// Columns are matched to fields by name; unknown columns are ignored.
    pub async fn query<T: DeserializeOwned>(&self, flux: &str) -> Result<Vec<T>, InfluxError> {
        let body = serde_json::json!({
            "query": flux,
            "type": "flux",
            "dialect": { "header": true, "annotations": [] },
        });
        let response = self
            .http
            .post(self.query_url.clone())
            .header(reqwest::header::AUTHORIZATION, self.auth_header.clone())
            .header(reqwest::header::ACCEPT, "application/csv")
            .header(reqwest::header::CONTENT_TYPE, "application/json")
            .body(body.to_string())
            .send()
            .await?;

        let status = response.status();
        let text = response.text().await?;
        if !status.is_success() {
            return Err(InfluxError::Http { status, body: text });
        }
        parse_csv(&text)
    }
}

/// Parses Influx's (unannotated) CSV response. A response holds one or more
/// tables, each introduced by a header row of the form `,result,table,...`;
/// data rows of the same table follow it. A query that fails part-way through
/// returns a table with `error` and `reference` columns instead.
fn parse_csv<T: DeserializeOwned>(text: &str) -> Result<Vec<T>, InfluxError> {
    let mut reader = csv::ReaderBuilder::new()
        .has_headers(false)
        .flexible(true)
        .from_reader(text.as_bytes());

    let mut headers: Option<csv::StringRecord> = None;
    let mut rows = Vec::new();
    for record in reader.records() {
        let record = record?;
        let is_header = record.get(1) == Some("result") && record.get(2) == Some("table");
        let is_error_header = record.get(1) == Some("error") && record.get(2) == Some("reference");
        if is_header || is_error_header {
            headers = Some(record);
            continue;
        }

        let Some(header) = &headers else {
            return Err(InfluxError::Query("data row before header".to_string()));
        };
        if header.get(1) == Some("error") {
            let message = record.get(1).unwrap_or("unknown error");
            return Err(InfluxError::Query(message.to_string()));
        }
        rows.push(record.deserialize(Some(header))?);
    }
    Ok(rows)
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::{DateTime, FixedOffset};
    use serde::Deserialize;

    #[derive(Debug, Deserialize, PartialEq)]
    struct Row {
        #[serde(alias = "_time")]
        time: DateTime<FixedOffset>,
        tempc: f64,
        count: i64,
    }

    #[test]
    fn parses_multiple_tables_and_ignores_extra_columns() {
        let text = ",result,table,_time,tempc,count,_measurement\r\n\
                    ,_result,0,2026-12-01T00:00:00Z,20.5,3,weather\r\n\
                    ,_result,0,2026-12-01T01:00:00Z,19,4,weather\r\n\
                    \r\n\
                    ,result,table,_time,count,tempc\r\n\
                    ,_result,1,2026-12-01T02:00:00Z,5,18.25\r\n";
        let rows: Vec<Row> = parse_csv(text).unwrap();
        assert_eq!(rows.len(), 3);
        assert_eq!(rows[0].tempc, 20.5);
        assert_eq!(rows[1].count, 4);
        assert_eq!(rows[2].tempc, 18.25);
        assert_eq!(rows[2].time.to_rfc3339(), "2026-12-01T02:00:00+00:00");
    }

    #[test]
    fn empty_response_is_empty() {
        let rows: Vec<Row> = parse_csv("\r\n").unwrap();
        assert!(rows.is_empty());
    }

    #[test]
    fn mid_stream_error_is_reported() {
        let text = ",error,reference\r\n,\"runtime error: boom\",\r\n";
        let err = parse_csv::<Row>(text).unwrap_err();
        assert!(matches!(err, InfluxError::Query(m) if m.contains("boom")));
    }

    #[test]
    fn empty_value_is_an_error_not_a_panic() {
        let text = ",result,table,_time,tempc,count\r\n,_result,0,2026-12-01T00:00:00Z,,1\r\n";
        assert!(parse_csv::<Row>(text).is_err());
    }
}
