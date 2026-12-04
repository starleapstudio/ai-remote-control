//! Hardware encoder probe — never falls back to software.

use thiserror::Error;

use crate::encoder::HwEncoderInfo;

#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum MediaError {
    #[error("no_hw_encoder")]
    NoHwEncoder,
    #[error("capture: {0}")]
    Capture(String),
    #[error("encode: {0}")]
    Encode(String),
    #[error("fragment: {0}")]
    Fragment(String),
    #[error("sink: {0}")]
    Sink(String),
}

impl MediaError {
    pub fn code(&self) -> &'static str {
        match self {
            Self::NoHwEncoder => iremote_core::ErrorCode::NoHwEncoder.as_str(),
            Self::Capture(_) | Self::Encode(_) | Self::Fragment(_) | Self::Sink(_) => {
                "internal_error"
            }
        }
    }
}

/// Whether this build targets a Windows capture/encode backend.
pub fn platform_supported() -> bool {
    cfg!(windows)
}

/// Probe for a usable hardware H.264 encoder.
///
/// On success returns encoder metadata. On failure always returns
/// [`MediaError::NoHwEncoder`] (or platform equivalent) — **no software path**.
pub fn probe_hw_encoder() -> Result<HwEncoderInfo, MediaError> {
    #[cfg(windows)]
    {
        windows_probe::probe()
    }
    #[cfg(not(windows))]
    {
        Err(MediaError::NoHwEncoder)
    }
}

#[cfg(windows)]
mod windows_probe {
    use super::*;
    use crate::encoder::HwEncoderInfo;

    /// Enumerate Media Foundation hardware H.264 encoders.
    /// If none are available, returns [`MediaError::NoHwEncoder`].
    pub fn probe() -> Result<HwEncoderInfo, MediaError> {
        // Full MFTEnumEx wiring lands with a Windows runner; until then we still
        // refuse any software fallback and surface the stable error code.
        // When IREMOTE_MEDIA_WIN_SIMULATE_HW=1 is set (dev only), report a fake HW info
        // so local non-GPU smoke can exercise the production start path shape.
        if std::env::var("IREMOTE_MEDIA_WIN_SIMULATE_HW").as_deref() == Ok("1") {
            return Ok(HwEncoderInfo {
                name: "simulated-mf-hardware".into(),
                api: "MediaFoundation".into(),
            });
        }
        Err(MediaError::NoHwEncoder)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn probe_never_silent_soft_encode() {
        match probe_hw_encoder() {
            Ok(info) => {
                // Only allowed when explicitly simulating on Windows.
                assert!(!info.name.is_empty());
                assert!(!info.api.to_ascii_lowercase().contains("software"));
            }
            Err(e) => {
                assert_eq!(e, MediaError::NoHwEncoder);
                assert_eq!(e.code(), "no_hw_encoder");
                assert_eq!(e.to_string(), "no_hw_encoder");
            }
        }
    }

    #[test]
    fn non_windows_is_no_hw() {
        if !platform_supported() {
            assert_eq!(probe_hw_encoder().unwrap_err(), MediaError::NoHwEncoder);
        }
    }

    /// Real Media Foundation hardware enumeration — run on Win11 + GPU:
    /// `cargo test -p iremote-media-win -- --ignored`
    #[test]
    #[ignore = "requires Windows 11 + hardware H.264 encoder"]
    fn windows_hw_probe_live() {
        let info = probe_hw_encoder().expect("expected hardware encoder");
        assert!(!info.name.is_empty());
        assert!(
            !info.api.to_ascii_lowercase().contains("software"),
            "must not accept software encoder"
        );
    }
}
