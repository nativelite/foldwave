//! The bytes a key sends to a pane's program (design §8.7d, W1), by the
//! modes it asked for (`keymode::Mode`).
//!
//! Without the kitty protocol, keys follow xterm: a modified arrow is
//! `CSI 1;<m> A`, a modified F5 `CSI 15;<m> ~`, Shift+Tab `CSI Z`,
//! Ctrl+Backspace `^H`, Alt+key `ESC` and the key, where `<m>` is
//! 1 + Shift + 2·Alt + 4·Ctrl. With kitty flag 1 (disambiguate), Escape and
//! every key that would otherwise be ambiguous become `CSI <code>;<m> u`:
//! Shift+Enter is `CSI 13;2u`, Ctrl+A `CSI 97;5u`, Alt+x `CSI 120;3u`.
//! <https://sw.kovidgoyal.net/kitty/keyboard-protocol/>
//!
//! [`encode`] answers for a key going down. `Some(bytes)` replaces whatever
//! the key would type: the caller sends the bytes and drops the character
//! the window reports for the same press. `None` leaves the press to its
//! typed character, if it has one.

use crate::keymode::{Mode, DISAMBIGUATE};

/// Modifier keys held.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Mods {
    pub shift: bool,
    pub alt: bool,
    pub ctrl: bool,
}

impl Mods {
    fn any(self) -> bool {
        self.shift || self.alt || self.ctrl
    }

    /// xterm's and kitty's modifier parameter.
    fn param(self) -> u8 {
        1 + self.shift as u8 + 2 * self.alt as u8 + 4 * self.ctrl as u8
    }
}

/// A key that may need encoding.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Key {
    Up,
    Down,
    Right,
    Left,
    Home,
    End,
    Insert,
    Delete,
    PageUp,
    PageDown,
    /// F1 to F12.
    F(u8),
    Enter,
    Tab,
    Backspace,
    Escape,
    Space,
    /// `a` to `z`, `0` to `9`: what the key types unshifted.
    Text(u8),
}

impl Key {
    /// The key a Windows virtual-key code names (the Wayland window reports
    /// the same codes, `fwrender::wl::keys`).
    pub fn from_vk(vk: u32) -> Option<Key> {
        Some(match vk {
            0x26 => Key::Up,
            0x28 => Key::Down,
            0x27 => Key::Right,
            0x25 => Key::Left,
            0x24 => Key::Home,
            0x23 => Key::End,
            0x2D => Key::Insert,
            0x2E => Key::Delete,
            0x21 => Key::PageUp,
            0x22 => Key::PageDown,
            0x70..=0x7B => Key::F((vk - 0x6F) as u8),
            0x0D => Key::Enter,
            0x09 => Key::Tab,
            0x08 => Key::Backspace,
            0x1B => Key::Escape,
            0x20 => Key::Space,
            0x41..=0x5A => Key::Text(vk as u8 + 32),
            0x30..=0x39 => Key::Text(vk as u8),
            _ => return None,
        })
    }
}

fn csi(body: std::fmt::Arguments) -> Option<Vec<u8>> {
    Some(format!("\x1b[{body}").into_bytes())
}

/// The bytes for `key` going down with `m` held, or `None` to let what it
/// types through.
pub fn encode(key: Key, m: Mods, mode: Mode) -> Option<Vec<u8>> {
    let kitty = mode.kitty & DISAMBIGUATE != 0;
    let p = m.param();
    // Cursor keys: CSI or (DECCKM, unmodified) SS3, with a final letter.
    let cursor = |fin: char| {
        if m.any() {
            csi(format_args!("1;{p}{fin}"))
        } else if mode.app_cursor {
            Some(format!("\x1bO{fin}").into_bytes())
        } else {
            csi(format_args!("{fin}"))
        }
    };
    let tilde = |n: u8| {
        if m.any() {
            csi(format_args!("{n};{p}~"))
        } else {
            csi(format_args!("{n}~"))
        }
    };
    // A key as kitty's `CSI code ; m u` (no `;m` when unmodified).
    let u = |code: u32| {
        if m.any() {
            csi(format_args!("{code};{p}u"))
        } else {
            csi(format_args!("{code}u"))
        }
    };
    match key {
        Key::Up => cursor('A'),
        Key::Down => cursor('B'),
        Key::Right => cursor('C'),
        Key::Left => cursor('D'),
        Key::Home => cursor('H'),
        Key::End => cursor('F'),
        Key::Insert => tilde(2),
        Key::Delete => tilde(3),
        Key::PageUp => tilde(5),
        Key::PageDown => tilde(6),
        // F1-F4: SS3 P-S, or CSI 1;m P-S modified. kitty sends F3 as
        // `CSI 13 ~`, since `CSI 1;m R` is also a cursor position report.
        Key::F(3) if kitty => tilde(13),
        Key::F(n @ 1..=4) => {
            let fin = (b'O' + n) as char;
            if m.any() {
                csi(format_args!("1;{p}{fin}"))
            } else {
                Some(format!("\x1bO{fin}").into_bytes())
            }
        }
        Key::F(n @ 5..=12) => tilde([15, 17, 18, 19, 20, 21, 23, 24][n as usize - 5]),
        Key::F(_) => None,
        Key::Enter if kitty && m.any() => u(13),
        Key::Tab if kitty && m.any() => u(9),
        Key::Backspace if kitty && m.any() => u(127),
        Key::Escape if kitty => u(27),
        Key::Space if kitty && (m.ctrl || m.alt) => u(32),
        Key::Text(c) if kitty && m.ctrl => u(c as u32),
        // xterm's: Shift+Tab is a back-tab; Ctrl+Backspace is ^H (plain
        // Backspace sends DEL); Ctrl+Space is NUL.
        Key::Tab if m.shift && !m.ctrl && !m.alt => csi(format_args!("Z")),
        Key::Backspace if m.ctrl && !m.alt => Some(vec![0x08]),
        Key::Space if m.ctrl && !m.alt => Some(vec![0x00]),
        Key::Enter | Key::Tab | Key::Backspace | Key::Escape | Key::Space | Key::Text(_) => None,
    }
}

/// The bytes for a character typed with Alt held (`fwrender::Event::AltChar`;
/// `m` says what else is held). xterm's is ESC and the character
/// (Alt+Backspace: ESC DEL). kitty's is `CSI code ; m u` with the unshifted
/// key: a letter's lowercase with Shift in `m`; any other character is its
/// own code with Shift left out, since which key typed it is not known.
pub fn encode_alt_char(c: char, m: Mods, mode: Mode) -> Vec<u8> {
    let kitty = mode.kitty & DISAMBIGUATE != 0;
    if kitty {
        let (code, shift) = match c {
            '\r' => (13, m.shift),
            '\t' => (9, m.shift),
            '\u{8}' | '\u{7f}' => (127, m.shift),
            '\x1b' => (27, m.shift),
            c if c.is_ascii_uppercase() => (c.to_ascii_lowercase() as u32, true),
            c if c.is_ascii_lowercase() => (c as u32, m.shift),
            c => (c as u32, false),
        };
        let p = Mods {
            shift,
            alt: true,
            ctrl: m.ctrl,
        }
        .param();
        return format!("\x1b[{code};{p}u").into_bytes();
    }
    let mut out = vec![0x1B];
    match c {
        '\u{8}' => out.push(0x7F),
        c => out.extend_from_slice(c.encode_utf8(&mut [0u8; 4]).as_bytes()),
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const NONE: Mods = Mods {
        shift: false,
        alt: false,
        ctrl: false,
    };
    const SHIFT: Mods = Mods {
        shift: true,
        ..NONE
    };
    const CTRL: Mods = Mods { ctrl: true, ..NONE };
    const ALT: Mods = Mods { alt: true, ..NONE };
    const LEGACY: Mode = Mode {
        kitty: 0,
        app_cursor: false,
        focus: false,
    };
    const KITTY: Mode = Mode {
        kitty: 1,
        app_cursor: false,
        focus: false,
    };

    fn e(k: Key, m: Mods, mode: Mode) -> Option<String> {
        encode(k, m, mode).map(|b| String::from_utf8(b).unwrap())
    }

    #[test]
    fn plain_keys_are_as_before() {
        for (k, want) in [
            (Key::Up, "\x1b[A"),
            (Key::Down, "\x1b[B"),
            (Key::Right, "\x1b[C"),
            (Key::Left, "\x1b[D"),
            (Key::Home, "\x1b[H"),
            (Key::End, "\x1b[F"),
            (Key::Insert, "\x1b[2~"),
            (Key::Delete, "\x1b[3~"),
            (Key::PageUp, "\x1b[5~"),
            (Key::PageDown, "\x1b[6~"),
        ] {
            assert_eq!(e(k, NONE, LEGACY).as_deref(), Some(want), "{k:?}");
            assert_eq!(
                e(k, NONE, KITTY).as_deref(),
                Some(want),
                "{k:?} in kitty mode"
            );
        }
        for k in [
            Key::Enter,
            Key::Tab,
            Key::Backspace,
            Key::Escape,
            Key::Space,
            Key::Text(b'a'),
        ] {
            assert_eq!(e(k, NONE, LEGACY), None, "{k:?} types itself");
        }
    }

    #[test]
    fn application_cursor_keys() {
        let app = Mode {
            app_cursor: true,
            ..LEGACY
        };
        assert_eq!(e(Key::Up, NONE, app).as_deref(), Some("\x1bOA"));
        assert_eq!(e(Key::End, NONE, app).as_deref(), Some("\x1bOF"));
        assert_eq!(
            e(Key::Up, SHIFT, app).as_deref(),
            Some("\x1b[1;2A"),
            "modified: CSI"
        );
        assert_eq!(e(Key::PageUp, NONE, app).as_deref(), Some("\x1b[5~"));
    }

    #[test]
    fn modified_keys_follow_xterm() {
        let cs = Mods {
            ctrl: true,
            shift: true,
            ..NONE
        };
        assert_eq!(e(Key::Up, SHIFT, LEGACY).as_deref(), Some("\x1b[1;2A"));
        assert_eq!(e(Key::Left, CTRL, LEGACY).as_deref(), Some("\x1b[1;5D"));
        assert_eq!(e(Key::Right, cs, LEGACY).as_deref(), Some("\x1b[1;6C"));
        assert_eq!(e(Key::Home, ALT, LEGACY).as_deref(), Some("\x1b[1;3H"));
        assert_eq!(e(Key::Delete, CTRL, LEGACY).as_deref(), Some("\x1b[3;5~"));
        assert_eq!(
            e(Key::PageDown, SHIFT, LEGACY).as_deref(),
            Some("\x1b[6;2~")
        );
    }

    #[test]
    fn function_keys() {
        let want = [
            "\x1bOP", "\x1bOQ", "\x1bOR", "\x1bOS", "\x1b[15~", "\x1b[17~", "\x1b[18~", "\x1b[19~",
            "\x1b[20~", "\x1b[21~", "\x1b[23~", "\x1b[24~",
        ];
        for (i, w) in want.iter().enumerate() {
            assert_eq!(
                e(Key::F(i as u8 + 1), NONE, LEGACY).as_deref(),
                Some(*w),
                "F{}",
                i + 1
            );
        }
        assert_eq!(e(Key::F(1), SHIFT, LEGACY).as_deref(), Some("\x1b[1;2P"));
        assert_eq!(e(Key::F(3), SHIFT, LEGACY).as_deref(), Some("\x1b[1;2R"));
        assert_eq!(e(Key::F(3), SHIFT, KITTY).as_deref(), Some("\x1b[13;2~"));
        assert_eq!(e(Key::F(3), NONE, KITTY).as_deref(), Some("\x1b[13~"));
        assert_eq!(e(Key::F(5), CTRL, LEGACY).as_deref(), Some("\x1b[15;5~"));
        assert_eq!(e(Key::F(12), ALT, LEGACY).as_deref(), Some("\x1b[24;3~"));
        assert_eq!(e(Key::F(13), NONE, LEGACY), None);
    }

    #[test]
    fn shift_enter_is_told_apart_only_when_asked() {
        // Without the protocol a terminal cannot tell it apart: Enter's \r.
        assert_eq!(e(Key::Enter, SHIFT, LEGACY), None);
        assert_eq!(e(Key::Enter, SHIFT, KITTY).as_deref(), Some("\x1b[13;2u"));
        assert_eq!(e(Key::Enter, CTRL, KITTY).as_deref(), Some("\x1b[13;5u"));
        assert_eq!(e(Key::Enter, NONE, KITTY), None, "plain Enter stays \\r");
    }

    #[test]
    fn kitty_disambiguates_the_rest() {
        assert_eq!(e(Key::Escape, NONE, KITTY).as_deref(), Some("\x1b[27u"));
        assert_eq!(e(Key::Escape, SHIFT, KITTY).as_deref(), Some("\x1b[27;2u"));
        assert_eq!(e(Key::Tab, SHIFT, KITTY).as_deref(), Some("\x1b[9;2u"));
        assert_eq!(e(Key::Tab, NONE, KITTY), None);
        assert_eq!(
            e(Key::Backspace, CTRL, KITTY).as_deref(),
            Some("\x1b[127;5u")
        );
        assert_eq!(e(Key::Backspace, NONE, KITTY), None);
        assert_eq!(
            e(Key::Text(b'a'), CTRL, KITTY).as_deref(),
            Some("\x1b[97;5u")
        );
        assert_eq!(
            e(
                Key::Text(b'c'),
                Mods {
                    ctrl: true,
                    shift: true,
                    ..NONE
                },
                KITTY
            )
            .as_deref(),
            Some("\x1b[99;6u")
        );
        assert_eq!(
            e(Key::Text(b'1'), CTRL, KITTY).as_deref(),
            Some("\x1b[49;5u")
        );
        assert_eq!(
            e(Key::Text(b'a'), SHIFT, KITTY),
            None,
            "shifted text types itself"
        );
        assert_eq!(e(Key::Space, CTRL, KITTY).as_deref(), Some("\x1b[32;5u"));
    }

    #[test]
    fn legacy_extras() {
        assert_eq!(e(Key::Tab, SHIFT, LEGACY).as_deref(), Some("\x1b[Z"));
        assert_eq!(encode(Key::Backspace, CTRL, LEGACY), Some(vec![0x08]));
        assert_eq!(encode(Key::Space, CTRL, LEGACY), Some(vec![0x00]));
        assert_eq!(e(Key::Text(b'a'), CTRL, LEGACY), None, "WM_CHAR's ^A");
        assert_eq!(e(Key::Escape, NONE, LEGACY), None);
    }

    #[test]
    fn alt_characters() {
        let a = |c, m, mode| String::from_utf8(encode_alt_char(c, m, mode)).unwrap();
        assert_eq!(a('x', ALT, LEGACY), "\x1bx");
        assert_eq!(a('X', Mods { shift: true, ..ALT }, LEGACY), "\x1bX");
        assert_eq!(a('\u{8}', ALT, LEGACY), "\x1b\x7f");
        assert_eq!(a('\r', ALT, LEGACY), "\x1b\r");
        assert_eq!(a('é', ALT, LEGACY), "\x1bé");
        assert_eq!(a('x', ALT, KITTY), "\x1b[120;3u");
        assert_eq!(a('X', Mods { shift: true, ..ALT }, KITTY), "\x1b[120;4u");
        assert_eq!(a('\r', ALT, KITTY), "\x1b[13;3u");
        assert_eq!(a('!', Mods { shift: true, ..ALT }, KITTY), "\x1b[33;3u");
    }

    #[test]
    fn every_virtual_key_fwterm_names() {
        assert_eq!(Key::from_vk(0x0D), Some(Key::Enter));
        assert_eq!(Key::from_vk(0x70), Some(Key::F(1)));
        assert_eq!(Key::from_vk(0x7B), Some(Key::F(12)));
        assert_eq!(Key::from_vk(0x41), Some(Key::Text(b'a')));
        assert_eq!(Key::from_vk(0x5A), Some(Key::Text(b'z')));
        assert_eq!(Key::from_vk(0x30), Some(Key::Text(b'0')));
        assert_eq!(Key::from_vk(0x10), None, "Shift alone");
    }
}
