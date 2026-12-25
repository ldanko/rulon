//! Changes of the device configuration on the simulated bus

use std::{fs::read_to_string, path::PathBuf};

use tempfile::tempdir;
use tokio_util::sync::CancellationToken;

use super::*;
use crate::{
    devices::Devices,
    kbus::{open_bus, spawn},
};

/// Runs an application on the simulated bus with 90 inputs and outputs.
async fn running_application(devices_file: PathBuf) -> Router {
    let bus = open_bus().unwrap();
    let devices = DevicesConfig::load(&devices_file, bus.rail()).unwrap();
    let rail = bus.rail().clone();
    let (command_tx, commands) = unbounded_channel();
    let (snapshot_tx, snapshots) = unbounded_channel();
    spawn(
        bus,
        Devices::new(Arc::new(devices)),
        commands,
        snapshot_tx,
        CancellationToken::new(),
    )
    .unwrap();
    let app = App::start(rail, devices_file, command_tx, snapshots)
        .await
        .unwrap();
    router(app, Vec::new())
}

async fn lights(router: &Router) -> Value {
    let (_, body) = call_api(router, "GET", "/api/v1/lights", "").await;
    from_str::<Value>(&body).unwrap()["lights"].clone()
}

#[rstest]
#[case::api(false)]
#[case::mcp(true)]
#[tokio::test]
async fn edited_lights_apply_at_once_and_survive_a_restart(#[case] use_mcp: bool) {
    let directory = tempdir().unwrap();
    let file = directory.path().join("devices.toml");
    let router = running_application(file.clone()).await;
    let desk = json!({"id": "desk", "name": "Desk", "area": null, "enabled": true, "output": 50, "input": 13});
    let hall = json!({"id": "hall", "name": "Hall", "area": "Hall", "enabled": true, "output": 51, "input": null});
    let lamp = json!({"id": "lamp", "name": "Lamp", "area": "Hall", "enabled": true, "output": 52, "input": 13, "max_outage_minutes": 30, "power_watts": 12.0, "power_multiplier": 6.0, "note": "GU10\nreplaced in May"});

    if use_mcp {
        for (tool, arguments) in [
            ("add_light", desk),
            ("add_light", hall),
            ("update_light", json!({"id": "desk", "light": lamp})),
            ("delete_light", json!({"id": "hall"})),
        ] {
            call_tool(&router, tool, arguments).await.unwrap();
        }
    } else {
        for (method, path, body, expected) in [
            ("POST", "lights", desk, StatusCode::CREATED),
            ("POST", "lights", hall, StatusCode::CREATED),
            ("PUT", "lights/desk/config", lamp, StatusCode::NO_CONTENT),
            ("DELETE", "lights/hall", json!(null), StatusCode::NO_CONTENT),
        ] {
            let uri = format!("/api/v1/{path}");
            let (status, _) = call_api(&router, method, &uri, &body.to_string()).await;
            assert_eq!(status, expected);
        }
    }

    let expected = json!([
        {
            "id": "lamp",
            "name": "Lamp",
            "area": "Hall",
            "enabled": true,
            "output": 52,
            "input": 13,
            "max_outage_minutes": 30,
            "power_watts": 12.0,
            "power_multiplier": 6.0,
            "note": "GU10\nreplaced in May",
            "on": false
        }
    ]);
    assert_eq!(lights(&router).await, expected);
    assert_eq!(lights(&running_application(file).await).await, expected);
}

#[tokio::test]
async fn disabled_light_rejects_commands_also_after_a_restart() {
    let directory = tempdir().unwrap();
    let file = directory.path().join("devices.toml");
    let router = running_application(file.clone()).await;
    let mut light = json!({"id": "desk", "name": "Desk", "enabled": true, "output": 50});
    call_tool(&router, "add_light", light.clone())
        .await
        .unwrap();
    light["enabled"] = json!(false);
    call_tool(
        &router,
        "update_light",
        json!({"id": "desk", "light": light}),
    )
    .await
    .unwrap();
    // A client that does not know the field must not enable the light.
    light.as_object_mut().unwrap().remove("enabled");
    let uri = "/api/v1/lights/desk/config";
    let (status, _) = call_api(&router, "PUT", uri, &light.to_string()).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);

    for router in [router, running_application(file).await] {
        let (status, body) =
            call_api(&router, "PUT", "/api/v1/lights/desk", r#"{"on": true}"#).await;
        let text = call_tool(&router, "set_light", json!({"id": "desk", "on": true}))
            .await
            .unwrap_err();

        assert_eq!(status, StatusCode::CONFLICT);
        assert_eq!(body, "light \"desk\" is disabled");
        assert_eq!(text, body);
        assert_eq!(lights(&router).await[0]["enabled"], false);
    }
}

#[tokio::test]
async fn api_and_mcp_report_the_same_invalid_setting() {
    let directory = tempdir().unwrap();
    let router = running_application(directory.path().join("devices.toml")).await;
    let mut light = json!({"id": "desk", "name": "Desk", "enabled": true, "output": 50});
    call_tool(&router, "add_light", light.clone())
        .await
        .unwrap();
    light["id"] = json!("shelf");

    let (status, body) = call_api(&router, "POST", "/api/v1/lights", &light.to_string()).await;
    let text = call_tool(&router, "add_light", light).await.unwrap_err();

    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(
        from_str::<Value>(&body).unwrap(),
        json!({
            "field": "output",
            "code": "taken",
            "message": "light \"shelf\": output 50 belongs to \"desk\"",
        })
    );
    assert_eq!(text, body);
}

#[tokio::test]
async fn failed_save_changes_nothing() {
    let directory = tempdir().unwrap();
    let router = running_application(directory.path().join("missing/devices.toml")).await;
    let light = json!({"id": "desk", "name": "Desk", "enabled": true, "output": 50});

    let (status, _) = call_api(&router, "POST", "/api/v1/lights", &light.to_string()).await;

    assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR);
    assert_eq!(lights(&router).await, json!([]));
}

#[rstest]
#[case::api(false)]
#[case::mcp(true)]
#[tokio::test]
async fn device_file_replaces_all_lights(#[case] use_mcp: bool) {
    let directory = tempdir().unwrap();
    let file = directory.path().join("devices.toml");
    let router = running_application(file.clone()).await;
    let uri = "/api/v1/devices.toml";
    for light in [
        json!({"id": "desk", "name": "Desk", "enabled": true, "output": 50, "note": "GU10\nnew"}),
        json!({"id": "hall", "name": "Hall", "enabled": true, "output": 51}),
        json!({"id": "lamp", "name": "Lamp", "enabled": true, "output": 52}),
    ] {
        call_tool(&router, "add_light", light).await.unwrap();
    }
    call_tool(&router, "set_light", json!({"id": "desk", "on": true}))
        .await
        .unwrap();

    let backup = if use_mcp {
        call_tool(&router, "get_device_file", json!({}))
            .await
            .unwrap()
    } else {
        call_api(&router, "GET", uri, "").await.1
    };
    assert_eq!(backup, read_to_string(&file).unwrap());
    // Changing one light at a time cannot swap outputs.
    let (kept, _) = backup.rsplit_once("[[lights]]").unwrap();
    let swapped = kept
        .replace("output = 50", "output = 0")
        .replace("output = 51", "output = 50")
        .replace("output = 0", "output = 51");
    if use_mcp {
        let arguments = json!({"contents": swapped});
        call_tool(&router, "replace_device_file", arguments)
            .await
            .unwrap();
    } else {
        let (status, _) = call_api(&router, "PUT", uri, &swapped).await;
        assert_eq!(status, StatusCode::NO_CONTENT);
    }

    for router in [&router, &running_application(file).await] {
        let lights = lights(router).await;
        let outputs: Vec<_> = lights
            .as_array()
            .unwrap()
            .iter()
            .map(|light| (light["id"].as_str().unwrap(), light["output"].as_u64()))
            .collect();
        assert_eq!(outputs, [("desk", Some(51)), ("hall", Some(50))]);
        assert_eq!(lights[0]["note"], "GU10\nnew");
    }
}

#[rstest]
#[case::syntax("[[lights]", "invalid device file: ")]
#[case::missing_field("[[lights]]\nid = \"desk\"", "invalid device file: ")]
#[case::other_file("[http]\nlisten = \"0.0.0.0:8080\"", "invalid device file: ")]
#[case::missing_output(
    "[[lights]]\nid = \"desk\"\nname = \"Desk\"\nenabled = true\noutput = 90",
    r#"{"field":"output","code":"missing","#
)]
#[tokio::test]
async fn invalid_device_file_changes_nothing(#[case] contents: &str, #[case] expected: &str) {
    let directory = tempdir().unwrap();
    let file = directory.path().join("devices.toml");
    let router = running_application(file.clone()).await;
    let light = json!({"id": "hall", "name": "Hall", "enabled": true, "output": 51});
    call_tool(&router, "add_light", light).await.unwrap();
    let previous = (lights(&router).await, read_to_string(&file).unwrap());

    let (status, body) = call_api(&router, "PUT", "/api/v1/devices.toml", contents).await;
    let arguments = json!({"contents": contents});
    let text = call_tool(&router, "replace_device_file", arguments)
        .await
        .unwrap_err();

    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert!(body.starts_with(expected), "{body}");
    assert_eq!(text, body);
    assert_eq!(
        (lights(&router).await, read_to_string(&file).unwrap()),
        previous
    );
}
