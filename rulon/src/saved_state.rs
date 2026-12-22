//! State of outputs that survives a restart
//!
//! The file contains all outputs, whatever is connected to them. After a restart
//! each class of devices has its own rule. Only lights return to their state.

use std::{
    fs,
    io::ErrorKind,
    path::{Path, PathBuf},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use anyhow::Context;
use kbus::{ProcessData, ProcessDataView};
use serde::{Deserialize, Serialize};
use tokio::{
    pin, select,
    task::spawn_blocking,
    time::{Instant, sleep_until},
};
use tokio_stream::StreamExt;
use tracing::{error, info, warn};

use crate::{app::App, config::DevicesConfig, file};

#[cfg(test)]
mod tests;

/// How old the file may be when the length of an outage matters. After a power
/// cut the outage seems longer by at most this time.
const MAX_AGE: Duration = Duration::from_secs(10 * 60);

/// Outputs at a point in time.
#[derive(Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SavedState {
    /// Seconds since the start of 1970, UTC
    saved_at: u64,
    /// Numbers of the outputs that were on
    outputs_on: Vec<usize>,
}

impl SavedState {
    /// Creates the state of these outputs at the given time.
    fn new(time: SystemTime, outputs: &ProcessDataView) -> SavedState {
        SavedState {
            // A clock before 1970 is as wrong as one at its start.
            saved_at: time
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_secs(),
            outputs_on: outputs.iter_ones().collect(),
        }
    }

    /// Loads the state from before the restart.
    ///
    /// Returns `None` if there is no file or it cannot be used, because lights
    /// have to work also without it.
    pub fn load(path: &Path) -> Option<SavedState> {
        let result = match fs::read_to_string(path) {
            Err(err) if err.kind() == ErrorKind::NotFound => {
                info!(path = %path.display(), "No saved state");
                return None;
            }
            Err(err) => Err(err.into()),
            Ok(contents) => toml::from_str(&contents).map_err(anyhow::Error::from),
        };
        result
            .inspect_err(|err| {
                warn!(path = %path.display(), error = format!("{err:#}"), "Ignoring the saved state");
            })
            .ok()
    }

    /// Turns on each enabled light that was on, unless the outage was longer than
    /// the light allows. Other outputs do not change.
    ///
    /// The length is unknown if the clock went back. A light with a limit then
    /// stays off.
    pub fn restore(&self, now: SystemTime, devices: &DevicesConfig, outputs: &mut ProcessDataView) {
        let outage = now
            .duration_since(UNIX_EPOCH)
            .ok()
            .and_then(|now| now.as_secs().checked_sub(self.saved_at));
        for light in devices.lights.iter().filter(|light| light.enabled) {
            let returns = light.max_outage_minutes.is_none_or(|minutes| {
                outage.is_some_and(|seconds| minutes > 0 && seconds <= u64::from(minutes) * 60)
            });
            if returns && self.outputs_on.contains(&light.output) {
                outputs.set(light.output, true);
                info!(light = light.id, "Light restored");
            }
        }
    }

    fn save(&self, path: &Path) -> Result<(), anyhow::Error> {
        let contents = format!(
            "# Written by rulon to restore lights after a restart.\n\n{}",
            toml::to_string(self).context("failed to serialize the state")?
        );
        file::replace(path, &contents)
            .with_context(|| format!("failed to write {}", path.display()))
    }
}

/// Saves the current outputs. A failure is only logged, because the next change
/// tries again.
async fn save(path: &Path, outputs: &ProcessDataView) {
    let state = SavedState::new(SystemTime::now(), outputs);
    let path = path.to_owned();
    let result = spawn_blocking(move || state.save(&path)).await;
    if let Err(err) = result.map_err(anyhow::Error::from).flatten() {
        error!(error = format!("{err:#}"), "Failed to save the state");
    }
}

/// Checks whether a light is on that returns only after a short outage.
fn outage_matters(app: &App) -> bool {
    app.lights().any(|light| {
        light.on
            && light
                .config
                .max_outage_minutes
                .is_some_and(|limit| limit > 0)
    })
}

/// Saves every change of outputs, and once more after the K-Bus loop has ended.
///
/// While a light with a limit is on, the file is also never older than
/// [`MAX_AGE`], so that the beginning of an outage is known.
pub async fn follow(path: PathBuf, app: App) {
    let mut saved: Option<ProcessData> = None;
    let mut saved_at = Instant::now();
    let changes = app.changes();
    pin!(changes);
    loop {
        select! {
            change = changes.next() => if change.is_none() {
                break;
            },
            () = sleep_until(saved_at + MAX_AGE), if outage_matters(&app) => {}
        }
        let outputs = app.outputs();
        let is_old = saved_at.elapsed() >= MAX_AGE && outage_matters(&app);
        if saved.as_ref() != Some(&outputs) || is_old {
            save(&path, &outputs).await;
            saved = Some(outputs);
            saved_at = Instant::now();
        }
    }
    save(&path, &app.outputs()).await;
}
