use std::time::Duration;

use kbus::bitvec::prelude::*;
use tokio::{pin, sync::mpsc::unbounded_channel, time::timeout};

use super::*;
use crate::devices::{covers::Covers, switches::Switches};

/// Creates a state in which only one input is on.
fn snapshot(input: usize) -> Snapshot {
    let mut inputs = bitbox![u8, Lsb0; 0; 8];
    inputs.set(input, true);
    Snapshot {
        inputs,
        outputs: ProcessData::default(),
        devices: Arc::default(),
        switches: Switches::default(),
        covers: Covers::default(),
    }
}

#[tokio::test]
async fn snapshots_start_with_the_current_state_and_skip_nothing() {
    let (command_tx, _commands) = unbounded_channel();
    let (snapshot_tx, snapshots) = unbounded_channel();
    snapshot_tx.send(snapshot(0)).unwrap();
    let rail = Rail::from_modules([]).unwrap();
    let app = App::start(rail, PathBuf::new(), command_tx, snapshots)
        .await
        .unwrap();
    // Reads the snapshots up to the one with input `last`.
    let read_until = async |app: &App, last| {
        let snapshots = app.snapshots();
        for input in 1..=last {
            snapshot_tx.send(snapshot(input)).unwrap();
        }
        pin!(snapshots);
        let mut received = Vec::new();
        while received.last() != Some(&last) {
            let next = timeout(Duration::from_secs(2), snapshots.next());
            received.extend(next.await.unwrap().unwrap().inputs.iter_ones());
        }
        received
    };

    let first = read_until(&app, 5).await;
    let second = read_until(&app, 2).await;

    assert_eq!(first, [0, 1, 2, 3, 4, 5]);
    // A later receiver does not get the states from before.
    assert_eq!(second, [5, 1, 2]);
}
