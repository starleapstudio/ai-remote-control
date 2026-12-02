//! Networking: control-plane HTTP client + P2P stubs.

mod api_client;
mod channel;

pub use api_client::{ApiClient, ApiError};
pub use channel::{DataChannel, NullChannel};
