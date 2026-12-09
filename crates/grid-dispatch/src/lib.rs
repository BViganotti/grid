//! Economic dispatch, reserves and N-1 contingency analysis.

#![forbid(unsafe_code)]

pub mod contingency;
pub mod dispatch;
pub mod error;
pub mod reserve;

pub use contingency::{
    analyse, enumerate, evaluate, ContingencyKind, ContingencyOptions, ContingencyReport,
    ContingencyResult, ContingencyStatus, Violation, ViolationKind, ViolationTarget,
};
pub use dispatch::{
    dispatch, dispatch_to_demand, DispatchOptions, DispatchResult, DispatchStatus, UnitDispatch,
};
pub use error::DispatchError;
pub use reserve::{
    assess_dispatch, assess_network, assess_outputs, ReserveContribution, ReserveReport,
    ReserveRequirement,
};
