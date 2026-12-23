use axum::body::to_bytes;
use kbus::{Module, bitvec::prelude::*};
use rstest::rstest;
use serde_json::{Value, from_str, json};
use tokio::sync::mpsc::{UnboundedReceiver, unbounded_channel};
use tower::ServiceExt;

use super::*;
use crate::{
    config::{DevicesConfig, LightConfig},
    kbus::{Command, Snapshot},
};

#[cfg(not(kbus_hardware))]
mod editing;

#[rstest]
#[case::configured_name(Some("pfc200:8080"), None, true)]
#[case::same_origin(Some("pfc200"), Some("https://pfc200"), true)]
#[case::ipv4(Some("10.20.1.5:8080"), Some("http://10.20.1.5:8080"), true)]
#[case::ipv6_with_port(Some("[::1]:8080"), None, true)]
#[case::ipv6(Some("[::1]"), None, true)]
#[case::foreign_host(Some("evil.example:8080"), None, false)]
#[case::foreign_origin(Some("pfc200:8080"), Some("http://evil.example"), false)]
#[case::other_port(Some("pfc200:8080"), Some("http://pfc200:9000"), false)]
#[case::opaque_origin(Some("pfc200:8080"), Some("null"), false)]
#[case::missing_host(None, None, false)]
fn access_depends_on_host_and_origin(
    #[case] host: Option<&str>,
    #[case] origin: Option<&str>,
    #[case] expected: bool,
) {
    let allowed_hosts = ["pfc200".to_owned()];
    let mut headers = HeaderMap::new();
    if let Some(host) = host {
        headers.insert(header::HOST, host.parse().unwrap());
    }
    if let Some(origin) = origin {
        headers.insert(header::ORIGIN, origin.parse().unwrap());
    }

    let result = is_allowed(&headers, &allowed_hosts);

    assert_eq!(result, expected);
}

/// Creates a rail with a mixed module, a module without channels and a module
/// with outputs.
fn rail() -> Rail {
    let module = |type_code, inputs, outputs| Module {
        type_code,
        inputs,
        outputs,
    };
    Rail::from_modules([
        module(0x1234, ProcessRegion::new(0, 3), ProcessRegion::new(0, 1)),
        module(0, ProcessRegion::default(), ProcessRegion::default()),
        module(0x8202, ProcessRegion::default(), ProcessRegion::new(1, 2)),
    ])
    .unwrap()
}

/// Creates the routes of an application with three inputs, three outputs and
/// a light on output 2. Returns also the requests sent to the K-Bus loop.
async fn application() -> (Router, UnboundedReceiver<Command>) {
    let devices = DevicesConfig {
        lights: vec![LightConfig {
            id: "desk".to_owned(),
            name: "Desk".to_owned(),
            area: None,
            enabled: true,
            output: 2,
            input: None,
            max_outage_minutes: None,
            power_watts: None,
            power_multiplier: None,
            note: None,
        }],
    };
    let (command_tx, commands) = unbounded_channel();
    let (snapshot_tx, snapshots) = unbounded_channel();
    snapshot_tx
        .send(Snapshot {
            inputs: bitbox![u8, Lsb0; 0, 1, 0],
            outputs: bitbox![u8, Lsb0; 0, 0, 1],
            devices: Arc::new(devices),
        })
        .unwrap();
    let app = App::start(rail(), "devices.toml".into(), command_tx, snapshots)
        .await
        .unwrap();
    (router(app, Vec::new()), commands)
}

async fn call_api(router: &Router, method: &str, uri: &str, body: &str) -> (StatusCode, String) {
    let request: Request = Request::builder()
        .method(method)
        .uri(uri)
        .header(header::HOST, "localhost")
        .header(header::CONTENT_TYPE, "application/json")
        .header(header::ACCEPT, "application/json, text/event-stream")
        .body(body.to_owned().into())
        .unwrap();
    let response = router.clone().oneshot(request).await.unwrap();
    let status = response.status();
    let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    (status, String::from_utf8(body.to_vec()).unwrap())
}

/// Calls an MCP tool and returns its text, or the text of its error.
async fn call_tool(router: &Router, name: &str, arguments: Value) -> Result<String, String> {
    let request = json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "tools/call",
        "params": { "name": name, "arguments": arguments },
    });
    let (_, body) = call_api(router, "POST", "/mcp", &request.to_string()).await;
    let result = &from_str::<Value>(&body).unwrap()["result"];
    let text = result["content"][0]["text"].as_str().unwrap_or_default();
    if result["isError"] == true {
        Err(text.to_owned())
    } else {
        Ok(text.to_owned())
    }
}

#[rstest]
#[case::modules(
    "io/modules",
    "list_io_modules",
    json!({}),
    json!([
        {
            "position": 1,
            "type_code": "0x1234",
            "inputs": {"first": 0, "count": 3},
            "outputs": {"first": 0, "count": 1}
        },
        {"position": 2, "type_code": "0x0000", "inputs": null, "outputs": null},
        {
            "position": 3,
            "type_code": "0x8202",
            "inputs": null,
            "outputs": {"first": 1, "count": 2}
        }
    ])
)]
#[case::inputs("io/input", "list_io_inputs", json!({}), json!([0, 1, 0]))]
#[case::input("io/input/1", "get_io_input", json!({"number": 1}), json!(1))]
#[case::outputs("io/output", "list_io_outputs", json!({}), json!([0, 0, 1]))]
#[case::output("io/output/1", "get_io_output", json!({"number": 1}), json!(0))]
#[case::lights(
    "lights",
    "list_lights",
    json!({}),
    json!({"lights": [
        {"id": "desk", "name": "Desk", "area": null, "enabled": true, "output": 2, "input": null, "max_outage_minutes": null, "power_watts": null, "power_multiplier": null, "note": null, "on": true}
    ]})
)]
#[tokio::test]
async fn api_and_mcp_return_the_same_state(
    #[case] path: &str,
    #[case] tool: &str,
    #[case] arguments: Value,
    #[case] expected: Value,
) {
    let (router, _commands) = application().await;

    let (status, body) = call_api(&router, "GET", &format!("/api/v1/{path}"), "").await;
    let text = call_tool(&router, tool, arguments).await.unwrap();

    assert_eq!(status, StatusCode::OK);
    assert_eq!(from_str::<Value>(&body).unwrap(), expected);
    assert_eq!(from_str::<Value>(&text).unwrap(), expected);
}

#[rstest]
#[case::input(
    "io/input/2",
    "1",
    "set_io_input",
    json!({"number": 2, "value": 1}),
    Command::SetInput { number: 2, value: true }
)]
#[case::light(
    "lights/desk",
    r#"{"on": false}"#,
    "set_light",
    json!({"id": "desk", "on": false}),
    Command::SetLight { id: "desk".to_owned(), on: false }
)]
#[tokio::test]
async fn api_and_mcp_send_the_same_command(
    #[case] path: &str,
    #[case] body: &str,
    #[case] tool: &str,
    #[case] arguments: Value,
    #[case] expected: Command,
) {
    let (router, mut commands) = application().await;

    let (status, _) = call_api(&router, "PUT", &format!("/api/v1/{path}"), body).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    assert_eq!(commands.try_recv().as_ref(), Ok(&expected));

    call_tool(&router, tool, arguments).await.unwrap();
    assert_eq!(commands.try_recv().as_ref(), Ok(&expected));
}

#[rstest]
#[case::unknown_input("PUT", "io/input/3", "1", StatusCode::NOT_FOUND)]
#[case::unknown_output("GET", "io/output/3", "", StatusCode::NOT_FOUND)]
#[case::unknown_light("PUT", "lights/hall", r#"{"on": true}"#, StatusCode::NOT_FOUND)]
#[case::invalid_value("PUT", "io/input/0", "2", StatusCode::UNPROCESSABLE_ENTITY)]
#[case::stopped_loop("PUT", "io/input/0", "1", StatusCode::SERVICE_UNAVAILABLE)]
#[tokio::test]
async fn api_reports_failed_requests(
    #[case] method: &str,
    #[case] path: &str,
    #[case] body: &str,
    #[case] expected: StatusCode,
) {
    // Nothing receives the requests, as after the K-Bus loop has stopped.
    let (router, _) = application().await;

    let (status, _) = call_api(&router, method, &format!("/api/v1/{path}"), body).await;

    assert_eq!(status, expected);
}

#[tokio::test]
async fn mcp_reports_failed_requests() {
    let (router, _commands) = application().await;

    let result = call_tool(&router, "get_io_input", json!({"number": 3})).await;

    assert_eq!(result, Err("input 3 does not exist".to_owned()));
}
