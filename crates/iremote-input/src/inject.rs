//! Input injection abstractions (Mock + optional Windows SendInput).

use crate::mapping::norm_to_pixel;
use crate::protocol::{InputEvent, KeyType};
#[cfg(windows)]
use crate::protocol::{MouseButton, MouseType};
use thiserror::Error;

#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum InjectError {
    #[error("unsupported")]
    Unsupported,
    #[error("inject: {0}")]
    Failed(String),
}

pub trait InputInjector {
    fn inject(&mut self, ev: &InputEvent) -> Result<(), InjectError>;
    fn release_all(&mut self) -> Result<(), InjectError>;
    fn set_screen_size(&mut self, w: u32, h: u32);
}

/// Test / non-Windows injector: records events, never talks to OS.
#[derive(Debug, Default)]
pub struct MockInjector {
    pub screen_w: u32,
    pub screen_h: u32,
    pub log: Vec<InputEvent>,
    pub last_pixel: Option<(i32, i32)>,
    pressed: Vec<u32>,
}

impl MockInjector {
    pub fn new(screen_w: u32, screen_h: u32) -> Self {
        Self {
            screen_w,
            screen_h,
            log: Vec::new(),
            last_pixel: None,
            pressed: Vec::new(),
        }
    }
}

impl InputInjector for MockInjector {
    fn set_screen_size(&mut self, w: u32, h: u32) {
        self.screen_w = w;
        self.screen_h = h;
    }

    fn inject(&mut self, ev: &InputEvent) -> Result<(), InjectError> {
        match ev {
            InputEvent::Mouse {
                mouse_type,
                norm_x,
                norm_y,
                ..
            } => {
                let px = norm_to_pixel(*norm_x, *norm_y, self.screen_w, self.screen_h);
                self.last_pixel = Some(px);
                let _ = mouse_type;
            }
            InputEvent::Keyboard {
                key_type,
                mapped_vk,
                ..
            } => match key_type {
                KeyType::KeyDown => {
                    if !self.pressed.contains(mapped_vk) {
                        self.pressed.push(*mapped_vk);
                    }
                }
                KeyType::KeyUp => {
                    self.pressed.retain(|v| v != mapped_vk);
                }
            },
        }
        self.log.push(ev.clone());
        Ok(())
    }

    fn release_all(&mut self) -> Result<(), InjectError> {
        self.pressed.clear();
        Ok(())
    }
}

/// Windows injector — real `SendInput` when built for Windows; otherwise unavailable.
#[cfg(windows)]
pub struct WinInjector {
    screen_w: u32,
    screen_h: u32,
    pressed: Vec<u32>,
}

#[cfg(windows)]
impl WinInjector {
    pub fn new() -> Self {
        Self {
            screen_w: 1920,
            screen_h: 1080,
            pressed: Vec::new(),
        }
    }
}

#[cfg(windows)]
impl Default for WinInjector {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(windows)]
impl InputInjector for WinInjector {
    fn set_screen_size(&mut self, w: u32, h: u32) {
        self.screen_w = w;
        self.screen_h = h;
    }

    fn inject(&mut self, ev: &InputEvent) -> Result<(), InjectError> {
        windows_inject::apply(ev, self.screen_w, self.screen_h, &mut self.pressed)
    }

    fn release_all(&mut self) -> Result<(), InjectError> {
        windows_inject::release_keys(&mut self.pressed)
    }
}

#[cfg(windows)]
mod windows_inject {
    use super::*;
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, INPUT_MOUSE, KEYBD_EVENT_FLAGS, KEYEVENTF_KEYUP,
        MOUSEEVENTF_ABSOLUTE, MOUSEEVENTF_HWHEEL, MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP,
        MOUSEEVENTF_MIDDLEDOWN, MOUSEEVENTF_MIDDLEUP, MOUSEEVENTF_MOVE, MOUSEEVENTF_RIGHTDOWN,
        MOUSEEVENTF_RIGHTUP, MOUSEEVENTF_WHEEL, MOUSE_EVENT_FLAGS, VIRTUAL_KEY,
    };

    pub fn apply(
        ev: &InputEvent,
        screen_w: u32,
        screen_h: u32,
        pressed: &mut Vec<u32>,
    ) -> Result<(), InjectError> {
        match ev {
            InputEvent::Mouse {
                mouse_type,
                button,
                norm_x,
                norm_y,
                wheel_dx,
                wheel_dy,
                ..
            } => {
                let (x, y) = norm_to_pixel(*norm_x, *norm_y, screen_w, screen_h);
                let abs_x =
                    ((x as f64) * 65535.0 / f64::from(screen_w.saturating_sub(1))).round() as i32;
                let abs_y =
                    ((y as f64) * 65535.0 / f64::from(screen_h.saturating_sub(1))).round() as i32;
                match mouse_type {
                    MouseType::Move => {
                        send_mouse(MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE, abs_x, abs_y, 0)?
                    }
                    MouseType::Down => {
                        send_mouse(MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE, abs_x, abs_y, 0)?;
                        send_mouse(button_down_flags(button.as_ref()), 0, 0, 0)?;
                    }
                    MouseType::Up => {
                        send_mouse(button_up_flags(button.as_ref()), 0, 0, 0)?;
                    }
                    MouseType::Wheel => {
                        if let Some(dy) = wheel_dy {
                            send_mouse(MOUSEEVENTF_WHEEL, 0, 0, (*dy * 120.0) as i32)?;
                        }
                        if let Some(dx) = wheel_dx {
                            send_mouse(MOUSEEVENTF_HWHEEL, 0, 0, (*dx * 120.0) as i32)?;
                        }
                    }
                }
            }
            InputEvent::Keyboard {
                key_type,
                mapped_vk,
                ..
            } => {
                if *mapped_vk == 0 {
                    return Ok(());
                }
                match key_type {
                    KeyType::KeyDown => {
                        send_key(*mapped_vk, false)?;
                        if !pressed.contains(mapped_vk) {
                            pressed.push(*mapped_vk);
                        }
                    }
                    KeyType::KeyUp => {
                        send_key(*mapped_vk, true)?;
                        pressed.retain(|v| v != mapped_vk);
                    }
                }
            }
        }
        Ok(())
    }

    pub fn release_keys(pressed: &mut Vec<u32>) -> Result<(), InjectError> {
        for vk in pressed.drain(..) {
            send_key(vk, true)?;
        }
        Ok(())
    }

    fn button_down_flags(button: Option<&MouseButton>) -> MOUSE_EVENT_FLAGS {
        match button {
            Some(MouseButton::Right) => MOUSEEVENTF_RIGHTDOWN,
            Some(MouseButton::Middle) => MOUSEEVENTF_MIDDLEDOWN,
            _ => MOUSEEVENTF_LEFTDOWN,
        }
    }

    fn button_up_flags(button: Option<&MouseButton>) -> MOUSE_EVENT_FLAGS {
        match button {
            Some(MouseButton::Right) => MOUSEEVENTF_RIGHTUP,
            Some(MouseButton::Middle) => MOUSEEVENTF_MIDDLEUP,
            _ => MOUSEEVENTF_LEFTUP,
        }
    }

    fn send_mouse(
        flags: MOUSE_EVENT_FLAGS,
        dx: i32,
        dy: i32,
        data: i32,
    ) -> Result<(), InjectError> {
        let input = INPUT {
            r#type: INPUT_MOUSE,
            Anonymous: INPUT_0 {
                mi: windows::Win32::UI::Input::KeyboardAndMouse::MOUSEINPUT {
                    dx,
                    dy,
                    mouseData: data as u32,
                    dwFlags: flags,
                    time: 0,
                    dwExtraInfo: 0,
                },
            },
        };
        let n = unsafe { SendInput(&[input], std::mem::size_of::<INPUT>() as i32) };
        if n == 0 {
            Err(InjectError::Failed("SendInput mouse failed".into()))
        } else {
            Ok(())
        }
    }

    fn send_key(vk: u32, up: bool) -> Result<(), InjectError> {
        let flags = if up {
            KEYEVENTF_KEYUP
        } else {
            KEYBD_EVENT_FLAGS(0)
        };
        let input = INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: windows::Win32::UI::Input::KeyboardAndMouse::KEYBDINPUT {
                    wVk: VIRTUAL_KEY(vk as u16),
                    wScan: 0,
                    dwFlags: flags,
                    time: 0,
                    dwExtraInfo: 0,
                },
            },
        };
        let n = unsafe { SendInput(&[input], std::mem::size_of::<INPUT>() as i32) };
        if n == 0 {
            Err(InjectError::Failed("SendInput key failed".into()))
        } else {
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::MouseType;

    #[test]
    fn mock_inject_mouse_and_key() {
        let mut inj = MockInjector::new(100, 100);
        let mv = InputEvent::Mouse {
            seq: 1,
            timestamp_ms: 1,
            mouse_type: MouseType::Move,
            button: None,
            norm_x: 0.5,
            norm_y: 0.5,
            wheel_dx: None,
            wheel_dy: None,
        };
        inj.inject(&mv).unwrap();
        assert_eq!(inj.last_pixel, Some((50, 50)));
        assert_eq!(inj.log.len(), 1);
    }
}
