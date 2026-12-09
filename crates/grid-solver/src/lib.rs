//! AC power-flow solver.
//!
//! Standard library only. The solver uses a balanced positive-sequence
//! model, explicit per-unit bases, sparse Y-bus assembly and Newton–Raphson
//! iteration with dense LU factorisation.

#![forbid(unsafe_code)]

pub mod admittance;
pub mod complex;
pub mod error;
pub mod flow;
pub mod linear;
pub mod newton;
pub mod per_unit;

pub use admittance::YBus;
pub use complex::Complex;
pub use error::SolverError;
pub use flow::{compute_flows, BranchFlow, BranchRef, FlowResult};
pub use linear::{solve, LinearError, Matrix};
pub use newton::{solve as solve_load_flow, BusSolution, LoadFlow, LoadFlowOptions, SolveStatus};
pub use per_unit::{Injections, SystemBase};
