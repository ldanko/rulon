use rstest::rstest;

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
#[case::light("rulon_light_office_main", Some(("light", "office_main")))]
#[case::unknown_class("rulon_robot_office_main", None)]
#[case::other_controller("pfc200_light_office_main", None)]
#[case::controller_with_a_longer_name("rulon_garage_light_office_main", None)]
#[case::other_program("0x00158d0001", None)]
fn only_own_devices_are_found_by_discovery(
    #[case] object_id: &str,
    #[case] expected: Option<(&str, &str)>,
) {
    let topic = format!("homeassistant/device/{object_id}/config");

    let result = Topics::new("rulon").parse_discovery(&topic);

    assert_eq!(result, expected);
}
