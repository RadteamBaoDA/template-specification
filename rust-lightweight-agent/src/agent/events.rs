use std::fmt;
use std::num::NonZeroUsize;

use tokio::sync::{mpsc, oneshot};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MissingTerminalResult;

impl fmt::Display for MissingTerminalResult {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("event stream closed without a terminal result")
    }
}

impl std::error::Error for MissingTerminalResult {}

pub struct EventSink<T, R> {
    events: Option<mpsc::Sender<T>>,
    terminal: Option<oneshot::Sender<R>>,
    terminal_result: fn(&T) -> Option<R>,
}

pub struct EventStream<T, R> {
    events: mpsc::Receiver<T>,
    terminal: oneshot::Receiver<R>,
    result: Option<Result<R, MissingTerminalResult>>,
}

/// Bounded async event stream preserving partial deltas and terminal result.
/// Tokio's bounded FIFO provides async wakeup and backpressure.
/// The callback combines terminal-event detection and result extraction.
///
/// Panics when capacity exceeds Tokio's semaphore limit.
pub fn event_stream<T, R>(
    capacity: NonZeroUsize,
    terminal_result: fn(&T) -> Option<R>,
) -> (EventSink<T, R>, EventStream<T, R>) {
    let (events_tx, events_rx) = mpsc::channel(capacity.get());
    let (terminal_tx, terminal_rx) = oneshot::channel();
    (
        EventSink {
            events: Some(events_tx),
            terminal: Some(terminal_tx),
            terminal_result,
        },
        EventStream {
            events: events_rx,
            terminal: terminal_rx,
            result: None,
        },
    )
}

impl<T, R> EventSink<T, R> {
    /// Accepts an event once FIFO capacity is available. Returns false on closure.
    pub async fn push(&mut self, event: T) -> bool {
        let Some(sender) = &self.events else {
            return false;
        };
        let Ok(permit) = sender.reserve().await else {
            return false;
        };

        if let Some(result) = (self.terminal_result)(&event) {
            if let Some(sender) = self.terminal.take() {
                let _ = sender.send(result);
            }
            permit.send(event);
            self.events.take();
        } else {
            permit.send(event);
        }
        true
    }

    /// Closes delivery and leaves queued events available to drain.
    pub fn end(&mut self, result: Option<R>) {
        if let (Some(sender), Some(result)) = (self.terminal.take(), result) {
            let _ = sender.send(result);
        }
        self.events.take();
    }
}

impl<T, R> EventStream<T, R> {
    /// Waits for the next queued event or returns None when the stream is drained.
    pub async fn recv(&mut self) -> Option<T> {
        self.events.recv().await
    }

    /// Resolves to the first terminal result. Closing without one is an error.
    /// Drain queued events first if backpressure can delay publishing the terminal event.
    pub async fn result(&mut self) -> Result<&R, MissingTerminalResult> {
        if self.result.is_none() {
            self.result = Some(
                (&mut self.terminal)
                    .await
                    .map_err(|_| MissingTerminalResult),
            );
        }
        match self.result.as_ref().expect("terminal result was cached") {
            Ok(result) => Ok(result),
            Err(error) => Err(*error),
        }
    }
}
