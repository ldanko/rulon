//! Home automation application for the WAGO PFC200

use std::{env, path::PathBuf, process::ExitCode};

use anyhow::{Context, bail};
use tokio::{
    signal::{self, unix::SignalKind},
    sync::mpsc::unbounded_channel,
};
use tokio_util::sync::CancellationToken;
use tracing::{error, info};
use tracing_subscriber::{EnvFilter, fmt};

use crate::config::Config;

mod config;
mod http;
mod kbus;

fn load_config() -> Result<Config, anyhow::Error> {
    let mut args = env::args_os().skip(1);
    match (args.next(), args.next(), args.next()) {
        (None, ..) => Ok(Config::default()),
        (Some(option), Some(path), None) if option == "--config" => {
            Config::load(&PathBuf::from(path))
        }
        _ => bail!("usage: rulon [--config <FILE>]"),
    }
}

async fn run() -> Result<(), anyhow::Error> {
    let config = load_config()?;
    info!(?config);

    let mut terminate = signal::unix::signal(SignalKind::terminate())
        .context("failed to set up the SIGTERM handler")?;
    let cancellation = CancellationToken::new();
    let (input_tx, input_rx) = unbounded_channel();
    let (snapshot_tx, snapshots) = unbounded_channel();

    let bus = kbus::open_bus()?;
    let bus_done = kbus::spawn(bus, input_rx, snapshot_tx, cancellation.clone())?;

    tokio::spawn(async move {
        // The bus loop keeps working without the panel.
        if let Err(err) = http::serve(config.http, input_tx, snapshots).await {
            error!(error = format!("{err:#}"), "Web panel failed");
        }
    });

    tokio::select! {
        result = signal::ctrl_c() => result.context("failed to listen for Ctrl+C")?,
        _ = terminate.recv() => {}
        () = cancellation.cancelled() => {}
    }
    info!("Shutting down");
    cancellation.cancel();

    bus_done
        .await
        .context("K-Bus thread panicked")?
        .context("K-Bus thread failed")
}

#[tokio::main]
async fn main() -> ExitCode {
    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info"));
    fmt().with_env_filter(filter).init();

    match run().await {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            error!(error = format!("{err:#}"));
            ExitCode::FAILURE
        }
    }
}
