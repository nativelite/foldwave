//! Links in a pane's text (design §8.7d, W4): a plain `http://` or
//! `https://` URL under the pointer, opened with Ctrl+click. Only those two
//! schemes are ever opened, so a click can start a browser and nothing
//! else: no `file:`, no program, no other handler a scheme might name.
//!
//! A URL longer than its row wraps onto the next one, and the rows do not
//! say whether a line wrapped or was broken by the program. So a URL that
//! touches a row's last column continues at the start of the next row, and
//! one that starts at the first column may continue from the end of the
//! row before, as other terminals do.

/// The longest URL opened; longer is not a link.
pub const MAX_URL: usize = 2048;
/// Rows a URL may span, the clicked one included.
pub const MAX_ROWS: usize = 8;

const SCHEMES: [&str; 2] = ["https://", "http://"];

/// A character a URL may hold: printable, not a space, and none of the
/// characters RFC 3986 leaves out that text puts around links.
fn url_char(c: char) -> bool {
    !c.is_whitespace() && !c.is_control() && !"<>\"`{}|\\^".contains(c)
}

/// The URL that covers column `col` of `rows[at]`, if any. `rows` are the
/// clicked row with up to [`MAX_ROWS`] - 1 rows on either side, each as
/// wide as the pane (trailing blanks kept).
pub fn url_at(rows: &[Vec<char>], at: usize, col: usize) -> Option<String> {
    let row = rows.get(at)?;
    if !url_char(*row.get(col)?) {
        return None;
    }
    // The run of URL characters around the click, in this row.
    let mut first = col;
    while first > 0 && url_char(row[first - 1]) {
        first -= 1;
    }
    let mut last = col;
    while last + 1 < row.len() && url_char(row[last + 1]) {
        last += 1;
    }
    let mut text: Vec<char> = row[first..=last].to_vec();
    let mut click = col - first;
    // On into the rows below while the run reaches the right edge.
    let (mut reach, mut r, mut spanned) = (last + 1 == row.len(), at, 1);
    while reach && spanned < MAX_ROWS {
        r += 1;
        let Some(next) = rows.get(r) else { break };
        let run = next.iter().take_while(|&&c| url_char(c)).count();
        if run == 0 {
            break;
        }
        text.extend_from_slice(&next[..run]);
        reach = run == next.len();
        spanned += 1;
    }
    // Back into the rows above while the run starts at the left edge and
    // the row above ends in URL characters.
    let (mut reach, mut r) = (first == 0, at);
    while reach && r > 0 && spanned < MAX_ROWS {
        r -= 1;
        let prev = &rows[r];
        if !prev.last().is_some_and(|&c| url_char(c)) {
            break;
        }
        let run = prev.iter().rev().take_while(|&&c| url_char(c)).count();
        let mut joined = prev[prev.len() - run..].to_vec();
        joined.extend_from_slice(&text);
        text = joined;
        click += run;
        reach = run == prev.len();
        spanned += 1;
    }
    // The last scheme that starts at or before the click.
    let s: String = text.iter().collect();
    let start = SCHEMES
        .iter()
        .filter_map(|scheme| {
            s.char_indices()
                .filter(|&(i, _)| s[i..].starts_with(scheme))
                .map(|(i, _)| s[..i].chars().count())
                .filter(|&ci| ci <= click)
                .last()
        })
        .max()?;
    let mut url: Vec<char> = text[start..].to_vec();
    trim_end(&mut url);
    let scheme_len = SCHEMES
        .iter()
        .find(|sc| url.iter().collect::<String>().starts_with(*sc))?
        .len();
    if url.len() <= scheme_len || url.len() > MAX_URL || click >= start + url.len() {
        return None;
    }
    Some(url.into_iter().collect())
}

/// Takes off what text puts after a link: sentence punctuation, and a
/// closing bracket or quote with no opening one inside the URL.
fn trim_end(url: &mut Vec<char>) {
    loop {
        let Some(&c) = url.last() else { return };
        let unmatched = |open: char| {
            let opens = url.iter().filter(|&&x| x == open).count();
            let closes = url.iter().filter(|&&x| x == c).count();
            closes > opens
        };
        let drop = match c {
            '.' | ',' | ';' | ':' | '!' | '?' | '\'' => true,
            ')' => unmatched('('),
            ']' => unmatched('['),
            _ => false,
        };
        if !drop {
            return;
        }
        url.pop();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(s: &str, width: usize) -> Vec<char> {
        let mut v: Vec<char> = s.chars().collect();
        v.resize(width, ' ');
        v
    }

    fn one(s: &str, col: usize) -> Option<String> {
        url_at(&[row(s, 60)], 0, col)
    }

    #[test]
    fn a_url_under_the_click_and_nothing_beside_it() {
        let s = "see https://example.com/a?b=1#c for more";
        assert_eq!(one(s, 4).as_deref(), Some("https://example.com/a?b=1#c"));
        assert_eq!(one(s, 30).as_deref(), Some("https://example.com/a?b=1#c"));
        assert_eq!(one(s, 2), None, "the word before");
        assert_eq!(one(s, 3), None, "the space");
        assert_eq!(one(s, 33), None, "the word after");
        assert_eq!(
            one("http://localhost:8080/", 0).as_deref(),
            Some("http://localhost:8080/")
        );
    }

    #[test]
    fn only_http_and_https_are_links() {
        assert_eq!(one("file:///C:/Windows/system32/calc.exe", 5), None);
        assert_eq!(one("javascript:alert(1)", 3), None);
        assert_eq!(one("ms-settings:privacy", 3), None);
        assert_eq!(one("https://", 2), None, "a scheme alone");
        assert_eq!(
            one("xhttps://a.b", 0),
            None,
            "the click is before the scheme"
        );
        assert_eq!(one("xhttps://a.b", 3).as_deref(), Some("https://a.b"));
    }

    #[test]
    fn punctuation_and_brackets_around_a_url_stay_out() {
        assert_eq!(
            one("(see https://a.b/c).", 8).as_deref(),
            Some("https://a.b/c")
        );
        assert_eq!(
            one("https://en.wikipedia.org/wiki/Fold_(geology), next", 3).as_deref(),
            Some("https://en.wikipedia.org/wiki/Fold_(geology)")
        );
        assert_eq!(one("<https://a.b/x>", 3).as_deref(), Some("https://a.b/x"));
        assert_eq!(
            one("\"https://a.b/x\"", 3).as_deref(),
            Some("https://a.b/x")
        );
        assert_eq!(
            one("[link](https://a.b/x)", 10).as_deref(),
            Some("https://a.b/x")
        );
        assert_eq!(one("https://a.b/x'", 3).as_deref(), Some("https://a.b/x"));
    }

    #[test]
    fn a_url_wrapped_across_rows_is_whole_from_any_of_them() {
        // 10 columns: "https://ex" / "ample.com/" / "path done".
        let rows = [
            row("https://ex", 10),
            row("ample.com/", 10),
            row("path done", 10),
        ];
        let want = Some("https://example.com/path".to_string());
        assert_eq!(url_at(&rows, 0, 3), want);
        assert_eq!(url_at(&rows, 1, 5), want);
        assert_eq!(url_at(&rows, 2, 1), want);
        assert_eq!(url_at(&rows, 2, 6), None, "the word after it");
        // A row that does not reach the edge does not continue.
        let rows = [row("https://a.b", 12), row("next", 12)];
        assert_eq!(url_at(&rows, 0, 2).as_deref(), Some("https://a.b"));
        assert_eq!(url_at(&rows, 1, 1), None);
    }

    #[test]
    fn limits_hold() {
        let long = format!("https://a.b/{}", "x".repeat(MAX_URL));
        assert_eq!(url_at(&[long.chars().collect()], 0, 3), None, "too long");
        assert_eq!(url_at(&[], 0, 0), None);
        assert_eq!(one("https://a.b", 59), None, "a blank past the end");
        assert_eq!(url_at(&[row("x", 4)], 0, 9), None, "past the row");
    }
}
