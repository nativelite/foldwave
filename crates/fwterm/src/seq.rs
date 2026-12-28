//! The control sequences in a pane's output, found as it is read (design
//! §8.7d): one pass over each chunk on the pane's reader, beside the log and
//! whether or not the emulator is parsing, for the scanners that must see
//! every byte (`keymode`, `probes`).
//!
//! Nothing is allocated for a sequence: each is handed to the caller as
//! slices of the chunk. Only a sequence cut off at the end of a chunk is
//! copied, to be finished with the next one, and only up to [`CARRY_MAX`]:
//! the longest the scanners read is an OSC 7501 report, at most 4096 bytes
//! by its specification, so anything longer (a sixel image) is passed over.

/// Longest sequence carried from one chunk into the next.
pub const CARRY_MAX: usize = 4096;
/// Longest OSC 52 (clipboard text, `oscs.rs`) carried: its base64 at the
/// most text it may set, and its `ESC ] 52 ; Pc ;` and terminator.
pub const OSC52_CARRY_MAX: usize = crate::oscs::CLIPBOARD_MAX / 3 * 4 + 64;

/// How much of a sequence that starts with `head` may be carried.
fn carry_max(head: &[u8]) -> usize {
    if head.starts_with(b"\x1b]52;") {
        OSC52_CARRY_MAX
    } else {
        CARRY_MAX
    }
}

/// A control sequence.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Seq<'a> {
    /// `CSI`: the private marker (`? > < =`), the parameter bytes (digits,
    /// `;`, `:`), the intermediate bytes and the final byte.
    Csi {
        private: Option<u8>,
        params: &'a [u8],
        inter: &'a [u8],
        fin: u8,
    },
    /// `OSC`: its payload, and whether BEL ended it (else `ST`).
    Osc { payload: &'a [u8], bel: bool },
    /// `ESC c`, a full reset.
    Ris,
}

/// A CSI's parameters as numbers: missing ones are 0, sub-parameters
/// (after `:`) are left out.
pub fn params(p: &[u8]) -> impl Iterator<Item = u16> + '_ {
    p.split(|&b| b == b';').map(|f| {
        f.iter()
            .take_while(|b| b.is_ascii_digit())
            .fold(0u16, |a, &b| {
                a.saturating_mul(10).saturating_add(u16::from(b - b'0'))
            })
    })
}

enum Parsed<'a> {
    Seq(usize, Seq<'a>),
    /// A string the scanners do not read (DCS, APC, PM, SOS), whole.
    Skip(usize),
    Incomplete,
    Not,
}

/// The sequence starting at `buf[at]` (an ESC).
fn parse(buf: &[u8], at: usize) -> Parsed<'_> {
    let n = buf.len();
    if at + 1 >= n {
        return Parsed::Incomplete;
    }
    match buf[at + 1] {
        b'c' => Parsed::Seq(2, Seq::Ris),
        b'[' => {
            let mut j = at + 2;
            let private = (j < n && matches!(buf[j], b'?' | b'>' | b'<' | b'=')).then(|| {
                j += 1;
                buf[j - 1]
            });
            let ps = j;
            while j < n && (buf[j].is_ascii_digit() || buf[j] == b';' || buf[j] == b':') {
                j += 1;
            }
            let pe = j;
            while j < n && (0x20..=0x2F).contains(&buf[j]) {
                j += 1;
            }
            if j >= n {
                return Parsed::Incomplete;
            }
            let fin = buf[j];
            if !(0x40..=0x7E).contains(&fin) {
                return Parsed::Not;
            }
            Parsed::Seq(
                j + 1 - at,
                Seq::Csi {
                    private,
                    params: &buf[ps..pe],
                    inter: &buf[pe..j],
                    fin,
                },
            )
        }
        b']' => {
            let body = at + 2;
            match buf[body..].iter().position(|&b| b == 0x07 || b == 0x1B) {
                None => Parsed::Incomplete,
                Some(k) if buf[body + k] == 0x07 => Parsed::Seq(
                    k + 3,
                    Seq::Osc {
                        payload: &buf[body..body + k],
                        bel: true,
                    },
                ),
                Some(k) if body + k + 1 >= n => Parsed::Incomplete,
                Some(k) if buf[body + k + 1] == b'\\' => Parsed::Seq(
                    k + 4,
                    Seq::Osc {
                        payload: &buf[body..body + k],
                        bel: false,
                    },
                ),
                // An ESC that is not ST abandons the OSC; it starts the next.
                Some(_) => Parsed::Not,
            }
        }
        b'P' | b'_' | b'^' | b'X' => {
            let body = at + 2;
            match buf[body..].windows(2).position(|w| w == b"\x1b\\") {
                Some(k) => Parsed::Skip(k + 4),
                None => Parsed::Incomplete,
            }
        }
        _ => Parsed::Not,
    }
}

/// Finds the control sequences in output given chunk by chunk.
#[derive(Debug, Default)]
pub struct Tokenizer {
    carry: Vec<u8>,
}

impl Tokenizer {
    /// Hands each complete sequence in `chunk` to `f`, in order, including
    /// one the last chunk ended inside.
    pub fn feed(&mut self, chunk: &[u8], mut f: impl FnMut(Seq)) {
        let mut from = 0;
        if !self.carry.is_empty() {
            let had = self.carry.len();
            let max = carry_max(&self.carry);
            let take = chunk.len().min(max.saturating_sub(had));
            let mut joined = std::mem::take(&mut self.carry);
            joined.extend_from_slice(&chunk[..take]);
            match parse(&joined, 0) {
                Parsed::Seq(len, s) => {
                    f(s);
                    from = len - had;
                }
                Parsed::Skip(len) => from = len - had,
                Parsed::Incomplete if take == chunk.len() && joined.len() < max => {
                    self.carry = joined;
                    return;
                }
                // Too long to be one the scanners want, or not a sequence:
                // read the chunk as it comes.
                Parsed::Incomplete | Parsed::Not => {}
            }
        }
        let mut i = from;
        while let Some(p) = chunk[i..].iter().position(|&b| b == 0x1B) {
            let at = i + p;
            match parse(chunk, at) {
                Parsed::Seq(len, s) => {
                    f(s);
                    i = at + len;
                }
                Parsed::Skip(len) => i = at + len,
                Parsed::Incomplete => {
                    if chunk.len() - at < carry_max(&chunk[at..]) {
                        self.carry = chunk[at..].to_vec();
                    }
                    return;
                }
                Parsed::Not => i = at + 1,
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Each sequence as text, so tests compare strings.
    fn seqs(chunks: &[&[u8]]) -> Vec<String> {
        let mut t = Tokenizer::default();
        let mut out = Vec::new();
        for c in chunks {
            t.feed(c, |s| {
                out.push(match s {
                    Seq::Csi {
                        private,
                        params,
                        inter,
                        fin,
                    } => format!(
                        "CSI {}{}{}{}",
                        private.map(|p| p as char).unwrap_or(' '),
                        String::from_utf8_lossy(params),
                        String::from_utf8_lossy(inter),
                        fin as char
                    ),
                    Seq::Osc { payload, bel } => {
                        format!(
                            "OSC {}{}",
                            String::from_utf8_lossy(payload),
                            if bel { " BEL" } else { "" }
                        )
                    }
                    Seq::Ris => "RIS".into(),
                })
            });
        }
        out
    }

    const STREAM: &[u8] =
        b"a\x1b[1;31mb\x1b[?2026$p\x1b]11;?\x1b\\\x1b]0;t\x07\x1bPq#0;2;0\x1b\\\x1b[>q\x1bcz";

    fn whole() -> Vec<String> {
        vec![
            "CSI  1;31m".into(),
            "CSI ?2026$p".into(),
            "OSC 11;?".into(),
            "OSC 0;t BEL".into(),
            "CSI >q".into(),
            "RIS".into(),
        ]
    }

    #[test]
    fn finds_each_kind_and_skips_dcs() {
        assert_eq!(seqs(&[STREAM]), whole());
    }

    #[test]
    fn a_stream_cut_at_every_point() {
        for cut in 0..=STREAM.len() {
            assert_eq!(
                seqs(&[&STREAM[..cut], &STREAM[cut..]]),
                whole(),
                "cut at {cut}"
            );
        }
    }

    #[test]
    fn one_byte_at_a_time() {
        let chunks: Vec<&[u8]> = STREAM.chunks(1).collect();
        assert_eq!(seqs(&chunks), whole());
    }

    #[test]
    fn a_long_sequence_is_passed_over_and_reading_goes_on() {
        let mut long = b"\x1b]0;".to_vec();
        long.extend(std::iter::repeat_n(b'x', 5000));
        long.extend_from_slice(b"\x07\x1b[?u");
        // Cut inside the long title: it is dropped, what follows is found.
        assert_eq!(seqs(&[&long[..10], &long[10..]]), vec!["CSI ?u"]);
    }

    #[test]
    fn an_esc_inside_an_osc_starts_the_next_sequence() {
        assert_eq!(seqs(&[b"\x1b]0;abc\x1b[?u"]), vec!["CSI ?u"]);
    }

    #[test]
    fn params_read_as_numbers() {
        assert_eq!(params(b"1;;2026").collect::<Vec<_>>(), vec![1, 0, 2026]);
        assert_eq!(params(b"4:3").collect::<Vec<_>>(), vec![4]);
        assert_eq!(params(b"").collect::<Vec<_>>(), vec![0]);
    }

    /// Scan speed on SGR-dense output (`cargo test --release -- --ignored
    /// seq::tests::bench --nocapture`).
    #[test]
    #[ignore]
    fn bench() {
        let mut line = Vec::new();
        for i in 0..20 {
            line.extend_from_slice(format!("\x1b[38;5;{}mword{} ", i * 7 % 256, i).as_bytes());
        }
        line.extend_from_slice(b"\x1b[0m\r\n");
        let chunk: Vec<u8> = line.iter().copied().cycle().take(64 * 1024).collect();
        let mut t = Tokenizer::default();
        let mut n = 0u64;
        let mut times = Vec::new();
        for _ in 0..41 {
            let start = std::time::Instant::now();
            for _ in 0..256 {
                t.feed(&chunk, |_| n += 1);
            }
            times.push(start.elapsed().as_secs_f64());
        }
        times.sort_by(f64::total_cmp);
        let mib = 256.0 * 64.0 / 1024.0;
        println!(
            "seq scan, 16 MiB per sample, {} samples: median {:.0} MiB/s, p90 {:.0} MiB/s ({} sequences)",
            times.len(),
            mib / times[times.len() / 2],
            mib / times[times.len() * 9 / 10],
            n
        );
    }
}
