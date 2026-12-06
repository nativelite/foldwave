//! foldwave's own title bar, for a desktop that draws none: the grid's top
//! row, above the instrument strip. GNOME leaves a window's title bar and
//! borders to the program; most other desktops draw them, and there this
//! row is not shown (`Window::has_title_bar`).
//!
//! `[ FOLDWAVE ]  the title` at the left; minimize, maximize and close at
//! the right. A press anywhere else on the row drags the window, a double
//! click maximizes it or puts it back, and a press within a few pixels of
//! the window's edge resizes it from that edge or corner.
//!
//! Like the strip, everything here is layout: what the row holds and what
//! is under a point. The window does the moving and resizing.

use crate::strip::Kind;
use fwrender::Edge;

/// A button on the title bar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Button {
    Minimize,
    Maximize,
    Close,
}

/// The buttons, left to right, each three cells wide: the sign with a cell
/// either side, so it is easy to hit.
const BUTTONS: [(Button, char); 3] = [
    (Button::Minimize, '–'),
    (Button::Maximize, '□'),
    (Button::Close, '×'),
];
const BUTTON_CELLS: usize = 3;

/// The wordmark that opens the row.
const BRAND: &str = " [ FOLDWAVE ]";

/// The row, `cols` cells wide: the wordmark, the title (cut short with `…`
/// when it does not fit), and the buttons at the right end, the one under
/// the pointer lit. Too narrow for the buttons, they are left out; too
/// narrow for the wordmark too, the title starts the row.
pub fn line(title: &str, cols: usize, hover: Option<Button>) -> Vec<(char, Kind)> {
    let mut out: Vec<(char, Kind)> = Vec::with_capacity(cols);
    let buttons = if cols >= buttons_width() + 4 {
        buttons_width()
    } else {
        0
    };
    let room = cols - buttons;
    if room >= BRAND.chars().count() + 2 {
        out.extend(BRAND.chars().map(|c| (c, Kind::Accent)));
        out.extend("  ".chars().map(|c| (c, Kind::Label)));
    } else if room > 0 {
        out.push((' ', Kind::Label));
    }
    let left = room.saturating_sub(out.len());
    let shown: Vec<char> = title.chars().filter(|c| !c.is_control()).collect();
    if shown.len() <= left {
        out.extend(shown.iter().map(|&c| (c, Kind::Value)));
    } else if left > 0 {
        out.extend(shown[..left - 1].iter().map(|&c| (c, Kind::Value)));
        out.push(('…', Kind::Value));
    }
    out.resize(room, (' ', Kind::Label));
    if buttons > 0 {
        for (button, sign) in BUTTONS {
            let kind = if hover == Some(button) {
                Kind::Hover
            } else {
                Kind::Button
            };
            out.extend([(' ', kind), (sign, kind), (' ', kind)]);
        }
    }
    out
}

/// How many cells the buttons take.
pub fn buttons_width() -> usize {
    BUTTONS.len() * BUTTON_CELLS
}

/// The button at column `col` of a row `cols` wide, if the buttons are
/// shown and one is there.
pub fn button_at(cols: usize, col: usize) -> Option<Button> {
    if cols < buttons_width() + 4 || col >= cols {
        return None;
    }
    let from_right = cols - 1 - col;
    let index = BUTTONS.len().checked_sub(1 + from_right / BUTTON_CELLS)?;
    Some(BUTTONS[index].0)
}

/// The edge or corner of a `width x height` window within `grip` pixels of
/// the point `(x, y)`: where a press resizes it. A corner reaches twice as
/// far along each edge, so it is not a pixel-perfect target.
pub fn edge_at(x: i32, y: i32, width: u32, height: u32, grip: u32) -> Option<Edge> {
    let (w, h, g) = (width as i32, height as i32, grip as i32);
    if x < 0 || y < 0 || x >= w || y >= h {
        return None;
    }
    let (left, right, top, bottom) = (x < g, x >= w - g, y < g, y >= h - g);
    let near = |v: i32, end: i32| v < 2 * g || v >= end - 2 * g;
    let corner = (left || right || top || bottom) && near(x, w) && near(y, h);
    let (west, north) = (x < w / 2, y < h / 2);
    if corner {
        return Some(match (north, west) {
            (true, true) => Edge::TopLeft,
            (true, false) => Edge::TopRight,
            (false, true) => Edge::BottomLeft,
            (false, false) => Edge::BottomRight,
        });
    }
    match (top, bottom, left, right) {
        (true, ..) => Some(Edge::Top),
        (_, true, ..) => Some(Edge::Bottom),
        (_, _, true, _) => Some(Edge::Left),
        (_, _, _, true) => Some(Edge::Right),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(row: &[(char, Kind)]) -> String {
        row.iter().map(|(c, _)| *c).collect()
    }

    #[test]
    fn the_row_reads_wordmark_title_and_buttons() {
        let row = line("bash", 40, None);
        assert_eq!(row.len(), 40, "exactly the row");
        assert_eq!(text(&row), " [ FOLDWAVE ]  bash             –  □  × ");
        assert!(row[1..13].iter().all(|(_, k)| *k == Kind::Accent));
        assert!(row[31..].iter().all(|(_, k)| *k == Kind::Button));
        // The button under the pointer is lit, and only it.
        let lit = line("bash", 40, Some(Button::Close));
        assert!(lit[37..].iter().all(|(_, k)| *k == Kind::Hover));
        assert!(lit[31..37].iter().all(|(_, k)| *k == Kind::Button));
    }

    #[test]
    fn a_long_title_is_cut_and_a_narrow_row_keeps_what_fits() {
        let row = line("a very long title that will not fit in here", 40, None);
        assert_eq!(row.len(), 40);
        assert_eq!(text(&row), " [ FOLDWAVE ]  a very long tit… –  □  × ");
        // Control characters in a title are not drawn.
        assert!(text(&line("a\u{1b}b", 40, None)).contains("  ab "));
        // Too narrow for the wordmark: the title and the buttons.
        assert_eq!(text(&line("vim", 16, None)), " vim    –  □  × ");
        // Too narrow for the buttons: no buttons, and still the row.
        let tiny = line("vim", 8, None);
        assert_eq!(tiny.len(), 8);
        assert_eq!(text(&tiny).trim(), "vim");
        assert_eq!(line("x", 0, None).len(), 0);
    }

    #[test]
    fn a_click_finds_its_button_and_the_rest_of_the_row_drags() {
        let cols = 40;
        assert_eq!(button_at(cols, 39), Some(Button::Close));
        assert_eq!(button_at(cols, 37), Some(Button::Close));
        assert_eq!(button_at(cols, 36), Some(Button::Maximize));
        assert_eq!(button_at(cols, 34), Some(Button::Maximize));
        assert_eq!(button_at(cols, 33), Some(Button::Minimize));
        assert_eq!(button_at(cols, 31), Some(Button::Minimize));
        assert_eq!(button_at(cols, 30), None, "the row itself: a drag");
        assert_eq!(button_at(cols, 0), None);
        assert_eq!(button_at(cols, 40), None, "past the row");
        assert_eq!(button_at(8, 7), None, "no buttons on a row this narrow");
        // What is drawn and what is hit agree.
        let row = line("t", cols, None);
        for col in 0..cols {
            assert_eq!(
                button_at(cols, col).is_some(),
                row[col].1 == Kind::Button,
                "column {col}"
            );
        }
    }

    #[test]
    fn a_press_near_the_edge_resizes_from_that_edge_or_corner() {
        let (w, h, g) = (800, 600, 6);
        assert_eq!(
            edge_at(400, 300, w, h, g),
            None,
            "the middle is the window's"
        );
        assert_eq!(edge_at(400, 2, w, h, g), Some(Edge::Top));
        assert_eq!(edge_at(400, 597, w, h, g), Some(Edge::Bottom));
        assert_eq!(edge_at(2, 300, w, h, g), Some(Edge::Left));
        assert_eq!(edge_at(798, 300, w, h, g), Some(Edge::Right));
        assert_eq!(edge_at(1, 1, w, h, g), Some(Edge::TopLeft));
        assert_eq!(edge_at(799, 1, w, h, g), Some(Edge::TopRight));
        assert_eq!(edge_at(1, 599, w, h, g), Some(Edge::BottomLeft));
        assert_eq!(edge_at(799, 599, w, h, g), Some(Edge::BottomRight));
        // A corner reaches a little way along each edge.
        assert_eq!(edge_at(10, 2, w, h, g), Some(Edge::TopLeft));
        assert_eq!(edge_at(13, 2, w, h, g), Some(Edge::Top));
        // Just inside the grip is the window's again; outside it is nothing.
        assert_eq!(edge_at(400, 6, w, h, g), None);
        assert_eq!(edge_at(-1, 300, w, h, g), None);
        assert_eq!(edge_at(800, 300, w, h, g), None);
    }
}
