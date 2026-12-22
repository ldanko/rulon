use std::time::Duration;

use flume::Receiver;
use rumqttc::v5::Request;
use tokio::time::timeout;

use super::*;

/// A publisher whose messages stay in a queue instead of going to a broker.
struct Fixture {
    publisher: RetainedPublisher,
    requests: Receiver<Request>,
    known: BTreeSet<String>,
}

impl Fixture {
    /// Creates a publisher that has already sent these messages.
    async fn new(messages: &[(&str, &str)]) -> Fixture {
        let (request_tx, requests) = flume::unbounded();
        let mut fixture = Fixture {
            publisher: RetainedPublisher::new(AsyncClient::from_senders(request_tx)),
            requests,
            known: BTreeSet::new(),
        };
        fixture.publish_all(messages).await;
        fixture
    }

    /// Publishes all current messages and returns those that were really sent.
    async fn publish_all(&mut self, current: &[(&str, &str)]) -> Vec<(String, String)> {
        let current = current
            .iter()
            .map(|&(topic, payload)| (topic.to_owned(), payload.to_owned()));
        self.publisher
            .publish_all(current, &mut self.known)
            .await
            .unwrap();
        self.requests
            .drain()
            .map(|request| {
                let Request::Publish(message) = request else {
                    panic!("unexpected request {request:?}");
                };
                assert!(message.retain);
                let text = |bytes: &[u8]| str::from_utf8(bytes).unwrap().to_owned();
                (text(&message.topic), text(&message.payload))
            })
            .collect()
    }
}

fn message(topic: &str, payload: &str) -> (String, String) {
    (topic.to_owned(), payload.to_owned())
}

#[tokio::test]
async fn only_changes_are_sent() {
    let mut fixture = Fixture::new(&[("a", "1"), ("b", "1")]).await;

    let unchanged = fixture.publish_all(&[("a", "1"), ("b", "1")]).await;
    let changed = fixture.publish_all(&[("a", "1"), ("b", "2")]).await;

    assert_eq!(unchanged, []);
    assert_eq!(changed, [message("b", "2")]);
}

#[tokio::test]
async fn removals_come_before_new_messages() {
    let mut fixture = Fixture::new(&[("b", "1")]).await;

    let sent = fixture.publish_all(&[("a", "1")]).await;

    assert_eq!(sent, [message("b", ""), message("a", "1")]);
}

#[tokio::test]
async fn repeated_messages_include_removals() {
    let mut fixture = Fixture::new(&[("a", "1"), ("b", "1")]).await;
    fixture.publish_all(&[("a", "1")]).await;

    let unchanged = fixture.publish_all(&[("a", "1")]).await;
    fixture.publisher.repeat();
    let repeated = fixture.publish_all(&[("a", "1")]).await;

    assert_eq!(unchanged, []);
    assert_eq!(repeated, [message("b", ""), message("a", "1")]);
}

#[tokio::test]
async fn known_message_is_removed_only_if_it_is_not_current() {
    let mut fixture = Fixture::new(&[("a", "1")]).await;

    fixture.known.extend(["a".to_owned(), "b".to_owned()]);
    let sent = fixture.publish_all(&[("a", "1")]).await;

    assert_eq!(sent, [message("b", "")]);
}

#[tokio::test]
async fn sent_message_is_known_after_an_interruption() {
    // The queue has no place for the second message.
    let (request_tx, _requests) = flume::bounded(1);
    let mut publisher = RetainedPublisher::new(AsyncClient::from_senders(request_tx));
    let mut known = BTreeSet::new();
    let current = [message("a", "1"), message("b", "1")].into_iter();

    let result = timeout(Duration::ZERO, publisher.publish_all(current, &mut known)).await;

    assert!(result.is_err());
    assert_eq!(known, BTreeSet::from(["a".to_owned()]));
}
