//! Keyboard/mouse protocol, coordinate mapping, and injection helpers.

mod inject;
mod keymap;
mod mapping;
mod protocol;

pub use inject::{InjectError, InputInjector, MockInjector};
pub use keymap::{
    map_mac_keycode_to_vk, modifier_mask, MOD_ALT, MOD_CTRL, MOD_META, MOD_SHIFT, VK_UNSUPPORTED,
};
pub use mapping::{
    clamp_norm, content_letterbox, map_pointer_to_norm, norm_to_pixel, LetterboxRect,
};
pub use protocol::{
    decode_input_event, encode_input_event, InputEvent, KeyType, MouseButton, MouseEvent,
    MouseType, PressedKeys,
};

#[cfg(windows)]
pub use inject::WinInjector;
