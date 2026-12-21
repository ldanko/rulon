use kbus::{Module, ProcessRegion};
use rstest::rstest;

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
#[case::shared_input("shelf", 2, 7, None)]
#[case::duplicate_id("desk", 2, 7, Some("defined twice"))]
#[case::duplicate_output("shelf", 3, 7, Some("belongs to another device"))]
#[case::unknown_output("shelf", 4, 7, Some("output 4, which does not exist"))]
#[case::unknown_input("shelf", 2, 8, Some("input 8, which does not exist"))]
fn second_light_is_checked(
    #[case] id: &str,
    #[case] output: usize,
    #[case] input: usize,
    #[case] expected_error: Option<&str>,
) {
    let contents = format!(
        r#"{DESK}
        [[lights]]
        id = "{id}"
        name = "Shelf"
        output = {output}
        input = {input}"#
    );

    let result = DevicesConfig::parse(&contents, &rail());

    match expected_error {
        Some(expected) => assert!(result.unwrap_err().to_string().contains(expected)),
        None => assert_eq!(result.unwrap().lights.len(), 2),
    }
}
