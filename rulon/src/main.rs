//! Home automation application for the WAGO PFC200

use std::{
    env,
    path::PathBuf,
    process::ExitCode,
    sync::Arc,
    time::{Duration, SystemTime},
};

use anyhow::{Context, bail};
use tokio::{
    runtime::Runtime,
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
    saved_state::SavedState,
};

mod app;
mod config;
mod devices;
mod file;
mod http;
mod kbus;
mod mqtt;
mod saved_state;

/// How long to wait for unfinished work, such as saving devices, before exiting
const SHUTDOWN_TIMEOUT: Duration = Duration::from_secs(1);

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

async fn run(config: Config) -> Result<(), anyhow::Error> {
    info!(?config);

    let cancellation = CancellationToken::new();
    cancel_on_signal(cancellation.clone())?;
    let (command_tx, command_rx) = unbounded_channel();
    let (snapshot_tx, snapshots) = unbounded_channel();

    let mut bus = kbus::open_bus()?;
    let devices = DevicesConfig::load(&config.devices, bus.rail())?;
    // The first bus cycle already sends these outputs, so lights do not blink.
    if let Some(state) = SavedState::load(&config.state) {
        state.restore(SystemTime::now(), &devices, bus.outputs_mut());
    }
    let devices = Devices::new(Arc::new(devices));
    let rail = bus.rail().clone();
    let bus_done = kbus::spawn(bus, devices, command_rx, snapshot_tx, cancellation.clone())?;

    let mut saving = None;
    // `None` means that the bus loop has ended. `bus_done` below returns its error.
    if let Some(app) = App::start(rail, config.devices, command_tx, snapshots).await {
        if let (Some(controller), Some(mqtt_config)) = (config.controller, config.mqtt) {
            tokio::spawn(mqtt::run(controller, mqtt_config, app.clone()));
        }
        saving = Some(tokio::spawn(saved_state::follow(config.state, app.clone())));
        tokio::spawn(async move {
            // The bus loop keeps working without the server.
            if let Err(err) = http::serve(config.http, app).await {
                error!(error = format!("{err:#}"), "HTTP server failed");
            }
        });
    }

    cancellation.cancelled().await;
    info!("Shutting down");

    let result = bus_done.await;
    // The end of the bus loop ends the saving, which first writes the last state.
    if let Some(saving) = saving
        && saving.await.is_err()
    {
        error!("Saving the state panicked");
    }
    result
        .context("K-Bus thread panicked")?
        .context("K-Bus thread failed")
}

fn main() -> ExitCode {
    let config = match load_config() {
        Ok(config) => config,
        Err(err) => {
            // The message may contain a password from a wrong place, so it must
            // not get into the log, which may be sent to another machine.
            eprintln!("{err:#}");
            return ExitCode::FAILURE;
        }
    };

    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info"));
    fmt().with_env_filter(filter).init();

    let result = Runtime::new()
        .context("failed to start the runtime")
        .and_then(|runtime| {
            let result = runtime.block_on(run(config));
            // Looking up the name of the broker cannot be cancelled and may take
            // much longer than this.
            runtime.shutdown_timeout(SHUTDOWN_TIMEOUT);
            result
        });
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            error!(error = format!("{err:#}"));
            ExitCode::FAILURE
        }
    }
}
