use rstest::rstest;
use tokio::{sync::mpsc::unbounded_channel, time::timeout};

use super::*;
use crate::config::{DevicesConfig, LightConfig};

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

        cancellation.cancel();
        done.await.unwrap().unwrap();
    })
    .await
    .unwrap();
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
            output: 50,
            input: Some(13),
        }],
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
