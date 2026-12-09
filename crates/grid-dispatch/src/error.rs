//! Dispatch errors.

use grid_model::ModelError;
use std::fmt;

/// Error returned by dispatch or contingency code.
#[derive(Clone, Debug, PartialEq)]
pub enum DispatchError {
    /// Model validation failed.
    Model(Vec<ModelError>),
    /// Invalid numeric argument.
    InvalidValue {
        /// Field name.
        field: &'static str,
        /// Rejected value.
        value: f64,
    },
    /// No online generating units.
    NoGenerators,
    /// The marginal-cost search did not converge.
    NonConvergent {
        /// Final demand residual in MW.
        residual_mw: f64,
    },
    /// A contingency study exceeded its configured size.
    TooManyContingencies {
        /// Number requested.
        requested: usize,
        /// Maximum accepted.
        max: usize,
    },
    /// A contingency target was not in service.
    TargetOutOfService {
        /// Target description.
        target: &'static str,
    },
    /// The base case did not converge, so N-1 cannot be evaluated.
    BaseCaseNotConverged,
}

impl fmt::Display for DispatchError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Model(errors) => write!(f, "invalid network ({} problems)", errors.len()),
            Self::InvalidValue { field, value } => write!(f, "invalid {field}={value}"),
            Self::NoGenerators => f.write_str("no online generators"),
            Self::NonConvergent { residual_mw } => {
                write!(f, "dispatch residuals {residual_mw:.6} MW")
            }
            Self::TooManyContingencies { requested, max } => {
                write!(f, "{requested} contingencies exceed limit {max}")
            }
            Self::TargetOutOfService { target } => write!(f, "{target} is out of service"),
            Self::BaseCaseNotConverged => f.write_str("base case did not converge"),
        }
    }
}

impl std::error::Error for DispatchError {}

impl From<Vec<ModelError>> for DispatchError {
    fn from(value: Vec<ModelError>) -> Self {
        Self::Model(value)
    }
}
