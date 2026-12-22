use kbus::{Module, ProcessRegion};
use rstest::rstest;
use tempfile::tempdir;

use super::*;

const DESK: &str = r#"
    [[lights]]
    id = "desk"
    name = "Desk"
    area = "Office"
    output = 3
    input = 7
"#;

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
        output: 0,
        input: None,
    });

    devices.save(&path).unwrap();

    assert_eq!(DevicesConfig::load(&path, &rail()).unwrap(), devices);
}
