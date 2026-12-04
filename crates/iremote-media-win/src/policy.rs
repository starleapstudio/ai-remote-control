//! Quality tiers and keyframe (PLI) request policy.

use std::time::{Duration, Instant};

/// Encode quality preset.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QualityTier {
    Low,
    Medium,
    High,
}

impl QualityTier {
    pub fn default_tier() -> Self {
        Self::Medium
    }

    pub fn fps(self) -> u32 {
        match self {
            Self::Low => 15,
            Self::Medium | Self::High => 30,
        }
    }

    /// Target bitrate in bits per second.
    pub fn bitrate_bps(self) -> u32 {
        match self {
            Self::Low => 2_000_000,
            Self::Medium => 6_000_000,
            Self::High => 12_000_000,
        }
    }

    pub fn frame_interval(self) -> Duration {
        Duration::from_secs_f64(1.0 / f64::from(self.fps()))
    }
}

/// Coalesce PLI / keyframe requests with a cooldown.
#[derive(Debug)]
pub struct KeyframeRequestPolicy {
    cooldown: Duration,
    last_sent: Option<Instant>,
    pending: bool,
}

impl Default for KeyframeRequestPolicy {
    fn default() -> Self {
        Self::new(Duration::from_millis(500))
    }
}

impl KeyframeRequestPolicy {
    pub fn new(cooldown: Duration) -> Self {
        Self {
            cooldown,
            last_sent: None,
            pending: false,
        }
    }

    /// Note an inbound PLI / local request. Returns whether a force-IDR should fire now.
    pub fn note_request(&mut self) -> bool {
        self.pending = true;
        self.try_consume()
    }

    /// Poll whether a deferred request can fire after cooldown.
    pub fn poll(&mut self) -> bool {
        if !self.pending {
            return false;
        }
        self.try_consume()
    }

    fn try_consume(&mut self) -> bool {
        let now = Instant::now();
        if let Some(last) = self.last_sent {
            if now.duration_since(last) < self.cooldown {
                return false;
            }
        }
        self.pending = false;
        self.last_sent = Some(now);
        true
    }

    pub fn is_pending(&self) -> bool {
        self.pending
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::thread;

    #[test]
    fn medium_is_default_30fps() {
        let t = QualityTier::default_tier();
        assert_eq!(t, QualityTier::Medium);
        assert_eq!(t.fps(), 30);
        assert_eq!(t.bitrate_bps(), 6_000_000);
    }

    #[test]
    fn tiers_bitrate_ordering() {
        assert!(QualityTier::Low.bitrate_bps() < QualityTier::Medium.bitrate_bps());
        assert!(QualityTier::Medium.bitrate_bps() < QualityTier::High.bitrate_bps());
        assert_eq!(QualityTier::Low.fps(), 15);
    }

    #[test]
    fn keyframe_cooldown_coalesces() {
        let mut p = KeyframeRequestPolicy::new(Duration::from_millis(80));
        assert!(p.note_request());
        assert!(!p.note_request());
        assert!(p.is_pending());
        thread::sleep(Duration::from_millis(100));
        assert!(p.poll());
        assert!(!p.is_pending());
        assert!(!p.poll());
    }
}
