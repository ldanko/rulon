//! Configuration of the application and devices

use std::{
    fmt::{self, Debug, Formatter},
    fs,
    io::ErrorKind,
    iter,
    net::{Ipv4Addr, SocketAddr},
    path::{Path, PathBuf},
    time::Duration,
};

use anyhow::{Context, anyhow, ensure};
use kbus::Rail;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use thiserror::Error;
use tracing::info;

use crate::file;

#[cfg(test)]
mod tests;

/// Longest time in minutes that a switch may have, 23 hours. The panel shows only
/// the hour when a time ends, which must not look like the current one.
const MAX_SWITCH_MINUTES: u32 = 23 * 60;

/// Application configuration.
#[derive(Debug, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    /// File with the devices. A relative path starts in the working directory.
    pub devices: PathBuf,
    /// File with the state that survives a restart. Rulon writes it.
    pub state: PathBuf,
    /// Web panel, API and MCP server
    pub http: HttpConfig,
    /// Identity of this controller. MQTT requires it.
    pub controller: Option<ControllerConfig>,
    /// Connection to the MQTT broker. Without it MQTT is off.
    pub mqtt: Option<MqttConfig>,
}

impl Default for Config {
    fn default() -> Config {
        Config {
            devices: "devices.toml".into(),
            state: "state.toml".into(),
            http: HttpConfig::default(),
            controller: None,
            mqtt: None,
        }
    }
}

/// Configuration of the web panel, the API and the MCP server.
#[derive(Debug, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct HttpConfig {
    /// Address and port to listen on
    pub listen: SocketAddr,
    /// Host names that clients may use. IP addresses and `localhost` always work.
    pub allowed_hosts: Vec<String>,
}

impl Default for HttpConfig {
    fn default() -> HttpConfig {
        HttpConfig {
            listen: (Ipv4Addr::UNSPECIFIED, 8080).into(),
            allowed_hosts: Vec::new(),
        }
    }
}

/// Identity of the controller.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ControllerConfig {
    /// Name of the controller at the MQTT broker, where it must be unique. Topics
    /// and identifiers in Home Assistant start with it, so a change creates new
    /// devices there. The same characters are allowed as in an identifier of
    /// a device.
    pub id: String,
}

/// Connection to the MQTT broker.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MqttConfig {
    /// Host name or IP address of the broker
    pub host: String,
    /// Port of the broker
    #[serde(default = "default_mqtt_port")]
    pub port: u16,
    /// Login for a broker that requires it
    pub login: Option<Login>,
    /// Beginning of the topics of `kbus_mqtt_bridge`, without the slash at the
    /// end. The bridge used its device name and the MAC address.
    pub legacy_prefix: String,
}

const fn default_mqtt_port() -> u16 {
    1883
}

/// Login to the MQTT broker.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Login {
    /// User name
    pub username: String,
    /// Password
    pub password: Password,
}

/// A password that does not appear in logs.
#[derive(Deserialize)]
pub struct Password(pub String);

impl Debug for Password {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        f.write_str("***")
    }
}

impl MqttConfig {
    fn check(&self) -> Result<(), anyhow::Error> {
        let prefix = &self.legacy_prefix;
        ensure!(
            !prefix.is_empty() && !prefix.ends_with('/') && !prefix.contains(['+', '#']),
            "invalid legacy_prefix {prefix:?}: it must not be empty, end with a slash or contain \
             + or #"
        );
        Ok(())
    }
}

impl Config {
    /// Loads the configuration from a TOML file.
    ///
    /// # Errors
    ///
    /// Returns an error if the file cannot be read or contains invalid values.
    pub fn load(path: &Path) -> Result<Config, anyhow::Error> {
        let contents = fs::read_to_string(path)
            .with_context(|| format!("failed to read {}", path.display()))?;
        Config::parse(&contents).with_context(|| format!("failed to parse {}", path.display()))
    }

    fn parse(contents: &str) -> Result<Config, anyhow::Error> {
        let config: Config = toml::from_str(contents).map_err(|err| {
            // The full error quotes the line, which may contain the password.
            let start = err.span().map_or(0, |span| span.start);
            let line_ends = contents.bytes().take(start).filter(|byte| *byte == b'\n');
            anyhow!("line {}: {}", line_ends.count() + 1, err.message())
        })?;
        if let Some(ControllerConfig { id }) = &config.controller {
            ensure!(
                is_valid_id(id),
                "invalid controller id {id:?}: it may have only a-z, 0-9 and single underscores \
                 between them"
            );
        }
        if let Some(mqtt) = &config.mqtt {
            ensure!(
                config.controller.is_some(),
                "mqtt requires id in [controller]"
            );
            mqtt.check()?;
        }
        Ok(config)
    }
}

/// Configuration of all devices.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct DevicesConfig {
    /// Lights, each with its own output
    pub lights: Vec<LightConfig>,
    /// Switches, each with its own output
    pub switches: Vec<SwitchConfig>,
    /// Covers, each with its own two outputs
    pub covers: Vec<CoverConfig>,
}

/// Numbers of the outputs of a device.
#[derive(Debug, Clone, Copy)]
pub enum Outputs {
    /// The device has one output.
    Single(usize),
    /// The device has an output for each direction of its drive.
    Dual {
        /// Output that opens
        open: usize,
        /// Output that closes
        close: usize,
    },
}

impl Outputs {
    /// Returns each output with the field that sets it.
    fn fields(self) -> impl Iterator<Item = (Field, usize)> {
        let (first, second) = match self {
            Outputs::Single(output) => ((Field::Output, output), None),
            Outputs::Dual { open, close } => {
                ((Field::OutputOpen, open), Some((Field::OutputClose, close)))
            }
        };
        iter::once(first).chain(second)
    }

    /// Returns the numbers of all outputs.
    pub fn numbers(self) -> impl Iterator<Item = usize> {
        self.fields().map(|(_, number)| number)
    }
}

/// Settings that devices of every class have.
#[derive(Debug, Clone, Copy)]
pub struct DeviceSettings<'a> {
    /// Name of the class
    pub class: &'static str,
    /// Identifier, unique in the class
    pub id: &'a str,
    pub name: &'a str,
    pub area: Option<&'a str>,
    pub enabled: bool,
    pub outputs: Outputs,
    pub power_watts: Option<f64>,
    pub power_multiplier: Option<f64>,
    pub note: Option<&'a str>,
}

/// Configuration of a device in one of the classes.
pub trait DeviceConfig: Sized + Send + 'static {
    /// Name of the class
    const CLASS: &'static str;

    /// Returns the settings that devices of every class have.
    fn settings(&self) -> DeviceSettings<'_>;

    /// Returns all devices of this class.
    fn list(devices: &DevicesConfig) -> &[Self];

    /// Returns all devices of this class to change them.
    fn list_mut(devices: &mut DevicesConfig) -> &mut Vec<Self>;

    /// Checks the settings that only this class has.
    fn check_own(&self, input_bits: usize) -> Result<(), Problem>;

    /// Checks the device against the channels of the rail and other devices.
    ///
    /// # Errors
    ///
    /// Returns the first setting that breaks a rule.
    fn check(
        &self,
        others: &DevicesConfig,
        input_bits: usize,
        output_bits: usize,
    ) -> Result<(), InvalidSetting> {
        let settings = self.settings();
        settings
            .check_identity(others)
            .and_then(|()| settings.check_outputs(others, output_bits))
            .and_then(|()| self.check_own(input_bits))
            .and_then(|()| settings.check_description())
            .map_err(|(field, code, problem)| InvalidSetting {
                field,
                code,
                message: format!("{} {:?}: {problem}", Self::CLASS, settings.id),
            })
    }
}

/// Configuration of a light controlled by one output.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct LightConfig {
    /// Stable identifier, unique among lights. Lowercase letters `a-z`,
    /// digits and single underscores between them.
    pub id: String,
    /// Name shown to the user
    pub name: String,
    /// Part of the house where the light is
    pub area: Option<String>,
    /// False to keep the light off and ignore its button and all requests. It
    /// still owns its channels.
    pub enabled: bool,
    /// Zero-based output number. An output belongs to one device.
    pub output: usize,
    /// Zero-based number of the input with a momentary push button that toggles
    /// the light. Several devices may share an input.
    pub input: Option<usize>,
    /// Longest outage in minutes after which the light returns to its previous
    /// state, for example after a restart or a power cut. After a longer one it
    /// stays off. Without a value it always returns, with 0 never. After a power
    /// cut the outage may seem up to 10 minutes longer than it was.
    pub max_outage_minutes: Option<u32>,
    /// Power in watts that the light takes when it is on, or a part of it, see
    /// `power_multiplier`. With it Home Assistant shows the power of the light.
    pub power_watts: Option<f64>,
    /// Multiplier of `power_watts`, for example the number of equal bulbs or the
    /// length of an LED strip. Without a value it is 1.
    pub power_multiplier: Option<f64>,
    /// Note of the user, such as the type of the bulbs. It may have many lines.
    pub note: Option<String>,
}

/// Configuration of a switch that controls one output, for example heating.
///
/// Without the optional times it only turns on and off on request. Each time is
/// from 1 minute to 23 hours.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SwitchConfig {
    /// Stable identifier, unique among switches. Lowercase letters `a-z`,
    /// digits and single underscores between them.
    pub id: String,
    /// Name shown to the user
    pub name: String,
    /// Part of the house where the switched device is
    pub area: Option<String>,
    /// False to keep the switch off and ignore all requests. It still owns its
    /// output.
    pub enabled: bool,
    /// Zero-based output number. An output belongs to one device.
    pub output: usize,
    /// How many minutes a request to turn on is valid. Each new one starts this
    /// time again, and without a new one the switch turns off. Use it when
    /// whatever controls the switch regularly repeats its requests.
    #[schemars(range(min = 1, max = MAX_SWITCH_MINUTES))]
    pub request_valid_minutes: Option<u32>,
    /// Longest time in minutes that the switch may stay on. New requests do not
    /// extend it. Use it for a device that must not work for too long without
    /// a break. Requires `pause_minutes`.
    #[schemars(range(min = 1, max = MAX_SWITCH_MINUTES))]
    pub max_on_minutes: Option<u32>,
    /// How many minutes the switch stays off after it has reached
    /// `max_on_minutes`. It rejects requests to turn on during that time, unless
    /// they override the pause, and needs a new one later. Requires
    /// `max_on_minutes`.
    #[schemars(range(min = 1, max = MAX_SWITCH_MINUTES))]
    pub pause_minutes: Option<u32>,
    /// Power in watts that the switched device takes, or a part of it, see
    /// `power_multiplier`. With it Home Assistant shows the power of the switch.
    pub power_watts: Option<f64>,
    /// Multiplier of `power_watts`, for example the number of equal devices.
    /// Without a value it is 1.
    pub power_multiplier: Option<f64>,
    /// Note of the user, such as what it supplies. It may have many lines.
    pub note: Option<String>,
}

/// Configuration of a cover, such as a blind, a curtain or a shutter, with
/// a drive that has a separate output for each direction.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CoverConfig {
    /// Stable identifier, unique among covers. Lowercase letters `a-z`, digits
    /// and single underscores between them.
    pub id: String,
    /// Name shown to the user
    pub name: String,
    /// Part of the house where the cover is
    pub area: Option<String>,
    /// False to keep the cover stopped and ignore its buttons and all requests.
    /// It still owns its channels.
    pub enabled: bool,
    /// Zero-based number of the output that opens the cover. For a blind or
    /// a shutter this is up. An output belongs to one device.
    pub output_open: usize,
    /// Zero-based number of the output that closes the cover, different from
    /// `output_open`
    pub output_close: usize,
    /// Time in seconds of the whole way from closed to open, with the turn of
    /// the slats. More than 0.
    #[schemars(range(min = 0))]
    pub travel_open_seconds: f64,
    /// Time in seconds of the whole way from open to closed, with the turn of
    /// the slats. More than 0.
    #[schemars(range(min = 0))]
    pub travel_close_seconds: f64,
    /// How many seconds longer than the whole way the output stays on, so that
    /// the cover reaches the end position. With 0 it turns off right after the
    /// time of the whole way.
    #[schemars(range(min = 0))]
    pub travel_margin_seconds: f64,
    /// Time in seconds in which the slats turn at the beginning of opening. More
    /// than 0 and less than `travel_open_seconds`. Leave it out for a cover
    /// without slats. Requires `tilt_close_seconds`.
    #[schemars(range(min = 0))]
    pub tilt_open_seconds: Option<f64>,
    /// Time in seconds in which the slats turn at the beginning of closing. More
    /// than 0 and less than `travel_close_seconds`. Requires
    /// `tilt_open_seconds`.
    #[schemars(range(min = 0))]
    pub tilt_close_seconds: Option<f64>,
    /// Zero-based number of the input with a momentary push button that opens the
    /// cover. A press while the cover moves stops it. Several devices may share
    /// an input. Requires `input_close` and `hold_ms`.
    pub input_open: Option<usize>,
    /// Zero-based number of the input with a momentary push button that closes
    /// the cover, different from `input_open`. A press while the cover moves
    /// stops it. Requires `input_open` and `hold_ms`.
    pub input_close: Option<usize>,
    /// How many milliseconds a button must be held to move the cover only until
    /// the release. After a shorter press the cover moves the whole way. With 0
    /// every release stops it. Requires `input_open` and `input_close`.
    pub hold_ms: Option<u32>,
    /// Pause in milliseconds with both outputs off before the cover changes its
    /// direction. More than 0.
    #[schemars(range(min = 1))]
    pub direction_pause_ms: u32,
    /// Note of the user, such as the type of the drive. It may have many lines.
    pub note: Option<String>,
}

/// A setting that breaks a rule.
#[derive(Debug, PartialEq, Error, Serialize)]
#[error("{message}")]
pub struct InvalidSetting {
    /// Field with the setting
    pub field: Field,
    /// Kind of the problem
    pub code: Code,
    /// Description of the problem
    pub message: String,
}

/// Field of a device.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Field {
    /// Identifier
    Id,
    /// Name shown to the user
    Name,
    /// Part of the house
    Area,
    /// Output number
    Output,
    /// Number of the output that opens
    OutputOpen,
    /// Number of the output that closes
    OutputClose,
    /// Input number
    Input,
    /// Number of the input with the button that opens
    InputOpen,
    /// Number of the input with the button that closes
    InputClose,
    /// Shortest time of holding a button
    HoldMs,
    /// Time after which a request to turn on expires
    RequestValidMinutes,
    /// Longest time that a switch may stay on
    MaxOnMinutes,
    /// Pause after the longest time
    PauseMinutes,
    /// Time of the whole way when opening
    TravelOpenSeconds,
    /// Time of the whole way when closing
    TravelCloseSeconds,
    /// Additional time after the whole way
    TravelMarginSeconds,
    /// Time of the turn of the slats when opening
    TiltOpenSeconds,
    /// Time of the turn of the slats when closing
    TiltCloseSeconds,
    /// Pause before a change of the direction
    DirectionPauseMs,
    /// Power in watts
    PowerWatts,
    /// Multiplier of the power
    PowerMultiplier,
    /// Note of the user
    Note,
}

/// Kind of a problem with a setting.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Code {
    /// The value has a wrong format.
    Invalid,
    /// The rail has no such channel.
    Missing,
    /// Another device uses the value.
    Taken,
}

/// Setting that breaks a rule, the kind of the problem and its description
type Problem = (Field, Code, String);

/// Checks an identifier.
///
/// Home Assistant has the same rules for entity identifiers.
fn is_valid_id(id: &str) -> bool {
    id.split('_').all(|part| {
        !part.is_empty()
            && part
                .bytes()
                .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit())
    })
}

/// Checks that the rail has the input.
fn check_input(field: Field, input: usize, input_bits: usize) -> Result<(), Problem> {
    if input >= input_bits {
        let problem = format!("input {input} does not exist");
        return Err((field, Code::Missing, problem));
    }
    Ok(())
}

impl DeviceSettings<'_> {
    /// Returns the power in watts of the whole device when it is on.
    pub fn total_power(&self) -> Option<f64> {
        let total = self.power_watts? * self.power_multiplier.unwrap_or(1.0);
        // Hides errors of binary fractions, such as 14.399999999999999.
        Some((total * 100.0).round() / 100.0)
    }

    fn check_identity(&self, others: &DevicesConfig) -> Result<(), Problem> {
        let invalid = |field, problem: &str| Err((field, Code::Invalid, problem.to_owned()));
        let DeviceSettings { class, id, .. } = *self;

        if !is_valid_id(id) {
            return invalid(
                Field::Id,
                "id may have only a-z, 0-9 and single underscores between them",
            );
        }
        if others
            .devices()
            .any(|other| (other.class, other.id) == (class, id))
        {
            let problem = format!("id belongs to another {class}");
            return Err((Field::Id, Code::Taken, problem));
        }
        if self.name.trim().is_empty() {
            return invalid(Field::Name, "name is empty");
        }
        if self.area.is_some_and(|area| area.trim().is_empty()) {
            return invalid(Field::Area, "area is empty");
        }
        Ok(())
    }

    fn check_outputs(&self, others: &DevicesConfig, output_bits: usize) -> Result<(), Problem> {
        for (field, output) in self.outputs.fields() {
            if output >= output_bits {
                let problem = format!("output {output} does not exist");
                return Err((field, Code::Missing, problem));
            }
            if let Some(owner) = others.output_owner(output) {
                let problem = format!("output {output} belongs to {} {:?}", owner.class, owner.id);
                return Err((field, Code::Taken, problem));
            }
        }
        Ok(())
    }

    fn check_description(&self) -> Result<(), Problem> {
        let invalid = |field, problem: &str| Err((field, Code::Invalid, problem.to_owned()));
        // TOML has also infinity and NaN.
        let is_positive = |number: f64| number.is_finite() && number > 0.0;

        if !self.power_watts.is_none_or(is_positive) {
            return invalid(Field::PowerWatts, "power is not a positive number");
        }
        if !self.power_multiplier.is_none_or(is_positive) {
            return invalid(
                Field::PowerMultiplier,
                "multiplier of the power is not a positive number",
            );
        }
        if self.power_multiplier.is_some() && self.power_watts.is_none() {
            return invalid(
                Field::PowerWatts,
                "multiplier of the power requires the power",
            );
        }
        if self.note.is_some_and(|note| note.trim().is_empty()) {
            return invalid(Field::Note, "note is empty");
        }
        Ok(())
    }
}

impl DeviceConfig for LightConfig {
    const CLASS: &'static str = "light";

    fn settings(&self) -> DeviceSettings<'_> {
        DeviceSettings {
            class: Self::CLASS,
            id: &self.id,
            name: &self.name,
            area: self.area.as_deref(),
            enabled: self.enabled,
            outputs: Outputs::Single(self.output),
            power_watts: self.power_watts,
            power_multiplier: self.power_multiplier,
            note: self.note.as_deref(),
        }
    }

    fn list(devices: &DevicesConfig) -> &[LightConfig] {
        &devices.lights
    }

    fn list_mut(devices: &mut DevicesConfig) -> &mut Vec<LightConfig> {
        &mut devices.lights
    }

    fn check_own(&self, input_bits: usize) -> Result<(), Problem> {
        self.input
            .map_or(Ok(()), |input| check_input(Field::Input, input, input_bits))
    }
}

impl DeviceConfig for SwitchConfig {
    const CLASS: &'static str = "switch";

    fn settings(&self) -> DeviceSettings<'_> {
        DeviceSettings {
            class: Self::CLASS,
            id: &self.id,
            name: &self.name,
            area: self.area.as_deref(),
            enabled: self.enabled,
            outputs: Outputs::Single(self.output),
            power_watts: self.power_watts,
            power_multiplier: self.power_multiplier,
            note: self.note.as_deref(),
        }
    }

    fn list(devices: &DevicesConfig) -> &[SwitchConfig] {
        &devices.switches
    }

    fn list_mut(devices: &mut DevicesConfig) -> &mut Vec<SwitchConfig> {
        &mut devices.switches
    }

    fn check_own(&self, _: usize) -> Result<(), Problem> {
        let invalid = |field, problem: &str| Err((field, Code::Invalid, problem.to_owned()));
        let is_valid = |minutes| (1..=MAX_SWITCH_MINUTES).contains(&minutes);
        for (field, name, minutes) in [
            (
                Field::RequestValidMinutes,
                "request_valid_minutes",
                self.request_valid_minutes,
            ),
            (Field::MaxOnMinutes, "max_on_minutes", self.max_on_minutes),
            (Field::PauseMinutes, "pause_minutes", self.pause_minutes),
        ] {
            if !minutes.is_none_or(is_valid) {
                let problem = format!("{name} is not from 1 to {MAX_SWITCH_MINUTES}");
                return invalid(field, &problem);
            }
        }
        match (self.max_on_minutes, self.pause_minutes) {
            (Some(_), None) => invalid(Field::PauseMinutes, "longest time on requires a pause"),
            (None, Some(_)) => invalid(Field::MaxOnMinutes, "pause requires the longest time on"),
            _ => Ok(()),
        }
    }
}

impl DeviceConfig for CoverConfig {
    const CLASS: &'static str = "cover";

    fn settings(&self) -> DeviceSettings<'_> {
        DeviceSettings {
            class: Self::CLASS,
            id: &self.id,
            name: &self.name,
            area: self.area.as_deref(),
            enabled: self.enabled,
            outputs: Outputs::Dual {
                open: self.output_open,
                close: self.output_close,
            },
            power_watts: None,
            power_multiplier: None,
            note: self.note.as_deref(),
        }
    }

    fn list(devices: &DevicesConfig) -> &[CoverConfig] {
        &devices.covers
    }

    fn list_mut(devices: &mut DevicesConfig) -> &mut Vec<CoverConfig> {
        &mut devices.covers
    }

    fn check_own(&self, input_bits: usize) -> Result<(), Problem> {
        self.check_buttons(input_bits)?;
        // TOML has also infinity and NaN, which are not a duration.
        let is_duration = |seconds| Duration::try_from_secs_f64(seconds).is_ok();
        let is_travel = |seconds| seconds > 0.0 && is_duration(seconds);
        let is_tilt = |tilt: Option<f64>, travel| {
            tilt.is_none_or(|seconds| seconds > 0.0 && seconds < travel)
        };

        let (field, problem) = if self.output_open == self.output_close {
            (
                Field::OutputClose,
                "output_close is the same as output_open",
            )
        } else if !is_travel(self.travel_open_seconds) {
            (
                Field::TravelOpenSeconds,
                "travel_open_seconds is not a time longer than 0",
            )
        } else if !is_travel(self.travel_close_seconds) {
            (
                Field::TravelCloseSeconds,
                "travel_close_seconds is not a time longer than 0",
            )
        } else if !is_duration(self.travel_margin_seconds) {
            (
                Field::TravelMarginSeconds,
                "travel_margin_seconds is not a time",
            )
        } else if self.tilt_open_seconds.is_none() && self.tilt_close_seconds.is_some() {
            (
                Field::TiltOpenSeconds,
                "tilt_close_seconds requires tilt_open_seconds",
            )
        } else if self.tilt_close_seconds.is_none() && self.tilt_open_seconds.is_some() {
            (
                Field::TiltCloseSeconds,
                "tilt_open_seconds requires tilt_close_seconds",
            )
        } else if !is_tilt(self.tilt_open_seconds, self.travel_open_seconds) {
            (
                Field::TiltOpenSeconds,
                "tilt_open_seconds is not more than 0 and less than travel_open_seconds",
            )
        } else if !is_tilt(self.tilt_close_seconds, self.travel_close_seconds) {
            (
                Field::TiltCloseSeconds,
                "tilt_close_seconds is not more than 0 and less than travel_close_seconds",
            )
        } else if self.direction_pause_ms == 0 {
            (Field::DirectionPauseMs, "direction_pause_ms is 0")
        } else {
            return Ok(());
        };
        Err((field, Code::Invalid, problem.to_owned()))
    }
}

impl CoverConfig {
    /// Checks the settings of the buttons.
    fn check_buttons(&self, input_bits: usize) -> Result<(), Problem> {
        let field = match (self.input_open, self.input_close, self.hold_ms) {
            (None, None, None) => return Ok(()),
            (Some(open), Some(close), Some(_)) => {
                check_input(Field::InputOpen, open, input_bits)?;
                check_input(Field::InputClose, close, input_bits)?;
                if open == close {
                    let problem = "input_close is the same as input_open".to_owned();
                    return Err((Field::InputClose, Code::Invalid, problem));
                }
                return Ok(());
            }
            (None, ..) => Field::InputOpen,
            (_, None, _) => Field::InputClose,
            (.., None) => Field::HoldMs,
        };
        let problem = "input_open, input_close and hold_ms require each other".to_owned();
        Err((field, Code::Invalid, problem))
    }
}

impl DevicesConfig {
    /// Checks whether a device uses the input, even if the device is disabled.
    pub fn uses_input(&self, number: usize) -> bool {
        let lights = self.lights.iter().map(|light| light.input);
        let covers = self.covers.iter();
        lights
            .chain(covers.flat_map(|cover| [cover.input_open, cover.input_close]))
            .any(|input| input == Some(number))
    }

    /// Checks whether a device uses the output, even if the device is disabled.
    pub fn uses_output(&self, number: usize) -> bool {
        self.output_owner(number).is_some()
    }

    /// Returns the device that uses the output.
    fn output_owner(&self, number: usize) -> Option<DeviceSettings<'_>> {
        self.devices()
            .find(|device| device.outputs.numbers().any(|output| output == number))
    }

    /// Returns the common settings of the devices of all classes.
    pub fn devices(&self) -> impl Iterator<Item = DeviceSettings<'_>> {
        let lights = self.lights.iter().map(DeviceConfig::settings);
        let switches = self.switches.iter().map(DeviceConfig::settings);
        let covers = self.covers.iter().map(DeviceConfig::settings);
        lights.chain(switches).chain(covers)
    }

    /// Loads the devices from a TOML file and checks them against the rail.
    ///
    /// A missing file means that there are no devices.
    ///
    /// # Errors
    ///
    /// Returns an error if the file cannot be read or contains invalid values.
    pub fn load(path: &Path, rail: &Rail) -> Result<DevicesConfig, anyhow::Error> {
        let contents = match fs::read_to_string(path) {
            Ok(contents) => contents,
            Err(err) if err.kind() == ErrorKind::NotFound => {
                info!(path = %path.display(), "No device file");
                return Ok(DevicesConfig::default());
            }
            Err(err) => {
                return Err(err).with_context(|| format!("failed to read {}", path.display()));
            }
        };
        let devices = DevicesConfig::parse(&contents, rail)
            .with_context(|| format!("invalid devices in {}", path.display()))?;
        info!(
            path = %path.display(),
            lights = devices.lights.len(),
            switches = devices.switches.len(),
            covers = devices.covers.len(),
            "Devices loaded"
        );
        Ok(devices)
    }

    /// Reads the devices from TOML and checks them against the rail.
    ///
    /// # Errors
    ///
    /// Returns [`InvalidSetting`] if a setting breaks a rule, or another error
    /// if the text is not a valid device file.
    pub fn parse(contents: &str, rail: &Rail) -> Result<DevicesConfig, anyhow::Error> {
        let DevicesConfig {
            lights,
            switches,
            covers,
        } = toml::from_str(contents)?;
        let mut checked = DevicesConfig::default();
        checked.add_checked(lights, rail)?;
        checked.add_checked(switches, rail)?;
        checked.add_checked(covers, rail)?;
        Ok(checked)
    }

    /// Checks each device against the previous ones and adds it.
    fn add_checked<D: DeviceConfig>(
        &mut self,
        devices: Vec<D>,
        rail: &Rail,
    ) -> Result<(), InvalidSetting> {
        for device in devices {
            device.check(self, rail.input_bits(), rail.output_bits())?;
            D::list_mut(self).push(device);
        }
        Ok(())
    }

    /// Returns the contents of the device file.
    pub fn to_toml_string(&self) -> String {
        let devices = toml::to_string(self).expect("devices have only values that TOML supports");
        format!("# Generated by rulon. Do not edit.\n\n{devices}")
    }

    /// Replaces the file with these devices.
    ///
    /// A failure or a power cut leaves either the previous or the new file. The
    /// new file is on the disk when this function returns.
    ///
    /// # Errors
    ///
    /// Returns an error if the file cannot be written or replaced.
    pub fn save(&self, path: &Path) -> Result<(), anyhow::Error> {
        file::replace(path, &self.to_toml_string())
            .with_context(|| format!("failed to write {}", path.display()))
    }
}
