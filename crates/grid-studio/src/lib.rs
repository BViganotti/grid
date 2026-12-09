//! Grid Studio: embedded loopback HTTP/SSE application.

#![forbid(unsafe_code)]

pub mod http;
pub mod json;
pub mod sse;
pub mod network_json;
pub mod render;
pub mod state;

pub use state::{ApiError, StudioState};
