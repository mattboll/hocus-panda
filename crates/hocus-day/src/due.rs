//! Tasks' due dates (#1015, spec §3.3): how one is said on a line,
//! relative to today, and the closed vocabulary typed at a title's end
//! ("… demain", "… vendredi 14h", "… tomorrow"), French and English.
//!
//! A date without a time is the end of that day in the system's zone.
//! Pure: the clock is given.

use std::ops::Range;

use jiff::{
    Timestamp, Zoned,
    civil::{Date, Time, Weekday},
    tz::TimeZone,
};

/// The end of `date` in `zone`: its last second.
pub fn end_of_day(date: Date, zone: &TimeZone) -> Timestamp {
    date.at(23, 59, 59, 0)
        .to_zoned(zone.clone())
        .map_or(Timestamp::UNIX_EPOCH, |z| z.timestamp())
}

/// `date` at `time`, or its end without one.
fn at(date: Date, time: Option<Time>, zone: &TimeZone) -> Timestamp {
    match time {
        Some(time) => date
            .to_datetime(time)
            .to_zoned(zone.clone())
            .map_or(Timestamp::UNIX_EPOCH, |z| z.timestamp()),
        None => end_of_day(date, zone),
    }
}

/// How a due date is said on a line, terse: the words are the
/// catalogue's.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Said {
    Today,
    Tomorrow,
    /// Within the coming week: its weekday ("ven.").
    Weekday(Weekday),
    /// Further: its day and month ("12 janv.").
    Date {
        day: i8,
        month: i8,
    },
    /// Late by one day.
    Yesterday,
    /// Late by this many days, 2 or more.
    Late(i32),
}

impl Said {
    /// Past its day: amber.
    pub fn late(self) -> bool {
        matches!(self, Self::Yesterday | Self::Late(_))
    }

    /// What the bar's group shows (spec §3.3): late, today or tomorrow;
    /// its lines keep their room for titles otherwise.
    pub fn in_bar(self) -> bool {
        matches!(
            self,
            Self::Today | Self::Tomorrow | Self::Yesterday | Self::Late(_)
        )
    }
}

/// `due` said against `now`, by days in `now`'s zone.
pub fn said(due: Timestamp, now: &Zoned) -> Said {
    let zone = now.time_zone();
    let day = due.to_zoned(zone.clone()).date();
    let today = now.date();
    // In days: a date's span is never larger.
    let days = today.until(day).map_or(0, |span| span.get_days());
    match days {
        0 => Said::Today,
        1 => Said::Tomorrow,
        -1 => Said::Yesterday,
        d if d < -1 => Said::Late(-d),
        2..=6 => Said::Weekday(day.weekday()),
        _ => Said::Date {
            day: day.day(),
            month: day.month(),
        },
    }
}

/// A due date recognised at a title's end: where its words are (bytes of
/// the text, to tint them where they are) and the date they say.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Typed {
    pub words: Range<usize>,
    pub due: Timestamp,
}

impl Typed {
    /// The title without its words.
    pub fn title<'a>(&self, text: &'a str) -> &'a str {
        text.get(..self.words.start).unwrap_or(text).trim_end()
    }
}

const WEEKDAYS: [(&str, Weekday); 14] = [
    ("lundi", Weekday::Monday),
    ("mardi", Weekday::Tuesday),
    ("mercredi", Weekday::Wednesday),
    ("jeudi", Weekday::Thursday),
    ("vendredi", Weekday::Friday),
    ("samedi", Weekday::Saturday),
    ("dimanche", Weekday::Sunday),
    ("monday", Weekday::Monday),
    ("tuesday", Weekday::Tuesday),
    ("wednesday", Weekday::Wednesday),
    ("thursday", Weekday::Thursday),
    ("friday", Weekday::Friday),
    ("saturday", Weekday::Saturday),
    ("sunday", Weekday::Sunday),
];

/// The due date `text` ends with, if its last words are one: a day
/// ("aujourd'hui", "demain", a weekday, "le 22", "le 22/01"; "today",
/// "tomorrow", "on 22", "on 22/01"), then perhaps a time ("14h", "14h30",
/// "14:30", "2pm"). Nothing else is taken: a title may say "demain" in
/// its middle. A title is left: words alone are no task.
pub fn typed(text: &str, now: &Zoned) -> Option<Typed> {
    let words = words(text);
    let n = words.len();
    // The time, if the last word is one.
    let (time, day_end) = match words.last().and_then(|(_, w)| time(w)) {
        Some(t) => (Some(t), n.saturating_sub(1)),
        None => (None, n),
    };
    let (date, start) = day(words.get(..day_end)?, now)?;
    let from = words.get(start)?.0.start;
    // Something must be left as the title.
    if text.get(..from)?.trim_end().is_empty() {
        return None;
    }
    let end = words.last()?.0.end;
    Some(Typed {
        words: from..end,
        due: at(date, time, now.time_zone()),
    })
}

/// The words of `text`, with where each is.
fn words(text: &str) -> Vec<(Range<usize>, String)> {
    let mut out = Vec::new();
    let mut start = None;
    for (i, c) in text.char_indices() {
        match (c.is_whitespace(), start) {
            (true, Some(s)) => {
                out.push((s..i, text[s..i].to_lowercase()));
                start = None;
            }
            (false, None) => start = Some(i),
            _ => {}
        }
    }
    if let Some(s) = start {
        out.push((s..text.len(), text[s..].to_lowercase()));
    }
    out
}

/// The day the last of `words` say, and where they start.
fn day(words: &[(Range<usize>, String)], now: &Zoned) -> Option<(Date, usize)> {
    let today = now.date();
    let n = words.len();
    let last = words.last()?.1.as_str();
    let last = last.replace('’', "'");
    match last.as_str() {
        "aujourd'hui" | "today" => return Some((today, n - 1)),
        "demain" | "tomorrow" => return Some((today.tomorrow().ok()?, n - 1)),
        _ => {}
    }
    if let Some((_, weekday)) = WEEKDAYS.iter().find(|(name, _)| *name == last) {
        // The next one, a week ahead when it is today's.
        let mut day = today.tomorrow().ok()?;
        while day.weekday() != *weekday {
            day = day.tomorrow().ok()?;
        }
        return Some((day, n - 1));
    }
    // "le 22", "le 22/01", "on 22", "on 22/01".
    let before = n.checked_sub(2).and_then(|i| words.get(i));
    if before.is_some_and(|(_, w)| matches!(w.as_str(), "le" | "on")) {
        let (d, m) = match last.split_once('/') {
            Some((d, m)) => (d.parse::<i8>().ok()?, Some(m.parse::<i8>().ok()?)),
            None => (last.parse::<i8>().ok()?, None),
        };
        let date = match m {
            Some(m) => {
                let this = Date::new(today.year(), m, d).ok()?;
                if this < today {
                    Date::new(today.year() + 1, m, d).ok()?
                } else {
                    this
                }
            }
            None => {
                let this = Date::new(today.year(), today.month(), d).ok();
                match this.filter(|t| *t >= today) {
                    Some(t) => t,
                    None => {
                        let next = today
                            .first_of_month()
                            .checked_add(jiff::Span::new().months(1))
                            .ok()?;
                        Date::new(next.year(), next.month(), d).ok()?
                    }
                }
            }
        };
        return Some((date, n - 2));
    }
    None
}

/// A time of day: "14h", "14h30", "14:30", "2pm", "2h".
fn time(word: &str) -> Option<Time> {
    let (h, m) = if let Some(h) = word.strip_suffix("pm") {
        (
            h.parse::<i8>().ok().filter(|h| (1..=12).contains(h))? % 12 + 12,
            0,
        )
    } else if let Some(h) = word.strip_suffix("am") {
        (
            h.parse::<i8>().ok().filter(|h| (1..=12).contains(h))? % 12,
            0,
        )
    } else if let Some((h, m)) = word.split_once(['h', ':']) {
        let m = if m.is_empty() { 0 } else { m.parse().ok()? };
        (h.parse().ok()?, m)
    } else {
        return None;
    };
    Time::new(h, m, 0, 0).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Wednesday 4 November 2026, 14:00, Paris.
    fn now() -> Zoned {
        jiff::civil::date(2026, 11, 4)
            .at(14, 0, 0, 0)
            .to_zoned(TimeZone::get("Europe/Paris").expect("Paris"))
            .expect("a time")
    }

    fn due(text: &str) -> Option<(String, String)> {
        let now = now();
        typed(text, &now).map(|t| {
            (
                t.title(text).to_owned(),
                t.due
                    .to_zoned(now.time_zone().clone())
                    .datetime()
                    .to_string(),
            )
        })
    }

    #[test]
    fn the_days_typed_at_a_titles_end() {
        let pair = |a: &str, b: &str| Some((a.to_owned(), b.to_owned()));
        assert_eq!(
            due("Appeler Sam demain"),
            pair("Appeler Sam", "2026-11-05T23:59:59")
        );
        assert_eq!(
            due("Appeler Sam aujourd’hui"),
            pair("Appeler Sam", "2026-11-04T23:59:59")
        );
        assert_eq!(
            due("Relire vendredi 14h"),
            pair("Relire", "2026-11-06T14:00:00")
        );
        // Today's weekday: a week ahead.
        assert_eq!(
            due("Relire mercredi"),
            pair("Relire", "2026-11-11T23:59:59")
        );
        assert_eq!(due("Rendre le 22"), pair("Rendre", "2026-11-22T23:59:59"));
        // Past this month's: the next month's.
        assert_eq!(due("Rendre le 2"), pair("Rendre", "2026-12-02T23:59:59"));
        assert_eq!(
            due("Rendre le 22/01 9h30"),
            pair("Rendre", "2027-01-22T09:30:00")
        );
        assert_eq!(
            due("Call Sam tomorrow 2pm"),
            pair("Call Sam", "2026-11-05T14:00:00")
        );
        assert_eq!(due("Ship on 30/11"), pair("Ship", "2026-11-30T23:59:59"));
        // Not at the end, alone, or not a day.
        assert_eq!(due("demain matin relire"), None);
        assert_eq!(due("demain"), None);
        assert_eq!(due("Relire le 32"), None);
        assert_eq!(due("Relire 14h"), None);
        // Where the words are, to tint them.
        let text = "Appeler Sam demain 14h";
        let t = typed(text, &now()).expect("a day");
        assert_eq!(&text[t.words.clone()], "demain 14h");
    }

    #[test]
    fn a_due_date_said_against_today() {
        let now = now();
        let zone = now.time_zone().clone();
        let on = |y, m, d| end_of_day(jiff::civil::date(y, m, d), &zone);
        assert_eq!(said(on(2026, 11, 4), &now), Said::Today);
        assert_eq!(said(on(2026, 11, 5), &now), Said::Tomorrow);
        assert_eq!(said(on(2026, 11, 3), &now), Said::Yesterday);
        assert_eq!(said(on(2026, 11, 1), &now), Said::Late(3));
        assert_eq!(said(on(2026, 11, 6), &now), Said::Weekday(Weekday::Friday));
        assert_eq!(
            said(on(2027, 1, 12), &now),
            Said::Date { day: 12, month: 1 }
        );
        assert!(Said::Yesterday.late() && Said::Late(3).in_bar());
        assert!(!Said::Weekday(Weekday::Friday).in_bar());
    }
}
