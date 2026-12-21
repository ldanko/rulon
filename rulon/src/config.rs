//! Configuration of the application and devices

use std::{
    collections::HashSet,
    fs,
    io::ErrorKind,
    net::{Ipv4Addr, SocketAddr},
    path::{Path, PathBuf},
};

use anyhow::{Context, bail};
use kbus::Rail;
use serde::Deserialize;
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
#[derive(Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct DevicesConfig {
    /// Lights, each with its own output
    pub lights: Vec<LightConfig>,
}

/// Configuration of a light controlled by one output.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LightConfig {
    /// Stable identifier, unique among all devices
    pub id: String,
    /// Name shown to the user
    pub name: String,
    /// Part of the house where the light is
    pub area: Option<String>,
    /// Zero-based output number
    pub output: usize,
    /// Zero-based number of the input with a momentary push button that toggles
    /// the light
    pub input: Option<usize>,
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

        let mut ids = HashSet::new();
        let mut outputs = HashSet::new();
        for LightConfig {
            id, output, input, ..
        } in &devices.lights
        {
            if !ids.insert(id) {
                bail!("device {id:?} is defined twice");
            }
            if *output >= rail.output_bits() {
                bail!("light {id:?} uses output {output}, which does not exist");
            }
            if !outputs.insert(output) {
                bail!("light {id:?} uses output {output}, which belongs to another device");
            }
            if let Some(input) = input
                && *input >= rail.input_bits()
            {
                bail!("light {id:?} uses input {input}, which does not exist");
            }
        }
        Ok(devices)
    }
}
