//! macOS decode path: fragment assemble → decode → RGBA frames.
//!
//! Production path uses VideoToolbox on macOS. Mock decoder remains for CI
//! and for synthetic Annex-B from `MockHwEncoder`.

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
