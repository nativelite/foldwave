//! Blocked minutes (design §8.7e, T5): how long agents waited on the human
//! today, from their own status (OSC 7501). An agent waits from when it
//! stops working (to ask permission or a question, or because it finished
//! or failed) until it works again or its status ends, the same clock as
//! going cold (`cold.rs`). Overlapping waits add up: three agents waiting
//! ten minutes each are thirty minutes of stalled work.
//!
//! The day's total lives in a small file beside the settings
//! (`waited.txt`: `YYYY-MM-DD seconds`). Each window adds what it counted
//! since it last wrote, rather than writing its own total, so several
//! fwterm windows add up instead of overwriting one another. A new day
//! starts the count again.

/// A date: year, month, day.
pub type Day = (u16, u8, u8);

/// Today's count in one window.
#[derive(Debug, Clone, PartialEq)]
pub struct Tally {
    day: Day,
    /// What the file held for `day` when last read or written.
    saved: f64,
    /// Seconds counted here and not yet added to the file.
    unsaved: f64,
}

impl Tally {
    /// A count for `day`, starting from what the file says (`text`, if
    /// any).
    pub fn new(day: Day, text: Option<&str>) -> Tally {
        Tally {
            day,
            saved: text.and_then(|t| read(t, day)).unwrap_or(0.0),
            unsaved: 0.0,
        }
    }

    /// `seconds` passed on `day` with `waiting` agents waiting. A new day
    /// starts again from nothing (what the old one had unsaved is lost to
    /// it: a few seconds at most, as `sync` runs every minute).
    pub fn tick(&mut self, day: Day, seconds: f64, waiting: usize) {
        if day != self.day {
            *self = Tally {
                day,
                saved: 0.0,
                unsaved: 0.0,
            };
        }
        self.unsaved += seconds.max(0.0) * waiting as f64;
    }

    /// Today's total in whole minutes, every window's included as of the
    /// last sync.
    pub fn minutes(&self) -> u64 {
        ((self.saved + self.unsaved) / 60.0) as u64
    }

    /// Adds what was counted here to the file's `text` (its current
    /// contents, if any) and returns what to write back.
    pub fn sync(&mut self, text: Option<&str>) -> String {
        let on_file = text.and_then(|t| read(t, self.day)).unwrap_or(0.0);
        self.saved = on_file + self.unsaved;
        self.unsaved = 0.0;
        let (y, m, d) = self.day;
        format!("{y:04}-{m:02}-{d:02} {}\n", self.saved.round() as u64)
    }
}

/// The seconds `text` records for `day`; `None` for another day or a file
/// it cannot read.
fn read(text: &str, day: Day) -> Option<f64> {
    let (date, secs) = text.trim().split_once(' ')?;
    let mut parts = date.split('-').map(str::parse::<u16>);
    let file_day = (
        parts.next()?.ok()?,
        u8::try_from(parts.next()?.ok()?).ok()?,
        u8::try_from(parts.next()?.ok()?).ok()?,
    );
    (file_day == day).then(|| secs.trim().parse::<u64>().ok().map(|s| s as f64))?
}

/// Minutes as the strip shows them: `42m`, `1h 05m`.
pub fn show(minutes: u64) -> String {
    match minutes {
        m if m < 60 => format!("{m}m"),
        m => format!("{}h {:02}m", m / 60, m % 60),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DAY: Day = (2026, 12, 27);

    #[test]
    fn overlapping_waits_add_up_and_a_new_day_starts_again() {
        let mut t = Tally::new(DAY, None);
        t.tick(DAY, 600.0, 3);
        assert_eq!(t.minutes(), 30, "three agents, ten minutes each");
        t.tick(DAY, 60.0, 0);
        assert_eq!(t.minutes(), 30, "nobody waiting adds nothing");
        t.tick((2026, 12, 28), 120.0, 1);
        assert_eq!(t.minutes(), 2, "midnight starts the count again");
        assert_eq!(show(42), "42m");
        assert_eq!(show(65), "1h 05m");
    }

    #[test]
    fn windows_add_to_the_file_instead_of_overwriting_it() {
        // One window counted 10 minutes and wrote; a second started then.
        let mut a = Tally::new(DAY, None);
        a.tick(DAY, 600.0, 1);
        let file = a.sync(None);
        assert_eq!(file, "2026-12-27 600\n");
        let mut b = Tally::new(DAY, Some(&file));
        assert_eq!(b.minutes(), 10, "starts from the file");
        // Both count 5 more minutes; each adds only its own.
        a.tick(DAY, 300.0, 1);
        b.tick(DAY, 300.0, 1);
        let file = a.sync(Some(&file));
        let file = b.sync(Some(&file));
        assert_eq!(file, "2026-12-27 1200\n");
        assert_eq!(b.minutes(), 20);
        // Yesterday's file, or one it cannot read, counts as nothing.
        assert_eq!(Tally::new(DAY, Some("2026-12-26 999\n")).minutes(), 0);
        assert_eq!(Tally::new(DAY, Some("garbage")).minutes(), 0);
        let mut c = Tally::new(DAY, None);
        assert_eq!(c.sync(Some("2026-12-26 999\n")), "2026-12-27 0\n");
    }
}
