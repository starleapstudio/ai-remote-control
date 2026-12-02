//! Input event stubs aligned with `contracts/input/input-events.md`.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum MouseType {
    Move,
    Down,
    Up,
    Wheel,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct MouseEvent {
    pub seq: u64,
    pub timestamp_ms: u64,
    #[serde(rename = "type")]
    pub mouse_type: MouseType,
    pub norm_x: f64,
    pub norm_y: f64,
}

/// Clamp normalized coordinates into `[0.0, 1.0]`.
pub fn clamp_norm(x: f64, y: f64) -> (f64, f64) {
    (x.clamp(0.0, 1.0), y.clamp(0.0, 1.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clamp_norm_works() {
        assert_eq!(clamp_norm(-1.0, 2.0), (0.0, 1.0));
        assert_eq!(clamp_norm(0.3, 0.7), (0.3, 0.7));
    }
}
