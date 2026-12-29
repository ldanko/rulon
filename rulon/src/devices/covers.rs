//! Covers, such as blinds, curtains and shutters
//!
//! A cover has a drive with a separate output for each direction. The outputs
//! follow the state of the drive, which has at most one direction, so they are
//! never on together. All times come from the configuration of the cover.

use std::{
    sync::Arc,
    time::{Duration, Instant},
};

use kbus::ProcessDataView;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::config::CoverConfig;

#[cfg(test)]
mod tests;

/// Requested action of a cover.
#[derive(Debug, Clone, Copy, PartialEq, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum CoverAction {
    /// Move to the open position, for a blind or a shutter up
    Open,
    /// Move to the closed position, for a blind or a shutter down
    Close,
    /// Stop the movement. It has no effect on a cover that does not move.
    Stop,
}

/// Movement of a cover. It tells which output is on.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Motion {
    /// Both outputs are off, also during the pause before a movement
    Stopped,
    Opening,
    Closing,
}

/// A cover and its current state.
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
pub struct CoverState {
    #[serde(flatten)]
    pub config: CoverConfig,
    /// Current movement. A cover that has reached the end position is still
    /// reported as moving until its output turns off.
    pub motion: Motion,
}

impl CoverState {
    /// Reads the state of a cover.
    pub fn new(config: &CoverConfig, covers: &Covers) -> CoverState {
        // A disabled cover is not on the list.
        let cover = covers
            .covers
            .iter()
            .find(|cover| cover.config.id == config.id);
        CoverState {
            config: config.clone(),
            motion: cover.map_or(Motion::Stopped, Cover::motion),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Direction {
    Open,
    Close,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Drive {
    /// The first update has not come yet. Until then the cover does not know the
    /// time, and another device may have used its outputs just before.
    New,
    Stopped {
        since: Instant,
        /// Direction of the last movement, which may start again without the
        /// pause. A new cover has none and waits before both directions.
        last: Option<Direction>,
        /// Movement that starts after the pause
        next: Option<Direction>,
    },
    Moving {
        since: Instant,
        direction: Direction,
    },
}

/// A cover with a drive on two outputs.
#[derive(Debug, Clone)]
struct Cover {
    /// Shared, so that the K-Bus loop copies and compares the state without the
    /// texts in the configuration
    config: Arc<CoverConfig>,
    drive: Drive,
}

/// Compares the configurations only by their address. The K-Bus loop looks for
/// changes in every cycle, and a configuration never changes in place.
impl PartialEq for Cover {
    fn eq(&self, other: &Cover) -> bool {
        Arc::ptr_eq(&self.config, &other.config) && self.drive == other.drive
    }
}

impl Cover {
    fn new(config: &CoverConfig) -> Cover {
        Cover {
            config: Arc::new(config.clone()),
            drive: Drive::New,
        }
    }

    fn motion(&self) -> Motion {
        match self.drive {
            Drive::New | Drive::Stopped { .. } => Motion::Stopped,
            Drive::Moving { direction, .. } => match direction {
                Direction::Open => Motion::Opening,
                Direction::Close => Motion::Closing,
            },
        }
    }

    /// Returns how long the output stays on without a request to stop.
    fn longest_move(&self, direction: Direction) -> Duration {
        let travel = match direction {
            Direction::Open => self.config.travel_open_seconds,
            Direction::Close => self.config.travel_close_seconds,
        };
        let margin = Duration::from_secs_f64(self.config.travel_margin_seconds);
        Duration::from_secs_f64(travel).saturating_add(margin)
    }

    fn direction_pause(&self) -> Duration {
        Duration::from_millis(self.config.direction_pause_ms.into())
    }

    /// Ends the movement that has lasted long enough and starts the next one
    /// after the pause.
    fn update(&mut self, now: Instant, outputs: &mut ProcessDataView) {
        match self.drive {
            Drive::New => {
                self.drive = Drive::Stopped {
                    since: now,
                    last: None,
                    next: None,
                };
            }
            Drive::Stopped {
                since,
                last,
                next: Some(direction),
            } if last == Some(direction) || now.duration_since(since) >= self.direction_pause() => {
                self.drive = Drive::Moving {
                    since: now,
                    direction,
                };
            }
            Drive::Moving { since, direction }
                if now.duration_since(since) >= self.longest_move(direction) =>
            {
                self.stop(now, None);
            }
            Drive::Stopped { .. } | Drive::Moving { .. } => {}
        }
        self.write(outputs);
    }

    /// Stops the drive. The next movement, if any, replaces the one that waits.
    fn stop(&mut self, now: Instant, next: Option<Direction>) {
        let (since, last) = match self.drive {
            Drive::New => (now, None),
            // The pause goes on.
            Drive::Stopped { since, last, .. } => (since, last),
            Drive::Moving { direction, .. } => (now, Some(direction)),
        };
        self.drive = Drive::Stopped { since, last, next };
    }

    fn control(&mut self, action: CoverAction, now: Instant, outputs: &mut ProcessDataView) {
        let requested = match action {
            CoverAction::Open => Some(Direction::Open),
            CoverAction::Close => Some(Direction::Close),
            CoverAction::Stop => None,
        };
        let current = match self.drive {
            Drive::Moving { direction, .. } => Some(direction),
            Drive::New | Drive::Stopped { .. } => None,
        };
        // A repeated request does not extend the movement.
        if current.is_none() || current != requested {
            self.stop(now, requested);
        }
        self.update(now, outputs);
    }

    /// Sets both outputs. Nothing else turns on the outputs of a cover.
    fn write(&self, outputs: &mut ProcessDataView) {
        let motion = self.motion();
        outputs.set(self.config.output_open, motion == Motion::Opening);
        outputs.set(self.config.output_close, motion == Motion::Closing);
    }
}

/// Control of all enabled covers.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Covers {
    covers: Vec<Cover>,
}

impl Covers {
    /// Creates the covers from a checked configuration, all stopped.
    pub fn new(covers: &[CoverConfig]) -> Covers {
        let enabled = covers.iter().filter(|cover| cover.enabled);
        Covers {
            covers: enabled.map(Cover::new).collect(),
        }
    }

    /// Stops and starts the drives whose time has come.
    pub fn update(&mut self, now: Instant, outputs: &mut ProcessDataView) {
        for cover in &mut self.covers {
            cover.update(now, outputs);
        }
    }

    /// Opens, closes or stops a cover. A cover that moves in the other direction
    /// stops and starts again after its pause.
    ///
    /// The identifier of an unknown or disabled cover has no effect.
    pub fn control(
        &mut self,
        id: &str,
        action: CoverAction,
        now: Instant,
        outputs: &mut ProcessDataView,
    ) {
        if let Some(cover) = self.covers.iter_mut().find(|cover| cover.config.id == id) {
            cover.control(action, now, outputs);
        }
    }

    /// Takes the state of the previous covers with the same configuration, so
    /// that a change of another device does not stop them.
    ///
    /// Turns off the outputs of the other previous covers, also if another device
    /// uses them now.
    pub fn take_over(&mut self, previous: &Covers, outputs: &mut ProcessDataView) {
        for previous in &previous.covers {
            let mut covers = self.covers.iter_mut();
            if let Some(cover) = covers.find(|cover| cover.config == previous.config) {
                cover.drive = previous.drive;
            } else {
                outputs.set(previous.config.output_open, false);
                outputs.set(previous.config.output_close, false);
            }
        }
    }
}
