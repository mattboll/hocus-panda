//! The tasks' popover (Day.4, variant C): every open task, from the mini
//! form's to-do item (a 150 ms hover or a click) and from the full form's
//! "+ N autres" (a click). 280 px, the popovers' glass, its top on what
//! opened it.
//!
//! Its header: "À faire" (14 px, bold), the count of open tasks (12 px,
//! `text.dim`) and a `+` as the group's. Then the field to add a task when
//! open (30 px, radius 8, 4 px above and under, 13.5 px; its text wraps
//! as it is typed, the field growing 20 px a row up to 5, then
//! scrolling), and up to 6 tasks, each box in a 26 × 26 button 5 px past
//! the content's left, the title 5 px after it (13.5 px) whole, wrapped
//! onto as many rows as it takes, 18 px apart: a line is 30 px, 18 more a
//! row past the first, the box beside the first. They tick as the group's
//! do ([`crate::tasks`]). Past 6 the list scrolls (the wheel), and "+ N
//! autres" under it says how many are past the six. No task: "Rien à
//! faire." (13.5 px, `text.faint`).
//!
//! The keyboard: `Tab` goes through the `+` and each box, `Space` or
//! `Enter` acts; in the field, `Enter` adds and `Esc` closes it, a second
//! `Esc` the popover. On a box, `Alt+↑`/`Alt+↓` move its task one place,
//! `Alt+Home`/`Alt+End` to the top or the bottom, the ring riding with it
//! (#1003, [`tasks::move_by_key`]).
//!
//! The pointer (#1003, spec §2.1–2.3): a line is taken by its title (the
//! box ticks), lifted past 4 px, drawn in a layer over the list as the
//! hand moves it, the others making room (`ui::moved` offsets, laid out
//! and hit where they rest); the list scrolls itself near its edges; let
//! go, it lands in the room left for it and is written at once; `Esc`
//! puts it back. Only the hand's and the keys' moves slide (the springs
//! of [`ui::spring`]); with reduced motion, or on the CPU, they cut.

mod menu;

use std::{
    collections::HashMap,
    sync::{Mutex, PoisonError},
    time::{Duration, Instant},
};

use hocus_day::model::TaskId;
use menu::{Due, Entry, Menu, Pick, Picker, Sub};

use hocus_a11y::Role;
use hocus_link::POPOVER_WIDTH;
use iced::{
    Element, Length, Padding, Point, Rectangle, Size, Vector,
    alignment::Vertical,
    widget::{Id, button, column, container, mouse_area, row, space, stack},
    window,
};

use super::{
    Pressed,
    kit::{self, BORDER, LEFT, RIGHT},
};
use crate::{
    field::view::{Look as FieldLook, Style},
    levels::draw::{DIM, FAINT, HOVER, MANROPE, MANROPE_BOLD, TEXT, faded},
    tasks::{
        self, At, FIELD_ROWS, Key, LIFT_FROM, Lines, Look, POPOVER_LINES, Words, banded,
        draw::{
            DUE_LATE_INK, FIELD_BORDER, FIELD_FILL, POPOVER_LIFT, TITLE_ROW, lifted, plus,
            tick_box, title, title_rows, unmoved, unsaved,
        },
    },
    ui::{
        self, Around, Later, control,
        field::Field,
        held::{self, EDGE, Hold},
        moved,
        parts::{Segment, drawn, drawn_out, gap, list_by, segmented},
        spring::{LAND, LIFT, PX, RAISE_UP, Raise, SCALE, SETTLE, Spring},
        style::{self, said},
    },
};

type El<'a> = Element<'a, Msg>;

pub const WIDTH: u32 = POPOVER_WIDTH.unsigned_abs();
/// The header: 30 px from the padding's top; its title 14 px, the count
/// 12 px 6 px after it; the `+` as the group's, 4 px past the content.
const HEADER_TOP: f32 = BORDER + 12.0;
const HEADER: f32 = 30.0;
const TITLE: f32 = 14.0;
const COUNT: f32 = 12.0;
const COUNT_GAP: f32 = 6.0;
/// The project's name 5 px after "À faire"; "Ici · Tout" 6 px before
/// the `+`.
const SCOPE_GAP: f32 = 5.0;
/// A project's monogram under a title, when everything shows (spec
/// §3.8): a 20 px row, 16 px high, 9.5 px bold on `0.08`.
const MONO_ROW: f32 = 20.0;
const MONO_HEIGHT: f32 = 16.0;
const MONO_TEXT: f32 = 9.5;
const MONO_PAD: f32 = 4.0;
const MONO_RADIUS: f32 = 4.0;
const MONO_FILL: crate::theme::Ink =
    crate::theme::Ink::Dark(iced::Color::from_rgba8(255, 255, 255, 0.08));
/// The agent working on a task, on the row under its title (spec #1003
/// §4.2), which then shows without a monogram too: its panda 24 px, 6 px
/// after the monogram, then "Claude · au travail" 6 px after it, 11.5 px
/// bold in its mood's colour; a 28 px row.
const AGENT_ROW: f32 = 28.0;
const AGENT_PANDA: f32 = 24.0;
const AGENT_GAP: f32 = 6.0;
const AGENT_TEXT: f32 = 11.5;
const ADD: Size = Size::new(22.0, 18.0);
const ADD_OUT: f32 = 4.0;
const ADD_RADIUS: f32 = 6.0;
/// A box's button under the pointer, as the group's.
const BOX_HOVER_RADIUS: f32 = 6.0;
/// The field: 30 px, 4 px above and under, radius 8, 9 px in, 13.5 px.
const FIELD: f32 = 30.0;
const FIELD_MARGIN: f32 = 4.0;
const FIELD_RADIUS: f32 = 8.0;
const FIELD_PAD: f32 = 9.0;
/// A line: 30 px; its box's button 26 × 26, 5 px past the content's
/// left, radius 7; the title 5 px after it, 13.5 px.
const LINE: f32 = 30.0;
const BUTTON: f32 = 26.0;
const BUTTON_OUT: f32 = 5.0;
const BUTTON_RADIUS: f32 = 7.0;
const TITLE_GAP: f32 = 5.0;
const LINE_TEXT: f32 = 13.5;
/// "+ N autres" past six: 24 px, 12.5 px.
const MORE: f32 = 24.0;
const MORE_TEXT: f32 = 12.5;
/// A refused move's label: 12 px.
const UNMOVED: f32 = 12.0;
/// The list scrolls itself up to 600 px/s, the deeper the faster.
const SCROLL: f32 = 600.0;
/// What the lifted line's shadow may draw past it.
const LIFT_OUT: f32 = 24.0;

/// What can be acted on.
#[derive(Debug, Clone, PartialEq)]
pub enum Target {
    Add,
    Field,
    Box(Key),
    /// A line's title: `Enter` opens its detail (spec §8).
    Title(Key),
    /// A deleted line's "Annuler".
    Undo(Key),
    /// "Fait · N", and a done task's box.
    Done,
    DoneBox(TaskId),
    /// The task's menu's entries.
    Entry(Entry),
    Due(Due),
    /// "Choisir…"'s days: one stop, on the day the keyboard is on.
    Days,
    /// An open detail's links (by their place in it), its "Plus", its
    /// "Ouvrir dans Planka".
    Link(usize),
    More,
    Planka,
    /// "Ici · Tout" on a project's desktop (spec §3.8).
    Here,
    Everything,
    /// "Projet ▸"'s projects, by their place in it.
    Project(usize),
    /// "Donner à ▸"'s agents, by their place in it.
    Agent(usize),
    /// The panda of the agent working on a line's task: it goes to the
    /// agent's window.
    Panda(Key),
}

impl Target {
    /// Its control's id: what tests, and screen readers, know it by.
    fn id(&self) -> String {
        match self {
            Self::Box(Key::Task(id)) => format!("tasks:Box({})", id.as_str()),
            Self::Box(Key::Adding(n)) => format!("tasks:Adding({n:?})"),
            Self::Title(Key::Task(id)) => format!("tasks:Title({})", id.as_str()),
            Self::Undo(Key::Task(id)) => format!("tasks:Undo({})", id.as_str()),
            Self::Panda(Key::Task(id)) => format!("tasks:Panda({})", id.as_str()),
            Self::DoneBox(id) => format!("tasks:Done({})", id.as_str()),
            target => format!("tasks:{target:?}"),
        }
    }
}

/// The list's scrollable.
const LIST_ID: &str = "tasks:list";

/// The popover laid out, from its top.
#[derive(Debug, Clone, PartialEq, Default)]
struct Laid {
    field: Option<Rectangle>,
    /// The list's viewport, and its content's height.
    list: Option<(Rectangle, f32)>,
    empty: Option<f32>,
    more: Option<(String, f32)>,
    /// "Fait · N"'s middle, and its done tasks' lines when open.
    done: Option<(String, f32)>,
    done_lines: usize,
    end: f32,
}

/// The room across for a title.
fn title_room() -> f32 {
    RIGHT - (LEFT - BUTTON_OUT + BUTTON + TITLE_GAP)
}

/// A due date's text (Martian Mono 11 px) and its gap to the title.
const DUE_TEXT: f32 = 11.0;
const DUE_GAP: f32 = 8.0;
const MONO: iced::Font = iced::Font::with_name("Martian Mono");

/// A line's due date as it shows at its first row's right: its words,
/// their width, and how it is said.
fn due_of(line: &tasks::Line) -> Option<(String, f32, hocus_day::due::Said)> {
    let said = line.due?;
    let text = Words::new(crate::clock::time::Lang::of_messages()).due(said);
    let width = kit::measure(&text, DUE_TEXT, MONO);
    Some((text, width, said))
}

/// A line's title's rows: whole, wrapped before its due date.
fn rows_of(line: &tasks::Line) -> Vec<String> {
    // Only the first row makes room for the date (spec §3.3).
    // So does an agent's mark (spec §6.6).
    let first = title_room()
        - due_of(line).map_or(0.0, |(_, width, _)| width + DUE_GAP)
        - crate::tasks::draw::mark_room(&line.key);
    title_rows(&line.title, title_room(), first, None, |t| {
        kit::measure(t, LINE_TEXT, MANROPE)
    })
    .0
}

/// A detail's rows of 18 px (12 px words), and its room under them.
const DETAIL_TEXT: f32 = 12.0;
const DETAIL_PAD: f32 = 6.0;
/// The description's rows shown at most.
const DETAIL_ROWS: usize = 3;
/// A second click within this on a title renames it.
const DOUBLE: Duration = Duration::from_millis(400);
/// "Annuler" and the detail's links: the mockup's blue.
const LINK: crate::theme::Ink = crate::theme::Ink::Dark(iced::Color::from_rgb8(0x7F, 0xB2, 0xFF));

/// A row of a task's detail (spec §3.5).
#[derive(Debug, Clone, PartialEq)]
enum DetailRow {
    /// Words, a link's among them clickable.
    Text(Vec<Piece>),
    /// "Plus": the description's rows past the 3 first.
    More,
    /// "Ouvrir dans Planka".
    Planka,
}

/// Words of a detail's row, and the address they open if a link's;
/// `by`: a note's author, in the agents' violet.
#[derive(Debug, Clone, PartialEq)]
struct Piece {
    text: String,
    link: Option<String>,
    by: bool,
}

impl DetailRow {
    fn plain(text: String) -> Self {
        Self::Text(vec![Piece {
            text,
            link: None,
            by: false,
        }])
    }

    /// For the log: a link's words between `<>`.
    fn said(&self, words: Words) -> String {
        match self {
            Self::Text(pieces) => pieces
                .iter()
                .map(|p| match &p.link {
                    Some(_) => format!("<{}>", p.text),
                    None => p.text.clone(),
                })
                .collect(),
            Self::More => words.more_rows().to_owned(),
            Self::Planka => words.open_in_planka().to_owned(),
        }
    }
}

/// The links in `text` (`http://`, `https://`), where they are: up to a
/// space, without the punctuation that ends a sentence.
fn links(text: &str) -> Vec<std::ops::Range<usize>> {
    let mut out = Vec::new();
    let mut at = 0;
    while let Some(found) = ["https://", "http://"]
        .iter()
        .filter_map(|scheme| text[at..].find(scheme))
        .min()
    {
        let start = at + found;
        let end = text[start..]
            .find(char::is_whitespace)
            .map_or(text.len(), |n| start + n);
        let link =
            text[start..end].trim_end_matches(['.', ',', ';', ':', '!', '?', ')', '»', '"', '\'']);
        if link.len() > "https://".len() {
            out.push(start..start + link.len());
        }
        at = end;
    }
    out
}

/// `paragraph` wrapped on `room` as `width` measures it, each row in
/// pieces, a link's apart (opening the whole link where it wraps).
fn detail_text(paragraph: &str, room: f32, width: impl Fn(&str) -> f32) -> Vec<Vec<Piece>> {
    let links = links(paragraph);
    crate::field::view::wrap(paragraph, room, width)
        .into_iter()
        .map(|row| {
            let mut pieces = Vec::new();
            let mut at = row.start;
            for link in links
                .iter()
                .filter(|l| l.start < row.end && l.end > row.start)
            {
                let (from, to) = (link.start.max(row.start), link.end.min(row.end));
                if from > at {
                    pieces.push(Piece {
                        text: paragraph[at..from].to_owned(),
                        link: None,
                        by: false,
                    });
                }
                pieces.push(Piece {
                    text: paragraph[from..to].to_owned(),
                    link: Some(paragraph[link.clone()].to_owned()),
                    by: false,
                });
                at = to;
            }
            if row.end > at {
                pieces.push(Piece {
                    text: paragraph[at..row.end].to_owned(),
                    link: None,
                    by: false,
                });
            }
            pieces
        })
        .collect()
}

/// Task `id`'s detail, read only (spec §3.5): its description (3 rows,
/// then "Plus", unless shown whole), its links clickable, its due date,
/// its project, its latest note (#1016), "Ouvrir dans Planka" on a Planka
/// board.
fn detail_rows(id: &TaskId, words: Words) -> Vec<DetailRow> {
    let Some(task) = tasks::task(id) else {
        return Vec::new();
    };
    let mut described: Vec<Vec<Piece>> = Vec::new();
    for paragraph in task.description.lines().filter(|l| !l.trim().is_empty()) {
        described.extend(detail_text(paragraph.trim(), title_room(), |t| {
            kit::measure(t, DETAIL_TEXT, MANROPE)
        }));
    }
    let cut = described.len() > DETAIL_ROWS && !tasks::detail_whole();
    if cut {
        described.truncate(DETAIL_ROWS);
    }
    let mut rows: Vec<DetailRow> = described.into_iter().map(DetailRow::Text).collect();
    if cut {
        rows.push(DetailRow::More);
    }
    let wall = crate::notifications::wall();
    if let Some(due) = task.due {
        rows.push(DetailRow::plain(
            words.detail_due(&words.due(hocus_day::due::said(due, &wall))),
        ));
    }
    if let Some(project) = task.labels.first() {
        rows.push(DetailRow::plain(words.detail_project(project)));
    }
    if let Some(note) = task.notes.first() {
        rows.extend(
            note_rows(note, &wall, words, title_room(), |t| {
                kit::measure(t, DETAIL_TEXT, MANROPE)
            })
            .into_iter()
            .map(DetailRow::Text),
        );
    }
    if tasks::card_address(&Key::Task(id.clone())).is_some() {
        rows.push(DetailRow::Planka);
    }
    rows
}

/// A note as its detail's rows say it (the s1003 mockup): "Claude · PR
/// ouverte · 14:32", its author in the agents' violet, its links
/// clickable; its time of day today, else its day.
fn note_rows(
    note: &hocus_day::model::Note,
    wall: &jiff::Zoned,
    words: Words,
    room: f32,
    width: impl Fn(&str) -> f32,
) -> Vec<Vec<Piece>> {
    use hocus_day::due::Said;
    let at = note.at.to_zoned(wall.time_zone().clone());
    let when = match hocus_day::due::said(note.at, wall) {
        Said::Today => at.strftime("%H:%M").to_string(),
        Said::Yesterday => words.due(Said::Yesterday),
        _ => words.due(Said::Date {
            day: at.day(),
            month: at.month(),
        }),
    };
    let (by, _) = note.by();
    let line = format!("{} · {when}", note.text);
    let mut rows = detail_text(&line, room, width);
    if let (Some(by), Some(first)) = (by, rows.first_mut())
        && let Some(piece) = first.first_mut()
        && piece.link.is_none()
        && let Some(rest) = piece.text.strip_prefix(by)
    {
        let rest = Piece {
            text: rest.to_owned(),
            link: None,
            by: false,
        };
        piece.text = by.to_owned();
        piece.by = true;
        first.insert(1, rest);
    }
    rows
}

/// What a detail adds under its line.
fn detail_height(rows: usize) -> f32 {
    if rows == 0 {
        0.0
    } else {
        rows as f32 * TITLE_ROW + DETAIL_PAD
    }
}

/// A line's height for its title's `rows`: 30 px, 18 more a row past the
/// first.
fn line_height(rows: usize) -> f32 {
    LINE + rows.saturating_sub(1) as f32 * TITLE_ROW
}

/// The field's text: 13.5 px, wrapped onto 5 rows at most.
fn field_style() -> Style {
    Style::wrapped(LINE_TEXT, MANROPE, FIELD_ROWS)
}

/// The field's height if it is open here: 30 px for its first row, a row
/// more for each other in view.
fn field_height() -> Option<f32> {
    tasks::field().filter(|f| f.renaming.is_none())?;
    let style = field_style();
    tasks::field_height(&At::Popover, RIGHT - LEFT - 2.0 * FIELD_PAD, style)
        .map(|text| FIELD + (text - style.line).max(0.0))
}

/// The task renamed in its line, if any, and its editor's height there.
fn renaming() -> Option<(TaskId, f32)> {
    let id = tasks::field().and_then(|f| f.renaming)?;
    let text = tasks::field_height(&At::Popover, title_room(), field_style())?;
    Some((id, LINE + (text - field_style().line).max(0.0)))
}

/// `lines` laid out, `heights` tall, under the field if open (`field` px
/// tall).
fn lay_out(
    lines: &Lines,
    heights: &[f32],
    field: Option<f32>,
    words: Words,
    done: (usize, bool),
) -> Laid {
    let mut y = HEADER_TOP + HEADER;
    let field = field.map(|height| {
        let rect = Rectangle::new(
            Point::new(LEFT, y + FIELD_MARGIN),
            Size::new(RIGHT - LEFT, height),
        );
        y += height + 2.0 * FIELD_MARGIN;
        rect
    });
    let n = lines.lines.len();
    let mut out = Laid {
        field,
        ..Laid::default()
    };
    if n == 0 {
        if field.is_none() {
            out.empty = Some(y + LINE / 2.0);
            y += LINE;
        }
    } else {
        // The first six in view, whatever their heights.
        let view: f32 = heights.iter().take(POPOVER_LINES).sum();
        let list = Rectangle::new(
            Point::new(LEFT - BUTTON_OUT, y),
            Size::new(RIGHT - LEFT + BUTTON_OUT, view),
        );
        out.list = Some((list, heights.iter().sum()));
        y += view;
        if n > POPOVER_LINES {
            out.more = Some((words.more(n - POPOVER_LINES), y + MORE / 2.0));
            y += MORE;
        }
    }
    // "Fait · N" at its foot, its tasks under it when open (spec §3.6).
    if done.0 > 0 {
        out.done = Some((words.done(done.0), y + MORE / 2.0));
        y += MORE;
        if done.1 {
            out.done_lines = done.0;
            y += done.0 as f32 * LINE;
        }
    }
    out.end = y;
    out
}

/// How many tasks "Fait · N" counts, and whether it is open.
fn done_now() -> (usize, bool) {
    (tasks::done().len(), ui(|ui| ui.done_open))
}

/// The lines' heights, their titles wrapped.
fn heights(lines: &Lines) -> Vec<f32> {
    let renaming = renaming();
    let detail = tasks::detail();
    let projects = monograms();
    let words = Words::new(crate::clock::time::Lang::of_messages());
    lines
        .lines
        .iter()
        .map(|l| {
            let Key::Task(id) = &l.key else {
                return line_height(rows_of(l).len());
            };
            if let Some((_, height)) = renaming.as_ref().filter(|(r, _)| r == id) {
                return *height;
            }
            let more = if detail.as_ref() == Some(id) && l.look == Look::Open {
                detail_height(detail_rows(id, words).len())
            } else {
                0.0
            };
            let under = under_height(
                mono_of(l, projects.as_deref()).is_some(),
                agent_of(l).is_some(),
            );
            line_height(rows_of(l).len()) + under + more
        })
        .collect()
}

/// The projects whose monograms show under titles (spec §3.8): none
/// while the popover shows one project's tasks.
fn monograms() -> Option<Vec<String>> {
    tasks::project_at(&At::Popover)
        .is_none()
        .then(tasks::projects)
}

/// Line `line`'s project's monogram, if it shows.
fn mono_of(line: &tasks::Line, projects: Option<&[String]>) -> Option<String> {
    if line.look == Look::Deleted {
        return None;
    }
    projects
        .and_then(|p| line.project_in(p))
        .map(hocus_link::projects::monogram)
}

/// A project's monogram: 16 px, 9.5 px bold on `0.08`.
fn mono_chip<'a>(mono: String) -> El<'a> {
    container(said(mono, MONO_TEXT, MANROPE_BOLD, DIM.get()))
        .padding([0.0, MONO_PAD])
        .height(MONO_HEIGHT)
        .center_y(MONO_HEIGHT)
        .style(|_| style::boxed(MONO_FILL.get(), MONO_RADIUS))
        .into()
}

/// The row under a title's height: its agent's, else its monogram's.
fn under_height(mono: bool, agent: bool) -> f32 {
    match (mono, agent) {
        (_, true) => AGENT_ROW,
        (true, false) => MONO_ROW,
        (false, false) => 0.0,
    }
}

/// The agent working on line `line`'s task, if one does.
fn agent_of(line: &tasks::Line) -> Option<tasks::agents::OnIt> {
    if line.look == Look::Deleted {
        return None;
    }
    tasks::agents::on_it(&line.key)
}

/// The row under a title: its project's monogram, its agent's panda and
/// how the agent is (spec #1003 §3.8, §4.2).
fn under_row<'a>(
    mono: Option<String>,
    agent: Option<tasks::agents::OnIt>,
    words: Words,
    focus: Option<&Target>,
    key: &Key,
) -> El<'a> {
    let height = under_height(mono.is_some(), agent.is_some());
    let mut under = row![gap(BUTTON + TITLE_GAP)];
    let mono_shows = mono.is_some();
    if let Some(mono) = mono {
        under = under.push(mono_chip(mono));
    }
    if let Some(on) = agent {
        if mono_shows {
            under = under.push(gap(AGENT_GAP));
        }
        let panda = on.panda.clone();
        // Its rig's frames are wider than its place: they may draw out.
        let out = hocus_pandas::rig::MARGIN * AGENT_PANDA / crate::pandas::BOX.0;
        let drawing = drawn_out(AGENT_PANDA, AGENT_PANDA, out, move |f, size| {
            panda.draw(f, Rectangle::new(Point::ORIGIN, size), Instant::now(), 1.0);
        });
        let target = Target::Panda(key.clone());
        let press = button(drawing)
            .padding(0)
            .style(|_, status| {
                if style::lit(status) {
                    style::hovered(HOVER.get(), AGENT_PANDA / 2.0)
                } else {
                    style::clear()
                }
            })
            .on_press(Msg::Act(target.clone()));
        let described = words.agent_on_it(&on);
        let panda = control(press, target.id(), Role::Button, words.go_to_agent(&on))
            .node(|n| n.describe(described))
            .focus(
                focus == Some(&target),
                Msg::Focus(target.clone()),
                AGENT_PANDA / 2.0,
            )
            .activate(Msg::Act(target));
        let ink = crate::agents::draw::mood_ink(on.look);
        under = under.push(panda).push(gap(AGENT_GAP)).push(said(
            on.said(words.lang),
            AGENT_TEXT,
            MANROPE_BOLD,
            ink,
        ));
    }
    under.height(height).align_y(Vertical::Center).into()
}

/// Line `key`'s title brought into the list's view, once it is laid
/// out (a task opened from its project's card, #1016).
pub fn reveal(key: &Key) {
    let target = Target::Title(key.clone());
    LATER.push(ui::reveal(Id::new(LIST_ID), Id::from(target.id())));
}

/// The panda on task `key`'s line clicked: the popover closes and the
/// compositor goes to its agent's window, the streak from the line.
fn go_to_agent(key: &Key) {
    let Some(on) = tasks::agents::on_it(key) else {
        return;
    };
    let lines = tasks::peek_at(&At::Popover);
    let heights = heights(&lines);
    let words = Words::new(crate::clock::time::Lang::of_messages());
    let laid = lay_out(&lines, &heights, field_height(), words, done_now());
    // Scrolled or not, from its place in the list, kept in the viewport.
    let row = laid.list.map_or(Rectangle::default(), |(view, _)| {
        let above: f32 = lines
            .lines
            .iter()
            .zip(&heights)
            .take_while(|(l, _)| l.key != *key)
            .map(|(_, h)| *h)
            .sum();
        let y = (view.y + above).min(view.y + view.height - LINE);
        Rectangle::new(Point::new(view.x, y), Size::new(view.width, LINE))
    });
    tracing::info!(agent = on.id, "a task's panda goes to its agent");
    super::event(super::Event::GoTo { id: on.id, row });
}

/// Its height for what it shows now.
pub fn height() -> u32 {
    let lines = tasks::peek_at(&At::Popover);
    let end = lay_out(
        &lines,
        &heights(&lines),
        field_height(),
        Words::new(crate::clock::time::Lang::of_messages()),
        done_now(),
    )
    .end;
    // A menu low in the list makes it taller.
    let menu = ui(|ui| ui.menu.as_ref().map(|m| m.bottom(WIDTH as f32) + 8.0));
    kit::height(end.max(menu.unwrap_or(0.0)))
}

/// The task whose menu the popover opens with: a right click on its line
/// in the bar's group (spec §3.1).
static MENU_ON_OPEN: Mutex<Option<Key>> = Mutex::new(None);

/// The popover, opening next, opens with `key`'s menu.
pub fn menu_on_open(key: Key) {
    *MENU_ON_OPEN.lock().unwrap_or_else(PoisonError::into_inner) = Some(key);
}

/// It opens: nothing holds the ring, nothing said yet; a line's menu
/// open if the bar's group asked for it.
pub fn opening() {
    ui(|ui| *ui = Ui::default());
    let asked = MENU_ON_OPEN
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .take();
    if let Some(menu) = asked.and_then(|key| menu_for(key, false)) {
        tracing::debug!(task = ?menu.key, "a task's menu opens from the bar");
        ui(|ui| ui.menu = Some(menu));
    }
}

/// It closes: its field with it, and a line held goes back.
pub fn closing() {
    tasks::drop_field_at(&At::Popover);
    ui(|ui| ui.menu = None);
    if ui(|ui| matches!(std::mem::take(&mut ui.grip), Grip::Lifted(_))) {
        tasks::hold(false);
    }
    tasks::agents::let_go_if_free();
}

/// Whether a task's menu is open: another hand's change waits (spec
/// §6.3).
pub fn menu_open() -> bool {
    ui(|ui| ui.menu.is_some())
}

/// The popover on its surface.
#[derive(Debug, Clone)]
pub struct Panel {
    pub id: window::Id,
    pub words: Words,
    pub glass: bool,
}

#[derive(Debug, Default)]
struct Ui {
    focus: Option<Target>,
    /// The press now is in the field.
    in_field: bool,
    said: Option<String>,
    /// What the hand holds.
    grip: Grip,
    /// The lines' tops in the list as last laid out, and the offsets of
    /// those sliding to them.
    tops: HashMap<Key, f32>,
    slides: HashMap<Key, Spring>,
    /// The last of the tasks' slides seen.
    slide_seen: u64,
    /// The hand let go, or `Esc`: the next layout slides.
    hand: bool,
    /// A task's menu open (#1015).
    menu: Option<Menu>,
    /// "Fait · N" open.
    done_open: bool,
    /// Lines let go, or refused and going back, still lifted (spec
    /// §2.3): how, and where the hand had them from their top left.
    raised: HashMap<Key, (Raise, Point)>,
    /// The last click on a title: a second soon after renames.
    clicked: Option<(Key, Instant)>,
}

/// What the hand holds.
#[derive(Debug, Default)]
enum Grip {
    #[default]
    Free,
    /// Pressed on line `key`'s title at `at`, not moved 4 px yet.
    Pressed {
        key: Key,
        at: Point,
    },
    Lifted(Lift),
}

/// A line taken by the hand, in the list's content's frame.
#[derive(Debug, Clone)]
struct Lift {
    key: Key,
    /// Its place among the lines as it was taken, and its top then.
    from: usize,
    top: f32,
    height: f32,
    /// Where the hand took it, from its top left.
    grab: Point,
    /// The hand's height now, and the part of the list in view.
    y: f32,
    view: Rectangle,
    /// Where it would land: its place among the other lines.
    slot: usize,
    /// Its scale's spring, 0 to 1.
    lift: Spring,
    /// The hand's last height and moment, and its speed (px/s).
    last: (f32, Instant),
    speed: f32,
    /// The last frame the list scrolled itself at.
    scrolled: Option<Instant>,
}

static UI: Mutex<Option<Ui>> = Mutex::new(None);
static LATER: Later = Later::new();

fn ui<T>(with: impl FnOnce(&mut Ui) -> T) -> T {
    let mut ui = UI.lock().unwrap_or_else(PoisonError::into_inner);
    with(ui.get_or_insert_with(Ui::default))
}

/// What a widget asks.
#[derive(Debug, Clone)]
pub enum Msg {
    /// A button pressed, or `Enter` on it.
    Act(Target),
    /// The ring comes to it.
    Focus(Target),
    /// A press in the field.
    InField,
    /// The field took the pointer or an input method.
    Took,
    /// A press anywhere on the popover.
    Pressed,
    /// The tasks changed under the view, or a line is going.
    Stale,
    /// `Alt` and an arrow, `Home` or `End` on a box: its task moves
    /// (#1003), the ring with it.
    Move(Key, tasks::Way),
    /// The hand on the list.
    Hold(Hold),
    /// `Esc` while a line is held: it goes back.
    Cancel,
    /// A right click on a line, or `Menu` / `Shift+F10` on its box: its
    /// menu (by the keys, its first entry ringed).
    Menu(Key, bool),
    /// A key while the menu is open.
    MenuKey(MenuKey),
    Entry(Entry),
    Due(Due),
    /// A day picked in "Choisir…"'s month; a key on its days (an arrow, a
    /// page, an end).
    Pick(jiff::civil::Date),
    PickerKey(iced::keyboard::key::Named),
    /// `F2` on a box, `Suppr` on a box, "Annuler" (or `Ctrl+Z`: the last).
    Rename(Key),
    Delete(Key),
    Undo(Option<Key>),
    /// `Enter` on a title: its detail; `Esc` closes it.
    Detail(Key),
    CloseDetail,
    /// "Fait · N", and a done task's box.
    Done,
    Untick(TaskId),
    /// A link in a detail, "Plus" in it, its "Ouvrir dans Planka".
    Link(String),
    More,
    Planka(Key),
    /// "Ici · Tout": everything, or the project's tasks only.
    Everything(bool),
    /// A project chosen in "Projet ▸" (`None`: "Aucun").
    Project(Option<String>),
    /// An agent chosen in "Donner à ▸", by its id.
    Give(u64),
}

/// What a key does in the open menu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MenuKey {
    Up,
    Down,
    /// Into "Échéance ▸", or out of it.
    In,
    Out,
    Act,
    Close,
}

impl MenuKey {
    fn of(pressed: &Pressed) -> Option<Self> {
        use iced::keyboard::{Key as K, key::Named};
        match &pressed.key {
            K::Named(Named::ArrowUp) => Some(Self::Up),
            K::Named(Named::ArrowDown) => Some(Self::Down),
            K::Named(Named::ArrowRight) => Some(Self::In),
            K::Named(Named::ArrowLeft) => Some(Self::Out),
            K::Named(Named::Enter | Named::Space) => Some(Self::Act),
            K::Named(Named::Escape) => Some(Self::Close),
            _ => None,
        }
    }
}

/// What a key on a ringed box asks (#1015): its menu, rename, delete.
fn box_key(pressed: &Pressed, key: Key) -> Option<Msg> {
    use iced::keyboard::{Key as K, key::Named};
    let m = pressed.modifiers;
    match &pressed.key {
        K::Named(Named::ContextMenu) => Some(Msg::Menu(key, true)),
        K::Named(Named::F10) if m.shift() => Some(Msg::Menu(key, true)),
        K::Named(Named::F2) => Some(Msg::Rename(key)),
        K::Named(Named::Delete) => Some(Msg::Delete(key)),
        _ => None,
    }
}

/// What a key asks while "Choisir…"'s month is open, the keyboard on
/// day `on`: the calendar's keys on its days, `Esc` closes it.
fn picker_key(pressed: &Pressed, on: jiff::civil::Date) -> Option<Msg> {
    use iced::keyboard::{Key as K, key::Named};
    match &pressed.key {
        K::Named(Named::Enter | Named::Space) => Some(Msg::Pick(on)),
        K::Named(Named::Escape) => Some(Msg::MenuKey(MenuKey::Close)),
        K::Named(named) => ui::month::key(on, *named).map(|_| Msg::PickerKey(*named)),
        _ => None,
    }
}

/// The popover on its surface.
pub fn view<'a>(panel: &Panel) -> Element<'a, crate::Message> {
    let words = panel.words;
    Around::new(panel.id, build(words), handled, Msg::Stale)
        .rebuild(move || build(words))
        .stale_when(|| tasks::peek_at(&At::Popover).moving())
        .keys(|pressed: &Pressed| {
            let escape =
                pressed.key == iced::keyboard::Key::Named(iced::keyboard::key::Named::Escape);
            if escape && ui(|ui| matches!(ui.grip, Grip::Lifted(_))) {
                return Some(Msg::Cancel);
            }
            if let Some(on) = ui(|ui| ui.menu.as_ref()?.picker.as_ref().map(|p| p.on)) {
                return picker_key(pressed, on);
            }
            if ui(|ui| ui.menu.is_some()) {
                return MenuKey::of(pressed).map(Msg::MenuKey);
            }
            if tasks::field_key(&At::Popover, pressed) {
                return Some(Msg::Stale);
            }
            if escape && tasks::detail().is_some() {
                return Some(Msg::CloseDetail);
            }
            let undo = pressed.modifiers.control()
                && pressed.key.as_ref() == iced::keyboard::Key::Character("z");
            if undo {
                return Some(Msg::Undo(None));
            }
            let focus = ui(|ui| ui.focus.clone());
            if let Some(Target::Box(key)) = &focus
                && let Some(msg) = box_key(pressed, key.clone())
            {
                return Some(msg);
            }
            let way = tasks::Way::of(pressed)?;
            match focus {
                Some(Target::Box(key)) => Some(Msg::Move(key, way)),
                _ => None,
            }
        })
        .subtitle(Some(words.count(tasks::peek_at(&At::Popover).open())))
        .later(&LATER)
        .press(Msg::Pressed)
        .on_glass(panel.glass)
}

/// Its content, as the tasks are now.
fn build<'a>(words: Words) -> El<'a> {
    let lines = tasks::lines_at(&At::Popover);
    let field = tasks::field().filter(|f| f.at == At::Popover);
    let heights = heights(&lines);
    let laid = lay_out(&lines, &heights, field_height(), words, done_now());
    let done = if laid.done_lines > 0 {
        tasks::done()
    } else {
        Vec::new()
    };
    let detail = tasks::detail().map(|id| {
        let rows = detail_rows(&id, words);
        (id, rows)
    });
    let motion = super::with(|c| c.motion);
    let now = Instant::now();
    let projects = monograms();
    ui(|ui| {
        let rows = arrange(&lines, &heights, &ui.grip);
        slide(ui, &lines, &rows, motion, now);
        say(words, &lines, &laid, field.as_ref(), ui);
        let shown = Shown {
            field: field.as_ref(),
            projects: projects.as_deref(),
            detail: detail.as_ref(),
            done: &done,
        };
        let all = content(words, &lines, &rows, &laid, &shown, ui);
        match &ui.menu {
            // As tall as the popover, which grew for it: a menu or a month
            // reaching past the lines is not cut at their end.
            Some(menu) => stack![
                all,
                menu::view(menu, words, WIDTH as f32, motion, |name| mono_chip(
                    hocus_link::projects::monogram(name)
                ))
            ]
            .height(Length::Fill)
            .into(),
            None => all,
        }
    })
}

/// What shows besides the lines: the field (at the top, or renaming a
/// line), a detail open, the done tasks listed.
struct Shown<'s> {
    field: Option<&'s tasks::Field>,
    /// The projects whose monograms show (see [`monograms`]).
    projects: Option<&'s [String]>,
    detail: Option<&'s (TaskId, Vec<DetailRow>)>,
    done: &'s [hocus_day::model::Task],
}

/// The list's rows as they show: each line (its index in `lines`) and its
/// height, the line held by the hand out, the room it would land in
/// (`None`) in its place.
fn arrange(lines: &Lines, heights: &[f32], grip: &Grip) -> Vec<(Option<usize>, f32)> {
    let mut rows: Vec<(Option<usize>, f32)> = lines
        .lines
        .iter()
        .zip(heights)
        .enumerate()
        .filter(|(_, (l, _))| !matches!(grip, Grip::Lifted(lift) if lift.key == l.key))
        .map(|(i, (_, h))| (Some(i), *h))
        .collect();
    if let Grip::Lifted(lift) = grip {
        rows.insert(lift.slot.min(rows.len()), (None, lift.height));
    }
    rows
}

/// The lines whose tops changed since last laid out slide there, if the
/// hand or the keys moved one here (else they land at once: spec §1).
fn slide(ui: &mut Ui, lines: &Lines, rows: &[(Option<usize>, f32)], motion: bool, now: Instant) {
    let slide = tasks::slide();
    let fresh = slide
        .as_ref()
        .filter(|s| s.n > ui.slide_seen && s.at == At::Popover);
    let lifted = match &ui.grip {
        Grip::Lifted(lift) => Some(lift.key.clone()),
        _ => None,
    };
    let sliding = motion && (lifted.is_some() || ui.hand || fresh.is_some());
    let mut tops = HashMap::new();
    let mut top = 0.0;
    for (index, height) in rows {
        if let Some(line) = index.and_then(|i| lines.lines.get(i)) {
            let key = &line.key;
            if let Some(old) = ui.tops.get(key).filter(|old| (**old - top).abs() > 0.01) {
                if sliding {
                    // The one moved by the keys lands; the others settle.
                    let its = fresh.filter(|s| *key == Key::Task(s.task.clone()));
                    let kind = match its {
                        Some(s) if s.by != tasks::By::Hand => LAND,
                        _ => SETTLE,
                    };
                    // Refused, it lifts again before it travels back.
                    let back = its.is_some_and(|s| s.by == tasks::By::Back);
                    let start = if back { now + RAISE_UP } else { now };
                    let (by, speed) = ui
                        .slides
                        .get(key)
                        .map_or((0.0, 0.0), |s| (s.value(now), s.velocity(now)));
                    let spring = Spring::from(old + by - top, speed, 0.0, kind, PX, start);
                    if back {
                        let about = Point::new(BUTTON + TITLE_GAP, *height / 2.0);
                        ui.raised
                            .insert(key.clone(), (Raise::back(now, spring.rested()), about));
                    }
                    ui.slides.insert(key.clone(), spring);
                } else {
                    ui.slides.remove(key);
                }
            }
            tops.insert(key.clone(), top);
        }
        top += height;
    }
    // The line held keeps its top as it was taken.
    if let Some(key) = lifted
        && let Some(top) = ui.tops.get(&key)
    {
        tops.insert(key, *top);
    }
    ui.slides
        .retain(|key, s| tops.contains_key(key) && !s.rests(now));
    ui.raised
        .retain(|key, (r, _)| tops.contains_key(key) && !r.rests(now));
    ui.tops = tops;
    if let Some(s) = slide {
        ui.slide_seen = ui.slide_seen.max(s.n);
    }
    ui.hand = false;
}

/// The field, as the tasks hold it, to the kit's field.
fn entry(with: &mut dyn FnMut(&mut crate::field::Entry)) {
    tasks::popover_entry(with);
}

fn content<'a>(
    words: Words,
    lines: &Lines,
    rows: &[(Option<usize>, f32)],
    laid: &Laid,
    shown: &Shown<'_>,
    ui: &Ui,
) -> El<'a> {
    let focus = ui.focus.as_ref();
    let field = shown.field.filter(|f| f.renaming.is_none());
    let renamed = shown
        .field
        .and_then(|f| f.renaming.clone().map(|id| (id, f)));
    // The boxes' buttons reach 5 px past the content's left; the list's
    // scrollbar 4 px past its right.
    let right = RIGHT + 4.0 + kit::SCROLLBAR;
    let add = control(
        button(drawn(ADD.width, ADD.height, |f, s| {
            plus(f, Rectangle::new(Point::ORIGIN, s), false, 1.0);
        }))
        .padding(0)
        .style(|_, status| {
            if style::lit(status) {
                style::hovered(HOVER.get(), ADD_RADIUS)
            } else {
                style::clear()
            }
        })
        .on_press(Msg::Act(Target::Add)),
        Target::Add.id(),
        Role::Button,
        words.add(),
    )
    .focus(
        focus == Some(&Target::Add),
        Msg::Focus(Target::Add),
        ADD_RADIUS,
    )
    .activate(Msg::Act(Target::Add));
    // On a project's desktop (spec §3.8): "À faire · hocus-site", and
    // "Ici · Tout".
    let project = tasks::popover_project();
    let mut header = row![
        gap(BUTTON_OUT),
        said(words.title(), TITLE, MANROPE_BOLD, TEXT.get())
    ];
    if let Some(project) = &project {
        header = header.push(gap(SCOPE_GAP)).push(said(
            format!("· {project}"),
            TITLE,
            MANROPE_BOLD,
            TEXT.get(),
        ));
    }
    header = header
        .push(gap(COUNT_GAP))
        .push(said(lines.open().to_string(), COUNT, MANROPE, DIM.get()))
        .push(space::horizontal());
    if project.is_some() {
        let everything = tasks::everything();
        let segment = |target: Target, on: bool, words: &str| Segment {
            words: words.to_owned(),
            on,
            id: target.id(),
            press: Msg::Act(target.clone()),
            focused: focus == Some(&target),
            focus: Msg::Focus(target),
        };
        header = header
            .push(segmented(vec![
                segment(Target::Here, !everything, words.scope_here()),
                segment(Target::Everything, everything, words.scope_all()),
            ]))
            .push(gap(SCOPE_GAP));
    }
    let header = header
        .push(add)
        .push(gap(right - (RIGHT + ADD_OUT)))
        .height(HEADER)
        .align_y(Vertical::Center);
    let mut all = column![header];
    if let Some(field) = field {
        let typed = Field {
            with: Box::new(entry),
            style: field_style(),
            placeholder: words.placeholder().into(),
            look: FieldLook::of(TEXT.get(), FAINT.get()),
            focused: field.focused,
            left: FIELD_PAD,
            right: FIELD_PAD,
            on_focus: Msg::InField,
            on_took: |_| Msg::Took,
        }
        .view(laid.field.map_or(FIELD, |f| f.height));
        let boxed = container(typed).style(|_| iced::widget::container::Style {
            background: Some(FIELD_FILL.get().into()),
            border: iced::Border {
                color: FIELD_BORDER.get(),
                width: 1.0,
                radius: FIELD_RADIUS.into(),
            },
            ..iced::widget::container::Style::default()
        });
        let declared = control(
            boxed,
            Target::Field.id(),
            Role::TextField,
            words.placeholder(),
        )
        .node(|n| n.value(field.text.clone()))
        .typing();
        all = all.push(container(declared).padding(Padding {
            top: FIELD_MARGIN,
            right: right - RIGHT,
            bottom: FIELD_MARGIN,
            left: BUTTON_OUT,
        }));
    }
    if laid.empty.is_some() {
        all = all.push(ui::line(
            container(said(words.nothing(), LINE_TEXT, MANROPE, FAINT.get()))
                .padding([0.0, BUTTON_OUT])
                .height(LINE)
                .align_y(Vertical::Center),
            words.nothing(),
        ));
    }
    if let Some((view, _)) = laid.list {
        let mut list = column![].width(Length::Fill);
        for (index, height) in rows {
            let Some(line) = index.and_then(|i| lines.lines.get(i)) else {
                // The room the line held would land in.
                list = list.push(space().height(*height));
                continue;
            };
            let slid = ui.slides.get(&line.key).copied();
            let raised = ui.raised.get(&line.key).copied();
            let extra = Extra {
                raised: raised.map(|r| r.0),
                renaming: renamed
                    .as_ref()
                    .filter(|(id, _)| line.key == Key::Task(id.clone()))
                    .map(|(_, f)| (*f).clone()),
                detail: shown
                    .detail
                    .filter(|(id, _)| line.key == Key::Task(id.clone()))
                    .map(|(_, rows)| rows.clone()),
                mono: mono_of(line, shown.projects),
                agent: agent_of(line),
                height: *height,
            };
            // A fading tint asks for frames as it fades (spec §6.3), a
            // panda as it arrives.
            let tint = tasks::agents::tint(&line.key);
            let panda = extra.agent.as_ref().map(|a| a.panda.clone());
            let mut shown = line_of(words, line, focus, slid, extra);
            if let Some(raised) = raised {
                shown = stack![shown, raised_of(line, raised, *height)].into();
            }
            list = list.push(moved(
                shown,
                move |now| Vector::new(0.0, slid.map_or(0.0, |s| s.value(now))),
                move |now| {
                    slid.is_some_and(|s| !s.rests(now))
                        || raised.is_some_and(|r| !r.0.rests(now))
                        || tint.is_some_and(|t| t.goes(now))
                        || panda.as_ref().is_some_and(|p| p.moves(now))
                },
            ));
        }
        let look = match ui.grip {
            Grip::Lifted(_) => held::Look::Grabbing,
            _ => held::Look::Grab,
        };
        let list = held::held(list, look, |hold| Some(Msg::Hold(hold)));
        let list = list_by(list, LIST_ID, view.height, None, Some(LINE));
        // The line held, over the list (and past it as far as the band).
        let over: El<'a> = match &ui.grip {
            Grip::Lifted(lift) => lifted_of(lines, lift, rows),
            _ => space().into(),
        };
        all = all.push(stack![list, over]);
    }
    if let Some((more, _)) = &laid.more {
        all = all.push(ui::line(
            container(said(more.clone(), MORE_TEXT, MANROPE, FAINT.get()))
                .padding([0.0, BUTTON_OUT])
                .height(MORE)
                .align_y(Vertical::Center),
            more.clone(),
        ));
    }
    if let Some((done, _)) = &laid.done {
        all = all.push(done_of(done.clone(), shown.done, focus));
    }
    container(all)
        .padding(Padding {
            top: HEADER_TOP,
            right: WIDTH as f32 - right,
            bottom: 0.0,
            left: LEFT - BUTTON_OUT,
        })
        .into()
}

/// The line held by the hand, where the hand has it in the list's view:
/// lifted, its box and title as its line's.
fn lifted_of<'a>(lines: &Lines, lift: &Lift, rows: &[(Option<usize>, f32)]) -> El<'a> {
    let Some(line) = lines.lines.iter().find(|l| l.key == lift.key) else {
        return space().into();
    };
    let others: f32 = rows.iter().filter(|r| r.0.is_some()).map(|r| r.1).sum();
    let top = banded(lift.y - lift.grab.y, others) - lift.view.y;
    let carried = Carried::of(line);
    let (height, grab, spring) = (lift.height, lift.grab, lift.lift);
    let width = BUTTON + TITLE_GAP + title_room();
    let drawn = drawn_out(width, height, LIFT_OUT, move |f, _| {
        let up = spring.value(Instant::now()).clamp(0.0, 1.2);
        let rect = Rectangle::new(Point::ORIGIN, Size::new(width, height));
        lifted(f, rect, POPOVER_LIFT, up, grab, |f| carried.draw(f));
    });
    moved(
        drawn,
        move |_| Vector::new(0.0, top),
        move |now| !spring.rests(now),
    )
}

/// What a lifted line carries: its box, mark, title and due, drawn as
/// its widgets draw them, so that it lands without a change of look.
#[derive(Debug, Clone)]
struct Carried {
    said: Vec<String>,
    ticked: bool,
    violet: bool,
    mark: Option<tasks::agents::Mark>,
    due: Option<(String, hocus_day::due::Said)>,
}

impl Carried {
    fn of(line: &tasks::Line) -> Self {
        let ticked = line.look.ticked();
        Self {
            said: rows_of(line),
            ticked,
            violet: ticked && tasks::agents::violet(&line.key),
            mark: tasks::agents::mark(&line.key),
            due: due_of(line)
                .filter(|_| !ticked)
                .map(|(text, _, when)| (text, when)),
        }
    }

    fn draw(&self, f: &mut iced::widget::canvas::Frame) {
        let button = Rectangle::new(
            Point::new(0.0, (LINE - BUTTON) / 2.0),
            Size::new(BUTTON, BUTTON),
        );
        if self.violet {
            tick_box(f, button, false, false, 1.0);
            crate::tasks::draw::agent_tick(f, button, 1.0);
        } else {
            tick_box(f, button, self.ticked, false, 1.0);
        }
        let mut at = Point::new(BUTTON + TITLE_GAP, LINE / 2.0);
        if let Some(mark) = &self.mark {
            let m = crate::tasks::draw::MARK;
            crate::tasks::draw::agent_mark(f, mark, Point::new(at.x + m / 2.0, at.y), 1.0);
            at.x += m + 4.0;
        }
        for (i, row) in self.said.iter().enumerate() {
            let at = crate::tasks::draw::row_at(at, BUTTON + TITLE_GAP, i);
            title(f, row, at, LINE_TEXT, self.ticked, 1.0);
        }
        if let Some((text, when)) = &self.due {
            f.fill_text(kit::text_in(
                MONO,
                kit::text(
                    text.clone(),
                    Point::new(BUTTON + TITLE_GAP + title_room(), LINE / 2.0),
                    DUE_TEXT,
                    due_ink(*when),
                    iced::widget::text::Alignment::Right,
                ),
            ));
        }
    }
}

/// A due date's ink (spec §3.3): late amber, today's the text's, the
/// others dim.
fn due_ink(when: hocus_day::due::Said) -> iced::Color {
    if when.late() {
        DUE_LATE_INK.get()
    } else if when == hocus_day::due::Said::Today {
        TEXT.get()
    } else {
        DIM.get()
    }
}

/// A line still lifted (let go, or refused going back), over its own
/// widgets, which draw nothing while it is: its lift and shadow going
/// (spec §2.3).
fn raised_of<'a>(line: &tasks::Line, (raise, about): (Raise, Point), height: f32) -> El<'a> {
    let carried = Carried::of(line);
    let width = BUTTON + TITLE_GAP + title_room();
    drawn_out(width, height, LIFT_OUT, move |f, _| {
        let up = raise.value(Instant::now());
        if up > 0.0 {
            let rect = Rectangle::new(Point::ORIGIN, Size::new(width, height));
            lifted(f, rect, POPOVER_LIFT, up, about, |f| carried.draw(f));
        }
    })
}

/// A task's line: its box, a button, and its title (struck through when
/// ticked, "Pas enregistré" in its place when a change was refused, over
/// it once the line is back when a move was), `slid` its slide if it
/// slides.
fn line_of<'a>(
    words: Words,
    line: &tasks::Line,
    focus: Option<&Target>,
    slid: Option<Spring>,
    extra: Extra,
) -> El<'a> {
    if line.look == Look::Deleted {
        return deleted_of(words, line, focus, extra.height);
    }
    let alpha = line.going.map_or(1.0, |t| 1.0 - t);
    let ticked = line.look.ticked();
    let target = Target::Box(line.key.clone());
    let acts = acts(line.look, &line.key);
    // Another hand's traces (spec §6): its tick violet, its mark, the
    // tint where it changed, the line ringed before it does.
    let violet = ticked && tasks::agents::violet(&line.key);
    let mark = tasks::agents::mark(&line.key);
    let tint = tasks::agents::tint(&line.key);
    let ringed = crate::mcp::tasks_ringed()
        .flatten()
        .is_some_and(|id| line.key == tasks::Key::Task(hocus_day::model::TaskId::new(id)));
    // Still lifted: [`raised_of`] draws it over, these nothing.
    let raised = extra.raised;
    let hidden = move || raised.is_some_and(|r| r.value(Instant::now()) > 0.0);
    let tick = button(drawn(BUTTON, BUTTON, move |f, s| {
        if hidden() {
            return;
        }
        let rect = Rectangle::new(Point::ORIGIN, s);
        if violet {
            tick_box(f, rect, false, false, alpha);
            crate::tasks::draw::agent_tick(f, rect, alpha);
        } else {
            tick_box(f, rect, ticked, false, alpha);
        }
    }))
    .padding(0)
    .style(move |_, status| {
        if acts && style::lit(status) {
            let mut lit = style::hovered(HOVER.get(), BOX_HOVER_RADIUS);
            lit.background = lit.background.map(|b| b.scale_alpha(alpha));
            lit
        } else {
            style::clear()
        }
    })
    .on_press_maybe(acts.then(|| Msg::Act(target.clone())));
    let by = mark.as_ref().map(|m| words.added_by(&m.agent, &m.at));
    let mut declared = control(tick, target.id(), Role::CheckBox, line.title.clone()).node(|n| {
        let n = n.checked(ticked);
        let n = match &by {
            Some(by) => n.describe(by.clone()),
            None => n,
        };
        if matches!(line.look, Look::Unsaved { .. } | Look::Unmoved) {
            n.describe(words.unsaved())
        } else {
            n
        }
    });
    if acts {
        declared = declared
            .focus(
                focus == Some(&target),
                Msg::Focus(target.clone()),
                BUTTON_RADIUS,
            )
            .activate(Msg::Act(target));
    } else {
        declared = declared.node(|n| n.disabled(true));
    }
    let look = line.look;
    let said = rows_of(line);
    let height = line_height(said.len());
    let due = due_of(line).filter(|_| !look.ticked());
    // The first row beside the box, the others under it.
    let shown = drawn(title_room(), height, move |f, size| {
        if hidden() {
            return;
        }
        let mut at = Point::new(0.0, LINE / 2.0);
        if let Some(tint) = tint {
            f.fill(
                &kit::rounded(Rectangle::new(Point::ORIGIN, size), 6.0),
                faded(
                    iced::Color::from_rgba8(0xB6, 0x9C, 0xFF, 0.20),
                    alpha * tint.value(Instant::now()),
                ),
            );
        }
        if ringed {
            f.stroke(
                &kit::rounded(
                    Rectangle::new(
                        Point::new(1.0, 1.0),
                        iced::Size::new(size.width - 2.0, size.height - 2.0),
                    ),
                    6.0,
                ),
                iced::widget::canvas::Stroke::default()
                    .with_width(2.0)
                    .with_color(faded(crate::tasks::draw::AGENT, alpha)),
            );
        }
        if let Some(mark) = &mark {
            let m = crate::tasks::draw::MARK;
            crate::tasks::draw::agent_mark(f, mark, Point::new(m / 2.0, at.y), alpha);
            at.x += m + 4.0;
        }
        match look {
            Look::Unsaved { .. } => unsaved(f, words, at, alpha),
            look => {
                for (i, said) in said.iter().enumerate() {
                    let at = crate::tasks::draw::row_at(at, 0.0, i);
                    title(f, said, at, LINE_TEXT, look.ticked(), alpha);
                }
                if let Some((text, _, when)) = &due {
                    let ink = due_ink(*when);
                    f.fill_text(kit::text_in(
                        MONO,
                        kit::text(
                            text.clone(),
                            Point::new(size.width, at.y),
                            DUE_TEXT,
                            faded(ink, alpha),
                            iced::widget::text::Alignment::Right,
                        ),
                    ));
                }
                // Motion first, words after: once it is back.
                if look == Look::Unmoved && slid.is_none_or(|s| s.rests(Instant::now())) {
                    let right = Point::new(size.width, (LINE - UNMOVED) / 2.0 - 3.0);
                    unmoved(f, words, right, UNMOVED, alpha);
                }
            }
        }
    });
    let tick = container(declared).height(LINE).align_y(Vertical::Center);
    let key = line.key.clone();
    let height = if extra.renaming.is_some() {
        extra.height
    } else {
        height
    };
    // Renamed in place: the field's editor where its title was (§3.2).
    let titled: El<'a> = match extra.renaming {
        Some(field) => {
            let typed = Field {
                with: Box::new(entry),
                style: field_style(),
                placeholder: String::new(),
                look: FieldLook::of(TEXT.get(), FAINT.get()),
                focused: field.focused,
                left: 0.0,
                right: 0.0,
                on_focus: Msg::InField,
                on_took: |_| Msg::Took,
            }
            .view(extra.height - (LINE - field_style().line));
            let typed = container(typed).padding(Padding {
                top: (LINE - field_style().line) / 2.0,
                ..Padding::ZERO
            });
            control(
                typed,
                Target::Field.id(),
                Role::TextField,
                words.rename_field(),
            )
            .node(|n| n.value(field.text.clone()))
            .typing()
            .into()
        }
        None if acts && look.open() => {
            let target = Target::Title(key.clone());
            control(shown, target.id(), Role::Button, line.title.clone())
                .focus(focus == Some(&target), Msg::Focus(target), BUTTON_RADIUS)
                .activate(Msg::Detail(key.clone()))
                .into()
        }
        None => shown,
    };
    let top = row![tick, gap(TITLE_GAP), titled]
        .height(height)
        .align_y(Vertical::Top);
    let whole: El<'a> = match extra.detail {
        Some(rows) if !rows.is_empty() => {
            let detail = column(detail_rows_of(rows, &key, words, focus))
                .width(title_room())
                .padding(Padding {
                    bottom: DETAIL_PAD,
                    ..Padding::ZERO
                });
            let mut whole = column![top];
            if extra.mono.is_some() || extra.agent.is_some() {
                whole = whole.push(under_row(extra.mono, extra.agent, words, focus, &key));
            }
            whole.push(row![gap(BUTTON + TITLE_GAP), detail]).into()
        }
        _ if extra.mono.is_some() || extra.agent.is_some() => {
            column![top, under_row(extra.mono, extra.agent, words, focus, &key)].into()
        }
        _ => top.into(),
    };
    if acts && look.open() {
        mouse_area(whole)
            .on_right_press(Msg::Menu(key, false))
            .into()
    } else {
        whole
    }
}

/// A link's words in a detail: the mockup's blue, a button sending
/// `msg`, a stop of the ring named `name`.
fn detail_link<'a>(
    text: String,
    font: iced::Font,
    (target, name): (Target, String),
    msg: Msg,
    focus: Option<&Target>,
) -> El<'a> {
    let pressed = button(said(text, DETAIL_TEXT, font, LINK.get()))
        .padding(0)
        .style(|_, status| {
            if style::lit(status) {
                style::hovered(HOVER.get(), 3.0)
            } else {
                style::clear()
            }
        })
        .on_press(msg.clone());
    control(pressed, target.id(), Role::Button, name)
        .focus(focus == Some(&target), Msg::Focus(target), 3.0)
        .activate(msg)
        .into()
}

/// The rows of line `key`'s detail, 18 px each; its links counted from
/// the first.
fn detail_rows_of<'a>(
    rows: Vec<DetailRow>,
    key: &Key,
    words: Words,
    focus: Option<&Target>,
) -> Vec<El<'a>> {
    let mut links = 0;
    rows.into_iter()
        .map(|detail| {
            let shown: El<'a> = match detail {
                DetailRow::Text(pieces) => row(pieces.into_iter().map(|p| match p.link {
                    Some(address) => {
                        links += 1;
                        let name = address.clone();
                        detail_link(
                            p.text,
                            MANROPE,
                            (Target::Link(links - 1), name),
                            Msg::Link(address),
                            focus,
                        )
                    }
                    None if p.by => {
                        said(p.text, DETAIL_TEXT, MANROPE_BOLD, tasks::draw::AGENT).into()
                    }
                    None => said(p.text, DETAIL_TEXT, MANROPE, DIM.get()).into(),
                }))
                .into(),
                DetailRow::More => detail_link(
                    words.more_rows().to_owned(),
                    MANROPE_BOLD,
                    (Target::More, words.more_rows().to_owned()),
                    Msg::More,
                    focus,
                ),
                DetailRow::Planka => detail_link(
                    words.open_in_planka().to_owned(),
                    MANROPE_BOLD,
                    (Target::Planka, words.open_in_planka().to_owned()),
                    Msg::Planka(key.clone()),
                    focus,
                ),
            };
            container(shown)
                .height(TITLE_ROW)
                .align_y(Vertical::Center)
                .into()
        })
        .collect()
}

/// What a line shows besides its task: its editor, its detail; its
/// height.
struct Extra {
    /// Still lifted: drawn by [`raised_of`] over it while it is.
    raised: Option<Raise>,
    renaming: Option<tasks::Field>,
    detail: Option<Vec<DetailRow>>,
    /// Its project's monogram, when everything shows.
    mono: Option<String>,
    /// The agent working on it.
    agent: Option<tasks::agents::OnIt>,
    height: f32,
}

/// A deleted line, held (spec §3.4): "Supprimée · Annuler", as tall.
fn deleted_of<'a>(words: Words, line: &tasks::Line, focus: Option<&Target>, height: f32) -> El<'a> {
    let target = Target::Undo(line.key.clone());
    let undo = button(said(words.undo(), LINE_TEXT, MANROPE_BOLD, LINK.get()))
        .padding([0.0, 4.0])
        .style(|_, status| {
            if style::lit(status) {
                style::hovered(HOVER.get(), 4.0)
            } else {
                style::clear()
            }
        })
        .on_press(Msg::Undo(Some(line.key.clone())));
    let undo = control(undo, target.id(), Role::Button, words.undo())
        .focus(focus == Some(&target), Msg::Focus(target), 4.0)
        .activate(Msg::Undo(Some(line.key.clone())));
    row![
        gap(BUTTON + TITLE_GAP),
        said(words.deleted(), LINE_TEXT, MANROPE, DIM.get()),
        gap(10.0),
        undo,
    ]
    .height(height)
    .align_y(Vertical::Center)
    .into()
}

/// "Fait · N", and its done tasks when open: each ticked and struck
/// through, its box unticking it (spec §3.6).
fn done_of<'a>(said_n: String, done: &[hocus_day::model::Task], focus: Option<&Target>) -> El<'a> {
    let toggle = button(said(said_n.clone(), MORE_TEXT, MANROPE, DIM.get()))
        .padding([0.0, BUTTON_OUT])
        .height(MORE)
        .style(|_, status| {
            if style::lit(status) {
                style::hovered(HOVER.get(), BOX_HOVER_RADIUS)
            } else {
                style::clear()
            }
        })
        .on_press(Msg::Done);
    let toggle = control(toggle, Target::Done.id(), Role::Button, said_n)
        .focus(
            focus == Some(&Target::Done),
            Msg::Focus(Target::Done),
            BOX_HOVER_RADIUS,
        )
        .activate(Msg::Done);
    let mut all = column![container(toggle).height(MORE).align_y(Vertical::Center)];
    for task in done {
        let target = Target::DoneBox(task.id.clone());
        let tick = button(drawn(BUTTON, BUTTON, |f, s| {
            tick_box(f, Rectangle::new(Point::ORIGIN, s), true, false, 1.0);
        }))
        .padding(0)
        .style(|_, status| {
            if style::lit(status) {
                style::hovered(HOVER.get(), BOX_HOVER_RADIUS)
            } else {
                style::clear()
            }
        })
        .on_press(Msg::Untick(task.id.clone()));
        let tick = control(tick, target.id(), Role::CheckBox, task.title.clone())
            .node(|n| n.checked(true))
            .focus(focus == Some(&target), Msg::Focus(target), BUTTON_RADIUS)
            .activate(Msg::Untick(task.id.clone()));
        let shown = title_rows(&task.title, title_room(), title_room(), Some(1), |t| {
            kit::measure(t, LINE_TEXT, MANROPE)
        })
        .0
        .into_iter()
        .next()
        .unwrap_or_default();
        let struck = drawn(title_room(), LINE, move |f, _| {
            title(f, &shown, Point::new(0.0, LINE / 2.0), LINE_TEXT, true, 1.0);
        });
        all = all.push(
            row![
                container(tick).height(LINE).align_y(Vertical::Center),
                gap(TITLE_GAP),
                struck
            ]
            .height(LINE),
        );
    }
    all.into()
}

/// What it shows, for the log, when it changed.
fn say(words: Words, lines: &Lines, laid: &Laid, field: Option<&tasks::Field>, ui: &mut Ui) {
    let rows: Vec<String> = lines
        .lines
        .iter()
        .take(POPOVER_LINES)
        .map(|l| {
            let name = words.tick(&l.title, l.look.ticked());
            match l.look {
                Look::Unsaved { .. } | Look::Unmoved => format!("{name}: {}", words.unsaved()),
                Look::Deleted => format!("{}: {}", words.deleted(), l.title),
                _ => name,
            }
        })
        .collect();
    // How many rows each title takes, its due date and its project's
    // monogram.
    let projects = monograms();
    let titles: Vec<String> = lines
        .lines
        .iter()
        .take(POPOVER_LINES)
        .map(|l| {
            let due = due_of(l).map_or(String::new(), |(text, ..)| format!(" ({text})"));
            let mono = mono_of(l, projects.as_deref()).map_or(String::new(), |m| format!(" [{m}]"));
            let agent = agent_of(l).map_or(String::new(), |a| format!(" <{}>", a.said(words.lang)));
            format!("{}{due}{mono}{agent}", rows_of(l).len())
        })
        .collect();
    let scope = match tasks::popover_project() {
        Some(project) if tasks::everything() => format!("{project}/all"),
        Some(project) => format!("{project}/here"),
        None => "none".to_owned(),
    };
    let list = laid
        .list
        .map_or_else(|| "none".to_owned(), |(r, _)| format!("{},{}", r.x, r.y));
    let menu = ui.menu.as_ref().map_or_else(
        || "none".to_owned(),
        |m| format!("[{}]", menu::said_of(m, words)),
    );
    let detail = tasks::detail().map_or_else(
        || "none".to_owned(),
        |id| {
            let rows: Vec<String> = detail_rows(&id, words)
                .iter()
                .map(|r| r.said(words))
                .collect();
            format!("{}[{}]", id.as_str(), rows.join(" | "))
        },
    );
    let done = laid.done.as_ref().map_or("none", |(d, _)| d.as_str());
    let said = format!(
        "count={} rows=[{}] more={} empty={} field={} titles=[{}] field_height={} list_at={list} \
         menu={menu} detail={detail} done={done}/{} scope={scope}",
        lines.open(),
        rows.join("; "),
        laid.more.as_ref().map_or("none", |(m, _)| m.as_str()),
        laid.empty.is_some(),
        field.map_or_else(|| "none".to_owned(), |f| format!("«{}»", f.text)),
        titles.join(","),
        laid.field.map_or(0.0, |f| f.height),
        laid.done_lines,
    );
    if ui.said.as_ref() != Some(&said) {
        tracing::debug!("the tasks' popover shows it: {said}");
        ui.said = Some(said);
    }
}

/// Whether a line's box acts.
fn acts(look: Look, key: &Key) -> bool {
    look != Look::Adding && matches!(key, Key::Task(_))
}

// --- What a message does -------------------------------------------------------

/// `message` handled; then what another hand asked meanwhile is done if
/// the user let go (a menu closed, a rename ended).
fn handled(message: Msg) {
    handle(message);
    tasks::agents::let_go_if_free();
}

fn handle(message: Msg) {
    match message {
        // What the field took is in it; its view is built again.
        Msg::Stale | Msg::Took => {}
        Msg::InField => {
            ui(|ui| ui.in_field = true);
            tasks::open_field(At::Popover);
        }
        Msg::Pressed => {
            let in_field = ui(|ui| {
                ui.focus = None;
                // A press anywhere but on it closes the menu.
                if ui.menu.take().is_some() {
                    tracing::debug!("a task's menu closes");
                }
                std::mem::take(&mut ui.in_field)
            });
            if !in_field {
                tasks::pressed_elsewhere();
            }
        }
        Msg::Focus(target) => {
            tracing::debug!(target = target.id(), "the tasks' popover's ring moves");
            if target != Target::Days {
                LATER.push(ui::reveal(Id::new(LIST_ID), Id::from(target.id())));
            }
            ui(|ui| ui.focus = Some(target));
        }
        Msg::Act(Target::Add | Target::Field) => tasks::open_field(At::Popover),
        Msg::Act(Target::Box(key)) => {
            tasks::toggle(&key);
        }
        Msg::Hold(hold) => self::hold(hold),
        Msg::Cancel => cancel(),
        Msg::Move(key, way) => {
            tasks::move_by_key(&key, way, &At::Popover);
            // The ring rides with its line: kept in view as it goes.
            let target = Target::Box(key);
            LATER.push(ui::reveal(Id::new(LIST_ID), Id::from(target.id())));
        }
        Msg::Menu(key, by_keys) => open_menu(key, by_keys),
        Msg::MenuKey(menu_key) => self::menu_key(menu_key),
        Msg::Entry(entry) => self::entry_chosen(entry),
        Msg::Due(Due::Choose) => open_picker(),
        Msg::Pick(day) => {
            if let Some(menu) = ui(|ui| ui.menu.take()) {
                let zone = crate::notifications::wall().time_zone().clone();
                tracing::debug!(task = ?menu.key, %day, "a task's due date picked");
                tasks::set_due(&menu.key, Some(hocus_day::due::end_of_day(day, &zone)));
                // Picked by the keys, the ring goes back to the task's box.
                let keyed = menu.picker.as_ref().is_some_and(|p| p.keyed);
                ui(|ui| ui.focus = keyed.then_some(Target::Box(menu.key)));
            }
        }
        Msg::PickerKey(named) => ui(|ui| {
            if let Some(picker) = ui.menu.as_mut().and_then(|m| m.picker.as_mut())
                && let Some(to) = ui::month::key(picker.on, named)
            {
                picker.move_to(to);
            }
        }),
        Msg::Due(due) => {
            if let Some(menu) = ui(|ui| ui.menu.take()) {
                let when = due.when(&crate::notifications::wall());
                tasks::set_due(&menu.key, when);
            }
        }
        Msg::Act(Target::Entry(entry)) => self::entry_chosen(entry),
        Msg::Act(Target::Due(due)) => handle(Msg::Due(due)),
        // The days' stop: what its day's button sends on a press.
        Msg::Act(Target::Days) => {}
        // Activated by the keys: what their buttons send on a press.
        Msg::Act(Target::Link(_) | Target::More | Target::Planka) => {}
        Msg::Act(Target::Here) => handle(Msg::Everything(false)),
        Msg::Act(Target::Everything) => handle(Msg::Everything(true)),
        Msg::Everything(everything) => {
            tasks::show_everything(everything);
            let target = if everything {
                Target::Everything
            } else {
                Target::Here
            };
            ui(|ui| ui.focus = Some(target));
        }
        Msg::Act(Target::Project(i)) => {
            let picked = ui(|ui| {
                ui.menu
                    .as_ref()
                    .and_then(|m| m.sub.as_ref())
                    .and_then(|sub| sub.picks.get(i).cloned())
            });
            if let Some(Pick::Project(project)) = picked {
                handle(Msg::Project(project));
            }
        }
        Msg::Project(project) => {
            if let Some(menu) = ui(|ui| ui.menu.take()) {
                tasks::set_project(&menu.key, project);
            }
        }
        Msg::Act(Target::Agent(i)) => {
            let picked = ui(|ui| {
                ui.menu
                    .as_ref()
                    .and_then(|m| m.sub.as_ref())
                    .and_then(|sub| sub.picks.get(i).cloned())
            });
            if let Some(Pick::Agent { id, .. }) = picked {
                handle(Msg::Give(id));
            }
        }
        Msg::Give(agent) => {
            if let Some(menu) = ui(|ui| ui.menu.take()) {
                tasks::give(&menu.key, agent);
            }
        }
        Msg::Rename(key) => tasks::rename(&key),
        Msg::Delete(key) => tasks::delete(&key),
        Msg::Undo(key) => {
            if tasks::undelete(key.as_ref())
                && let Some(key) = key
            {
                ui(|ui| ui.focus = Some(Target::Box(key)));
            }
        }
        Msg::Act(Target::Undo(key)) => handle(Msg::Undo(Some(key))),
        Msg::Act(Target::Panda(key)) => go_to_agent(&key),
        Msg::Detail(key) | Msg::Act(Target::Title(key)) => tasks::show_detail(&key),
        Msg::Link(address) => tasks::open_link(&address),
        Msg::More => tasks::show_whole_detail(),
        Msg::Planka(key) => tasks::open_card(&key),
        Msg::CloseDetail => {
            tasks::close_detail();
        }
        Msg::Done | Msg::Act(Target::Done) => {
            let open = ui(|ui| {
                ui.done_open = !ui.done_open;
                ui.done_open
            });
            tracing::debug!(open, "the tasks' popover's done tasks");
        }
        Msg::Untick(id) | Msg::Act(Target::DoneBox(id)) => tasks::untick_done(&id),
    }
    // Its height follows what it shows.
    super::refit(super::Item::Tasks);
    super::refit(super::Item::TasksMore);
}

// --- The hand ------------------------------------------------------------------

/// Whether the hand takes a line: an open task's, staying.
fn takes(line: &tasks::Line) -> bool {
    acts(line.look, &line.key) && line.look.open() && line.going.is_none()
}

/// What the hand does on the list.
fn hold(hold: Hold) {
    let motion = super::with(|c| c.motion);
    let lines = tasks::peek_at(&At::Popover);
    let heights = heights(&lines);
    match hold {
        Hold::Press(at) => {
            let mut top = 0.0;
            let mut grip = Grip::Free;
            for (line, height) in lines.lines.iter().zip(&heights) {
                if at.y >= top && at.y < top + height {
                    if takes(line) {
                        grip = Grip::Pressed {
                            key: line.key.clone(),
                            at,
                        };
                    }
                    break;
                }
                top += height;
            }
            ui(|ui| ui.grip = grip);
        }
        Hold::Move { at, view, now } => {
            let lifted = ui(|ui| {
                let Grip::Pressed { key, at: from } = &ui.grip else {
                    return false;
                };
                if (at.x - from.x).hypot(at.y - from.y) < LIFT_FROM {
                    return false;
                }
                let Some(index) = lines.lines.iter().position(|l| l.key == *key) else {
                    ui.grip = Grip::Free;
                    return false;
                };
                let top: f32 = heights[..index].iter().sum();
                let lift = if motion {
                    Spring::from(0.0, 0.0, 1.0, LIFT, SCALE, now)
                } else {
                    Spring::at(1.0, SCALE, now)
                };
                tracing::debug!(task = ?key, from = index, "a task is lifted by the hand");
                ui.grip = Grip::Lifted(Lift {
                    key: key.clone(),
                    from: index,
                    top,
                    height: heights[index],
                    grab: Point::new(from.x, from.y - top),
                    y: at.y,
                    view,
                    slot: index,
                    lift,
                    last: (at.y, now),
                    speed: 0.0,
                    scrolled: None,
                });
                true
            });
            if lifted {
                // A sync waits for the drop; a popover opened by a hover
                // stays while the hand holds.
                tasks::hold(true);
                super::event(super::Event::Hold);
            }
            ui(|ui| {
                let Grip::Lifted(lift) = &mut ui.grip else {
                    return;
                };
                let dt = now.saturating_duration_since(lift.last.1).as_secs_f32();
                if dt > 0.0 {
                    lift.speed = (at.y - lift.last.0) / dt;
                }
                lift.last = (at.y, now);
                lift.y = at.y;
                lift.view = view;
                let others: Vec<f32> = lines
                    .lines
                    .iter()
                    .zip(&heights)
                    .filter(|(l, _)| l.key != lift.key)
                    .map(|(_, h)| *h)
                    .collect();
                // Where the hand has it, not where it is drawn past the
                // ends: the first slot is the hand's above the first line.
                let top = at.y - lift.grab.y;
                let slot = tasks::slot_of(&others, lift.height, lift.slot, top + lift.height / 2.0);
                if slot != lift.slot {
                    tracing::debug!(task = ?lift.key, slot, "a task held makes room");
                    lift.slot = slot;
                }
                // Near the view's edges, the list scrolls itself.
                let near = view.y + EDGE - at.y;
                let far = at.y - (view.y + view.height - EDGE);
                let depth = if near > 0.0 { -near } else { far.max(0.0) };
                if depth == 0.0 {
                    lift.scrolled = None;
                    return;
                }
                let since = lift.scrolled.unwrap_or(now);
                let dt = now.saturating_duration_since(since).as_secs_f32().min(0.05);
                lift.scrolled = Some(now);
                let by = SCROLL * (depth / EDGE).clamp(-1.0, 1.0) * dt;
                if by != 0.0 {
                    LATER.push(iced::advanced::widget::operation::scrollable::scroll_by(
                        Id::new(LIST_ID),
                        iced::advanced::widget::operation::scrollable::AbsoluteOffset {
                            x: 0.0,
                            y: by,
                        },
                    ));
                }
            });
        }
        Hold::Release => {
            let grip = ui(|ui| std::mem::take(&mut ui.grip));
            match grip {
                Grip::Lifted(lift) => land(lift, &lines, &heights, motion),
                // A click (no 4 px move): its detail; a second soon after,
                // rename in place (spec §10 2).
                Grip::Pressed { key, .. } => clicked(key),
                Grip::Free => {}
            }
        }
    }
}

/// A click on line `key`'s title.
fn clicked(key: Key) {
    let now = Instant::now();
    let double = ui(|ui| {
        let double = ui
            .clicked
            .as_ref()
            .is_some_and(|(k, at)| *k == key && now.saturating_duration_since(*at) < DOUBLE);
        ui.clicked = (!double).then(|| (key.clone(), now));
        double
    });
    if double {
        tasks::rename(&key);
    } else {
        tasks::show_detail(&key);
    }
}

// --- The menu -------------------------------------------------------------------

/// Line `key`'s menu opens under its first row (its first entry ringed
/// when opened by the keys); nothing to offer, it does not.
fn open_menu(key: Key, by_keys: bool) {
    let Some(menu) = menu_for(key, by_keys) else {
        return;
    };
    tracing::debug!(task = ?menu.key, by_keys, "a task's menu opens");
    ui(|ui| ui.menu = Some(menu));
    super::event(super::Event::Hold);
}

/// Line `key`'s menu, under its first row, if the source can do anything.
fn menu_for(key: Key, by_keys: bool) -> Option<Menu> {
    let give =
        matches!(key, Key::Task(_)) && !menu::agents(&crate::agents::said().all()).is_empty();
    let launch = tasks::launch_project(&key).is_some();
    let entries = menu::entries(
        tasks::caps(),
        tasks::card_address(&key).is_some(),
        launch,
        give,
    );
    if entries.is_empty() || !matches!(key, Key::Task(_)) {
        return None;
    }
    let lines = tasks::peek_at(&At::Popover);
    let heights = heights(&lines);
    let words = Words::new(crate::clock::time::Lang::of_messages());
    let laid = lay_out(&lines, &heights, field_height(), words, done_now());
    let index = lines.lines.iter().position(|l| l.key == key)?;
    let top = laid.list.map_or(0.0, |(view, _)| view.y) + heights[..index].iter().sum::<f32>();
    let at = Point::new(LEFT + BUTTON - BUTTON_OUT, top + LINE - 2.0);
    Some(Menu {
        key,
        at,
        entries,
        ring: by_keys.then_some(0),
        sub: None,
        picker: None,
        // It opens over 120 ms; at once with reduced motion (spec §3.1),
        // which its view knows (asked here, it would wait on the bar's
        // own hold on the popover).
        opened: Some(Instant::now()),
    })
}

/// "Choisir…": the menu gives its place to the month, on today, which
/// holds the keyboard (outlined when the keys chose it).
fn open_picker() {
    let today = crate::notifications::wall().date();
    ui(|ui| {
        if let Some(m) = &mut ui.menu {
            let keyed = m.sub.as_ref().is_some_and(|s| s.ring.is_some());
            m.sub = None;
            m.ring = None;
            m.picker = Some(Picker::on(today, keyed));
            ui.focus = Some(Target::Days);
            tracing::debug!(task = ?m.key, keyed, "a task's month to pick its due date opens");
        }
    });
}

/// An entry of the menu chosen.
fn entry_chosen(entry: Entry) {
    let Some(menu) = ui(|ui| ui.menu.clone()) else {
        return;
    };
    tracing::debug!(task = ?menu.key, ?entry, "a task's menu's entry");
    let picks = match entry {
        Entry::Due => {
            let has = match &menu.key {
                Key::Task(id) => tasks::task(id).is_some_and(|t| t.due.is_some()),
                Key::Adding(_) => false,
            };
            let dues = menu::dues(&crate::notifications::wall(), has);
            Some(dues.into_iter().map(Pick::Due).collect())
        }
        Entry::Project => Some(menu::projects(tasks::projects())),
        Entry::Give => Some(menu::agents(&crate::agents::said().all())),
        _ => None,
    };
    if let Some(picks) = picks {
        ui(|ui| {
            if let Some(m) = &mut ui.menu {
                let ring = m.ring.is_some().then_some(0);
                m.sub = Some(Sub {
                    of: entry,
                    picks,
                    ring,
                });
                if ring.is_some() {
                    m.ring = None;
                }
            }
        });
        return;
    }
    ui(|ui| ui.menu = None);
    match entry {
        Entry::Rename => tasks::rename(&menu.key),
        Entry::Top => tasks::to_top(&menu.key, &At::Popover),
        Entry::Delete => tasks::delete(&menu.key),
        Entry::Planka => tasks::open_card(&menu.key),
        Entry::Launch => tasks::launch(&menu.key),
        Entry::Due | Entry::Project | Entry::Give => {}
    }
}

/// A key in the open menu: the arrows move its ring (into "Échéance ▸"
/// and out), `Enter` acts, `Esc` closes it.
fn menu_key(key: MenuKey) {
    let Some(menu) = ui(|ui| ui.menu.clone()) else {
        return;
    };
    let step = |ring: Option<usize>, n: usize, down: bool| match ring {
        None => 0,
        Some(i) if down => (i + 1) % n.max(1),
        Some(i) => (i + n.max(1) - 1) % n.max(1),
    };
    match (key, &menu.sub) {
        (MenuKey::Close, Some(sub)) | (MenuKey::Out, Some(sub)) => {
            let row = menu.entries.iter().position(|e| *e == sub.of);
            ui(|ui| {
                if let Some(m) = &mut ui.menu {
                    m.sub = None;
                    m.ring = row;
                }
            });
        }
        (MenuKey::Close, None) => {
            tracing::debug!("a task's menu closes");
            ui(|ui| {
                ui.menu = None;
                // Its month closed: the ring back on the task's box.
                if menu.picker.is_some() {
                    ui.focus = Some(Target::Box(menu.key.clone()));
                }
            });
        }
        (MenuKey::Up | MenuKey::Down, Some(sub)) => {
            let next = step(sub.ring, sub.picks.len(), key == MenuKey::Down);
            ui(|ui| {
                if let Some(m) = &mut ui.menu
                    && let Some(sub) = &mut m.sub
                {
                    sub.ring = Some(next);
                }
            });
        }
        (MenuKey::Up | MenuKey::Down, None) => {
            let next = step(menu.ring, menu.entries.len(), key == MenuKey::Down);
            ui(|ui| {
                if let Some(m) = &mut ui.menu {
                    m.ring = Some(next);
                }
            });
        }
        (MenuKey::Act, Some(sub)) => match sub.ring.and_then(|i| sub.picks.get(i)) {
            Some(Pick::Due(due)) => handle(Msg::Due(*due)),
            Some(Pick::Project(project)) => handle(Msg::Project(project.clone())),
            Some(Pick::Agent { id, .. }) => handle(Msg::Give(*id)),
            None => {}
        },
        (MenuKey::Act | MenuKey::In, None) => {
            let chosen = menu.ring.and_then(|i| menu.entries.get(i)).copied();
            match chosen {
                Some(entry @ (Entry::Due | Entry::Project | Entry::Give)) => {
                    ui(|ui| {
                        if let Some(m) = &mut ui.menu {
                            m.ring = Some(0);
                        }
                    });
                    entry_chosen(entry);
                }
                Some(entry) if key == MenuKey::Act => entry_chosen(entry),
                _ => {}
            }
        }
        (MenuKey::In, Some(_)) | (MenuKey::Out, None) => {}
    }
}

/// The line held let go: it lands in the room left for it, written at
/// once and said; where it was taken, nothing is written.
fn land(lift: Lift, lines: &Lines, heights: &[f32], motion: bool) {
    let now = Instant::now();
    let others: Vec<(&tasks::Line, f32)> = lines
        .lines
        .iter()
        .zip(heights.iter().copied())
        .filter(|(l, _)| l.key != lift.key)
        .collect();
    let most: f32 = others.iter().map(|o| o.1).sum();
    let at = banded(lift.y - lift.grab.y, most);
    let slot = lift.slot.min(others.len());
    let top: f32 = others[..slot].iter().map(|o| o.1).sum();
    // After the nearest task above it that moves, else at the top.
    let after = others[..slot]
        .iter()
        .rev()
        .find(|(l, _)| takes(l))
        .map(|(l, _)| l.key.clone());
    tasks::hold(false);
    let moved = slot != lift.from && tasks::drop(&lift.key, after.as_ref(), &At::Popover);
    tracing::debug!(task = ?lift.key, from = lift.from, to = slot, moved, "a task held is let go");
    let to = if moved { top } else { lift.top };
    ui(|ui| {
        ui.hand = true;
        ui.tops.insert(lift.key.clone(), to);
        if motion {
            // Its lift and shadow go as it lands (spec §2.3).
            ui.raised
                .insert(lift.key.clone(), (Raise::dropped(now), lift.grab));
            // It lands with the hand's speed: a flick lands with momentum.
            ui.slides.insert(
                lift.key.clone(),
                Spring::from(at - to, lift.speed, 0.0, LAND, PX, now),
            );
        }
    });
}

/// `Esc` while a line is held: it lands back in its place, the others
/// settle back; nothing is written.
fn cancel() {
    let grip = ui(|ui| std::mem::take(&mut ui.grip));
    let Grip::Lifted(mut lift) = grip else {
        return;
    };
    tracing::debug!(task = ?lift.key, "a task held goes back");
    let motion = super::with(|c| c.motion);
    let lines = tasks::peek_at(&At::Popover);
    let heights = heights(&lines);
    lift.slot = lift.from;
    lift.speed = 0.0;
    land(lift, &lines, &heights, motion);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_descriptions_links_are_found_without_the_sentences_end() {
        let text = "Voir https://example.org/spec. Et (http://a.example/b), fin";
        let found: Vec<&str> = links(text).into_iter().map(|r| &text[r]).collect();
        assert_eq!(found, ["https://example.org/spec", "http://a.example/b"]);
        assert!(links("https:// rien").is_empty());
    }

    #[test]
    fn a_link_wrapped_opens_whole_from_each_of_its_rows() {
        // 1 px a character, 10 across.
        let rows = detail_text("vu https://ab.example/x", 10.0, |t| {
            t.chars().count() as f32
        });
        let linked: Vec<Option<String>> = rows.iter().flatten().map(|p| p.link.clone()).collect();
        assert!(linked.len() >= 2, "{rows:?}");
        let whole = Some("https://ab.example/x".to_owned());
        assert!(
            linked.iter().filter(|l| **l == whole).count() >= 2,
            "{rows:?}"
        );
    }

    #[test]
    fn a_note_says_its_author_apart_and_its_time_or_its_day() {
        let wall: jiff::Zoned = "2026-12-16T15:00:00[UTC]".parse().unwrap();
        let words = Words::new(crate::clock::time::Lang::French);
        let note = |text: &str, at: &str| hocus_day::model::Note {
            text: text.to_owned(),
            at: at.parse().unwrap(),
        };
        let said = |rows: Vec<Vec<Piece>>| -> Vec<(String, bool)> {
            rows.into_iter().flatten().map(|p| (p.text, p.by)).collect()
        };
        let today = note_rows(
            &note("Claude · PR ouverte", "2026-12-16T14:32:00Z"),
            &wall,
            words,
            1000.0,
            |t| t.chars().count() as f32,
        );
        assert_eq!(
            said(today),
            [
                ("Claude".to_owned(), true),
                (" · PR ouverte · 14:32".to_owned(), false)
            ]
        );
        let older = note_rows(
            &note("vu sur le téléphone", "2026-12-12T09:00:00Z"),
            &wall,
            words,
            1000.0,
            |t| t.chars().count() as f32,
        );
        assert_eq!(
            said(older),
            [("vu sur le téléphone · 12 déc.".to_owned(), false)]
        );
    }
    use crate::tasks::Line;
    use hocus_day::model::TaskId;

    fn lines(n: usize) -> Lines {
        Lines {
            shows: true,
            lines: (0..n)
                .map(|i| Line {
                    due: None,
                    key: Key::Task(TaskId::new(i.to_string())),
                    title: format!("Task {i}"),
                    look: Look::Open,
                    going: None,
                    labels: Vec::new(),
                })
                .collect(),
        }
    }

    #[test]
    fn up_to_six_lines_of_30_px_then_the_rest_and_the_list_scrolls() {
        let words = Words::new(crate::clock::time::Lang::French);
        let lay_out = |lines: &Lines, field: bool, words| {
            let heights = vec![LINE; lines.lines.len()];
            lay_out(lines, &heights, field.then_some(FIELD), words, (0, false))
        };
        let three = lay_out(&lines(3), false, words);
        let (view, content) = three.list.expect("a list");
        assert_eq!((view.height, content), (90.0, 90.0));
        assert_eq!(three.more, None);
        let nine = lay_out(&lines(9), false, words);
        let (view, content) = nine.list.expect("a list");
        assert_eq!((view.height, content), (180.0, 270.0));
        assert_eq!(nine.more.as_ref().map(|m| m.0.as_str()), Some("+ 3 autres"));
        // The field first; nothing open, "Rien à faire.".
        let field = lay_out(&lines(1), true, words);
        assert_eq!(field.field.map(|f| f.height), Some(30.0));
        assert_eq!(field.list.map(|l| l.0.y), Some(HEADER_TOP + HEADER + 38.0));
        let none = lay_out(&lines(0), false, words);
        assert!(none.empty.is_some() && none.list.is_none());
    }

    #[test]
    fn taller_lines_the_six_first_in_view_and_a_grown_field() {
        let words = Words::new(crate::clock::time::Lang::French);
        // A title on 3 rows: 30 + 2 × 18 px.
        assert_eq!(line_height(3), 66.0);
        let heights = [30.0, 66.0, 30.0, 48.0, 30.0, 30.0, 66.0];
        let laid = lay_out(&lines(7), &heights, Some(70.0), words, (0, false));
        let (view, content) = laid.list.expect("a list");
        assert_eq!((view.height, content), (234.0, 300.0));
        assert_eq!(laid.field.map(|f| f.height), Some(70.0));
        assert_eq!(view.y, HEADER_TOP + HEADER + 70.0 + 8.0);
    }
}
