//! FFI surface for a future SwiftUI 控制端 shell.
//!
//! Phase/Issue #1: re-export core helpers; UniFFI/C ABI bindings come next.

use iremote_core::{ClientRole, ErrorCode};

pub use iremote_core;
pub use iremote_net::{ApiClient, ApiError};

pub fn core_version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

pub fn role_label_controller() -> &'static str {
    ClientRole::Controller.as_label()
}

pub fn describe_error(code: &str) -> String {
    match ErrorCode::parse(code) {
        Some(c) => format!("error:{code}={}", c.as_str()),
        None => format!("error:{code}=unknown"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_non_empty() {
        assert!(!core_version().is_empty());
    }

    #[test]
    fn describe_known_error() {
        assert!(describe_error("unauthorized").contains("unauthorized"));
    }

    #[test]
    fn controller_label() {
        assert_eq!(role_label_controller(), "控制端");
    }
}
