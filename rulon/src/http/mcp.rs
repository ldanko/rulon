//! MCP server
//!
//! `rmcp` and `schemars` turn the doc comments of the tools and of their
//! arguments into the descriptions sent to MCP clients. Write them for the
//! model that chooses and calls the tools.

use std::sync::Arc;

use rmcp::{
    ServerHandler,
    handler::server::wrapper::{self, Parameters},
    model::{ContentBlock, IntoContents},
    tool, tool_handler, tool_router,
    transport::streamable_http_server::{
        StreamableHttpServerConfig, StreamableHttpService, session::local::LocalSessionManager,
    },
};
use schemars::JsonSchema;
use serde::Deserialize;

use crate::{
    app::{App, AppError},
    config::{CoverConfig, LightConfig, SwitchConfig},
    http::{Bit, CoverChange, Covers, Image, IoModules, Lights, SwitchChange, Switches},
};

/// Arguments of the MCP tools that read one input or output.
#[derive(Debug, Deserialize, JsonSchema)]
struct Channel {
    /// Zero-based channel number
    number: usize,
}

/// Arguments of the MCP tool `set_io_input`.
#[derive(Debug, Deserialize, JsonSchema)]
struct SetInput {
    /// Zero-based input number
    number: usize,
    /// 1 to turn the input on, 0 to turn it off
    value: Bit,
}

/// Arguments of the MCP tool `set_light`.
#[derive(Debug, Deserialize, JsonSchema)]
struct SetLight {
    /// Identifier of the light
    id: String,
    /// True to turn the light on
    on: bool,
}

/// Arguments of the MCP tool `update_light`.
#[derive(Debug, Deserialize, JsonSchema)]
struct UpdateLight {
    /// Current identifier of the light
    id: String,
    /// Complete new configuration. Another `id` here changes the identifier.
    light: LightConfig,
}

/// Arguments of the MCP tool `delete_light`.
#[derive(Debug, Deserialize, JsonSchema)]
struct DeleteLight {
    /// Identifier of the light
    id: String,
}

/// Arguments of the MCP tool `set_switch`.
#[derive(Debug, Deserialize, JsonSchema)]
struct SetSwitch {
    /// Identifier of the switch
    id: String,
    #[serde(flatten)]
    change: SwitchChange,
}

/// Arguments of the MCP tool `update_switch`.
#[derive(Debug, Deserialize, JsonSchema)]
struct UpdateSwitch {
    /// Current identifier of the switch
    id: String,
    /// Complete new configuration. Another `id` here changes the identifier.
    switch: SwitchConfig,
}

/// Arguments of the MCP tool `delete_switch`.
#[derive(Debug, Deserialize, JsonSchema)]
struct DeleteSwitch {
    /// Identifier of the switch
    id: String,
}

/// Arguments of the MCP tool `control_cover`.
#[derive(Debug, Deserialize, JsonSchema)]
struct ControlCover {
    /// Identifier of the cover
    id: String,
    #[serde(flatten)]
    change: CoverChange,
}

/// Arguments of the MCP tool `update_cover`.
#[derive(Debug, Deserialize, JsonSchema)]
struct UpdateCover {
    /// Current identifier of the cover
    id: String,
    /// Complete new configuration. Another `id` here changes the identifier.
    cover: CoverConfig,
}

/// Arguments of the MCP tool `delete_cover`.
#[derive(Debug, Deserialize, JsonSchema)]
struct DeleteCover {
    /// Identifier of the cover
    id: String,
}

/// Arguments of the MCP tool `replace_device_file`.
#[derive(Debug, Deserialize, JsonSchema)]
struct ReplaceDeviceFile {
    /// Complete contents of the new file, in TOML
    contents: String,
}

impl IntoContents for AppError {
    fn into_contents(self) -> Vec<ContentBlock> {
        let content = match &self {
            AppError::InvalidSetting(invalid) => ContentBlock::json(invalid).ok(),
            _ => None,
        };
        vec![content.unwrap_or_else(|| ContentBlock::text(self.to_string()))]
    }
}

/// Tools for MCP clients.
#[derive(Clone)]
pub struct McpServer {
    app: App,
}

#[tool_router]
impl McpServer {
    /// List all lights with their configuration and current state.
    #[tool(annotations(read_only_hint = true))]
    async fn list_lights(&self) -> wrapper::Json<Lights> {
        wrapper::Json(Lights::new(&self.app))
    }

    /// Turn a light on or off. Fails for a light with `enabled` set to false.
    #[tool(annotations(read_only_hint = false, idempotent_hint = true))]
    async fn set_light(
        &self,
        Parameters(SetLight { id, on }): Parameters<SetLight>,
    ) -> Result<(), AppError> {
        self.app.set_light(&id, on)
    }

    /// Add a light and start to control it at once. Use list_lights,
    /// list_switches and list_covers to see which outputs are taken. An error
    /// names the invalid field.
    #[tool(annotations(read_only_hint = false, destructive_hint = false))]
    async fn add_light(&self, Parameters(light): Parameters<LightConfig>) -> Result<(), AppError> {
        self.app.add_device(light).await
    }

    /// Replace the configuration of a light. Start from the values returned by
    /// list_lights without `on` and change only what is needed. Moving the light
    /// to another output turns the previous output off. Set `enabled` to false to
    /// turn the light off and block its control without deleting it.
    #[tool(annotations(read_only_hint = false))]
    async fn update_light(
        &self,
        Parameters(UpdateLight { id, light }): Parameters<UpdateLight>,
    ) -> Result<(), AppError> {
        self.app.update_device(id, light).await
    }

    /// Delete a light from the configuration and turn its output off.
    #[tool(annotations(read_only_hint = false, destructive_hint = true))]
    async fn delete_light(
        &self,
        Parameters(DeleteLight { id }): Parameters<DeleteLight>,
    ) -> Result<(), AppError> {
        self.app.delete_device::<LightConfig>(id).await
    }

    /// List all switches, such as heating circuits, with their configuration and
    /// current state. The state tells when and why a switch turns off by itself.
    #[tool(annotations(read_only_hint = true))]
    async fn list_switches(&self) -> wrapper::Json<Switches> {
        wrapper::Json(Switches::new(&self.app))
    }

    /// Turn a switch on or off. A switch with `request_valid_minutes` turns off
    /// after that time unless it is turned on again before. Fails for a switch
    /// with `enabled` set to false, and when turning on a switch that is paused
    /// after `max_on_minutes`. Then tell the user when the pause ends, which is
    /// `paused_until` in list_switches. Set `override_pause` only if the user
    /// decides to turn it on anyway. A thermostat in Home Assistant may soon
    /// change the state again.
    #[tool(annotations(read_only_hint = false, idempotent_hint = false))]
    async fn set_switch(
        &self,
        Parameters(SetSwitch { id, change }): Parameters<SetSwitch>,
    ) -> Result<(), AppError> {
        self.app.set_switch(&id, change.into())
    }

    /// Add a switch and start to control it at once. It starts turned off. Use
    /// list_lights, list_switches and list_covers to see which outputs are taken.
    /// An error names the invalid field.
    #[tool(annotations(read_only_hint = false, destructive_hint = false))]
    async fn add_switch(
        &self,
        Parameters(switch): Parameters<SwitchConfig>,
    ) -> Result<(), AppError> {
        self.app.add_device(switch).await
    }

    /// Replace the configuration of a switch. Start from the values returned by
    /// list_switches without `on`, `turns_off` and `paused_until` and change only
    /// what is needed. New times apply at once, also to a switch that is on.
    /// Moving the switch to another output turns the previous output off. Set
    /// `enabled` to false to turn the switch off and block its control without
    /// deleting it.
    #[tool(annotations(read_only_hint = false))]
    async fn update_switch(
        &self,
        Parameters(UpdateSwitch { id, switch }): Parameters<UpdateSwitch>,
    ) -> Result<(), AppError> {
        self.app.update_device(id, switch).await
    }

    /// Delete a switch from the configuration and turn its output off.
    #[tool(annotations(read_only_hint = false, destructive_hint = true))]
    async fn delete_switch(
        &self,
        Parameters(DeleteSwitch { id }): Parameters<DeleteSwitch>,
    ) -> Result<(), AppError> {
        self.app.delete_device::<SwitchConfig>(id).await
    }

    /// List all covers, such as blinds, curtains and shutters, with their
    /// configuration and current movement. The position is not known.
    #[tool(annotations(read_only_hint = true))]
    async fn list_covers(&self) -> wrapper::Json<Covers> {
        wrapper::Json(Covers::new(&self.app))
    }

    /// Open, close or stop a cover. It moves until its end position unless it is
    /// stopped before. A cover that moves in the other direction first stops for
    /// a moment. Fails for a cover with `enabled` set to false, and when opening
    /// or closing after somebody has pressed both its buttons, until both are
    /// released.
    #[tool(annotations(read_only_hint = false, idempotent_hint = true))]
    async fn control_cover(
        &self,
        Parameters(ControlCover { id, change }): Parameters<ControlCover>,
    ) -> Result<(), AppError> {
        self.app.control_cover(&id, change.action)
    }

    /// Add a cover and start to control it at once. It does not move until it is
    /// asked to. Use list_lights, list_switches and list_covers to see which
    /// outputs are taken. An error names the invalid field.
    #[tool(annotations(read_only_hint = false, destructive_hint = false))]
    async fn add_cover(&self, Parameters(cover): Parameters<CoverConfig>) -> Result<(), AppError> {
        self.app.add_device(cover).await
    }

    /// Replace the configuration of a cover. Start from the values returned by
    /// list_covers without `motion` and change only what is needed. Any change
    /// stops a cover that is moving. Set `enabled` to false to stop the cover and
    /// block its control without deleting it.
    #[tool(annotations(read_only_hint = false))]
    async fn update_cover(
        &self,
        Parameters(UpdateCover { id, cover }): Parameters<UpdateCover>,
    ) -> Result<(), AppError> {
        self.app.update_device(id, cover).await
    }

    /// Stop a cover and delete it from the configuration.
    #[tool(annotations(read_only_hint = false, destructive_hint = true))]
    async fn delete_cover(
        &self,
        Parameters(DeleteCover { id }): Parameters<DeleteCover>,
    ) -> Result<(), AppError> {
        self.app.delete_device::<CoverConfig>(id).await
    }

    /// Get the device file `devices.toml` with the configuration of all devices.
    /// Use it to make a backup or to compare the devices with another file. It
    /// has no states of devices.
    #[tool(annotations(read_only_hint = true))]
    async fn get_device_file(&self) -> String {
        self.app.device_file()
    }

    /// Replace the configuration of all devices with a complete device file, for
    /// example to restore a backup or to change many devices at once. Devices
    /// missing in the file are deleted, also from Home Assistant, and their
    /// outputs turn off. An invalid file changes nothing. Get the current file
    /// first with get_device_file. Use update_light, update_switch or
    /// update_cover to change one device.
    #[tool(annotations(
        read_only_hint = false,
        destructive_hint = true,
        idempotent_hint = true
    ))]
    async fn replace_device_file(
        &self,
        Parameters(ReplaceDeviceFile { contents }): Parameters<ReplaceDeviceFile>,
    ) -> Result<(), AppError> {
        self.app.replace_device_file(&contents).await
    }

    /// List the I/O modules in their order on the rail, with the channels of
    /// each one. Use it to find the place of an input or output in the cabinet.
    /// Channel numbers are the same as in the raw I/O tools and in the
    /// configuration of devices.
    #[tool(annotations(read_only_hint = true))]
    async fn list_io_modules(&self) -> wrapper::Json<IoModules> {
        wrapper::Json(IoModules::new(self.app.rail()))
    }

    /// Read the raw state of all digital inputs, 0 or 1 for every input
    /// starting with input 0. Use only when raw I/O is needed, device tools
    /// show the state of devices.
    #[tool(annotations(read_only_hint = true))]
    async fn list_io_inputs(&self) -> wrapper::Json<Image> {
        wrapper::Json(Image(self.app.inputs()))
    }

    /// Read the raw state of one digital input, 0 or 1.
    #[tool(annotations(read_only_hint = true))]
    async fn get_io_input(
        &self,
        Parameters(Channel { number }): Parameters<Channel>,
    ) -> Result<wrapper::Json<Bit>, AppError> {
        Ok(wrapper::Json(Bit(self.app.input(number)?)))
    }

    /// Change the raw state of a digital input, as if its switch had changed.
    /// The state stays until the next change of the switch or another request.
    /// To control a device, use its own tool such as set_light, set_switch or
    /// control_cover.
    #[tool(annotations(read_only_hint = false, idempotent_hint = true))]
    async fn set_io_input(
        &self,
        Parameters(SetInput { number, value }): Parameters<SetInput>,
    ) -> Result<(), AppError> {
        self.app.set_input(number, value.0)
    }

    /// Read the raw requested state of all digital outputs, 0 or 1 for every
    /// output starting with output 0. The hardware does not confirm it. Use
    /// only when raw I/O is needed, device tools show the state of devices.
    #[tool(annotations(read_only_hint = true))]
    async fn list_io_outputs(&self) -> wrapper::Json<Image> {
        wrapper::Json(Image(self.app.outputs()))
    }

    /// Read the raw requested state of one digital output, 0 or 1. The hardware
    /// does not confirm it.
    #[tool(annotations(read_only_hint = true))]
    async fn get_io_output(
        &self,
        Parameters(Channel { number }): Parameters<Channel>,
    ) -> Result<wrapper::Json<Bit>, AppError> {
        Ok(wrapper::Json(Bit(self.app.output(number)?)))
    }
}

#[tool_handler(name = "rulon")]
impl ServerHandler for McpServer {}

/// Creates the HTTP service of the MCP server.
pub fn service(app: App) -> StreamableHttpService<McpServer, LocalSessionManager> {
    let server = McpServer { app };
    // Every request stands alone. `check_access` checks the host name.
    StreamableHttpService::new(
        move || Ok(server.clone()),
        Arc::new(LocalSessionManager::default()),
        StreamableHttpServerConfig::default()
            .with_legacy_session_mode(false)
            .with_json_response(true)
            .disable_allowed_hosts(),
    )
}
