use tokio::{sync::mpsc::unbounded_channel, time::timeout};

use super::*;

#[tokio::test]
async fn last_change_of_an_input_wins() {
    let (input_tx, input_rx) = unbounded_channel();
    let (snapshot_tx, mut snapshots) = unbounded_channel();
    let cancellation = CancellationToken::new();
    let (bus, controller) = KBus::simulated(simulated_rail().unwrap());
    let done = spawn(bus, input_rx, snapshot_tx, cancellation.clone()).unwrap();

    timeout(Duration::from_secs(2), async {
        let mut inputs_on = async || {
            let snapshot = snapshots.recv().await.unwrap();
            snapshot.inputs.iter_ones().collect::<Vec<_>>()
        };
        let request = |number, value| input_tx.send(InputChange { number, value }).unwrap();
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
