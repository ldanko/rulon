//! HTTP server with the web panel, the JSON API and MCP

use std::{net::IpAddr, sync::Arc};

use anyhow::{Context, bail};
use axum::{
    Router,
    extract::{Request, State},
    http::{HeaderMap, StatusCode, Uri, header},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::get,
};
use kbus::{ProcessData, ProcessRegion, Rail};
use rust_embed::Embed;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize, Serializer};
use tokio::net::TcpListener;
use tracing::info;

use crate::{
    app::App,
    config::HttpConfig,
    devices::{
        covers::{CoverAction, CoverState},
        lights::LightState,
        switches::{SwitchRequest, SwitchState},
    },
};

mod api;
mod mcp;
#[cfg(test)]
mod tests;

/// State of a digital channel, written as `0` or `1` like in MQTT.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, JsonSchema)]
#[serde(try_from = "u8", into = "u8")]
#[schemars(extend("maximum" = 1))]
struct Bit(bool);

impl TryFrom<u8> for Bit {
    type Error = anyhow::Error;

    fn try_from(value: u8) -> Result<Bit, anyhow::Error> {
        match value {
            0 => Ok(Bit(false)),
            1 => Ok(Bit(true)),
            _ => bail!("expected 0 or 1"),
        }
    }
}

impl From<Bit> for u8 {
    fn from(Bit(value): Bit) -> u8 {
        value.into()
    }
}

/// A process image, written as a list of `0` and `1` indexed by the channel
/// number.
#[derive(Debug, PartialEq, JsonSchema)]
struct Image(#[schemars(with = "[Bit]")] ProcessData);

impl Serialize for Image {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_seq(self.0.iter().by_vals().map(Bit))
    }
}

/// Channels of a module in one direction.
#[derive(Debug, PartialEq, Serialize, JsonSchema)]
struct Channels {
    /// Number of the first channel
    first: usize,
    /// Number of channels
    count: usize,
}

impl Channels {
    /// Returns `None` if the module has no channels in this direction.
    fn new(region: ProcessRegion) -> Option<Channels> {
        (region.size_bits > 0).then_some(Channels {
            first: region.offset_bits,
            count: region.size_bits,
        })
    }
}

/// I/O module on the rail.
#[derive(Debug, PartialEq, Serialize, JsonSchema)]
struct IoModule {
    /// Place on the rail, counted from 1
    position: usize,
    /// Code reported by the module, such as `0x8801`. The code of a digital
    /// module tells only the direction and the number of channels.
    type_code: String,
    inputs: Option<Channels>,
    outputs: Option<Channels>,
}

/// All modules in their order on the rail.
#[derive(Debug, PartialEq, Serialize, JsonSchema)]
struct IoModules(Vec<IoModule>);

impl IoModules {
    fn new(rail: &Rail) -> IoModules {
        let modules = rail.modules().iter().enumerate();
        IoModules(
            modules
                .map(|(index, module)| IoModule {
                    position: index + 1,
                    type_code: format!("{:#06X}", module.type_code),
                    inputs: Channels::new(module.inputs),
                    outputs: Channels::new(module.outputs),
                })
                .collect(),
        )
    }
}

/// State of all lights.
#[derive(Debug, PartialEq, Serialize, JsonSchema)]
struct Lights {
    lights: Vec<LightState>,
}

impl Lights {
    fn new(app: &App) -> Lights {
        Lights {
            lights: app.lights().collect(),
        }
    }
}

/// State of all switches.
#[derive(Debug, PartialEq, Serialize, JsonSchema)]
struct Switches {
    switches: Vec<SwitchState>,
}

impl Switches {
    fn new(app: &App) -> Switches {
        Switches {
            switches: app.switches().collect(),
        }
    }
}

/// Requested state of a switch, as clients send it.
#[derive(Debug, Deserialize, JsonSchema)]
struct SwitchChange {
    /// True to turn the switch on
    on: bool,
    /// True to turn the switch on also during its pause, which then ends. Use it
    /// only for a deliberate decision of a person, never in an automation. It
    /// has no effect when turning off.
    #[serde(default)]
    override_pause: bool,
}

impl From<SwitchChange> for SwitchRequest {
    fn from(SwitchChange { on, override_pause }: SwitchChange) -> SwitchRequest {
        if on {
            SwitchRequest::On { override_pause }
        } else {
            SwitchRequest::Off
        }
    }
}

/// State of all covers.
#[derive(Debug, PartialEq, Serialize, JsonSchema)]
struct Covers {
    covers: Vec<CoverState>,
}

impl Covers {
    fn new(app: &App) -> Covers {
        Covers {
            covers: app.covers().collect(),
        }
    }
}

/// Requested action of a cover, as clients send it.
#[derive(Debug, Deserialize, JsonSchema)]
struct CoverChange {
    /// What the cover should do
    action: CoverAction,
}

/// Panel files. A release build fails if the panel has not been built.
#[derive(Embed)]
#[folder = "../panel/dist"]
#[cfg_attr(debug_assertions, allow_missing = true)]
struct Panel;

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
    Router::new()
        .merge(api::router())
        .route_service("/mcp", mcp::service(app.clone()))
        .fallback(get(panel))
        .with_state(app)
        .layer(middleware::from_fn_with_state(
            Arc::<[String]>::from(allowed_hosts),
            check_access,
        ))
}

/// Serves the panel, the API and MCP until the application exits.
///
/// # Errors
///
/// Returns an error if the server cannot listen on the configured address.
pub async fn serve(config: HttpConfig, app: App) -> Result<(), anyhow::Error> {
    let listener = TcpListener::bind(config.listen)
        .await
        .with_context(|| format!("failed to listen on {}", config.listen))?;

    info!(listen = %config.listen, "HTTP server started");
    axum::serve(listener, router(app, config.allowed_hosts))
        .await
        .context("failed to serve HTTP")
}
