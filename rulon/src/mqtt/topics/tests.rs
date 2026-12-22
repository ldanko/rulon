use rstest::rstest;
use serde_json::json;

use super::*;

#[rstest]
#[case::light("rulon/light/office_main/set", Some(("light", "office_main")))]
#[case::state("rulon/light/office_main/state", None)]
#[case::other_controller("rulon2/light/office_main/set", None)]
fn command_topic_contains_the_device(#[case] topic: &str, #[case] expected: Option<(&str, &str)>) {
    let result = Topics::new("rulon").parse_command(topic);

    assert_eq!(result, expected);
}

#[rstest]
#[case::own_light("rulon_light_office_main", "rulon/light/office_main", true)]
#[case::own_light_named_like_a_class(
    "rulon_light_light_kitchen",
    "rulon/light/light_kitchen",
    true
)]
#[case::controller_named_like_a_class(
    "rulon_light_light_kitchen",
    "rulon_light/light/kitchen",
    false
)]
#[case::controller_with_a_longer_name("rulon_garage_light_desk", "rulon_garage/light/desk", false)]
#[case::other_controller("pfc200_light_desk", "pfc200/light/desk", false)]
#[case::other_program("0x00158d0001", "zigbee2mqtt/desk", false)]
fn only_own_devices_are_found_by_discovery(
    #[case] object_id: &str,
    #[case] device_topic: &str,
    #[case] expected: bool,
) {
    let topic = format!("homeassistant/device/{object_id}/config");
    let controller = device_topic.split('/').next().unwrap();
    let description = json!({
        "availability": [
            { "topic": format!("{controller}/status") },
            { "topic": format!("{device_topic}/availability") },
        ],
    });

    let result = Topics::new("rulon").parse_discovery(&topic, description.to_string().as_bytes());

    let availability = result.map(|device| device.availability);
    assert_eq!(
        availability,
        expected.then(|| format!("{device_topic}/availability"))
    );
}

#[rstest]
#[case::removed("")]
#[case::not_json("offline")]
#[case::no_availability(r#"{"device": {"identifiers": "rulon_light_desk"}}"#)]
fn message_without_own_topics_is_not_a_device(#[case] description: &str) {
    let topic = "homeassistant/device/rulon_light_desk/config";

    let result = Topics::new("rulon").parse_discovery(topic, description.as_bytes());

    assert_eq!(result, None);
}
