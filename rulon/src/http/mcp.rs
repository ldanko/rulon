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
    http::{Bit, Image, Lights},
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

impl IntoContents for AppError {
    fn into_contents(self) -> Vec<ContentBlock> {
        self.to_string().into_contents()
    }
}

/// Tools for MCP clients.
#[derive(Clone)]
pub struct McpServer {
    app: App,
}

#[tool_router]
impl McpServer {
    /// List all lights with their current state.
    #[tool(annotations(read_only_hint = true))]
    async fn list_lights(&self) -> wrapper::Json<Lights> {
        wrapper::Json(Lights {
            lights: self.app.lights(),
        })
    }

    /// Turn a light on or off.
    #[tool(annotations(read_only_hint = false, idempotent_hint = true))]
    async fn set_light(
        &self,
        Parameters(SetLight { id, on }): Parameters<SetLight>,
    ) -> Result<(), AppError> {
        self.app.set_light(&id, on)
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
    /// To control a device, use its own tool such as set_light.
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
