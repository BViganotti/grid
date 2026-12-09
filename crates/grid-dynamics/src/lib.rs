//! Power-grid dynamics: frequency, governors and protection.
//!
//! The v1 model is deliberately reduced order: a single uniform frequency,
//! per-generator inertia and first-order governors. It is physically grounded
//! and energy-conserving in the tested limits, not a electromagnetic transient
//! simulator.

#![forbid(unsafe_code)]

pub mod error;
pub mod event;
pub mod frequency;
pub mod governor;
pub mod protection;

pub use error::DynamicsError;
pub use event::{Event, EventKind, EventLog};
pub use frequency::{
    FrequencySample, FrequencySimulator, FrequencyTrace, MAX_DURATION_S, MAX_SAMPLES, MAX_STEPS,
};
pub use governor::GovernorUnit;
pub use protection::{
    BranchMeasurement, BreakerPanel, BreakerState, Measurements, ProtectionEngine, Relay,
    RelayKind, RelayTarget, TripCommand,
};
