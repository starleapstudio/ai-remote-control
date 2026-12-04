//! Video decoder abstraction.

use thiserror::Error;

#[derive(Debug, Clone)]
pub struct DecodedFrame {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
    pub frame_id: u32,
    pub timestamp_ms: u64,
    pub is_keyframe: bool,
}

#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum DecodeError {
    #[error("decoder_unavailable")]
    Unavailable,
    #[error("decode: {0}")]
    Failed(String),
}

pub trait VideoDecoder: Send {
    fn decode(
        &mut self,
        bitstream: &[u8],
        frame_id: u32,
        timestamp_ms: u64,
        is_keyframe: bool,
    ) -> Result<DecodedFrame, DecodeError>;
}

/// Whether a decoder backend is available on this build.
pub fn probe_decoder() -> Result<&'static str, DecodeError> {
    if cfg!(target_os = "macos") {
        Ok("videotoolbox")
    } else {
        Ok("mock-only")
    }
}

/// Prefer VideoToolbox on macOS; otherwise Mock (CI / non-mac).
pub fn create_preferred_decoder() -> Result<Box<dyn VideoDecoder>, DecodeError> {
    #[cfg(target_os = "macos")]
    {
        let vt = crate::vt_decoder::VtDecoder::new()?;
        Ok(Box::new(vt))
    }
    #[cfg(not(target_os = "macos"))]
    {
        Ok(Box::new(MockDecoder::default()))
    }
}

/// Deterministic decoder for tests / until VideoToolbox path lands.
/// Interprets #3 mock Annex-B (`00 00 00 01 NAL …`) as a solid RGB tile.
pub struct MockDecoder {
    pub width: u32,
    pub height: u32,
}

impl MockDecoder {
    pub fn new(width: u32, height: u32) -> Self {
        Self { width, height }
    }
}

impl Default for MockDecoder {
    fn default() -> Self {
        Self::new(320, 180)
    }
}

impl VideoDecoder for MockDecoder {
    fn decode(
        &mut self,
        bitstream: &[u8],
        frame_id: u32,
        timestamp_ms: u64,
        is_keyframe: bool,
    ) -> Result<DecodedFrame, DecodeError> {
        let mut r = 32u8;
        let mut g = 64u8;
        let mut b = 96u8;
        if bitstream.len() >= 6 {
            r = bitstream[4];
            g = bitstream.get(5).copied().unwrap_or(g);
            b = bitstream.get(6).copied().unwrap_or(b);
        }
        if is_keyframe {
            r = r.saturating_add(40);
        }
        let px = (self.width * self.height) as usize;
        let mut rgba = Vec::with_capacity(px * 4);
        for _ in 0..px {
            rgba.extend_from_slice(&[r, g, b, 255]);
        }
        // Stamp frame_id into first pixel alpha-ish via green low bits for tests.
        if let Some(chunk) = rgba.get_mut(0..4) {
            chunk[1] = (frame_id & 0xff) as u8;
        }
        Ok(DecodedFrame {
            width: self.width,
            height: self.height,
            rgba,
            frame_id,
            timestamp_ms,
            is_keyframe,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn probe_ok() {
        assert!(probe_decoder().is_ok());
    }

    #[test]
    fn mock_decode_keyframe() {
        let mut d = MockDecoder::new(8, 4);
        let au = [0x00, 0x00, 0x00, 0x01, 0x65, 0x10, 0x20];
        let f = d.decode(&au, 7, 100, true).unwrap();
        assert_eq!(f.width, 8);
        assert_eq!(f.rgba.len(), 8 * 4 * 4);
        assert!(f.is_keyframe);
        assert_eq!(f.frame_id, 7);
    }
}
