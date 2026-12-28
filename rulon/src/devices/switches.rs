//! Switches
//!
//! A switch without times only turns on and off on request. The optional times
//! turn it off without any request, so they work also when Home Assistant, the
//! broker or the panel does not.

use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use kbus::ProcessDataView;
use schemars::JsonSchema;
use serde::Serialize;

use crate::config::SwitchConfig;

#[cfg(test)]
mod tests;

/// How much longer than `max_on_minutes` a switch may stay on. A thermostat with
/// the same time then turns it off first, also when its command comes a bit late.
/// That starts no pause here, so the thermostat alone controls its cycles and the
/// limit is only a backup.
const LIMIT_MARGIN: Duration = Duration::from_millis(250);

/// Requested state of a switch.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum SwitchRequest {
    /// Turn the switch off. A pause goes on.
    Off,
    /// Turn the switch on
    On {
        /// True to turn it on also during its pause, which then ends. Only for
        /// a deliberate decision of a person, never for an automation.
        override_pause: bool,
    },
}

/// Why a switch turns off by itself.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum TurnOffReason {
    /// No new request to turn on has come. A new one moves the time.
    RequestExpired,
    /// The switch reaches its longest time on. A new request changes nothing.
    /// The pause follows.
    Limit,
}

/// The nearest time when a switch turns off by itself.
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
pub struct TurnOff {
    /// Seconds since the start of 1970, UTC
    pub at: u64,
    pub reason: TurnOffReason,
}

/// A switch and its current state.
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
pub struct SwitchState {
    #[serde(flatten)]
    pub config: SwitchConfig,
    /// True when the switch is on
    pub on: bool,
    /// When and why the switch turns off by itself. Null if it is off or has no
    /// times.
    pub turns_off: Option<TurnOff>,
    /// End of the pause, in seconds since the start of 1970, UTC. Before it the
    /// switch turns on only by a request that overrides the pause. Null if there
    /// is no pause now.
    pub paused_until: Option<u64>,
}

impl SwitchState {
    /// Reads the state of a switch. `now` and `time` are the same moment on both
    /// clocks.
    pub fn new(
        config: &SwitchConfig,
        switches: &Switches,
        now: Instant,
        time: SystemTime,
    ) -> SwitchState {
        let unix_seconds = |instant: Instant| {
            let since_1970 = time.duration_since(UNIX_EPOCH).unwrap_or_default();
            let time = since_1970 + instant.saturating_duration_since(now);
            // Repeated conversions differ slightly, so round to the nearest second.
            (time + Duration::from_millis(500)).as_secs()
        };
        // A disabled switch is not on the list.
        let switch = switches.find(&config.id);
        SwitchState {
            config: config.clone(),
            on: switch.is_some_and(Switch::is_on),
            turns_off: switch
                .and_then(Switch::turns_off)
                .map(|(at, reason)| TurnOff {
                    at: unix_seconds(at),
                    reason,
                }),
            paused_until: switch.and_then(Switch::paused_until).map(unix_seconds),
        }
    }
}

/// Protection against staying on for too long.
#[derive(Debug, Clone, PartialEq)]
struct Limit {
    max_on: Duration,
    pause: Duration,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum State {
    Off,
    On {
        /// When the switch turned on
        since: Instant,
        /// Last request to turn on
        requested: Instant,
    },
    /// Off after reaching the limit
    Paused {
        since: Instant,
    },
}

/// A switch that controls one output.
#[derive(Debug, Clone, PartialEq)]
struct Switch {
    id: String,
    output: usize,
    request_valid: Option<Duration>,
    limit: Option<Limit>,
    state: State,
}

impl Switch {
    fn new(config: &SwitchConfig) -> Switch {
        let minutes = |minutes| Duration::from_secs(u64::from(minutes) * 60);
        Switch {
            id: config.id.clone(),
            output: config.output,
            request_valid: config.request_valid_minutes.map(minutes),
            limit: config
                .max_on_minutes
                .zip(config.pause_minutes)
                .map(|(max_on, pause)| Limit {
                    max_on: minutes(max_on) + LIMIT_MARGIN,
                    pause: minutes(pause),
                }),
            state: State::Off,
        }
    }

    fn is_on(&self) -> bool {
        matches!(self.state, State::On { .. })
    }

    /// Returns the nearest time when the switch turns off by itself.
    fn turns_off(&self) -> Option<(Instant, TurnOffReason)> {
        let State::On { since, requested } = self.state else {
            return None;
        };
        let limit = self
            .limit
            .as_ref()
            .map(|limit| (since + limit.max_on, TurnOffReason::Limit));
        let expiry = self
            .request_valid
            .map(|valid| (requested + valid, TurnOffReason::RequestExpired));
        limit.into_iter().chain(expiry).min_by_key(|(at, _)| *at)
    }

    /// Returns the end of the pause if the switch is in it.
    fn paused_until(&self) -> Option<Instant> {
        match (self.state, &self.limit) {
            (State::Paused { since }, Some(limit)) => Some(since + limit.pause),
            _ => None,
        }
    }

    fn update(&mut self, now: Instant, outputs: &mut ProcessDataView) {
        match self.state {
            State::Off => {}
            State::On { .. } => {
                if let Some((at, reason)) = self.turns_off()
                    && now >= at
                {
                    outputs.set(self.output, false);
                    self.state = match reason {
                        TurnOffReason::RequestExpired => State::Off,
                        TurnOffReason::Limit => State::Paused { since: now },
                    };
                }
            }
            State::Paused { .. } => {
                // A change of the configuration may have removed the pause.
                if self.paused_until().is_none_or(|until| now >= until) {
                    self.state = State::Off;
                }
            }
        }
    }

    fn set(&mut self, request: SwitchRequest, now: Instant, outputs: &mut ProcessDataView) {
        self.state = match (self.state, request) {
            (
                State::Paused { .. },
                SwitchRequest::Off
                | SwitchRequest::On {
                    override_pause: false,
                },
            ) => return,
            (_, SwitchRequest::Off) => State::Off,
            (State::On { since, .. }, SwitchRequest::On { .. }) => State::On {
                since,
                requested: now,
            },
            (State::Off | State::Paused { .. }, SwitchRequest::On { .. }) => State::On {
                since: now,
                requested: now,
            },
        };
        outputs.set(self.output, self.is_on());
    }
}

/// Control of all enabled switches.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Switches {
    switches: Vec<Switch>,
}

impl Switches {
    /// Creates the switches from a checked configuration, all turned off.
    pub fn new(switches: &[SwitchConfig]) -> Switches {
        let enabled = switches.iter().filter(|switch| switch.enabled);
        Switches {
            switches: enabled.map(Switch::new).collect(),
        }
    }

    fn find(&self, id: &str) -> Option<&Switch> {
        self.switches.iter().find(|switch| switch.id == id)
    }

    /// Returns the end of the pause if the switch is in it.
    pub fn paused_until(&self, id: &str) -> Option<Instant> {
        self.find(id)?.paused_until()
    }

    /// Turns off each switch whose time has come and ends pauses.
    pub fn update(&mut self, now: Instant, outputs: &mut ProcessDataView) {
        for switch in &mut self.switches {
            switch.update(now, outputs);
        }
    }

    /// Turns a switch on or off. A repeated request to turn on starts only the
    /// validity of the request again.
    ///
    /// The identifier of an unknown or disabled switch has no effect, and neither
    /// has a request for a switch in its pause that does not override it.
    pub fn set(
        &mut self,
        id: &str,
        request: SwitchRequest,
        now: Instant,
        outputs: &mut ProcessDataView,
    ) {
        if let Some(switch) = self.switches.iter_mut().find(|switch| switch.id == id) {
            switch.set(request, now, outputs);
        }
    }

    /// Takes the state of the previous switches on the same outputs, so that
    /// a change of the configuration does not start their times again.
    ///
    /// Turns off the other switches. Their outputs may be on without any time to
    /// turn them off, for example after a retained message to a free output.
    pub fn take_over(&mut self, previous: &Switches, outputs: &mut ProcessDataView) {
        for switch in &mut self.switches {
            let mut previous = previous.switches.iter();
            if let Some(previous) = previous.find(|previous| previous.output == switch.output) {
                switch.state = previous.state;
            }
            outputs.set(switch.output, switch.is_on());
        }
    }
}
