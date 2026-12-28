//! Where each pane sits in the window: a tree of splits over the cell grid.
//!
//! Every split divides its part of the grid in two with a one-cell divider
//! between them — a column of `│` for panes side by side, a row of `─` for
//! panes stacked — so the whole window stays one grid of cells and one frame.
//! The tree only knows pane ids; the app owns the panes.

/// A pane's identity, unique for the window's lifetime.
pub type PaneId = usize;

/// A block of cells: its top-left cell and size. A pane squeezed out by a
/// small window has zero rows or columns.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Rect {
    pub top: usize,
    pub left: usize,
    pub rows: usize,
    pub cols: usize,
}

impl Rect {
    fn contains(&self, row: usize, col: usize) -> bool {
        row >= self.top
            && row < self.top + self.rows
            && col >= self.left
            && col < self.left + self.cols
    }
}

/// How a split lays its two sides out.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Dir {
    /// Side by side, a column divider between.
    Across,
    /// One above the other, a row divider between.
    Down,
}

/// A direction to move the focus in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Toward {
    Left,
    Right,
    Up,
    Down,
}

#[derive(Debug, Clone)]
enum Node {
    Leaf(PaneId),
    Split {
        dir: Dir,
        /// The first side's share of the room left after the divider.
        ratio: f32,
        a: Box<Node>,
        b: Box<Node>,
    },
}

impl Node {
    fn first(&self) -> PaneId {
        match self {
            Node::Leaf(id) => *id,
            Node::Split { a, .. } => a.first(),
        }
    }

    #[cfg(test)]
    fn panes(&self, out: &mut Vec<PaneId>) {
        match self {
            Node::Leaf(id) => out.push(*id),
            Node::Split { a, b, .. } => {
                a.panes(out);
                b.panes(out);
            }
        }
    }

    fn contains(&self, id: PaneId) -> bool {
        match self {
            Node::Leaf(p) => *p == id,
            Node::Split { a, b, .. } => a.contains(id) || b.contains(id),
        }
    }

    fn place(&self, at: Rect, panes: &mut Vec<(PaneId, Rect)>, lines: &mut Vec<(usize, usize)>) {
        let Node::Split { dir, ratio, a, b } = self else {
            if let Node::Leaf(id) = self {
                panes.push((*id, at));
            }
            return;
        };
        let size = match dir {
            Dir::Across => at.cols,
            Dir::Down => at.rows,
        };
        // Too small for two sides and a divider: the second side gets none.
        let (first, line) = if size >= 3 {
            let room = size - 1;
            let n = (room as f32 * ratio).round() as usize;
            (n.clamp(1, room - 1), true)
        } else {
            (size, false)
        };
        let second = size - first - usize::from(line);
        let (ra, rb) = match dir {
            Dir::Across => (
                Rect { cols: first, ..at },
                Rect {
                    left: at.left + first + usize::from(line),
                    cols: second,
                    ..at
                },
            ),
            Dir::Down => (
                Rect { rows: first, ..at },
                Rect {
                    top: at.top + first + usize::from(line),
                    rows: second,
                    ..at
                },
            ),
        };
        if line {
            match dir {
                Dir::Across => lines.extend((0..at.rows).map(|r| (at.top + r, at.left + first))),
                Dir::Down => lines.extend((0..at.cols).map(|c| (at.top + first, at.left + c))),
            }
        }
        a.place(ra, panes, lines);
        b.place(rb, panes, lines);
    }

    /// Replace leaf `target` with a split of it and `new`; false if absent.
    fn split(&mut self, target: PaneId, dir: Dir, new: PaneId, share: f32) -> bool {
        match self {
            Node::Leaf(id) if *id == target => {
                *self = Node::Split {
                    dir,
                    ratio: share,
                    a: Box::new(Node::Leaf(target)),
                    b: Box::new(Node::Leaf(new)),
                };
                true
            }
            Node::Leaf(_) => false,
            Node::Split { a, b, .. } => {
                a.split(target, dir, new, share) || b.split(target, dir, new, share)
            }
        }
    }

    /// Remove leaf `id` below this split: its sibling takes the split's
    /// place. Returns the pane that should take the focus, if `id` was found.
    fn remove(&mut self, id: PaneId) -> Option<PaneId> {
        let Node::Split { a, b, .. } = self else {
            return None;
        };
        let keep = if matches!(**a, Node::Leaf(p) if p == id) {
            Some(std::mem::replace(&mut **b, Node::Leaf(0)))
        } else if matches!(**b, Node::Leaf(p) if p == id) {
            Some(std::mem::replace(&mut **a, Node::Leaf(0)))
        } else {
            None
        };
        if let Some(keep) = keep {
            let focus = keep.first();
            *self = keep;
            return Some(focus);
        }
        if a.contains(id) {
            a.remove(id)
        } else {
            b.remove(id)
        }
    }
}

/// The window's panes and how they are split.
#[derive(Debug, Clone)]
pub struct Layout {
    root: Option<Node>,
}

/// Where everything goes for one grid size: each pane's cells, and the
/// divider cells with the line character each draws.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Placement {
    pub panes: Vec<(PaneId, Rect)>,
    pub dividers: Vec<(usize, usize, char)>,
}

impl Layout {
    #[cfg(test)]
    /// One pane filling the window.
    pub fn single(id: PaneId) -> Layout {
        Layout {
            root: Some(Node::Leaf(id)),
        }
    }

    /// `ids` in a near-square grid: `ceil(sqrt(n))` columns of equal width,
    /// each a stack of equal-height panes, filled column by column with any
    /// extra panes in the first columns (16 panes: 4 x 4).
    pub fn grid(ids: &[PaneId]) -> Layout {
        fn chain(items: Vec<Node>, dir: Dir) -> Option<Node> {
            let n = items.len();
            let mut it = items.into_iter();
            let first = it.next()?;
            Some(match chain(it.collect(), dir) {
                None => first,
                Some(rest) => Node::Split {
                    dir,
                    ratio: 1.0 / n as f32,
                    a: Box::new(first),
                    b: Box::new(rest),
                },
            })
        }
        let n = ids.len();
        let columns = (1..=n).find(|c| c * c >= n).unwrap_or(0);
        let mut left = ids;
        let mut stacks = Vec::new();
        for c in 0..columns {
            let take = (left.len() + (columns - c) - 1) / (columns - c);
            let (col, rest) = left.split_at(take);
            left = rest;
            stacks.extend(chain(
                col.iter().map(|&id| Node::Leaf(id)).collect(),
                Dir::Down,
            ));
        }
        Layout {
            root: chain(stacks, Dir::Across),
        }
    }

    /// No panes left.
    pub fn is_empty(&self) -> bool {
        self.root.is_none()
    }

    #[cfg(test)]
    /// Every pane, in reading order of the tree.
    pub fn panes(&self) -> Vec<PaneId> {
        let mut out = Vec::new();
        if let Some(r) = &self.root {
            r.panes(&mut out);
        }
        out
    }

    /// Split pane `target` in two, `new` taking the right (`Across`) or lower
    /// (`Down`) half. False if `target` is not in the layout.
    pub fn split(&mut self, target: PaneId, dir: Dir, new: PaneId) -> bool {
        self.split_with(target, dir, new, 0.5)
    }

    /// [`Layout::split`] with `target` keeping `share` of the room (0 to 1;
    /// a tmux `-l 70%` for the new pane is a share of 0.3), which the split
    /// keeps through resizes.
    pub fn split_with(&mut self, target: PaneId, dir: Dir, new: PaneId, share: f32) -> bool {
        let share = if share.is_finite() {
            share.clamp(0.05, 0.95)
        } else {
            0.5
        };
        self.root
            .as_mut()
            .map_or(false, |r| r.split(target, dir, new, share))
    }

    /// Take pane `id` out; its sibling grows into the room. Returns the pane
    /// to focus next (`None` if `id` was absent or was the last pane).
    pub fn remove(&mut self, id: PaneId) -> Option<PaneId> {
        match &mut self.root {
            Some(Node::Leaf(p)) if *p == id => {
                self.root = None;
                None
            }
            Some(r) => r.remove(id),
            None => None,
        }
    }

    /// The tree as text, for keeping a session (`restore.rs`): `a` or `d`
    /// (across, down), the first side's share, then both sides; `p` and an
    /// index for a pane. `index` gives each pane's index, or `None` to leave
    /// the pane out (its sibling takes its place). `None` if nothing is left.
    pub fn to_text(&self, index: impl Fn(PaneId) -> Option<usize>) -> Option<String> {
        fn walk(n: &Node, index: &dyn Fn(PaneId) -> Option<usize>) -> Option<String> {
            match n {
                Node::Leaf(id) => index(*id).map(|i| format!("p {i}")),
                Node::Split { dir, ratio, a, b } => match (walk(a, index), walk(b, index)) {
                    (Some(a), Some(b)) => {
                        let d = if *dir == Dir::Across { 'a' } else { 'd' };
                        Some(format!("{d} {ratio:.4} {a} {b}"))
                    }
                    (one, other) => one.or(other),
                },
            }
        }
        walk(self.root.as_ref()?, &index)
    }

    /// The inverse of [`Layout::to_text`], pane index `i` becoming `ids[i]`;
    /// `None` unless the text is well formed, every share is between 0 and
    /// 1, and every pane is named exactly once.
    pub fn from_text(text: &str, ids: &[PaneId]) -> Option<Layout> {
        fn node<'a>(
            t: &mut impl Iterator<Item = &'a str>,
            ids: &[PaneId],
            seen: &mut [bool],
            depth: usize,
        ) -> Option<Node> {
            if depth > 64 {
                return None;
            }
            match t.next()? {
                "p" => {
                    let i: usize = t.next()?.parse().ok()?;
                    if std::mem::replace(seen.get_mut(i)?, true) {
                        return None;
                    }
                    Some(Node::Leaf(ids[i]))
                }
                d @ ("a" | "d") => {
                    let ratio: f32 = t.next()?.parse().ok()?;
                    if !(ratio > 0.0 && ratio < 1.0) {
                        return None;
                    }
                    let a = node(t, ids, seen, depth + 1)?;
                    let b = node(t, ids, seen, depth + 1)?;
                    Some(Node::Split {
                        dir: if d == "a" { Dir::Across } else { Dir::Down },
                        ratio,
                        a: Box::new(a),
                        b: Box::new(b),
                    })
                }
                _ => None,
            }
        }
        let mut seen = vec![false; ids.len()];
        let mut tokens = text.split_whitespace();
        let root = node(&mut tokens, ids, &mut seen, 0)?;
        (tokens.next().is_none() && seen.iter().all(|&s| s)).then_some(Layout { root: Some(root) })
    }

    /// Lay the tree out, or with `zoom` naming one of its panes, that pane
    /// alone over the whole grid: the others keep their places in the tree
    /// but get no cells.
    pub fn place_zoomed(&self, zoom: Option<PaneId>, rows: usize, cols: usize) -> Placement {
        let full = self.place(rows, cols);
        match zoom {
            Some(z) if full.panes.iter().any(|(id, _)| *id == z) => Placement {
                panes: vec![(
                    z,
                    Rect {
                        top: 0,
                        left: 0,
                        rows,
                        cols,
                    },
                )],
                dividers: Vec::new(),
            },
            _ => full,
        }
    }

    /// Lay the tree out over a `rows x cols` grid.
    pub fn place(&self, rows: usize, cols: usize) -> Placement {
        let mut panes = Vec::new();
        let mut lines = Vec::new();
        if let Some(r) = &self.root {
            r.place(
                Rect {
                    top: 0,
                    left: 0,
                    rows,
                    cols,
                },
                &mut panes,
                &mut lines,
            );
        }
        let is_line = |r: Option<usize>, c: Option<usize>| match (r, c) {
            (Some(r), Some(c)) => lines.contains(&(r, c)),
            _ => false,
        };
        let dividers = lines
            .iter()
            .map(|&(r, c)| {
                let up = is_line(r.checked_sub(1), Some(c));
                let down = is_line(Some(r + 1), Some(c));
                let left = is_line(Some(r), c.checked_sub(1));
                let right = is_line(Some(r), Some(c + 1));
                (r, c, line_char(up, down, left, right))
            })
            .collect();
        Placement { panes, dividers }
    }
}

/// The box-drawing character joining a divider cell to its divider
/// neighbours.
fn line_char(up: bool, down: bool, left: bool, right: bool) -> char {
    match (up, down, left, right) {
        (true, true, true, true) => '┼',
        (true, true, false, true) => '├',
        (true, true, true, false) => '┤',
        (false, true, true, true) => '┬',
        (true, false, true, true) => '┴',
        (true, false, false, true) => '└',
        (true, false, true, false) => '┘',
        (false, true, false, true) => '┌',
        (false, true, true, false) => '┐',
        (_, _, false, false) => '│',
        _ => '─',
    }
}

/// The pane covering cell `(row, col)`.
pub fn pane_at(panes: &[(PaneId, Rect)], row: usize, col: usize) -> Option<PaneId> {
    panes
        .iter()
        .find(|(_, r)| r.contains(row, col))
        .map(|(id, _)| *id)
}

/// The pane next to `from` in direction `to`: of the panes just past the
/// divider on that side, the one sharing the most of its edge (the later on
/// a tie).
pub fn neighbor(panes: &[(PaneId, Rect)], from: PaneId, to: Toward) -> Option<PaneId> {
    let (_, f) = *panes.iter().find(|(id, _)| *id == from)?;
    let span = |r: &Rect| match to {
        Toward::Left | Toward::Right => (r.top, r.top + r.rows),
        Toward::Up | Toward::Down => (r.left, r.left + r.cols),
    };
    let (lo, hi) = span(&f);
    panes
        .iter()
        .filter(|(id, r)| {
            *id != from
                && r.rows > 0
                && r.cols > 0
                && match to {
                    Toward::Right => r.left == f.left + f.cols + 1,
                    Toward::Left => r.left + r.cols + 1 == f.left,
                    Toward::Down => r.top == f.top + f.rows + 1,
                    Toward::Up => r.top + r.rows + 1 == f.top,
                }
        })
        .filter_map(|(id, r)| {
            let (a, b) = span(r);
            let shared = hi.min(b).saturating_sub(lo.max(a));
            (shared > 0).then_some((*id, shared))
        })
        .max_by_key(|&(_, key)| key)
        .map(|(id, _)| id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_layout_goes_to_text_and_back_and_left_out_panes_close_up() {
        let mut l = Layout::single(10);
        l.split_with(10, Dir::Across, 11, 0.6);
        l.split(11, Dir::Down, 12);
        let index = |id: PaneId| Some(id - 10);
        let text = l.to_text(index).unwrap();
        let back = Layout::from_text(&text, &[20, 21, 22]).unwrap();
        assert_eq!(
            back.to_text(|id| Some(id - 20)).as_deref(),
            Some(text.as_str())
        );
        assert_eq!(back.place(24, 80).panes.len(), 3);
        assert_eq!(
            l.place(24, 80)
                .panes
                .iter()
                .map(|(_, r)| *r)
                .collect::<Vec<_>>(),
            back.place(24, 80)
                .panes
                .iter()
                .map(|(_, r)| *r)
                .collect::<Vec<_>>(),
            "the same places"
        );
        // A pane left out (a teammate's): its sibling takes its place.
        let without = l.to_text(|id| (id != 12).then(|| id - 10)).unwrap();
        assert_eq!(
            Layout::from_text(&without, &[1, 2])
                .unwrap()
                .place(24, 80)
                .panes
                .len(),
            2
        );
        assert_eq!(l.to_text(|_| None), None);
        // Damage is refused, not half-built.
        for bad in [
            "",
            "p 0 p 1",
            "a 0.5 p 0",
            "a 1.5 p 0 p 1",
            "a 0.5 p 0 p 0",
            "p 9",
            "x",
        ] {
            assert!(Layout::from_text(bad, &[1, 2]).is_none(), "{bad:?}");
        }
        assert!(
            Layout::from_text("p 0", &[1, 2]).is_none(),
            "a pane never named"
        );
    }

    fn rect(top: usize, left: usize, rows: usize, cols: usize) -> Rect {
        Rect {
            top,
            left,
            rows,
            cols,
        }
    }

    #[test]
    fn one_pane_fills_the_grid_with_no_dividers() {
        let p = Layout::single(7).place(24, 80);
        assert_eq!(p.panes, [(7, rect(0, 0, 24, 80))]);
        assert!(p.dividers.is_empty());
    }

    #[test]
    fn a_split_can_give_the_new_pane_most_of_the_room() {
        let mut l = Layout::single(0);
        assert!(l.split_with(0, Dir::Across, 1, 0.3));
        let p = l.place(10, 101);
        let cols = |id: PaneId| {
            p.panes
                .iter()
                .find(|(i, _)| *i == id)
                .map(|(_, r)| r.cols)
                .unwrap()
        };
        assert!(
            (28..=32).contains(&cols(0)),
            "the target keeps 30 %: {}",
            cols(0)
        );
        assert!(
            (68..=72).contains(&cols(1)),
            "the new pane gets 70 %: {}",
            cols(1)
        );
        assert_eq!(cols(0) + cols(1), 100, "one column is the divider");
        assert!(
            !l.split_with(9, Dir::Down, 2, 0.5),
            "a pane not in the layout"
        );
        assert!(
            l.split_with(1, Dir::Down, 2, f32::NAN),
            "a bad share is half"
        );
    }

    #[test]
    fn splits_share_the_room_around_a_one_cell_divider() {
        let mut l = Layout::single(0);
        assert!(l.split(0, Dir::Across, 1));
        assert!(l.split(1, Dir::Down, 2));
        assert!(!l.split(9, Dir::Down, 3), "no such pane");
        let p = l.place(11, 21);
        assert_eq!(
            p.panes,
            [
                (0, rect(0, 0, 11, 10)),
                (1, rect(0, 11, 5, 10)),
                (2, rect(6, 11, 5, 10)),
            ]
        );
        let at = |r: usize, c: usize| {
            p.dividers
                .iter()
                .find(|d| (d.0, d.1) == (r, c))
                .map(|d| d.2)
        };
        assert_eq!(at(0, 10), Some('│'));
        assert_eq!(at(5, 10), Some('├'), "the row divider meets the column");
        assert_eq!(at(5, 11), Some('─'));
        assert_eq!(at(5, 20), Some('─'));
        assert_eq!(at(3, 3), None);
        assert_eq!(p.dividers.len(), 11 + 10);
        // Every cell is a pane's or a divider's, exactly once.
        for r in 0..11 {
            for c in 0..21 {
                let owners = p.panes.iter().filter(|(_, x)| x.contains(r, c)).count()
                    + usize::from(at(r, c).is_some());
                assert_eq!(owners, 1, "cell {r},{c}");
            }
        }
    }

    #[test]
    fn a_grid_of_sixteen_is_four_by_four_and_covers_everything() {
        let ids: Vec<PaneId> = (0..16).collect();
        let l = Layout::grid(&ids);
        assert_eq!(l.panes(), ids);
        let p = l.place(47, 163);
        let mut widths: Vec<usize> = p.panes.iter().map(|(_, r)| r.cols).collect();
        let mut heights: Vec<usize> = p.panes.iter().map(|(_, r)| r.rows).collect();
        widths.dedup();
        heights.sort_unstable();
        heights.dedup();
        assert!(widths.iter().all(|&w| (39..=41).contains(&w)), "{widths:?}");
        assert!(
            heights.iter().all(|&h| (10..=12).contains(&h)),
            "{heights:?}"
        );
        assert_eq!(p.panes[4].1.left, p.panes[0].1.cols + 1, "second column");
        let covered: usize = p.panes.iter().map(|(_, r)| r.rows * r.cols).sum();
        assert_eq!(covered + p.dividers.len(), 47 * 163);
        assert!(p.dividers.iter().any(|d| d.2 == '┼'));
        // Odd counts: extra panes go in the first columns.
        let five = Layout::grid(&[0, 1, 2, 3, 4]).place(30, 90);
        let lefts: Vec<usize> = five.panes.iter().map(|(_, r)| r.left).collect();
        assert_eq!(lefts[0], lefts[1]);
        assert_eq!(lefts[2], lefts[3]);
        assert!(lefts[4] > lefts[2]);
        assert!(Layout::grid(&[]).is_empty());
    }

    #[test]
    fn removing_a_pane_gives_its_room_to_its_sibling() {
        let mut l = Layout::single(0);
        l.split(0, Dir::Across, 1);
        l.split(1, Dir::Down, 2);
        assert_eq!(l.remove(1), Some(2), "focus goes to the sibling");
        assert_eq!(
            l.place(10, 21).panes,
            [(0, rect(0, 0, 10, 10)), (2, rect(0, 11, 10, 10))]
        );
        assert_eq!(l.remove(5), None);
        assert_eq!(l.remove(0), Some(2));
        assert_eq!(l.place(10, 21).panes, [(2, rect(0, 0, 10, 21))]);
        assert_eq!(l.remove(2), None);
        assert!(l.is_empty());
        assert!(l.place(10, 21).panes.is_empty());
    }

    #[test]
    fn a_grid_too_small_to_split_squeezes_panes_out() {
        let mut l = Layout::single(0);
        l.split(0, Dir::Across, 1);
        let p = l.place(4, 2);
        assert_eq!(p.panes, [(0, rect(0, 0, 4, 2)), (1, rect(0, 2, 4, 0))]);
        assert!(p.dividers.is_empty());
    }

    #[test]
    fn focus_moves_to_the_pane_across_the_divider() {
        // 0 | 1
        //   |---
        //   | 2
        let mut l = Layout::single(0);
        l.split(0, Dir::Across, 1);
        l.split(1, Dir::Down, 2);
        let p = l.place(11, 21).panes;
        // 1 and 2 share 5 rows each of 0's edge: the tie goes to the later.
        assert_eq!(neighbor(&p, 0, Toward::Right), Some(2));
        let mut wide = Layout::single(0);
        wide.split(0, Dir::Down, 1);
        wide.split(1, Dir::Across, 2);
        wide.split(2, Dir::Across, 3);
        // 0 on top; below it 1 (15 columns) | 2 (7) | 3 (7).
        let w = wide.place(11, 31).panes;
        assert_eq!(neighbor(&w, 0, Toward::Down), Some(1), "most of the edge");
        assert_eq!(neighbor(&w, 3, Toward::Up), Some(0));
        assert_eq!(neighbor(&p, 1, Toward::Left), Some(0));
        assert_eq!(neighbor(&p, 1, Toward::Down), Some(2));
        assert_eq!(neighbor(&p, 2, Toward::Up), Some(1));
        assert_eq!(neighbor(&p, 0, Toward::Left), None);
        assert_eq!(neighbor(&p, 2, Toward::Right), None);
        assert_eq!(pane_at(&p, 7, 15), Some(2));
        assert_eq!(pane_at(&p, 5, 15), None, "a divider");
    }

    #[test]
    fn a_zoomed_pane_takes_the_whole_grid_and_the_rest_wait() {
        let l = Layout::grid(&[0, 1, 2, 3]);
        let z = l.place_zoomed(Some(2), 30, 100);
        assert_eq!(
            z.panes,
            vec![(
                2,
                Rect {
                    top: 0,
                    left: 0,
                    rows: 30,
                    cols: 100
                }
            )]
        );
        assert!(z.dividers.is_empty());
        assert_eq!(l.place_zoomed(None, 30, 100), l.place(30, 100));
        // A pane no longer in the layout zooms nothing.
        assert_eq!(l.place_zoomed(Some(9), 30, 100), l.place(30, 100));
    }
}
