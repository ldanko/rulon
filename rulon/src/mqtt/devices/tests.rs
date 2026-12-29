use rstest::rstest;
use serde_json::Value;

use super::*;
use crate::config::Outputs;

fn device(class: &'static str) -> DeviceSettings<'static> {
    DeviceSettings {
        class,
        id: "office_main",
        name: "Główne",
        area: Some("Gabinet"),
        enabled: true,
        outputs: Outputs::Single(50),
        power_watts: None,
        power_multiplier: None,
        note: None,
    }
}

#[rstest]
#[case::on(b"ON", Some(true))]
#[case::off(b"OFF", Some(false))]
#[case::toggle(b"TOGGLE", None)]
#[case::other_case(b"on", None)]
#[case::empty(b"", None)]
fn command_requests_one_of_two_states(#[case] payload: &[u8], #[case] expected: Option<bool>) {
    let result = parse_state(payload);

    assert_eq!(result, expected);
}

#[rstest]
#[case::light(
    "light",
    json!({
        "platform": "light",
        "unique_id": "rulon_light_office_main",
        "default_entity_id": "light.office_main",
        "name": null,
        "command_topic": "rulon/light/office_main/set",
        "state_topic": "rulon/light/office_main/state",
        "payload_on": "ON",
        "payload_off": "OFF",
    })
)]
#[case::switch(
    "switch",
    json!({
        "platform": "switch",
        "unique_id": "rulon_switch_office_main",
        "default_entity_id": "switch.office_main",
        "name": null,
        "command_topic": "rulon/switch/office_main/set",
        "state_topic": "rulon/switch/office_main/state",
        "payload_on": "ON",
        "payload_off": "OFF",
    })
)]
fn discovery_describes_the_device(#[case] class: &'static str, #[case] expected: Value) {
    let (topic, payload) = messages(&Topics::new("rulon"), &device(class), false)
        .next()
        .unwrap();

    let discovery: Value = serde_json::from_str(&payload).unwrap();
    let unique_id = format!("rulon_{class}_office_main");
    assert_eq!(topic, format!("homeassistant/device/{unique_id}/config"));
    assert_eq!(
        discovery["device"],
        json!({
            "identifiers": unique_id,
            "name": "Główne",
            "suggested_area": "Gabinet",
        })
    );
    assert_eq!(discovery["components"][class], expected);
    assert_eq!(
        discovery["availability"],
        json!([
            { "topic": "rulon/status" },
            { "topic": format!("rulon/{class}/office_main/availability") },
        ])
    );
}

#[rstest]
#[case::light("light")]
#[case::switch("switch")]
fn published_device_is_recognized_later(#[case] class: &'static str) {
    let topics = Topics::new("rulon");
    let (topic, payload) = messages(&topics, &device(class), false).next().unwrap();

    let result = topics.parse_discovery(&topic, payload.as_bytes());

    assert_eq!(result, Some(topics.device(class, "office_main")));
}

#[rstest]
#[case::on(true, true, "online", "ON")]
#[case::off(true, false, "online", "OFF")]
#[case::disabled(false, false, "offline", "OFF")]
fn messages_contain_the_availability_and_the_state(
    #[case] enabled: bool,
    #[case] on: bool,
    #[case] availability: &str,
    #[case] state: &str,
) {
    let mut device = device("light");
    device.enabled = enabled;

    let messages: Vec<_> = messages(&Topics::new("rulon"), &device, on)
        .skip(1)
        .collect();

    let message = |name, payload: &str| {
        (
            format!("rulon/light/office_main/{name}"),
            payload.to_owned(),
        )
    };
    assert_eq!(
        messages,
        [
            message("availability", availability),
            message("state", state)
        ]
    );
}

#[rstest]
#[case::light_on("light", true, "41.4")]
#[case::light_off("light", false, "0")]
#[case::switch_on("switch", true, "41.4")]
fn device_with_known_power_has_a_sensor(
    #[case] class: &'static str,
    #[case] on: bool,
    #[case] expected_power: &str,
) {
    let mut device = device(class);
    device.power_watts = Some(41.4);

    let messages: Vec<_> = messages(&Topics::new("rulon"), &device, on).collect();

    let discovery: Value = serde_json::from_str(&messages[0].1).unwrap();
    let power_topic = format!("rulon/{class}/office_main/power");
    assert_eq!(
        discovery["components"]["power"],
        json!({
            "platform": "sensor",
            "unique_id": format!("rulon_{class}_office_main_power"),
            "default_entity_id": format!("sensor.{class}_office_main_power"),
            "device_class": "power",
            "state_class": "measurement",
            "unit_of_measurement": "W",
            "state_topic": power_topic,
        })
    );
    let power = (power_topic, expected_power.to_owned());
    assert_eq!(messages.last(), Some(&power));
}

#[test]
fn device_without_power_removes_its_sensor() {
    let (_, payload) = messages(&Topics::new("rulon"), &device("light"), false)
        .next()
        .unwrap();

    let discovery: Value = serde_json::from_str(&payload).unwrap();
    assert_eq!(
        discovery["components"]["power"],
        json!({ "platform": "sensor" })
    );
}
