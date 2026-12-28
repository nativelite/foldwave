//! The instrument strip (design §11 row 17): one row under the title bar
//! reading out what fwterm is doing, `PANES 04 · FOCUS 1 · CPU 0.1 % · LOG
//! E: 364.1 GB FREE · INDEX CPU · HOSTS 16/16`; the agents atrium runs in the
//! panes, one glyph each by pane (`AGENTS 1 ●●◆  3 ✓✗`: working, waiting on a
//! decision, finished, failed), so an agent behind a zoomed pane is still
//! present; and while any wait on a decision, how many and the newest thing
//! not yet looked at (`agents.rs`). `instruments = off` in the settings file
//! hides it.

use crate::agents::Status;

/// What the strip reads out.
#[derive(Debug, Clone, PartialEq)]
pub struct Readings {
    pub panes: usize,
    /// The focused pane's number, from 1.
    pub focus: usize,
    /// fwterm's CPU (the window and its pane hosts) as a share of the
    /// machine, as Task Manager shows it; `None` before the first reading.
    pub cpu: Option<f64>,
    /// The log drive and what it has free; `None` without logs.
    pub log: Option<(String, u64)>,
    /// Where search signatures are built: `GPU`, `CPU`, or `OFF`.
    pub index: &'static str,
    /// Pane hosts running of those started; `None` without any.
    pub hosts: Option<(usize, usize)>,
    /// The agents in each pane that runs an atrium: the pane's number, from
    /// 1, and each agent's status in atrium's order. Panes without agents
    /// are left out.
    pub agents: Vec<(usize, Vec<Status>)>,
    /// The panes whose agent waits with its prompt cache still warm, soonest
    /// cold first, with the time it has left (`cold.rs`, design §8.7e T4).
    /// Their agents lead the roster in this order, each followed by its
    /// minutes; the rest follow in pane order.
    pub warm: Vec<(usize, std::time::Duration)>,
    /// How long agents waited on the human today, in minutes, every
    /// window's added up (`waited.rs`, design §8.7e T5); shown once above
    /// zero.
    pub waited: u64,
    /// Decisions agents in the panes are waiting on.
    pub decisions: usize,
    /// The newest thing not yet looked at (a decision, an agent finished or
    /// failed), as one line.
    pub ask: Option<String>,
    /// The focused pane's title, if its program set one (`OSC 0`/`2`).
    pub title: Option<String>,
}

/// An agent's presence: one glyph.
pub fn glyph(s: Status) -> (char, Kind) {
    match s {
        Status::Running => ('\u{25CF}', Kind::Value), // ●
        Status::Waiting => ('\u{25C6}', Kind::Bad),   // ◆
        Status::Finished => ('\u{2713}', Kind::Good), // ✓
        Status::Failed => ('\u{2717}', Kind::Bad),    // ✗
        Status::Idle => ('\u{25CF}', Kind::Label),    // ● dim
    }
}

/// How a piece of the strip is drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Label,
    Value,
    Accent,
    Good,
    Bad,
    /// A button at rest: raised a little from the strip, so it reads as
    /// one.
    Button,
    /// The button under the pointer: lit.
    Hover,
}

/// The strip's pieces, left to right.
pub fn segments(r: &Readings) -> Vec<(String, Kind)> {
    let mut out: Vec<(String, Kind)> = vec![(" ".into(), Kind::Label)];
    let mut item = |label: &str, value: String, kind: Kind| {
        if out.len() > 1 {
            out.push(("  ·  ".into(), Kind::Label));
        }
        out.push((format!("{label} "), Kind::Label));
        out.push((value, kind));
    };
    item("PANES", format!("{:02}", r.panes), Kind::Value);
    let focus = match &r.title {
        Some(title) => format!("{}  {title}", r.focus),
        None => r.focus.to_string(),
    };
    item("FOCUS", focus, Kind::Value);
    let cpu = r.cpu.map_or("—".into(), |c| format!("{:.1} %", c * 100.0));
    item("CPU", cpu, Kind::Value);
    if let Some((drive, free)) = &r.log {
        item(
            &format!("LOG {drive}"),
            format!("{} FREE", crate::logstore::human(*free)),
            Kind::Value,
        );
    }
    item("INDEX", r.index.to_string(), Kind::Accent);
    if let Some((up, all)) = r.hosts {
        let kind = if up == all { Kind::Good } else { Kind::Bad };
        item("HOSTS", format!("{up}/{all}"), kind);
    }
    if r.decisions > 0 {
        out.push(("  ·  ".into(), Kind::Label));
        out.push(("DECISIONS ".into(), Kind::Label));
        out.push((r.decisions.to_string(), Kind::Bad));
    }
    // What needs the human before the roster: the strip is cut from the
    // right, so with many agents the key and the message still show, and a
    // long message cuts into the roster, not the other way round. The key
    // before the message for the same reason.
    if let Some(ask) = &r.ask {
        out.push(("  ·  ".into(), Kind::Label));
        out.push(("CTRL+SHIFT+J".into(), Kind::Accent));
        out.push(("  ›  ".into(), Kind::Accent));
        out.push((ask.clone(), Kind::Value));
    }
    if !r.agents.is_empty() {
        out.push(("  ·  ".into(), Kind::Label));
        out.push(("AGENTS ".into(), Kind::Label));
        // The waiting agents that go cold soonest first, with the minutes
        // they have left; then the rest, in pane order.
        let warm = r.warm.iter().filter_map(|&(pane, left)| {
            let (_, agents) = r.agents.iter().find(|(p, _)| *p == pane)?;
            Some((pane, agents, Some(left)))
        });
        let rest = r
            .agents
            .iter()
            .filter(|(p, _)| !r.warm.iter().any(|(w, _)| w == p))
            .map(|(pane, agents)| (*pane, agents, None));
        for (i, (pane, agents, left)) in warm.chain(rest).enumerate() {
            if i > 0 {
                out.push(("  ".into(), Kind::Label));
            }
            out.push((format!("{pane} "), Kind::Label));
            for &s in agents {
                let (ch, kind) = glyph(s);
                out.push((ch.to_string(), kind));
            }
            if let Some(left) = left {
                let kind = if left.as_secs() < 60 {
                    Kind::Bad
                } else {
                    Kind::Label
                };
                out.push((format!(" {}", crate::cold::minutes(left)), kind));
            }
        }
    }
    if r.waited > 0 {
        out.push(("  ·  ".into(), Kind::Label));
        out.push(("WAITED ".into(), Kind::Label));
        out.push((crate::waited::show(r.waited), Kind::Value));
    }
    out
}

/// The strip as one line of text, with each character's kind.
pub fn line(r: &Readings) -> Vec<(char, Kind)> {
    segments(r)
        .into_iter()
        .flat_map(|(s, k)| s.chars().map(move |c| (c, k)).collect::<Vec<_>>())
        .collect()
}

/// The strip as text for `FOLDWAVE_TRACE_STRIP`: each agent glyph followed by
/// its kind in brackets (`●[Value]` working, `●[Label]` idle), since the
/// glyph alone does not say.
pub fn trace_text(line: &[(char, Kind)]) -> String {
    let mut s = String::new();
    for &(c, k) in line {
        s.push(c);
        if matches!(c, '\u{25CF}' | '\u{25C6}' | '\u{2713}' | '\u{2717}') {
            s.push_str(&format!("[{k:?}]"));
        }
    }
    s.trim_end().to_string()
}

/// The two buttons at the strip's right end, for whoever does not know the
/// keys: the settings sheet (Ctrl+,) and the help (F1).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Button {
    Settings,
    Help,
}

// Plain words: a gear (U+2699) came through the font fallback wider than a
// cell and was cut off.
const SETTINGS: &str = "SETTINGS";
const HELP: &str = "HELP";

/// The buttons as drawn, left to right: two spaces between them and one
/// after, at the strip's right edge, both at rest.
pub fn buttons() -> Vec<(String, Kind)> {
    buttons_lit(None)
}

/// The buttons as drawn with `hover`, the one under the pointer, lit.
fn buttons_lit(hover: Option<Button>) -> Vec<(String, Kind)> {
    let kind = |b: Button| {
        if hover == Some(b) {
            Kind::Hover
        } else {
            Kind::Button
        }
    };
    vec![
        (SETTINGS.into(), kind(Button::Settings)),
        ("  ".into(), Kind::Label),
        (HELP.into(), kind(Button::Help)),
        (" ".into(), Kind::Label),
    ]
}

/// How many columns the buttons take, their gap and trailing space included.
pub fn buttons_width() -> usize {
    buttons().iter().map(|(s, _)| s.chars().count()).sum()
}

/// The button a click at column `col` of a `cols`-wide strip hits, if any.
pub fn button_at(cols: usize, col: usize) -> Option<Button> {
    let start = cols.checked_sub(buttons_width())?;
    let settings = SETTINGS.chars().count();
    let help = HELP.chars().count();
    let at = col.checked_sub(start)?;
    if at < settings {
        Some(Button::Settings)
    } else if at >= settings + 2 && at < settings + 2 + help {
        Some(Button::Help)
    } else {
        None
    }
}

/// The strip's row as drawn `cols` wide: the readings cut so they end at
/// least two columns before the buttons (a long ask never runs into them),
/// then the buttons against the right edge, `hover` (the one under the
/// pointer) lit. A strip too narrow for the buttons shows the readings
/// alone.
pub fn with_buttons(
    line: &[(char, Kind)],
    cols: usize,
    hover: Option<Button>,
) -> Vec<(char, Kind)> {
    let blank = (' ', Kind::Label);
    let Some(start) = cols.checked_sub(buttons_width()) else {
        return (0..cols)
            .map(|c| line.get(c).copied().unwrap_or(blank))
            .collect();
    };
    let cut = start.saturating_sub(2);
    let tail: Vec<(char, Kind)> = buttons_lit(hover)
        .into_iter()
        .flat_map(|(s, k)| s.chars().map(move |c| (c, k)).collect::<Vec<_>>())
        .collect();
    (0..cols)
        .map(|c| {
            if c < cut {
                line.get(c).copied().unwrap_or(blank)
            } else if c >= start {
                tail[c - start]
            } else {
                blank
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(r: &Readings) -> String {
        line(r).into_iter().map(|(c, _)| c).collect()
    }

    #[test]
    fn the_strip_reads_out_panes_cpu_logs_index_and_hosts() {
        let r = Readings {
            panes: 16,
            focus: 3,
            cpu: Some(0.0012),
            log: Some(("E:".into(), 364 * (1 << 30))),
            index: "CPU",
            hosts: Some((16, 16)),
            agents: Vec::new(),
            warm: Vec::new(),
            waited: 0,
            decisions: 0,
            ask: None,
            title: None,
        };
        assert_eq!(
            text(&r),
            " PANES 16  ·  FOCUS 3  ·  CPU 0.1 %  ·  LOG E: 364.0 GB FREE  ·  INDEX CPU  ·  HOSTS 16/16"
        );
        let hosts = segments(&r).last().cloned().unwrap();
        assert_eq!(hosts, ("16/16".into(), Kind::Good));
        let down = Readings {
            hosts: Some((15, 16)),
            ..r.clone()
        };
        assert_eq!(
            segments(&down).last().unwrap().1,
            Kind::Bad,
            "a host down shows"
        );
    }

    #[test]
    fn what_is_not_known_or_not_running_is_left_out() {
        let r = Readings {
            panes: 1,
            focus: 1,
            cpu: None,
            log: None,
            index: "OFF",
            hosts: None,
            agents: Vec::new(),
            warm: Vec::new(),
            waited: 0,
            decisions: 0,
            ask: None,
            title: None,
        };
        assert_eq!(text(&r), " PANES 01  ·  FOCUS 1  ·  CPU —  ·  INDEX OFF");
    }

    #[test]
    fn agents_show_one_glyph_each_by_pane() {
        let r = Readings {
            panes: 4,
            focus: 1,
            cpu: None,
            log: None,
            index: "OFF",
            hosts: None,
            agents: vec![
                (1, vec![Status::Running, Status::Running, Status::Waiting]),
                (3, vec![Status::Finished, Status::Failed]),
            ],
            warm: Vec::new(),
            waited: 0,
            decisions: 1,
            ask: None,
            title: None,
        };
        assert_eq!(
            text(&r),
            " PANES 04  ·  FOCUS 1  ·  CPU —  ·  INDEX OFF  ·  DECISIONS 1  ·  AGENTS 1 \u{25CF}\u{25CF}\u{25C6}  3 \u{2713}\u{2717}"
        );
        // With something to show, the key and the message come before the
        // roster: the strip is cut from the right, so the roster is what a
        // long message cuts into.
        let asked = Readings {
            ask: Some("dev_1: deploy: merge?".into()),
            title: None,
            ..r.clone()
        };
        assert_eq!(
            text(&asked),
            " PANES 04  ·  FOCUS 1  ·  CPU —  ·  INDEX OFF  ·  DECISIONS 1  ·  CTRL+SHIFT+J  ›  dev_1: deploy: merge?  ·  AGENTS 1 \u{25CF}\u{25CF}\u{25C6}  3 \u{2713}\u{2717}"
        );
        let kinds: Vec<Kind> = segments(&r)
            .iter()
            .filter(|(s, _)| {
                s.chars()
                    .all(|c| "\u{25CF}\u{25C6}\u{2713}\u{2717}".contains(c))
            })
            .map(|(_, k)| *k)
            .collect();
        assert_eq!(
            kinds,
            [Kind::Value, Kind::Value, Kind::Bad, Kind::Good, Kind::Bad],
            "working plain, waiting and failed red, finished green"
        );
    }

    #[test]
    fn waiting_agents_lead_the_roster_soonest_cold_first_with_their_minutes() {
        use std::time::Duration;
        let r = Readings {
            panes: 4,
            focus: 1,
            cpu: None,
            log: None,
            index: "OFF",
            hosts: None,
            agents: vec![
                (1, vec![Status::Running]),
                (2, vec![Status::Finished]),
                (3, vec![Status::Waiting]),
                (4, vec![Status::Idle]),
            ],
            warm: vec![
                (3, Duration::from_secs(45)),
                (2, Duration::from_secs(52 * 60 + 30)),
            ],
            waited: 0,
            decisions: 0,
            ask: None,
            title: None,
        };
        assert_eq!(
            text(&r),
            " PANES 04  ·  FOCUS 1  ·  CPU —  ·  INDEX OFF  ·  AGENTS 3 \u{25C6} <1m  2 \u{2713} 52m  1 \u{25CF}  4 \u{25CF}"
        );
        let segs = segments(&r);
        assert!(
            segs.contains(&(" <1m".into(), Kind::Bad)),
            "the last minute is red"
        );
        assert!(segs.contains(&(" 52m".into(), Kind::Label)));
        // A warm pane the roster does not hold is left out, and with none
        // warm the roster is in pane order, as before.
        let none = Readings {
            warm: vec![(9, Duration::from_secs(600))],
            ..r.clone()
        };
        assert!(text(&none).ends_with("AGENTS 1 \u{25CF}  2 \u{2713}  3 \u{25C6}  4 \u{25CF}"));
    }

    #[test]
    fn the_days_waiting_shows_last_once_there_is_any() {
        let r = Readings {
            panes: 1,
            focus: 1,
            cpu: None,
            log: None,
            index: "OFF",
            hosts: None,
            agents: vec![(1, vec![Status::Waiting])],
            warm: Vec::new(),
            waited: 65,
            decisions: 0,
            ask: None,
            title: None,
        };
        assert!(
            text(&r).ends_with("AGENTS 1 \u{25C6}  ·  WAITED 1h 05m"),
            "{}",
            text(&r)
        );
        let none = Readings { waited: 0, ..r };
        assert!(!text(&none).contains("WAITED"));
    }

    #[test]
    fn decisions_waiting_show_their_count_and_the_newest_unseen() {
        let r = Readings {
            panes: 2,
            focus: 1,
            cpu: None,
            log: None,
            index: "OFF",
            hosts: None,
            agents: Vec::new(),
            warm: Vec::new(),
            waited: 0,
            decisions: 2,
            ask: Some("dev_1: deploy: merge?".into()),
            title: None,
        };
        assert_eq!(
            text(&r),
            " PANES 02  ·  FOCUS 1  ·  CPU —  ·  INDEX OFF  ·  DECISIONS 2  ·  \
             CTRL+SHIFT+J  ›  dev_1: deploy: merge?"
        );
        assert!(segments(&r).contains(&("2".into(), Kind::Bad)));
        let seen = Readings { ask: None, ..r };
        let titled = Readings {
            title: Some("atrium \u{b7} dev".into()),
            ..seen.clone()
        };
        let shown = text(&titled);
        assert!(
            shown.contains("FOCUS 1  atrium \u{b7} dev  \u{b7}  CPU"),
            "the title follows the focus: {shown}"
        );
        assert!(
            text(&seen).ends_with("DECISIONS 2"),
            "the count stays until answered"
        );
    }

    #[test]
    fn a_click_on_a_button_names_it_and_the_gap_and_the_readings_miss() {
        // 40 columns: the buttons take the last 15, from column 25.
        assert_eq!(buttons_width(), 15);
        let start = 40 - 15;
        assert_eq!(button_at(40, start), Some(Button::Settings));
        assert_eq!(button_at(40, start + 7), Some(Button::Settings));
        assert_eq!(button_at(40, start + 8), None, "the gap");
        assert_eq!(button_at(40, start + 9), None, "the gap");
        assert_eq!(button_at(40, start + 10), Some(Button::Help));
        assert_eq!(button_at(40, start + 13), Some(Button::Help));
        assert_eq!(button_at(40, start + 14), None, "the trailing space");
        assert_eq!(button_at(40, 0), None, "the readings");
        assert_eq!(button_at(40, start - 1), None, "just left of them");
        assert_eq!(button_at(10, 5), None, "too narrow for the buttons");
    }

    #[test]
    fn the_buttons_sit_at_the_right_edge_and_a_long_ask_stops_short_of_them() {
        let r = Readings {
            panes: 2,
            focus: 1,
            cpu: None,
            log: None,
            index: "OFF",
            hosts: None,
            agents: Vec::new(),
            warm: Vec::new(),
            waited: 0,
            decisions: 1,
            ask: Some("dev_1: deploy: merge this very long branch name now?".into()),
            title: None,
        };
        let row = with_buttons(&line(&r), 60, None);
        let s: String = row.iter().map(|(c, _)| *c).collect();
        assert_eq!(s.chars().count(), 60);
        assert!(s.ends_with("  SETTINGS  HELP "), "{s:?}");
        assert!(s.starts_with(" PANES 02  ·  FOCUS 1"), "{s:?}");
        // The readings end two blank columns before the buttons.
        let start = 60 - buttons_width();
        assert_eq!(&s[..].chars().nth(start - 1), &Some(' '));
        assert_eq!(&s[..].chars().nth(start - 2), &Some(' '));
        assert_ne!(row[start - 3].0, ' ', "the ask fills up to the cut");
        assert_eq!(row[start].1, Kind::Button);
        assert_eq!(row[start + 10].1, Kind::Button);
        // Short readings leave the middle blank.
        let short = Readings {
            ask: None,
            title: None,
            waited: 0,
            decisions: 0,
            ..r
        };
        let s: String = with_buttons(&line(&short), 80, None)
            .iter()
            .map(|(c, _)| *c)
            .collect();
        assert_eq!(
            s,
            format!(
                "{:<65}SETTINGS  HELP ",
                " PANES 02  ·  FOCUS 1  ·  CPU —  ·  INDEX OFF"
            )
        );
        // Too narrow for them: the readings alone.
        let s: String = with_buttons(&line(&short), 10, None)
            .iter()
            .map(|(c, _)| *c)
            .collect();
        assert_eq!(s, " PANES 02 ");
    }

    #[test]
    fn the_pointer_lights_only_the_button_under_it() {
        let r = Readings {
            panes: 1,
            focus: 1,
            cpu: None,
            log: None,
            index: "OFF",
            hosts: None,
            agents: Vec::new(),
            warm: Vec::new(),
            waited: 0,
            decisions: 0,
            ask: None,
            title: None,
        };
        let start = 40 - buttons_width();
        let kinds = |hover: Option<Button>| -> Vec<Kind> {
            with_buttons(&line(&r), 40, hover)[start..]
                .iter()
                .map(|(_, k)| *k)
                .collect()
        };
        let mut rest = vec![Kind::Button; 8];
        rest.extend([Kind::Label; 2]);
        rest.extend([Kind::Button; 4]);
        rest.push(Kind::Label);
        assert_eq!(kinds(None), rest, "both at rest");
        let mut settings = rest.clone();
        settings[..8].fill(Kind::Hover);
        assert_eq!(kinds(Some(Button::Settings)), settings);
        let mut help = rest.clone();
        help[10..14].fill(Kind::Hover);
        assert_eq!(kinds(Some(Button::Help)), help);
        // Every cell the pointer lights is one a click on it would hit.
        for (i, k) in kinds(Some(Button::Help)).iter().enumerate() {
            assert_eq!(
                *k == Kind::Hover,
                button_at(40, start + i) == Some(Button::Help),
                "column {}",
                start + i
            );
        }
        assert!(
            buttons().iter().all(|(_, k)| *k != Kind::Hover),
            "nothing lit without a pointer"
        );
    }
}
