//! AC power-flow solver.
//!
//! Standard library only. The solver uses a balanced positive-sequence
//! model, explicit per-unit bases, sparse Y-bus assembly and Newton–Raphson
//! iteration with dense LU factorisation.

#![forbid(unsafe_code)]

pub mod complex;
pub mod linear;

pub use complex::Complex;
pub use linear::{solve, LinearError, Matrix};
