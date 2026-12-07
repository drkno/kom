//! Collects readings from the sources in a TOML config file (see
//! `kom::ingest::config`) and writes them to InfluxDB.

use clap::Parser;
use dotenvy::dotenv;
use kom::influx::InfluxClient;
use kom::ingest::config::{IngestConfig, SourceConfig};
use kom::ingest::writer::{Sink, Writer};
use kom::ingest::{echonet, ecowitt};
use tokio::task::JoinSet;
use tracing_subscriber::EnvFilter;

#[derive(Parser, Debug)]
#[command(version, about = "Collects weather and indoor readings into InfluxDB")]
struct Args {
    /// Path to the sources config file
    #[arg(long, env = "KOM_INGEST_CONFIG", default_value = "kom-ingest.toml")]
    config: String,

    /// InfluxDB URL
    #[arg(long, env = "INFLUX_URL", required_unless_present = "dry_run")]
    influx_url: Option<String>,

    /// InfluxDB token with write access to the bucket
    #[arg(
        long,
        env = "INFLUX_TOKEN",
        hide_env_values = true,
        required_unless_present = "dry_run"
    )]
    influx_token: Option<String>,

    /// InfluxDB bucket
    #[arg(long, env = "INFLUX_BUCKET", required_unless_present = "dry_run")]
    influx_bucket: Option<String>,

    /// InfluxDB organization
    #[arg(long, env = "INFLUX_ORG", default_value = "default")]
    influx_org: String,

    /// Print line protocol to stdout instead of writing to InfluxDB
    #[arg(long)]
    dry_run: bool,
}

#[tokio::main]
async fn main() -> std::process::ExitCode {
    dotenv().ok();
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")),
        )
        .with_writer(std::io::stderr)
        .init();

    let args = Args::parse();
    let config = match IngestConfig::load(&args.config) {
        Ok(config) => config,
        Err(e) => {
            tracing::error!("{e}");
            return std::process::ExitCode::FAILURE;
        }
    };

    let sink = if args.dry_run {
        Sink::Stdout
    } else {
        let (Some(url), Some(token), Some(bucket)) =
            (args.influx_url, args.influx_token, args.influx_bucket)
        else {
            unreachable!("clap requires these unless --dry-run");
        };
        match InfluxClient::new(&url, &args.influx_org, &token) {
            Ok(client) => {
                tracing::info!(%url, org = %args.influx_org, %bucket, "writing to InfluxDB");
                Sink::Influx {
                    client: Box::new(client),
                    bucket,
                }
            }
            Err(e) => {
                tracing::error!("invalid InfluxDB settings: {e}");
                return std::process::ExitCode::FAILURE;
            }
        }
    };
    let writer = Writer::spawn(sink);

    let needs_echonet = config
        .sources
        .iter()
        .any(|s| matches!(s, SourceConfig::Echonet(_)));
    let echonet_client = if needs_echonet {
        match echonet::Client::bind(config.echonet_bind).await {
            Ok(client) => Some(client),
            Err(e) => {
                tracing::error!(address = %config.echonet_bind, "cannot bind ECHONET Lite socket: {e}");
                return std::process::ExitCode::FAILURE;
            }
        }
    } else {
        None
    };

    let mut tasks = JoinSet::new();
    for source in config.sources {
        let writer = writer.clone();
        match source {
            SourceConfig::Ecowitt(c) => {
                tasks.spawn(async move {
                    let listen = c.listen;
                    if let Err(e) = ecowitt::run(c, writer).await {
                        tracing::error!(%listen, "ecowitt listener stopped: {e}");
                    }
                });
            }
            SourceConfig::Echonet(c) => {
                let client = echonet_client.clone().expect("bound above");
                tasks.spawn(echonet::run(c, client, writer));
            }
        }
    }

    tokio::select! {
        _ = tasks.join_next() => {
            // Sources run forever, so one ending means it failed to start.
            tracing::error!("a source stopped; exiting");
            std::process::ExitCode::FAILURE
        }
        _ = shutdown_signal() => std::process::ExitCode::SUCCESS,
    }
}

async fn shutdown_signal() {
    let terminate = async {
        match tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
            Ok(mut signal) => {
                signal.recv().await;
            }
            Err(_) => std::future::pending::<()>().await,
        }
    };
    tokio::select! {
        _ = tokio::signal::ctrl_c() => {},
        _ = terminate => {},
    }
}
