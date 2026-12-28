//! What a program hands the terminal in an OSC (design §8.7d, W4): text
//! for the clipboard (OSC 52) and its working directory (OSC 7). Read on
//! the pane's reader by `probes::Scanner`, beside the other scanners.
//!
//! Both come from any program in a pane, so both are held to what they can
//! do harmlessly. OSC 52 may set the clipboard but never read it: the query
//! form (`?`) gets no answer, since answering would hand whatever the user
//! last copied (a password, say) to any program that asks. An empty or
//! broken payload leaves the clipboard alone rather than clearing it. OSC 7
//! only names a directory; fwterm starts a new split there if it exists on
//! this machine, and otherwise ignores it.

/// The most text OSC 52 may put on the clipboard (decoded), and so the
/// longest sequence the scanner carries between reads for it
/// (`seq::OSC52_CARRY_MAX`).
pub const CLIPBOARD_MAX: usize = 768 * 1024;
/// The longest directory OSC 7 may name, in bytes after decoding.
pub const CWD_MAX: usize = 4096;

/// The text an `OSC 52 ; Pc ; Pd` payload (`52;` already taken off) puts on
/// the clipboard, if any. `Pc` names selections (`c p q s 0-7`), which
/// Windows does not have: every one is the clipboard, as in Windows
/// Terminal. `Pd` is base64 UTF-8 text; `?` (a query) is refused.
pub fn clipboard(body: &[u8]) -> Option<String> {
    let body = std::str::from_utf8(body).ok()?;
    let (pc, pd) = body.split_once(';')?;
    if !pc.bytes().all(|b| b"cpqs01234567".contains(&b)) {
        return None;
    }
    if pd.is_empty() || pd == "?" || pd.len() > CLIPBOARD_MAX / 3 * 4 + 4 {
        return None;
    }
    let bytes = crate::status::base64(pd)?;
    let text = String::from_utf8(bytes).ok()?;
    (!text.is_empty() && text.len() <= CLIPBOARD_MAX && !text.contains('\0')).then_some(text)
}

/// The directory an `OSC 7 ; file://host/path` payload (`7;` already taken
/// off) names, if it is on this machine: `host` empty, `localhost`, or
/// `this_host` (any case). The path is percent-decoded; on Windows,
/// `/C:/Users/x` becomes `C:/Users/x`.
pub fn cwd(body: &[u8], this_host: &str) -> Option<String> {
    let body = std::str::from_utf8(body).ok()?;
    let rest = body.strip_prefix("file://")?;
    let (host, path) = match rest.find('/') {
        Some(i) => (&rest[..i], &rest[i..]),
        None => return None,
    };
    let local = host.is_empty()
        || host.eq_ignore_ascii_case("localhost")
        || (!this_host.is_empty() && host.eq_ignore_ascii_case(this_host));
    if !local {
        return None;
    }
    let path = percent_decode(path)?;
    if path.len() > CWD_MAX || path.chars().any(char::is_control) {
        return None;
    }
    // `/C:/...` (a drive, as Windows programs send it) loses the slash.
    let b = path.as_bytes();
    if b.len() >= 3 && b[0] == b'/' && b[1].is_ascii_alphabetic() && b[2] == b':' {
        return Some(path[1..].to_string());
    }
    Some(path)
}

/// `%XX` escapes to bytes, the result UTF-8; `None` if an escape is broken
/// or the bytes are not UTF-8.
fn percent_decode(s: &str) -> Option<String> {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' {
            let hex = std::str::from_utf8(b.get(i + 1..i + 3)?).ok()?;
            out.push(u8::from_str_radix(hex, 16).ok()?);
            i += 3;
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

/// This machine's name, for OSC 7's host: `COMPUTERNAME` on Windows,
/// `HOSTNAME` elsewhere (empty if unset, so only an empty host or
/// `localhost` counts).
pub fn this_host() -> String {
    let var = if cfg!(windows) {
        "COMPUTERNAME"
    } else {
        "HOSTNAME"
    };
    std::env::var(var).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn b64(s: &str) -> String {
        const T: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let mut out = String::new();
        for c in s.as_bytes().chunks(3) {
            let n = c
                .iter()
                .enumerate()
                .fold(0u32, |a, (i, &x)| a | u32::from(x) << (16 - 8 * i));
            for i in 0..=c.len() {
                out.push(T[(n >> (18 - 6 * i) & 63) as usize] as char);
            }
            out.extend(std::iter::repeat('=').take(3 - c.len()));
        }
        out
    }

    #[test]
    fn osc_52_sets_text_and_never_answers_a_query() {
        let set = |pc: &str, text: &str| clipboard(format!("{pc};{}", b64(text)).as_bytes());
        assert_eq!(set("c", "hello").as_deref(), Some("hello"));
        assert_eq!(set("", "héllo ✓\nline").as_deref(), Some("héllo ✓\nline"));
        assert_eq!(
            set("s0", "x").as_deref(),
            Some("x"),
            "any selection is the clipboard"
        );
        assert_eq!(clipboard(b"c;?"), None, "a query is refused");
        assert_eq!(clipboard(b"c;"), None, "empty leaves the clipboard alone");
        assert_eq!(clipboard(b"c;!!!"), None, "not base64");
        assert_eq!(clipboard(b"z;aGk="), None, "not a selection name");
        assert_eq!(clipboard(b"aGk="), None, "no Pc");
        assert_eq!(
            clipboard(format!("c;{}", b64("\u{0}x")).as_bytes()),
            None,
            "a NUL"
        );
        let big = "x".repeat(CLIPBOARD_MAX + 1);
        assert_eq!(
            clipboard(format!("c;{}", b64(&big)).as_bytes()),
            None,
            "too long"
        );
        let most = "x".repeat(CLIPBOARD_MAX);
        assert_eq!(
            clipboard(format!("c;{}", b64(&most)).as_bytes()).map(|t| t.len()),
            Some(CLIPBOARD_MAX)
        );
    }

    #[test]
    fn osc_7_names_a_local_directory() {
        assert_eq!(
            cwd(b"file:///home/u/src", "PC").as_deref(),
            Some("/home/u/src")
        );
        assert_eq!(cwd(b"file://localhost/tmp", "PC").as_deref(), Some("/tmp"));
        assert_eq!(
            cwd(b"file://pc/C:/Users/u/My%20Docs", "PC").as_deref(),
            Some("C:/Users/u/My Docs")
        );
        assert_eq!(
            cwd(b"file://other/home/u", "PC"),
            None,
            "another machine (ssh)"
        );
        assert_eq!(cwd(b"file://other/home/u", ""), None);
        assert_eq!(cwd(b"http://x/y", "PC"), None);
        assert_eq!(cwd(b"file://", "PC"), None);
        assert_eq!(cwd(b"file:///a%2", "PC"), None, "a broken escape");
        assert_eq!(cwd(b"file:///a%0Ab", "PC"), None, "a control character");
        assert_eq!(cwd(b"file:///caf%C3%A9", "PC").as_deref(), Some("/café"));
    }
}
