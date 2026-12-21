//! Application configuration

use std::{
    fs,
    net::{Ipv4Addr, SocketAddr},
    path::Path,
};

use anyhow::Context;
use serde::Deserialize;

/// Application configuration.
#[derive(Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    /// Web panel, API and MCP server
    pub http: HttpConfig,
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
