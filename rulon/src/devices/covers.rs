//! Covers, such as blinds, curtains and shutters
//!
//! A cover has a drive with a separate output for each direction. The outputs
//! follow the state of the drive, which has at most one direction, so they are
//! never on together. All times come from the configuration of the cover.
//!
//! A cover may have two push buttons, which work without Home Assistant, the
//! broker and the panel.

use std::{
    sync::Arc,
    time::{Duration, Instant},
};

use kbus::ProcessDataView;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::{config::CoverConfig, devices::button::Button};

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

/// Two push buttons of a cover.
#[derive(Debug, Clone, PartialEq)]
struct CoverButtons {
    open: Button,
    close: Button,
    /// Shortest time of holding a button
    hold: Duration,
    /// Press that has started the movement. Its release may stop the cover.
    started: Option<(Direction, Instant)>,
    /// True since both buttons were pressed until both are released
    locked: bool,
}

impl CoverButtons {
    /// Creates the buttons from a checked configuration, if the cover has them.
    fn new(config: &CoverConfig) -> Option<CoverButtons> {
        Some(CoverButtons {
            open: Button::new(config.input_open?),
            close: Button::new(config.input_close?),
            hold: Duration::from_millis(config.hold_ms?.into()),
            started: None,
            locked: false,
        })
    }

    /// Reads the inputs and returns what the cover should do now. A press starts
    /// only a cover at rest, any other one stops it.
    fn update(
        &mut self,
        now: Instant,
        at_rest: bool,
        inputs: &ProcessDataView,
    ) -> Option<CoverAction> {
        let opens = self.open.update(inputs);
        let closes = self.close.update(inputs);

        if self.open.is_pressed() && self.close.is_pressed() {
            self.locked = true;
            self.started = None;
            return Some(CoverAction::Stop);
        }
        if self.locked {
            self.locked = self.open.is_pressed() || self.close.is_pressed();
            return None;
        }
        if opens || closes {
            if !at_rest {
                self.started = None;
                return Some(CoverAction::Stop);
            }
            let (direction, action) = if opens {
                (Direction::Open, CoverAction::Open)
            } else {
                (Direction::Close, CoverAction::Close)
            };
            self.started = Some((direction, now));
            return Some(action);
        }
        let (direction, since) = self.started?;
        let button = match direction {
            Direction::Open => &self.open,
            Direction::Close => &self.close,
        };
        if button.is_pressed() {
            return None;
        }
        self.started = None;
        (now.duration_since(since) >= self.hold).then_some(CoverAction::Stop)
    }
}

/// A cover with a drive on two outputs.
#[derive(Debug, Clone)]
struct Cover {
    /// Shared, so that the K-Bus loop copies and compares the state without the
    /// texts in the configuration
    config: Arc<CoverConfig>,
    drive: Drive,
    buttons: Option<CoverButtons>,
}

/// Compares the configurations only by their address. The K-Bus loop looks for
/// changes in every cycle, and a configuration never changes in place.
impl PartialEq for Cover {
    fn eq(&self, other: &Cover) -> bool {
        Arc::ptr_eq(&self.config, &other.config)
            && self.drive == other.drive
            && self.buttons == other.buttons
    }
}

impl Cover {
    fn new(config: &CoverConfig) -> Cover {
        Cover {
            config: Arc::new(config.clone()),
            drive: Drive::New,
            buttons: CoverButtons::new(config),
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

    /// Returns true if the cover neither moves nor waits to move.
    fn at_rest(&self) -> bool {
        matches!(self.drive, Drive::New | Drive::Stopped { next: None, .. })
    }

    /// Returns true if the buttons block all movements.
    fn is_locked(&self) -> bool {
        self.buttons.as_ref().is_some_and(|buttons| buttons.locked)
    }

    /// Reads the buttons and moves the drive on.
    fn update(&mut self, now: Instant, inputs: &ProcessDataView, outputs: &mut ProcessDataView) {
        let at_rest = self.at_rest();
        if let Some(buttons) = &mut self.buttons
            && let Some(action) = buttons.update(now, at_rest, inputs)
        {
            self.request(action, now);
        }
        self.update_drive(now, outputs);
    }

    /// Ends the movement that has lasted long enough and starts the next one
    /// after the pause.
    fn update_drive(&mut self, now: Instant, outputs: &mut ProcessDataView) {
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

    /// Executes a request from outside. It takes over a movement started by
    /// a button, so a release of the button does not stop the cover anymore.
    fn control(&mut self, action: CoverAction, now: Instant, outputs: &mut ProcessDataView) {
        if self.is_locked() && action != CoverAction::Stop {
            return;
        }
        if let Some(buttons) = &mut self.buttons {
            buttons.started = None;
        }
        self.request(action, now);
        self.update_drive(now, outputs);
    }

    fn request(&mut self, action: CoverAction, now: Instant) {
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

    /// Returns true if a cover does not move because both its buttons were
    /// pressed and at least one of them has not been released yet.
    pub fn is_locked(&self, id: &str) -> bool {
        let mut covers = self.covers.iter();
        covers.any(|cover| cover.config.id == id && cover.is_locked())
    }

    /// Reads the buttons, and stops and starts the drives whose time has come.
    pub fn update(
        &mut self,
        now: Instant,
        inputs: &ProcessDataView,
        outputs: &mut ProcessDataView,
    ) {
        for cover in &mut self.covers {
            cover.update(now, inputs, outputs);
        }
    }

    /// Opens, closes or stops a cover. A cover that moves in the other direction
    /// stops and starts again after its pause.
    ///
    /// The identifier of an unknown or disabled cover has no effect, and neither
    /// has a request to move a cover that is locked by its buttons.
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
                *cover = previous.clone();
            } else {
                outputs.set(previous.config.output_open, false);
                outputs.set(previous.config.output_close, false);
            }
        }
    }
}
