//! Configuration of the application and devices

use std::{
    fmt::{self, Debug, Formatter},
    fs,
    io::ErrorKind,
    net::{Ipv4Addr, SocketAddr},
    path::{Path, PathBuf},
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
    /// Input number
    Input,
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

impl LightConfig {
    /// Checks the light against the channels of the rail and other lights.
    ///
    /// # Errors
    ///
    /// Returns the first setting that breaks a rule.
    pub fn check(
        &self,
        others: &[LightConfig],
        input_bits: usize,
        output_bits: usize,
    ) -> Result<(), InvalidSetting> {
        let LightConfig {
            id,
            name,
            area,
            enabled: _,
            output,
            input,
            max_outage_minutes: _,
            power_watts,
            power_multiplier,
            note,
        } = self;
        let invalid = |field, code, problem: String| {
            Err(InvalidSetting {
                field,
                code,
                message: format!("light {id:?}: {problem}"),
            })
        };

        if !is_valid_id(id) {
            return invalid(
                Field::Id,
                Code::Invalid,
                "id may have only a-z, 0-9 and single underscores between them".to_owned(),
            );
        }
        if others.iter().any(|other| other.id == *id) {
            return invalid(
                Field::Id,
                Code::Taken,
                "id belongs to another light".to_owned(),
            );
        }
        if name.trim().is_empty() {
            return invalid(Field::Name, Code::Invalid, "name is empty".to_owned());
        }
        if area.as_ref().is_some_and(|area| area.trim().is_empty()) {
            return invalid(Field::Area, Code::Invalid, "area is empty".to_owned());
        }
        if *output >= output_bits {
            return invalid(
                Field::Output,
                Code::Missing,
                format!("output {output} does not exist"),
            );
        }
        if let Some(owner) = others.iter().find(|other| other.output == *output) {
            return invalid(
                Field::Output,
                Code::Taken,
                format!("output {output} belongs to {:?}", owner.id),
            );
        }
        if let Some(input) = input
            && *input >= input_bits
        {
            return invalid(
                Field::Input,
                Code::Missing,
                format!("input {input} does not exist"),
            );
        }
        // TOML has also infinity and NaN.
        let is_positive = |number: f64| number.is_finite() && number > 0.0;
        if !power_watts.is_none_or(is_positive) {
            return invalid(
                Field::PowerWatts,
                Code::Invalid,
                "power is not a positive number".to_owned(),
            );
        }
        if !power_multiplier.is_none_or(is_positive) {
            return invalid(
                Field::PowerMultiplier,
                Code::Invalid,
                "multiplier of the power is not a positive number".to_owned(),
            );
        }
        if power_multiplier.is_some() && power_watts.is_none() {
            return invalid(
                Field::PowerWatts,
                Code::Invalid,
                "multiplier of the power requires the power".to_owned(),
            );
        }
        if note.as_ref().is_some_and(|note| note.trim().is_empty()) {
            return invalid(Field::Note, Code::Invalid, "note is empty".to_owned());
        }
        Ok(())
    }

    /// Returns the power in watts of the whole light when it is on.
    pub fn total_power(&self) -> Option<f64> {
        let total = self.power_watts? * self.power_multiplier.unwrap_or(1.0);
        // Hides errors of binary fractions, such as 14.399999999999999.
        Some((total * 100.0).round() / 100.0)
    }
}

impl DevicesConfig {
    /// Checks whether a device uses the input, even if the device is disabled.
    pub fn uses_input(&self, number: usize) -> bool {
        self.lights.iter().any(|light| light.input == Some(number))
    }

    /// Checks whether a device uses the output, even if the device is disabled.
    pub fn uses_output(&self, number: usize) -> bool {
        self.lights.iter().any(|light| light.output == number)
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
        let devices: DevicesConfig = toml::from_str(contents)?;
        for (index, light) in devices.lights.iter().enumerate() {
            light.check(
                &devices.lights[..index],
                rail.input_bits(),
                rail.output_bits(),
            )?;
        }
        Ok(devices)
    }

    /// Returns the contents of the device file.
    pub fn to_toml_string(&self) -> String {
        let devices = toml::to_string(self).expect("devices have only values that TOML supports");
        format!("# Written by rulon. Stop it before editing this file.\n\n{devices}")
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
