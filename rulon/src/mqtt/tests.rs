use std::{path::PathBuf, sync::Arc};

use kbus::{ProcessData, Rail};
use rstest::rstest;
use tokio::sync::mpsc::unbounded_channel;

use super::*;
use crate::{
    config::DevicesConfig,
    devices::{
        covers::{CoverAction, Covers},
        switches::Switches,
    },
    kbus::{Command, Snapshot},
};

const DEVICES: &str = r#"
    [[lights]]
    id = "main"
    name = "Main"
    enabled = true
    output = 0

    [[switches]]
    id = "heating"
    name = "Heating"
    enabled = true
    output = 1

    [[covers]]
    id = "main"
    name = "Main"
    enabled = true
    output_open = 2
    output_close = 3
    travel_open_seconds = 40
    travel_close_seconds = 40
    travel_margin_seconds = 1
    direction_pause_ms = 700
"#;

/// Commands for a switch never override its pause.
#[rstest]
#[case::light("light/main", "ON", Some(Command::SetLight { id: "main".to_owned(), on: true }))]
#[case::switch_on("switch/heating", "ON", Some(Command::SetSwitch {
    id: "heating".to_owned(),
    request: SwitchRequest::On { override_pause: false },
}))]
#[case::switch_off("switch/heating", "OFF", Some(Command::SetSwitch {
    id: "heating".to_owned(),
    request: SwitchRequest::Off,
}))]
#[case::cover_open("cover/main", "OPEN", Some(Command::ControlCover {
    id: "main".to_owned(),
    action: CoverAction::Open,
}))]
#[case::cover_stop("cover/main", "STOP", Some(Command::ControlCover {
    id: "main".to_owned(),
    action: CoverAction::Stop,
}))]
#[case::invalid_payload("switch/heating", "on", None)]
#[case::payload_of_another_class("cover/main", "ON", None)]
#[case::id_of_another_class("switch/main", "ON", None)]
#[case::unknown_class("fan/main", "ON", None)]
#[tokio::test]
async fn message_controls_the_device_from_its_topic(
    #[case] device: &str,
    #[case] payload: &str,
    #[case] expected: Option<Command>,
) {
    let devices: DevicesConfig = toml::from_str(DEVICES).unwrap();
    let (command_tx, mut commands) = unbounded_channel();
    let (snapshot_tx, snapshots) = unbounded_channel();
    let snapshot = Snapshot {
        inputs: ProcessData::default(),
        outputs: ProcessData::default(),
        switches: Switches::new(&devices.switches),
        covers: Covers::new(&devices.covers),
        devices: Arc::new(devices),
    };
    snapshot_tx.send(snapshot).unwrap();
    let rail = Rail::from_modules([]).unwrap();
    let app = App::start(rail, PathBuf::new(), command_tx, snapshots)
        .await
        .unwrap();
    let topic = format!("rulon/{device}/set");

    let result = execute(
        &app,
        &Topics::new("rulon"),
        "old",
        &topic,
        payload.as_bytes(),
    );

    assert_eq!(result.is_ok(), expected.is_some());
    assert_eq!(commands.try_recv().ok(), expected);
}
