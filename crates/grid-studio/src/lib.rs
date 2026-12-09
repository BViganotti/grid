//! Grid Studio: embedded loopback HTTP/SSE application.

#![forbid(unsafe_code)]

pub mod assets;
pub mod http;
pub mod json;
pub mod network_json;
pub mod render;
pub mod server;
pub mod sse;
pub mod state;

pub use server::{run_blocking, ServerConfig, ServerError, ServerHandle};
pub use state::{ApiError, StudioState};
