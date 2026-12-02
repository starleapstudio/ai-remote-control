//! Windows media pipeline stubs. Real DXGI/HW encode lands in Issue #3.

/// Whether this build can perform Windows capture/encode.
pub fn platform_supported() -> bool {
    cfg!(windows)
}

/// Phase 0 placeholder: reports whether a HW encoder probe would run.
pub fn probe_hw_encoder() -> Result<(), &'static str> {
    if platform_supported() {
        Err("phase0: encoder probe not implemented")
    } else {
        Err("iremote-media-win only supported on Windows")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn probe_returns_error_in_phase0() {
        assert!(probe_hw_encoder().is_err());
    }
}
