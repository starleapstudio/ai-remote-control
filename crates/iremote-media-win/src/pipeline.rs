//! Capture → encode → fragment pipeline.

use std::time::Instant;

use iremote_core::fragment_access_unit;

use crate::capture::ScreenCapture;
use crate::encoder::HwEncoder;
use crate::policy::{KeyframeRequestPolicy, QualityTier};
use crate::probe::MediaError;

#[derive(Debug, Default, Clone)]
pub struct PipelineStats {
    pub frames_out: u64,
    pub keyframes: u64,
    pub bytes_out: u64,
    pub last_capture_ms: u64,
    pub last_encode_ms: u64,
    pub frame_id: u32,
}

/// Production pipeline with type-erased capture/encoder backends.
pub type DynEncodePipeline = EncodePipeline<Box<dyn ScreenCapture>, Box<dyn HwEncoder>>;

pub struct EncodePipeline<C: ScreenCapture, E: HwEncoder> {
    capture: C,
    encoder: E,
    tier: QualityTier,
    keyframe_policy: KeyframeRequestPolicy,
    force_idr: bool,
    frame_id: u32,
    stats: PipelineStats,
    last_tick: Option<Instant>,
}

impl<C: ScreenCapture, E: HwEncoder> EncodePipeline<C, E> {
    pub fn new(capture: C, mut encoder: E, tier: QualityTier) -> Result<Self, MediaError> {
        encoder.configure(tier)?;
        Ok(Self {
            capture,
            encoder,
            tier,
            keyframe_policy: KeyframeRequestPolicy::default(),
            force_idr: true, // first frame IDR
            frame_id: 0,
            stats: PipelineStats::default(),
            last_tick: None,
        })
    }

    pub fn set_tier(&mut self, tier: QualityTier) -> Result<(), MediaError> {
        self.tier = tier;
        self.encoder.configure(tier)?;
        self.force_idr = true;
        Ok(())
    }

    pub fn tier(&self) -> QualityTier {
        self.tier
    }

    pub fn stats(&self) -> &PipelineStats {
        &self.stats
    }

    pub fn encoder_info(&self) -> &crate::encoder::HwEncoderInfo {
        self.encoder.info()
    }

    /// Inbound PLI / request keyframe.
    pub fn request_keyframe(&mut self) {
        if self.keyframe_policy.note_request() {
            self.force_idr = true;
        }
    }

    /// Produce at most one frame if the tier frame interval has elapsed.
    /// Encoded fragments are passed to `sink` (each call = one video plaintext packet).
    pub fn tick(
        &mut self,
        sink: &mut dyn FnMut(&[u8]) -> Result<(), MediaError>,
    ) -> Result<bool, MediaError> {
        if self.keyframe_policy.poll() {
            self.force_idr = true;
        }
        let now = Instant::now();
        if let Some(last) = self.last_tick {
            if now.duration_since(last) < self.tier.frame_interval() {
                return Ok(false);
            }
        }
        self.last_tick = Some(now);

        let t0 = Instant::now();
        let frame = match self.capture.grab() {
            Ok(f) => f,
            Err(MediaError::CaptureTimeout) => return Ok(false),
            Err(e) => return Err(e),
        };
        self.stats.last_capture_ms = t0.elapsed().as_millis() as u64;

        let force = self.force_idr;
        self.force_idr = false;
        let t1 = Instant::now();
        let au = self.encoder.encode(&frame, force)?;
        self.stats.last_encode_ms = t1.elapsed().as_millis() as u64;

        self.frame_id = self.frame_id.wrapping_add(1);
        let frags = fragment_access_unit(
            self.frame_id,
            au.is_keyframe,
            au.timestamp_ms,
            &au.bitstream,
        )
        .map_err(|e| MediaError::Fragment(e.to_string()))?;

        for f in frags {
            let bytes = f
                .encode()
                .map_err(|e| MediaError::Fragment(e.to_string()))?;
            self.stats.bytes_out += bytes.len() as u64;
            sink(&bytes)?;
        }

        self.stats.frames_out += 1;
        self.stats.frame_id = self.frame_id;
        if au.is_keyframe {
            self.stats.keyframes += 1;
        }
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::capture::MockCapture;
    use crate::encoder::MockHwEncoder;
    use iremote_core::{reassemble_frame, VideoFragment};
    use std::thread;
    use std::time::Duration;

    #[test]
    fn mock_pipeline_fragments_and_keyframe() {
        let mut pipe = EncodePipeline::new(
            MockCapture::new(64, 36),
            MockHwEncoder::new(),
            QualityTier::High,
        )
        .unwrap();
        let mut packets = Vec::new();
        // High tier interval ~33ms; sleep to allow tick.
        thread::sleep(Duration::from_millis(40));
        let produced = pipe
            .tick(&mut |p| {
                packets.push(p.to_vec());
                Ok(())
            })
            .unwrap();
        assert!(produced);
        assert!(!packets.is_empty());
        let frags: Vec<_> = packets
            .iter()
            .map(|p| VideoFragment::decode(p).unwrap())
            .collect();
        assert!(frags[0].is_keyframe);
        assert!(reassemble_frame(&frags).is_some());
        assert_eq!(pipe.stats().keyframes, 1);
        assert_eq!(pipe.encoder_info().api, "Mock");
    }

    #[test]
    fn pli_forces_next_keyframe() {
        let mut pipe = EncodePipeline::new(
            MockCapture::new(16, 16),
            MockHwEncoder::new(),
            QualityTier::High,
        )
        .unwrap();
        let mut sink = |_: &[u8]| Ok(());
        thread::sleep(Duration::from_millis(40));
        pipe.tick(&mut sink).unwrap();
        // Next ticks without PLI may be non-IDR; force PLI.
        pipe.request_keyframe();
        // Cooldown may block immediate second request; force_idr already set by first.
        thread::sleep(Duration::from_millis(40));
        let mut saw_key = false;
        pipe.tick(&mut |p| {
            let f = VideoFragment::decode(p).unwrap();
            if f.is_keyframe {
                saw_key = true;
            }
            Ok(())
        })
        .unwrap();
        assert!(saw_key);
    }

    #[test]
    fn tier_change_updates_bitrate_fingerprint() {
        let mut pipe = EncodePipeline::new(
            MockCapture::new(8, 8),
            MockHwEncoder::new(),
            QualityTier::Low,
        )
        .unwrap();
        assert_eq!(pipe.tier().bitrate_bps(), 2_000_000);
        pipe.set_tier(QualityTier::High).unwrap();
        assert_eq!(pipe.tier().bitrate_bps(), 12_000_000);
    }
}
