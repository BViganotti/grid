//! Typed model errors.
//!
//! Validation never panics. Errors name the offending field and, where useful,
//! the accepted interval so that a malformed scenario can be repaired.

use crate::ids::{BusId, GeneratorId, LineId, LoadId, TransformerId};
use std::fmt;

/// Error produced while building or validating a network.
#[derive(Clone, Debug, PartialEq)]
pub enum ModelError {
    /// A collection reached its hard capacity.
    Capacity {
        /// Element kind.
        kind: &'static str,
        /// Maximum permitted count.
        max: usize,
    },
    /// An identifier was already present.
    DuplicateId {
        /// Element kind.
        kind: &'static str,
        /// Identifier value.
        id: u32,
    },
    /// A numeric field was not finite.
    NonFinite {
        /// Field name.
        field: &'static str,
    },
    /// A numeric field was outside its accepted range.
    OutOfRange {
        /// Field name.
        field: &'static str,
        /// Rejected value.
        value: f64,
        /// Inclusive minimum.
        min: f64,
        /// Inclusive maximum.
        max: f64,
    },
    /// A string was empty or contained control characters.
    InvalidName {
        /// Element kind.
        kind: &'static str,
    },
    /// A name exceeded the configured limit.
    NameTooLong {
        /// Element kind.
        kind: &'static str,
        /// Maximum length in bytes.
        max: usize,
    },
    /// A line or transformer referenced a bus that does not exist.
    UnknownBus {
        /// The missing bus.
        bus: BusId,
        /// Element that referenced it.
        owner: &'static str,
    },
    /// An element identifier was unknown to the network.
    UnknownElement {
        /// Element kind.
        kind: &'static str,
        /// Identifier value.
        id: u32,
    },
    /// A branch connected a bus to itself.
    SelfLoop {
        /// Branch identifier.
        id: u32,
    },
    /// A line joined buses with materially different nominal voltages.
    VoltageMismatch {
        /// Line identifier.
        line: LineId,
        /// From-bus nominal voltage.
        from_kv: f64,
        /// To-bus nominal voltage.
        to_kv: f64,
    },
    /// The network contains no slack bus.
    MissingSlack,
    /// The network contains more than one slack bus.
    MultipleSlack {
        /// Number of slack buses found.
        count: usize,
    },
    /// A slack bus is not in service, so no angle reference exists.
    SlackOutOfService {
        /// The slack bus.
        bus: BusId,
    },
    /// Topology contains an island without an online slack reference.
    IslandWithoutSlack {
        /// Buses in the island (bounded preview).
        preview: Vec<u32>,
        /// Total number of buses in the island.
        size: usize,
    },
    /// A branch was opened or controlled but its target does not exist.
    NoSuchLine(LineId),
    /// Transformer lookup failed.
    NoSuchTransformer(TransformerId),
    /// Generator lookup failed.
    NoSuchGenerator(GeneratorId),
    /// Load lookup failed.
    NoSuchLoad(LoadId),
    /// Too many validation errors to report individually.
    TooManyErrors {
        /// Number reported.
        count: usize,
    },
}

impl fmt::Display for ModelError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Capacity { kind, max } => write!(f, "{kind} capacity exceeded (max {max})"),
            Self::DuplicateId { kind, id } => write!(f, "duplicate {kind} id {id}"),
            Self::NonFinite { field } => write!(f, "{field} is not finite"),
            Self::OutOfRange {
                field,
                value,
                min,
                max,
            } => write!(f, "{field}={value} outside [{min}, {max}]"),
            Self::InvalidName { kind } => write!(f, "{kind} name is empty or contains controls"),
            Self::NameTooLong { kind, max } => write!(f, "{kind} name exceeds {max} bytes"),
            Self::UnknownBus { bus, owner } => write!(f, "{owner} references unknown bus {bus}"),
            Self::UnknownElement { kind, id } => write!(f, "unknown {kind} id {id}"),
            Self::SelfLoop { id } => write!(f, "branch {id} is a self loop"),
            Self::VoltageMismatch {
                line,
                from_kv,
                to_kv,
            } => write!(
                f,
                "line {line} joins incompatible nominal voltages {from_kv} kV and {to_kv} kV"
            ),
            Self::MissingSlack => write!(f, "network has no slack bus"),
            Self::MultipleSlack { count } => write!(f, "network has {count} slack buses"),
            Self::SlackOutOfService { bus } => write!(f, "slack bus {bus} is out of service"),
            Self::IslandWithoutSlack { preview, size } => {
                write!(
                    f,
                    "island of {size} buses has no slack; starts at {preview:?}"
                )
            }
            Self::NoSuchLine(id) => write!(f, "no such line {id}"),
            Self::NoSuchTransformer(id) => write!(f, "no such transformer {id}"),
            Self::NoSuchGenerator(id) => write!(f, "no such generator {id}"),
            Self::NoSuchLoad(id) => write!(f, "no such load {id}"),
            Self::TooManyErrors { count } => write!(f, "{count} validation errors"),
        }
    }
}

impl std::error::Error for ModelError {}
