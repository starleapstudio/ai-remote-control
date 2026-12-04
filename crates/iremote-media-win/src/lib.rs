//! Windows media pipeline: capture → HW H.264 → fragment → sink.
//!
//! Non-Windows builds expose the same API; `probe_hw_encoder` returns
//! `no_hw_encoder`. Production path never falls back to software encode.
//! Use [`MockCapture`] / [`MockHwEncoder`] for CI / `IREMOTE_MEDIA_WIN_SIMULATE_HW=1`.

mod capture;
mod encoder;
mod pipeline;
mod policy;
mod probe;
mod runner;

#[cfg(windows)]
mod dxgi_capture;
#[cfg(windows)]
mod mf_encoder;

pub use capture::{FrameBuffer, MockCapture, ScreenCapture};
pub use encoder::{EncodedAu, HwEncoder, HwEncoderInfo, MockHwEncoder};
pub use pipeline::{DynEncodePipeline, EncodePipeline, PipelineStats};
pub use policy::{KeyframeRequestPolicy, QualityTier};
pub use probe::{platform_supported, probe_hw_encoder, MediaError};
pub use runner::{open_pipeline_after_probe, run_encode_loop};
