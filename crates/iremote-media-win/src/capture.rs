//! Screen capture abstraction.

use crate::probe::MediaError;

#[derive(Debug, Clone)]
pub struct FrameBuffer {
    pub width: u32,
    pub height: u32,
    pub timestamp_ms: u64,
    /// BGRA8 tightly packed (mock / tests / DXGI staging).
    pub bgra: Vec<u8>,
}

pub trait ScreenCapture: Send {
    fn grab(&mut self) -> Result<FrameBuffer, MediaError>;
    fn size(&self) -> (u32, u32);
}

impl ScreenCapture for Box<dyn ScreenCapture> {
    fn grab(&mut self) -> Result<FrameBuffer, MediaError> {
        (**self).grab()
    }

    fn size(&self) -> (u32, u32) {
        (**self).size()
    }
}

/// Deterministic capture for tests / non-Windows CI.
pub struct MockCapture {
    width: u32,
    height: u32,
    frame_n: u64,
}

impl MockCapture {
    pub fn new(width: u32, height: u32) -> Self {
        Self {
            width,
            height,
            frame_n: 0,
        }
    }
}

impl ScreenCapture for MockCapture {
    fn grab(&mut self) -> Result<FrameBuffer, MediaError> {
        self.frame_n += 1;
        let px = (self.width * self.height * 4) as usize;
        let mut bgra = vec![0u8; px];
        // Vary first pixel so encode path sees changing content.
        bgra[0] = (self.frame_n & 0xff) as u8;
        Ok(FrameBuffer {
            width: self.width,
            height: self.height,
            timestamp_ms: self.frame_n,
            bgra,
        })
    }

    fn size(&self) -> (u32, u32) {
        (self.width, self.height)
    }
}
