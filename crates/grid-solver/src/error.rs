//! Solver-level errors.

use grid_model::ModelError;
use std::fmt;

use crate::linear::LinearError;

/// Error returned when a load-flow problem cannot be formulated.
///
/// Numerical non-convergence is *not* an error here: it is represented by an
/// explicit status on [`crate::newton::LoadFlow`] so diagnostics are retained.
#[derive(Clone, Debug, PartialEq)]
pub enum SolverError {
    /// The network failed model validation.
    Model(Vec<ModelError>),
    /// The bus count exceeded the dense-solver limit.
    TooManyBuses {
        /// Number of buses present.
        count: usize,
        /// Maximum supported.
        max: usize,
    },
    /// A branch could not be converted to a finite per-unit admittance.
    BranchParameter {
        /// Element kind.
        kind: &'static str,
        /// Element identifier value.
        id: u32,
    },
    /// A topology island has no slack reference.
    IslandWithoutReference {
        /// Number of buses in the island (sum of all unpowered islands).
        buses: usize,
    },
    /// A PV bus has no online generator to supply reactive power.
    PvWithoutGeneration {
        /// The offending bus.
        bus: grid_model::BusId,
    },
    /// No slack bus exists.
    NoSlack,
    /// More than one slack bus exists.
    MultipleSlack {
        /// Count found.
        count: usize,
    },
    /// Linear algebra failed while solving.
    Linear(LinearError),
    /// A result was requested from a non-converged solution.
    NotConverged,
    /// An option was outside its accepted range.
    InvalidOption {
        /// Option name.
        name: &'static str,
        /// Rejected value.
        value: f64,
    },
}

impl fmt::Display for SolverError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Model(errors) => write!(f, "invalid network ({} problems)", errors.len()),
            Self::TooManyBuses { count, max } => {
                write!(f, "network has {count} buses; solver limit is {max}")
            }
            Self::BranchParameter { kind, id } => {
                write!(f, "{kind} {id} has invalid per-unit parameters")
            }
            Self::IslandWithoutReference { buses } => {
                write!(f, "topology has an island of {buses} buses without a slack")
            }
            Self::PvWithoutGeneration { bus } => {
                write!(f, "PV bus {bus} has no online generator")
            }
            Self::NoSlack => f.write_str("network has no slack bus"),
            Self::MultipleSlack { count } => write!(f, "network has {count} slack buses"),
            Self::Linear(error) => write!(f, "linear solve failed: {error}"),
            Self::NotConverged => f.write_str("load flow did not converge"),
            Self::InvalidOption { name, value } => {
                write!(f, "invalid solver option {name}={value}")
            }
        }
    }
}

impl std::error::Error for SolverError {}

impl From<LinearError> for SolverError {
    fn from(value: LinearError) -> Self {
        Self::Linear(value)
    }
}

impl From<Vec<ModelError>> for SolverError {
    fn from(value: Vec<ModelError>) -> Self {
        Self::Model(value)
    }
}
