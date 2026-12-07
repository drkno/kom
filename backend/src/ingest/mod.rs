//! `kom-ingest`: collects readings from configured sources into InfluxDB.

pub mod config;
pub mod echonet;
pub mod ecowitt;
pub mod line;
pub mod rain;
pub mod writer;
