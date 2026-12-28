//! Restoring a session (design §8.7f, R1): foldwave opens with the panes it
//! closed with, split the same way, each in the directory its program last
//! reported (OSC 7), with the focus where it was.
//!
//! The window writes `session.txt` beside the settings whenever what it
//! would restore changes, so a crash loses nothing, and deletes it when the
//! last pane exits on its own (everything was closed on purpose). Each pane
//! comes back running the default shell: no other program is started again
//! on its own, since re-running whatever a pane last ran (a build, a
//! deploy) at startup is not safe. Panes a Claude Code lead opened for its
//! teammates are left out; the lead opens them again.
//!
//! ```text
//! fwterm-session 1
//! layout a 0.5000 p 0 d 0.5000 p 1 p 2
//! focus 1
//! pane 0 C:/Users/u/src/foldwave
//! pane 2 /home/u
//! ```

/// What a session file restores.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Saved {
    /// The split tree (`Layout::to_text`), panes numbered from 0.
    pub layout: String,
    /// How many panes it names.
    pub panes: usize,
    /// The focused pane's number.
    pub focus: usize,
    /// Each pane's directory, by number; `None` where none was reported.
    pub dirs: Vec<Option<String>>,
}

const HEADER: &str = "fwterm-session 1";

impl Saved {
    /// The file's text.
    pub fn to_text(&self) -> String {
        let mut s = format!("{HEADER}\nlayout {}\nfocus {}\n", self.layout, self.focus);
        for (i, d) in self.dirs.iter().enumerate() {
            if let Some(d) = d {
                s.push_str(&format!("pane {i} {d}\n"));
            }
        }
        s
    }

    /// The inverse of [`Saved::to_text`]; `None` for a file of another
    /// version or one that does not read whole. The layout itself is
    /// checked when it is built (`Layout::from_text`).
    pub fn from_text(text: &str) -> Option<Saved> {
        let mut lines = text.lines();
        if lines.next()? != HEADER {
            return None;
        }
        let layout = lines.next()?.strip_prefix("layout ")?.to_string();
        let panes = layout.split_whitespace().filter(|t| *t == "p").count();
        let focus: usize = lines.next()?.strip_prefix("focus ")?.parse().ok()?;
        let mut dirs = vec![None; panes];
        for line in lines {
            let rest = line.strip_prefix("pane ")?;
            let (i, dir) = rest.split_once(' ')?;
            let i: usize = i.parse().ok()?;
            if dir.is_empty() || dir.chars().any(char::is_control) {
                return None;
            }
            *dirs.get_mut(i)? = Some(dir.to_string());
        }
        (panes > 0 && focus < panes).then_some(Saved {
            layout,
            panes,
            focus,
            dirs,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_session_goes_to_text_and_back() {
        let s = Saved {
            layout: "a 0.5000 p 0 d 0.5000 p 1 p 2".into(),
            panes: 3,
            focus: 1,
            dirs: vec![
                Some("C:/Users/u/My Docs".into()),
                None,
                Some("/home/u".into()),
            ],
        };
        let text = s.to_text();
        assert!(text.contains("pane 0 C:/Users/u/My Docs\n"));
        assert!(!text.contains("pane 1"), "no directory, no line");
        assert_eq!(Saved::from_text(&text), Some(s));
    }

    #[test]
    fn a_damaged_or_foreign_file_restores_nothing() {
        let good = "fwterm-session 1\nlayout p 0\nfocus 0\n";
        assert!(Saved::from_text(good).is_some());
        for bad in [
            "",
            "fwterm-session 2\nlayout p 0\nfocus 0\n",
            "fwterm-session 1\nlayout p 0\nfocus 1\n",
            "fwterm-session 1\nfocus 0\nlayout p 0\n",
            "fwterm-session 1\nlayout p 0\nfocus 0\npane 3 /x\n",
            "fwterm-session 1\nlayout p 0\nfocus 0\npane 0 \n",
            "fwterm-session 1\nlayout p 0\nfocus 0\nnonsense\n",
        ] {
            assert_eq!(Saved::from_text(bad), None, "{bad:?}");
        }
    }
}
