//! Deterministic, bounded event log shared by simulations and the Studio.

use std::collections::VecDeque;

/// Event category.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EventKind {
    /// Operator or scenario action.
    Operator,
    /// Load increase or decrease.
    LoadStep,
    /// Generator removed from service.
    GeneratorTrip,
    /// Branch opened.
    LineTrip,
    /// Branch closed.
    LineClose,
    /// Protection relay operated.
    Protection,
    /// Load-flow attempt completed.
    LoadFlow,
    /// Frequency simulation completed.
    Frequency,
    /// Economic dispatch executed.
    Dispatch,
    /// Contingency study executed.
    Contingency,
    /// Informational message.
    Info,
}

impl EventKind {
    /// Stable lowercase tag used by API JSON.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Operator => "operator",
            Self::LoadStep => "load_step",
            Self::GeneratorTrip => "generator_trip",
            Self::LineTrip => "line_trip",
            Self::LineClose => "line_close",
            Self::Protection => "protection",
            Self::LoadFlow => "load_flow",
            Self::Frequency => "frequency",
            Self::Dispatch => "dispatch",
            Self::Contingency => "contingency",
            Self::Info => "info",
        }
    }
}

/// One timestamped event.
#[derive(Clone, Debug, PartialEq)]
pub struct Event {
    /// Simulation or operational time in seconds.
    pub time_s: f64,
    /// Category.
    pub kind: EventKind,
    /// Human-readable description (bounded by the log).
    pub message: String,
}

impl Event {
    /// Construct an event, truncating an over-long message on a character
    /// boundary.
    pub fn new(time_s: f64, kind: EventKind, message: impl Into<String>) -> Self {
        let mut message = message.into();
        if message.len() > 240 {
            let mut end = 240;
            while !message.is_char_boundary(end) {
                end -= 1;
            }
            message.truncate(end);
        }
        Self {
            time_s: if time_s.is_finite() { time_s } else { 0.0 },
            kind,
            message,
        }
    }
}

/// Fixed-capacity FIFO event log.
#[derive(Clone, Debug)]
pub struct EventLog {
    capacity: usize,
    events: VecDeque<Event>,
}

impl EventLog {
    /// Construct a log with a capacity clamped to `1..=10_000`.
    pub fn new(capacity: usize) -> Self {
        Self {
            capacity: capacity.clamp(1, 10_000),
            events: VecDeque::new(),
        }
    }

    /// Default capacity of 1,000 events.
    pub fn default_log() -> Self {
        Self::new(1_000)
    }

    /// Append, dropping the oldest event when full.
    pub fn push(&mut self, event: Event) {
        if self.events.len() == self.capacity {
            self.events.pop_front();
        }
        self.events.push_back(event);
    }

    /// Convenience constructor and push.
    pub fn record(&mut self, time_s: f64, kind: EventKind, message: impl Into<String>) {
        self.push(Event::new(time_s, kind, message));
    }

    /// Events in chronological insertion order.
    pub fn events(&self) -> Vec<&Event> {
        self.events.iter().collect()
    }

    /// Most recent `count` events, oldest first.
    pub fn recent(&self, count: usize) -> Vec<&Event> {
        let skip = self.events.len().saturating_sub(count);
        self.events.iter().skip(skip).collect()
    }

    /// Number of stored events.
    pub fn len(&self) -> usize {
        self.events.len()
    }

    /// True when empty.
    pub fn is_empty(&self) -> bool {
        self.events.is_empty()
    }

    /// Configured capacity.
    pub fn capacity(&self) -> usize {
        self.capacity
    }

    /// Remove all events.
    pub fn clear(&mut self) {
        self.events.clear();
    }
}

impl Default for EventLog {
    fn default() -> Self {
        Self::default_log()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn capacity_drops_oldest() {
        let mut log = EventLog::new(3);
        for index in 0..5 {
            log.record(index as f64, EventKind::Info, format!("event {index}"));
        }
        assert_eq!(log.len(), 3);
        let messages: Vec<&str> = log.events().iter().map(|e| e.message.as_str()).collect();
        assert_eq!(messages, vec!["event 2", "event 3", "event 4"]);
        assert_eq!(log.recent(2).len(), 2);
        assert_eq!(log.recent(2)[0].message, "event 3");
    }

    #[test]
    fn messages_are_bounded_on_char_boundaries() {
        let event = Event::new(1.0, EventKind::Info, "é".repeat(300));
        assert!(event.message.len() <= 240);
        assert!(event.message.is_char_boundary(event.message.len()));
    }

    #[test]
    fn non_finite_time_is_normalised() {
        let event = Event::new(f64::NAN, EventKind::Info, "x");
        assert_eq!(event.time_s, 0.0);
        let mut log = EventLog::new(0);
        assert_eq!(log.capacity(), 1);
        log.clear();
        assert!(log.is_empty());
        assert_eq!(log.capacity(), 1);
    }
}
