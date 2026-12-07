//! The fold: what a pane shows from its start until its program first
//! speaks (the founder's ask, 2026-12-07: a loading animation that is
//! foldwave's own).
//!
//! A point of light tears open into a line, the line tilts open into a disc
//! seen at an angle, a two-armed wave winding down into a bright core, and
//! the pane drifts toward it while it waits. When the program prints its
//! first character the pane goes through: the disc turns to face the
//! viewer, rushes out past the edges and is gone. A program given up on
//! gets no such arrival: the disc tilts shut.
//!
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
/// Through the disc, once the program has spoken.
pub const THROUGH: Duration = Duration::from_millis(420);
/// The open disc tilting shut, for a program given up on.
pub const CLOSE: Duration = Duration::from_millis(260);
/// A program that never speaks is not waited for past this.
pub const LIMIT: Duration = Duration::from_secs(30);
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
    /// When the program spoke, or was given up on (`gave_up`).
    spoke: Option<Instant>,
    gave_up: bool,
}

/// Where a fold is at some moment.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Stage {
    /// Not shown yet: the program may still be quick.
    Waiting,
    /// Shown `t` seconds: this open (0 a point, 1 the whole disc) and this
    /// far through it (0 before it, 1 past it).
    Showing { open: f32, t: f32, through: f32 },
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
            gave_up: false,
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

    /// The program spoke: the pane goes through once the fold has opened
    /// and held. Asked again, nothing changes.
    pub fn close(&mut self, now: Instant) {
        self.spoke.get_or_insert(now);
    }

    /// The program is not waited for any longer (it ended, or never
    /// spoke): the disc tilts shut. Nothing changes if it spoke.
    pub fn give_up(&mut self, now: Instant) {
        if self.spoke.is_none() {
            self.spoke = Some(now);
            self.gave_up = true;
        }
    }

    pub fn stage(&mut self, now: Instant) -> Stage {
        if now.saturating_duration_since(self.born) >= LIMIT {
            self.give_up(self.born + LIMIT);
        }
        let shown_from = self.born + self.grace;
        match self.spoke {
            Some(spoke) if spoke < shown_from => return Stage::Done,
            None if now < shown_from => return Stage::Waiting,
            _ => {}
        }
        let shown = now.saturating_duration_since(shown_from);
        let t = shown.as_secs_f32();
        let open = (t / OPEN.as_secs_f32()).min(1.0);
        let waiting = Stage::Showing {
            open,
            t,
            through: 0.0,
        };
        let Some(spoke) = self.spoke else {
            return waiting;
        };
        let ends = spoke.max(shown_from + OPEN + HOLD);
        if now < ends {
            return waiting;
        }
        let over = if self.gave_up { CLOSE } else { THROUGH };
        let gone = now.saturating_duration_since(ends).as_secs_f32() / over.as_secs_f32();
        if gone >= 1.0 {
            Stage::Done
        } else if self.gave_up {
            Stage::Showing {
                open: 1.0 - gone,
                t,
                through: 0.0,
            }
        } else {
            Stage::Showing {
                open: 1.0,
                t,
                through: gone,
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

/// The disc's half width and greatest half height in pixels at rest, for
/// a picture `cols` wide whose disc has `disc_rows` cells.
fn radii(cols: usize, disc_rows: usize) -> (f32, f32) {
    let a = (cols as f32 / 2.0 - 2.0).min(44.0);
    let b = (a * 0.42).min(disc_rows as f32 - 1.0);
    (a, b)
}

/// How the disc stands at one moment: worked out once a frame.
struct View {
    t: f32,
    /// Half width and half height on screen, in pixels.
    a: f32,
    b: f32,
    /// How far the middle sinks away from the viewer.
    sink: f32,
    /// The tear's own light, gone once the disc is open.
    flare: f32,
    /// 0 seen at an angle, 1 facing the viewer.
    face: f32,
    through: f32,
    /// What is left of it past the middle of the way through.
    fade: f32,
}

impl View {
    fn new(t: f32, open: f32, through: f32, radii: (f32, f32)) -> View {
        // First the tear grows from a point, then the disc tilts open: a
        // disc seen edge on is a line. Open, it rocks a little, as a thing
        // with depth does.
        let grow = ease(open / 0.3);
        let tilt = ease((open - 0.3) / 0.7);
        let rock = 0.9 + 0.1 * (t * 1.1).sin();
        // The pane drifts toward it while it waits, and then goes through:
        // the disc turns to face the viewer and rushes out past the edges.
        let near = 1.0 - 0.18 * (-t / 2.5).exp();
        let zoom = near * (1.0 + 9.0 * through.powi(3));
        let face = ease(through);
        let a = (radii.0 * grow * zoom).max(1.0);
        let b = ((radii.1 * tilt * rock * (1.0 - face) + radii.0 * face) * zoom).max(0.55);
        View {
            t,
            a,
            b,
            sink: 0.55 * tilt * (1.0 - face),
            flare: 0.8 * (1.0 - tilt),
            face,
            through,
            fade: 1.0 - ease((through - 0.45) / 0.55),
        }
    }

    /// The colour of the pixel `(x, y)` from the disc's centre; `None`
    /// where the pane shows through.
    fn pixel(&self, x: f32, y: f32, c: &Colours) -> Option<u32> {
        use std::f32::consts::TAU;
        let (back, wave, core_c) = (channels(c.back), channels(c.wave), channels(c.core));
        let (u, v) = (x / self.a, y / self.b);
        // The well: the middle of the disc sinks away from the viewer, so
        // what shows at a pixel near the core lies a little further up it.
        let flat = u.hypot(v);
        let v = v + self.sink / (1.0 + 6.0 * flat) * (1.0 - flat.min(1.0));
        let r = u.hypot(v);
        let flare = if self.flare > 0.0 {
            (-y.abs() / 0.8).exp() * (-(x.abs() / (self.a * 0.85)).powi(2)).exp() * self.flare
        } else {
            0.0
        };
        if r >= 1.0 {
            if flare < 0.04 {
                return None;
            }
            return Some(pack(mix(back, mix(wave, core_c, 0.5), flare)));
        }
        // Two arms winding inward, faster the nearer the core.
        let phase = 1.25 / (r + 0.16) + v.atan2(u) / TAU * 2.0 - self.t * 1.3 - self.through * 2.5;
        let arms = (0.5 + 0.5 * (TAU * phase).sin()).powi(2) * (r / 0.25).min(1.0);
        let reach = 0.3 + 0.7 * (1.0 - r).powf(0.7);
        // Seen at an angle, the half nearer the viewer is the brighter.
        let near = (0.6 + 0.4 * v.clamp(-1.0, 1.0)) * (1.0 - self.face) + self.face;
        let core = (-(r / 0.18).powi(2)).exp();
        let rim = (-((1.0 - r) / 0.06).powi(2)).exp() * 0.5 * near;
        let edge = ((1.0 - r) / 0.08).min(1.0);
        let alpha =
            ((arms * reach * near * 1.25 + rim) * edge + core * 1.3 + flare).min(1.0) * self.fade;
        if alpha < 0.02 {
            return None;
        }
        let colour = mix(wave, core_c, 1.15 - r * 1.5);
        let colour = mix(colour, [255.0; 3], core * 0.95 * (1.0 - 0.5 * self.through));
        Some(pack(mix(back, colour, alpha)))
    }
}

/// Where the disc at rest and its caption sit in a pane of `rows x cols`:
/// the disc's first row and how many rows it has, and the caption's row.
/// `None` in a pane too small for it.
pub fn place(rows: usize, cols: usize) -> Option<(usize, usize, usize)> {
    if rows < MIN_ROWS || cols < MIN_COLS {
        return None;
    }
    let disc = (rows - 2).min(17);
    let top = (rows - disc - 1) / 2;
    Some((top, disc, top + disc))
}

/// Draw the fold into a pane of `rows x cols`, `t` seconds shown, `open`
/// open and `through` it: `put(row, col, upper, lower)` for each cell it
/// covers, the colours of its two pixels (`None` where the pane shows
/// through, in at most one of the two). Going through, it covers the pane.
pub fn draw(
    rows: usize,
    cols: usize,
    (t, open, through): (f32, f32, f32),
    colours: &Colours,
    mut put: impl FnMut(usize, usize, Option<u32>, Option<u32>),
) {
    let Some((top, disc, _)) = place(rows, cols) else {
        return;
    };
    let view = View::new(t, open, through, radii(cols, disc));
    // The disc's centre, in pixels from the pane's top left.
    let (cx, cy) = (cols as f32 / 2.0, (top * 2 + disc) as f32);
    // Only the rows and columns it can reach.
    let reach_y = view.b + 3.0;
    let reach_x = view.a * if view.flare > 0.0 { 2.0 } else { 1.0 } + 1.0;
    let first = ((cy - reach_y) / 2.0).floor().max(0.0) as usize;
    let last = (((cy + reach_y) / 2.0).ceil() as usize).min(rows);
    let left = (cx - reach_x).floor().max(0.0) as usize;
    let right = ((cx + reach_x).ceil() as usize).min(cols);
    for row in first..last {
        for col in left..right {
            let x = col as f32 + 0.5 - cx;
            let at = |half: usize| view.pixel(x, (row * 2 + half) as f32 + 0.5 - cy, colours);
            let (upper, lower) = (at(0), at(1));
            if upper.is_some() || lower.is_some() {
                put(row, col, upper, lower);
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
        // How open and how far through, while it shows.
        let seen = |f: &mut Fold, ms| match f.stage(at(ms)) {
            Stage::Showing { open, through, .. } => (open, through),
            other => panic!("at {ms} ms: {other:?}"),
        };
        // A later pane whose program speaks within the grace: never shown.
        let mut quick = Fold::new(t0);
        assert_eq!(quick.stage(at(50)), Stage::Waiting);
        quick.close(at(80));
        assert_eq!(quick.stage(at(81)), Stage::Done);
        assert_eq!(quick.stage(at(500)), Stage::Done);
        // One that speaks just after the fold showed: it still opens whole,
        // holds, and only then is gone through.
        let mut soon = Fold::new(t0);
        assert!(seen(&mut soon, 150).0 < 0.1);
        soon.close(at(160));
        soon.close(at(300)); // asked twice: the first stands
        soon.give_up(at(310)); // and it spoke: not given up on
        assert_eq!(seen(&mut soon, 120 + 450), (1.0, 0.0));
        assert_eq!(seen(&mut soon, 120 + 450 + 299), (1.0, 0.0));
        let (open, half) = seen(&mut soon, 120 + 450 + 300 + 210);
        assert!(open == 1.0 && half > 0.4 && half < 0.6, "{half}");
        assert_eq!(soon.stage(at(120 + 450 + 300 + 421)), Stage::Done);
        assert_eq!(soon.waited(at(5000)), Duration::from_millis(160));
        // A slow one goes through when its program speaks.
        let mut slow = Fold::new(t0);
        assert_eq!(seen(&mut slow, 1999), (1.0, 0.0));
        slow.close(at(2000));
        assert!(seen(&mut slow, 2130).1 > 0.2);
        assert_eq!(slow.stage(at(2421)), Stage::Done);
        // The window's first panes: at once, counted from fwterm's start,
        // whole even for a program that spoke before the first frame.
        let mut first = Fold::new(at(200)).at_launch(t0);
        first.close(at(210));
        assert!(seen(&mut first, 201).0 < 0.1);
        assert_eq!(seen(&mut first, 200 + 450 + 200), (1.0, 0.0));
        assert_eq!(first.stage(at(200 + 450 + 300 + 421)), Stage::Done);
        assert_eq!(first.waited(at(900)), Duration::from_millis(210));
        // One that never speaks is let go: no arrival, the disc tilts shut.
        let mut silent = Fold::new(t0);
        assert_eq!(seen(&mut silent, 29_000), (1.0, 0.0));
        let (open, through) = seen(&mut silent, 30_100);
        assert!(open < 1.0 && through == 0.0);
        assert_eq!(silent.stage(at(30_400)), Stage::Done);
        // So is one that ended without a word.
        let mut ended = Fold::new(t0);
        ended.give_up(at(1000));
        assert!(seen(&mut ended, 1100).0 < 1.0);
        assert_eq!(ended.stage(at(1261)), Stage::Done);
    }

    #[test]
    fn the_disc_is_a_point_then_a_line_then_fills_its_place_and_is_gone_through() {
        let colours = Colours {
            back: 0x060b12,
            wave: 0xb9a6ff,
            core: 0x5ef2ff,
        };
        let cells = |t: f32, open: f32, through: f32| {
            let mut seen: Vec<(usize, usize)> = Vec::new();
            draw(20, 80, (t, open, through), &colours, |r, c, up, low| {
                assert!(up.is_some() || low.is_some());
                assert!(r < 20 && c < 80, "inside the pane");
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
        let point = cells(0.01, 0.02, 0.0);
        let line = cells(0.13, 0.3, 0.0);
        let full = cells(0.5, 1.0, 0.0);
        assert!(point.len() < line.len() && line.len() < full.len());
        assert!(
            rows_of(&line).len() <= 3,
            "edge on, the disc is a line and its glow"
        );
        assert!(rows_of(&full).len() >= 9);
        // At rest it stays inside its place, the same on both sides of the
        // middle in extent, and the line it opened from is gone.
        for &(r, _) in &full {
            assert!(r >= top && r < top + disc);
        }
        let (left, right) = (
            full.iter().map(|c| c.1).min().unwrap(),
            full.iter().map(|c| c.1).max().unwrap(),
        );
        assert_eq!(left, 79 - right);
        assert!(left > 0, "nothing reaches the pane's edge: {left}");
        // It grows as the pane drifts toward it.
        assert!(cells(8.0, 1.0, 0.0).len() > full.len());
        // The core is the brightest thing in it.
        let (mut best, mut at) = (0, (0, 0));
        draw(20, 80, (0.5, 1.0, 0.0), &colours, |r, c, up, low| {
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
        // Going through, it rushes out over the whole pane, then is gone.
        let entering = cells(3.0, 1.0, 0.5);
        assert!(rows_of(&entering).len() == 20, "every row");
        assert!(entering.len() > 2 * full.len());
        assert!(cells(3.0, 1.0, 0.999).is_empty());
        // Too small a pane: nothing.
        assert!(place(4, 80).is_none() && place(20, 23).is_none());
        draw(4, 80, (0.5, 1.0, 0.0), &colours, |_, _, _, _| {
            panic!("drawn")
        });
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
