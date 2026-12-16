//! A task's menu in the tasks' popover (#1015, spec §3.1): a right click
//! on a line, or `Menu` / `Shift+F10` on its box, opens it under the
//! line's first row, over the list. "Renommer" (`F2`), "Échéance ▸",
//! "Projet ▸", "Monter en haut", —, "Supprimer" (`Suppr`), each listed
//! only when the source can do it; "Échéance ▸" opens its own beside it:
//! today, tomorrow, the next working day when it is not tomorrow,
//! "Choisir…", and —, "Retirer" when the task has one; "Projet ▸" the
//! open projects, then the others, each with its monogram, —, "Aucun"
//! (spec §3.8). "Donner à ▸" (#1016, spec #1003 §4.1), after a rule,
//! the running agents whose window the compositor knows, each with its
//! panda in its mood: the task's prompt is typed into the chosen one's
//! window, and the task linked to it.
//!
//! "Choisir…" opens the calendar's month ([`month`]) in the menu's place
//! as a picker (board T2): today ringed and holding the keyboard, a day
//! picked is the due date, `Esc` or a press elsewhere closes it.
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
use jiff::{
    Zoned,
    civil::{Date, Weekday},
};
use std::time::{Duration, Instant};

use super::{El, MONO, Msg, Target};
use crate::{
    levels::draw::{FAINT, MANROPE, MANROPE_BOLD, TEXT},
    popover::{calendar::words::Words as DayWords, kit::MANROPE_SEMIBOLD},
    tasks::{Key, Words},
    theme::Ink,
    ui::{
        self, control,
        month::{self, Days},
        moved,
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
/// "Choisir…"'s picker (board T2): 232 px, 10 px in, radius 12; its
/// month 13 px 700, 4 px in, 8 px over the letters (10.5 px, 600, a
/// 14 px row); the weeks the month spans, of 28 px days 2 px apart, their
/// numbers 12 px, radius 7.
const PICKER_WIDTH: f32 = 232.0;
const PICKER_PAD: f32 = 10.0;
const PICKER_RADIUS: f32 = 12.0;
const PICKER_TITLE: f32 = 13.0;
const PICKER_TITLE_IN: f32 = 4.0;
const PICKER_TITLE_GAP: f32 = 8.0;
const PICKER_DAYS: month::Sizes = month::Sizes {
    room: PICKER_WIDTH - 2.0 * PICKER_PAD,
    week_column: 0.0,
    letters_row: 14.0,
    letter: 10.5,
    letter_font: MANROPE_SEMIBOLD,
    week_word: 0.0,
    week_number: 0.0,
    row: 28.0,
    row_gap: 2.0,
    day: Size::new(28.0, 28.0),
    radius: 7.0,
    number: 12.0,
    number_top: 8.0,
    weeks: month::Weeks::Spanned,
};

/// What the menu offers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Entry {
    Rename,
    Due,
    Project,
    Top,
    /// "Lancer un agent": a task with a project only (spec #1003 §10 13).
    Launch,
    /// "Donner à ▸": the running agents with a window.
    Give,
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
    /// "Choisir…": a day of a month's picker.
    Choose,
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
            Self::Choose | Self::Remove => return None,
        };
        Some(hocus_day::due::end_of_day(date, now.time_zone()))
    }
}

/// "Choisir…"'s month, open in the menu's place.
#[derive(Debug, Clone, PartialEq)]
pub struct Picker {
    /// The month shown, its first day.
    pub month: Date,
    /// The day the keyboard is on.
    pub on: Date,
    pub today: Date,
    /// The keyboard was used: its day is outlined.
    pub keyed: bool,
}

impl Picker {
    /// On `today`'s month, the keyboard on it.
    pub fn on(today: Date, keyed: bool) -> Self {
        Self {
            month: today.first_of_month(),
            on: today,
            today,
            keyed,
        }
    }

    /// The keyboard moved to `day`: its month shows.
    pub fn move_to(&mut self, day: Date) {
        self.on = day;
        self.keyed = true;
        self.month = day.first_of_month();
    }

    fn lay_out(&self) -> (month::Grid, Vec<month::Week>) {
        month::lay_out(
            &PICKER_DAYS,
            Point::ORIGIN,
            &Days {
                month: self.month,
                today: self.today,
                selected: None,
                outlined: self.keyed.then_some(self.on),
                busy: &|_| false,
            },
        )
    }

    /// Its height, for the weeks its month spans.
    fn height(&self) -> f32 {
        2.0 * PICKER_PAD + PICKER_TITLE * LINE_HEIGHT + PICKER_TITLE_GAP + self.lay_out().0.end
    }
}

/// The picker's month's line, as iced lays a line of Manrope out.
const LINE_HEIGHT: f32 = 1.3;

/// What a submenu offers: "Échéance ▸"'s dates, "Projet ▸"'s projects
/// (`None`: "Aucun").
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Pick {
    Due(Due),
    Project(Option<String>),
    /// An agent the task may be given to: its id, its row's name, its
    /// state (the compositor's word).
    Agent {
        id: u64,
        name: String,
        state: String,
    },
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
    /// "Choisir…"'s month, open in its place.
    pub picker: Option<Picker>,
    /// When it opened, growing and coming in over [`OPENING`]; `None`:
    /// at once (reduced motion).
    pub opened: Option<Instant>,
}

/// The menu's opening (spec §3.1): 120 ms, from 0.96 of its size and
/// clear.
pub const OPENING: Duration = Duration::from_millis(120);

/// How far open a menu opened `at` is at `now`, 0 to 1, eased out.
pub fn opening(at: Option<Instant>, now: Instant) -> f32 {
    let t = at.map_or(1.0, |at| {
        (now.saturating_duration_since(at).as_secs_f32() / OPENING.as_secs_f32()).min(1.0)
    });
    1.0 - (1.0 - t) * (1.0 - t)
}

/// What a source that can do `caps` offers (spec §3.1); a Planka board
/// its card's page too, even read only; "Lancer un agent" when it has a
/// project, "Donner à ▸" when an agent may be given it.
pub fn entries(caps: Caps, planka: bool, launch: bool, give: bool) -> Vec<Entry> {
    [
        (caps.rename, Entry::Rename),
        (caps.due, Entry::Due),
        (caps.project, Entry::Project),
        (caps.order, Entry::Top),
        (launch, Entry::Launch),
        (give, Entry::Give),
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
    dues.push(Due::Choose);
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

/// What "Donner à ▸" offers: `agents` with a window, as their rows name
/// them.
pub fn agents(agents: &[hocus_link::AgentShown]) -> Vec<Pick> {
    agents
        .iter()
        .filter(|a| a.window != 0)
        .map(|a| Pick::Agent {
            id: a.id,
            name: a.name.clone(),
            state: a.state.clone(),
        })
        .collect()
}

/// A menu's height for `rows` rows and `rules` rules.
fn height(rows: usize, rules: usize) -> f32 {
    2.0 * PAD + rows as f32 * ROW + rules as f32 * RULE
}

/// A submenu's rule: before "Aucun" or "Retirer", when others are above
/// it.
fn sub_ruled(picks: &[Pick]) -> bool {
    picks.len() > 1
        && matches!(
            picks.last(),
            Some(Pick::Project(None) | Pick::Due(Due::Remove))
        )
}

/// The rules' places: before "Lancer un agent" and "Donner à ▸", and before "Ouvrir dans
/// Planka" and "Supprimer", when others are above them (board T3).
fn rules_at(entries: &[Entry]) -> Vec<usize> {
    [
        entries
            .iter()
            .position(|e| matches!(e, Entry::Launch | Entry::Give)),
        entries
            .iter()
            .position(|e| matches!(e, Entry::Planka | Entry::Delete)),
    ]
    .into_iter()
    .flatten()
    .filter(|at| *at > 0)
    .collect()
}

fn sub_rules(picks: &[Pick]) -> usize {
    usize::from(sub_ruled(picks))
}

impl Menu {
    pub fn size(&self) -> Size {
        Size::new(
            WIDTH,
            height(self.entries.len(), rules_at(&self.entries).len()),
        )
    }

    /// Its submenu's top left, beside its entry's row, kept inside
    /// `width`.
    pub fn sub_at(&self, sub: &Sub, width: f32) -> Point {
        let row = self.entries.iter().position(|e| *e == sub.of).unwrap_or(0);
        let rules = rules_at(&self.entries)
            .into_iter()
            .filter(|at| *at <= row)
            .count();
        let x = (self.at.x + WIDTH - OVERLAP).min(width - WIDTH - PAD);
        Point::new(x, self.at.y + row as f32 * ROW + rules as f32 * RULE)
    }

    /// Its picker's top left: its own, kept inside `width`.
    fn picker_at(&self, width: f32) -> Point {
        Point::new(self.at.x.min(width - PICKER_WIDTH - PAD), self.at.y)
    }

    /// The lowest it reaches, its submenu's or its picker's counted.
    pub fn bottom(&self, width: f32) -> f32 {
        if let Some(picker) = &self.picker {
            return self.picker_at(width).y + picker.height();
        }
        let own = self.at.y + self.size().height;
        match &self.sub {
            Some(sub) => {
                own.max(self.sub_at(sub, width).y + height(sub.picks.len(), sub_rules(&sub.picks)))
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
        Entry::Launch => (txt::MENU_LAUNCH.get(lang), ""),
        Entry::Give => (txt::MENU_GIVE.get(lang), "›"),
        Entry::Planka => (txt::MENU_OPEN_IN_PLANKA.get(lang), ""),
        Entry::Delete => (txt::MENU_DELETE.get(lang), "Suppr"),
    }
}

fn pick_named(words: Words, pick: &Pick) -> String {
    match pick {
        Pick::Due(due) => due_named(words, *due),
        Pick::Project(Some(name)) => name.clone(),
        Pick::Project(None) => txt::PROJECT_NONE.get(words.lang).to_owned(),
        Pick::Agent { name, state, .. } => {
            format!("{name} · {}", crate::tasks::mood_word(words.lang, state))
        }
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
        Due::Choose => txt::DUE_CHOOSE.get(lang).to_owned(),
        Due::Remove => txt::DUE_REMOVE.get(lang).to_owned(),
    }
}

/// A row: its words, its key at its right; lit under the pointer or the
/// ring.
#[allow(clippy::too_many_arguments)]
fn entry_row<'a>(
    name: String,
    key: &'static str,
    ink: Color,
    ringed: bool,
    id: String,
    message: Msg,
    mono: Option<El<'a>>,
    opened: Option<Instant>,
) -> El<'a> {
    // Its words come in with the menu, read at each frame it draws.
    let shown = move |ink: Color| {
        move |_: &iced::Theme| iced::widget::text::Style {
            color: Some(ink.scale_alpha(opening(opened, Instant::now()))),
        }
    };
    let mut words = row![].spacing(MONO_GAP);
    if let Some(mono) = mono {
        words = words.push(mono);
    }
    let words = words
        .push(said(name.clone(), TEXT_SIZE, MANROPE, ink).style(shown(ink)))
        .push(space::horizontal())
        .push(said(key, KEY_SIZE, MONO, FAINT.get()).style(shown(FAINT.get())))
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

/// A panel of `rows`, coming in from `opened` (spec §3.1): its glass,
/// rim and shadow faded in, the whole grown from 0.96 about its top left,
/// drawn again only while it opens.
fn panel<'a>(rows: El<'a>, opened: Option<Instant>) -> El<'a> {
    let panel = container(rows).padding(PAD).width(WIDTH).style(move |_| {
        let a = opening(opened, Instant::now());
        container::Style {
            background: Some(Background::Color(PANEL.get().scale_alpha(a))),
            border: Border {
                color: EDGE.get().scale_alpha(a),
                width: 1.0,
                radius: RADIUS.into(),
            },
            shadow: Shadow {
                color: Color::from_rgba8(0, 0, 0, 0.5 * a),
                offset: Vector::new(0.0, 14.0),
                blur_radius: 40.0,
            },
            ..container::Style::default()
        }
    });
    moved::grown(
        panel,
        move |now| 0.96 + 0.04 * opening(opened, now),
        move |now| opened.is_some_and(|at| now < at + OPENING),
    )
}

/// An agent's panda before its name in "Donner à ▸", still, in its
/// mood.
fn panda<'a>(state: &str) -> El<'a> {
    let look = crate::agents::Look::of(state);
    iced::widget::svg(crate::pandas::still(crate::pandas::mood(look)))
        .width(PANDA)
        .height(PANDA)
        .into()
}

/// An agent's panda in "Donner à ▸".
const PANDA: f32 = 20.0;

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
pub fn view<'a>(
    menu: &Menu,
    words: Words,
    width: f32,
    motion: bool,
    mono: impl Fn(&str) -> El<'a>,
) -> El<'a> {
    if let Some(picker) = &menu.picker {
        let at = menu.picker_at(width);
        return iced::widget::Stack::new()
            .width(Length::Fill)
            .height(Length::Fill)
            .push(pin(picker_view(picker, words)).x(at.x).y(at.y))
            .into();
    }
    let opened = menu.opened.filter(|_| motion);
    let mut rows = column![];
    for (i, entry) in menu.entries.iter().enumerate() {
        if rules_at(&menu.entries).contains(&i) {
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
            opened,
        ));
    }
    let mut layers = iced::widget::Stack::new()
        .width(Length::Fill)
        .height(Length::Fill)
        .push(pin(panel(rows.into(), opened)).x(menu.at.x).y(menu.at.y));
    if let Some(sub) = &menu.sub {
        let mut rows = column![];
        for (i, pick) in sub.picks.iter().enumerate() {
            if i + 1 == sub.picks.len() && sub_ruled(&sub.picks) {
                rows = rows.push(rule());
            }
            let (target, message, chip) = match pick {
                Pick::Due(due) => (Target::Due(*due), Msg::Due(*due), None),
                Pick::Project(name) => (
                    Target::Project(i),
                    Msg::Project(name.clone()),
                    name.as_deref().map(&mono),
                ),
                Pick::Agent { id, state, .. } => {
                    (Target::Agent(i), Msg::Give(*id), Some(panda(state)))
                }
            };
            rows = rows.push(entry_row(
                pick_named(words, pick),
                "",
                TEXT.get(),
                sub.ring == Some(i),
                target.id(),
                message,
                chip,
                None,
            ));
        }
        let at = menu.sub_at(sub, width);
        layers = layers.push(pin(panel(rows.into(), None)).x(at.x).y(at.y));
    }
    layers.into()
}

/// "Choisir…"'s picker: its month over its days, on the menu's glass.
fn picker_view<'a>(picker: &Picker, words: Words) -> El<'a> {
    let day_words = DayWords::new(words.lang);
    let (grid, weeks) = picker.lay_out();
    let mut layers = Vec::new();
    month::layers(
        &mut layers,
        (&grid, &weeks),
        &PICKER_DAYS,
        PICKER_DAYS.room,
        month::Said {
            letters: day_words.letters(),
            week: "",
            id: &Target::Days.id(),
            on: picker.on,
            name: day_words.date_name(picker.on, picker.today),
            holds: true,
            on_focus: Msg::Focus(Target::Days),
        },
        Msg::Pick,
    );
    let title = day_words.month_title(picker.month);
    let days = iced::widget::Stack::with_children(layers)
        .width(PICKER_DAYS.room)
        .height(grid.end);
    let content = column![
        container(ui::line(
            said(title.clone(), PICKER_TITLE, MANROPE_BOLD, TEXT.get())
                .line_height(iced::widget::text::LineHeight::Relative(LINE_HEIGHT)),
            title,
        ))
        .padding(Padding::from([0.0, PICKER_TITLE_IN])),
        days,
    ]
    .spacing(PICKER_TITLE_GAP);
    container(content)
        .padding(PICKER_PAD)
        .width(PICKER_WIDTH)
        .style(|_| container::Style {
            background: Some(Background::Color(PANEL.get())),
            border: Border {
                color: EDGE.get(),
                width: 1.0,
                radius: PICKER_RADIUS.into(),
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

/// What the menu shows, for the log.
pub fn said_of(menu: &Menu, words: Words) -> String {
    if let Some(picker) = &menu.picker {
        return format!(
            "{} {} on={}{}",
            txt::DUE_CHOOSE.get(words.lang),
            picker.month.strftime("%Y-%m"),
            picker.on,
            if picker.keyed { " keyed" } else { "" }
        );
    }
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
            entries(Caps::ALL, false, true, true),
            vec![
                Entry::Rename,
                Entry::Due,
                Entry::Project,
                Entry::Top,
                Entry::Launch,
                Entry::Give,
                Entry::Delete
            ]
        );
        assert_eq!(rules_at(&entries(Caps::ALL, false, true, true)), [4, 6]);
        // Without a project, no launch: the rule before "Donner à ▸".
        assert_eq!(rules_at(&entries(Caps::ALL, false, false, true)), [4, 5]);
        // A read-only Planka board: its card's page only, unruled.
        assert_eq!(entries(Caps::NONE, true, false, false), vec![Entry::Planka]);
        assert!(rules_at(&entries(Caps::NONE, true, false, false)).is_empty());
        let no_delete = Caps {
            delete: false,
            ..Caps::ALL
        };
        assert!(!entries(no_delete, true, false, false).contains(&Entry::Delete));
        assert!(entries(Caps::NONE, false, false, false).is_empty());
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
    fn a_fridays_next_working_day_is_monday_then_choose_and_remove_only_when_due() {
        let friday: Zoned = "2026-11-06T10:00[UTC]".parse().unwrap();
        assert_eq!(
            dues(&friday, true),
            vec![
                Due::Today,
                Due::Tomorrow,
                Due::Next(Weekday::Monday),
                Due::Choose,
                Due::Remove
            ]
        );
        let wednesday: Zoned = "2026-11-04T10:00[UTC]".parse().unwrap();
        assert_eq!(
            dues(&wednesday, false),
            vec![Due::Today, Due::Tomorrow, Due::Choose]
        );
        assert_eq!(Due::Choose.when(&wednesday), None);
        let monday = Due::Next(Weekday::Monday).when(&friday).unwrap();
        assert_eq!(
            monday.to_zoned(jiff::tz::TimeZone::UTC).date(),
            jiff::civil::date(2026, 11, 9)
        );
    }
}
