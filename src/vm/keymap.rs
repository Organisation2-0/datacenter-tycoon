//! Übersetzung von Bevy-Tastatureingaben in VNC-Tastencodes.
//!
//! * **Scancode** (QEMU-Nummerierung: XT-Set-1, erweiterte Tasten `0x80 | code`): bildet die
//!   *physische* Taste ab. Das Gastsystem wendet seine eigene Tastaturbelegung an – damit
//!   funktionieren auch deutsche Layouts, Umlaute und AltGr korrekt.
//! * **Keysym** (X11): Rückfallebene für VNC-Server ohne Scancode-Erweiterung.

use bevy::input::keyboard::{Key, KeyCode};

/// XT-Scancode (QEMU-Nummerierung) einer physischen Taste.
pub fn scancode(key: KeyCode) -> Option<u32> {
    use KeyCode::*;
    Some(match key {
        Escape => 0x01,
        Digit1 => 0x02,
        Digit2 => 0x03,
        Digit3 => 0x04,
        Digit4 => 0x05,
        Digit5 => 0x06,
        Digit6 => 0x07,
        Digit7 => 0x08,
        Digit8 => 0x09,
        Digit9 => 0x0A,
        Digit0 => 0x0B,
        Minus => 0x0C,
        Equal => 0x0D,
        Backspace => 0x0E,
        Tab => 0x0F,
        KeyQ => 0x10,
        KeyW => 0x11,
        KeyE => 0x12,
        KeyR => 0x13,
        KeyT => 0x14,
        KeyY => 0x15,
        KeyU => 0x16,
        KeyI => 0x17,
        KeyO => 0x18,
        KeyP => 0x19,
        BracketLeft => 0x1A,
        BracketRight => 0x1B,
        Enter => 0x1C,
        ControlLeft => 0x1D,
        KeyA => 0x1E,
        KeyS => 0x1F,
        KeyD => 0x20,
        KeyF => 0x21,
        KeyG => 0x22,
        KeyH => 0x23,
        KeyJ => 0x24,
        KeyK => 0x25,
        KeyL => 0x26,
        Semicolon => 0x27,
        Quote => 0x28,
        Backquote => 0x29,
        ShiftLeft => 0x2A,
        Backslash => 0x2B,
        KeyZ => 0x2C,
        KeyX => 0x2D,
        KeyC => 0x2E,
        KeyV => 0x2F,
        KeyB => 0x30,
        KeyN => 0x31,
        KeyM => 0x32,
        Comma => 0x33,
        Period => 0x34,
        Slash => 0x35,
        ShiftRight => 0x36,
        NumpadMultiply => 0x37,
        AltLeft => 0x38,
        Space => 0x39,
        CapsLock => 0x3A,
        F1 => 0x3B,
        F2 => 0x3C,
        F3 => 0x3D,
        F4 => 0x3E,
        F5 => 0x3F,
        F6 => 0x40,
        F7 => 0x41,
        F8 => 0x42,
        F9 => 0x43,
        F10 => 0x44,
        NumLock => 0x45,
        ScrollLock => 0x46,
        Numpad7 => 0x47,
        Numpad8 => 0x48,
        Numpad9 => 0x49,
        NumpadSubtract => 0x4A,
        Numpad4 => 0x4B,
        Numpad5 => 0x4C,
        Numpad6 => 0x4D,
        NumpadAdd => 0x4E,
        Numpad1 => 0x4F,
        Numpad2 => 0x50,
        Numpad3 => 0x51,
        Numpad0 => 0x52,
        NumpadDecimal => 0x53,
        IntlBackslash => 0x56,
        F11 => 0x57,
        F12 => 0x58,
        // Erweiterte Tasten (0xE0-Präfix) → hohes Bit gesetzt.
        NumpadEnter => 0x9C,
        ControlRight => 0x9D,
        NumpadDivide => 0xB5,
        PrintScreen => 0xB7,
        AltRight => 0xB8,
        Home => 0xC7,
        ArrowUp => 0xC8,
        PageUp => 0xC9,
        ArrowLeft => 0xCB,
        ArrowRight => 0xCD,
        End => 0xCF,
        ArrowDown => 0xD0,
        PageDown => 0xD1,
        Insert => 0xD2,
        Delete => 0xD3,
        SuperLeft => 0xDB,
        SuperRight => 0xDC,
        ContextMenu => 0xDD,
        _ => return None,
    })
}

/// X11-Keysym für eine Taste (Zeichen aus dem logischen Tastenwert, sonst Sondertasten).
pub fn keysym(key: KeyCode, logical: &Key) -> Option<u32> {
    if let Key::Character(text) = logical
        && let Some(ch) = text.chars().next()
    {
        let cp = ch as u32;
        return Some(if cp <= 0xFF { cp } else { 0x0100_0000 | cp });
    }
    use KeyCode::*;
    Some(match key {
        Space => 0x0020,
        Backspace => 0xFF08,
        Tab => 0xFF09,
        Enter => 0xFF0D,
        Escape => 0xFF1B,
        Delete => 0xFFFF,
        Home => 0xFF50,
        ArrowLeft => 0xFF51,
        ArrowUp => 0xFF52,
        ArrowRight => 0xFF53,
        ArrowDown => 0xFF54,
        PageUp => 0xFF55,
        PageDown => 0xFF56,
        End => 0xFF57,
        Insert => 0xFF63,
        ContextMenu => 0xFF67,
        NumLock => 0xFF7F,
        NumpadEnter => 0xFF8D,
        F1 => 0xFFBE,
        F2 => 0xFFBF,
        F3 => 0xFFC0,
        F4 => 0xFFC1,
        F5 => 0xFFC2,
        F6 => 0xFFC3,
        F7 => 0xFFC4,
        F8 => 0xFFC5,
        F9 => 0xFFC6,
        F10 => 0xFFC7,
        F11 => 0xFFC8,
        F12 => 0xFFC9,
        ShiftLeft => 0xFFE1,
        ShiftRight => 0xFFE2,
        ControlLeft => 0xFFE3,
        ControlRight => 0xFFE4,
        CapsLock => 0xFFE5,
        AltLeft => 0xFFE9,
        // AltGr
        AltRight => 0xFE03,
        SuperLeft => 0xFFEB,
        SuperRight => 0xFFEC,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn common_keys_map() {
        assert_eq!(scancode(KeyCode::KeyA), Some(0x1E));
        assert_eq!(scancode(KeyCode::ArrowUp), Some(0xC8));
        assert_eq!(keysym(KeyCode::Enter, &Key::Enter), Some(0xFF0D));
        assert_eq!(keysym(KeyCode::KeyA, &Key::Character("a".into())), Some(0x61));
        assert_eq!(keysym(KeyCode::Quote, &Key::Character("ä".into())), Some(0xE4));
        assert_eq!(keysym(KeyCode::KeyE, &Key::Character("€".into())), Some(0x0100_20AC));
    }
}
