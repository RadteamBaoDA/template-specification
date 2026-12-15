use std::num::NonZeroUsize;
use std::time::Duration;

use rust_lightweight_agent::agent::events::{MissingTerminalResult, event_stream};

#[derive(Debug, PartialEq, Eq)]
enum Event {
    Start,
    Delta(&'static str),
    End(Result<&'static str, &'static str>),
}

fn terminal_result(event: &Event) -> Option<Result<&'static str, &'static str>> {
    match event {
        Event::End(result) => Some(*result),
        Event::Start | Event::Delta(_) => None,
    }
}

#[tokio::test]
async fn drains_start_deltas_and_end_in_fifo_order() {
    let (mut sink, mut stream) = event_stream(NonZeroUsize::new(4).unwrap(), terminal_result);
    assert!(sink.push(Event::Start).await);
    assert!(sink.push(Event::Delta("hel")).await);
    assert!(sink.push(Event::Delta("lo")).await);
    assert!(sink.push(Event::End(Ok("hello"))).await);

    assert_eq!(stream.recv().await, Some(Event::Start));
    assert_eq!(stream.recv().await, Some(Event::Delta("hel")));
    assert_eq!(stream.recv().await, Some(Event::Delta("lo")));
    assert_eq!(stream.recv().await, Some(Event::End(Ok("hello"))));
    assert_eq!(stream.recv().await, None);
    assert_eq!(stream.result().await, Ok(&Ok("hello")));
}

#[tokio::test]
async fn preserves_first_terminal_result_when_events_arrive_late() {
    let (mut sink, mut stream) = event_stream(NonZeroUsize::MIN, terminal_result);
    assert!(sink.push(Event::End(Err("provider failed"))).await);
    assert!(!sink.push(Event::End(Ok("late"))).await);
    sink.end(Some(Ok("also late")));

    assert_eq!(stream.result().await, Ok(&Err("provider failed")));
    assert_eq!(
        stream.recv().await,
        Some(Event::End(Err("provider failed")))
    );
    assert_eq!(stream.recv().await, None);
    assert_eq!(stream.result().await, Ok(&Err("provider failed")));
}

#[tokio::test]
async fn wakes_a_consumer_waiting_for_an_event() {
    let (mut sink, mut stream) = event_stream(NonZeroUsize::MIN, terminal_result);
    let (received, accepted) = tokio::join!(
        biased;
        tokio::time::timeout(Duration::from_secs(1), stream.recv()),
        sink.push(Event::Start),
    );

    assert!(accepted);
    assert_eq!(received.unwrap(), Some(Event::Start));
}

#[tokio::test]
async fn explicit_end_wakes_a_consumer_and_resolves_the_supplied_result() {
    let (mut sink, mut stream) = event_stream(NonZeroUsize::MIN, terminal_result);
    let (received, ()) = tokio::join!(
        biased;
        tokio::time::timeout(Duration::from_secs(1), stream.recv()),
        async { sink.end(Some(Ok("finished"))) },
    );

    assert_eq!(received.unwrap(), None);
    assert!(!sink.push(Event::Start).await);
    assert_eq!(stream.result().await, Ok(&Ok("finished")));
}

#[tokio::test]
async fn explicit_end_without_a_result_reports_a_typed_error() {
    let (mut sink, mut stream) = event_stream(NonZeroUsize::MIN, terminal_result);
    let pending = tokio::time::timeout(Duration::ZERO, stream.result()).await;
    assert!(pending.is_err());
    sink.end(None);
    sink.end(Some(Ok("too late")));

    assert_eq!(stream.recv().await, None);
    assert_eq!(stream.result().await, Err(MissingTerminalResult));
}

#[tokio::test]
async fn dropping_the_producer_resolves_the_result_waiter_with_an_error() {
    let (sink, mut stream) = event_stream(NonZeroUsize::MIN, terminal_result);
    let pending = tokio::time::timeout(Duration::ZERO, stream.result()).await;
    assert!(pending.is_err());
    let (result, ()) = tokio::join!(
        biased;
        tokio::time::timeout(Duration::from_secs(1), stream.result()),
        async { drop(sink) },
    );

    assert_eq!(result.unwrap(), Err(MissingTerminalResult));
    assert_eq!(stream.recv().await, None);
}

#[tokio::test]
async fn a_full_queue_backpressures_the_producer_until_an_event_is_read() {
    let (mut sink, mut stream) = event_stream(NonZeroUsize::MIN, terminal_result);
    assert!(sink.push(Event::Start).await);
    let attempted = tokio::time::timeout(Duration::ZERO, sink.push(Event::Delta("hello"))).await;
    assert!(attempted.is_err());

    assert_eq!(stream.recv().await, Some(Event::Start));
    assert!(sink.push(Event::Delta("hello")).await);
    assert_eq!(stream.recv().await, Some(Event::Delta("hello")));
}
