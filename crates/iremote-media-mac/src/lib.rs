//! macOS decode path: fragment assemble → decode → RGBA frames.
//!
//! Production path uses VideoToolbox on macOS. Mock decoder remains for CI
//! and for synthetic Annex-B from `MockHwEncoder`.

// Annex-B helpers are used by VideoToolbox on macOS; keep them under `test` so
// Linux CI still exercises the unit tests without dead_code on the lib target.
#[cfg(any(target_os = "macos", test))]
mod annexb;
mod decode;
mod session;

#[cfg(target_os = "macos")]
mod vt_decoder;

pub use decode::{
    create_preferred_decoder, probe_decoder, DecodedFrame, MockDecoder, VideoDecoder,
};
pub use session::{push_video_fragment, ControllerStats};

pub fn platform_supported() -> bool {
    cfg!(target_os = "macos")
}
