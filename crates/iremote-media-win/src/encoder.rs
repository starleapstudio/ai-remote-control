//! Hardware encoder abstraction (mock for automated tests).

use crate::capture::FrameBuffer;
use crate::policy::QualityTier;
use crate::probe::MediaError;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HwEncoderInfo {
    pub name: String,
    pub api: String,
}

#[derive(Debug, Clone)]
pub struct EncodedAu {
    pub bitstream: Vec<u8>,
    pub is_keyframe: bool,
    pub timestamp_ms: u64,
}

pub trait HwEncoder: Send {
    fn configure(&mut self, tier: QualityTier) -> Result<(), MediaError>;
    fn encode(&mut self, frame: &FrameBuffer, force_idr: bool) -> Result<EncodedAu, MediaError>;
    fn info(&self) -> &HwEncoderInfo;
}

impl HwEncoder for Box<dyn HwEncoder> {
    fn configure(&mut self, tier: QualityTier) -> Result<(), MediaError> {
        (**self).configure(tier)
    }

    fn encode(&mut self, frame: &FrameBuffer, force_idr: bool) -> Result<EncodedAu, MediaError> {
        (**self).encode(frame, force_idr)
    }

    fn info(&self) -> &HwEncoderInfo {
        (**self).info()
    }
}

/// Test-only encoder: emits a tiny fake Annex-B AU. **Not** a production software path.
pub struct MockHwEncoder {
    info: HwEncoderInfo,
    tier: QualityTier,
    frames: u32,
}

impl MockHwEncoder {
    pub fn new() -> Self {
        Self {
            info: HwEncoderInfo {
                name: "mock-hw".into(),
                api: "Mock".into(),
            },
            tier: QualityTier::default_tier(),
            frames: 0,
        }
    }
}

impl Default for MockHwEncoder {
    fn default() -> Self {
        Self::new()
    }
}

impl HwEncoder for MockHwEncoder {
    fn configure(&mut self, tier: QualityTier) -> Result<(), MediaError> {
        self.tier = tier;
        Ok(())
    }

    fn encode(&mut self, frame: &FrameBuffer, force_idr: bool) -> Result<EncodedAu, MediaError> {
        self.frames += 1;
        let is_keyframe = force_idr || self.frames == 1 || self.frames.is_multiple_of(30);
        // Minimal fake NAL: start code + type (5=IDR slice, 1=non-IDR).
        let nal_type = if is_keyframe { 0x65 } else { 0x41 };
        let mut bitstream = vec![0x00, 0x00, 0x00, 0x01, nal_type];
        // Include a few content-derived bytes + tier fingerprint for tests.
        bitstream.push((frame.width & 0xff) as u8);
        bitstream.push((self.tier.bitrate_bps() / 1_000_000) as u8);
        bitstream.extend_from_slice(&frame.timestamp_ms.to_be_bytes());
        Ok(EncodedAu {
            bitstream,
            is_keyframe,
            timestamp_ms: frame.timestamp_ms,
        })
    }

    fn info(&self) -> &HwEncoderInfo {
        &self.info
    }
}
