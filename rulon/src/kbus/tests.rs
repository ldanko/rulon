use rstest::rstest;
use tokio::{sync::mpsc::unbounded_channel, time::timeout};

use super::*;
use crate::config::{CoverConfig, DevicesConfig, LightConfig, SwitchConfig};

const PRESS: Command = Command::SetInput {
    number: 13,
    value: true,
};
const RELEASE: Command = Command::SetInput {
    number: 13,
    value: false,
};
#[tokio::test]
async fn last_change_of_an_input_wins() {
    let (command_tx, command_rx) = unbounded_channel();
    let (snapshot_tx, mut snapshots) = unbounded_channel();
    let cancellation = CancellationToken::new();
    let (bus, controller) = KBus::simulated(simulated_rail().unwrap());
    let done = spawn(
        bus,
        Devices::new(Arc::default()),
        command_rx,
        snapshot_tx,
        cancellation.clone(),
    )
    .unwrap();

    timeout(Duration::from_secs(2), async {
        let mut inputs_on = async || {
            let snapshot = snapshots.recv().await.unwrap();
            snapshot.inputs.iter_ones().collect::<Vec<_>>()
        };
        let request = |number, value| {
            command_tx
                .send(Command::SetInput { number, value })
                .unwrap();
        };
        assert!(inputs_on().await.is_empty());

        controller.set_input_bit(89, true).unwrap();
        assert_eq!(inputs_on().await, [89]);

        // The bus still reports the input as on.
        request(89, false);
        assert!(inputs_on().await.is_empty());
        request(5, true);
        assert_eq!(inputs_on().await, [5]);

        controller.set_input_bit(5, true).unwrap();
        controller.set_input_bit(89, false).unwrap();
        controller.set_input_bit(0, true).unwrap();
        assert_eq!(inputs_on().await, [0, 5]);

        // Both requests may run in the same cycle.
        request(7, true);
        request(7, false);
        assert_eq!(inputs_on().await, [0, 5, 7]);
        assert_eq!(inputs_on().await, [0, 5]);

        cancellation.cancel();
        done.await.unwrap().unwrap();
    })
    .await
    .unwrap();
}

/// Creates a light with the given identifier on an output.
fn light(id: &str, output: usize, input: Option<usize>) -> LightConfig {
    LightConfig {
        id: id.to_owned(),
        name: id.to_owned(),
        area: None,
        enabled: true,
        output,
        input,
        max_outage_minutes: None,
        power_watts: None,
        power_multiplier: None,
        note: None,
    }
}

#[tokio::test]
async fn output_of_a_device_ignores_requests_for_free_outputs() {
    let set = |number, value| Command::SetFreeOutput { number, value };
    let replace = |lights| {
        let config = Arc::new(DevicesConfig {
            lights,
            switches: vec![SwitchConfig {
                id: "heating".to_owned(),
                name: "Heating".to_owned(),
                area: None,
                enabled: true,
                output: 4,
                request_valid_minutes: None,
                max_on_minutes: None,
                pause_minutes: None,
                power_watts: None,
                power_multiplier: None,
                note: None,
            }],
            covers: vec![CoverConfig {
                id: "blind".to_owned(),
                name: "Blind".to_owned(),
                area: None,
                enabled: true,
                output_open: 5,
                output_close: 6,
                travel_open_seconds: 30.0,
                travel_close_seconds: 30.0,
                travel_margin_seconds: 2.0,
                tilt_open_seconds: None,
                tilt_close_seconds: None,
                input_open: None,
                input_close: None,
                hold_ms: None,
                direction_pause_ms: 600,
                note: None,
            }],
        });
        Command::ReplaceDevices(Devices::new(config))
    };
    let turn_on = |id: &str| Command::SetLight {
        id: id.to_owned(),
        on: true,
    };
    let turn_on_heating = Command::SetSwitch {
        id: "heating".to_owned(),
        request: SwitchRequest::On {
            override_pause: false,
        },
    };
    let open_blind = Command::ControlCover {
        id: "blind".to_owned(),
        action: CoverAction::Open,
    };
    // Each step runs in a separate cycle. Commands in one step run in order.
    let steps = [
        (vec![set(1, true), set(2, true), set(90, true)], vec![1, 2]),
        // The last requests were sent before the devices, but run after them.
        (
            vec![
                set(1, false),
                replace(vec![light("desk", 1, None)]),
                set(1, true),
                set(4, true),
                set(5, true),
                set(6, true),
            ],
            vec![2],
        ),
        (vec![turn_on("desk"), turn_on_heating], vec![1, 2, 4]),
        // The cover starts after its pause.
        (vec![open_blind], vec![1, 2, 4, 5]),
        (
            vec![
                set(1, false),
                set(4, false),
                set(5, false),
                set(6, true),
                set(3, true),
            ],
            vec![1, 2, 3, 4, 5],
        ),
        (vec![Command::TurnOffFreeOutputs], vec![1, 4, 5]),
    ];
    let (command_tx, command_rx) = unbounded_channel();
    let (snapshot_tx, mut snapshots) = unbounded_channel();
    let (mut bus, _controller) = KBus::simulated(simulated_rail().unwrap());
    let (history_tx, mut history) = unbounded_channel();
    bus.on_cycle(move |image| {
        let _ = history_tx.send(image.outputs().iter_ones().collect::<Vec<_>>());
    })
    .unwrap();
    let _done = spawn(
        bus,
        Devices::new(Arc::default()),
        command_rx,
        snapshot_tx,
        CancellationToken::new(),
    )
    .unwrap();
    snapshots.recv().await.unwrap();

    let mut expected = vec![vec![]];
    for (commands, outputs) in steps {
        for command in commands {
            command_tx.send(command).unwrap();
        }
        timeout(Duration::from_secs(2), async {
            while snapshots
                .recv()
                .await
                .unwrap()
                .outputs
                .iter_ones()
                .ne(outputs.iter().copied())
            {}
        })
        .await
        .unwrap();
        expected.push(outputs);
    }

    let mut transferred = Vec::new();
    timeout(Duration::from_secs(2), async {
        while transferred.len() < expected.len() {
            let outputs = history.recv().await.unwrap();
            if transferred.last() != Some(&outputs) {
                transferred.push(outputs);
            }
        }
    })
    .await
    .unwrap();
    assert_eq!(transferred, expected);
}

fn off() -> Command {
    Command::SetLight {
        id: "desk".to_owned(),
        on: false,
    }
}

#[rstest]
#[case::press_then_off(&[PRESS, RELEASE, off()], false)]
#[case::off_then_press(&[off(), PRESS, RELEASE], true)]
#[tokio::test]
async fn button_and_commands_apply_in_order(#[case] commands: &[Command], #[case] expected: bool) {
    const LAST: usize = 89;
    let devices = DevicesConfig {
        lights: vec![LightConfig {
            id: "desk".to_owned(),
            name: "Desk".to_owned(),
            area: None,
            enabled: true,
            output: 50,
            input: Some(13),
            max_outage_minutes: None,
            power_watts: None,
            power_multiplier: None,
            note: None,
        }],
        ..DevicesConfig::default()
    };
    let (command_tx, command_rx) = unbounded_channel();
    let (snapshot_tx, mut snapshots) = unbounded_channel();
    let (bus, _controller) = KBus::simulated(simulated_rail().unwrap());
    let _done = spawn(
        bus,
        Devices::new(Arc::new(devices)),
        command_rx,
        snapshot_tx,
        CancellationToken::new(),
    )
    .unwrap();

    for command in commands {
        command_tx.send(command.clone()).unwrap();
    }
    command_tx
        .send(Command::SetInput {
            number: LAST,
            value: true,
        })
        .unwrap();
    let outputs = timeout(Duration::from_secs(2), async {
        loop {
            let snapshot = snapshots.recv().await.unwrap();
            if snapshot.inputs[LAST] {
                break snapshot.outputs;
            }
        }
    })
    .await
    .unwrap();

    assert_eq!(outputs[50], expected);
}
