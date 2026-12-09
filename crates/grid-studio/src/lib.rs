//! Grid Studio: embedded loopback HTTP/SSE application.

#![forbid(unsafe_code)]

pub mod assets;
pub mod http;
pub mod json;
pub mod sse;
pub mod network_json;
pub mod render;
pub mod server;
pub mod state;

pub use state::{ApiError, StudioState};
pub use server::{run_blocking, ServerConfig, ServerError, ServerHandle};
