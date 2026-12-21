use tokio::{sync::mpsc::unbounded_channel, time::timeout};

use super::*;

const TEST_TIMEOUT: Duration = Duration::from_secs(2);

const fn event(channel: u16, value: bool) -> KBusEvent {
    KBusEvent { channel, value }
}

#[tokio::test]
async fn test_kbus_event_processing() {
    let (input_tx, mut input_rx) = unbounded_channel();
    let (output_tx, output_rx) = unbounded_channel();
    let cancellation = CancellationToken::new();
    let (mut bus, controller) = simulated_bus().unwrap();
    let (observed_tx, mut observed_rx) = unbounded_channel();
    bus.on_cycle(move |image| {
        if image.outputs()[89] {
            observed_tx.send(()).unwrap();
        }
    })
    .unwrap();

    // Exercise both a full byte and the final partial byte.
    controller.set_input_bit(5, true).unwrap();
    controller.set_input_bit(89, true).unwrap();
    let done = spawn_kbus(bus, input_tx, output_rx, cancellation.clone()).unwrap();

    timeout(TEST_TIMEOUT, async {
        for channel in [5, 89] {
            let event = input_rx.recv().await.unwrap();
            assert_eq!(event.channel, channel);
            assert!(event.value);
        }
        output_tx.send(event(89, true)).unwrap();
        observed_rx.recv().await.unwrap();
        assert!(controller.get_output_bit(89).unwrap());
        cancellation.cancel();
        done.await.unwrap().unwrap();
    })
    .await
    .unwrap();
}

#[test]
fn next_cycle_keeps_period() {
    let t0 = Instant::now();
    let ms = Duration::from_millis;
    let us = Duration::from_micros;

    assert_eq!(next_cycle(t0, t0 + ms(2)), (t0 + ms(10), ms(8)));
    assert_eq!(next_cycle(t0, t0 + us(9500)), (t0 + ms(10), us(500)));
    // A late cycle is followed at once by one cycle, not a catch-up burst.
    assert_eq!(next_cycle(t0, t0 + ms(35)), (t0 + ms(35), Duration::ZERO));
}

#[tokio::test]
async fn panic_cancels_the_application() {
    let (input_tx, _input_rx) = unbounded_channel();
    let (_output_tx, output_rx) = unbounded_channel();
    let cancellation = CancellationToken::new();

    let (mut bus, _controller) = simulated_bus().unwrap();
    bus.on_cycle(|_| panic!("expected test panic")).unwrap();

    let done = spawn_kbus(bus, input_tx, output_rx, cancellation.clone()).unwrap();

    timeout(TEST_TIMEOUT, done).await.unwrap().unwrap_err();
    timeout(TEST_TIMEOUT, cancellation.cancelled())
        .await
        .unwrap();
}
