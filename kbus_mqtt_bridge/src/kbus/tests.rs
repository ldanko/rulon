use tokio::{sync::mpsc::unbounded_channel, time::timeout};

use super::*;

#[tokio::test]
async fn test_kbus_event_processing() {
    let (input_tx, mut input_rx) = unbounded_channel();
    let (output_tx, output_rx) = unbounded_channel();
    let cancellation = CancellationToken::new();
    let (mut bus, controller) = simulated_bus().unwrap();
    let (observed_tx, mut observed_rx) = unbounded_channel();
    bus.on_cycle(move |image| {
        if image.outputs().read_bit(89).unwrap() {
            observed_tx.send(()).unwrap();
        }
    })
    .unwrap();

    // Exercise both a full byte and the final partial byte.
    controller.set_input_bit(5, true).unwrap();
    controller.set_input_bit(89, true).unwrap();
    let task = tokio::spawn(kbus_loop(bus, input_tx, output_rx, cancellation.clone()));

    timeout(Duration::from_secs(2), async {
        for channel in [5, 89] {
            let event = input_rx.recv().await.unwrap();
            assert_eq!(event.channel, channel);
            assert!(event.value);
        }
        output_tx
            .send(KBusEvent {
                channel: 89,
                value: true,
            })
            .unwrap();
        observed_rx.recv().await.unwrap();
        assert!(controller.get_output_bit(89).unwrap());
        cancellation.cancel();
        task.await.unwrap().unwrap();
    })
    .await
    .unwrap();
}
