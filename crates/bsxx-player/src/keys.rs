//! Window keys as the runtime knows them.

use bsxx_runtime::screens::KeyCode;
use winit::keyboard::{KeyCode as K, PhysicalKey};

/// The runtime key for a physical key. Function keys and digits go in as
/// Windows virtual key codes (F6 0x75, F7 0x76, `0` 0x30), as the session
/// expects them.
pub fn map(key: PhysicalKey) -> Option<KeyCode> {
    let PhysicalKey::Code(k) = key else {
        return None;
    };
    Some(match k {
        K::Enter | K::NumpadEnter => KeyCode::Enter,
        K::Space => KeyCode::Space,
        K::Escape => KeyCode::Escape,
        K::Tab => KeyCode::Tab,
        K::Backspace => KeyCode::Other(0x08),
        K::Delete => KeyCode::Other(0x2e),
        K::PageUp => KeyCode::PageUp,
        K::PageDown => KeyCode::PageDown,
        K::ArrowUp => KeyCode::Up,
        K::ArrowDown => KeyCode::Down,
        K::ArrowLeft => KeyCode::Left,
        K::ArrowRight => KeyCode::Right,
        K::ControlLeft | K::ControlRight => KeyCode::Ctrl,
        K::Digit0 => KeyCode::Other(0x30),
        K::Digit1 => KeyCode::Other(0x31),
        K::Digit2 => KeyCode::Other(0x32),
        K::Digit3 => KeyCode::Other(0x33),
        K::Digit4 => KeyCode::Other(0x34),
        K::Digit5 => KeyCode::Other(0x35),
        K::Digit6 => KeyCode::Other(0x36),
        K::Digit7 => KeyCode::Other(0x37),
        K::Digit8 => KeyCode::Other(0x38),
        K::Digit9 => KeyCode::Other(0x39),
        K::F1 => KeyCode::Other(0x70),
        K::F2 => KeyCode::Other(0x71),
        K::F3 => KeyCode::Other(0x72),
        K::F4 => KeyCode::Other(0x73),
        K::F5 => KeyCode::Other(0x74),
        K::F6 => KeyCode::Other(0x75),
        K::F7 => KeyCode::Other(0x76),
        K::F8 => KeyCode::Other(0x77),
        K::F9 => KeyCode::Other(0x78),
        K::F10 => KeyCode::Other(0x79),
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_map() {
        assert_eq!(map(PhysicalKey::Code(K::Enter)), Some(KeyCode::Enter));
        assert_eq!(map(PhysicalKey::Code(K::F6)), Some(KeyCode::Other(0x75)));
        assert_eq!(
            map(PhysicalKey::Code(K::F7)),
            Some(KeyCode::Other(bsxx_runtime::session::KEY_F7))
        );
        assert_eq!(map(PhysicalKey::Code(K::KeyQ)), None);
    }
}
