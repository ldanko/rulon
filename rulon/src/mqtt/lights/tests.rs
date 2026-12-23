use rstest::rstest;
use serde_json::Value;

use super::*;
use crate::config::LightConfig;

fn light() -> LightState {
    LightState {
        config: LightConfig {
            id: "office_main".to_owned(),
            name: "Główne".to_owned(),
            area: Some("Gabinet".to_owned()),
            enabled: true,
            output: 50,
            input: None,
            max_outage_minutes: None,
            power_watts: None,
            power_multiplier: None,
            note: None,
        },
        on: false,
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

#[test]
fn discovery_describes_the_light() {
    let (topic, payload) = messages(&Topics::new("rulon"), &light()).next().unwrap();

    let discovery: Value = serde_json::from_str(&payload).unwrap();
    assert_eq!(topic, "homeassistant/device/rulon_light_office_main/config");
    assert_eq!(
        discovery["device"],
        json!({
            "identifiers": "rulon_light_office_main",
            "name": "Główne",
            "suggested_area": "Gabinet",
        })
    );
    assert_eq!(
        discovery["components"]["light"],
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
    );
    assert_eq!(
        discovery["availability"],
        json!([
            { "topic": "rulon/status" },
            { "topic": "rulon/light/office_main/availability" },
        ])
    );
}

#[test]
fn published_light_is_recognized_later() {
    let topics = Topics::new("rulon");
    let (topic, payload) = messages(&topics, &light()).next().unwrap();

    let result = topics.parse_discovery(&topic, payload.as_bytes());

    assert_eq!(result, Some(topics.device(CLASS, "office_main")));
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
    let mut light = light();
    light.config.enabled = enabled;
    light.on = on;

    let messages: Vec<_> = messages(&Topics::new("rulon"), &light).skip(1).collect();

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
#[case::on(true, "41.4")]
#[case::off(false, "0")]
fn light_with_known_power_has_a_sensor(#[case] on: bool, #[case] expected_power: &str) {
    let mut light = light();
    light.config.power_watts = Some(41.4);
    light.on = on;

    let messages: Vec<_> = messages(&Topics::new("rulon"), &light).collect();

    let discovery: Value = serde_json::from_str(&messages[0].1).unwrap();
    assert_eq!(
        discovery["components"]["power"],
        json!({
            "platform": "sensor",
            "unique_id": "rulon_light_office_main_power",
            "default_entity_id": "sensor.light_office_main_power",
            "device_class": "power",
            "state_class": "measurement",
            "unit_of_measurement": "W",
            "state_topic": "rulon/light/office_main/power",
        })
    );
    let power = (
        "rulon/light/office_main/power".to_owned(),
        expected_power.to_owned(),
    );
    assert_eq!(messages.last(), Some(&power));
}

#[test]
fn light_without_power_removes_its_sensor() {
    let (_, payload) = messages(&Topics::new("rulon"), &light()).next().unwrap();

    let discovery: Value = serde_json::from_str(&payload).unwrap();
    assert_eq!(
        discovery["components"]["power"],
        json!({ "platform": "sensor" })
    );
}
