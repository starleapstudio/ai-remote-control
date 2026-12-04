//! macOS keycode → Windows Virtual-Key mapping.

pub const MOD_SHIFT: u32 = 1 << 0;
pub const MOD_CTRL: u32 = 1 << 1;
pub const MOD_ALT: u32 = 1 << 2;
pub const MOD_META: u32 = 1 << 3;

pub const VK_UNSUPPORTED: u32 = 0;

/// Build modifiers mask from boolean flags.
pub fn modifier_mask(shift: bool, ctrl: bool, alt: bool, meta: bool) -> u32 {
    let mut m = 0u32;
    if shift {
        m |= MOD_SHIFT;
    }
    if ctrl {
        m |= MOD_CTRL;
    }
    if alt {
        m |= MOD_ALT;
    }
    if meta {
        m |= MOD_META;
    }
    m
}

/// Map a macOS keycode (Carbon / NSEvent) to a Win32 Virtual-Key.
/// Returns [`VK_UNSUPPORTED`] when unmapped.
pub fn map_mac_keycode_to_vk(keycode: u32) -> u32 {
    match keycode {
        // Letters A–Z (QWERTY physical positions on US Mac keyboard)
        0 => 0x41,  // A
        1 => 0x53,  // S
        2 => 0x44,  // D
        3 => 0x46,  // F
        4 => 0x48,  // H
        5 => 0x47,  // G
        6 => 0x5A,  // Z
        7 => 0x58,  // X
        8 => 0x43,  // C
        9 => 0x56,  // V
        11 => 0x42, // B
        12 => 0x51, // Q
        13 => 0x57, // W
        14 => 0x45, // E
        15 => 0x52, // R
        16 => 0x59, // Y
        17 => 0x54, // T
        31 => 0x4F, // O
        32 => 0x55, // U
        34 => 0x49, // I
        35 => 0x50, // P
        37 => 0x4C, // L
        38 => 0x4A, // J
        40 => 0x4B, // K
        45 => 0x4E, // N
        46 => 0x4D, // M

        // Digits
        18 => 0x31, // 1
        19 => 0x32, // 2
        20 => 0x33, // 3
        21 => 0x34, // 4
        23 => 0x35, // 5
        22 => 0x36, // 6
        26 => 0x37, // 7
        28 => 0x38, // 8
        25 => 0x39, // 9
        29 => 0x30, // 0

        36 => 0x0D, // Return
        48 => 0x09, // Tab
        49 => 0x20, // Space
        51 => 0x08, // Delete → VK_BACK
        53 => 0x1B, // Escape

        123 => 0x25, // Left
        124 => 0x27, // Right
        125 => 0x28, // Down
        126 => 0x26, // Up

        56 | 60 => 0x10, // Shift
        59 | 62 => 0x11, // Control
        58 | 61 => 0x12, // Option → VK_MENU
        55 | 54 => 0x5B, // Command → VK_LWIN

        _ => VK_UNSUPPORTED,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn common_keys_map() {
        assert_eq!(map_mac_keycode_to_vk(0), 0x41); // A
        assert_eq!(map_mac_keycode_to_vk(36), 0x0D); // Return
        assert_eq!(map_mac_keycode_to_vk(49), 0x20); // Space
        assert_eq!(map_mac_keycode_to_vk(123), 0x25); // Left
        assert_eq!(map_mac_keycode_to_vk(56), 0x10); // Shift
    }

    #[test]
    fn unsupported_is_zero() {
        assert_eq!(map_mac_keycode_to_vk(9999), VK_UNSUPPORTED);
    }

    #[test]
    fn modifier_bits() {
        assert_eq!(modifier_mask(true, false, true, false), MOD_SHIFT | MOD_ALT);
    }
}
