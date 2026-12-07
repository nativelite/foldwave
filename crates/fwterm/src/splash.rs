//! The fold: what a pane shows from its start until its program first
//! speaks (the founder's asks, 2026-12-07: a loading animation that is
//! foldwave's own; then the well, drawn finer, with the name, turned to
//! show its depth, and space folded as faster-than-light travel is
//! pictured).
//!
//! A sheet of space is drawn out from a well, seen from straight above:
//! its grid is pulled toward the well, rings sink into it, sparks fall in
//! round it, and the name resolves under it. The view then turns 45 degrees
//! and the well is seen to have depth; so it waits. When the program prints
//! its first character the sheet folds under itself until a far point of it
//! lies against the well, the two join, and the pane goes through. A
//! program given up on gets no such arrival: the sheet draws back into the
//! well.
//!
//! It is drawn in the grid like everything else here: each cell is an upper
//! half block, so a cell is two pixels, one above the other, each its own
//! colour, and the pane is a small picture `cols` wide and `2 * rows` high.
//!
//! The window's first panes show it at once and whole, three seconds;
//! in a pane opened later a program that speaks within [`GRACE`] never
//! shows it. It takes no key and holds nothing back: the pane under it is
//! live throughout.

use std::time::{Duration, Instant};

/// A program this quick to speak is not waited for.
pub const GRACE: Duration = Duration::from_millis(120);
/// The sheet drawn out from the well and the name resolved, seen from above.
pub const OPEN: Duration = Duration::from_millis(600);
/// When the view from above begins to turn.
pub const TURN_AT: Duration = Duration::from_millis(1300);
/// The turn to 45 degrees.
pub const TURN: Duration = Duration::from_millis(600);
/// The least it shows before it folds: the view from above, long enough
/// for the name to be read, then the turn.
pub const SHOWN: Duration = Duration::from_millis(1900);
/// The sheet folded and gone through, once the program has spoken.
pub const THROUGH: Duration = Duration::from_millis(1100);
/// The sheet drawing back into the well, for a program given up on.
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
/// Once it shows it plays through: it opens, turns, and only then folds,
/// however soon the program speaks, so it is never a flicker. A window's first panes show it at once ([`Fold::at_launch`]);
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
    /// Shown `t` seconds: this open (0 the well alone, 1 the whole sheet)
    /// and this far through (0 before the fold, 1 past it).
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

    /// The program spoke: the sheet folds once it has opened and turned.
    /// Asked again, nothing changes.
    pub fn close(&mut self, now: Instant) {
        self.spoke.get_or_insert(now);
    }

    /// The program is not waited for any longer (it ended, or never
    /// spoke): the sheet draws back. Nothing changes if it spoke.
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
        let ends = spoke.max(shown_from + SHOWN);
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

/// The three colours it is made of, `0xRRGGBB`: what is behind it, the far
/// sheet (the theme's lilac) and the well (its accent).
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

/// The sheet, in its own units. It is flat up to the crease, bends over
/// the next `BEND` of its length, and is flat again past that; folded, the
/// far point lies under the well, the two layers `2 * GAP` apart.
const CREASE: f32 = 1.2;
const BEND: f32 = 1.4;
const FAR: f32 = 2.0 * CREASE + BEND;
const GAP: f32 = BEND / std::f32::consts::PI;
/// Between the sheet's lines, and half the width of the ribbon it folds as.
const GRID: f32 = 0.2;
const RIBBON: f32 = 1.2;
/// Between two points of a line as it is drawn.
const STEP: f32 = 0.08;
/// From the eye to what it looks at, at rest.
const EYE: f32 = 4.0;
/// How much of going through is the folding; the rest is the way through.
const FOLDING: f32 = 0.62;
/// Pixels to one unit of the sheet in a pane of 96 columns by 28 rows, and
/// the most a larger pane scales that by.
const UNIT: f32 = 26.0;
const LARGEST: f32 = 1.6;

/// The name, and the least rows a pane has for it to be shown.
const WORD: &str = "[ F O L D W A V E ]";
const WORD_ROWS: usize = 12;
/// What a letter of the name is before it settles.
const SCRAMBLE: &[u8] = b"01<>/\\|=+*#%";

fn hash(n: f32) -> f32 {
    let s = (n * 127.1 + 311.7).sin() * 43_758.547;
    s - s.floor()
}

/// How the sheet and the eye stand at one moment: worked out once a frame.
struct Moment {
    t: f32,
    open: f32,
    /// 0 flat, 1 folded; and 0 before the way through, 1 past it.
    folded: f32,
    gone: f32,
    /// The eye, and the directions ahead of it, to its right and up.
    eye: [f32; 3],
    ahead: [f32; 3],
    right: [f32; 3],
    up: [f32; 3],
    /// How steeply the eye looks down: 1 from straight above.
    steep: f32,
    /// The bend's angle: half a turn once folded.
    theta: f32,
    /// How far each well pulls the sheet toward it, and how deep it is.
    pull: (f32, f32),
    depth: (f32, f32),
    /// How far from the well the sheet has been drawn out.
    reveal: f32,
    /// Where the sinking rings are in their cycle.
    flow: f32,
    /// What is left of it at the end of the way through.
    fade: f32,
    /// Pixels to a unit of the sheet, and the picture's centre in pixels.
    unit: f32,
    centre: (f32, f32),
}

impl Moment {
    fn new(t: f32, open: f32, through: f32, unit: f32, centre: (f32, f32)) -> Moment {
        use std::f32::consts::{FRAC_PI_2, FRAC_PI_4, PI};
        let turn = ease((t - TURN_AT.as_secs_f32()) / TURN.as_secs_f32());
        let folded = ease(through / FOLDING);
        let gone = ((through - FOLDING) / (1.0 - FOLDING)).clamp(0.0, 1.0);
        let dive = ease(gone);
        // From above; turned, with a slow drift round the well; lower and
        // from the side to see the fold; then down into the well.
        let drift = 0.35 * ((t - TURN_AT.as_secs_f32()).max(0.0) * 0.45).sin();
        let mut tilt = FRAC_PI_2 - FRAC_PI_4 * turn + 0.04 * (t * 0.9).sin() * turn;
        tilt += (0.3 - tilt) * folded;
        tilt += (1.25 - tilt) * dive;
        let round = drift + (0.28 - drift) * folded;
        let away = ((EYE + 1.3 * folded) * (1.0 - gone).powf(2.6)).max(0.02);
        let at = (
            0.6 * folded * (1.0 - ease(gone / 0.45)),
            -0.2 * turn * (1.0 - folded) - GAP * folded,
        );
        let (ce, se) = (tilt.cos(), tilt.sin());
        let (ca, sa) = (round.cos(), round.sin());
        let back = [sa * ce, -ca * ce, se];
        let breath = 1.0 + 0.05 * (t * 1.4).sin();
        let opened = ease(open);
        Moment {
            t,
            open,
            folded,
            gone,
            eye: [at.0 + back[0] * away, back[1] * away, at.1 + back[2] * away],
            ahead: [-back[0], -back[1], -back[2]],
            right: [ca, sa, 0.0],
            up: [-sa * se, ca * se, ce],
            steep: se.abs(),
            theta: PI * folded,
            pull: (0.42 * opened * breath, 0.42 * folded),
            depth: (
                0.62 * opened * breath * (1.0 - folded) + GAP * folded,
                GAP * folded,
            ),
            reveal: if open < 1.0 { open * 3.2 } else { 99.0 },
            flow: (t * 0.32).fract(),
            fade: 1.0 - ease((gone - 0.8) / 0.2),
            unit,
            centre,
        }
    }

    /// Where the point `(s, v)` of the sheet is in space: pulled toward
    /// each well, sunk into it, and past the crease bent under.
    fn point(&self, s: f32, v: f32) -> [f32; 3] {
        let (a2, b2) = (s * s + v * v, (s - FAR) * (s - FAR) + v * v);
        let (fa, fb) = (
            self.pull.0 / (1.0 + a2 / 0.25),
            self.pull.1 / (1.0 + b2 / 0.25),
        );
        let (ps, pv) = (s - s * fa - (s - FAR) * fb, v - v * fa - v * fb);
        let sink = self.depth.0 / (1.0 + a2 / 0.2) + self.depth.1 / (1.0 + b2 / 0.2);
        // The sheet's normal, and the point before it sinks along it.
        let (mut x, mut z, mut nx, mut nz) = (ps, 0.0, 0.0, 1.0);
        if ps > CREASE && self.theta > 1e-4 {
            let along = (ps - CREASE).min(BEND);
            let radius = BEND / self.theta;
            let phi = along / radius;
            let rest = ps - CREASE - along;
            (nx, nz) = (phi.sin(), phi.cos());
            x = CREASE + radius * nx + rest * nz;
            z = -radius * (1.0 - nz) - rest * nx;
        }
        [x - nx * sink, pv, z - nz * sink]
    }

    /// Where a point in space falls in the picture, and how far ahead of
    /// the eye it is; `None` behind the eye.
    fn seen(&self, p: [f32; 3]) -> Option<[f32; 3]> {
        let d = [p[0] - self.eye[0], p[1] - self.eye[1], p[2] - self.eye[2]];
        let dot = |a: [f32; 3]| d[0] * a[0] + d[1] * a[1] + d[2] * a[2];
        let ahead = dot(self.ahead);
        if ahead < 0.1 {
            return None;
        }
        let k = self.unit * EYE / ahead;
        Some([
            self.centre.0 + dot(self.right) * k,
            self.centre.1 - dot(self.up) * k,
            ahead,
        ])
    }

    /// A point of one of the sheet's lines: where it falls, how bright it
    /// is and how near a well (which is its colour). `None` where the
    /// sheet is dark or out of sight.
    fn vertex(&self, s: f32, v: f32, line: Line) -> Option<[f32; 4]> {
        let a2 = s * s + v * v;
        let from_well = a2.sqrt();
        let (mut light, mut near) = ((-a2 / 3.0).exp(), from_well);
        if self.folded > 0.0 {
            // Folding, the sheet is a ribbon: its two edges show the bend.
            let b2 = (s - FAR) * (s - FAR) + v * v;
            let span = ((s + 1.9) / 0.5).clamp(0.0, 1.0) * ((FAR + 1.9 - s) / 0.5).clamp(0.0, 1.0);
            let ribbon = if v.abs() > RIBBON + 0.01 {
                0.0
            } else if line == Line::Along && v.abs() > RIBBON - 0.01 {
                1.5
            } else {
                0.42
            };
            light = light * (1.0 - self.folded) + span * ribbon * self.folded;
            near = near.min(b2.sqrt());
        }
        light *= ((self.reveal - from_well) / 0.5).clamp(0.0, 1.0);
        if light < 0.03 {
            return None;
        }
        let p = self.seen(self.point(s, v))?;
        let k = self.unit * EYE / p[2];
        let cue = (3.6 / p[2]).clamp(0.3, 1.8);
        // Lines closer together than a pixel or two would only be a haze.
        let gap = match line {
            Line::Along => k * GRID * self.steep,
            Line::Across => k * GRID,
            Line::Ring => 3.0,
        };
        let light = light
            * (0.4 + 0.45 * (-near * near / 0.2).exp())
            * cue
            * (gap / 2.6).clamp(0.25, 1.0)
            * self.fade;
        Some([p[0], p[1], light, (1.05 - near / 1.7).clamp(0.0, 1.0)])
    }
}

/// Which of the sheet's lines a point belongs to.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Line {
    /// Along the sheet's length, across the crease.
    Along,
    /// Across it, beside the crease.
    Across,
    /// Round a well.
    Ring,
}

/// The picture as it is built: for each pixel how much light has fallen on
/// it, and that light's colour as a weight from the far sheet (0) through
/// the well (1) to white (2).
struct Canvas {
    width: usize,
    height: usize,
    light: Vec<f32>,
    tint: Vec<f32>,
}

impl Canvas {
    fn new(width: usize, height: usize) -> Canvas {
        Canvas {
            width,
            height,
            light: vec![0.0; width * height],
            tint: vec![0.0; width * height],
        }
    }

    fn add(&mut self, x: i32, y: i32, light: f32, tint: f32) {
        if x < 0 || y < 0 || x as usize >= self.width || y as usize >= self.height {
            return;
        }
        let i = y as usize * self.width + x as usize;
        self.light[i] += light;
        self.tint[i] += light * tint;
    }

    /// Light at a point, shared among the four pixels round it.
    fn splat(&mut self, x: f32, y: f32, light: f32, tint: f32) {
        let (fx, fy) = (x - 0.5, y - 0.5);
        let (x0, y0) = (fx.floor(), fy.floor());
        let (ax, ay) = (fx - x0, fy - y0);
        let (x0, y0) = (x0 as i32, y0 as i32);
        self.add(x0, y0, light * (1.0 - ax) * (1.0 - ay), tint);
        self.add(x0 + 1, y0, light * ax * (1.0 - ay), tint);
        self.add(x0, y0 + 1, light * (1.0 - ax) * ay, tint);
        self.add(x0 + 1, y0 + 1, light * ax * ay, tint);
    }

    /// A line between two points, each `[x, y, light, tint]`.
    fn line(&mut self, a: [f32; 4], b: [f32; 4]) {
        let (w, h) = (self.width as f32 + 2.0, self.height as f32 + 2.0);
        if (a[0] < -2.0 && b[0] < -2.0)
            || (a[0] > w && b[0] > w)
            || (a[1] < -2.0 && b[1] < -2.0)
            || (a[1] > h && b[1] > h)
        {
            return;
        }
        let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
        let len = dx.hypot(dy);
        // A step this long has crossed the eye: nothing to join.
        if len > w.max(h) {
            return;
        }
        let n = (len / 0.5).ceil().max(1.0);
        for i in 0..n as usize {
            let q = (i as f32 + 0.5) / n;
            self.splat(
                a[0] + dx * q,
                a[1] + dy * q,
                (a[2] + (b[2] - a[2]) * q) * len / n,
                a[3] + (b[3] - a[3]) * q,
            );
        }
    }

    /// A line through what points of it can be seen.
    fn path(&mut self, points: impl Iterator<Item = Option<[f32; 4]>>) {
        let mut last = None;
        for p in points {
            if let (Some(a), Some(b)) = (last, p) {
                self.line(a, b);
            }
            last = p;
        }
    }

    /// A round glow.
    fn glow(&mut self, at: (f32, f32), radius: f32, light: f32) {
        let reach = radius * 2.5;
        let (x0, x1) = ((at.0 - reach).floor() as i32, (at.0 + reach).ceil() as i32);
        let (y0, y1) = ((at.1 - reach).floor() as i32, (at.1 + reach).ceil() as i32);
        for y in y0.max(0)..=y1.min(self.height as i32 - 1) {
            for x in x0.max(0)..=x1.min(self.width as i32 - 1) {
                let d2 = (x as f32 + 0.5 - at.0).powi(2) + (y as f32 + 0.5 - at.1).powi(2);
                self.add(x, y, light * (-d2 / (radius * radius)).exp(), 2.0);
            }
        }
    }
}

fn paint(m: &Moment, canvas: &mut Canvas) {
    use std::f32::consts::TAU;
    // The sheet's lines: along it, then across it.
    let s_from = -2.6;
    let s_to = if m.folded > 0.0 { FAR + 2.2 } else { 2.6 };
    let v_reach = 1.8;
    let steps = |from: f32, to: f32| ((to - from) / STEP).round() as i32;
    for j in -9..=9 {
        let v = j as f32 * GRID;
        canvas.path(
            (0..=steps(s_from, s_to)).map(|n| m.vertex(s_from + n as f32 * STEP, v, Line::Along)),
        );
    }
    let mut i = (s_from / GRID).round() as i32;
    while i as f32 * GRID <= s_to + 1e-4 {
        let s = i as f32 * GRID;
        canvas.path(
            (0..=steps(-v_reach, v_reach))
                .map(|n| m.vertex(s, -v_reach + n as f32 * STEP, Line::Across)),
        );
        i += 1;
    }
    // Rings round each well, sinking into it: what falls in.
    for (centre, amount) in [(0.0, ease(m.open)), (FAR, m.folded)] {
        if amount <= 0.02 {
            continue;
        }
        for ring in 0..6 {
            let u = (ring as f32 + 1.0 - m.flow) / 6.0;
            let radius = 0.06 + 1.25 * u * u;
            let lit = amount * ((1.0 - u) * 5.0).min(1.0) * (u * 6.0).min(1.0) * 1.5;
            canvas.path((0..=56).map(|n| {
                let th = n as f32 / 56.0 * TAU;
                m.vertex(centre + radius * th.cos(), radius * th.sin(), Line::Ring)
                    .map(|p| [p[0], p[1], p[2] * lit, (p[3] + 0.25).min(1.0)])
            }));
        }
    }
    // Sparks falling in round the well, each with a short tail.
    let sparks = ease(m.open) * (1.0 - m.folded);
    if sparks > 0.02 {
        for i in 0..16 {
            let i = i as f32;
            for tail in 0..4 {
                let tt = m.t - tail as f32 * 0.03;
                let life = (tt * (0.14 + 0.1 * hash(i)) + hash(i + 200.0)).rem_euclid(1.0);
                let radius = 1.5 * (1.0 - life).powf(1.5) + 0.03;
                let th = hash(i + 400.0) * TAU + 2.6 / (radius + 0.22);
                if let Some(p) = m.seen(m.point(radius * th.cos(), radius * th.sin())) {
                    let light = (0.35 + 0.9 * (1.0 - radius / 1.5))
                        * (1.0 - tail as f32 * 0.24)
                        * (life * 8.0).min(1.0)
                        * sparks;
                    canvas.splat(p[0], p[1], light, 1.3);
                }
            }
        }
    }
    // The bottom of each well is a light.
    let scale = m.unit / UNIT;
    for (centre, amount) in [(0.0, ease(m.open) * m.fade), (FAR, m.folded * m.fade)] {
        if amount <= 0.01 {
            continue;
        }
        if let Some(p) = m.seen(m.point(centre, 0.0)) {
            let radius = (2.3 * EYE / p[2]).min(11.0) * scale;
            canvas.glow((p[0], p[1]), radius, 1.5 * amount);
        }
    }
    // Going through, the light at the far end opens over the pane.
    let q = ((m.gone - 0.55) / 0.45).clamp(0.0, 1.0);
    if q > 0.0 {
        let at = m.seen(m.point(0.0, 0.0)).map_or(m.centre, |p| (p[0], p[1]));
        let radius = (4.0 + 60.0 * q) * scale;
        let strength = (1.0 - q).powf(1.6) * 1.2;
        for y in 0..canvas.height {
            for x in 0..canvas.width {
                let d2 = (x as f32 + 0.5 - at.0).powi(2) + (y as f32 + 0.5 - at.1).powi(2);
                let flash = (-d2 / (radius * radius)).exp() * strength;
                let i = y * canvas.width + x;
                canvas.light[i] += flash;
                canvas.tint[i] += flash * 1.6;
            }
        }
    }
}

/// Where the picture and its words sit in a pane.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Place {
    /// The well, in pixels from the pane's top left.
    pub centre: (f32, f32),
    /// Pixels to one unit of the sheet.
    pub unit: f32,
    /// The name's row, in a pane with room for it.
    pub word_row: Option<usize>,
    pub caption_row: usize,
}

/// Where the fold sits in a pane of `rows x cols`; `None` in a pane too
/// small for it.
pub fn place(rows: usize, cols: usize) -> Option<Place> {
    if rows < MIN_ROWS || cols < MIN_COLS {
        return None;
    }
    let scale = (cols as f32 / 96.0).min(rows as f32 / 28.0).min(LARGEST);
    let caption_row = rows - 1 - (rows / 14).max(1);
    let word_row = (rows >= WORD_ROWS && cols >= WORD.len() + 4)
        .then(|| caption_row - if rows >= 24 { 3 } else { 2 });
    Some(Place {
        centre: (cols as f32 / 2.0, rows as f32 * 0.96),
        unit: UNIT * scale,
        word_row,
        caption_row,
    })
}

/// Draw the fold into a pane of `rows x cols`, `t` seconds shown, `open`
/// open and `through` it: `put(row, col, upper, lower)` for each cell it
/// lights, the colours of its two pixels (`None` where the pane shows
/// through, in at most one of the two).
pub fn draw(
    rows: usize,
    cols: usize,
    (t, open, through): (f32, f32, f32),
    colours: &Colours,
    mut put: impl FnMut(usize, usize, Option<u32>, Option<u32>),
) {
    let Some(place) = place(rows, cols) else {
        return;
    };
    let moment = Moment::new(t, open, through, place.unit, place.centre);
    let mut canvas = Canvas::new(cols, rows * 2);
    paint(&moment, &mut canvas);
    let (back, far, well) = (
        channels(colours.back),
        channels(colours.wave),
        channels(colours.core),
    );
    let colour = |i: usize| {
        let light = canvas.light[i];
        if light < 0.03 {
            return None;
        }
        let tint = canvas.tint[i] / light;
        let c = mix(far, well, tint);
        let white = (tint - 1.0).clamp(0.0, 1.0) + ((light - 1.0) * 0.35).clamp(0.0, 1.0);
        Some(pack(mix(back, mix(c, [255.0; 3], white), light.min(1.0))))
    };
    for row in 0..rows {
        for col in 0..cols {
            let (upper, lower) = (
                colour(row * 2 * cols + col),
                colour((row * 2 + 1) * cols + col),
            );
            if upper.is_some() || lower.is_some() {
                put(row, col, upper, lower);
            }
        }
    }
}

/// The name as it stands `t` seconds in, resolving out of noise a letter
/// at a time, and the column it starts at to sit centred in `cols`. It has
/// a space at each end, so it sits on a cleared strip.
pub fn wordmark(t: f32, cols: usize) -> (usize, Vec<(char, Tone)>) {
    let line: Vec<(char, Tone)> = std::iter::once(' ')
        .chain(WORD.chars())
        .chain(std::iter::once(' '))
        .enumerate()
        .map(|(i, ch)| {
            let settles = 0.25 + i as f32 * 0.025;
            if ch == ' ' || t < settles - 0.2 {
                (' ', Tone::Dim)
            } else if t < settles {
                let n = hash(i as f32 * 31.0 + (t * 30.0).floor()) * SCRAMBLE.len() as f32;
                (
                    SCRAMBLE[(n as usize).min(SCRAMBLE.len() - 1)] as char,
                    Tone::Wave,
                )
            } else if ch == '[' || ch == ']' {
                (ch, Tone::Accent)
            } else {
                (ch, Tone::Plain)
            }
        })
        .collect();
    (cols.saturating_sub(line.len()) / 2, line)
}

/// How a part of the caption is coloured.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tone {
    Accent,
    Dim,
    /// The pane's own text colour.
    Plain,
    /// The far sheet's colour: a letter not yet settled.
    Wave,
}

/// What fwterm's own start took, for the caption and the start trace: the
/// window to open, the renderer to start, and the panes to be made.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct StartTimes {
    pub window: Duration,
    pub renderer: Duration,
    pub panes: Duration,
}

/// The line under the picture, and the column it starts at to sit centred in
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
        // One that speaks just after the fold showed: it still opens whole
        // and turns, and only then folds.
        let mut soon = Fold::new(t0);
        assert!(seen(&mut soon, 150).0 < 0.1);
        soon.close(at(160));
        soon.close(at(300)); // asked twice: the first stands
        soon.give_up(at(310)); // and it spoke: not given up on
        assert_eq!(seen(&mut soon, 120 + 600), (1.0, 0.0));
        assert_eq!(seen(&mut soon, 120 + 1899), (1.0, 0.0));
        let (open, half) = seen(&mut soon, 120 + 1900 + 550);
        assert!(open == 1.0 && half > 0.4 && half < 0.6, "{half}");
        assert_eq!(soon.stage(at(120 + 1900 + 1101)), Stage::Done);
        assert_eq!(soon.waited(at(5000)), Duration::from_millis(160));
        // A slow one goes through when its program speaks.
        let mut slow = Fold::new(t0);
        assert_eq!(seen(&mut slow, 2999), (1.0, 0.0));
        slow.close(at(3000));
        assert!(seen(&mut slow, 3300).1 > 0.2);
        assert_eq!(slow.stage(at(4101)), Stage::Done);
        // The window's first panes: at once, counted from fwterm's start,
        // whole even for a program that spoke before the first frame.
        let mut first = Fold::new(at(200)).at_launch(t0);
        first.close(at(210));
        assert!(seen(&mut first, 201).0 < 0.1);
        assert_eq!(seen(&mut first, 200 + 600 + 200), (1.0, 0.0));
        assert_eq!(first.stage(at(200 + 1900 + 1101)), Stage::Done);
        assert_eq!(first.waited(at(900)), Duration::from_millis(210));
        // One that never speaks is let go: no arrival, the sheet draws back.
        let mut silent = Fold::new(t0);
        assert_eq!(seen(&mut silent, 29_000), (1.0, 0.0));
        let (open, through) = seen(&mut silent, 30_100);
        assert!(open < 1.0 && through == 0.0);
        assert_eq!(silent.stage(at(30_400)), Stage::Done);
        // So is one that ended without a word.
        let mut ended = Fold::new(t0);
        ended.give_up(at(3000));
        assert!(seen(&mut ended, 3100).0 < 1.0);
        assert_eq!(ended.stage(at(3261)), Stage::Done);
    }

    const COLOURS: Colours = Colours {
        back: 0x060b12,
        wave: 0xb9a6ff,
        core: 0x5ef2ff,
    };

    /// The cells lit in a pane of 28 rows by 96 columns, the middle of the
    /// brightest of them, and how bright that is.
    fn picture(t: f32, open: f32, through: f32) -> (Vec<(usize, usize)>, (usize, usize), u32) {
        let (mut seen, mut best, mut at) = (Vec::new(), 0, Vec::new());
        draw(28, 96, (t, open, through), &COLOURS, |r, c, up, low| {
            assert!(up.is_some() || low.is_some());
            assert!(r < 28 && c < 96, "inside the pane");
            seen.push((r, c));
            for px in [up, low].into_iter().flatten() {
                let light = (px >> 16 & 0xff) + (px >> 8 & 0xff) + (px & 0xff);
                if light > best {
                    (best, at) = (light, vec![(r, c)]);
                } else if light == best {
                    at.push((r, c));
                }
            }
        });
        let n = at.len().max(1);
        let middle = (
            at.iter().map(|p| p.0).sum::<usize>() / n,
            at.iter().map(|p| p.1).sum::<usize>() / n,
        );
        (seen, middle, best)
    }

    #[test]
    fn the_sheet_is_drawn_out_from_above_turned_folded_and_gone_through() {
        let place = place(28, 96).unwrap();
        assert_eq!(place.unit, UNIT);
        assert_eq!((place.word_row, place.caption_row), (Some(22), 25));
        // Drawn out from the well: more of it the more open.
        let (first, ..) = picture(0.02, 0.05, 0.0);
        let (some, ..) = picture(0.2, 0.45, 0.0);
        let (above, well, light) = picture(0.45, 1.0, 0.0);
        assert!(!first.is_empty() && first.len() < some.len() && some.len() < above.len());
        // From above the well is the middle of the picture, and the
        // brightest thing in it.
        assert!(light > 3 * 0xe0, "nearly white: {light}");
        assert!(
            well.0.abs_diff(13) <= 1 && well.1.abs_diff(48) <= 2,
            "{well:?}"
        );
        // Turned, the well has depth: its bottom is seen lower.
        let (_, turned, _) = picture(1.9, 1.0, 0.0);
        assert!(turned.0 > well.0 + 1, "{turned:?} below {well:?}");
        // Folded, the far point's light is there too, under the well's.
        let lights = |through: f32| {
            let mut bright: Vec<usize> = Vec::new();
            draw(28, 96, (3.0, 1.0, through), &COLOURS, |r, _, up, low| {
                let white = |px: Option<u32>| px.is_some_and(|p| p >> 16 & 0xff >= 0xe0);
                if white(up) || white(low) {
                    bright.push(r);
                }
            });
            (
                bright.iter().copied().min().unwrap(),
                bright.iter().copied().max().unwrap(),
            )
        };
        let (top, bottom) = lights(0.0);
        assert!(bottom - top <= 3, "one light: rows {top} to {bottom}");
        let (top, bottom) = lights(0.5);
        assert!(bottom - top >= 4, "two lights: rows {top} to {bottom}");
        // Gone through, nothing is left of it.
        assert!(!picture(3.0, 1.0, 0.8).0.is_empty());
        assert!(picture(3.0, 1.0, 0.999).0.is_empty());
        // Given up on, the sheet draws back into the well.
        assert!(picture(3.0, 0.3, 0.0).0.len() < picture(3.0, 1.0, 0.0).0.len());
        // Too small a pane: nothing. A short one has no room for the name.
        assert!(super::place(4, 80).is_none() && super::place(20, 23).is_none());
        draw(4, 80, (0.5, 1.0, 0.0), &COLOURS, |_, _, _, _| {
            panic!("drawn")
        });
        let short = super::place(8, 80).unwrap();
        assert_eq!((short.word_row, short.caption_row), (None, 6));
        picture_fits(8, 30);
        picture_fits(60, 240);
    }

    /// Every stage draws inside a pane of this size.
    fn picture_fits(rows: usize, cols: usize) {
        for (t, open, through) in [
            (0.1, 0.2, 0.0),
            (2.0, 1.0, 0.0),
            (2.0, 1.0, 0.5),
            (2.0, 1.0, 0.9),
        ] {
            draw(rows, cols, (t, open, through), &COLOURS, |r, c, _, _| {
                assert!(r < rows && c < cols);
            });
        }
    }

    #[test]
    fn folded_the_far_point_lies_against_the_well() {
        let flat = Moment::new(2.0, 1.0, 0.0, UNIT, (48.0, 27.0));
        // Flat, the sheet lies in its plane away from the well, and the
        // far point is far.
        assert!(flat.point(2.4, 1.0)[2].abs() < 0.03);
        assert!(flat.point(0.0, 0.0)[2] < -0.5, "the well is deep");
        assert!((flat.point(FAR, 0.0)[0] - FAR).abs() < 0.05);
        // Folded, the far part lies under the near one, and the bottoms of
        // the two wells are one point between the layers.
        let folded = Moment::new(2.0, 1.0, FOLDING, UNIT, (48.0, 27.0));
        let (near, far) = (folded.point(0.0, 0.0), folded.point(FAR, 0.0));
        for axis in 0..3 {
            assert!((near[axis] - far[axis]).abs() < 0.02, "{near:?} {far:?}");
        }
        assert!((near[2] + GAP).abs() < 0.02);
        let under = folded.point(FAR + 1.5, 0.8);
        assert!(
            (under[2] + 2.0 * GAP).abs() < 0.05 && under[0] < 0.0,
            "{under:?}"
        );
        // The bend turns nothing inside out: the sheet's length is kept.
        let (a, b) = (folded.point(1.5, 1.6), folded.point(1.6, 1.6));
        let len = ((a[0] - b[0]).powi(2) + (a[2] - b[2]).powi(2)).sqrt();
        assert!((len - 0.1).abs() < 0.01, "{len}");
    }

    #[test]
    fn the_name_resolves_out_of_noise_and_stays() {
        let text = |t: f32| wordmark(t, 96).1.iter().map(|c| c.0).collect::<String>();
        assert_eq!(text(0.0).trim(), "");
        let early = text(0.4);
        assert!(
            early.contains("[ F O") && !early.contains("W A V E"),
            "{early:?}"
        );
        assert!(
            early.chars().all(|c| c.is_ascii()),
            "no face but the pane's own"
        );
        let (at, line) = wordmark(1.0, 96);
        let whole: String = line.iter().map(|c| c.0).collect();
        assert_eq!(whole, " [ F O L D W A V E ] ");
        assert_eq!(at, (96 - 21) / 2);
        assert_eq!(line[1].1, Tone::Accent);
        assert_eq!(line[3].1, Tone::Plain);
        // Noise is the far sheet's colour.
        let noisy = wordmark(0.4, 96).1;
        assert!(noisy.iter().any(|c| c.1 == Tone::Wave));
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
