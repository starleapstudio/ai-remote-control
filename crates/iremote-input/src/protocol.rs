//! Input wire format (JSON) aligned with `contracts/input/input-events.md`.

use serde::{Deserialize, Serialize};
use std::collections::HashSet;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum MouseType {
    Move,
    Down,
    Up,
    Wheel,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum MouseButton {
    Left,
    Middle,
    Right,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum KeyType {
    KeyDown,
    KeyUp,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum InputEvent {
    Mouse {
        seq: u64,
        timestamp_ms: u64,
        #[serde(rename = "type")]
        mouse_type: MouseType,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        button: Option<MouseButton>,
        norm_x: f64,
        norm_y: f64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        wheel_dx: Option<f64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        wheel_dy: Option<f64>,
    },
    Keyboard {
        seq: u64,
        timestamp_ms: u64,
        #[serde(rename = "type")]
        key_type: KeyType,
        platform_keycode: u32,
        mapped_vk: u32,
        modifiers: u32,
    },
}

/// Backward-compatible alias used by older stubs / tests.
pub type MouseEvent = InputEvent;

pub fn encode_input_event(ev: &InputEvent) -> Result<Vec<u8>, String> {
    serde_json::to_vec(ev).map_err(|e| e.to_string())
}

pub fn decode_input_event(bytes: &[u8]) -> Result<InputEvent, String> {
    serde_json::from_slice(bytes).map_err(|e| e.to_string())
}

/// Track pressed VKs so we can emit release-all on blur/disconnect.
#[derive(Debug, Default, Clone)]
pub struct PressedKeys {
    vks: HashSet<u32>,
}

impl PressedKeys {
    pub fn note(&mut self, ev: &InputEvent) {
        if let InputEvent::Keyboard {
            key_type,
            mapped_vk,
            ..
        } = ev
        {
            match key_type {
                KeyType::KeyDown => {
                    self.vks.insert(*mapped_vk);
                }
                KeyType::KeyUp => {
                    self.vks.remove(mapped_vk);
                }
            }
        }
    }

    pub fn release_events(&mut self, seq_start: u64, timestamp_ms: u64) -> Vec<InputEvent> {
        let mut out = Vec::new();
        for (seq, vk) in (seq_start..).zip(self.vks.drain()) {
            out.push(InputEvent::Keyboard {
                seq,
                timestamp_ms,
                key_type: KeyType::KeyUp,
                platform_keycode: 0,
                mapped_vk: vk,
                modifiers: 0,
            });
        }
        out
    }

    pub fn is_empty(&self) -> bool {
        self.vks.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mouse_move_matches_contract_vector() {
        let raw = include_str!("../../../contracts/test-vectors/input-mouse-move.json");
        // Vector is flat without serde tag nesting issues — parse via Value then rebuild,
        // or ensure our tagged form round-trips equivalent fields.
        let v: serde_json::Value = serde_json::from_str(raw).unwrap();
        assert_eq!(v["kind"], "mouse");
        assert_eq!(v["type"], "move");
        let ev = InputEvent::Mouse {
            seq: v["seq"].as_u64().unwrap(),
            timestamp_ms: v["timestamp_ms"].as_u64().unwrap(),
            mouse_type: MouseType::Move,
            button: None,
            norm_x: v["norm_x"].as_f64().unwrap(),
            norm_y: v["norm_y"].as_f64().unwrap(),
            wheel_dx: None,
            wheel_dy: None,
        };
        let bytes = encode_input_event(&ev).unwrap();
        let back = decode_input_event(&bytes).unwrap();
        assert_eq!(back, ev);
        let encoded: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(encoded["kind"], "mouse");
        assert_eq!(encoded["norm_x"], 0.5);
    }

    #[test]
    fn keyboard_roundtrip_and_release() {
        let down = InputEvent::Keyboard {
            seq: 1,
            timestamp_ms: 1,
            key_type: KeyType::KeyDown,
            platform_keycode: 0,
            mapped_vk: 0x41,
            modifiers: 0,
        };
        let bytes = encode_input_event(&down).unwrap();
        assert_eq!(decode_input_event(&bytes).unwrap(), down);

        let mut pressed = PressedKeys::default();
        pressed.note(&down);
        assert!(!pressed.is_empty());
        let ups = pressed.release_events(100, 2);
        assert_eq!(ups.len(), 1);
        assert!(pressed.is_empty());
        match &ups[0] {
            InputEvent::Keyboard {
                key_type,
                mapped_vk,
                ..
            } => {
                assert_eq!(*key_type, KeyType::KeyUp);
                assert_eq!(*mapped_vk, 0x41);
            }
            _ => panic!("expected keyboard"),
        }
    }
}
