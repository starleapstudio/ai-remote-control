//! Future UniFFI exports for `apps/macos`.
//!
//! Phase 0: no generated bindings; keep a tiny surface so the crate builds in CI.

use iremote_core::ErrorCode;

/// Placeholder version string exposed to the native shell later.
pub fn core_version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

/// Example of a type that will later be exported via UniFFI.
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
}
