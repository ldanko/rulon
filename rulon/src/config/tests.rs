use kbus::{Module, ProcessRegion};
use rstest::rstest;
use tempfile::tempdir;

use super::*;

const DESK: &str = r#"
    [[lights]]
    id = "desk"
    name = "Desk"
    area = "Office"
    enabled = true
    output = 3
    input = 7
"#;

const MQTT: &str = r#"
    [controller]
    id = "pfc200"
    [mqtt]
    host = "ha"
    legacy_prefix = "pfc200/00:30:de:48:18:71"
"#;

#[test]
fn mqtt_is_optional_and_hides_the_password() {
    let with_login = format!("{MQTT}\nlogin = {{ username = 'rulon', password = 'secret' }}");

    let config = Config::parse(&with_login).unwrap();

    let debug = format!("{config:?}");
    assert!(debug.contains("rulon") && !debug.contains("secret"));
    let mqtt = config.mqtt.unwrap();
    assert_eq!(mqtt.port, 1883);
    assert_eq!(mqtt.login.unwrap().password.0, "secret");
    assert!(Config::parse("").unwrap().mqtt.is_none());
}

#[rstest]
#[case::misspelled_field("login = { username = 'rulon', pasword = '31415' }")]
#[case::unclosed_text("login = { username = 'rulon', password = '31415 }")]
fn configuration_error_hides_the_password(#[case] login: &str) {
    let result = Config::parse(&format!("{MQTT}{login}"));

    let error = format!("{:#}", result.unwrap_err());
    assert!(error.starts_with("line 7: "), "{error}");
    assert!(!error.contains("31415"), "{error}");
}

#[rstest]
#[case::empty_prefix("pfc200/00:30:de:48:18:71", "", "legacy_prefix")]
#[case::slash_after_prefix("pfc200/00:30:de:48:18:71", "pfc200/", "legacy_prefix")]
#[case::wildcard_in_prefix("pfc200/00:30:de:48:18:71", "pfc200/+", "legacy_prefix")]
#[case::slash_in_id("\"pfc200\"", "\"home/pfc200\"", "controller id")]
#[case::no_controller("[controller]\n    id = \"pfc200\"", "", "[controller]")]
fn mqtt_settings_are_checked(#[case] valid: &str, #[case] invalid: &str, #[case] expected: &str) {
    let contents = MQTT.replace(valid, invalid);

    let error = Config::parse(&contents).unwrap_err().to_string();

    assert!(error.contains(expected), "{error}");
}

/// Eight inputs and five outputs
fn rail() -> Rail {
    Rail::from_modules([Module {
        type_code: 0,
        inputs: ProcessRegion::new(0, 8),
        outputs: ProcessRegion::new(0, 5),
    }])
    .unwrap()
}

#[rstest]
#[case::shared_input("shelf", "Shelf", 2, 7, None)]
#[case::uppercase_id("Shelf", "Shelf", 2, 7, Some((Field::Id, Code::Invalid)))]
#[case::hyphen_in_id("top-shelf", "Shelf", 2, 7, Some((Field::Id, Code::Invalid)))]
#[case::double_underscore_in_id("top__shelf", "Shelf", 2, 7, Some((Field::Id, Code::Invalid)))]
#[case::duplicate_id("desk", "Shelf", 2, 7, Some((Field::Id, Code::Taken)))]
#[case::blank_name("shelf", " ", 2, 7, Some((Field::Name, Code::Invalid)))]
#[case::duplicate_output("shelf", "Shelf", 3, 7, Some((Field::Output, Code::Taken)))]
#[case::unknown_output("shelf", "Shelf", 5, 7, Some((Field::Output, Code::Missing)))]
#[case::unknown_input("shelf", "Shelf", 2, 8, Some((Field::Input, Code::Missing)))]
fn second_light_is_checked(
    #[case] id: &str,
    #[case] name: &str,
    #[case] output: usize,
    #[case] input: usize,
    #[case] expected_error: Option<(Field, Code)>,
) {
    let contents = format!(
        r#"{DESK}
        [[lights]]
        id = "{id}"
        name = "{name}"
        enabled = true
        output = {output}
        input = {input}"#
    );

    let result = DevicesConfig::parse(&contents, &rail());

    let error = result.err().map(|err| {
        let invalid: InvalidSetting = err.downcast().unwrap();
        (invalid.field, invalid.code)
    });
    assert_eq!(error, expected_error);
}

#[rstest]
#[case::integer("power_watts = 60", Ok(Some(60.0)))]
#[case::fraction("power_watts = 41.4", Ok(Some(41.4)))]
#[case::bulbs("power_watts = 12\npower_multiplier = 6", Ok(Some(72.0)))]
#[case::inexact_product("power_watts = 4.8\npower_multiplier = 3", Ok(Some(14.4)))]
#[case::no_power("", Ok(None))]
#[case::zero("power_watts = 0", Err(Field::PowerWatts))]
#[case::negative("power_watts = -5", Err(Field::PowerWatts))]
#[case::infinite("power_watts = inf", Err(Field::PowerWatts))]
#[case::not_a_number("power_watts = nan", Err(Field::PowerWatts))]
#[case::zero_multiplier("power_watts = 12\npower_multiplier = 0", Err(Field::PowerMultiplier))]
#[case::multiplier_without_power("power_multiplier = 6", Err(Field::PowerWatts))]
fn power_is_multiplied_and_checked(
    #[case] settings: &str,
    #[case] expected: Result<Option<f64>, Field>,
) {
    let result = DevicesConfig::parse(&format!("{DESK}{settings}"), &rail());

    let power = result
        .map(|devices| devices.lights[0].settings().total_power())
        .map_err(|err| err.downcast::<InvalidSetting>().unwrap().field);
    assert_eq!(power, expected);
}

#[rstest]
#[case::no_times("", None)]
#[case::validity("request_valid_minutes = 15", None)]
#[case::limit("max_on_minutes = 30\npause_minutes = 15", None)]
#[case::zero_validity("request_valid_minutes = 0", Some(Field::RequestValidMinutes))]
#[case::zero_limit("max_on_minutes = 0\npause_minutes = 15", Some(Field::MaxOnMinutes))]
#[case::zero_pause("max_on_minutes = 30\npause_minutes = 0", Some(Field::PauseMinutes))]
#[case::longest_times(
    "request_valid_minutes = 1380\nmax_on_minutes = 1380\npause_minutes = 1380",
    None
)]
#[case::too_long_validity("request_valid_minutes = 1381", Some(Field::RequestValidMinutes))]
#[case::too_long_limit("max_on_minutes = 1381\npause_minutes = 15", Some(Field::MaxOnMinutes))]
#[case::too_long_pause("max_on_minutes = 30\npause_minutes = 1381", Some(Field::PauseMinutes))]
#[case::limit_without_a_pause("max_on_minutes = 30", Some(Field::PauseMinutes))]
#[case::pause_without_a_limit("pause_minutes = 15", Some(Field::MaxOnMinutes))]
fn times_of_a_switch_are_checked(#[case] settings: &str, #[case] expected: Option<Field>) {
    let contents = format!(
        r#"
        [[switches]]
        id = "heating"
        name = "Heating"
        enabled = true
        output = 2
        {settings}"#
    );

    let result = DevicesConfig::parse(&contents, &rail());

    let field = result
        .err()
        .map(|err| err.downcast::<InvalidSetting>().unwrap().field);
    assert_eq!(field, expected);
}

/// A blind that opens on output 0, closes on output 1 and has slats and buttons.
const BLIND: &str = r#"
    [[covers]]
    id = "blind"
    name = "Blind"
    enabled = true
    output_open = 0
    output_close = 1
    travel_open_seconds = 41.5
    travel_close_seconds = 40
    travel_margin_seconds = 2
    tilt_open_seconds = 1.5
    tilt_close_seconds = 1.2
    input_open = 5
    input_close = 6
    hold_ms = 350
    direction_pause_ms = 700
"#;

#[rstest]
#[case::all_settings("", "", None)]
#[case::no_slats("tilt_open_seconds = 1.5\n    tilt_close_seconds = 1.2", "", None)]
#[case::no_margin("= 2", "= 0", None)]
#[case::unknown_open("output_open = 0", "output_open = 5", Some((Field::OutputOpen, Code::Missing)))]
#[case::unknown_close(
    "output_close = 1",
    "output_close = 5",
    Some((Field::OutputClose, Code::Missing))
)]
#[case::taken_open("output_open = 0", "output_open = 3", Some((Field::OutputOpen, Code::Taken)))]
#[case::taken_close(
    "output_close = 1",
    "output_close = 3",
    Some((Field::OutputClose, Code::Taken))
)]
#[case::equal_outputs(
    "output_close = 1",
    "output_close = 0",
    Some((Field::OutputClose, Code::Invalid))
)]
#[case::zero_travel("= 41.5", "= 0", Some((Field::TravelOpenSeconds, Code::Invalid)))]
#[case::negative_travel("= 40", "= -40", Some((Field::TravelCloseSeconds, Code::Invalid)))]
#[case::infinite_travel("= 40", "= inf", Some((Field::TravelCloseSeconds, Code::Invalid)))]
#[case::travel_is_not_a_number("= 40", "= nan", Some((Field::TravelCloseSeconds, Code::Invalid)))]
#[case::negative_margin("= 2", "= -2", Some((Field::TravelMarginSeconds, Code::Invalid)))]
#[case::only_opening_tilt(
    "tilt_close_seconds = 1.2",
    "",
    Some((Field::TiltCloseSeconds, Code::Invalid))
)]
#[case::only_closing_tilt(
    "tilt_open_seconds = 1.5",
    "",
    Some((Field::TiltOpenSeconds, Code::Invalid))
)]
#[case::zero_tilt("= 1.5", "= 0", Some((Field::TiltOpenSeconds, Code::Invalid)))]
#[case::tilt_equal_to_opening("= 1.5", "= 41.5", Some((Field::TiltOpenSeconds, Code::Invalid)))]
#[case::tilt_equal_to_closing("= 1.2", "= 40", Some((Field::TiltCloseSeconds, Code::Invalid)))]
#[case::no_buttons("input_open = 5\n    input_close = 6\n    hold_ms = 350", "", None)]
#[case::zero_hold("= 350", "= 0", None)]
#[case::shared_button("input_open = 5", "input_open = 7", None)]
#[case::only_closing_button("input_open = 5", "", Some((Field::InputOpen, Code::Invalid)))]
#[case::only_opening_button("input_close = 6", "", Some((Field::InputClose, Code::Invalid)))]
#[case::no_hold("hold_ms = 350", "", Some((Field::HoldMs, Code::Invalid)))]
#[case::equal_buttons(
    "input_close = 6",
    "input_close = 5",
    Some((Field::InputClose, Code::Invalid))
)]
#[case::unknown_opening_button("= 5", "= 8", Some((Field::InputOpen, Code::Missing)))]
#[case::unknown_closing_button("= 6", "= 8", Some((Field::InputClose, Code::Missing)))]
#[case::no_pause("= 700", "= 0", Some((Field::DirectionPauseMs, Code::Invalid)))]
fn cover_is_checked(
    #[case] valid: &str,
    #[case] replacement: &str,
    #[case] expected: Option<(Field, Code)>,
) {
    let contents = format!("{DESK}{}", BLIND.replace(valid, replacement));

    let result = DevicesConfig::parse(&contents, &rail());

    let error = result.err().map(|err| {
        let invalid: InvalidSetting = err.downcast().unwrap();
        (invalid.field, invalid.code)
    });
    assert_eq!(error, expected);
}

#[rstest]
#[case::travel("travel_open_seconds = 41.5")]
#[case::margin("travel_margin_seconds = 2")]
#[case::pause("direction_pause_ms = 700")]
fn times_of_a_cover_have_no_default(#[case] setting: &str) {
    let (name, _) = setting.split_once(' ').unwrap();

    let result = DevicesConfig::parse(&BLIND.replace(setting, ""), &rail());

    let error = result.unwrap_err().to_string();
    assert!(
        error.contains(&format!("missing field `{name}`")),
        "{error}"
    );
}

#[test]
fn second_cover_cannot_take_either_output() {
    for output in [0, 1] {
        let second = BLIND
            .replace("\"blind\"", "\"shutter\"")
            .replace("output_open = 0", "output_open = 2")
            .replace("output_close = 1", &format!("output_close = {output}"));

        let result = DevicesConfig::parse(&format!("{BLIND}{second}"), &rail());

        let error: InvalidSetting = result.unwrap_err().downcast().unwrap();
        assert_eq!((error.field, error.code), (Field::OutputClose, Code::Taken));
    }
}

#[test]
fn saved_devices_replace_the_file() {
    let directory = tempdir().unwrap();
    let path = directory.path().join("devices.toml");
    fs::write(&path, "previous contents").unwrap();
    let mut devices = DevicesConfig::parse(DESK, &rail()).unwrap();
    devices.lights.push(LightConfig {
        id: "shelf".to_owned(),
        name: "Półka \"górna\"".to_owned(),
        area: None,
        enabled: true,
        output: 0,
        input: None,
        max_outage_minutes: None,
        power_watts: None,
        power_multiplier: None,
        note: Some("Żarówki \"GU10\"\n\n\tprzewód '''7''' \"\"\" C:\\x".to_owned()),
    });

    devices.switches.push(SwitchConfig {
        id: "heating".to_owned(),
        name: "Ogrzewanie".to_owned(),
        area: Some("Gabinet".to_owned()),
        enabled: true,
        output: 1,
        request_valid_minutes: Some(15),
        max_on_minutes: Some(30),
        pause_minutes: Some(15),
        power_watts: Some(1010.0),
        power_multiplier: None,
        note: None,
    });

    // Outputs of the cover would collide with the other devices.
    let blind = BLIND
        .replace("output_open = 0", "output_open = 2")
        .replace("output_close = 1", "output_close = 4");
    devices.covers = toml::from_str::<DevicesConfig>(&blind).unwrap().covers;

    devices.save(&path).unwrap();

    assert_eq!(DevicesConfig::load(&path, &rail()).unwrap(), devices);
}

#[test]
fn buttons_of_a_cover_are_used_inputs() {
    let devices = DevicesConfig::parse(&BLIND.replace("true", "false"), &rail()).unwrap();

    let used: Vec<_> = (0..8).filter(|&input| devices.uses_input(input)).collect();

    assert_eq!(used, [5, 6]);
}
