//! Choosing the shell for a new pane (Alt+Shift+N): the shells fwterm found
//! on this machine (`first_run::find_shells`: PowerShell 7, Windows
//! PowerShell, Command Prompt, Git Bash, WSL), one per row, the default
//! marked. An arrow and Enter, or a row's number, picks one, and the
//! focused pane splits along its longer side running it; Esc picks none.
//! The plain split keys keep running the default shell.

use crate::settings_ui::{self, Cell, Key, Paint};

/// What a key did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    /// Split with this shell: its command line as `shell =` saves it.
    Pick(String),
    Cancel,
}

/// The chooser while it is open.
#[derive(Debug, Clone)]
pub struct Chooser {
    /// Each shell's name and command line.
    shells: Vec<(String, String)>,
    /// The default's row, if it is one of them.
    default: Option<usize>,
    at: usize,
}

impl Chooser {
    /// Over `shells` (name, command line), the row whose command is
    /// `default` marked and selected first.
    pub fn new(shells: Vec<(String, String)>, default: &str) -> Chooser {
        // By program name: `wsl.exe` is `C:\Windows\System32\wsl.exe`.
        let stem = |cmd: &str| {
            let first = crate::first_run::split_command(cmd)
                .into_iter()
                .next()
                .unwrap_or_default();
            std::path::Path::new(&first)
                .file_stem()
                .map(|s| s.to_string_lossy().to_ascii_lowercase())
        };
        let want = stem(default);
        let default = shells
            .iter()
            .position(|(_, c)| want.is_some() && stem(c) == want);
        Chooser {
            at: default.unwrap_or(0),
            shells,
            default,
        }
    }

    /// Take a key; `None` keeps it open.
    pub fn key(&mut self, k: Key) -> Option<Outcome> {
        let n = self.shells.len();
        match k {
            Key::Esc => Some(Outcome::Cancel),
            Key::Up if n > 0 => {
                self.at = (self.at + n - 1) % n;
                None
            }
            Key::Down if n > 0 => {
                self.at = (self.at + 1) % n;
                None
            }
            Key::Enter => self
                .shells
                .get(self.at)
                .map(|(_, c)| Outcome::Pick(c.clone())),
            Key::Char(c @ '1'..='9') => {
                let i = c as usize - '1' as usize;
                self.shells.get(i).map(|(_, c)| Outcome::Pick(c.clone()))
            }
            _ => None,
        }
    }

    /// The chooser drawn `w x h` cells: a numbered row per shell, the
    /// selected one lit, the default marked, the keys at the bottom.
    pub fn render(&self, w: usize, h: usize) -> Vec<Vec<Cell>> {
        let (w, h) = (w.max(40), h.max(self.shells.len() + 5));
        let mut g = settings_ui::panel(w, h, " [ NEW PANE ] ");
        settings_ui::put(
            &mut g,
            2,
            3,
            "Split the focused pane, running:",
            Paint::Label,
            false,
        );
        for (i, (name, _)) in self.shells.iter().enumerate() {
            let mark = if Some(i) == self.default {
                "  (default)"
            } else {
                ""
            };
            let line = format!(" {}  {name}{mark} ", i + 1);
            settings_ui::put(&mut g, 4 + i, 3, &line, Paint::Value, i == self.at);
        }
        settings_ui::put(
            &mut g,
            h - 2,
            3,
            "\u{2191}\u{2193} and Enter, or a number, picks \u{b7} Esc closes",
            Paint::Hint,
            false,
        );
        g
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shells() -> Vec<(String, String)> {
        [
            ("PowerShell 7", "pwsh.exe"),
            ("Command Prompt", "cmd.exe"),
            ("WSL", "wsl.exe"),
        ]
        .iter()
        .map(|(n, c)| (n.to_string(), c.to_string()))
        .collect()
    }

    #[test]
    fn the_default_is_marked_and_a_shell_is_picked_by_arrows_or_number() {
        let mut c = Chooser::new(shells(), "WSL.EXE");
        let text: String = c
            .render(50, 10)
            .iter()
            .map(|r| r.iter().map(|x| x.0).collect::<String>() + "\n")
            .collect();
        assert!(text.contains("3  WSL  (default)"), "{text}");
        assert!(text.contains("1  PowerShell 7"));
        assert_eq!(
            c.key(Key::Enter),
            Some(Outcome::Pick("wsl.exe".into())),
            "starts on the default"
        );
        assert_eq!(c.key(Key::Down), None);
        assert_eq!(
            c.key(Key::Enter),
            Some(Outcome::Pick("pwsh.exe".into())),
            "wraps round"
        );
        assert_eq!(c.key(Key::Up), None);
        assert_eq!(c.key(Key::Up), None);
        assert_eq!(c.key(Key::Enter), Some(Outcome::Pick("cmd.exe".into())));
        assert_eq!(
            c.key(Key::Char('1')),
            Some(Outcome::Pick("pwsh.exe".into()))
        );
        assert_eq!(c.key(Key::Char('9')), None, "no ninth shell");
        assert_eq!(c.key(Key::Char('x')), None);
        assert_eq!(c.key(Key::Esc), Some(Outcome::Cancel));
        // A default that is not among them: nothing marked, the first first.
        let mut c = Chooser::new(shells(), "nu.exe");
        assert_eq!(c.key(Key::Enter), Some(Outcome::Pick("pwsh.exe".into())));
    }
}
