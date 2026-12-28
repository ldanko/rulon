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

/// Eight inputs and four outputs
fn rail() -> Rail {
    Rail::from_modules([Module {
        type_code: 0,
        inputs: ProcessRegion::new(0, 8),
        outputs: ProcessRegion::new(0, 4),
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
#[case::unknown_output("shelf", "Shelf", 4, 7, Some((Field::Output, Code::Missing)))]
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

    devices.save(&path).unwrap();

    assert_eq!(DevicesConfig::load(&path, &rail()).unwrap(), devices);
}
