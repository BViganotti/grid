//! Shared test support. The reference solver here is deliberately independent
//! of the production Newton implementation: it assembles its own dense Y-bus
//! and iterates the Gauss–Seidel voltage update.

pub mod reference;
