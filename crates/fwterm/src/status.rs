//! Programs' own status (design §8.7d, W3): the Program Status Protocol,
//! OSC 7501 (<https://www.superlogical.com/rex/docs/build/program-status>,
//! revision 0.4). A program reports `idle`, `working`, `done`, `blocked`
//! (with a kind: permission, question, auth) or `error`, with an app name
//! and a line of text; Claude Code does from 2.1.295. A pane keeps the
//! records the specification describes and shows one [`Summary`]: the record
//! that most needs the human.
//!
//! Everything in a report is untrusted. A report over a limit, with base64
//! that does not decode, or with a control character in its text is
//! discarded whole, as the specification requires, and invisible
//! formatting (direction overrides, zero-width characters) is taken out of
//! text that fwterm shows outside the grid.

/// A record's state.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum State {
    Idle,
    Working,
    Done,
    Error,
    Blocked,
}

/// What a blocked program waits for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Permission,
    Question,
    Auth,
}

/// One record: exactly the keys of the last report that addressed it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Record {
    pub state: State,
    pub kind: Option<Kind>,
    pub app: Option<String>,
    pub title: Option<String>,
    pub msg: Option<String>,
}

/// What a pane shows: its most pressing record, with the app inherited
/// from the nearest record above it that names one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Summary {
    pub state: State,
    pub kind: Option<Kind>,
    pub app: Option<String>,
    pub msg: Option<String>,
}

impl Summary {
    /// Who, for the strip: the record's title, else its app, else "a
    /// program".
    pub fn who(&self) -> &str {
        self.app.as_deref().unwrap_or("a program")
    }

    /// One line on what it is about: its message, else what a blocked
    /// record waits for, else nothing (the ask's own words say finished or
    /// failed).
    pub fn text(&self) -> String {
        if let Some(m) = &self.msg {
            return m.clone();
        }
        match (self.state, self.kind) {
            (State::Blocked, Some(Kind::Permission)) => "waiting for permission".into(),
            (State::Blocked, Some(Kind::Question)) => "waiting for an answer".into(),
            (State::Blocked, Some(Kind::Auth)) => "waiting to sign in".into(),
            _ => String::new(),
        }
    }
}

/// A report: set a record, or clear one and those beneath it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Report {
    /// `id` empty: the root record.
    Set { id: String, record: Record },
    /// `None`: every record.
    Clear { id: Option<String> },
}

const SEQ_MAX: usize = 4096;
const KEY_MAX: usize = 16;
const MSG_ENCODED_MAX: usize = 2732;
const MSG_MAX: usize = 2048;
const TITLE_ENCODED_MAX: usize = 256;
const TITLE_MAX: usize = 192;
const APP_MAX: usize = 32;
const ID_MAX: usize = 128;
const SEGMENT_MAX: usize = 32;
const DEPTH_MAX: usize = 8;
/// Records a pane keeps (the specification allows 64 to 256); past it the
/// least recently updated goes.
pub const RECORDS_MAX: usize = 64;

fn value_ok(v: &[u8]) -> bool {
    v.iter()
        .all(|&b| b.is_ascii_alphanumeric() || b"_.,+/=-".contains(&b))
}

fn name_ok(v: &str) -> bool {
    v.bytes()
        .all(|b| b.is_ascii_alphanumeric() || b"_.+-".contains(&b))
}

fn id_ok(id: &str) -> bool {
    id.len() <= ID_MAX
        && id.split('/').count() <= DEPTH_MAX
        && id
            .split('/')
            .all(|s| !s.is_empty() && s.len() <= SEGMENT_MAX && name_ok(s))
}

/// Standard base64, padding optional; `None` if it is not.
pub fn base64(s: &str) -> Option<Vec<u8>> {
    let s = s.trim_end_matches('=');
    let mut out = Vec::with_capacity(s.len() * 3 / 4);
    let (mut acc, mut bits) = (0u32, 0u32);
    for b in s.bytes() {
        let v = match b {
            b'A'..=b'Z' => b - b'A',
            b'a'..=b'z' => b - b'a' + 26,
            b'0'..=b'9' => b - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return None,
        };
        acc = acc << 6 | u32::from(v);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
        }
    }
    // A lone sixth of a byte left over is not base64.
    (bits < 6).then_some(out)
}

/// Text from a base64 value: UTF-8, no control characters (else `None`:
/// the report is refused), invisible formatting taken out.
fn text(v: &str, encoded_max: usize, max: usize) -> Option<String> {
    if v.len() > encoded_max {
        return None;
    }
    let bytes = base64(v)?;
    if bytes.len() > max {
        return None;
    }
    let s = String::from_utf8(bytes).ok()?;
    if s.chars().any(|c| c.is_control()) {
        return None;
    }
    Some(
        s.chars()
            .filter(|c| {
                !matches!(c,
                    '\u{200B}'..='\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2060}'..='\u{2069}' | '\u{FEFF}')
            })
            .collect(),
    )
}

/// The report in an OSC 7501 payload (`7501;` already taken off), or
/// `None` if it is to be ignored. `seq_len` is the whole sequence's length,
/// held to the limit.
pub fn parse(body: &[u8], seq_len: usize) -> Option<Report> {
    if seq_len > SEQ_MAX {
        return None;
    }
    let body = std::str::from_utf8(body).ok()?;
    let (mut state, mut id, mut kind, mut app, mut title, mut msg) =
        (None, None, None, None, None, None);
    for pair in body.split(':') {
        let Some((k, v)) = pair.split_once('=') else {
            continue;
        };
        let (k, v) = (k.trim(), v.trim());
        if k.is_empty() || k.len() > KEY_MAX || !k.bytes().all(|b| b.is_ascii_lowercase()) {
            continue;
        }
        if !value_ok(v.as_bytes()) {
            continue;
        }
        match k {
            "state" => state = Some(v),
            "id" => id = Some(v),
            "kind" => kind = Some(v),
            "app" => app = Some(v),
            "title" => title = Some(v),
            "msg" => msg = Some(v),
            _ => {}
        }
    }
    let id = match id {
        Some(i) if !id_ok(i) => return None,
        Some(i) => Some(i.to_string()),
        None => None,
    };
    let state = match state? {
        "clear" => return Some(Report::Clear { id }),
        "idle" => State::Idle,
        "working" => State::Working,
        "done" => State::Done,
        "blocked" => State::Blocked,
        "error" => State::Error,
        _ => return None,
    };
    let kind = match (state, kind) {
        (State::Blocked, Some("permission")) => Some(Kind::Permission),
        (State::Blocked, Some("question")) => Some(Kind::Question),
        (State::Blocked, Some("auth")) => Some(Kind::Auth),
        _ => None,
    };
    let app = app
        .filter(|a| !a.is_empty() && a.len() <= APP_MAX && name_ok(a))
        .map(str::to_string);
    let title = match title {
        Some(t) => Some(text(t, TITLE_ENCODED_MAX, TITLE_MAX)?),
        None => None,
    };
    let msg = match msg {
        Some(m) => Some(text(m, MSG_ENCODED_MAX, MSG_MAX)?),
        None => None,
    };
    Some(Report::Set {
        id: id.unwrap_or_default(),
        record: Record {
            state,
            kind,
            app,
            title,
            msg,
        },
    })
}

/// A pane's records, by id (`""` is the root), with when each was last
/// updated.
#[derive(Debug, Default, Clone)]
pub struct Records {
    records: Vec<(String, Record, u64)>,
    clock: u64,
}

/// `child` is `parent` or beneath it.
fn within(child: &str, parent: &str) -> bool {
    parent.is_empty()
        || child == parent
        || child
            .strip_prefix(parent)
            .is_some_and(|r| r.starts_with('/'))
}

impl Records {
    pub fn apply(&mut self, report: Report) {
        self.clock += 1;
        match report {
            Report::Clear { id: None } => self.records.clear(),
            Report::Clear { id: Some(id) } => self.records.retain(|(r, _, _)| !within(r, &id)),
            Report::Set { id, record } => {
                if let Some(e) = self.records.iter_mut().find(|(r, _, _)| *r == id) {
                    e.1 = record;
                    e.2 = self.clock;
                    return;
                }
                if self.records.len() == RECORDS_MAX {
                    let oldest = (0..self.records.len())
                        .min_by_key(|&i| self.records[i].2)
                        .unwrap();
                    self.records.remove(oldest);
                }
                self.records.push((id, record, self.clock));
            }
        }
    }

    /// A shell prompt began (OSC 133 A) or the program left: working and
    /// blocked records end; done and error stay to be seen (idle is kept).
    pub fn prompt(&mut self) {
        self.records
            .retain(|(_, r, _)| !matches!(r.state, State::Working | State::Blocked));
    }

    /// A full reset (RIS): every record goes.
    pub fn reset(&mut self) {
        self.records.clear();
    }

    /// The record that most needs the human (blocked, then error, done,
    /// working, idle; the latest of equals), its app inherited.
    pub fn summary(&self) -> Option<Summary> {
        let (id, r, _) = self
            .records
            .iter()
            .max_by_key(|(_, r, at)| (r.state, *at))?;
        let app = r.app.clone().or_else(|| {
            // The nearest ancestor that names an app.
            let mut path = id.as_str();
            loop {
                path = match path.rfind('/') {
                    Some(i) => &path[..i],
                    None if !path.is_empty() => "",
                    None => return None,
                };
                if let Some((_, a, _)) = self.records.iter().find(|(i, _, _)| i == path) {
                    if a.app.is_some() {
                        return a.app.clone();
                    }
                }
            }
        });
        Some(Summary {
            state: r.state,
            kind: r.kind,
            app,
            msg: r.msg.clone().or_else(|| r.title.clone()),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn set(body: &str) -> Report {
        parse(body.as_bytes(), body.len() + 9).expect(body)
    }

    #[test]
    fn base64_decodes_with_or_without_padding() {
        assert_eq!(base64("SGVhbHRoeQ==").unwrap(), b"Healthy");
        assert_eq!(base64("SGVhbHRoeQ").unwrap(), b"Healthy");
        assert_eq!(base64("").unwrap(), b"");
        assert!(base64("S").is_none());
        assert!(base64("SG!s").is_none());
    }

    #[test]
    fn the_specifications_example() {
        let r = set("state=blocked:kind=permission:app=terraform:msg=QXBwbHkgMyB0byBhZGQsIDEgdG8gY2hhbmdlLCAwIHRvIGRlc3Ryb3k/");
        assert_eq!(
            r,
            Report::Set {
                id: String::new(),
                record: Record {
                    state: State::Blocked,
                    kind: Some(Kind::Permission),
                    app: Some("terraform".into()),
                    title: None,
                    msg: Some("Apply 3 to add, 1 to change, 0 to destroy?".into()),
                }
            }
        );
    }

    #[test]
    fn what_is_ignored_and_what_is_refused() {
        // Malformed pairs and unknown keys are skipped.
        assert!(parse(b"state=done:bogus:x=1:KEY=2:id=a", 30).is_some());
        // No state, an unknown state, a bad id: the report is ignored.
        assert!(parse(b"app=x", 10).is_none());
        assert!(parse(b"state=sleeping", 20).is_none());
        assert!(parse(b"state=done:id=a//b", 20).is_none());
        assert!(parse(b"state=done:id=a,b", 20).is_none());
        // A pair with a byte outside the value set is skipped, not the
        // report: this one addresses the root.
        assert!(matches!(
            parse(b"state=done:id=a b", 20),
            Some(Report::Set { id, .. }) if id.is_empty()
        ));
        // Base64 that does not decode, or a control character in the text.
        assert!(parse(b"state=done:msg=A", 20).is_none());
        // A byte outside the value set skips the pair, not the report.
        assert!(matches!(
            parse(b"state=done:msg=!!!", 20),
            Some(Report::Set { record, .. }) if record.msg.is_none()
        ));
        let nl = "state=done:msg=YQpi"; // "a\nb"
        assert!(parse(nl.as_bytes(), 30).is_none());
        // Too long a sequence.
        assert!(parse(b"state=done", 5000).is_none());
        // kind only with blocked; a bad app is dropped, not the report.
        let Some(Report::Set { record, .. }) = parse(b"state=done:kind=auth:app=a b", 30) else {
            panic!()
        };
        assert_eq!((record.kind, record.app), (None, None));
    }

    #[test]
    fn invisible_formatting_is_taken_out() {
        // "a" RLO "b": U+202E between.
        let Some(Report::Set { record, .. }) = parse(b"state=done:msg=YeKArmI=", 30) else {
            panic!()
        };
        assert_eq!(record.msg.as_deref(), Some("ab"));
    }

    #[test]
    fn a_pane_shows_what_most_needs_the_human() {
        let mut r = Records::default();
        assert_eq!(r.summary(), None);
        r.apply(set("state=working:app=deploy"));
        r.apply(set("state=working:id=us-east"));
        r.apply(set(
            "state=blocked:kind=permission:id=eu-west:msg=QXBwcm92ZT8=",
        ));
        let s = r.summary().unwrap();
        assert_eq!(s.state, State::Blocked);
        assert_eq!(s.app.as_deref(), Some("deploy"), "inherited from the root");
        assert_eq!(s.msg.as_deref(), Some("Approve?"));
        r.apply(set("state=clear:id=eu-west"));
        assert_eq!(r.summary().unwrap().state, State::Working);
        r.apply(set("state=done:app=deploy:msg=RG9uZQ=="));
        assert_eq!(r.summary().unwrap().state, State::Done);
        r.apply(set("state=clear"));
        assert_eq!(r.summary(), None, "clear without an id: all");
    }

    #[test]
    fn clearing_takes_the_records_beneath() {
        let mut r = Records::default();
        r.apply(set("state=working:id=build"));
        r.apply(set("state=blocked:id=build/test"));
        r.apply(set("state=idle:id=builder"));
        r.apply(set("state=clear:id=build"));
        assert_eq!(
            r.summary().unwrap().state,
            State::Idle,
            "builder is not beneath build"
        );
    }

    #[test]
    fn a_prompt_ends_working_and_blocked_but_not_done() {
        let mut r = Records::default();
        r.apply(set("state=blocked:id=a"));
        r.apply(set("state=done:id=b"));
        r.apply(set("state=working"));
        r.prompt();
        assert_eq!(r.summary().unwrap().state, State::Done);
        r.reset();
        assert_eq!(r.summary(), None);
    }

    #[test]
    fn the_records_are_bounded() {
        let mut r = Records::default();
        for i in 0..200 {
            r.apply(set(&format!("state=working:id=r{i}")));
        }
        assert_eq!(r.records.len(), RECORDS_MAX);
        assert!(
            r.records.iter().all(|(id, _, _)| id != "r0"),
            "the oldest went"
        );
    }

    #[test]
    fn a_text_for_each_state() {
        let s = |state, kind| Summary {
            state,
            kind,
            app: None,
            msg: None,
        };
        assert_eq!(
            s(State::Blocked, Some(Kind::Permission)).text(),
            "waiting for permission"
        );
        assert_eq!(s(State::Done, None).text(), "");
        assert_eq!(s(State::Blocked, None).text(), "");
        assert_eq!(s(State::Done, None).who(), "a program");
    }
}
