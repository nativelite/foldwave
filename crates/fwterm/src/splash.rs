//! The fold: what a pane shows from its start until its program first
//! speaks (the founder's ask, 2026-12-07: a loading animation that is
//! foldwave's own).
//!
//! A point of light tears open into a line, the line tilts open into a disc
//! seen at an angle, a two-armed wave winding down into a bright core; when
//! the program prints its first character the disc tilts shut and is gone.
//! It is drawn in the grid like everything else here: each cell is an upper
//! half block, so a cell is two pixels, one above the other, each its own
//! colour, and the pane is a small picture `cols` wide and `2 * rows` high.
//!
//! The window's first panes show it at once and whole, about a second; in
//! a pane opened later a program that speaks within [`GRACE`] never shows
//! it. It takes no key and holds nothing back: the pane under it is live
//! throughout.

use std::time::{Duration, Instant};

/// A program this quick to speak is not waited for.
pub const GRACE: Duration = Duration::from_millis(120);
/// The point to the open disc.
pub const OPEN: Duration = Duration::from_millis(450);
/// The least the open disc is held before it closes.
pub const HOLD: Duration = Duration::from_millis(300);
/// The open disc to nothing.
pub const CLOSE: Duration = Duration::from_millis(260);
/// A program that never speaks is not waited for past this.
pub const LIMIT: Duration = Duration::from_secs(12);
/// Between frames while it shows: thirty a second.
pub const TICK: Duration = Duration::from_millis(33);

/// The smallest pane it is drawn in.
const MIN_ROWS: usize = 5;
const MIN_COLS: usize = 24;

/// Finds the first thing a program prints that a person would see: a
/// character other than a space, outside every escape sequence. A console
/// host's opening modes and title are not the program speaking.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Scan {
    state: State,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
enum State {
    #[default]
    Ground,
    Esc,
    /// `ESC` and intermediates, before the final byte.
    EscInter,
    Csi,
    /// A string (`OSC`, `DCS`, `APC`, `PM`, `SOS`) up to `BEL` or `ST`.
    Str,
    StrEsc,
}

impl Scan {
    /// Take the next bytes of output: whether something to see is in them.
    pub fn feed(&mut self, bytes: &[u8]) -> bool {
        for &b in bytes {
            self.state = match (self.state, b) {
                (State::Ground, 0x1b) => State::Esc,
                (State::Ground, 0x21..=0x7e | 0x80..) => return true,
                (State::Ground, _) => State::Ground,
                (State::Esc, b'[') => State::Csi,
                (State::Esc, b']' | b'P' | b'^' | b'_' | b'X') => State::Str,
                (State::Esc | State::EscInter, 0x20..=0x2f) => State::EscInter,
                (State::Esc | State::EscInter, 0x1b) => State::Esc,
                (State::Esc | State::EscInter, _) => State::Ground,
                (State::Csi, 0x40..=0x7e) => State::Ground,
                (State::Csi, 0x1b) => State::Esc,
                (State::Csi, _) => State::Csi,
                (State::Str, 0x07) => State::Ground,
                (State::Str | State::StrEsc, 0x1b) => State::StrEsc,
                (State::StrEsc, b'\\') => State::Ground,
                (State::Str | State::StrEsc, _) => State::Str,
            };
        }
        false
    }
}

/// One pane's fold, from the pane's start.
///
/// Once it shows it plays through: it opens whole and holds a moment
/// before it closes, however soon the program speaks, so it is never a
/// flicker. A window's first panes show it at once ([`Fold::at_launch`]);
/// a pane opened later waits [`GRACE`] first, and a quick program there
/// never shows it.
#[derive(Debug, Clone, Copy)]
pub struct Fold {
    born: Instant,
    /// What the caption counts from: the pane's start, or the window's.
    since: Instant,
    /// How long the program is given before the fold shows.
    grace: Duration,
    /// When the program spoke (or was given up on).
    spoke: Option<Instant>,
}

/// Where a fold is at some moment.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Stage {
    /// Not shown yet: the program may still be quick.
    Waiting,
    /// Shown, this open (0 a point, 1 the whole disc), `t` seconds in.
    Showing { open: f32, t: f32 },
    /// Over: nothing more to draw.
    Done,
}

impl Fold {
    pub fn new(now: Instant) -> Fold {
        Fold {
            born: now,
            since: now,
            grace: GRACE,
            spoke: None,
        }
    }

    /// The fold of a pane the window opens with: shown at once, and its
    /// caption counts from `begun`, when fwterm itself started.
    pub fn at_launch(self, begun: Instant) -> Fold {
        Fold {
            since: begun,
            grace: Duration::ZERO,
            ..self
        }
    }

    /// How long the program has been waited for.
    pub fn waited(&self, now: Instant) -> Duration {
        self.spoke
            .unwrap_or(now)
            .saturating_duration_since(self.since)
    }

    /// The program spoke: the fold closes once it has played through.
    /// Asked again, nothing changes.
    pub fn close(&mut self, now: Instant) {
        self.spoke.get_or_insert(now);
    }

    pub fn stage(&mut self, now: Instant) -> Stage {
        if self.spoke.is_none() && now.saturating_duration_since(self.born) >= LIMIT {
            self.spoke = Some(self.born + LIMIT);
        }
        let shown_from = self.born + self.grace;
        match self.spoke {
            Some(spoke) if spoke < shown_from => return Stage::Done,
            None if now < shown_from => return Stage::Waiting,
            _ => {}
        }
        let shown = now.saturating_duration_since(shown_from);
        let t = shown.as_secs_f32();
        let opening = (t / OPEN.as_secs_f32()).min(1.0);
        let Some(spoke) = self.spoke else {
            return Stage::Showing { open: opening, t };
        };
        let closes = spoke.max(shown_from + OPEN + HOLD);
        if now < closes {
            return Stage::Showing { open: opening, t };
        }
        let gone = now.saturating_duration_since(closes).as_secs_f32() / CLOSE.as_secs_f32();
        if gone >= 1.0 {
            Stage::Done
        } else {
            Stage::Showing {
                open: 1.0 - gone,
                t,
            }
        }
    }
}

/// The three colours it is made of, `0xRRGGBB`: what is behind it, the wave
/// (the theme's lilac) and the core (its accent).
#[derive(Debug, Clone, Copy)]
pub struct Colours {
    pub back: u32,
    pub wave: u32,
    pub core: u32,
}

fn channels(c: u32) -> [f32; 3] {
    [
        ((c >> 16) & 0xff) as f32,
        ((c >> 8) & 0xff) as f32,
        (c & 0xff) as f32,
    ]
}

fn mix(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    let t = t.clamp(0.0, 1.0);
    [
        a[0] + (b[0] - a[0]) * t,
        a[1] + (b[1] - a[1]) * t,
        a[2] + (b[2] - a[2]) * t,
    ]
}

fn pack(c: [f32; 3]) -> u32 {
    0xFF00_0000 | (c[0] as u32) << 16 | (c[1] as u32) << 8 | c[2] as u32
}

fn ease(x: f32) -> f32 {
    let x = x.clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

/// The disc's half width and greatest half height in pixels, for a picture
/// `cols` wide and `disc_rows` cells high.
fn radii(cols: usize, disc_rows: usize) -> (f32, f32) {
    let a = (cols as f32 / 2.0 - 2.0).min(44.0);
    let b = (a * 0.42).min(disc_rows as f32 - 1.0);
    (a, b)
}

/// The colour of the pixel `(x, y)` from the disc's centre, `t` seconds in
/// and `open` open; `None` where the pane shows through.
fn pixel(x: f32, y: f32, t: f32, open: f32, radii: (f32, f32), c: &Colours) -> Option<u32> {
    use std::f32::consts::TAU;
    let (back, wave, core_c) = (channels(c.back), channels(c.wave), channels(c.core));
    // First the tear grows from a point, then the disc tilts open: a disc
    // seen edge on is a line.
    let grow = ease(open / 0.3);
    // Open, it rocks a little, as a thing with depth does.
    let tilt = ease((open - 0.3) / 0.7) * (0.9 + 0.1 * (t * 1.1).sin());
    let a = (radii.0 * grow).max(1.0);
    let b = (radii.1 * tilt).max(0.55);
    let (u, v) = (x / a, y / b);
    // The well: the middle of the disc sinks away from the viewer, so what
    // shows at a pixel near the core lies a little further up the disc.
    let flat = u.hypot(v);
    let v = v + 0.55 * tilt / (1.0 + 6.0 * flat) * (1.0 - flat.min(1.0));
    let r = u.hypot(v);
    // The flare: the tear stays, a streak of light through the core.
    let flare = (-y.abs() / 0.8).exp() * (-(x.abs() / (a * 0.85)).powi(2)).exp() * 0.8;
    if r >= 1.0 {
        if flare < 0.04 {
            return None;
        }
        return Some(pack(mix(back, mix(wave, core_c, 0.5), flare)));
    }
    // Two arms winding inward, faster the nearer the core.
    let phase = 1.25 / (r + 0.16) + v.atan2(u) / TAU * 2.0 - t * 1.3;
    let arms = (0.5 + 0.5 * (TAU * phase).sin()).powi(2) * (r / 0.25).min(1.0);
    let reach = 0.3 + 0.7 * (1.0 - r).powf(0.7);
    // The half of the disc nearer the viewer is the brighter.
    let near = 0.6 + 0.4 * v.clamp(-1.0, 1.0);
    let core = (-(r / 0.18).powi(2)).exp();
    let rim = (-((1.0 - r) / 0.06).powi(2)).exp() * 0.5 * near;
    let edge = ((1.0 - r) / 0.08).min(1.0);
    let alpha = (arms * reach * near * 1.25 + rim) * edge + core * 1.3 + flare;
    let colour = mix(wave, core_c, 1.15 - r * 1.5);
    let colour = mix(colour, [255.0; 3], core * 0.95 + flare * 0.5);
    Some(pack(mix(back, colour, alpha)))
}

/// Where the picture and its caption sit in a pane of `rows x cols`: the
/// disc's first row and how many rows it has, and the caption's row.
/// `None` in a pane too small for it.
pub fn place(rows: usize, cols: usize) -> Option<(usize, usize, usize)> {
    if rows < MIN_ROWS || cols < MIN_COLS {
        return None;
    }
    let disc = (rows - 2).min(17);
    let top = (rows - disc - 1) / 2;
    Some((top, disc, top + disc))
}

/// Draw the disc into a pane of `rows x cols`: `put(row, col, upper,
/// lower)` for each cell it covers, the colours of its two pixels (`None`
/// where the pane shows through, in at most one of the two).
pub fn draw(
    rows: usize,
    cols: usize,
    t: f32,
    open: f32,
    colours: &Colours,
    mut put: impl FnMut(usize, usize, Option<u32>, Option<u32>),
) {
    let Some((top, disc, _)) = place(rows, cols) else {
        return;
    };
    let radii = radii(cols, disc);
    let (cx, cy) = (cols as f32 / 2.0, disc as f32);
    for row in 0..disc {
        for col in 0..cols {
            let x = col as f32 + 0.5 - cx;
            let at = |half: usize| {
                let y = (row * 2 + half) as f32 + 0.5 - cy;
                pixel(x, y, t, open, radii, colours)
            };
            let (upper, lower) = (at(0), at(1));
            if upper.is_some() || lower.is_some() {
                put(top + row, col, upper, lower);
            }
        }
    }
}

/// How a part of the caption is coloured.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tone {
    Accent,
    Dim,
}

/// What fwterm's own start took, for the caption and the start trace: the
/// window to open, the renderer to start, and the panes to be made.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct StartTimes {
    pub window: Duration,
    pub renderer: Duration,
    pub panes: Duration,
}

/// The line under the disc, and the column it starts at to sit centred in
/// `cols`: `FOLD ›`, the program waited for and for how long; where there
/// is room, what fwterm's own start took, so a slow start says where it
/// went.
pub fn caption(
    program: &str,
    waited: Duration,
    start: &StartTimes,
    cols: usize,
) -> (usize, Vec<(char, Tone)>) {
    let name = program
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or(program)
        .trim_end_matches(".exe");
    let lead = "FOLD ›";
    let short = format!("  {name}  {:.1} s", waited.as_secs_f32());
    let long = format!(
        "{short}  ·  window {} ms  ·  renderer {} ms  ·  panes {} ms",
        start.window.as_millis(),
        start.renderer.as_millis(),
        start.panes.as_millis()
    );
    let width = |s: &str| lead.chars().count() + s.chars().count();
    let rest = if width(&long) + 2 <= cols {
        long
    } else if width(&short) + 2 <= cols {
        short
    } else {
        String::new()
    };
    let line: Vec<(char, Tone)> = lead
        .chars()
        .map(|c| (c, Tone::Accent))
        .chain(rest.chars().map(|c| (c, Tone::Dim)))
        .collect();
    (cols.saturating_sub(line.len()) / 2, line)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_console_hosts_opening_is_not_the_program_speaking() {
        let mut s = Scan::default();
        // Modes, a clear, a title, a charset, spaces and newlines.
        assert!(!s.feed(b"\x1b[?9001h\x1b[?1004h\x1b[2J\x1b[m\x1b[H"));
        assert!(!s.feed(b"\x1b]0;C:\\Program Files\\PowerShell\\7\\pwsh.exe\x07"));
        assert!(!s.feed(b"\x1b]2;title\x1b\\\x1b(B\x1b[?25h \r\n\t"));
        assert!(!s.feed(b"\x1bP1$r0m\x1b\\"));
        assert!(s.feed(b"\x1b[32mP"), "a letter is");
        // Split anywhere, the answer is the same.
        let whole = b"\x1b[?25l\x1b]0;a title\x07\x1b[1;1H$ ";
        for cut in 0..whole.len() {
            let mut s = Scan::default();
            let first = s.feed(&whole[..cut]);
            let spoke = first || s.feed(&whole[cut..]);
            assert!(spoke, "cut at {cut}");
            assert!(
                !first || cut > whole.len() - 2,
                "not before the $, cut {cut}"
            );
        }
        assert!(Scan::default().feed("é".as_bytes()));
    }

    #[test]
    fn a_fold_plays_through_once_shown_and_a_quick_program_never_shows_it() {
        let t0 = Instant::now();
        let at = |ms: u64| t0 + Duration::from_millis(ms);
        let open = |f: &mut Fold, ms| match f.stage(at(ms)) {
            Stage::Showing { open, .. } => open,
            other => panic!("at {ms} ms: {other:?}"),
        };
        // A later pane whose program speaks within the grace: never shown.
        let mut quick = Fold::new(t0);
        assert_eq!(quick.stage(at(50)), Stage::Waiting);
        quick.close(at(80));
        assert_eq!(quick.stage(at(81)), Stage::Done);
        assert_eq!(quick.stage(at(500)), Stage::Done);
        // One that speaks just after the fold showed: it still opens whole,
        // holds, and only then closes.
        let mut soon = Fold::new(t0);
        assert!(open(&mut soon, 150) < 0.1);
        soon.close(at(160));
        soon.close(at(300)); // asked twice: the first stands
        assert_eq!(open(&mut soon, 120 + 450), 1.0);
        assert_eq!(open(&mut soon, 120 + 450 + 299), 1.0);
        let half = open(&mut soon, 120 + 450 + 300 + 130);
        assert!(half > 0.4 && half < 0.6, "{half}");
        assert_eq!(soon.stage(at(120 + 450 + 300 + 261)), Stage::Done);
        assert_eq!(soon.waited(at(5000)), Duration::from_millis(160));
        // A slow one closes when its program speaks.
        let mut slow = Fold::new(t0);
        assert_eq!(open(&mut slow, 1999), 1.0);
        slow.close(at(2000));
        assert!(open(&mut slow, 2130) < 0.6);
        assert_eq!(slow.stage(at(2261)), Stage::Done);
        // The window's first panes: at once, counted from fwterm's start,
        // whole even for a program that spoke before the first frame.
        let mut first = Fold::new(at(200)).at_launch(t0);
        first.close(at(210));
        assert!(open(&mut first, 201) < 0.1);
        assert_eq!(open(&mut first, 200 + 450 + 200), 1.0);
        assert_eq!(first.stage(at(200 + 450 + 300 + 261)), Stage::Done);
        assert_eq!(first.waited(at(900)), Duration::from_millis(210));
        // One that never speaks is let go.
        let mut silent = Fold::new(t0);
        assert_eq!(open(&mut silent, 11_000), 1.0);
        assert!(open(&mut silent, 12_100) < 1.0);
        assert_eq!(silent.stage(at(12_400)), Stage::Done);
    }

    #[test]
    fn the_disc_is_a_point_then_a_line_then_fills_its_place() {
        let colours = Colours {
            back: 0x060b12,
            wave: 0xb9a6ff,
            core: 0x5ef2ff,
        };
        let cells = |open: f32| {
            let mut seen: Vec<(usize, usize)> = Vec::new();
            draw(20, 80, 0.5, open, &colours, |r, c, up, low| {
                assert!(up.is_some() || low.is_some());
                seen.push((r, c));
            });
            seen
        };
        let (top, disc, caption) = place(20, 80).unwrap();
        assert_eq!((top, disc, caption), (1, 17, 18));
        let rows_of = |cells: &[(usize, usize)]| {
            let mut rows: Vec<usize> = cells.iter().map(|c| c.0).collect();
            rows.sort_unstable();
            rows.dedup();
            rows
        };
        let point = cells(0.02);
        let line = cells(0.3);
        let full = cells(1.0);
        assert!(point.len() < line.len() && line.len() < full.len());
        assert!(
            rows_of(&line).len() <= 3,
            "edge on, the disc is a line and its glow"
        );
        assert!(rows_of(&full).len() >= 9);
        // Always inside its place, and the same on both sides of the middle
        // in extent.
        for &(r, c) in &full {
            assert!(r >= top && r < top + disc && c < 80);
        }
        let (left, right) = (
            full.iter().map(|c| c.1).min().unwrap(),
            full.iter().map(|c| c.1).max().unwrap(),
        );
        assert_eq!(left, 79 - right);
        // The core is the brightest thing in it.
        let (mut best, mut at) = (0, (0, 0));
        draw(20, 80, 0.5, 1.0, &colours, |r, c, up, low| {
            for px in [up, low].into_iter().flatten() {
                let light = (px >> 16 & 0xff) + (px >> 8 & 0xff) + (px & 0xff);
                if light > best {
                    (best, at) = (light, (r, c));
                }
            }
        });
        assert!(best > 3 * 0xe0, "nearly white: {best}");
        assert!(
            at.0.abs_diff(top + disc / 2) <= 1 && at.1.abs_diff(40) <= 3,
            "{at:?}"
        );
        // Too small a pane: nothing.
        assert!(place(4, 80).is_none() && place(20, 23).is_none());
        draw(4, 80, 0.5, 1.0, &colours, |_, _, _, _| panic!("drawn"));
    }

    #[test]
    fn the_caption_names_the_program_and_fits() {
        let ms = Duration::from_millis;
        let text = |cols| {
            let start = StartTimes {
                window: ms(12),
                renderer: ms(180),
                panes: ms(95),
            };
            let (at, line) = caption(
                "C:\\Program Files\\PowerShell\\7\\pwsh.exe",
                ms(1240),
                &start,
                cols,
            );
            (at, line.iter().map(|c| c.0).collect::<String>())
        };
        let (at, wide) = text(100);
        assert_eq!(
            wide,
            "FOLD ›  pwsh  1.2 s  ·  window 12 ms  ·  renderer 180 ms  ·  panes 95 ms"
        );
        assert_eq!(at, (100 - wide.chars().count()) / 2);
        assert_eq!(text(40).1, "FOLD ›  pwsh  1.2 s");
        assert_eq!(text(12).1, "FOLD ›");
        let (_, line) = caption("/bin/bash", ms(300), &StartTimes::default(), 30);
        assert_eq!(line[0].1, Tone::Accent);
        assert_eq!(line.last().unwrap().1, Tone::Dim);
        assert!(line
            .iter()
            .map(|c| c.0)
            .collect::<String>()
            .contains("bash"));
    }
}
