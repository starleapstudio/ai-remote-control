//! macOS decode path: fragment assemble → decode → RGBA frames.
//!
//! Production VideoToolbox wiring is optional; Mock decoder supports CI and
//! consumes the fake Annex-B produced by `iremote-media-win` MockHwEncoder.

mod decode;
mod session;

pub use decode::{probe_decoder, DecodedFrame, MockDecoder, VideoDecoder};
pub use session::{ControllerStats, push_video_fragment};

pub fn platform_supported() -> bool {
    cfg!(target_os = "macos")
}
