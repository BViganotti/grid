//! Grid network model.
//!
//! The model stores engineering units exactly as an operator would enter
//! them: MW, MVAr, kV, ohms and siemens. Per-unit conversion belongs to the
//! solver. Every collection has a hard capacity, every identifier is explicit,
//! and every public mutator validates references and numeric ranges.

#![forbid(unsafe_code)]

pub mod bus;
pub mod demo;
pub mod error;
pub mod generator;
pub mod ids;
pub mod line;
pub mod load;
pub mod network;
pub mod topology;
pub mod transformer;
pub mod units;
mod validation;

pub use bus::{Bus, BusKind, Layout};
pub use error::ModelError;
pub use generator::{CostCurve, Generator};
pub use ids::{BusId, GeneratorId, LineId, LoadId, TransformerId};
pub use line::{ElementStatus, Line};
pub use load::Load;
pub use network::{Network, NetworkSummary};
pub use topology::{Island, Topology};
pub use transformer::Transformer;
pub use units::{hertz_to_per_unit, per_unit_to_hertz, rad_to_deg, wrap_angle};

/// Maximum number of buses accepted by the model.
pub const MAX_BUSES: usize = 2_000;
/// Maximum number of lines accepted by the model.
pub const MAX_LINES: usize = 8_000;
/// Maximum number of transformers accepted by the model.
pub const MAX_TRANSFORMERS: usize = 2_000;
/// Maximum number of generators accepted by the model.
pub const MAX_GENERATORS: usize = 2_000;
/// Maximum number of loads accepted by the model.
pub const MAX_LOADS: usize = 8_000;
/// Maximum length of an element name in bytes.
pub const MAX_NAME_LEN: usize = 64;
/// Maximum length of a network name in bytes.
pub const MAX_NETWORK_NAME_LEN: usize = 96;
