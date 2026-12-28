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

/// Where a pane starts: `program` in `dir`, the directory its pane last
/// reported (OSC 7) or its session saved. A Windows directory that exists
/// becomes the process's own. A Linux path (`/home/u`) with WSL as the
/// program becomes `wsl.exe --cd <dir>`, since the process cannot start in
/// a Linux directory; it replaces a leading `~` argument, which `--cd` does
/// the work of. Anything else starts where fwterm does. Returns the program
/// to run, the process's directory, and whether `dir` was honoured.
pub fn place(
    mut program: Vec<String>,
    dir: Option<&str>,
    is_dir: &dyn Fn(&str) -> bool,
) -> (Vec<String>, Option<String>, bool) {
    let Some(dir) = dir else {
        return (program, None, false);
    };
    let wsl = program.first().is_some_and(|p| {
        std::path::Path::new(p)
            .file_stem()
            .and_then(|s| s.to_str())
            .is_some_and(|s| s.eq_ignore_ascii_case("wsl"))
    });
    // A Linux path first: on Windows `/tmp` also names `D:\tmp` on the
    // current drive, which may exist, so it is never taken as a Windows
    // directory.
    let linux = dir.starts_with('/');
    if wsl && linux {
        if program.get(1).is_some_and(|a| a == "~") {
            program.remove(1);
        }
        program.splice(1..1, ["--cd".to_string(), dir.to_string()]);
        return (program, None, true);
    }
    if !(cfg!(windows) && linux) && is_dir(dir) {
        return (program, Some(dir.to_string()), true);
    }
    (program, None, false)
}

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
    /// Each pane's shell, by number, when it was chosen (Alt+Shift+N)
    /// rather than the default: a command line as `shell =` saves it. The
    /// window starts it again only if it is still one of the shells it
    /// finds on this machine.
    pub shells: Vec<Option<String>>,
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
        for (i, sh) in self.shells.iter().enumerate() {
            if let Some(sh) = sh {
                s.push_str(&format!("shell {i} {sh}\n"));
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
        let (mut dirs, mut shells) = (vec![None; panes], vec![None; panes]);
        for line in lines {
            let (into, rest) = match line.split_once(' ')? {
                ("pane", rest) => (&mut dirs, rest),
                ("shell", rest) => (&mut shells, rest),
                _ => return None,
            };
            let (i, value) = rest.split_once(' ')?;
            let i: usize = i.parse().ok()?;
            if value.is_empty() || value.chars().any(char::is_control) {
                return None;
            }
            *into.get_mut(i)? = Some(value.to_string());
        }
        (panes > 0 && focus < panes).then_some(Saved {
            layout,
            panes,
            focus,
            dirs,
            shells,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pane_starts_in_its_directory_windows_or_wsl() {
        let v = |s: &[&str]| s.iter().map(|x| x.to_string()).collect::<Vec<_>>();
        let windows = |d: &str| d.starts_with("C:");
        // A Windows directory that exists: the process's own.
        assert_eq!(
            place(v(&["cmd.exe"]), Some("C:/src"), &windows),
            (v(&["cmd.exe"]), Some("C:/src".into()), true)
        );
        // A Linux path with WSL: --cd, after wsl.exe, in place of `~`.
        assert_eq!(
            place(
                v(&["C:/Windows/System32/wsl.exe"]),
                Some("/home/u/my src"),
                &windows
            ),
            (
                v(&["C:/Windows/System32/wsl.exe", "--cd", "/home/u/my src"]),
                None,
                true
            )
        );
        assert_eq!(
            place(v(&["WSL.EXE", "~", "-d", "Ubuntu"]), Some("/tmp"), &windows),
            (v(&["WSL.EXE", "--cd", "/tmp", "-d", "Ubuntu"]), None, true)
        );
        // `/tmp` is a Linux path even where `D:\tmp` exists (seen on the
        // founder's machine: WSL started in /mnt/d/tmp).
        let everything = |_: &str| true;
        assert_eq!(
            place(v(&["wsl.exe"]), Some("/tmp"), &everything),
            (v(&["wsl.exe", "--cd", "/tmp"]), None, true)
        );
        if cfg!(windows) {
            assert_eq!(
                place(v(&["cmd.exe"]), Some("/tmp"), &everything),
                (v(&["cmd.exe"]), None, false),
                "nor the process's directory for another shell"
            );
        }
        // A Linux path without WSL, or a Windows one that is gone: nowhere.
        assert_eq!(
            place(v(&["pwsh.exe"]), Some("/tmp"), &windows),
            (v(&["pwsh.exe"]), None, false)
        );
        assert_eq!(
            place(v(&["wsl.exe"]), Some("D:/gone"), &windows),
            (v(&["wsl.exe"]), None, false)
        );
        assert_eq!(
            place(v(&["wsl.exe"]), None, &windows),
            (v(&["wsl.exe"]), None, false)
        );
    }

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
            shells: vec![None, Some("wsl.exe ~".into()), None],
        };
        let text = s.to_text();
        assert!(text.contains("pane 0 C:/Users/u/My Docs\n"));
        assert!(!text.contains("pane 1"), "no directory, no line");
        assert!(text.contains("shell 1 wsl.exe ~\n"));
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
