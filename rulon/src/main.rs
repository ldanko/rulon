//! Home automation application for the WAGO PFC200

use std::{env, path::PathBuf, process::ExitCode, sync::Arc};

use anyhow::{Context, bail};
use tokio::{
    signal::unix::{self, SignalKind},
    sync::mpsc::unbounded_channel,
};
use tokio_util::sync::CancellationToken;
use tracing::{error, info};
use tracing_subscriber::{EnvFilter, fmt};

use crate::{
    app::App,
    config::{Config, DevicesConfig},
    devices::Devices,
};

mod app;
mod config;
mod devices;
mod http;
mod kbus;
mod mqtt;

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

/// Cancels the token after SIGINT or SIGTERM.
fn cancel_on_signal(cancellation: CancellationToken) -> Result<(), anyhow::Error> {
    let mut interrupt =
        unix::signal(SignalKind::interrupt()).context("failed to set up the SIGINT handler")?;
    let mut terminate =
        unix::signal(SignalKind::terminate()).context("failed to set up the SIGTERM handler")?;
    tokio::spawn(async move {
        tokio::select! {
            _ = interrupt.recv() => {}
            _ = terminate.recv() => {}
        }
        cancellation.cancel();
    });
    Ok(())
}

async fn run() -> Result<(), anyhow::Error> {
    let config = load_config()?;
    info!(?config);

    let cancellation = CancellationToken::new();
    cancel_on_signal(cancellation.clone())?;
    let (command_tx, command_rx) = unbounded_channel();
    let (snapshot_tx, snapshots) = unbounded_channel();

    let bus = kbus::open_bus()?;
    let devices = Devices::new(Arc::new(DevicesConfig::load(&config.devices, bus.rail())?));
    let rail = bus.rail().clone();
    let bus_done = kbus::spawn(bus, devices, command_rx, snapshot_tx, cancellation.clone())?;

    // `None` means that the bus loop has ended. `bus_done` below returns its error.
    if let Some(app) = App::start(rail, config.devices, command_tx, snapshots).await {
        if let (Some(controller), Some(mqtt_config)) = (config.controller, config.mqtt) {
            tokio::spawn(mqtt::run(controller, mqtt_config, app.clone()));
        }
        tokio::spawn(async move {
            // The bus loop keeps working without the server.
            if let Err(err) = http::serve(config.http, app).await {
                error!(error = format!("{err:#}"), "HTTP server failed");
            }
        });
    }

    cancellation.cancelled().await;
    info!("Shutting down");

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
