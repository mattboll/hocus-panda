//! A task's menu in the tasks' popover (#1015, spec §3.1): a right click
//! on a line, or `Menu` / `Shift+F10` on its box, opens it under the
//! line's first row, over the list. "Renommer" (`F2`), "Échéance ▸",
//! "Projet ▸", "Monter en haut", —, "Supprimer" (`Suppr`), each listed
//! only when the source can do it; "Échéance ▸" opens its own beside it:
//! today, tomorrow, the next working day when it is not tomorrow, and
//! "Retirer" when the task has one; "Projet ▸" the open projects, then
//! the others, each with its monogram, —, "Aucun" (spec §3.8).
//!
//! The look is the window's menu's (its 30 px rows, 13 px words, keys in
//! Martian Mono), on a panel of its own since it lies over the popover.

use hocus_a11y::Role;
use hocus_day::model::Caps;
use hocus_words::shell::tasks as txt;
use iced::{
    Background, Border, Color, Length, Padding, Point, Shadow, Size, Vector,
    alignment::Vertical,
    widget::{button, column, container, pin, row, space},
};
use jiff::{Zoned, civil::Weekday};

use super::{El, MONO, Msg, Target};
use crate::{
    levels::draw::{FAINT, MANROPE, TEXT},
    tasks::{Key, Words},
    theme::Ink,
    ui::{
        control,
        style::{self, said},
    },
    windows::draw::CLOSE_INK,
};

/// 208 px wide; 5 px in; 30 px rows; a rule in 9 px.
pub const WIDTH: f32 = 208.0;
const PAD: f32 = 5.0;
const ROW: f32 = 30.0;
const RULE: f32 = 9.0;
const RADIUS: f32 = 11.0;
const ROW_RADIUS: f32 = 7.0;
const TEXT_SIZE: f32 = 13.0;
const KEY_SIZE: f32 = 10.5;
/// The due dates' menu overlaps its parent by this much.
const OVERLAP: f32 = 16.0;
const PANEL: Ink = Ink::Dark(Color::from_rgba8(22, 27, 40, 0.97));
const EDGE: Ink = Ink::Dark(Color::from_rgba8(255, 255, 255, 0.10));
const LIT: Ink = Ink::Dark(Color::from_rgba8(255, 255, 255, 0.08));
/// A project's monogram before its name.
const MONO_GAP: f32 = 8.0;

/// What the menu offers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Entry {
    Rename,
    Due,
    Project,
    Top,
    /// The card in Planka's own page (Planka only).
    Planka,
    Delete,
}

/// What "Échéance ▸" offers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Due {
    Today,
    Tomorrow,
    /// The next working day, when it is not tomorrow (a Friday's Monday).
    Next(Weekday),
    Remove,
}

impl Due {
    /// The end of its day in the system's zone (spec §3.3), or none.
    pub fn when(self, now: &Zoned) -> Option<jiff::Timestamp> {
        let today = now.date();
        let date = match self {
            Self::Today => today,
            Self::Tomorrow => today.tomorrow().ok()?,
            Self::Next(day) => today.nth_weekday(1, day).ok()?,
            Self::Remove => return None,
        };
        Some(hocus_day::due::end_of_day(date, now.time_zone()))
    }
}

/// What a submenu offers: "Échéance ▸"'s dates, "Projet ▸"'s projects
/// (`None`: "Aucun").
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Pick {
    Due(Due),
    Project(Option<String>),
}

/// A submenu open beside its entry.
#[derive(Debug, Clone, PartialEq)]
pub struct Sub {
    pub of: Entry,
    pub picks: Vec<Pick>,
    /// The keyboard's ring, by its place in `picks`.
    pub ring: Option<usize>,
}

/// The menu open on a line.
#[derive(Debug, Clone, PartialEq)]
pub struct Menu {
    pub key: Key,
    /// Its top left in the popover.
    pub at: Point,
    pub entries: Vec<Entry>,
    /// The keyboard's ring, by its place in `entries`.
    pub ring: Option<usize>,
    /// "Échéance ▸"'s or "Projet ▸"'s, open.
    pub sub: Option<Sub>,
}

/// What a source that can do `caps` offers (spec §3.1); a Planka board
/// its card's page too, even read only.
pub fn entries(caps: Caps, planka: bool) -> Vec<Entry> {
    [
        (caps.rename, Entry::Rename),
        (caps.due, Entry::Due),
        (caps.project, Entry::Project),
        (caps.order, Entry::Top),
        (planka, Entry::Planka),
        (caps.delete, Entry::Delete),
    ]
    .into_iter()
    .filter_map(|(can, entry)| can.then_some(entry))
    .collect()
}

/// What "Échéance ▸" offers on `now`'s day, for a task due or not.
pub fn dues(now: &Zoned, has_due: bool) -> Vec<Due> {
    let mut dues = vec![Due::Today, Due::Tomorrow];
    let next = match now.weekday() {
        Weekday::Friday | Weekday::Saturday => Some(Weekday::Monday),
        _ => None,
    };
    dues.extend(next.map(Due::Next));
    if has_due {
        dues.push(Due::Remove);
    }
    dues
}

/// What "Projet ▸" offers: `projects` (the open first), then "Aucun".
pub fn projects(projects: Vec<String>) -> Vec<Pick> {
    projects
        .into_iter()
        .map(|p| Pick::Project(Some(p)))
        .chain([Pick::Project(None)])
        .collect()
}

/// A menu's height for `rows` rows, a rule before "Supprimer" if others
/// are above it.
fn height(rows: usize, rule: bool) -> f32 {
    2.0 * PAD + rows as f32 * ROW + if rule { RULE } else { 0.0 }
}

/// A submenu's rule: before "Aucun", when projects are above it.
fn sub_ruled(picks: &[Pick]) -> bool {
    picks.len() > 1 && picks.last() == Some(&Pick::Project(None))
}

/// The rule's place: before "Ouvrir dans Planka" and "Supprimer", when
/// others are above them.
fn rule_at(entries: &[Entry]) -> Option<usize> {
    entries
        .iter()
        .position(|e| matches!(e, Entry::Planka | Entry::Delete))
        .filter(|at| *at > 0)
}

fn ruled(entries: &[Entry]) -> bool {
    rule_at(entries).is_some()
}

impl Menu {
    pub fn size(&self) -> Size {
        Size::new(WIDTH, height(self.entries.len(), ruled(&self.entries)))
    }

    /// Its submenu's top left, beside its entry's row, kept inside
    /// `width`.
    pub fn sub_at(&self, sub: &Sub, width: f32) -> Point {
        let row = self.entries.iter().position(|e| *e == sub.of).unwrap_or(0);
        let x = (self.at.x + WIDTH - OVERLAP).min(width - WIDTH - PAD);
        Point::new(x, self.at.y + row as f32 * ROW)
    }

    /// The lowest it reaches, its submenu's counted.
    pub fn bottom(&self, width: f32) -> f32 {
        let own = self.at.y + self.size().height;
        match &self.sub {
            Some(sub) => {
                own.max(self.sub_at(sub, width).y + height(sub.picks.len(), sub_ruled(&sub.picks)))
            }
            None => own,
        }
    }
}

/// An entry's words and its key.
fn named(words: Words, entry: Entry) -> (&'static str, &'static str) {
    let lang = words.lang;
    match entry {
        Entry::Rename => (txt::MENU_RENAME.get(lang), "F2"),
        Entry::Due => (txt::MENU_DUE.get(lang), "›"),
        Entry::Project => (txt::MENU_PROJECT.get(lang), "›"),
        Entry::Top => (txt::MENU_TO_TOP.get(lang), ""),
        Entry::Planka => (txt::MENU_OPEN_IN_PLANKA.get(lang), ""),
        Entry::Delete => (txt::MENU_DELETE.get(lang), "Suppr"),
    }
}

fn pick_named(words: Words, pick: &Pick) -> String {
    match pick {
        Pick::Due(due) => due_named(words, *due),
        Pick::Project(Some(name)) => name.clone(),
        Pick::Project(None) => txt::PROJECT_NONE.get(words.lang).to_owned(),
    }
}

fn due_named(words: Words, due: Due) -> String {
    let lang = words.lang;
    match due {
        Due::Today => txt::DUE_SET_TODAY.get(lang).to_owned(),
        Due::Tomorrow => txt::DUE_SET_TOMORROW.get(lang).to_owned(),
        Due::Next(day) => {
            let name = hocus_words::date::WEEKDAYS
                .get(lang)
                .get(usize::try_from(day.to_monday_zero_offset()).unwrap_or(0))
                .copied()
                .unwrap_or_default();
            let mut chars = name.chars();
            chars.next().map_or_else(String::new, |c| {
                c.to_uppercase().chain(chars).collect::<String>()
            })
        }
        Due::Remove => txt::DUE_REMOVE.get(lang).to_owned(),
    }
}

/// A row: its words, its key at its right; lit under the pointer or the
/// ring.
fn entry_row<'a>(
    name: String,
    key: &'static str,
    ink: Color,
    ringed: bool,
    id: String,
    message: Msg,
    mono: Option<El<'a>>,
) -> El<'a> {
    let mut words = row![].spacing(MONO_GAP);
    if let Some(mono) = mono {
        words = words.push(mono);
    }
    let words = words
        .push(said(name.clone(), TEXT_SIZE, MANROPE, ink))
        .push(space::horizontal())
        .push(said(key, KEY_SIZE, MONO, FAINT.get()))
        .align_y(Vertical::Center)
        .height(ROW)
        .padding(Padding::from([0.0, 10.0]));
    let pressed = button(words)
        .padding(0)
        .width(Length::Fill)
        .style(move |_, status| {
            if ringed || style::lit(status) {
                style::hovered(LIT.get(), ROW_RADIUS)
            } else {
                style::clear()
            }
        })
        .on_press(message.clone());
    control(pressed, id, Role::Button, name)
        .activate(message)
        .into()
}

fn panel<'a>(rows: El<'a>) -> El<'a> {
    container(rows)
        .padding(PAD)
        .width(WIDTH)
        .style(|_| container::Style {
            background: Some(Background::Color(PANEL.get())),
            border: Border {
                color: EDGE.get(),
                width: 1.0,
                radius: RADIUS.into(),
            },
            shadow: Shadow {
                color: Color::from_rgba8(0, 0, 0, 0.5),
                offset: Vector::new(0.0, 14.0),
                blur_radius: 40.0,
            },
            ..container::Style::default()
        })
        .into()
}

fn rule<'a>() -> El<'a> {
    container(
        container(space())
            .width(Length::Fill)
            .height(1)
            .style(|_| container::Style {
                background: Some(Background::Color(LIT.get())),
                ..container::Style::default()
            }),
    )
    .padding(Padding::from([4.0, 6.0]))
    .into()
}

/// The menu, and its submenu when open, pinned over a popover `width`
/// across; a project's monogram drawn by `mono`.
pub fn view<'a>(menu: &Menu, words: Words, width: f32, mono: impl Fn(&str) -> El<'a>) -> El<'a> {
    let mut rows = column![];
    for (i, entry) in menu.entries.iter().enumerate() {
        if rule_at(&menu.entries) == Some(i) {
            rows = rows.push(rule());
        }
        let (name, key) = named(words, *entry);
        let ink = if *entry == Entry::Delete {
            CLOSE_INK.get()
        } else {
            TEXT.get()
        };
        let ringed = menu.ring == Some(i)
            || (menu.sub.as_ref().is_some_and(|s| s.of == *entry) && menu.ring.is_none());
        rows = rows.push(entry_row(
            name.to_owned(),
            key,
            ink,
            ringed,
            Target::Entry(*entry).id(),
            Msg::Entry(*entry),
            None,
        ));
    }
    let mut layers = iced::widget::Stack::new()
        .width(Length::Fill)
        .height(Length::Fill)
        .push(pin(panel(rows.into())).x(menu.at.x).y(menu.at.y));
    if let Some(sub) = &menu.sub {
        let mut rows = column![];
        for (i, pick) in sub.picks.iter().enumerate() {
            if *pick == Pick::Project(None) && sub_ruled(&sub.picks) {
                rows = rows.push(rule());
            }
            let (target, message, chip) = match pick {
                Pick::Due(due) => (Target::Due(*due), Msg::Due(*due), None),
                Pick::Project(name) => (
                    Target::Project(i),
                    Msg::Project(name.clone()),
                    name.as_deref().map(&mono),
                ),
            };
            rows = rows.push(entry_row(
                pick_named(words, pick),
                "",
                TEXT.get(),
                sub.ring == Some(i),
                target.id(),
                message,
                chip,
            ));
        }
        let at = menu.sub_at(sub, width);
        layers = layers.push(pin(panel(rows.into())).x(at.x).y(at.y));
    }
    layers.into()
}

/// What the menu shows, for the log.
pub fn said_of(menu: &Menu, words: Words) -> String {
    let mut said: Vec<String> = menu
        .entries
        .iter()
        .map(|e| named(words, *e).0.to_owned())
        .collect();
    if let Some(sub) = &menu.sub {
        let picks: Vec<String> = sub.picks.iter().map(|p| pick_named(words, p)).collect();
        said.push(format!("[{}]", picks.join(", ")));
    }
    said.join(", ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_the_source_cannot_do_is_not_offered() {
        assert_eq!(
            entries(Caps::ALL, false),
            vec![
                Entry::Rename,
                Entry::Due,
                Entry::Project,
                Entry::Top,
                Entry::Delete
            ]
        );
        // A read-only Planka board: its card's page only, unruled.
        assert_eq!(entries(Caps::NONE, true), vec![Entry::Planka]);
        assert!(!ruled(&entries(Caps::NONE, true)));
        let no_delete = Caps {
            delete: false,
            ..Caps::ALL
        };
        assert!(!entries(no_delete, true).contains(&Entry::Delete));
        assert!(entries(Caps::NONE, false).is_empty());
    }

    #[test]
    fn projects_end_with_none_ruled_off() {
        let picks = projects(vec!["hocus-site".to_owned()]);
        assert_eq!(
            picks,
            vec![
                Pick::Project(Some("hocus-site".to_owned())),
                Pick::Project(None)
            ]
        );
        assert!(sub_ruled(&picks));
        assert!(!sub_ruled(&projects(Vec::new())));
    }

    #[test]
    fn a_fridays_next_working_day_is_monday_and_remove_only_when_due() {
        let friday: Zoned = "2026-11-06T10:00[UTC]".parse().unwrap();
        assert_eq!(
            dues(&friday, true),
            vec![
                Due::Today,
                Due::Tomorrow,
                Due::Next(Weekday::Monday),
                Due::Remove
            ]
        );
        let wednesday: Zoned = "2026-11-04T10:00[UTC]".parse().unwrap();
        assert_eq!(dues(&wednesday, false), vec![Due::Today, Due::Tomorrow]);
        let monday = Due::Next(Weekday::Monday).when(&friday).unwrap();
        assert_eq!(
            monday.to_zoned(jiff::tz::TimeZone::UTC).date(),
            jiff::civil::date(2026, 11, 9)
        );
    }
}
