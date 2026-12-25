//! JSON API and event stream

use std::time::Duration;

use axum::{
    Json, Router,
    extract::{Path, State},
    http::{StatusCode, header},
    response::{
        IntoResponse, Response,
        sse::{Event, KeepAlive, Sse},
    },
    routing::{get, put},
};
use serde::{Deserialize, Serialize};
use tokio_stream::{Stream, StreamExt};

use crate::{
    app::{App, AppError},
    config::LightConfig,
    http::{Bit, Image, IoModules, Lights},
};

/// How often an idle event stream sends `ping`. The panel uses it to detect
/// a lost connection.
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
            AppError::UnknownInput(_) | AppError::UnknownOutput(_) | AppError::UnknownLight(_) => {
                StatusCode::NOT_FOUND
            }
            AppError::DisabledLight(_) => StatusCode::CONFLICT,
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
    Json(Lights {
        lights: app.lights().collect(),
    })
}

async fn set_light(
    State(app): State<App>,
    Path(id): Path<String>,
    Json(LightRequest { on }): Json<LightRequest>,
) -> Result<StatusCode, AppError> {
    app.set_light(&id, on)?;
    Ok(StatusCode::NO_CONTENT)
}

async fn add_light(
    State(app): State<App>,
    Json(light): Json<LightConfig>,
) -> Result<StatusCode, AppError> {
    app.add_light(light).await?;
    Ok(StatusCode::CREATED)
}

async fn update_light(
    State(app): State<App>,
    Path(id): Path<String>,
    Json(light): Json<LightConfig>,
) -> Result<StatusCode, AppError> {
    app.update_light(id, light).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn delete_light(
    State(app): State<App>,
    Path(id): Path<String>,
) -> Result<StatusCode, AppError> {
    app.delete_light(id).await?;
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

/// Sends all modules, inputs, outputs and lights after connecting. Later sends
/// the whole group in which something has changed. A slow client skips
/// intermediate states.
async fn events(State(app): State<App>) -> Sse<impl Stream<Item = Result<Event, axum::Error>>> {
    let modules = state_events(app.clone(), "modules", |app| IoModules::new(app.rail()));
    let inputs = state_events(app.clone(), "input", |app| Image(app.inputs()));
    let outputs = state_events(app.clone(), "output", |app| Image(app.outputs()));
    let lights = state_events(app, "lights", |app| Lights {
        lights: app.lights().collect(),
    });
    Sse::new(modules.merge(inputs).merge(outputs).merge(lights)).keep_alive(
        KeepAlive::new()
            .interval(PING_INTERVAL)
            .event(Event::default().event("ping").data("")),
    )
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
        .route("/api/v1/lights", get(lights).post(add_light))
        .route("/api/v1/lights/{id}", put(set_light).delete(delete_light))
        .route("/api/v1/lights/{id}/config", put(update_light))
        .route(
            "/api/v1/devices.toml",
            get(device_file).put(replace_device_file),
        )
}
