//! Batches points from every source and writes them to InfluxDB.
//!
//! Points that fail to write (Influx restarting, network blip) are kept and
//! retried with the next batch, up to a cap so an outage can't grow memory
//! without bound.

use super::line::Point;
use crate::influx::InfluxClient;
use std::collections::VecDeque;
use std::time::Duration;
use tokio::sync::mpsc;

/// Most points held while Influx is unreachable: a day of one-minute
/// uploads from a handful of sources.
const MAX_PENDING: usize = 10_000;
const FLUSH_INTERVAL: Duration = Duration::from_secs(5);

pub enum Sink {
    Influx {
        client: Box<InfluxClient>,
        bucket: String,
    },
    /// Prints line protocol to stdout instead of writing.
    Stdout,
}

#[derive(Clone)]
pub struct Writer {
    tx: mpsc::UnboundedSender<Vec<Point>>,
}

impl Writer {
    /// Starts the background writer task.
    pub fn spawn(sink: Sink) -> Self {
        let (tx, rx) = mpsc::unbounded_channel();
        tokio::spawn(run(sink, rx));
        Self { tx }
    }

    pub fn send(&self, points: Vec<Point>) {
        if !points.is_empty() && self.tx.send(points).is_err() {
            tracing::error!("writer has stopped; points dropped");
        }
    }
}

async fn run(sink: Sink, mut rx: mpsc::UnboundedReceiver<Vec<Point>>) {
    let mut pending: VecDeque<String> = VecDeque::new();
    let mut ticker = tokio::time::interval(FLUSH_INTERVAL);
    ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    loop {
        tokio::select! {
            received = rx.recv() => {
                let Some(points) = received else { break };
                pending.extend(points.iter().map(Point::to_line));
                while pending.len() > MAX_PENDING {
                    pending.pop_front();
                    tracing::warn!("write backlog full; oldest point dropped");
                }
                // Write straight away; the ticker only drives retries.
                flush(&sink, &mut pending).await;
            }
            _ = ticker.tick() => flush(&sink, &mut pending).await,
        }
    }
    flush(&sink, &mut pending).await;
}

async fn flush(sink: &Sink, pending: &mut VecDeque<String>) {
    if pending.is_empty() {
        return;
    }
    let body = pending.iter().cloned().collect::<Vec<_>>().join("\n");
    match sink {
        Sink::Stdout => {
            println!("{body}");
            pending.clear();
        }
        Sink::Influx { client, bucket } => match client.write(bucket, &body).await {
            Ok(()) => pending.clear(),
            Err(crate::influx::InfluxError::Http { status, body })
                if status.is_client_error() && status != reqwest::StatusCode::TOO_MANY_REQUESTS =>
            {
                // A 4xx other than rate limiting won't succeed on retry
                // (bad token, malformed point, field type clash), so drop it.
                tracing::error!(%status, %body, points = pending.len(), "influx rejected write; points dropped");
                pending.clear();
            }
            Err(e) => {
                tracing::warn!(error = %e, points = pending.len(), "influx write failed; will retry");
            }
        },
    }
}
