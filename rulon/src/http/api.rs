//! JSON API and event stream

use std::{iter::repeat_with, time::Duration};

use axum::{
    Json, Router,
    extract::{Path, State},
    http::{StatusCode, header},
    response::{
        IntoResponse, Response,
        sse::{Event, Sse},
    },
    routing::{get, put},
};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use tokio_stream::{Stream, StreamExt, iter};

use crate::{
    app::{App, AppError},
    config::{CoverConfig, DeviceConfig, LightConfig, SwitchConfig},
    http::{Bit, CoverChange, Covers, Image, IoModules, Lights, SwitchChange, Switches},
};

/// How often an event stream sends `ping`, whatever else it sends. The panel
/// uses it to detect a lost connection.
const PING_INTERVAL: Duration = Duration::from_secs(5);

/// Requested state of a light.
#[derive(Debug, Deserialize)]
struct LightRequest {
    on: bool,
}

impl IntoResponse for AppError {
    fn into_response(self) -> Response {
        let status = match &self {
            AppError::InvalidSetting(invalid) => {
                return (StatusCode::UNPROCESSABLE_ENTITY, Json(invalid)).into_response();
            }
            AppError::UnknownInput(_)
            | AppError::UnknownOutput(_)
            | AppError::UnknownDevice { .. } => StatusCode::NOT_FOUND,
            AppError::DisabledDevice { .. }
            | AppError::PausedSwitch(_)
            | AppError::LockedCover(_) => StatusCode::CONFLICT,
            AppError::InvalidDeviceFile(_) => StatusCode::UNPROCESSABLE_ENTITY,
            AppError::Save(_) => StatusCode::INTERNAL_SERVER_ERROR,
            AppError::Stopped => StatusCode::SERVICE_UNAVAILABLE,
        };
        (status, self.to_string()).into_response()
    }
}

async fn modules(State(app): State<App>) -> Json<IoModules> {
    Json(IoModules::new(app.rail()))
}

async fn inputs(State(app): State<App>) -> Json<Image> {
    Json(Image(app.inputs()))
}

async fn input(State(app): State<App>, Path(number): Path<usize>) -> Result<Json<Bit>, AppError> {
    Ok(Json(Bit(app.input(number)?)))
}

async fn set_input(
    State(app): State<App>,
    Path(number): Path<usize>,
    Json(Bit(value)): Json<Bit>,
) -> Result<StatusCode, AppError> {
    app.set_input(number, value)?;
    Ok(StatusCode::NO_CONTENT)
}

async fn outputs(State(app): State<App>) -> Json<Image> {
    Json(Image(app.outputs()))
}

async fn output(State(app): State<App>, Path(number): Path<usize>) -> Result<Json<Bit>, AppError> {
    Ok(Json(Bit(app.output(number)?)))
}

async fn lights(State(app): State<App>) -> Json<Lights> {
    Json(Lights::new(&app))
}

async fn set_light(
    State(app): State<App>,
    Path(id): Path<String>,
    Json(LightRequest { on }): Json<LightRequest>,
) -> Result<StatusCode, AppError> {
    app.set_light(&id, on)?;
    Ok(StatusCode::NO_CONTENT)
}

async fn switches(State(app): State<App>) -> Json<Switches> {
    Json(Switches::new(&app))
}

async fn set_switch(
    State(app): State<App>,
    Path(id): Path<String>,
    Json(change): Json<SwitchChange>,
) -> Result<StatusCode, AppError> {
    app.set_switch(&id, change.into())?;
    Ok(StatusCode::NO_CONTENT)
}

async fn covers(State(app): State<App>) -> Json<Covers> {
    Json(Covers::new(&app))
}

async fn control_cover(
    State(app): State<App>,
    Path(id): Path<String>,
    Json(CoverChange { action }): Json<CoverChange>,
) -> Result<StatusCode, AppError> {
    app.control_cover(&id, action)?;
    Ok(StatusCode::NO_CONTENT)
}

async fn add_device<D: DeviceConfig + DeserializeOwned>(
    State(app): State<App>,
    Json(device): Json<D>,
) -> Result<StatusCode, AppError> {
    app.add_device(device).await?;
    Ok(StatusCode::CREATED)
}

async fn update_device<D: DeviceConfig + DeserializeOwned>(
    State(app): State<App>,
    Path(id): Path<String>,
    Json(device): Json<D>,
) -> Result<StatusCode, AppError> {
    app.update_device(id, device).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn delete_device<D: DeviceConfig>(
    State(app): State<App>,
    Path(id): Path<String>,
) -> Result<StatusCode, AppError> {
    app.delete_device::<D>(id).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Returns the device file as a download.
async fn device_file(State(app): State<App>) -> impl IntoResponse {
    let headers = [
        (header::CONTENT_TYPE, "application/toml"),
        (
            header::CONTENT_DISPOSITION,
            "attachment; filename=\"devices.toml\"",
        ),
    ];
    (headers, app.device_file())
}

async fn replace_device_file(
    State(app): State<App>,
    contents: String,
) -> Result<StatusCode, AppError> {
    app.replace_device_file(&contents).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Sends a part of the state after connecting and when it changes.
fn state_events<T>(
    app: App,
    name: &'static str,
    state: impl Fn(&App) -> T,
) -> impl Stream<Item = Result<Event, axum::Error>>
where
    T: PartialEq + Serialize,
{
    let mut sent = None;
    app.changes().filter_map(move |()| {
        let latest = Some(state(&app));
        if latest == sent {
            return None;
        }
        let event = Event::default().event(name).json_data(&latest);
        sent = latest;
        Some(event)
    })
}

/// Sends all modules, inputs, outputs, lights, switches and covers after
/// connecting. Later sends the whole group in which something has changed.
/// A slow client skips intermediate states.
async fn events(State(app): State<App>) -> Sse<impl Stream<Item = Result<Event, axum::Error>>> {
    let modules = state_events(app.clone(), "modules", |app| IoModules::new(app.rail()));
    let inputs = state_events(app.clone(), "input", |app| Image(app.inputs()));
    let outputs = state_events(app.clone(), "output", |app| Image(app.outputs()));
    let lights = state_events(app.clone(), "lights", Lights::new);
    let switches = state_events(app.clone(), "switches", Switches::new);
    let covers = state_events(app, "covers", Covers::new);
    // `KeepAlive` of axum would wait with `ping` until there are no other events.
    let pings =
        iter(repeat_with(|| Ok(Event::default().event("ping").data("")))).throttle(PING_INTERVAL);
    let channels = modules.merge(inputs).merge(outputs);
    let devices = lights.merge(switches).merge(covers);
    Sse::new(channels.merge(devices).merge(pings))
}

/// Creates the routes of the API.
pub fn router() -> Router<App> {
    Router::new()
        .route("/api/v1/events", get(events))
        .route("/api/v1/io/modules", get(modules))
        .route("/api/v1/io/input", get(inputs))
        .route("/api/v1/io/input/{number}", get(input).put(set_input))
        .route("/api/v1/io/output", get(outputs))
        .route("/api/v1/io/output/{number}", get(output))
        .route(
            "/api/v1/lights",
            get(lights).post(add_device::<LightConfig>),
        )
        .route(
            "/api/v1/lights/{id}",
            put(set_light).delete(delete_device::<LightConfig>),
        )
        .route(
            "/api/v1/lights/{id}/config",
            put(update_device::<LightConfig>),
        )
        .route(
            "/api/v1/switches",
            get(switches).post(add_device::<SwitchConfig>),
        )
        .route(
            "/api/v1/switches/{id}",
            put(set_switch).delete(delete_device::<SwitchConfig>),
        )
        .route(
            "/api/v1/switches/{id}/config",
            put(update_device::<SwitchConfig>),
        )
        .route(
            "/api/v1/covers",
            get(covers).post(add_device::<CoverConfig>),
        )
        .route(
            "/api/v1/covers/{id}",
            put(control_cover).delete(delete_device::<CoverConfig>),
        )
        .route(
            "/api/v1/covers/{id}/config",
            put(update_device::<CoverConfig>),
        )
        .route(
            "/api/v1/devices.toml",
            get(device_file).put(replace_device_file),
        )
}
