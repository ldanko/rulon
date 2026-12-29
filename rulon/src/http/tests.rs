use std::time::{Duration, Instant};

use axum::body::{Body, to_bytes};
use kbus::{Module, bitvec::prelude::*};
use rstest::rstest;
use serde_json::{Value, from_str, json};
use tokio::{
    sync::mpsc::{UnboundedReceiver, unbounded_channel},
    time::{self, sleep, timeout_at},
};
use tokio_stream::StreamExt;
use tower::ServiceExt;

use super::*;
use crate::{
    config::{CoverConfig, DevicesConfig, LightConfig, SwitchConfig},
    devices::{Devices, switches::SwitchRequest},
    kbus::{Command, Snapshot},
};

#[cfg(not(kbus_hardware))]
mod editing;

const TURN_ON: SwitchRequest = SwitchRequest::On {
    override_pause: false,
};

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
        module(0x8202, ProcessRegion::default(), ProcessRegion::new(1, 4)),
    ])
    .unwrap()
}

/// Creates the routes of an application with three inputs, five outputs, a light
/// on output 2, a switch on output 0 and a cover on outputs 3 and 4. Returns also
/// the requests sent to the K-Bus loop.
async fn application() -> (Router, UnboundedReceiver<Command>) {
    application_with(|_| {}).await
}

/// Creates the same application after a change of the devices.
async fn application_with(
    change: impl FnOnce(&mut Devices),
) -> (Router, UnboundedReceiver<Command>) {
    let devices = Arc::new(DevicesConfig {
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
        switches: vec![SwitchConfig {
            id: "office_heating".to_owned(),
            name: "Heating".to_owned(),
            area: None,
            enabled: true,
            output: 0,
            request_valid_minutes: Some(15),
            max_on_minutes: Some(30),
            pause_minutes: Some(15),
            power_watts: None,
            power_multiplier: None,
            note: None,
        }],
        covers: vec![CoverConfig {
            id: "blind".to_owned(),
            name: "Blind".to_owned(),
            area: None,
            enabled: true,
            output_open: 3,
            output_close: 4,
            travel_open_seconds: 41.5,
            travel_close_seconds: 40.0,
            travel_margin_seconds: 2.0,
            tilt_open_seconds: Some(1.5),
            tilt_close_seconds: Some(1.25),
            input_open: Some(0),
            input_close: Some(1),
            hold_ms: Some(500),
            direction_pause_ms: 600,
            note: None,
        }],
    });
    let mut running = Devices::new(devices.clone());
    change(&mut running);
    let (command_tx, commands) = unbounded_channel();
    let (snapshot_tx, snapshots) = unbounded_channel();
    snapshot_tx
        .send(Snapshot {
            inputs: bitbox![u8, Lsb0; 0, 1, 0],
            outputs: bitbox![u8, Lsb0; 0, 0, 1, 0, 0],
            switches: running.switches().clone(),
            covers: running.covers().clone(),
            devices,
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
            "outputs": {"first": 1, "count": 4}
        }
    ])
)]
#[case::inputs("io/input", "list_io_inputs", json!({}), json!([0, 1, 0]))]
#[case::input("io/input/1", "get_io_input", json!({"number": 1}), json!(1))]
#[case::outputs("io/output", "list_io_outputs", json!({}), json!([0, 0, 1, 0, 0]))]
#[case::output("io/output/1", "get_io_output", json!({"number": 1}), json!(0))]
#[case::lights(
    "lights",
    "list_lights",
    json!({}),
    json!({"lights": [
        {"id": "desk", "name": "Desk", "area": null, "enabled": true, "output": 2, "input": null, "max_outage_minutes": null, "power_watts": null, "power_multiplier": null, "note": null, "on": true}
    ]})
)]
#[case::switches(
    "switches",
    "list_switches",
    json!({}),
    json!({"switches": [
        {"id": "office_heating", "name": "Heating", "area": null, "enabled": true, "output": 0, "request_valid_minutes": 15, "max_on_minutes": 30, "pause_minutes": 15, "power_watts": null, "power_multiplier": null, "note": null, "on": false, "turns_off": null, "paused_until": null}
    ]})
)]
#[case::covers(
    "covers",
    "list_covers",
    json!({}),
    json!({"covers": [
        {"id": "blind", "name": "Blind", "area": null, "enabled": true, "output_open": 3, "output_close": 4, "travel_open_seconds": 41.5, "travel_close_seconds": 40.0, "travel_margin_seconds": 2.0, "tilt_open_seconds": 1.5, "tilt_close_seconds": 1.25, "input_open": 0, "input_close": 1, "hold_ms": 500, "direction_pause_ms": 600, "note": null, "motion": "stopped"}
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
#[case::switch(
    "switches/office_heating",
    r#"{"on": true}"#,
    "set_switch",
    json!({"id": "office_heating", "on": true}),
    Command::SetSwitch { id: "office_heating".to_owned(), request: TURN_ON }
)]
#[case::cover(
    "covers/blind",
    r#"{"action": "close"}"#,
    "control_cover",
    json!({"id": "blind", "action": "close"}),
    Command::ControlCover { id: "blind".to_owned(), action: CoverAction::Close }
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
#[case::unknown_output("GET", "io/output/5", "", StatusCode::NOT_FOUND)]
#[case::unknown_light("PUT", "lights/hall", r#"{"on": true}"#, StatusCode::NOT_FOUND)]
#[case::unknown_switch("PUT", "switches/desk", r#"{"on": true}"#, StatusCode::NOT_FOUND)]
#[case::unknown_cover("PUT", "covers/desk", r#"{"action": "stop"}"#, StatusCode::NOT_FOUND)]
#[case::unknown_action(
    "PUT",
    "covers/blind",
    r#"{"action": "up"}"#,
    StatusCode::UNPROCESSABLE_ENTITY
)]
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
async fn paused_switch_turns_on_only_by_overriding_the_pause() {
    let start = Instant::now();
    let (router, mut commands) = application_with(|devices| {
        let mut outputs = bitbox![u8, Lsb0; 0; 5];
        // Repeated requests keep the switch on until its limit of 30 minutes.
        for minute in [0, 10, 20, 31] {
            let now = start + Duration::from_secs(minute * 60);
            devices.update(now, bits![u8, Lsb0; 0; 3], &mut outputs);
            devices.set_switch("office_heating", TURN_ON, now, &mut outputs);
        }
    })
    .await;
    let uri = "/api/v1/switches/office_heating";
    let request = |on| json!({"id": "office_heating", "on": on});

    let (_, state) = call_api(&router, "GET", "/api/v1/switches", "").await;
    let (status, body) = call_api(&router, "PUT", uri, r#"{"on": true}"#).await;
    let text = call_tool(&router, "set_switch", request(true)).await;

    let state = &from_str::<Value>(&state).unwrap()["switches"][0];
    assert_eq!(
        (&state["on"], &state["turns_off"]),
        (&json!(false), &json!(null))
    );
    assert!(state["paused_until"].is_u64());
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(
        body,
        "switch \"office_heating\" is paused after reaching its longest time on, only a request with override_pause turns it on"
    );
    assert_eq!(text, Err(body));
    assert!(commands.try_recv().is_err());

    let request = json!({"on": false, "override_pause": true});
    let (status, _) = call_api(&router, "PUT", uri, &request.to_string()).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let turn_off = Command::SetSwitch {
        id: "office_heating".to_owned(),
        request: SwitchRequest::Off,
    };
    assert_eq!(commands.try_recv(), Ok(turn_off));

    let mut request = json!({"on": true, "override_pause": true});
    let (status, _) = call_api(&router, "PUT", uri, &request.to_string()).await;
    request["id"] = json!("office_heating");
    call_tool(&router, "set_switch", request).await.unwrap();

    assert_eq!(status, StatusCode::NO_CONTENT);
    let expected = Command::SetSwitch {
        id: "office_heating".to_owned(),
        request: SwitchRequest::On {
            override_pause: true,
        },
    };
    for _ in 0..2 {
        assert_eq!(commands.try_recv().as_ref(), Ok(&expected));
    }
}

#[tokio::test]
async fn cover_locked_by_its_buttons_only_stops() {
    let (router, mut commands) = application_with(|devices| {
        let mut outputs = bitbox![u8, Lsb0; 0; 5];
        devices.update(Instant::now(), bits![u8, Lsb0; 1, 1, 0], &mut outputs);
    })
    .await;
    let uri = "/api/v1/covers/blind";

    let (status, body) = call_api(&router, "PUT", uri, r#"{"action": "open"}"#).await;
    let arguments = json!({"id": "blind", "action": "open"});
    let text = call_tool(&router, "control_cover", arguments).await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(
        body,
        "cover \"blind\" does not move until both its buttons are released"
    );
    assert_eq!(text, Err(body));
    assert!(commands.try_recv().is_err());

    let (status, _) = call_api(&router, "PUT", uri, r#"{"action": "stop"}"#).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let stop = Command::ControlCover {
        id: "blind".to_owned(),
        action: CoverAction::Stop,
    };
    assert_eq!(commands.try_recv(), Ok(stop));
}

#[tokio::test(start_paused = true)]
async fn changes_do_not_delay_the_ping() {
    let (command_tx, _commands) = unbounded_channel();
    let (snapshot_tx, snapshots) = unbounded_channel();
    let send = move |input| {
        snapshot_tx.send(Snapshot {
            inputs: bitbox![u8, Lsb0; input; 3],
            outputs: bitbox![u8, Lsb0; 0; 3],
            devices: Arc::default(),
            switches: Devices::new(Arc::default()).switches().clone(),
            covers: Devices::new(Arc::default()).covers().clone(),
        })
    };
    send(0).unwrap();
    let app = App::start(rail(), "devices.toml".into(), command_tx, snapshots)
        .await
        .unwrap();
    let request: Request = Request::builder()
        .uri("/api/v1/events")
        .header(header::HOST, "localhost")
        .body(Body::empty())
        .unwrap();
    let response = router(app, Vec::new()).oneshot(request).await.unwrap();
    let mut events = response.into_body().into_data_stream();
    let start = time::Instant::now();
    let end = start + Duration::from_secs(21);
    tokio::spawn(async move {
        let mut input = 0;
        loop {
            sleep(Duration::from_secs(3)).await;
            input = 1 - input;
            send(input).unwrap();
        }
    });

    let mut pings = Vec::new();
    while let Ok(event) = timeout_at(end, events.next()).await {
        if event.unwrap().unwrap().starts_with(b"event: ping") {
            pings.push(start.elapsed().as_secs());
        }
    }

    assert_eq!(pings, [0, 5, 10, 15, 20]);
}

#[tokio::test]
async fn mcp_reports_failed_requests() {
    let (router, _commands) = application().await;

    let result = call_tool(&router, "get_io_input", json!({"number": 3})).await;

    assert_eq!(result, Err("input 3 does not exist".to_owned()));
}
