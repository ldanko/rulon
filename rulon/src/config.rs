//! Configuration of the application and devices

use std::{
    fs::{self, File},
    io::{ErrorKind, Write},
    net::{Ipv4Addr, SocketAddr},
    path::{Path, PathBuf},
};

use anyhow::Context;
use kbus::Rail;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use thiserror::Error;
use tracing::info;

#[cfg(test)]
mod tests;

/// Application configuration.
#[derive(Debug, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    /// File with the devices. A relative path starts in the working directory.
    pub devices: PathBuf,
    /// Web panel, API and MCP server
    pub http: HttpConfig,
}

impl Default for Config {
    fn default() -> Config {
        Config {
            devices: "devices.toml".into(),
            http: HttpConfig::default(),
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

impl Config {
    /// Loads the configuration from a TOML file.
    ///
    /// # Errors
    ///
    /// Returns an error if the file cannot be read or contains invalid values.
    pub fn load(path: &Path) -> Result<Config, anyhow::Error> {
        let contents = fs::read_to_string(path)
            .with_context(|| format!("failed to read {}", path.display()))?;
        toml::from_str(&contents).with_context(|| format!("failed to parse {}", path.display()))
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
    /// Stable identifier, unique among all devices. Lowercase letters `a-z`,
    /// digits and single underscores between them.
    pub id: String,
    /// Name shown to the user
    pub name: String,
    /// Part of the house where the light is
    pub area: Option<String>,
    /// Zero-based output number. An output belongs to one device.
    pub output: usize,
    /// Zero-based number of the input with a momentary push button that toggles
    /// the light. Several devices may share an input.
    pub input: Option<usize>,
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
/// Home Assistant has the same rules for entity identifiers. A hyphen is free
/// to separate the identifier from other parts of a name.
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
            output,
            input,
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
                "id belongs to another device".to_owned(),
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
        Ok(())
    }
}

impl DevicesConfig {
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

    fn parse(contents: &str, rail: &Rail) -> Result<DevicesConfig, anyhow::Error> {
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

    /// Replaces the file with these devices.
    ///
    /// A failure or a power cut leaves either the previous or the new file. The
    /// new file is on the disk when this function returns.
    ///
    /// # Errors
    ///
    /// Returns an error if the file cannot be written or replaced.
    pub fn save(&self, path: &Path) -> Result<(), anyhow::Error> {
        let contents = format!(
            "# Written by rulon. Stop it before editing this file.\n\n{}",
            toml::to_string(self).context("failed to serialize devices")?
        );
        let temporary = path.with_added_extension("tmp");
        let directory = match path.parent() {
            Some(parent) if !parent.as_os_str().is_empty() => parent,
            _ => Path::new("."),
        };
        let write = || {
            let mut file = File::create(&temporary)?;
            file.write_all(contents.as_bytes())?;
            // The data must be on the disk before the new name.
            file.sync_all()?;
            fs::rename(&temporary, path)?;
            // The new name is a change of the directory.
            File::open(directory)?.sync_all()
        };
        write().with_context(|| format!("failed to write {}", path.display()))
    }
}
