//! Answers to what a program asks the terminal about itself (design §8.7d,
//! W2). Programs probe before they use a feature, and a terminal that stays
//! silent gets the plainest behaviour (or a wait for a timeout):
//!
//! - **DA2** (`CSI > c`): `CSI > 0 ; 10 ; 1 c`, as Windows Terminal answers.
//! - **XTVERSION** (`CSI > q`): `DCS > | fwterm <version> ST`.
//! - **DECRQM** (`CSI ? Ps $ p`): whether a private mode is set (1) or reset
//!   (2) for the modes the emulator keeps, 0 (not recognized) for the rest;
//!   ANSI modes (`CSI Ps $ p`) are all 0. This is how a program learns that
//!   synchronized output (2026) is supported.
//! - **OSC 10, 11, 12 queries** (`OSC 11 ; ? ST`): the theme's text,
//!   background and (the text colour) cursor colours, so a program can tell
//!   a dark background from a light one. Each reply ends as its query did.
//! - **The kitty keyboard query** (`CSI ? u`), from `keymode`.
//!
//! The answers come from the pane's reader through [`Scanner`], over every
//! byte, whether or not the emulator is parsing: a shed pane answers as a
//! shown one does. DA1 and the cursor position are still the Watcher's
//! (`fwbench::terminal`), which the reader asks after this, so these replies
//! precede DA1's, as feature-detection handshakes (query, then DA1) need.
//!
//! The same scan follows programs' status reports (OSC 7501, W3,
//! `status`): `OSC 7501 ; ?` is answered `OSC 7501 ; ?`, each report updates
//! the pane's records, a shell prompt (OSC 133 A) ends working and blocked
//! records, and RIS ends them all. [`Scanner::take_status`] says when what
//! the pane shows changed.

use crate::keymode::{self, Mode};
use crate::seq::{self, Seq, Tokenizer};
use crate::status;
use std::sync::atomic::{AtomicU64, Ordering};

/// The theme's text and background colours (`0xRRGGBB`), packed: what OSC
/// 10/11/12 answer. The window sets them; a pane host takes them from
/// `--host-colors` and `ToHost::Colors`.
static COLORS: AtomicU64 = AtomicU64::new(0xC0C0C0 << 24);

/// Set the colours OSC 10/11/12 report (`0xAARRGGBB` or `0xRRGGBB`).
pub fn set_colors(fg: u32, bg: u32) {
    let v = u64::from(fg & 0xFF_FFFF) << 24 | u64::from(bg & 0xFF_FFFF);
    COLORS.store(v, Ordering::Relaxed);
}

/// The colours OSC 10/11/12 report: text, background.
pub fn colors() -> (u32, u32) {
    let v = COLORS.load(Ordering::Relaxed);
    ((v >> 24) as u32 & 0xFF_FFFF, v as u32 & 0xFF_FFFF)
}

/// `--host-colors`' value: `RRGGBB,RRGGBB`.
pub fn colors_arg() -> String {
    let (fg, bg) = colors();
    format!("{fg:06x},{bg:06x}")
}

/// The inverse of [`colors_arg`].
pub fn parse_colors_arg(s: &str) -> Option<(u32, u32)> {
    let (fg, bg) = s.split_once(',')?;
    Some((
        u32::from_str_radix(fg, 16).ok()?,
        u32::from_str_radix(bg, 16).ok()?,
    ))
}

/// The private modes DECRQM reports, as `vterm` keeps them, and whether
/// each is set after a reset.
const TRACKED: [(u16, bool); 13] = [
    (1, false),    // DECCKM
    (7, true),     // autowrap
    (25, true),    // cursor shown
    (47, false),   // alternate screen
    (1000, false), // mouse: clicks
    (1002, false), // mouse: drags
    (1003, false), // mouse: any motion
    (1004, false), // focus reports (W4)
    (1006, false), // mouse: SGR encoding
    (1047, false), // alternate screen
    (1049, false), // alternate screen, cursor saved
    (2004, false), // bracketed paste
    (2026, false), // synchronized output
];

fn defaults() -> u16 {
    TRACKED
        .iter()
        .enumerate()
        .filter(|(_, (_, on))| *on)
        .fold(0, |a, (i, _)| a | 1 << i)
}

fn index(mode: u16) -> Option<usize> {
    TRACKED.iter().position(|&(m, _)| m == mode)
}

/// Reads a pane's output and owes the program its answers.
#[derive(Debug)]
pub struct Scanner {
    tok: Tokenizer,
    keys: keymode::Modes,
    /// Bit `i`: `TRACKED[i]` is set.
    set: u16,
    /// The pane's status records (OSC 7501), and what it shows of them.
    records: status::Records,
    shown: Option<status::Summary>,
    status_changed: bool,
    /// Text the program put on the clipboard (OSC 52) and the directory it
    /// says it is in (OSC 7), since last taken (`oscs.rs`, W4).
    clipboard: Option<String>,
    cwd: Option<String>,
    host: String,
}

impl Default for Scanner {
    fn default() -> Self {
        Scanner {
            tok: Tokenizer::default(),
            keys: keymode::Modes::default(),
            set: defaults(),
            records: status::Records::default(),
            shown: None,
            status_changed: false,
            clipboard: None,
            cwd: None,
            host: crate::oscs::this_host(),
        }
    }
}

impl Scanner {
    /// Reads `chunk`; returns the replies owed, in the order asked.
    pub fn feed(&mut self, chunk: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        let (keys, set, records) = (&mut self.keys, &mut self.set, &mut self.records);
        let (clipboard, cwd, host) = (&mut self.clipboard, &mut self.cwd, &self.host);
        let mut touched = false;
        self.tok.feed(chunk, |s| {
            keys.on(&s, &mut out);
            answer(set, &s, &mut out);
            touched |= follow_status(records, &s, &mut out);
            if let Seq::Osc { payload, .. } = s {
                if let Some(body) = payload.strip_prefix(b"52;") {
                    if let Some(text) = crate::oscs::clipboard(body) {
                        *clipboard = Some(text);
                    }
                } else if let Some(body) = payload.strip_prefix(b"7;") {
                    if let Some(dir) = crate::oscs::cwd(body, host) {
                        *cwd = Some(dir);
                    }
                }
            }
        });
        if touched {
            let now = self.records.summary();
            if now != self.shown {
                self.shown = now;
                self.status_changed = true;
            }
        }
        out
    }

    /// The keyboard modes the program asked for.
    pub fn key_mode(&self) -> Mode {
        self.keys.mode()
    }

    /// What the pane shows of its program's status, if it changed since
    /// the last call: `Some(None)` when nothing is to be shown any more.
    pub fn take_status(&mut self) -> Option<Option<status::Summary>> {
        std::mem::take(&mut self.status_changed).then(|| self.shown.clone())
    }

    /// The text the program last put on the clipboard (OSC 52), once.
    pub fn take_clipboard(&mut self) -> Option<String> {
        self.clipboard.take()
    }

    /// The directory the program last said it is in (OSC 7), once.
    pub fn take_cwd(&mut self) -> Option<String> {
        self.cwd.take()
    }
}

/// OSC 7501 and what ends its records; true if the records may have
/// changed.
fn follow_status(records: &mut status::Records, s: &Seq, out: &mut Vec<u8>) -> bool {
    match *s {
        Seq::Ris => {
            records.reset();
            true
        }
        Seq::Osc { payload, bel } => {
            if let Some(body) = payload.strip_prefix(b"7501;") {
                if body == b"?" {
                    out.extend_from_slice(b"\x1b]7501;?");
                    out.extend_from_slice(if bel { b"\x07" } else { b"\x1b\\" });
                    return false;
                }
                // ESC ] and the terminator around the payload.
                let len = payload.len() + if bel { 3 } else { 4 };
                match status::parse(body, len) {
                    Some(r) => {
                        records.apply(r);
                        true
                    }
                    None => false,
                }
            } else if payload == b"133;A" || payload.starts_with(b"133;A;") {
                records.prompt();
                true
            } else {
                false
            }
        }
        Seq::Csi { .. } => false,
    }
}

fn first(params: &[u8]) -> u16 {
    seq::params(params).next().unwrap_or(0)
}

fn answer(set: &mut u16, s: &Seq, out: &mut Vec<u8>) {
    match *s {
        Seq::Ris => *set = defaults(),
        Seq::Csi {
            private,
            params,
            inter,
            fin,
        } => match (private, inter, fin) {
            (Some(b'?'), b"", b'h' | b'l') => {
                let on = fin == b'h';
                for p in seq::params(params) {
                    let Some(i) = index(p) else { continue };
                    // The mouse tracking modes replace one another, and
                    // resetting any turns tracking off (as vterm does).
                    if matches!(p, 1000 | 1002 | 1003) {
                        for m in [1000, 1002, 1003] {
                            *set &= !(1 << index(m).unwrap());
                        }
                    }
                    if on {
                        *set |= 1 << i;
                    } else {
                        *set &= !(1 << i);
                    }
                }
            }
            (Some(b'?'), b"$", b'p') => {
                let ps = first(params);
                let pm = match index(ps) {
                    Some(i) if *set & 1 << i != 0 => 1,
                    Some(_) => 2,
                    None => 0,
                };
                out.extend_from_slice(format!("\x1b[?{ps};{pm}$y").as_bytes());
            }
            (None, b"$", b'p') => {
                out.extend_from_slice(format!("\x1b[{};0$y", first(params)).as_bytes());
            }
            (Some(b'>'), b"", b'c') if first(params) == 0 => {
                out.extend_from_slice(b"\x1b[>0;10;1c");
            }
            (Some(b'>'), b"", b'q') if first(params) == 0 => {
                out.extend_from_slice(
                    format!("\x1bP>|fwterm {}\x1b\\", env!("CARGO_PKG_VERSION")).as_bytes(),
                );
            }
            // DECSTR, a soft reset: the cursor shown, cursor keys normal.
            (None, b"!", b'p') => {
                *set |= 1 << index(25).unwrap();
                *set &= !(1 << index(1).unwrap());
            }
            _ => {}
        },
        Seq::Osc { payload, bel } => colour_queries(payload, bel, out),
    }
}

/// OSC 10, 11 and 12 queries: `10;?` asks the text colour; `10;?;?` the
/// text and then the background (each item after the first is the next
/// number). A colour given instead of `?` would set it, which is not
/// supported: it is passed over.
fn colour_queries(payload: &[u8], bel: bool, out: &mut Vec<u8>) {
    let mut items = payload.split(|&b| b == b';');
    let base = match items.next() {
        Some(b"10") => 10u16,
        Some(b"11") => 11,
        Some(b"12") => 12,
        _ => return,
    };
    let (fg, bg) = colors();
    let end: &[u8] = if bel { b"\x07" } else { b"\x1b\\" };
    for (k, item) in items.enumerate() {
        let n = base + k as u16;
        if item != b"?" || n > 12 {
            continue;
        }
        let c = if n == 11 { bg } else { fg };
        let (r, g, b) = (c >> 16 & 0xFF, c >> 8 & 0xFF, c & 0xFF);
        out.extend_from_slice(
            format!("\x1b]{n};rgb:{r:02x}{r:02x}/{g:02x}{g:02x}/{b:02x}{b:02x}").as_bytes(),
        );
        out.extend_from_slice(end);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The colours are process-wide; tests that set them take turns.
    static COLOURS: std::sync::Mutex<()> = std::sync::Mutex::new(());

    fn ask(bytes: &[u8]) -> String {
        String::from_utf8(Scanner::default().feed(bytes)).unwrap()
    }

    #[test]
    fn device_attributes_and_version() {
        assert_eq!(ask(b"\x1b[>c"), "\x1b[>0;10;1c");
        assert_eq!(ask(b"\x1b[>0c"), "\x1b[>0;10;1c");
        assert_eq!(ask(b"\x1b[c"), "", "DA1 is the Watcher's");
        let v = ask(b"\x1b[>q");
        assert_eq!(
            v,
            format!("\x1bP>|fwterm {}\x1b\\", env!("CARGO_PKG_VERSION"))
        );
        assert_eq!(ask(b"\x1b[>0q"), v);
        assert_eq!(ask(b"\x1b[>1q"), "", "only the version is asked with 0");
    }

    #[test]
    fn decrqm_reports_the_modes_kept() {
        let mut s = Scanner::default();
        let q = |s: &mut Scanner, b: &[u8]| String::from_utf8(s.feed(b)).unwrap();
        assert_eq!(
            q(&mut s, b"\x1b[?2026$p"),
            "\x1b[?2026;2$y",
            "supported, not set"
        );
        assert_eq!(q(&mut s, b"\x1b[?2026h\x1b[?2026$p"), "\x1b[?2026;1$y");
        assert_eq!(q(&mut s, b"\x1b[?2026l\x1b[?2026$p"), "\x1b[?2026;2$y");
        assert_eq!(
            q(&mut s, b"\x1b[?25$p"),
            "\x1b[?25;1$y",
            "the cursor starts shown"
        );
        assert_eq!(q(&mut s, b"\x1b[?7$p"), "\x1b[?7;1$y", "autowrap starts on");
        assert_eq!(
            q(&mut s, b"\x1b[?2027$p"),
            "\x1b[?2027;0$y",
            "not recognized"
        );
        assert_eq!(
            q(&mut s, b"\x1b[?1004$p"),
            "\x1b[?1004;2$y",
            "focus reports: supported, not set (W4)"
        );
        assert_eq!(q(&mut s, b"\x1b[?1004h\x1b[?1004$p"), "\x1b[?1004;1$y");
        assert_eq!(q(&mut s, b"\x1b[?1004l\x1b[?1004$p"), "\x1b[?1004;2$y");
        assert_eq!(q(&mut s, b"\x1b[4$p"), "\x1b[4;0$y", "ANSI modes");
        assert_eq!(q(&mut s, b"\x1b[?1;2004h\x1b[?2004$p"), "\x1b[?2004;1$y");
        assert_eq!(q(&mut s, b"\x1b[?1$p"), "\x1b[?1;1$y");
        assert_eq!(q(&mut s, b"\x1b[!p\x1b[?1$p"), "\x1b[?1;2$y", "DECSTR");
        assert_eq!(q(&mut s, b"\x1bc\x1b[?2004$p"), "\x1b[?2004;2$y", "RIS");
    }

    #[test]
    fn mouse_modes_replace_one_another() {
        let mut s = Scanner::default();
        let q = |s: &mut Scanner, b: &[u8]| String::from_utf8(s.feed(b)).unwrap();
        q(&mut s, b"\x1b[?1000h\x1b[?1002h");
        assert_eq!(q(&mut s, b"\x1b[?1000$p"), "\x1b[?1000;2$y");
        assert_eq!(q(&mut s, b"\x1b[?1002$p"), "\x1b[?1002;1$y");
        q(&mut s, b"\x1b[?1000l");
        assert_eq!(
            q(&mut s, b"\x1b[?1002$p"),
            "\x1b[?1002;2$y",
            "any reset ends tracking"
        );
    }

    #[test]
    fn colour_queries_answer_in_kind() {
        let _turn = COLOURS.lock().unwrap_or_else(|p| p.into_inner());
        set_colors(0xFFE0E6ED, 0x0A0C10);
        assert_eq!(ask(b"\x1b]11;?\x1b\\"), "\x1b]11;rgb:0a0a/0c0c/1010\x1b\\");
        assert_eq!(ask(b"\x1b]10;?\x07"), "\x1b]10;rgb:e0e0/e6e6/eded\x07");
        assert_eq!(ask(b"\x1b]12;?\x07"), "\x1b]12;rgb:e0e0/e6e6/eded\x07");
        assert_eq!(
            ask(b"\x1b]10;?;?\x07"),
            "\x1b]10;rgb:e0e0/e6e6/eded\x07\x1b]11;rgb:0a0a/0c0c/1010\x07"
        );
        assert_eq!(ask(b"\x1b]11;#ffffff\x07"), "", "setting is not supported");
        assert_eq!(
            ask(b"\x1b]0;title\x07\x1b]4;1;?\x07"),
            "",
            "others are not answered"
        );
    }

    #[test]
    fn colors_cross_to_a_host_and_back() {
        let _turn = COLOURS.lock().unwrap_or_else(|p| p.into_inner());
        set_colors(0x123456, 0xABCDEF);
        assert_eq!(colors_arg(), "123456,abcdef");
        assert_eq!(parse_colors_arg(&colors_arg()), Some((0x123456, 0xABCDEF)));
        assert_eq!(parse_colors_arg("nope"), None);
    }

    #[test]
    fn replies_come_in_the_order_asked() {
        // A detection run: kitty, sync output, background, version.
        assert_eq!(
            ask(b"\x1b[?u\x1b[?2026$p\x1b[>q"),
            format!(
                "\x1b[?0u\x1b[?2026;2$y\x1bP>|fwterm {}\x1b\\",
                env!("CARGO_PKG_VERSION")
            )
        );
    }

    #[test]
    fn a_query_split_across_reads_is_answered_once() {
        let stream = b"out\x1b[?2026$pmore\x1b[>c";
        for cut in 0..=stream.len() {
            let mut s = Scanner::default();
            let mut r = s.feed(&stream[..cut]);
            r.extend(s.feed(&stream[cut..]));
            assert_eq!(r, b"\x1b[?2026;2$y\x1b[>0;10;1c", "cut at {cut}");
        }
    }

    #[test]
    fn program_status_is_followed_and_its_query_answered() {
        let mut s = Scanner::default();
        assert_eq!(ask(b"\x1b]7501;?\x1b\\"), "\x1b]7501;?\x1b\\");
        assert_eq!(ask(b"\x1b]7501;?\x07"), "\x1b]7501;?\x07");
        assert_eq!(s.take_status(), None, "nothing yet");
        s.feed(b"\x1b]7501;state=working:app=claude-code\x1b\\");
        let w = s.take_status().unwrap().unwrap();
        assert_eq!(
            (w.state, w.app.as_deref()),
            (status::State::Working, Some("claude-code"))
        );
        assert_eq!(s.take_status(), None, "taken");
        s.feed(b"\x1b]7501;state=working:app=claude-code\x1b\\");
        assert_eq!(s.take_status(), None, "the same again is no change");
        // "Allow?" in base64.
        s.feed(b"\x1b]7501;state=blocked:kind=permission:app=claude-code:msg=QWxsb3c/\x07");
        let b = s.take_status().unwrap().unwrap();
        assert_eq!(
            (b.state, b.msg.as_deref()),
            (status::State::Blocked, Some("Allow?"))
        );
        // A shell prompt ends a blocked record.
        s.feed(b"\x1b]133;A\x07");
        assert_eq!(s.take_status(), Some(None));
        s.feed(b"\x1b]7501;state=done\x1b\\");
        assert_eq!(s.take_status().unwrap().unwrap().state, status::State::Done);
        s.feed(b"\x1b]133;A\x07");
        assert_eq!(s.take_status(), None, "a prompt leaves done");
        s.feed(b"\x1bc");
        assert_eq!(s.take_status(), Some(None), "RIS ends done too");
        // Set and gone within one read: nothing changed.
        s.feed(b"\x1b]7501;state=done\x1b\\\x1bc");
        assert_eq!(s.take_status(), None);
    }

    #[test]
    fn a_report_cut_across_reads_is_read_whole() {
        let mut long = b"\x1b]7501;state=done:msg=".to_vec();
        // "abc" 500 times: 2000 bytes of base64, 1500 decoded.
        for _ in 0..500 {
            long.extend_from_slice(b"YWJj");
        }
        long.extend_from_slice(b"\x1b\\");
        for cut in [5, 100, 1500, long.len() - 1] {
            let mut s = Scanner::default();
            s.feed(&long[..cut]);
            s.feed(&long[cut..]);
            let d = s.take_status().unwrap().unwrap();
            assert_eq!(d.state, status::State::Done, "cut at {cut}");
        }
    }

    #[test]
    fn a_copy_longer_than_the_carry_arrives_whole_and_focus_reports_are_kept() {
        // 9,000 bytes of text, 12,000 of base64, cut into three reads.
        let mut stream = b"\x1b]52;c;".to_vec();
        stream.extend(std::iter::repeat(*b"QUFB").take(3000).flatten());
        stream.extend_from_slice(b"\x07\x1b]7;file:///tmp/work\x1b\\");
        let mut s = Scanner::default();
        for part in stream.chunks(5000) {
            assert!(s.feed(part).is_empty(), "neither is answered");
        }
        assert_eq!(s.take_clipboard().map(|t| t.len()), Some(9000));
        assert_eq!(s.take_clipboard(), None, "taken once");
        assert_eq!(s.take_cwd().as_deref(), Some("/tmp/work"));
        // A query never reaches the clipboard, and gets no reply.
        assert!(s.feed(b"\x1b]52;c;?\x07").is_empty());
        assert_eq!(s.take_clipboard(), None);
        // ?1004 crosses in the packed key mode, bit 6.
        s.feed(b"\x1b[?1004h");
        assert!(s.key_mode().focus);
        assert_eq!(s.key_mode().packed() & 0x40, 0x40);
        s.feed(b"\x1b[?1004l");
        assert!(!s.key_mode().focus);
        s.feed(b"\x1b[?1004h\x1bc");
        assert!(!s.key_mode().focus, "a reset ends it");
    }
}

#[cfg(test)]
mod bench {
    /// The whole scan on SGR-dense output (`cargo test --release --
    /// --ignored probes::bench --nocapture`): what the pane reader pays.
    #[test]
    #[ignore]
    fn bench() {
        let mut line = Vec::new();
        for i in 0..20 {
            line.extend_from_slice(format!("\x1b[38;5;{}mword{} ", i * 7 % 256, i).as_bytes());
        }
        line.extend_from_slice(b"\x1b[0m\r\n");
        let chunk: Vec<u8> = line.iter().copied().cycle().take(64 * 1024).collect();
        let plain: Vec<u8> = b"plain log line with no escapes at all, 52 bytes!!\r\n"
            .iter()
            .copied()
            .cycle()
            .take(64 * 1024)
            .collect();
        for (name, data) in [("SGR-dense", &chunk), ("plain text", &plain)] {
            let mut s = super::Scanner::default();
            let mut times = Vec::new();
            for _ in 0..41 {
                let start = std::time::Instant::now();
                for _ in 0..256 {
                    std::hint::black_box(s.feed(data));
                }
                times.push(start.elapsed().as_secs_f64());
            }
            times.sort_by(f64::total_cmp);
            let mib = 16.0;
            println!(
                "probes scan, {name}, 16 MiB per sample, {} samples: median {:.0} MiB/s, p90 {:.0} MiB/s",
                times.len(),
                mib / times[times.len() / 2],
                mib / times[times.len() * 9 / 10],
            );
        }
    }
}
