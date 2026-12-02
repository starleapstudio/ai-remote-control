//! macOS decode/render stubs. Real VideoToolbox path lands in Issue #4.

pub fn platform_supported() -> bool {
    cfg!(target_os = "macos")
}

pub fn probe_decoder() -> Result<(), &'static str> {
    if platform_supported() {
        Err("phase0: decoder probe not implemented")
    } else {
        Err("iremote-media-mac only supported on macOS")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn probe_returns_error_in_phase0() {
        assert!(probe_decoder().is_err());
    }
}
