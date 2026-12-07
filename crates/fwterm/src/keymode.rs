//! A pane's keyboard modes, read from its output (design §8.7d, W1): what
//! the program asked keys to look like. Two modes matter:
//!
//! - **DECCKM** (`CSI ? 1 h/l`): unmodified arrows, Home and End as `SS3 A`
//!   rather than `CSI A`.
//! - **The kitty keyboard protocol** (`CSI > flags u` and its kin,
//!   <https://sw.kovidgoyal.net/kitty/keyboard-protocol/>): a stack of flags
//!   per screen, main and alternate. Only flag 1, "disambiguate escape
//!   codes", is supported. It is the one that makes Shift+Enter
//!   `CSI 13;2u` rather than the `\r` Enter sends, and the flags a program
//!   asks for are kept masked to it, so a query (`CSI ? u`) says truthfully
//!   which ones are in force.
//!
//! The scan runs on the pane's reader over every byte, whether or not the
//! emulator is parsing (a hidden pane is shed, design §8.8), so a program
//! behind a hidden pane gets its query answered and its keys encoded as
//! it asked. Like `altscreen::Scanner` it carries a sequence cut between
//! two reads into the next.

/// Kitty flag 1: disambiguate escape codes.
pub const DISAMBIGUATE: u8 = 1;
/// The kitty flags supported; others asked for are dropped.
pub const SUPPORTED: u8 = DISAMBIGUATE;
/// Most entries a stack keeps; a push beyond drops the oldest (as the
/// protocol allows, to bound a program that pushes without popping).
const STACK_MAX: usize = 16;
/// Longest sequence carried to the next read.
const CARRY_MAX: usize = 64;

/// The modes keys are encoded by.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Mode {
    /// The kitty flags in force on the screen in use.
    pub kitty: u8,
    /// DECCKM: application cursor keys.
    pub app_cursor: bool,
}

impl Mode {
    /// One byte, for an atomic and the wire: the flags low, DECCKM high.
    pub fn packed(self) -> u8 {
        (self.kitty & 0x1F) | (self.app_cursor as u8) << 7
    }

    /// The inverse of [`Mode::packed`].
    pub fn unpacked(b: u8) -> Mode {
        Mode {
            kitty: b & 0x1F,
            app_cursor: b & 0x80 != 0,
        }
    }
}

/// Follows the keyboard modes through a pane's output.
#[derive(Debug, Default)]
pub struct Scanner {
    carry: Vec<u8>,
    main: Vec<u8>,
    alt: Vec<u8>,
    in_alt: bool,
    app_cursor: bool,
}

impl Scanner {
    /// The modes now.
    pub fn mode(&self) -> Mode {
        Mode {
            kitty: self.flags(),
            app_cursor: self.app_cursor,
        }
    }

    fn stack(&mut self) -> &mut Vec<u8> {
        if self.in_alt {
            &mut self.alt
        } else {
            &mut self.main
        }
    }

    fn flags(&self) -> u8 {
        let s = if self.in_alt { &self.alt } else { &self.main };
        s.last().copied().unwrap_or(0)
    }

    /// Reads `chunk`; returns the replies owed to the program, in order.
    pub fn feed(&mut self, chunk: &[u8]) -> Vec<u8> {
        let mut b = std::mem::take(&mut self.carry);
        b.extend_from_slice(chunk);
        let mut replies = Vec::new();
        let n = b.len();
        let mut i = 0;
        while i < n {
            if b[i] != 0x1B {
                i += 1;
                continue;
            }
            if i + 1 == n {
                self.carry = b[i..].to_vec();
                break;
            }
            match b[i + 1] {
                // RIS, a full reset.
                b'c' => {
                    *self = Scanner::default();
                    i += 2;
                }
                b'[' => {
                    let mut j = i + 2;
                    let private = (j < n && matches!(b[j], b'?' | b'>' | b'<' | b'=')).then(|| {
                        j += 1;
                        b[j - 1]
                    });
                    let ps = j;
                    while j < n && (b[j].is_ascii_digit() || b[j] == b';' || b[j] == b':') {
                        j += 1;
                    }
                    let pe = j;
                    while j < n && (0x20..=0x2F).contains(&b[j]) {
                        j += 1;
                    }
                    if j == n {
                        if n - i <= CARRY_MAX {
                            self.carry = b[i..].to_vec();
                        }
                        break;
                    }
                    let params: Vec<u16> = b[ps..pe]
                        .split(|&c| c == b';')
                        .map(|p| {
                            p.iter()
                                .take_while(|c| c.is_ascii_digit())
                                .fold(0u16, |a, &c| {
                                    a.saturating_mul(10).saturating_add((c - b'0') as u16)
                                })
                        })
                        .collect();
                    let empty = pe == ps;
                    self.csi(private, &params, empty, &b[pe..j], b[j], &mut replies);
                    i = j + 1;
                }
                _ => i += 1,
            }
        }
        replies
    }

    fn csi(
        &mut self,
        private: Option<u8>,
        params: &[u16],
        empty: bool,
        inter: &[u8],
        fin: u8,
        replies: &mut Vec<u8>,
    ) {
        let first = |default: u16| if empty { default } else { params[0] };
        match (private, inter, fin) {
            (Some(b'?'), b"", b'h' | b'l') => {
                let set = fin == b'h';
                for &p in params {
                    match p {
                        1 => self.app_cursor = set,
                        47 | 1047 | 1049 => self.switch(set),
                        _ => {}
                    }
                }
            }
            (Some(b'?'), b"", b'u') => {
                replies.extend_from_slice(format!("\x1b[?{}u", self.flags()).as_bytes());
            }
            (Some(b'>'), b"", b'u') => {
                let f = first(0) as u8 & SUPPORTED;
                let s = self.stack();
                if s.len() == STACK_MAX {
                    s.remove(0);
                }
                s.push(f);
            }
            (Some(b'<'), b"", b'u') => {
                let k = first(1).max(1) as usize;
                let s = self.stack();
                let keep = s.len().saturating_sub(k);
                s.truncate(keep);
            }
            (Some(b'='), b"", b'u') => {
                let f = first(0) as u8 & SUPPORTED;
                let how = params.get(1).copied().filter(|&m| m != 0).unwrap_or(1);
                let now = self.flags();
                let new = match how {
                    2 => now | f,
                    3 => now & !f,
                    _ => f,
                };
                let s = self.stack();
                match s.last_mut() {
                    Some(top) => *top = new,
                    None => s.push(new),
                }
            }
            // DECSTR, a soft reset: cursor keys back to normal.
            (None, b"!", b'p') => self.app_cursor = false,
            _ => {}
        }
    }

    /// The alternate screen entered or left. It is a fresh screen when
    /// entered, so its stack starts empty; the main screen's is kept.
    fn switch(&mut self, enter: bool) {
        if enter && !self.in_alt {
            self.alt.clear();
        }
        self.in_alt = enter;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fed(bytes: &[u8]) -> (Scanner, Vec<u8>) {
        let mut s = Scanner::default();
        let r = s.feed(bytes);
        (s, r)
    }

    #[test]
    fn a_query_with_nothing_pushed_says_zero() {
        assert_eq!(fed(b"\x1b[?u").1, b"\x1b[?0u");
    }

    #[test]
    fn push_query_pop() {
        let (mut s, r) = fed(b"\x1b[>1u\x1b[?u");
        assert_eq!(r, b"\x1b[?1u");
        assert_eq!(s.mode().kitty, 1);
        assert!(s.feed(b"\x1b[<u").is_empty());
        assert_eq!(s.mode().kitty, 0);
    }

    #[test]
    fn unsupported_flags_are_masked_out() {
        // Crossterm-style: disambiguate + event types + alternate keys.
        let (s, r) = fed(b"\x1b[>7u\x1b[?u");
        assert_eq!(r, b"\x1b[?1u", "only flag 1 is in force");
        assert_eq!(s.mode().kitty, 1);
        let (s, _) = fed(b"\x1b[>8u");
        assert_eq!(s.mode().kitty, 0);
    }

    #[test]
    fn the_detection_handshake_answers_before_da1() {
        // Programs send `CSI ? u` then DA1; the kitty reply must come first.
        // The scanner answers only `? u`; DA1 is the reader's Watcher's, which
        // the reader asks after this one.
        assert_eq!(fed(b"\x1b[?u\x1b[c").1, b"\x1b[?0u");
    }

    #[test]
    fn pop_several_and_past_the_bottom() {
        let (mut s, _) = fed(b"\x1b[>1u\x1b[>0u\x1b[>1u");
        assert_eq!(s.mode().kitty, 1);
        s.feed(b"\x1b[<2u");
        assert_eq!(s.mode().kitty, 1);
        s.feed(b"\x1b[<5u");
        assert_eq!(s.mode().kitty, 0);
        s.feed(b"\x1b[<u");
        assert_eq!(s.mode().kitty, 0);
    }

    #[test]
    fn set_replaces_ors_and_clears() {
        let (mut s, _) = fed(b"\x1b[=1u");
        assert_eq!(s.mode().kitty, 1);
        s.feed(b"\x1b[=1;3u");
        assert_eq!(s.mode().kitty, 0);
        s.feed(b"\x1b[=1;2u");
        assert_eq!(s.mode().kitty, 1);
        s.feed(b"\x1b[=0;1u");
        assert_eq!(s.mode().kitty, 0);
    }

    #[test]
    fn each_screen_has_its_own_stack() {
        let (mut s, _) = fed(b"\x1b[>1u");
        s.feed(b"\x1b[?1049h");
        assert_eq!(s.mode().kitty, 0, "the alternate screen starts empty");
        s.feed(b"\x1b[>1u");
        assert_eq!(s.mode().kitty, 1);
        s.feed(b"\x1b[?1049l");
        assert_eq!(s.mode().kitty, 1, "the main screen's push is kept");
        s.feed(b"\x1b[<u");
        assert_eq!(s.mode().kitty, 0);
        s.feed(b"\x1b[?1049h");
        assert_eq!(s.mode().kitty, 0, "entered again: fresh");
    }

    #[test]
    fn the_stack_is_bounded() {
        let mut s = Scanner::default();
        for _ in 0..100 {
            s.feed(b"\x1b[>1u");
        }
        assert_eq!(s.main.len(), STACK_MAX);
    }

    #[test]
    fn decckm_and_its_resets() {
        let (mut s, _) = fed(b"\x1b[?1h");
        assert!(s.mode().app_cursor);
        s.feed(b"\x1b[?1l");
        assert!(!s.mode().app_cursor);
        s.feed(b"\x1b[?1;1049h");
        assert!(s.mode().app_cursor, "several modes in one sequence");
        s.feed(b"\x1b[!p");
        assert!(!s.mode().app_cursor, "DECSTR");
        s.feed(b"\x1b[?1h\x1b[>1u\x1bc");
        assert_eq!(s.mode(), Mode::default(), "RIS");
    }

    #[test]
    fn look_alikes_change_nothing() {
        // Other private modes, an SGR, a cursor restore (`CSI u` with no
        // marker), DA2 (`CSI > c`), mouse modes.
        let (s, r) = fed(b"\x1b[?25l\x1b[1;31m\x1b[u\x1b[>c\x1b[?1000h\x1b[?2004h");
        assert!(r.is_empty());
        assert_eq!(s.mode(), Mode::default());
    }

    #[test]
    fn a_sequence_split_at_every_point() {
        let stream = b"text \x1b[>1u more \x1b[?1h \x1b[?u end";
        for cut in 0..=stream.len() {
            let mut s = Scanner::default();
            let mut r = s.feed(&stream[..cut]);
            r.extend(s.feed(&stream[cut..]));
            assert_eq!(r, b"\x1b[?1u", "cut at {cut}");
            assert_eq!(
                s.mode(),
                Mode {
                    kitty: 1,
                    app_cursor: true
                },
                "cut at {cut}"
            );
        }
    }

    #[test]
    fn one_byte_at_a_time() {
        let mut s = Scanner::default();
        let mut r = Vec::new();
        for &b in b"\x1b[>1u\x1b[?u" {
            r.extend(s.feed(&[b]));
        }
        assert_eq!(r, b"\x1b[?1u");
    }

    #[test]
    fn packing_round_trips() {
        for m in [
            Mode::default(),
            Mode {
                kitty: 1,
                app_cursor: false,
            },
            Mode {
                kitty: 1,
                app_cursor: true,
            },
            Mode {
                kitty: 0,
                app_cursor: true,
            },
        ] {
            assert_eq!(Mode::unpacked(m.packed()), m);
        }
    }
}
