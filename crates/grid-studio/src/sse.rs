//! Bounded Server-Sent Events fan-out.
//!
//! Each subscriber has a small bounded channel. A slow or disconnected client
//! is removed on the first failed send; the server never buffers without
//! bound for a stalled browser.

use std::sync::mpsc::{sync_channel, Receiver, SyncSender, TrySendError};

/// Maximum simultaneous SSE subscribers.
pub const MAX_SUBSCRIBERS: usize = 16;
/// Per-subscriber buffered frames.
pub const CHANNEL_CAPACITY: usize = 64;
/// Maximum formatted frame size in bytes.
pub const MAX_FRAME_BYTES: usize = 1_048_576;

/// One SSE frame.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SseEvent {
    /// Event name.
    pub event: String,
    /// Payload; newlines are split into multiple `data:` lines.
    pub data: String,
}

impl SseEvent {
    /// Construct a frame, truncating an over-long payload at a char boundary.
    pub fn new(event: impl Into<String>, data: impl Into<String>) -> Self {
        let mut event = event.into();
        if event.len() > 64 {
            event.truncate(64);
        }
        let mut data = data.into();
        if data.len() > MAX_FRAME_BYTES - 128 {
            let mut end = MAX_FRAME_BYTES - 128;
            while end > 0 && !data.is_char_boundary(end) {
                end -= 1;
            }
            data.truncate(end);
        }
        Self { event, data }
    }

    /// Format as an SSE frame.
    pub fn frame(&self) -> String {
        let mut output = String::with_capacity(self.data.len() + self.event.len() + 16);
        output.push_str("event: ");
        output.push_str(&self.event);
        output.push('\n');
        for line in self.data.split('\n') {
            output.push_str("data: ");
            output.push_str(line);
            output.push('\n');
        }
        output.push('\n');
        output
    }
}

#[derive(Debug)]
struct Subscriber {
    id: u64,
    sender: SyncSender<String>,
}

/// Fan-out hub for SSE subscribers.
#[derive(Debug)]
pub struct EventHub {
    subscribers: Vec<Subscriber>,
    next_id: u64,
    dropped: u64,
}

impl EventHub {
    /// Empty hub.
    pub fn new() -> Self {
        Self {
            subscribers: Vec::new(),
            next_id: 1,
            dropped: 0,
        }
    }

    /// Register a subscriber. Returns `None` when the cap is reached.
    pub fn subscribe(&mut self) -> Option<(u64, Receiver<String>)> {
        if self.subscribers.len() >= MAX_SUBSCRIBERS {
            return None;
        }
        let (sender, receiver) = sync_channel(CHANNEL_CAPACITY);
        let id = self.next_id;
        self.next_id = self.next_id.wrapping_add(1).max(1);
        self.subscribers.push(Subscriber { id, sender });
        Some((id, receiver))
    }

    /// Remove a subscriber.
    pub fn unsubscribe(&mut self, id: u64) {
        self.subscribers.retain(|subscriber| subscriber.id != id);
    }

    /// Broadcast a frame. Returns the number of tightly delivered subscribers.
    ///
    /// Full or disconnected subscribers are removed and counted as dropped.
    pub fn broadcast(&mut self, event: &SseEvent) -> usize {
        let frame = event.frame();
        let mut delivered = 0;
        let mut retained = Vec::with_capacity(self.subscribers.len());
        for subscriber in self.subscribers.drain(..) {
            match subscriber.sender.try_send(frame.clone()) {
                Ok(()) => {
                    delivered += 1;
                    retained.push(subscriber);
                }
                Err(TrySendError::Full(_)) | Err(TrySendError::Disconnected(_)) => {
                    self.dropped += 1;
                }
            }
        }
        self.subscribers = retained;
        delivered
    }

    /// Current subscriber count.
    pub fn subscriber_count(&self) -> usize {
        self.subscribers.len()
    }

    /// Count of subscribers removed because they were slow or disconnected.
    pub fn dropped(&self) -> u64 {
        self.dropped
    }

    /// True when no subscribers remain.
    pub fn is_empty(&self) -> bool {
        self.subscribers.is_empty()
    }
}

impl Default for EventHub {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formatting_is_valid_sse() {
        let event = SseEvent::new("state", "{\"a\":1}\nsecond");
        let frame = event.frame();
        assert!(frame.starts_with("event: state\n"));
        assert!(frame.contains("data: {\"a\":1}\n"));
        assert!(frame.contains("data: second\n"));
        assert!(frame.ends_with("\n\n"));
    }

    #[test]
    fn broadcast_reaches_subscribers() {
        let mut hub = EventHub::new();
        let (_, receiver) = hub.subscribe().expect("subscriber");
        assert_eq!(hub.subscriber_count(), 1);
        let delivered = hub.broadcast(&SseEvent::new("state", "payload"));
        assert_eq!(delivered, 1);
        let frame = receiver.recv().expect("frame");
        assert!(frame.contains("payload"));
    }

    #[test]
    fn slow_subscriber_is_dropped_not_buffered() {
        let mut hub = EventHub::new();
        let (_id, _receiver) = hub.subscribe().expect("subscriber");
        for index in 0..=CHANNEL_CAPACITY {
            hub.broadcast(&SseEvent::new("tick", format!("{index}")));
        }
        assert_eq!(hub.subscriber_count(), 0);
        assert!(hub.dropped() >= 1);
    }

    #[test]
    fn disconnected_subscriber_is_removed() {
        let mut hub = EventHub::new();
        let (id, receiver) = hub.subscribe().expect("subscriber");
        drop(receiver);
        hub.broadcast(&SseEvent::new("state", "x"));
        assert_eq!(hub.subscriber_count(), 0);
        hub.unsubscribe(id);
        assert!(hub.is_empty());
    }

    #[test]
    fn subscriber_cap_is_enforced() {
        let mut hub = EventHub::new();
        for _ in 0..MAX_SUBSCRIBERS {
            assert!(hub.subscribe().is_some());
        }
        assert!(hub.subscribe().is_none());
        assert_eq!(hub.subscriber_count(), MAX_SUBSCRIBERS);
    }

    #[test]
    fn oversized_payload_is_truncated() {
        let event = SseEvent::new("x".repeat(100), "y".repeat(MAX_FRAME_BYTES));
        assert!(event.event.len() <= 64);
        assert!(event.data.len() <= MAX_FRAME_BYTES - 128);
        assert!(event.frame().len() < MAX_FRAME_BYTES + 1024);
    }
}
