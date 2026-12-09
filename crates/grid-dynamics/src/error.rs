//! Dynamics errors.

use grid_model::ModelError;
use std::fmt;

/// Error returned by frequency, governor, protection and simulation code.
#[derive(Clone, Debug, PartialEq)]
pub enum DynamicsError {
    /// The network failed validation.
    Model(Vec<ModelError>),
    /// A numeric argument was invalid.
    InvalidValue {
        /// Field or argument name.
        field: &'static str,
        /// Rejected value.
        value: f64,
    },
    /// No online generators remain.
    NoGenerators,
    /// Online inertia is zero, so frequency is undefined.
    ZeroInertia,
    /// A simulation would exceed the step or sample budget.
    TooManySteps {
        /// Requested steps.
        requested: usize,
        /// Maximum accepted.
        max: usize,
    },
    /// A generator identifier was unknown.
    UnknownGenerator {
        /// Raw identifier.
        id: u32,
    },
    /// A generator was already offline.
    GeneratorOffline {
        /// Raw identifier.
        id: u32,
    },
    /// A relay identifier was unknown.
    UnknownRelay {
        /// Raw identifier.
        id: u32,
    },
    /// A breaker target has no breaker in the panel.
    UnknownBreaker {
        /// Target kind.
        kind: &'static str,
        /// Target identifier.
        id: u32,
    },
    /// A breaker was already open.
    BreakerAlreadyOpen {
        /// Target kind.
        kind: &'static str,
        /// Target identifier.
        id: u32,
    },
    /// A breaker was already closed.
    BreakerAlreadyClosed {
        /// Target kind.
        kind: &'static str,
        /// Target identifier.
        id: u32,
    },
    /// A relay threshold was outside the accepted range.
    InvalidRelay {
        /// Relay identifier.
        id: u32,
        /// Reason.
        reason: &'static str,
    },
    /// A simulation state became non-finite.
    NonFinite {
        /// Context.
        context: &'static str,
    },
    /// A requested load step would make load negative.
    NegativeLoad,
}

impl fmt::Display for DynamicsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Model(errors) => write!(f, "invalid network ({} problems)", errors.len()),
            Self::InvalidValue { field, value } => write!(f, "invalid {field}={value}"),
            Self::NoGenerators => f.write_str("no online generators"),
            Self::ZeroInertia => f.write_str("online inertia is zero"),
            Self::TooManySteps { requested, max } => {
                write!(f, "simulation needs {requested} steps; limit is {max}")
            }
            Self::UnknownGenerator { id } => write!(f, "unknown generator {id}"),
            Self::GeneratorOffline { id } => write!(f, "generator {id} is offline"),
            Self::UnknownRelay { id } => write!(f, "unknown relay {id}"),
            Self::UnknownBreaker { kind, id } => write!(f, "unknown {kind} breaker {id}"),
            Self::BreakerAlreadyOpen { kind, id } => write!(f, "{kind} breaker {id} already open"),
            Self::BreakerAlreadyClosed { kind, id } => {
                write!(f, "{kind} breaker {id} already closed")
            }
            Self::InvalidRelay { id, reason } => write!(f, "invalid relay {id}: {reason}"),
            Self::NonFinite { context } => write!(f, "non-finite state in {context}"),
            Self::NegativeLoad => f.write_str("load step would make demand negative"),
        }
    }
}

impl std::error::Error for DynamicsError {}

impl From<Vec<ModelError>> for DynamicsError {
    fn from(value: Vec<ModelError>) -> Self {
        Self::Model(value)
    }
}
