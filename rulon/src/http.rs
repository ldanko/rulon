//! Web panel, JSON API and MCP server
//!
//! All of them use the same channel state. This module exchanges messages with
//! the K-Bus thread and shares no lock with it.

use std::{net::IpAddr, sync::Arc, time::Duration};

use anyhow::Context;
use axum::{
    Json, Router,
    extract::{Path, Request, State},
    http::{HeaderMap, StatusCode, Uri, header},
    middleware::{self, Next},
    response::{
        IntoResponse, Response,
        sse::{Event, KeepAlive, Sse},
    },
    routing::{get, put},
};
use kbus::ProcessDataView;
use rmcp::{
    ServerHandler,
    handler::server::wrapper::{self, Parameters},
    schemars::JsonSchema,
    tool, tool_handler, tool_router,
    transport::streamable_http_server::{
        StreamableHttpServerConfig, StreamableHttpService, session::local::LocalSessionManager,
    },
};
use rust_embed::Embed;
use serde::{Deserialize, Serialize};
use tokio::{
    net::TcpListener,
    sync::{
        mpsc::{UnboundedReceiver, UnboundedSender},
        watch,
    },
};
use tokio_stream::{Stream, StreamExt, wrappers::WatchStream};
use tracing::info;

use crate::{
    config::HttpConfig,
    kbus::{InputChange, Snapshot},
};

#[cfg(test)]
mod tests;

/// How often an idle event stream sends `ping`. The panel uses it to detect
/// a lost connection.
const PING_INTERVAL: Duration = Duration::from_secs(5);

/// Panel files. A release build fails if the panel has not been built.
#[derive(Embed)]
#[folder = "../panel/dist"]
#[cfg_attr(debug_assertions, allow_missing = true)]
struct Panel;

/// A digital channel.
#[derive(Debug, Clone, Serialize, JsonSchema)]
#[schemars(crate = "rmcp::schemars")]
struct Channel {
    /// Zero-based channel number, separate for inputs and outputs
    number: usize,
    /// True when the channel is on
    value: bool,
}

/// State of all digital channels.
#[derive(Debug, Clone, Serialize, JsonSchema)]
#[schemars(crate = "rmcp::schemars")]
struct Channels {
    /// Inputs as last changed by the hardware or a client
    inputs: Vec<Channel>,
    /// Requested outputs. The hardware does not confirm them.
    outputs: Vec<Channel>,
}

impl From<Snapshot> for Channels {
    fn from(snapshot: Snapshot) -> Channels {
        let channels = |bits: &ProcessDataView| {
            bits.iter()
                .by_vals()
                .enumerate()
                .map(|(number, value)| Channel { number, value })
                .collect()
        };
        Channels {
            inputs: channels(&snapshot.inputs),
            outputs: channels(&snapshot.outputs),
        }
    }
}

/// Requested state of an input.
#[derive(Debug, Deserialize)]
struct InputState {
    value: bool,
}

/// Arguments of the MCP tool `set_input`.
#[derive(Debug, Deserialize, JsonSchema)]
#[schemars(crate = "rmcp::schemars")]
struct SetInput {
    /// Zero-based input number
    number: usize,
    /// True to turn the input on
    value: bool,
}

/// Access to the channels, shared by the API and MCP.
#[derive(Clone)]
struct App {
    inputs: UnboundedSender<InputChange>,
    channels: watch::Receiver<Arc<Channels>>,
}

#[tool_router]
impl App {
    #[tool(
        description = "List all digital inputs and outputs of the controller with their current state",
        annotations(read_only_hint = true)
    )]
    async fn list_channels(&self) -> wrapper::Json<Channels> {
        wrapper::Json(Channels::clone(&self.channels.borrow()))
    }

    #[tool(
        description = "Change the state of a digital input, as if its switch had changed. The state stays until the next change of the switch or another request",
        annotations(read_only_hint = false, idempotent_hint = true)
    )]
    async fn set_input(
        &self,
        Parameters(SetInput { number, value }): Parameters<SetInput>,
    ) -> Result<(), String> {
        if number >= self.channels.borrow().inputs.len() {
            return Err(format!("input {number} does not exist"));
        }
        self.inputs
            .send(InputChange { number, value })
            .map_err(|_| "K-Bus loop has stopped".to_owned())
    }
}

#[tool_handler(name = "rulon")]
impl ServerHandler for App {}

async fn channels(State(app): State<App>) -> Json<Channels> {
    Json(app.list_channels().await.0)
}

async fn set_input(
    State(app): State<App>,
    Path(number): Path<usize>,
    Json(InputState { value }): Json<InputState>,
) -> Result<StatusCode, (StatusCode, String)> {
    app.set_input(Parameters(SetInput { number, value }))
        .await
        .map(|()| StatusCode::NO_CONTENT)
        .map_err(|err| (StatusCode::NOT_FOUND, err))
}

/// Sends the full state after connecting and after each change. A slow client
/// skips intermediate states.
async fn events(State(app): State<App>) -> Sse<impl Stream<Item = Result<Event, axum::Error>>> {
    let stream = WatchStream::new(app.channels)
        .map(|channels| Event::default().event("channels").json_data(&*channels));
    Sse::new(stream).keep_alive(
        KeepAlive::new()
            .interval(PING_INTERVAL)
            .event(Event::default().event("ping").data("")),
    )
}

async fn panel(uri: Uri) -> Response {
    let path = match uri.path() {
        "/" => "index.html",
        path => path.trim_start_matches('/'),
    };
    match Panel::get(path) {
        Some(file) => (
            [(header::CONTENT_TYPE, file.metadata.mimetype().to_owned())],
            file.data,
        )
            .into_response(),
        None => StatusCode::NOT_FOUND.into_response(),
    }
}

/// Protects against pages from other sites opened in the user's browser.
///
/// A DNS rebinding attack needs a host name, so IP addresses are safe. If the
/// browser sends `Origin`, it must point to the same host as the request.
fn is_allowed(headers: &HeaderMap, allowed_hosts: &[String]) -> bool {
    let value = |name| headers.get(name).and_then(|value| value.to_str().ok());

    let Some(authority) = value(header::HOST) else {
        return false;
    };
    // The port follows the last colon, but an IPv6 address contains colons too.
    let host = match authority.rsplit_once(':') {
        Some((host, _)) if !authority.ends_with(']') => host,
        _ => authority,
    };
    let is_ip = host
        .trim_start_matches('[')
        .trim_end_matches(']')
        .parse::<IpAddr>()
        .is_ok();
    let known_host = is_ip
        || host.eq_ignore_ascii_case("localhost")
        || allowed_hosts
            .iter()
            .any(|allowed| host.eq_ignore_ascii_case(allowed));

    let same_origin = !headers.contains_key(header::ORIGIN)
        || value(header::ORIGIN)
            .and_then(|origin| origin.split_once("://"))
            .is_some_and(|(_, origin)| origin.eq_ignore_ascii_case(authority));

    known_host && same_origin
}

async fn check_access(
    State(allowed_hosts): State<Arc<[String]>>,
    request: Request,
    next: Next,
) -> Response {
    if is_allowed(request.headers(), &allowed_hosts) {
        next.run(request).await
    } else {
        (StatusCode::FORBIDDEN, "Host or Origin not allowed").into_response()
    }
}

fn router(app: App, allowed_hosts: Vec<String>) -> Router {
    let mcp_app = app.clone();
    // Every request stands alone. `check_access` covers MCP as well.
    let mcp = StreamableHttpService::new(
        move || Ok(mcp_app.clone()),
        Arc::new(LocalSessionManager::default()),
        StreamableHttpServerConfig::default()
            .with_legacy_session_mode(false)
            .with_json_response(true)
            .disable_allowed_hosts(),
    );

    Router::new()
        .route("/api/v1/channels", get(channels))
        .route("/api/v1/events", get(events))
        .route("/api/v1/inputs/{number}", put(set_input))
        .route_service("/mcp", mcp)
        .fallback(get(panel))
        .with_state(app)
        .layer(middleware::from_fn_with_state(
            Arc::<[String]>::from(allowed_hosts),
            check_access,
        ))
}

/// Serves the panel, the API and MCP until the K-Bus thread ends.
///
/// # Errors
///
/// Returns an error if the server cannot listen on the configured address.
pub async fn serve(
    config: HttpConfig,
    inputs: UnboundedSender<InputChange>,
    mut snapshots: UnboundedReceiver<Snapshot>,
) -> Result<(), anyhow::Error> {
    let listener = TcpListener::bind(config.listen)
        .await
        .with_context(|| format!("failed to listen on {}", config.listen))?;

    let Some(first) = snapshots.recv().await else {
        return Ok(());
    };
    let (channels_tx, channels) = watch::channel(Arc::new(Channels::from(first)));

    let update = async {
        while let Some(snapshot) = snapshots.recv().await {
            channels_tx.send_replace(Arc::new(snapshot.into()));
        }
    };

    info!(listen = %config.listen, "Web panel started");
    tokio::select! {
        () = update => Ok(()),
        result = axum::serve(listener, router(App { inputs, channels }, config.allowed_hosts)) => {
            result.context("web server failed")
        }
    }
}
