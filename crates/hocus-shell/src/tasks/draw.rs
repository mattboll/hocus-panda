//! The to-do list's surface (Day.4, bar.md §4 group 5, §5), as the
//! approved mockup's variant C draws it, at ×1.
//!
//! - **The full form's group**, 14 px under Today (or where it would be),
//!   the agents' group under it (`crate::column`): an 18 px header, "À
//!   FAIRE" (Manrope 700, 11.5 px, spaced 0.1 em, `text.dim`), a button
//!   opening the tasks' popover (#1043), lit `0.06` under the pointer and
//!   `0.08` while the popover it opened shows, and on its right the `+`
//!   (22 × 18, radius 6, its
//!   14 px plus `text.dim`, lit `0.06` under the pointer); a line per
//!   task, at most 3 (fewer on a short bar, once Today gave way: the
//!   column's room, as tall as the lines are): its 14 px box (radius 4, a
//!   1.5 px `0.38` border) in a 22 × 22 button 4 px past the group's left,
//!   lit under the pointer, then 4 px and the title (13 px, `text`),
//!   wrapped onto 3 rows at most, 18 px apart, the third ending with an
//!   ellipsis when it goes on (resting 600 ms on a title so cut shows it
//!   whole in a tooltip); the line is 22 px, 18 more a row past the first,
//!   the box beside the first; past 3, a 20 px "+ N autres" (12.5 px,
//!   `text.faint`), a button opening the tasks' popover. No task: "Rien à
//!   faire." (13 px, `text.faint`). The field to add a task is its first
//!   line, 26 px (2 px above and under), radius 7, `0.06`, a 1 px
//!   `rgba(108,194,135,0.65)` border, 13 px: its text wraps as it is
//!   typed, the field growing 19 px a row up to 5, then scrolling.
//! - A ticked box fills with `#6CC287` and shows a dark check (`#0b1020`),
//!   its title `text.faint` and struck through; "Pas enregistré" (12 px,
//!   `#F7A77A`) takes the title's place for 3 s when the source refused a
//!   tick; a refused move shows it amber over the title, once back.
//! - **The hand** (#1003): a line taken by its title, lifted, dropped
//!   among the three or on "+ N autres" (bar.md, "Reordering").
//! - **The mini form's item**, 14 px under the meeting's mark (or the
//!   sign of what is in use), over the agents' item: 44 × 34,
//!   radius 10, a 16 px box (`text.dim`) and how many tasks are open
//!   (Martian Mono 11 px), lit `0.06` under the pointer and `0.08` while
//!   the popover shows; a 150 ms hover or a click opens it.
//!
//! As tall as what it shows, one pixel taking no pointer when nothing
//! shows (no board set and no local task). While the form switches it
//! holds both forms, which cross-fade as the other groups do.

use std::{
    collections::HashMap,
    sync::{Mutex, PoisonError},
    time::{Duration, Instant},
};

use hocus_a11y::{Node, Role};
use hocus_link::{EDGE, Form, TASKS_NAMESPACE};
use iced::{
    Color, Point, Rectangle, Renderer, Size, Vector, keyboard, mouse,
    widget::{
        canvas::{self, Frame, Geometry, Path, Stroke, gradient},
        text::Alignment,
    },
    window,
};
use iced_exwlshell::reexport::{
    Anchor, KeyboardInteractivity, Layer, NewLayerShellSettings, OutputOption,
};

use super::{At, By, GROUP_LINES, Key, Lines, Look, Words};
use crate::theme::Ink;
use crate::{
    Message,
    clock::motion::bezier,
    field::{self, view::Style},
    levels::draw::{DIM, FAINT, HOVER, MANROPE, MANROPE_BOLD, OPEN, TEXT, faded, rgb},
    popover::{self, Item, Pressed, kit},
    ui::{
        items::{Control, Controls, Items},
        spring::{LAND, LIFT, PX, RAISE_UP, Raise, SCALE, SETTLE, Spring},
    },
};
use hocus_day::due::Said;

/// The surfaces' widths: the bar inside its rim.
const FULL_WIDTH: u32 = 194;
const MINI_WIDTH: u32 = 54;
/// Around what it draws: the keyboard's ring, 2 px out and 3 px wide.
const ROOM: f32 = 5.0;
/// The group's sides on the surface: the bar's 12 px padding, less its
/// rim; its width, the bar's inside.
const SIDE: f32 = 11.0;
pub const WIDTH: f32 = 172.0;

/// The header: 18 px; its label, spaced 0.1 em.
const HEADER: f32 = 18.0;
const LABEL: f32 = 11.5;
const LABEL_SPACING: f32 = 0.1 * LABEL;
/// The `+`: 22 × 18, radius 6, 4 px past the group's right; its plus
/// 14 px.
const ADD: Size = Size::new(22.0, 18.0);
const ADD_OUT: f32 = 4.0;
const ADD_RADIUS: f32 = 6.0;
const PLUS: f32 = 14.0;
/// A task's line: 22 px; its box's button 22 × 22, 4 px past the group's
/// left, radius 6; the box 14 px, radius 4, its border 1.5 px; the title
/// 4 px after the button, 13 px, on 3 rows at most, 18 px apart (13 px
/// at the kit's line height), each past the first making the line taller.
pub const LINE: f32 = 22.0;
const TITLE_ROWS: usize = 3;
pub const TITLE_ROW: f32 = 18.0;
const BUTTON: f32 = 22.0;
const BUTTON_OUT: f32 = 4.0;
const BUTTON_RADIUS: f32 = 6.0;
pub const BOX: f32 = 14.0;
const BOX_RADIUS: f32 = 4.0;
const BOX_BORDER: f32 = 1.5;
const TITLE_GAP: f32 = 4.0;
const TITLE: f32 = 13.0;
/// "Pas enregistré": 12 px, peach.
const UNSAVED: f32 = 12.0;
pub const UNSAVED_INK: Ink = Ink::Dark(rgb(0xF7A77A));
/// "+ N autres": 20 px, 12.5 px, a button 6 px past its text each side.
/// A refused move's label (#1003): amber, over a fade of the glass.
pub const UNMOVED_INK: Ink = Ink::Dark(rgb(0xF5C46E));
/// A late task's due date (#1015, spec §3.3): the same amber.
pub const DUE_LATE_INK: Ink = Ink::Dark(rgb(0xF5C46E));
const UNMOVED_PAD: f32 = 3.0;
const UNMOVED_FADE: f32 = 24.0;
const UNMOVED_GLASS: f32 = 0.92;
/// A line taken by the hand: its glass and its rim.
const LIFTED_FILL: Ink = Ink::Dark(Color::from_rgba8(255, 255, 255, 0.10));
const LIFTED_RIM: Ink = Ink::Dark(Color::from_rgba8(255, 255, 255, 0.18));
const MORE: f32 = 20.0;
const MORE_TEXT: f32 = 12.5;
const MORE_OUT: f32 = 6.0;
/// The field: 26 px, 2 px above and under, radius 7, 8 px in.
const FIELD: f32 = 26.0;
const FIELD_MARGIN: f32 = 2.0;
const FIELD_RADIUS: f32 = 7.0;
const FIELD_PAD: f32 = 8.0;
/// The mini item: 44 × 34, radius 10; its box 16 px, 5 px before the
/// count (Martian Mono 11 px).
const MINI: Size = Size::new(44.0, 34.0);
const MINI_RADIUS: f32 = 10.0;
const MINI_ICON: f32 = 16.0;
const MINI_GAP: f32 = 5.0;
const MINI_TEXT: f32 = 11.0;
const MONO: iced::Font = iced::Font::with_name("Martian Mono");

const BORDER: Ink = Ink::Dark(Color::from_rgba8(255, 255, 255, 0.38));
pub const TICKED: Ink = Ink::Accent(1.0);
const CHECK: Ink = Ink::Dark(rgb(0x0B1020));
pub const FIELD_FILL: Ink = Ink::Dark(Color::from_rgba8(255, 255, 255, 0.06));
pub const FIELD_BORDER: Ink = Ink::Accent(0.65);
/// A title's tooltip, after resting this long on it.
const TIP: Duration = Duration::from_millis(600);
/// A line dropped on "+ N autres" shrinks into it: to 0.6 and out in
/// 180 ms.
const SENT: Duration = Duration::from_millis(180);
const SENT_SCALE: f32 = 0.6;
/// "+ N autres" takes a line held within 6 px of it.
const MORE_REACH: f32 = 6.0;
/// The line's close, `ease-in`.
const EASE_IN: (f32, f32, f32, f32) = (0.42, 0.0, 1.0, 1.0);

// --- The group laid out ----------------------------------------------------------------

/// A line of the group, laid out from the group's top.
#[derive(Debug, Clone, PartialEq)]
struct Row {
    key: Key,
    look: Look,
    /// Its title, and as shown: wrapped onto 3 rows at most, cut with an
    /// ellipsis past them (`cut`).
    title: String,
    shown: Vec<String>,
    cut: bool,
    /// Its due date at its first row's right, only when late, today or
    /// tomorrow (spec §3.3: the group's lines keep their room for titles).
    due: Option<Said>,
    /// The agent working on it, its panda before the due date (spec
    /// #1003 §4.2).
    agent: Option<Box<super::agents::OnIt>>,
    top: f32,
    /// Its height now (less while it closes), and at rest.
    height: f32,
    full: f32,
    alpha: f32,
}

/// What the group shows, from its top.
#[derive(Debug, Clone, PartialEq, Default)]
struct Laid {
    /// 0: nothing shows.
    height: f32,
    /// The field, as tall as its text's rows.
    field: Option<Rectangle>,
    rows: Vec<Row>,
    /// "Rien à faire."'s middle.
    empty: Option<f32>,
    more: Option<(String, Rectangle)>,
    /// The mini item's count (none: no item).
    mini: Option<usize>,
    /// Day.1's first-run card, in the group's place (full form).
    card: Option<crate::setup::card::Card>,
}

/// The group's `+`, from the group's top left.
fn add_rect() -> Rectangle {
    Rectangle::new(Point::new(WIDTH + ADD_OUT - ADD.width, 0.0), ADD)
}

/// The header's button (#1043): its spaced label, 6 px past it each
/// side as "+ N autres", the header's 18 px.
fn header_rect(words: Words) -> Rectangle {
    let label: f32 = words
        .header()
        .chars()
        .map(|ch| kit::measure(&ch.to_string(), LABEL, MANROPE_BOLD) + LABEL_SPACING)
        .sum();
    Rectangle::new(
        Point::new(-MORE_OUT, 0.0),
        Size::new((label - LABEL_SPACING).max(0.0) + 2.0 * MORE_OUT, HEADER),
    )
}

/// A line's box's button, its line from `top`.
fn button_rect(top: f32) -> Rectangle {
    Rectangle::new(
        Point::new(-BUTTON_OUT, top + (LINE - BUTTON) / 2.0),
        Size::new(BUTTON, BUTTON),
    )
}

/// Where a line's title starts.
fn title_x() -> f32 {
    -BUTTON_OUT + BUTTON + TITLE_GAP
}

/// The room across for a line's title.
fn title_room() -> f32 {
    WIDTH - title_x()
}

/// `title` in rows that fit `room` as `width` measures them (between
/// words, a word too long broken where it must), `most` of them at most
/// (none: all): the last then ends with an ellipsis. And whether it was
/// cut so.
pub fn title_rows(
    title: &str,
    room: f32,
    first: f32,
    most: Option<usize>,
    width: impl Fn(&str) -> f32,
) -> (Vec<String>, bool) {
    let ranges = wrap_beside(title, room, first, &width);
    let shown = |r: &std::ops::Range<usize>| title[r.clone()].to_owned();
    let most = match most {
        Some(most) if ranges.len() > most.max(1) => most.max(1),
        _ => return (ranges.iter().map(shown).collect(), false),
    };
    let mut rows: Vec<String> = ranges[..most - 1].iter().map(shown).collect();
    // The last row shown, shortened until its ellipsis fits after it.
    let mut last: Vec<char> = title[ranges[most - 1].clone()].chars().collect();
    let ended = loop {
        let said = last.iter().collect::<String>().trim_end().to_owned() + "…";
        if last.is_empty() || width(&said) <= room {
            break said;
        }
        last.pop();
    };
    rows.push(ended);
    (rows, true)
}

/// `title` wrapped onto rows `room` across, its first `first` across (a
/// due date beside it, #1015).
fn wrap_beside(
    title: &str,
    room: f32,
    first: f32,
    width: &impl Fn(&str) -> f32,
) -> Vec<std::ops::Range<usize>> {
    let all = field::view::wrap(title, room, width);
    if first >= room || all.is_empty() {
        return all;
    }
    let head = field::view::wrap(title, first, width);
    let Some(one) = head.first().cloned() else {
        return all;
    };
    let rest = &title[one.end..];
    let skip = rest.len() - rest.trim_start().len();
    let from = one.end + skip;
    let mut rows = vec![one];
    if from < title.len() {
        rows.extend(
            field::view::wrap(&title[from..], room, width)
                .into_iter()
                .map(|r| r.start + from..r.end + from),
        );
    }
    rows
}

/// A due date's words in the group: Martian Mono 11 px, 8 px from the
/// title.
const DUE_TEXT: f32 = 11.0;
const DUE_GAP: f32 = 8.0;
/// A task's agent's panda at its first row's right, before the due date:
/// 24 px as in the popover (the maintainer, 2026-12-16; spec #1003 §4.2
/// said 20), 6 px from the title, centred on the 22 px line.
const PANDA: f32 = 24.0;
const PANDA_GAP: f32 = 6.0;

/// Where row `row`'s agent's panda is in the group, if it has one.
fn panda_rect(row: &Row) -> Option<Rectangle> {
    row.agent.as_ref()?;
    let due = row.due.map_or(0.0, |d| due_width(d) + DUE_GAP);
    Some(Rectangle::new(
        Point::new(WIDTH - due - PANDA, row.top + (LINE - PANDA) / 2.0),
        Size::new(PANDA, PANDA),
    ))
}

/// What of `line`'s due date the group shows: late, today, tomorrow.
fn bar_due(line: &super::Line) -> Option<Said> {
    line.due.filter(|d| d.in_bar() && !line.look.ticked())
}

fn due_words(said: Said) -> String {
    super::Words::new(crate::clock::time::Lang::of_messages()).due(said)
}

fn due_width(said: Said) -> f32 {
    kit::measure(&due_words(said), DUE_TEXT, MONO)
}

/// A line's height for its title's `rows`: 22 px, 18 more a row past the
/// first.
fn line_height(rows: usize) -> f32 {
    LINE + rows.saturating_sub(1) as f32 * TITLE_ROW
}

/// The group's field's text: 13 px, wrapped onto 5 rows at most.
fn field_style() -> Style {
    Style::wrapped(TITLE, MANROPE, super::FIELD_ROWS)
}

/// The group's field's height if it is open on bar `bar`: 26 px for its
/// first row, a row more for each other in view.
fn field_height(bar: &str) -> Option<f32> {
    let style = field_style();
    super::field_height(&At::Group(bar.to_owned()), WIDTH - 2.0 * FIELD_PAD, style)
        .map(|text| FIELD + (text - style.line).max(0.0))
}

/// `lines` laid out, and the field if open on `bar`'s group (`field` px
/// tall), wrapped and cut with `width`.
fn lay_out(
    lines: &Lines,
    field: Option<f32>,
    most: usize,
    words: Words,
    width: impl Fn(&str, f32) -> f32,
    card: Option<crate::setup::card::Card>,
) -> Laid {
    if let Some(card) = card {
        return Laid {
            height: card.height,
            mini: lines.shows.then(|| lines.open()),
            card: Some(card),
            ..Laid::default()
        };
    }
    if !lines.shows {
        return Laid::default();
    }
    let mut y = HEADER;
    let field = field.map(|height| {
        let rect = Rectangle::new(Point::new(0.0, y + FIELD_MARGIN), Size::new(WIDTH, height));
        y += height + 2.0 * FIELD_MARGIN;
        rect
    });
    let room = title_room();
    // The lines that stay, at most `most`, with those going among them;
    // one coming in under them fades in as they close.
    let going: Vec<f32> = lines.lines.iter().filter_map(|l| l.going).collect();
    let closing = going
        .iter()
        .copied()
        .map(|t| bezier(EASE_IN, t))
        .fold(0.0_f32, f32::max);
    let mut rows = Vec::new();
    let mut staying = 0;
    for line in &lines.lines {
        let goes = line.going.is_some();
        // A deletion held shows in the popover only, where it is undone.
        if line.look == Look::Deleted || (!goes && staying == most) {
            continue;
        }
        let due = bar_due(line);
        let agent = super::agents::on_it(&line.key).map(Box::new);
        let first = room
            - due.map_or(0.0, |d| due_width(d) + DUE_GAP)
            - mark_room(&line.key)
            - agent.as_ref().map_or(0.0, |_| PANDA + PANDA_GAP);
        let (shown, cut) = title_rows(&line.title, room, first, Some(TITLE_ROWS), |t| {
            width(t, TITLE)
        });
        let full = line_height(shown.len());
        let (height, alpha) = match line.going {
            Some(t) => {
                let t = bezier(EASE_IN, t);
                (full * (1.0 - t), 1.0 - t)
            }
            None if staying + going.len() >= most => (full, closing.max(0.0)),
            None => (full, 1.0),
        };
        // One coming in shows as the others close: fully once they did.
        let alpha = if going.is_empty() { 1.0 } else { alpha };
        if !goes {
            staying += 1;
        }
        rows.push(Row {
            key: line.key.clone(),
            look: line.look,
            title: line.title.clone(),
            shown,
            cut,
            due,
            agent,
            top: y,
            height,
            full,
            alpha,
        });
        y += height;
    }
    let rest = lines
        .lines
        .iter()
        .filter(|l| l.going.is_none())
        .count()
        .saturating_sub(most);
    // Nothing to do (not every line gone into "+ N" on a short bar).
    let mut empty = None;
    if rows.is_empty() && field.is_none() && rest == 0 {
        empty = Some(y + LINE / 2.0);
        y += LINE;
    }
    let more = (rest > 0).then(|| {
        let said = words.more(rest);
        let w = width(&said, MORE_TEXT);
        let rect = Rectangle::new(
            Point::new(-MORE_OUT, y),
            Size::new(w + 2.0 * MORE_OUT, MORE),
        );
        y += MORE;
        (said, rect)
    });
    Laid {
        height: y,
        field,
        rows,
        empty,
        more,
        mini: Some(lines.open()),
        card: None,
    }
}

/// The group's height at rest for `laid`: the lines going count until
/// they went.
fn resting_height(laid: &Laid) -> f32 {
    if laid.height <= 0.0 {
        return 0.0;
    }
    laid.height + laid.rows.iter().map(|r| r.full - r.height).sum::<f32>()
}

/// The least the group takes once its lines gave way (`laid` laid out
/// with them): its header, the field if open, and its last line, "+ N"
/// (or "Rien à faire."); Day.1's card, all of it.
fn least_of(laid: &Laid) -> f32 {
    if laid.card.is_some() || laid.height <= 0.0 {
        return laid.height;
    }
    let field = laid.field.map_or(0.0, |f| f.height + 2.0 * FIELD_MARGIN);
    let last = if laid.empty.is_some() {
        LINE
    } else if !laid.rows.is_empty() || laid.more.is_some() {
        MORE
    } else {
        0.0
    };
    HEADER + field + last
}

/// How many of the open tasks' lines, `heights` tall from the first,
/// show in `room` (the field over them if open, `field` px tall), at most
/// 3: all of them when they fit, else as many as fit over "+ N", none at
/// the least. The to-do list gives way after Today (§4,
/// `crate::column`).
pub fn lines_that_fit(heights: &[f32], field: Option<f32>, room: f32) -> usize {
    let head = HEADER + field.map_or(0.0, |h| h + 2.0 * FIELD_MARGIN);
    if heights.len() <= GROUP_LINES && head + heights.iter().sum::<f32>() <= room {
        return GROUP_LINES;
    }
    let mut taken = head + MORE;
    let mut fit = 0;
    for height in heights.iter().take(GROUP_LINES) {
        taken += height;
        if taken > room {
            break;
        }
        fit += 1;
    }
    fit
}

// --- Where the surface goes ------------------------------------------------------------

/// Bar `bar`'s group's top under the bar's, in its column (full form):
/// under Today, or where it would be.
fn group_top(bar: &str) -> f32 {
    crate::column::top(bar, Form::Full, crate::column::Part::Tasks)
}

/// Bar `bar`'s mini item's top under the bar's, in its column.
fn item_top(bar: &str) -> f32 {
    crate::column::top(bar, Form::Mini, crate::column::Part::Tasks)
}

/// Bar `bar`'s group's top as last placed.
pub fn full_top(bar: &str) -> f32 {
    places(|places| places.get(bar).map(|p| p.top)).unwrap_or_else(|| group_top(bar))
}

/// Bar `bar`'s mini item's top as last placed.
fn mini_top(bar: &str) -> f32 {
    places(|places| places.get(bar).map(|p| p.mini_top)).unwrap_or_else(|| item_top(bar))
}

/// The height bar `bar`'s group (the full form) or item (the mini) takes,
/// as last laid out: 0 when nothing shows.
pub fn height(bar: &str, form: Form) -> f32 {
    places(|places| {
        places.get(bar).map_or(0.0, |p| match form {
            Form::Full => p.heights.full,
            Form::Mini if p.heights.mini => MINI.height,
            Form::Mini => 0.0,
        })
    })
}

/// The least bar `bar`'s group takes in the full form, its lines gone
/// into "+ N": 0 when it does not show.
pub fn least(bar: &str) -> f32 {
    places(|places| places.get(bar).map_or(0.0, |p| p.heights.least))
}

/// A layer surface's margins: top, right, bottom, left.
type Margin = (i32, i32, i32, i32);

#[derive(Debug, Clone, Copy)]
struct Place {
    id: window::Id,
    form: Form,
    switching: bool,
    asked: ((u32, u32), Margin),
    input: Option<bool>,
    /// What its group last laid out took (its field is its own).
    heights: Heights,
    /// The full form's group's top under the bar's, and the mini item's.
    top: f32,
    mini_top: f32,
    /// How many lines its group last showed at most, for its room.
    most: usize,
}

/// The group's heights as last laid out: the full form's, the least it
/// takes once its lines gave way, and whether the mini item shows.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
struct Heights {
    full: f32,
    least: f32,
    mini: bool,
}

static PLACES: Mutex<Option<HashMap<String, Place>>> = Mutex::new(None);
/// Each bar's lines as drawn, from the top: what its `Task(slot)` items
/// are.
static SLOTS: Mutex<Option<HashMap<String, Vec<Key>>>> = Mutex::new(None);

fn places<T>(with: impl FnOnce(&mut HashMap<String, Place>) -> T) -> T {
    let mut places = PLACES.lock().unwrap_or_else(PoisonError::into_inner);
    with(places.get_or_insert_with(HashMap::new))
}

/// The surface's top under the bar's and its size, in `form`, for a
/// group `h` tall, its top `top` and the mini item's `mini_top`.
fn placement(
    form: Form,
    switching: bool,
    h: Heights,
    top: f32,
    mini_top: f32,
) -> (f32, (u32, u32)) {
    let tall = |height: f32| (height + 2.0 * ROOM).ceil() as u32;
    let full = (top, h.full);
    let mini = (mini_top, if h.mini { MINI.height } else { 0.0 });
    match (switching, form) {
        (false, Form::Full) if full.1 > 0.0 => (full.0 - ROOM, (FULL_WIDTH, tall(full.1))),
        (false, Form::Full) => (full.0 - ROOM, (FULL_WIDTH, 1)),
        (false, Form::Mini) if mini.1 > 0.0 => (mini.0 - ROOM, (MINI_WIDTH, tall(mini.1))),
        (false, Form::Mini) => (mini.0 - ROOM, (MINI_WIDTH, 1)),
        (true, _) if full.1 <= 0.0 && mini.1 <= 0.0 => (full.0 - ROOM, (FULL_WIDTH, 1)),
        (true, _) => {
            let top = full.0.min(mini.0);
            let bottom = (full.0 + full.1).max(mini.0 + mini.1);
            (top - ROOM, (FULL_WIDTH, tall(bottom - top)))
        }
    }
}

fn margin(top: f32) -> Margin {
    (EDGE + top.round() as i32, EDGE + 1, 0, 0)
}

/// The to-do list of bar `bar` in `form`, on `output`: its surface's id,
/// and what opens it.
pub fn open(bar: &str, form: Form, output: OutputOption) -> (window::Id, Vec<Message>) {
    let id = window::Id::unique();
    let (group, item) = (group_top(bar), item_top(bar));
    let (top, size) = placement(form, false, Heights::default(), group, item);
    let margin = margin(top);
    places(|places| {
        places.insert(
            bar.to_owned(),
            Place {
                heights: Heights::default(),
                top: group,
                mini_top: item,
                most: GROUP_LINES,
                id,
                form,
                switching: false,
                asked: (size, margin),
                input: None,
            },
        )
    });
    let settings = NewLayerShellSettings {
        size: crate::layer::size(size),
        layer: Layer::Top,
        anchor: crate::side::anchor(Anchor::Right | Anchor::Top),
        exclusive_zone: Some(0),
        margin: Some(crate::layer::margin(crate::side::margin(margin))),
        keyboard_interactivity: KeyboardInteractivity::None,
        output_option: output,
        blur_option: iced_exwlshell::reexport::BlurOption::None,
        events_transparent: false,
        namespace: Some(TASKS_NAMESPACE.to_owned()),
    };
    crate::side::opened(id);
    (id, vec![crate::layer::open(id, settings)])
}

/// Its surface on bar `bar`.
pub fn surface(bar: &str) -> Option<window::Id> {
    places(|places| places.get(bar).map(|p| p.id))
}

/// What line `slot` of bar `bar`'s group is.
pub fn slot(bar: &str, slot: u8) -> Option<Key> {
    let slots = SLOTS.lock().unwrap_or_else(PoisonError::into_inner);
    slots.as_ref()?.get(bar)?.get(usize::from(slot)).cloned()
}

fn refit(place: &mut Place) -> Option<((u32, u32), Margin)> {
    let (top, size) = placement(
        place.form,
        place.switching,
        place.heights,
        place.top,
        place.mini_top,
    );
    let margin = margin(top);
    if place.asked == (size, margin) {
        return None;
    }
    place.asked = (size, margin);
    Some((size, margin))
}

/// Bar `bar` is in `form`, switching or not: its surface's new size and
/// margins, if they change. The field closes as the form changes.
pub fn form(bar: &str, form: Form, switching: bool) -> Vec<Message> {
    let (top, item) = (group_top(bar), item_top(bar));
    let changed = places(|places| {
        let place = places.get_mut(bar)?;
        place.top = top;
        place.mini_top = item;
        let changed = place.form != form || place.switching != switching;
        place.form = form;
        place.switching = switching;
        Some((changed, place.id, refit(place)))
    });
    let Some((changed, id, fitted)) = changed else {
        return Vec::new();
    };
    if changed {
        super::close_field_at(&At::Group(bar.to_owned()), "the bar's form changed");
    }
    fitted
        .map(|(size, margin)| {
            vec![
                crate::layer::resize(id, size),
                Some(crate::layer::moved(id, crate::side::moved(id, margin))),
            ]
            .into_iter()
            .flatten()
            .collect()
        })
        .unwrap_or_default()
}

/// The groups above moved, or this one's height changed: every bar's
/// surface to its place in the column.
pub fn moved() {
    // The column's tops read first: not under this lock.
    let bars: Vec<String> = places(|places| places.keys().cloned().collect());
    let tops: Vec<(String, f32, f32)> = bars
        .into_iter()
        .map(|b| (group_top(&b), item_top(&b), b))
        .map(|(t, m, b)| (b, t, m))
        .collect();
    let mut effects: Vec<popover::Effect> = places(|places| {
        tops.iter()
            .filter_map(|(bar, top, item)| {
                let place = places.get_mut(bar)?;
                place.top = *top;
                place.mini_top = *item;
                let (size, margin) = refit(place)?;
                Some(popover::Effect::Resize {
                    id: place.id,
                    size,
                    margin: Some(margin),
                })
            })
            .collect()
    });
    if !effects.is_empty() {
        // Drawn again where it goes: on the CPU its backdrop is the bar's
        // colour there.
        effects.push(popover::Effect::Wake(TASKS_NAMESPACE));
        popover::send(effects);
    }
}

/// Bar `bar`'s room for its lines now (the field counted, as tall as its
/// text), as many as fit: what its group lays out at most.
fn most_for(bar: &str, lines: &Lines) -> usize {
    // One past the most tells whether "+ N" shows.
    let heights: Vec<f32> = lines
        .lines
        .iter()
        .filter(|l| l.going.is_none() && l.look != Look::Deleted)
        .take(GROUP_LINES + 1)
        .map(|l| {
            let first = title_room()
                - bar_due(l).map_or(0.0, |d| due_width(d) + DUE_GAP)
                - mark_room(&l.key);
            let (rows, _) = title_rows(&l.title, title_room(), first, Some(TITLE_ROWS), |t| {
                kit::measure(t, TITLE, MANROPE)
            });
            line_height(rows.len())
        })
        .collect();
    let room = crate::column::room(bar, crate::column::Part::Tasks);
    lines_that_fit(&heights, field_height(bar), room)
}

/// The column's room changed: the groups whose lines it changes draw
/// again (laid out as they draw).
pub fn fit_lines() {
    let bars: Vec<String> = places(|places| places.keys().cloned().collect());
    if bars.is_empty() {
        return;
    }
    let most: Vec<(String, usize)> = bars
        .into_iter()
        .map(|bar| {
            let lines = super::lines_at(&At::Group(bar.clone()));
            let most = most_for(&bar, &lines);
            (bar, most)
        })
        .collect();
    let changed = places(|places| {
        most.iter()
            .any(|(bar, most)| places.get(bar).is_some_and(|p| p.most != *most))
    });
    if changed {
        popover::send(vec![popover::Effect::Wake(TASKS_NAMESPACE)]);
    }
}

/// Bar `bar` went.
pub fn forget(bar: &str) {
    places(|places| places.remove(bar));
    if let Some(slots) = SLOTS
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .as_mut()
    {
        slots.remove(bar);
    }
}

/// Bar `bar`'s surface takes the pointer (`takes`), or lets it through.
fn takes_pointer(bar: &str, takes: bool) {
    let id = places(|places| {
        let place = places.get_mut(bar)?;
        if place.input == Some(takes) {
            return None;
        }
        place.input = Some(takes);
        Some(place.id)
    });
    if let Some(id) = id {
        popover::send(vec![popover::Effect::Input { id, takes }]);
    }
}

/// The surface's top under the bar's, as last asked for.
fn top_of(bar: &str) -> f32 {
    places(|places| places.get(bar).map(|p| (p.asked.1.0 - EDGE) as f32))
        .unwrap_or_else(|| group_top(bar) - ROOM)
}

// --- Drawing ---------------------------------------------------------------------------

/// A box in its button at `button`: ticked or not, the button lit under
/// the pointer.
pub fn tick_box(f: &mut Frame, button: Rectangle, ticked: bool, lit: bool, alpha: f32) {
    if lit {
        f.fill(
            &kit::rounded(button, BUTTON_RADIUS),
            faded(HOVER.get(), alpha),
        );
    }
    let centre = button.center();
    let rect = Rectangle::new(
        Point::new(centre.x - BOX / 2.0, centre.y - BOX / 2.0),
        Size::new(BOX, BOX),
    );
    if ticked {
        f.fill(&kit::rounded(rect, BOX_RADIUS), faded(TICKED.get(), alpha));
        // The mockup's check, 10 px of its 24-unit box.
        let unit = 10.0 / 24.0;
        let at = |x: f32, y: f32| Point::new(centre.x - 5.0 + x * unit, centre.y - 5.0 + y * unit);
        let check = Path::new(|p| {
            p.move_to(at(5.0, 12.5));
            p.line_to(at(10.0, 17.5));
            p.line_to(at(19.0, 7.5));
        });
        f.stroke(
            &check,
            Stroke {
                width: 3.4 * unit,
                line_cap: canvas::LineCap::Round,
                line_join: canvas::LineJoin::Round,
                ..Stroke::default().with_color(faded(CHECK.get(), alpha))
            },
        );
    } else {
        let inset = BOX_BORDER / 2.0;
        let border = Rectangle::new(
            Point::new(rect.x + inset, rect.y + inset),
            Size::new(BOX - BOX_BORDER, BOX - BOX_BORDER),
        );
        f.stroke(
            &kit::rounded(border, BOX_RADIUS - inset),
            Stroke::default()
                .with_color(faded(BORDER.get(), alpha))
                .with_width(BOX_BORDER),
        );
    }
}

/// The `+` at `rect`, lit under the pointer: a 14 px plus.
/// The agents' violet (mcp.md "What shows"), and its tint on a line an
/// agent touched.
pub const AGENT: Color = Color::from_rgb8(0xB6, 0x9C, 0xFF);
const TINTED: Color = Color::from_rgba8(0xB6, 0x9C, 0xFF, 0.20);
/// An agent's mark: its initial on violet, round.
pub const MARK: f32 = 14.0;

/// The room an agent's mark takes on its line's first row: the title
/// wraps after it (spec §6.6).
pub fn mark_room(key: &Key) -> f32 {
    if super::agents::mark(key).is_some() {
        MARK + 4.0
    } else {
        0.0
    }
}

/// Row `i` of a title whose first row starts `first` px in from `left`:
/// the others start at `left`, under the mark.
pub fn row_at(first: Point, left: f32, i: usize) -> Point {
    let x = if i == 0 { first.x } else { left };
    Point::new(x, first.y + i as f32 * TITLE_ROW)
}

/// A box ticked by an agent: filled in violet.
pub fn agent_tick(f: &mut Frame, button: Rectangle, alpha: f32) {
    let centre = button.center();
    let rect = Rectangle::new(
        Point::new(centre.x - BOX / 2.0, centre.y - BOX / 2.0),
        Size::new(BOX, BOX),
    );
    f.fill(&kit::rounded(rect, BOX_RADIUS), faded(AGENT, alpha));
    let unit = 10.0 / 24.0;
    let at = |x: f32, y: f32| Point::new(centre.x - 5.0 + x * unit, centre.y - 5.0 + y * unit);
    let check = Path::new(|p| {
        p.move_to(at(5.0, 12.5));
        p.line_to(at(10.0, 17.5));
        p.line_to(at(19.0, 7.5));
    });
    f.stroke(
        &check,
        Stroke::default()
            .with_width(1.6)
            .with_color(faded(Color::from_rgb8(0x1B, 0x14, 0x2E), alpha)),
    );
}

/// An agent's mark, centred on `centre`.
pub fn agent_mark(f: &mut Frame, mark: &super::agents::Mark, centre: Point, alpha: f32) {
    f.fill(&Path::circle(centre, MARK / 2.0), faded(AGENT, alpha));
    f.fill_text(kit::text(
        mark.initial(),
        centre,
        9.0,
        faded(Color::from_rgb8(0x1B, 0x14, 0x2E), alpha),
        Alignment::Center,
    ));
}

pub fn plus(f: &mut Frame, rect: Rectangle, lit: bool, alpha: f32) {
    if lit {
        crate::theme::hover(
            f,
            &kit::rounded(rect, ADD_RADIUS),
            faded(HOVER.get(), alpha),
        );
    }
    let c = rect.center();
    let unit = PLUS / 24.0;
    let arm = 7.0 * unit;
    let cross = Path::new(|p| {
        p.move_to(Point::new(c.x, c.y - arm));
        p.line_to(Point::new(c.x, c.y + arm));
        p.move_to(Point::new(c.x - arm, c.y));
        p.line_to(Point::new(c.x + arm, c.y));
    });
    f.stroke(
        &cross,
        Stroke {
            width: 2.2 * unit,
            line_cap: canvas::LineCap::Round,
            ..Stroke::default().with_color(faded(DIM.get(), alpha))
        },
    );
}

/// A title at `at` (its line's middle), `size` px: struck through and
/// faint when ticked.
pub fn title(f: &mut Frame, said: &str, at: Point, size: f32, ticked: bool, alpha: f32) {
    let colour = if ticked { FAINT } else { TEXT };
    f.fill_text(kit::text(
        said.to_owned(),
        at,
        size,
        faded(colour.get(), alpha),
        Alignment::Left,
    ));
    if ticked {
        let width = kit::measure(said, size, MANROPE);
        f.fill_rectangle(
            Point::new(at.x, (at.y + 0.5).floor()),
            Size::new(width, 1.0),
            faded(FAINT.get(), alpha),
        );
    }
}

/// "Pas enregistré" in a title's place.
pub fn unsaved(f: &mut Frame, words: Words, at: Point, alpha: f32) {
    f.fill_text(kit::text(
        words.unsaved().to_owned(),
        at,
        UNSAVED,
        faded(UNSAVED_INK.get(), alpha),
        Alignment::Left,
    ));
}

/// A refused move's amber "Pas enregistré" (#1003, spec §2.3) at its
/// line's top right (`right`: the line's right and top), `size` px, over
/// a fade of the glass: the title stays under it.
pub fn unmoved(f: &mut Frame, words: Words, right: Point, size: f32, alpha: f32) {
    let said = words.unsaved();
    let width = kit::measure(said, size, MANROPE) + 2.0 * UNMOVED_PAD;
    let height = size + 2.0 * UNMOVED_PAD;
    let left = right.x - width - UNMOVED_FADE;
    let glass = crate::theme::Ink::Token(|t| t.popover_bottom).get();
    let fade = gradient::Linear::new(
        Point::new(left, right.y),
        Point::new(left + UNMOVED_FADE, right.y),
    )
    .add_stop(0.0, Color { a: 0.0, ..glass })
    .add_stop(1.0, faded(glass, alpha * UNMOVED_GLASS));
    f.fill_rectangle(
        Point::new(left, right.y),
        Size::new(UNMOVED_FADE, height),
        fade,
    );
    f.fill_rectangle(
        Point::new(left + UNMOVED_FADE, right.y),
        Size::new(width, height),
        faded(glass, alpha * UNMOVED_GLASS),
    );
    f.fill_text(kit::text(
        said.to_owned(),
        Point::new(right.x - UNMOVED_PAD, right.y + height / 2.0),
        size,
        faded(UNMOVED_INK.get(), alpha),
        Alignment::Right,
    ));
}

/// How a line taken by the hand shows (#1003, spec §2.1, §2.5).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Lifted {
    /// Its scale, about the pointer.
    pub scale: f32,
    /// Its shadow: down by, blurred over, how dark.
    pub shadow: (f32, f32, f32),
    pub radius: f32,
}

/// The popover's: 1.025, a shadow 0 10 28 px black 45 %.
pub const POPOVER_LIFT: Lifted = Lifted {
    scale: 1.025,
    shadow: (10.0, 28.0, 0.45),
    radius: 8.0,
};
/// The bar's: 1.03, a shadow 0 6 16 px 40 %.
pub const BAR_LIFT: Lifted = Lifted {
    scale: 1.03,
    shadow: (6.0, 16.0, 0.40),
    radius: 6.0,
};

/// A line taken by the hand at `rect`: `lift` of the way up (0 to 1, the
/// lift spring's), scaled about `about`, its glass lighter (`0.10`), an
/// 18 % rim, a shadow under it; `inside` draws its box and title.
pub fn lifted(
    f: &mut Frame,
    rect: Rectangle,
    look: Lifted,
    lift: f32,
    about: Point,
    inside: impl FnOnce(&mut Frame),
) {
    let scale = 1.0 + (look.scale - 1.0) * lift;
    f.with_save(|f| {
        f.translate(Vector::new(about.x, about.y));
        f.scale(scale);
        f.translate(Vector::new(-about.x, -about.y));
        // The shadow: rings spreading out, lighter as they go (no blur on
        // the CPU).
        let (down, blur, dark) = look.shadow;
        const RINGS: usize = 6;
        for i in 0..RINGS {
            let spread = blur / 2.0 * (i + 1) as f32 / RINGS as f32;
            let ring = Rectangle::new(
                Point::new(rect.x - spread, rect.y + down * lift - spread),
                Size::new(rect.width + 2.0 * spread, rect.height + 2.0 * spread),
            );
            // Stacked, the rings make it `dark` under the line.
            let a = dark * lift / RINGS as f32;
            f.fill(
                &kit::rounded(ring, look.radius + spread),
                Color::from_rgba(0.0, 0.0, 0.0, a),
            );
        }
        // Its glass and rim come and go with it (a line let go loses them
        // in 120 ms, spec §2.3).
        let glass = lift.clamp(0.0, 1.0);
        f.fill(
            &kit::rounded(rect, look.radius),
            faded(LIFTED_FILL.get(), glass),
        );
        f.stroke(
            &kit::rounded(rect, look.radius),
            Stroke::default()
                .with_color(faded(LIFTED_RIM.get(), glass))
                .with_width(1.0),
        );
        inside(f);
    });
}

/// The field at `rect`, open at `at`: what was typed (set in `style`,
/// `pad` px in, wrapped as tall as `rect`), its selection and its caret
/// while it holds the keyboard, else the placeholder.
pub fn field(
    f: &mut Frame,
    at: &super::At,
    rect: Rectangle,
    (style, radius, pad): (Style, f32, f32),
    words: Words,
    alpha: f32,
) {
    // Under the caret, drawn in the text's clip.
    crate::backdrop::layer(f, rect, |f| {
        f.fill(&kit::rounded(rect, radius), faded(FIELD_FILL.get(), alpha));
        let inset = 0.5;
        let rim = Rectangle::new(
            Point::new(rect.x + inset, rect.y + inset),
            Size::new(rect.width - 1.0, rect.height - 1.0),
        );
        f.stroke(
            &kit::rounded(rim, radius - inset),
            Stroke::default()
                .with_color(faded(FIELD_BORDER.get(), alpha))
                .with_width(1.0),
        );
    });
    let mut look = field::view::Look::of(faded(TEXT.get(), alpha), faded(FAINT.get(), alpha));
    look.selection = faded(look.selection, alpha);
    super::draw_field(
        at,
        f,
        field::Place {
            left: rect.x + pad,
            middle: rect.center_y(),
            width: rect.width - 2.0 * pad,
            style,
        },
        words.placeholder(),
        &look,
    );
}

/// The mini form's box: a 16 px rounded square and its check, `text.dim`.
fn mini_icon(f: &mut Frame, at: Point, alpha: f32) {
    let unit = MINI_ICON / 24.0;
    let p = |x: f32, y: f32| Point::new(at.x + x * unit, at.y + y * unit);
    let stroke = Stroke {
        width: 2.0 * unit,
        line_cap: canvas::LineCap::Round,
        line_join: canvas::LineJoin::Round,
        ..Stroke::default().with_color(faded(DIM.get(), alpha))
    };
    let square = Rectangle::new(p(4.0, 4.0), Size::new(16.0 * unit, 16.0 * unit));
    f.stroke(&kit::rounded(square, 4.0 * unit), stroke);
    let check = Path::new(|path| {
        path.move_to(p(8.5, 12.5));
        path.line_to(p(11.0, 15.0));
        path.line_to(p(15.5, 9.5));
    });
    f.stroke(&check, stroke);
}

// --- The surface -----------------------------------------------------------------------

/// The to-do list of one bar.
#[derive(Debug, Clone)]
pub struct Group {
    /// The forms to draw and their opacity (two while the bar switches).
    pub forms: Vec<(Form, f32)>,
    /// The bar's width as drawn now.
    pub bar_width: f32,
    pub words: Words,
    /// Without glass: the bar's opaque gradient behind.
    pub backdrop: Option<crate::agents::draw::Backdrop>,
    pub bar: String,
}

/// What the pointer is over, besides the items.
#[derive(Debug, Clone, PartialEq)]
enum Over {
    Item(Item),
    Field,
    /// A title cut past its 3 rows: its whole text, and where it is (the
    /// bar's frame).
    Title(String, Rectangle),
}

/// What the surface keeps between draws.
#[derive(Debug, Default)]
pub struct State {
    title: Option<String>,
    lines: Lines,
    laid: Laid,
    /// What it last said it shows.
    said: Option<String>,
    /// What the hand holds (#1003).
    grip: Grip,
    /// The rows' tops as last laid out, and the offsets of those sliding
    /// to them; "+ N autres"'s top then.
    tops: HashMap<Key, f32>,
    slides: HashMap<Key, Spring>,
    more_top: Option<f32>,
    /// The last of the tasks' slides seen.
    slide_seen: u64,
    /// The hand let go, or `Esc`: the next layout slides.
    hand: bool,
    /// A line sent into "+ N autres", as it was and since when: it
    /// shrinks into it.
    sent: Option<(Row, Instant)>,
    /// Lines let go, or refused and going back, still lifted (spec
    /// §2.3): how, and where the hand had them from their top left.
    raised: HashMap<Key, (Raise, Point)>,
}

/// What the hand holds.
#[derive(Debug, Default)]
enum Grip {
    #[default]
    Free,
    /// Pressed on line `key`'s title at `at` (the group's frame), not
    /// moved 4 px yet.
    Pressed {
        key: Key,
        at: Point,
    },
    Lifted(Lift),
}

/// A line taken by the hand, in the group's frame.
#[derive(Debug, Clone)]
struct Lift {
    row: Row,
    /// Its place among the rows as it was taken.
    from: usize,
    /// Where the hand took it, from its top left.
    grab: Point,
    /// The hand's height now; the first row's top as it was taken.
    y: f32,
    start: f32,
    /// Where it would land among the other rows.
    slot: usize,
    /// Held over "+ N autres".
    over_more: bool,
    lift: Spring,
    last: (f32, Instant),
    speed: f32,
}

impl Group {
    /// The form that shows alone (not switching): its items take the
    /// pointer.
    fn alone(&self) -> Option<Form> {
        match self.forms.as_slice() {
            [(form, _)] => Some(*form),
            _ => None,
        }
    }

    /// The group's top left on the surface.
    fn origin(&self, size: Size) -> Point {
        let left = size.width + 2.0 - self.bar_width;
        Point::new(left + SIDE, full_top(&self.bar) - top_of(&self.bar))
    }

    /// The mini item's top left on the surface, centred in the bar as
    /// wide as it is drawn.
    fn mini_origin(&self, size: Size) -> Point {
        let centre = size.width + 1.0 - self.bar_width / 2.0;
        Point::new(
            centre - MINI.width / 2.0,
            mini_top(&self.bar) - top_of(&self.bar),
        )
    }

    /// From the surface (`size`) to the bar's frame.
    fn to_bar(&self, size: Size) -> Vector {
        Vector::new(-size.width - 1.0, top_of(&self.bar))
    }

    /// Its items and where they are on the surface, in a form alone, once
    /// the surface took its size.
    fn items(&self, laid: &Laid, size: Size) -> Vec<(Item, Rectangle)> {
        let Some(form) = self.alone() else {
            return Vec::new();
        };
        if laid.height <= 0.0 {
            return Vec::new();
        }
        if form == Form::Mini {
            if laid.mini.is_none() || size.height + 0.5 < MINI.height + 2.0 * ROOM {
                return Vec::new();
            }
            return vec![(Item::Tasks, Rectangle::new(self.mini_origin(size), MINI))];
        }
        if size.height + 0.5 < resting_height(laid) + 2.0 * ROOM {
            return Vec::new();
        }
        let o = self.origin(size);
        let at = |r: Rectangle| Rectangle::new(Point::new(o.x + r.x, o.y + r.y), r.size());
        if let Some(card) = &laid.card {
            return vec![
                (Item::DayChoose, at(card.choose)),
                (Item::DayLater, at(card.later)),
            ];
        }
        // The header opens the popover, on any desktop: "Tout" is there
        // when the project's own tasks are few or none (#1043).
        let mut items = vec![
            (Item::Tasks, at(header_rect(self.words))),
            (Item::TaskAdd, at(add_rect())),
        ];
        let boxes = laid.rows.iter().filter(|r| r.acts());
        for (slot, row) in (0..=u8::MAX).zip(boxes) {
            items.push((Item::Task(slot), at(button_rect(row.top))));
            if let (Some(on), Some(rect)) = (&row.agent, panda_rect(row)) {
                items.push((Item::TaskAgent(on.id), at(rect)));
            }
        }
        if let Some((_, rect)) = &laid.more {
            items.push((Item::TasksMore, at(*rect)));
        }
        items
    }

    /// What is under `at` on the surface.
    fn over(&self, laid: &Laid, at: Point, size: Size) -> Option<(Over, Rectangle)> {
        if let Some((item, rect)) = self
            .items(laid, size)
            .into_iter()
            .find(|(_, r)| r.contains(at))
        {
            return Some((Over::Item(item), rect));
        }
        if self.alone() != Some(Form::Full) {
            return None;
        }
        let o = self.origin(size);
        let at_group = Point::new(at.x - o.x, at.y - o.y);
        if let Some(rect) = laid.field.filter(|r| r.contains(at_group)) {
            return Some((Over::Field, rect));
        }
        laid.rows.iter().filter(|r| r.cut).find_map(|row| {
            let rect = Rectangle::new(
                Point::new(title_x(), row.top),
                Size::new(WIDTH - title_x(), row.height),
            );
            rect.contains(at_group).then(|| {
                let on = Rectangle::new(Point::new(o.x + rect.x, o.y + rect.y), rect.size());
                (Over::Title(row.title.clone(), on), on)
            })
        })
    }

    /// `Alt` and an arrow, `Home` or `End` on a box holding the ring: its
    /// task moves (#1003), the ring with it while it stays in the group
    /// (sent past the third, it stays on the third box).
    fn move_by_key(&self, state: &State, pressed: &Pressed) -> bool {
        let Some(way) = super::Way::of(pressed) else {
            return false;
        };
        let slot = popover::with(|c| match c.focused_on() {
            Some((bar, Item::Task(slot))) if bar == self.bar => Some(slot),
            _ => None,
        });
        // The boxes as the lines are now, not as last laid out: keys held
        // move faster than the group draws.
        let boxes = || {
            super::lines_at(&At::Group(self.bar.clone()))
                .lines
                .into_iter()
                .filter(|l| matches!(l.key, Key::Task(_)))
                .map(|l| l.key)
        };
        let Some(key) = slot.and_then(|slot| boxes().nth(usize::from(slot))) else {
            return false;
        };
        if super::move_by_key(&key, way, &At::Group(self.bar.clone())).is_none() {
            return false;
        }
        let shown = state.laid.rows.iter().filter(|r| r.acts()).count();
        let to = boxes()
            .position(|k| k == key)
            .filter(|to| *to < shown)
            .and_then(|to| u8::try_from(to).ok());
        // Sent out of the three, the ring goes with it into "+ N autres".
        let item = match to {
            Some(to) => Item::Task(to),
            None if super::lines_at(&At::Group(self.bar.clone())).lines.len() > shown => {
                Item::TasksMore
            }
            None => return true,
        };
        popover::with(|c| c.ring_onto(&self.bar, TASKS_NAMESPACE, item));
        true
    }

    /// The rows as they show while a line is held (out of them, drawn
    /// over), the others around the room it would land in.
    fn arrange(laid: &mut Laid, grip: &Grip) {
        let Grip::Lifted(lift) = grip else {
            return;
        };
        let Some(start) = laid.rows.first().map(|r| r.top) else {
            return;
        };
        laid.rows.retain(|r| r.key != lift.row.key);
        let mut y = start;
        for (i, row) in laid.rows.iter_mut().enumerate() {
            if i == lift.slot {
                y += lift.row.full;
            }
            row.top = y;
            y += row.height;
        }
    }

    /// The rows whose tops changed since last laid out slide there, if the
    /// hand or the keys moved one in this group (a move made in the
    /// popover shows here at once, spec §2.3); one coming in rises from
    /// "+ N autres", one sent out of the three shrinks into it.
    fn slide(&self, state: &mut State, old: &Laid, motion: bool, now: Instant) {
        let slide = super::slide();
        let here = At::Group(self.bar.clone());
        let fresh = slide
            .as_ref()
            .filter(|s| s.n > state.slide_seen && s.at == here);
        let lifted = matches!(state.grip, Grip::Lifted(_));
        let sliding = motion && (lifted || state.hand || fresh.is_some());
        let mut tops = HashMap::new();
        for row in &state.laid.rows {
            let key = &row.key;
            let was = state.tops.get(key).copied().or_else(|| {
                // In from "+ N autres".
                (sliding && !state.tops.is_empty())
                    .then_some(state.more_top)
                    .flatten()
            });
            if let Some(old) = was.filter(|old| (*old - row.top).abs() > 0.01) {
                if sliding {
                    let by_keys = fresh.filter(|s| *key == Key::Task(s.task.clone()));
                    let kind = match by_keys {
                        Some(s) if s.by != By::Hand => LAND,
                        _ => SETTLE,
                    };
                    // Refused, it lifts again before it travels back.
                    let back = by_keys.is_some_and(|s| s.by == By::Back);
                    let start = if back { now + RAISE_UP } else { now };
                    let (by, speed) = state
                        .slides
                        .get(key)
                        .map_or((0.0, 0.0), |s| (s.value(now), s.velocity(now)));
                    let spring = Spring::from(old + by - row.top, speed, 0.0, kind, PX, start);
                    if back {
                        let about = Point::new(WIDTH / 2.0, row.height / 2.0);
                        state
                            .raised
                            .insert(key.clone(), (Raise::back(now, spring.rested()), about));
                    }
                    state.slides.insert(key.clone(), spring);
                } else {
                    state.slides.remove(key);
                }
            }
            tops.insert(key.clone(), row.top);
        }
        if let Grip::Lifted(lift) = &state.grip
            && let Some(top) = state.tops.get(&lift.row.key)
        {
            tops.insert(lift.row.key.clone(), *top);
        }
        // Moved out of the three by the keys: it shrinks into "+ N".
        if motion
            && let Some(s) = fresh.filter(|s| s.by == By::Keys)
            && state.laid.more.is_some()
            && !tops.contains_key(&Key::Task(s.task.clone()))
            && let Some(row) = old.rows.iter().find(|r| r.key == Key::Task(s.task.clone()))
        {
            state.sent = Some((row.clone(), now));
        }
        state
            .slides
            .retain(|key, s| tops.contains_key(key) && !s.rests(now));
        state
            .raised
            .retain(|key, (r, _)| tops.contains_key(key) && !r.rests(now));
        state.tops = tops;
        state.more_top = state.laid.more.as_ref().map(|(_, r)| r.y);
        if let Some(s) = slide {
            state.slide_seen = state.slide_seen.max(s.n);
        }
        state.hand = false;
        if state
            .sent
            .as_ref()
            .is_some_and(|(_, at)| now.saturating_duration_since(*at) >= SENT)
        {
            state.sent = None;
        }
    }

    /// Whether something it draws moves at `now`.
    fn moves(state: &State, now: Instant) -> bool {
        state.lines.moving()
            || state.slides.values().any(|s| !s.rests(now))
            || matches!(&state.grip, Grip::Lifted(l) if !l.lift.rests(now))
            || state.raised.values().any(|(r, _)| !r.rests(now))
            || (state.lines.lines.iter())
                .any(|l| super::agents::tint(&l.key).is_some_and(|t| t.goes(now)))
            || state.sent.is_some()
            || (state.laid.rows.iter())
                .any(|r| r.agent.as_ref().is_some_and(|a| a.panda.moves(now)))
    }

    /// The hand on the group, at `at` on a surface of `size`: a press on a
    /// line's title takes it, past 4 px it lifts, let go it lands; `Esc`
    /// puts it back. `Some`: taken.
    fn hand(
        &self,
        state: &mut State,
        event: &iced::Event,
        size: Size,
        at: Option<Point>,
    ) -> Option<canvas::Action<Message>> {
        if self.alone() != Some(Form::Full) {
            // The form switched under the hand: what it held is let go,
            // the lines no longer held.
            if matches!(std::mem::take(&mut state.grip), Grip::Lifted(_)) {
                super::hold(false);
            }
            return None;
        }
        let o = self.origin(size);
        let g = at.map(|at| Point::new(at.x - o.x, at.y - o.y));
        let motion = popover::with(|c| c.motion);
        let now = Instant::now();
        match event {
            // A right click on a line: the tasks' popover opens from it,
            // that line's menu open (spec §3.1).
            iced::Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Right)) => {
                let g = g?;
                let row = state.laid.rows.iter().find(|r| {
                    g.y >= r.top && g.y < r.top + r.height && g.x >= 0.0 && g.x <= WIDTH && takes(r)
                })?;
                let line = Rectangle::new(
                    Point::new(o.x, o.y + row.top) + self.to_bar(size),
                    Size::new(WIDTH, row.height),
                );
                tracing::debug!(bar = %self.bar, task = ?row.key, "a right click on a task in the bar");
                popover::tasks::menu_on_open(row.key.clone());
                popover::event(popover::Event::Open {
                    bar: self.bar.clone(),
                    item: Item::TasksMore,
                    rect: line,
                });
                Some(canvas::Action::request_redraw().and_capture())
            }
            iced::Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) => {
                let g = g?;
                let row = state.laid.rows.iter().find(|r| {
                    g.y >= r.top
                        && g.y < r.top + r.height
                        && g.x >= title_x() - TITLE_GAP
                        && g.x <= WIDTH
                        && takes(r)
                })?;
                state.grip = Grip::Pressed {
                    key: row.key.clone(),
                    at: g,
                };
                // The kit has the press too (what a press elsewhere does).
                None
            }
            iced::Event::Mouse(mouse::Event::CursorMoved { .. }) => {
                let g = g?;
                if let Grip::Pressed { key, at: from } = &state.grip {
                    if (g.x - from.x).hypot(g.y - from.y) < super::LIFT_FROM {
                        return None;
                    }
                    let from = *from;
                    let Some((index, row)) = state
                        .laid
                        .rows
                        .iter()
                        .enumerate()
                        .find(|(_, r)| r.key == *key)
                    else {
                        state.grip = Grip::Free;
                        return None;
                    };
                    tracing::debug!(bar = %self.bar, task = ?key, from = index, "a task is lifted by the hand in the bar");
                    let lift = if motion {
                        Spring::from(0.0, 0.0, 1.0, LIFT, SCALE, now)
                    } else {
                        Spring::at(1.0, SCALE, now)
                    };
                    state.grip = Grip::Lifted(Lift {
                        row: row.clone(),
                        from: index,
                        grab: Point::new(from.x, from.y - row.top),
                        y: g.y,
                        start: state.laid.rows.first().map_or(row.top, |r| r.top),
                        slot: index,
                        over_more: false,
                        lift,
                        last: (g.y, now),
                        speed: 0.0,
                    });
                    super::hold(true);
                }
                let Grip::Lifted(lift) = &mut state.grip else {
                    return None;
                };
                let dt = now.saturating_duration_since(lift.last.1).as_secs_f32();
                if dt > 0.0 {
                    lift.speed = (g.y - lift.last.0) / dt;
                }
                lift.last = (g.y, now);
                lift.y = g.y;
                let start = lift.start;
                let others: Vec<f32> = state.laid.rows.iter().map(|r| r.full).collect();
                let top = g.y - lift.grab.y - start;
                let slot =
                    super::slot_of(&others, lift.row.full, lift.slot, top + lift.row.full / 2.0);
                if slot != lift.slot {
                    tracing::debug!(bar = %self.bar, slot, "a task held in the bar makes room");
                    lift.slot = slot;
                }
                let over = state.laid.more.as_ref().is_some_and(|(_, r)| {
                    g.y >= r.y - MORE_REACH && g.y <= r.y + r.height + MORE_REACH
                });
                if over != lift.over_more {
                    tracing::debug!(bar = %self.bar, over, "a task held over \"+ N autres\"");
                    lift.over_more = over;
                }
                Some(canvas::Action::request_redraw().and_capture())
            }
            iced::Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)) => {
                match std::mem::take(&mut state.grip) {
                    Grip::Lifted(lift) => {
                        super::field_release();
                        self.land(state, lift, motion, now);
                        Some(canvas::Action::request_redraw().and_capture())
                    }
                    Grip::Pressed { .. } | Grip::Free => None,
                }
            }
            iced::Event::Keyboard(keyboard::Event::KeyPressed {
                key: keyboard::Key::Named(keyboard::key::Named::Escape),
                ..
            }) => {
                let Grip::Lifted(mut lift) = std::mem::take(&mut state.grip) else {
                    return None;
                };
                tracing::debug!(bar = %self.bar, "a task held in the bar goes back");
                lift.slot = lift.from;
                lift.over_more = false;
                lift.speed = 0.0;
                self.land(state, lift, motion, now);
                Some(canvas::Action::request_redraw().and_capture())
            }
            _ => None,
        }
    }

    /// The line held let go: into "+ N autres" (fourth), or in the room
    /// left for it; where it was taken, nothing is written.
    fn land(&self, state: &mut State, lift: Lift, motion: bool, now: Instant) {
        let key = lift.row.key.clone();
        let others = &state.laid.rows;
        let start = lift.start;
        let most: f32 = others.iter().map(|r| r.full).sum();
        let at = start + super::banded(lift.y - lift.grab.y - start, most);
        super::hold(false);
        let here = At::Group(self.bar.clone());
        if lift.over_more {
            // Fourth: right after the first task past the three.
            let shown: Vec<&Key> = others.iter().map(|r| &r.key).collect();
            let after = state
                .lines
                .lines
                .iter()
                .filter(|l| l.key != key && l.going.is_none() && l.look.open())
                .find(|l| !shown.contains(&&l.key))
                .map(|l| l.key.clone());
            let moved = after.is_some() && super::drop(&key, after.as_ref(), &here);
            tracing::debug!(bar = %self.bar, task = ?key, moved, "a task held in the bar is let go on \"+ N autres\"");
            if moved && motion {
                let mut row = lift.row.clone();
                row.top = at;
                state.sent = Some((row, now));
            }
            state.hand = true;
            return;
        }
        let slot = lift.slot.min(others.len());
        let to = start + others[..slot].iter().map(|r| r.full).sum::<f32>();
        let after = others[..slot]
            .iter()
            .rev()
            .find(|r| takes(r))
            .map(|r| r.key.clone());
        let moved = slot != lift.from && super::drop(&key, after.as_ref(), &here);
        tracing::debug!(bar = %self.bar, task = ?key, from = lift.from, to = slot, moved, "a task held in the bar is let go");
        let to = if moved { to } else { lift.row.top };
        state.hand = true;
        state.tops.insert(key.clone(), to);
        if motion {
            // Its lift and shadow go as it lands (spec §2.3).
            state
                .raised
                .insert(key.clone(), (Raise::dropped(now), lift.grab));
            state
                .slides
                .insert(key, Spring::from(at - to, lift.speed, 0.0, LAND, PX, now));
        }
    }

    /// What it shows, laid out from `lines`, `most` of them at most.
    fn lay(&self, lines: &Lines, most: usize) -> Laid {
        let field = field_height(&self.bar);
        // The mini form shows no card (Day.5's calendar carries the offer).
        let card = crate::setup::card_shows()
            && crate::column::groups().tasks
            && self.forms.iter().any(|(form, _)| *form == Form::Full);
        let card_words = crate::setup::Words::new(crate::clock::time::Lang::of_messages());
        // Measured once each: a long title's rows are measured word by
        // word, and laid out again at each draw.
        let width = |t: &str, size| kit::measure(t, size, MANROPE);
        let card = card.then(|| crate::setup::card::lay(card_words, width));
        lay_out(lines, field, most, self.words, width, card)
    }

    /// What it shows changed: said, with its boxes' names, for tests.
    fn say(&self, state: &mut State) {
        let form = self.alone();
        let laid = &state.laid;
        let rows: Vec<String> = laid
            .rows
            .iter()
            .map(|r| {
                let name = self.words.tick(&r.title, r.look.ticked());
                match r.look {
                    Look::Unsaved { .. } | Look::Unmoved => {
                        format!("{name}: {}", self.words.unsaved())
                    }
                    _ => name,
                }
            })
            .collect();
        // How many rows each title takes, "…" when cut past them; the
        // field's rows in view.
        let titles: Vec<String> = laid
            .rows
            .iter()
            .map(|r| {
                let due = r
                    .due
                    .map_or(String::new(), |d| format!(" ({})", due_words(d)));
                let agent = r
                    .agent
                    .as_ref()
                    .map_or(String::new(), |a| format!(" <{}>", a.said(self.words.lang)));
                format!(
                    "{}{}{due}{agent}",
                    r.shown.len(),
                    if r.cut { "…" } else { "" }
                )
            })
            .collect();
        let field = laid.field.map_or(0, |f| {
            1 + ((f.height - FIELD) / field_style().line).round().max(0.0) as usize
        });
        let said = format!(
            "form={} shows={} card={} add=«{}» rows=[{}] more={} empty={} count={} item=«{}» \
             titles=[{}] field_rows={}",
            form.map_or("switching", Form::name),
            laid.height > 0.0,
            laid.card.is_some(),
            self.words.add(),
            rows.join("; "),
            laid.more.as_ref().map_or("none", |(m, _)| m.as_str()),
            laid.empty.is_some(),
            laid.mini
                .map_or_else(|| "none".to_owned(), |n| n.to_string()),
            laid.mini.map(|n| self.words.count(n)).unwrap_or_default(),
            titles.join(","),
            field,
        );
        if state.said.as_ref() == Some(&said) {
            return;
        }
        tracing::debug!(bar = %self.bar, "the tasks' group shows it: {said}");
        state.said = Some(said);
    }

    fn mini(&self, f: &mut Frame, laid: &Laid, o: Point, hover: Option<Item>, alpha: f32) {
        let Some(count) = laid.mini else {
            return;
        };
        let rect = Rectangle::new(o, MINI);
        let open = popover::with(|c| c.shows(&self.bar, Item::Tasks));
        let lit = match (open, hover == Some(Item::Tasks)) {
            (true, _) => Some(OPEN),
            (false, true) => Some(HOVER),
            (false, false) => None,
        };
        if let Some(lit) = lit {
            f.fill(&kit::rounded(rect, MINI_RADIUS), faded(lit.get(), alpha));
        }
        let said = (count > 0).then(|| count.to_string());
        let text_width = said
            .as_deref()
            .map_or(0.0, |s| kit::measure(s, MINI_TEXT, MONO) + MINI_GAP);
        let left = rect.center_x() - (MINI_ICON + text_width) / 2.0;
        mini_icon(
            f,
            Point::new(left, rect.center_y() - MINI_ICON / 2.0),
            alpha,
        );
        if let Some(said) = said {
            f.fill_text(kit::text_in(
                MONO,
                kit::text(
                    said,
                    Point::new(left + MINI_ICON + MINI_GAP, rect.center_y()),
                    MINI_TEXT,
                    faded(TEXT.get(), alpha),
                    Alignment::Left,
                ),
            ));
        }
    }

    fn group(&self, f: &mut Frame, state: &State, o: Point, hover: Option<Item>, alpha: f32) {
        let laid = &state.laid;
        let now = Instant::now();
        let at = |r: Rectangle| Rectangle::new(Point::new(o.x + r.x, o.y + r.y), r.size());
        if let Some(card) = &laid.card {
            let open = popover::with(|c| c.shows(&self.bar, Item::DayChoose));
            let lit = crate::setup::card::Lit {
                choose: open || hover == Some(Item::DayChoose),
                later: hover == Some(Item::DayLater),
            };
            let words = crate::setup::Words::new(crate::clock::time::Lang::of_messages());
            crate::setup::card::draw(f, card, words, o, lit, alpha);
            return;
        }
        // The header: its button, its label, spaced, and the `+`.
        let open = popover::with(|c| c.shows(&self.bar, Item::Tasks));
        let lit = match (open, hover == Some(Item::Tasks)) {
            (true, _) => Some(OPEN),
            (false, true) => Some(HOVER),
            (false, false) => None,
        };
        if let Some(lit) = lit {
            f.fill(
                &kit::rounded(at(header_rect(self.words)), BUTTON_RADIUS),
                faded(lit.get(), alpha),
            );
        }
        let mut x = o.x;
        for ch in self.words.header().chars() {
            let ch = ch.to_string();
            f.fill_text(kit::text_in(
                MANROPE_BOLD,
                kit::text(
                    ch.clone(),
                    Point::new(x, o.y + HEADER / 2.0),
                    LABEL,
                    faded(DIM.get(), alpha),
                    Alignment::Left,
                ),
            ));
            x += kit::measure(&ch, LABEL, MANROPE_BOLD) + LABEL_SPACING;
        }
        let add = at(add_rect());
        plus(f, add, hover == Some(Item::TaskAdd), alpha);
        if let Some(rect) = laid.field {
            field(
                f,
                &At::Group(self.bar.clone()),
                at(rect),
                (field_style(), FIELD_RADIUS, FIELD_PAD),
                self.words,
                alpha,
            );
        }
        if let Some(middle) = laid.empty {
            f.fill_text(kit::text(
                self.words.nothing().to_owned(),
                Point::new(o.x, o.y + middle),
                TITLE,
                faded(FAINT.get(), alpha),
                Alignment::Left,
            ));
        }
        // The lines, clipped to each one's height: one closing or coming
        // in shows as far as it is. (A clip keeps the frame's coordinates.)
        let mut slot = 0u8;
        let mut raised = Vec::new();
        for row in &laid.rows {
            let a = alpha * row.alpha;
            let slid = state.slides.get(&row.key);
            let top = row.top + slid.map_or(0.0, |s| s.value(now));
            // Still lifted (let go, or refused going back): drawn over
            // the others below.
            if let Some((r, about)) = state.raised.get(&row.key)
                && r.value(now) > 0.0
            {
                raised.push((row, top, r.value(now), *about, a));
                if row.acts() {
                    slot = slot.saturating_add(1);
                }
                continue;
            }
            let clip = Rectangle::new(
                Point::new(o.x - BUTTON_OUT - ROOM, o.y + top),
                Size::new(WIDTH + BUTTON_OUT + 2.0 * ROOM, row.height),
            );
            let item = Item::Task(slot);
            let lit = row.acts() && hover == Some(item);
            f.with_clip(clip, |f| {
                // Another hand's change lands with a violet tint (§6.3).
                if let Some(tint) = super::agents::tint(&row.key)
                    && tint.value(now) > 0.0
                {
                    let band = Rectangle::new(
                        Point::new(o.x - BUTTON_OUT, o.y + top),
                        Size::new(WIDTH + BUTTON_OUT, row.height),
                    );
                    f.fill(
                        &kit::rounded(band, BUTTON_RADIUS),
                        faded(TINTED, a * tint.value(now)),
                    );
                }
                self.row(f, row, Point::new(o.x, o.y + top), lit, a);
                // Motion first, words after: once it is back.
                if row.look == Look::Unmoved && slid.is_none_or(|s| s.rests(now)) {
                    let right = Point::new(o.x + WIDTH, o.y + top + (LINE - UNSAVED) / 2.0 - 3.0);
                    unmoved(f, self.words, right, UNSAVED, a);
                }
            });
            if row.acts() {
                slot = slot.saturating_add(1);
            }
        }
        if let Some((said, rect)) = &laid.more {
            let rect = at(*rect);
            let over = matches!(&state.grip, Grip::Lifted(l) if l.over_more);
            let lit = hover == Some(Item::TasksMore)
                || popover::with(|c| c.shows(&self.bar, Item::TasksMore));
            if over {
                f.fill(&kit::rounded(rect, BUTTON_RADIUS), faded(OPEN.get(), alpha));
            } else if lit {
                f.fill(
                    &kit::rounded(rect, BUTTON_RADIUS),
                    faded(HOVER.get(), alpha),
                );
            }
            f.fill_text(kit::text(
                said.clone(),
                Point::new(rect.x + MORE_OUT, rect.center_y()),
                MORE_TEXT,
                faded(FAINT.get(), alpha),
                Alignment::Left,
            ));
            // Sent into it: the line shrinks into it, and out.
            if let Some((row, since)) = &state.sent {
                let t = (now.saturating_duration_since(*since).as_secs_f32() / SENT.as_secs_f32())
                    .min(1.0);
                let target = rect.center();
                let from = Point::new(o.x + WIDTH / 2.0, o.y + row.top + row.full / 2.0);
                let centre = Point::new(
                    from.x + (target.x - from.x) * t,
                    from.y + (target.y - from.y) * t,
                );
                f.with_save(|f| {
                    f.translate(Vector::new(centre.x, centre.y));
                    f.scale(1.0 - (1.0 - SENT_SCALE) * t);
                    f.translate(Vector::new(-from.x, -from.y));
                    self.row(
                        f,
                        row,
                        Point::new(o.x, o.y + row.top),
                        false,
                        alpha * (1.0 - t),
                    );
                });
            }
        }
        // An agent about to change the tasks (§6.1): the group ringed 2 px
        // outside, and the line it names.
        if let Some(task) = crate::mcp::tasks_ringed() {
            let ring = |f: &mut Frame, rect: Rectangle| {
                let out = Rectangle::new(
                    Point::new(rect.x - 2.0, rect.y - 2.0),
                    Size::new(rect.width + 4.0, rect.height + 4.0),
                );
                f.stroke(
                    &kit::rounded(out, BUTTON_RADIUS + 2.0),
                    Stroke::default()
                        .with_width(2.0)
                        .with_color(faded(AGENT, alpha)),
                );
            };
            ring(
                f,
                Rectangle::new(
                    Point::new(o.x - BUTTON_OUT, o.y),
                    Size::new(WIDTH + BUTTON_OUT, laid.height),
                ),
            );
            let named = task.map(|id| Key::Task(hocus_day::model::TaskId::new(id)));
            if let Some(row) = laid.rows.iter().find(|r| Some(&r.key) == named.as_ref()) {
                ring(
                    f,
                    Rectangle::new(
                        Point::new(o.x - BUTTON_OUT, o.y + row.top),
                        Size::new(WIDTH + BUTTON_OUT, row.height),
                    ),
                );
            }
        }
        for (row, top, up, about, a) in raised {
            let rect = Rectangle::new(
                Point::new(o.x - BUTTON_OUT, o.y + top),
                Size::new(WIDTH + BUTTON_OUT, row.full),
            );
            let about = Point::new(o.x + about.x, o.y + top + about.y);
            lifted(f, rect, BAR_LIFT, up, about, |f| {
                self.row(f, row, Point::new(o.x, o.y + top), false, a);
            });
        }
        // The line held, over the others, where the hand has it.
        if let Grip::Lifted(lift) = &state.grip {
            let most: f32 = laid.rows.iter().map(|r| r.full).sum();
            let top = lift.start + super::banded(lift.y - lift.grab.y - lift.start, most);
            let rect = Rectangle::new(
                Point::new(o.x - BUTTON_OUT, o.y + top),
                Size::new(WIDTH + BUTTON_OUT, lift.row.full),
            );
            let about = Point::new(o.x + lift.grab.x, o.y + top + lift.grab.y);
            let up = lift.lift.value(now).clamp(0.0, 1.2);
            lifted(f, rect, BAR_LIFT, up, about, |f| {
                self.row(f, &lift.row, Point::new(o.x, o.y + top), false, alpha);
            });
        }
    }

    /// A row's box and title, its line's top left at `o` (the group's
    /// left).
    fn row(&self, f: &mut Frame, row: &Row, o: Point, lit: bool, a: f32) {
        let button = button_rect(0.0);
        let button = Rectangle::new(Point::new(o.x + button.x, o.y + button.y), button.size());
        if row.look.ticked() && super::agents::violet(&row.key) {
            // Ticked by an agent: its box violet, not green (§6.4).
            tick_box(f, button, false, lit, a);
            agent_tick(f, button, a);
        } else {
            tick_box(f, button, row.look.ticked(), lit, a);
        }
        // The first row beside the box, the others under it; an agent's
        // mark before it for the session (§6.6).
        let mut middle = Point::new(o.x + title_x(), o.y + LINE / 2.0);
        let left = middle.x;
        if let Some(mark) = super::agents::mark(&row.key) {
            agent_mark(f, &mark, Point::new(middle.x + MARK / 2.0, middle.y), a);
            middle.x += MARK + 4.0;
        }
        match row.look {
            Look::Unsaved { .. } => unsaved(f, self.words, middle, a),
            look => {
                for (i, said) in row.shown.iter().enumerate() {
                    title(f, said, row_at(middle, left, i), TITLE, look.ticked(), a);
                }
                if let Some(due) = row.due {
                    let ink = if due.late() {
                        DUE_LATE_INK.get()
                    } else if due == Said::Today {
                        TEXT.get()
                    } else {
                        DIM.get()
                    };
                    f.fill_text(kit::text_in(
                        MONO,
                        kit::text(
                            due_words(due),
                            Point::new(o.x + WIDTH, middle.y),
                            DUE_TEXT,
                            faded(ink, a),
                            iced::widget::text::Alignment::Right,
                        ),
                    ));
                }
                if let (Some(on), Some(place)) = (&row.agent, panda_rect(row)) {
                    // `o` is the row's top left; the rect, the group's.
                    let place = Rectangle::new(
                        Point::new(o.x + place.x, o.y + place.y - row.top),
                        place.size(),
                    );
                    on.panda.draw(f, place, Instant::now(), a);
                }
            }
        }
    }
}

impl Row {
    /// Whether its box acts: not on its way out (with motion), nor a task
    /// added whose card is not made yet.
    fn acts(&self) -> bool {
        self.height >= self.full && !matches!(self.key, Key::Adding(_))
    }
}

/// Whether the hand takes a row: an open task's, staying.
fn takes(row: &Row) -> bool {
    row.acts() && row.look.open()
}

impl Items for Group {
    type State = State;

    fn bar(&self) -> &str {
        &self.bar
    }

    fn namespace(&self) -> &'static str {
        TASKS_NAMESPACE
    }

    fn controls(&self, state: &State, size: Size) -> Controls {
        let said = crate::a11y::Words::new(self.words.lang);
        let open = state.lines.open();
        let boxes: Vec<&Row> = state.laid.rows.iter().filter(|r| r.acts()).collect();
        let controls: Vec<Control> = self
            .items(&state.laid, size)
            .into_iter()
            .map(|(item, rect)| match item {
                Item::Task(slot) => {
                    let row = boxes.get(usize::from(slot));
                    let title = row.map(|r| r.title.clone()).unwrap_or_default();
                    let ticked = row.is_some_and(|r| r.look.ticked());
                    Control::new(item, rect, Role::CheckBox, title, BUTTON_RADIUS)
                        .node(|n| n.checked(ticked))
                }
                // "Aller à Claude · hocus-site", said "Claude y travaille".
                Item::TaskAgent(id) => {
                    let on = boxes
                        .iter()
                        .find_map(|r| r.agent.as_ref().filter(|a| a.id == id));
                    let name = on.map(|a| self.words.go_to_agent(a)).unwrap_or_default();
                    let state = on.map(|a| self.words.agent_on_it(a)).unwrap_or_default();
                    Control::new(item, rect, Role::Button, name, PANDA / 2.0)
                        .node(|n| n.describe(state))
                }
                Item::Tasks if self.alone() == Some(Form::Full) => {
                    Control::new(item, rect, Role::Button, said.open_tasks(), BUTTON_RADIUS)
                }
                Item::Tasks => {
                    Control::new(item, rect, Role::Button, said.tasks(open), MINI_RADIUS)
                }
                Item::TasksMore => Control::new(
                    item,
                    rect,
                    Role::Button,
                    said.more_tasks(open.saturating_sub(boxes.len())),
                    BUTTON_RADIUS,
                ),
                Item::DayChoose => Control::new(
                    item,
                    rect,
                    Role::Button,
                    said.choose_sources(),
                    crate::setup::card::CHOOSE_RADIUS,
                ),
                Item::DayLater => Control::new(
                    item,
                    rect,
                    Role::Button,
                    said.later(),
                    crate::setup::card::LATER_RADIUS,
                ),
                _ => Control::new(item, rect, Role::Button, said.add_task(), ADD_RADIUS),
            })
            .collect();
        Controls {
            to_bar: self.to_bar(size),
            group: (controls.len() > 1).then(|| Node::new("tasks", Role::List, said.tasks(open))),
            controls,
        }
    }

    /// `grabbing` while a line is held, `grab` over a title the hand takes.
    fn look(
        &self,
        state: &State,
        bounds: Rectangle,
        at: Option<Point>,
    ) -> Option<mouse::Interaction> {
        if matches!(state.grip, Grip::Lifted(_)) {
            return Some(mouse::Interaction::Grabbing);
        }
        if self.alone() != Some(Form::Full) {
            return None;
        }
        let o = self.origin(bounds.size());
        let g = at.map(|at| Point::new(at.x - o.x, at.y - o.y))?;
        state
            .laid
            .rows
            .iter()
            .any(|r| {
                g.y >= r.top
                    && g.y < r.top + r.height
                    && g.x >= title_x()
                    && g.x <= WIDTH
                    && takes(r)
            })
            .then_some(mouse::Interaction::Grab)
    }

    /// The field's keys and its drag, before the kit; a cut title's
    /// tooltip as the pointer goes; a press in the field puts its caret
    /// there.
    fn before(
        &self,
        state: &mut State,
        event: &iced::Event,
        bounds: Rectangle,
        at: Option<Point>,
    ) -> Option<canvas::Action<Message>> {
        let size = bounds.size();
        if let Some(taken) = self.hand(state, event, size, at) {
            return Some(taken);
        }
        match event {
            // A press held in the field selects as it drags.
            iced::Event::Mouse(mouse::Event::CursorMoved { .. })
                if super::field_drag(None).is_some() =>
            {
                Some(if super::field_drag(at).unwrap_or(false) {
                    canvas::Action::request_redraw()
                } else {
                    canvas::Action::capture()
                })
            }
            iced::Event::Mouse(mouse::Event::CursorEntered | mouse::Event::CursorMoved { .. }) => {
                // A cut title: shown whole after a rest.
                let title =
                    at.and_then(|at| self.over(&state.laid, at, size))
                        .and_then(|(o, _)| match o {
                            Over::Title(text, rect) => Some((text, rect)),
                            _ => None,
                        });
                match &title {
                    Some((text, rect)) if state.title.as_ref() != Some(text) => {
                        crate::tray::tip::hover_text(
                            &self.bar,
                            *rect + self.to_bar(size),
                            TIP,
                            text.clone(),
                            String::new(),
                        );
                    }
                    None if state.title.is_some() => crate::tray::tip::leave(),
                    _ => {}
                }
                state.title = title.map(|(t, _)| t);
                None
            }
            iced::Event::Mouse(mouse::Event::CursorLeft) => {
                if state.title.take().is_some() {
                    crate::tray::tip::leave();
                }
                None
            }
            iced::Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) => {
                if state.title.take().is_some() {
                    crate::tray::tip::leave();
                }
                // In the field: it takes the keyboard again, its caret
                // where the press is.
                let at = at?;
                let Some((Over::Field, _)) = self.over(&state.laid, at, size) else {
                    return None;
                };
                let field = At::Group(self.bar.clone());
                super::open_field(field.clone());
                super::field_press(&field, at);
                Some(canvas::Action::request_redraw().and_capture())
            }
            iced::Event::Keyboard(keyboard::Event::KeyPressed {
                key,
                modifiers,
                text,
                ..
            }) => {
                let pressed = Pressed {
                    key: key.clone(),
                    modifiers: *modifiers,
                    text: text.as_deref().map(str::to_owned),
                };
                if super::field_key(&At::Group(self.bar.clone()), &pressed) {
                    return Some(canvas::Action::request_redraw().and_capture());
                }
                self.move_by_key(state, &pressed)
                    .then(|| canvas::Action::request_redraw().and_capture())
            }
            iced::Event::InputMethod(event) => {
                super::field_input_method(&At::Group(self.bar.clone()), event)
                    .then(|| canvas::Action::request_redraw().and_capture())
            }
            _ => None,
        }
    }

    fn update(
        &self,
        state: &mut State,
        event: &iced::Event,
        _bounds: Rectangle,
        _at: Option<Point>,
    ) -> Option<canvas::Action<Message>> {
        match event {
            iced::Event::Window(window::Event::RedrawRequested(_)) => {
                // On a project's desktop, its tasks only (spec §3.8).
                let lines = super::lines_at(&At::Group(self.bar.clone()));
                // As many lines as its room in the column has (read
                // outside its lock).
                let most = most_for(&self.bar, &lines);
                let mut laid = self.lay(&lines, most);
                Self::arrange(&mut laid, &state.grip);
                let heights = Heights {
                    full: resting_height(&laid),
                    least: least_of(&laid),
                    mini: laid.mini.is_some(),
                };
                // Its surface to the group's height, if it changed.
                let resized = places(|places| {
                    let place = places.get_mut(&self.bar)?;
                    place.most = most;
                    if place.heights == heights {
                        return None;
                    }
                    place.heights = heights;
                    Some(refit(place).map(|(size, margin)| popover::Effect::Resize {
                        id: place.id,
                        size,
                        margin: Some(margin),
                    }))
                });
                if let Some(resized) = resized {
                    popover::send(resized.into_iter().collect());
                    // Today over it keeps the room left, the agents'
                    // group under it moves (`crate::column`).
                    crate::column::moved();
                }
                takes_pointer(&self.bar, self.alone().is_some() && laid.height > 0.0);
                let keys: Vec<Key> = laid
                    .rows
                    .iter()
                    .filter(|r| r.acts())
                    .map(|r| r.key.clone())
                    .collect();
                SLOTS
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .get_or_insert_with(HashMap::new)
                    .insert(self.bar.clone(), keys);
                let now = Instant::now();
                let motion = popover::with(|c| c.motion);
                state.lines = lines;
                let old = std::mem::replace(&mut state.laid, laid);
                self.slide(state, &old, motion, now);
                self.say(state);
                Self::moves(state, now).then(canvas::Action::request_redraw)
            }
            iced::Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)) => {
                super::field_release();
                None
            }
            _ => None,
        }
    }

    fn draw(
        &self,
        state: &State,
        renderer: &Renderer,
        bounds: Rectangle,
        lit: Option<Item>,
    ) -> Vec<Geometry> {
        let mut frame = Frame::new(renderer, bounds.size());
        let colour = self.backdrop.map(|backdrop| {
            // At the group's (or the item's) middle, where the column has it
            // now, on the bar as tall as it is.
            let (top, tall) = match self.alone() {
                Some(Form::Mini) => (mini_top(&self.bar), MINI.height),
                _ => (full_top(&self.bar), height(&self.bar, Form::Full)),
            };
            let bar = popover::with(|c| c.bar_height(&self.bar));
            backdrop.at(top + tall / 2.0, bar)
        });
        let under = crate::backdrop::under(renderer, bounds.size(), colour);
        let size = bounds.size();
        let laid = &state.laid;
        let to_bar = self.to_bar(size);
        let in_bar: Vec<(Item, Rectangle)> = self
            .items(laid, size)
            .into_iter()
            .map(|(item, r)| (item, r + to_bar))
            .collect();
        log_items(&in_bar);
        if laid.height <= 0.0 {
            return crate::backdrop::over(under, frame);
        }
        // The bar's inside, as wide as it is while it switches.
        let left = (size.width + 2.0 - self.bar_width).max(0.0);
        let column = Rectangle::new(
            Point::new(left, 0.0),
            Size::new((size.width - left).max(0.0), size.height),
        );
        frame.with_clip(column, |f| {
            for &(form, alpha) in &self.forms {
                match form {
                    Form::Full => self.group(f, state, self.origin(size), lit, alpha),
                    Form::Mini => self.mini(f, laid, self.mini_origin(size), lit, alpha),
                }
            }
        });
        crate::backdrop::over(under, frame)
    }
}

/// The items' middles in the bar's frame, logged when they change (for
/// tests, which click them).
fn log_items(items: &[(Item, Rectangle)]) {
    static LAST: Mutex<String> = Mutex::new(String::new());
    let said: Vec<String> = items
        .iter()
        .map(|(item, r)| {
            let c = r.center();
            format!("{item:?}@{:.0},{:.0}", c.x, c.y)
        })
        .collect();
    let said = said.join(" ");
    let mut last = LAST.lock().unwrap_or_else(PoisonError::into_inner);
    if *last != said {
        tracing::debug!(items = %said, "the tasks' items");
        last.clone_from(&said);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tasks::Line;
    use hocus_day::model::TaskId;

    fn line(id: &str, look: Look) -> Line {
        Line {
            due: None,
            key: Key::Task(TaskId::new(id)),
            title: format!("Task {id}"),
            look,
            going: None,
            labels: Vec::new(),
        }
    }

    fn laid(lines: Vec<Line>, field: bool) -> Laid {
        let lines = Lines { shows: true, lines };
        lay_out(
            &lines,
            field.then_some(FIELD),
            GROUP_LINES,
            Words::new(crate::clock::time::Lang::French),
            |t, size| t.chars().count() as f32 * size * 0.5,
            None,
        )
    }

    #[test]
    fn the_check_boxes_show_the_same_on_the_opaque_bar_as_on_glass() {
        let lines: Vec<Line> = (0..3).map(|i| line(&i.to_string(), Look::Open)).collect();
        let state = State {
            laid: laid(lines, false),
            ..State::default()
        };
        let colour = Color::from_rgb8(0x1b, 0x1d, 0x22);
        let drawn = crate::backdrop::tests::drawn(
            |backdrop| {
                crate::ui::items::surface(Group {
                    forms: vec![(Form::Full, 1.0)],
                    bar_width: Form::Full.width() as f32,
                    words: Words::new(crate::clock::time::Lang::French),
                    backdrop: backdrop.map(|c| crate::agents::draw::Backdrop { top: c, bottom: c }),
                    bar: "eDP-1".to_owned(),
                })
            },
            &crate::ui::items::State::of(state),
            Size::new(Form::Full.width().unsigned_abs(), 120),
            colour,
        );
        crate::backdrop::tests::assert_drawn_over(&drawn, "tasks");
    }

    #[test]
    fn the_group_is_18_px_and_22_px_a_task_and_20_px_for_the_rest() {
        let three: Vec<Line> = (0..3).map(|i| line(&i.to_string(), Look::Open)).collect();
        assert_eq!(laid(three.clone(), false).height, 18.0 + 3.0 * 22.0);
        let seven: Vec<Line> = (0..7).map(|i| line(&i.to_string(), Look::Open)).collect();
        let l = laid(seven, false);
        assert_eq!(l.rows.len(), 3);
        assert_eq!(l.height, 18.0 + 3.0 * 22.0 + 20.0);
        assert_eq!(l.more.as_ref().map(|m| m.0.as_str()), Some("+ 4 autres"));
        // The field first, 26 px with 2 px above and under.
        let l = laid(three, true);
        assert_eq!(l.field.map(|f| (f.y, f.height)), Some((20.0, 26.0)));
        assert_eq!(l.rows[0].top, 48.0);
        // Nothing open: the header and "Rien à faire.".
        let l = laid(Vec::new(), false);
        assert_eq!(l.height, 18.0 + 22.0);
        assert!(l.empty.is_some());
        assert_eq!(l.mini, Some(0));
        // No source: nothing.
        let none = lay_out(
            &Lines::default(),
            None,
            GROUP_LINES,
            Words::new(crate::clock::time::Lang::French),
            |_, _| 0.0,
            None,
        );
        assert_eq!(none.height, 0.0);
    }

    #[test]
    fn on_a_short_bar_its_lines_give_way_to_the_rest_its_header_staying() {
        let lines = |n: usize| vec![LINE; n];
        // All of them when they fit, 3 at most.
        assert_eq!(lines_that_fit(&lines(2), None, f32::INFINITY), GROUP_LINES);
        assert_eq!(
            lines_that_fit(&lines(3), None, 18.0 + 3.0 * 22.0),
            GROUP_LINES
        );
        assert_eq!(
            lines_that_fit(&lines(4), None, 18.0 + 3.0 * 22.0 + 20.0),
            GROUP_LINES
        );
        // Else as many as fit over "+ N", the field counted, as tall as
        // its text.
        assert_eq!(lines_that_fit(&lines(3), None, 18.0 + 3.0 * 22.0 - 1.0), 2);
        assert_eq!(lines_that_fit(&lines(4), None, 18.0 + 22.0 + 20.0), 1);
        assert_eq!(
            lines_that_fit(&lines(4), Some(26.0), 18.0 + 30.0 + 22.0 + 20.0),
            1
        );
        assert_eq!(
            lines_that_fit(&lines(4), Some(45.0), 18.0 + 30.0 + 22.0 + 20.0),
            0
        );
        assert_eq!(lines_that_fit(&lines(4), None, 18.0 + 20.0), 0);
        // Taller lines, fewer of them: a title on 3 rows is 58 px.
        assert_eq!(
            lines_that_fit(&[22.0, 58.0, 22.0], None, 18.0 + 3.0 * 22.0 + 20.0),
            1
        );
        assert_eq!(
            lines_that_fit(&[22.0, 58.0, 22.0], None, 18.0 + 22.0 + 58.0 + 20.0),
            2
        );
        // Laid out with none: the header and "+ 7 autres", its least.
        let seven: Vec<Line> = (0..7).map(|i| line(&i.to_string(), Look::Open)).collect();
        let lines = Lines {
            shows: true,
            lines: seven,
        };
        let none = lay_out(
            &lines,
            None,
            0,
            Words::new(crate::clock::time::Lang::French),
            |t, size| t.chars().count() as f32 * size * 0.5,
            None,
        );
        assert!(none.rows.is_empty());
        assert_eq!(none.more.as_ref().map(|m| m.0.as_str()), Some("+ 7 autres"));
        assert_eq!(none.height, 18.0 + 20.0);
        let all = laid(lines.lines.clone(), false);
        assert_eq!(least_of(&all), 18.0 + 20.0);
        // Nothing open: the header and "Rien à faire.".
        assert_eq!(least_of(&laid(Vec::new(), false)), 18.0 + 22.0);
    }

    #[test]
    fn only_the_first_row_makes_room_for_a_due_date() {
        // 10 px a character: 20 across, the first row 12 beside its date.
        let width = |t: &str| t.chars().count() as f32 * 10.0;
        let title = "aaaa bbbb cccc dddd eeee ffff";
        let (rows, _) = title_rows(title, 200.0, 120.0, None, width);
        assert_eq!(rows, ["aaaa bbbb", "cccc dddd eeee ffff"]);
        let (same, _) = title_rows(title, 200.0, 200.0, None, width);
        assert_eq!(same.len(), 2);
    }

    #[test]
    fn a_long_title_wraps_onto_3_rows_its_line_growing_then_ends_with_an_ellipsis() {
        // 6.5 px a character at 13 px: 23 in the title's 150 px.
        let mut lines: Vec<Line> = (0..3).map(|i| line(&i.to_string(), Look::Open)).collect();
        lines[1].title = "Relire la spécification du paiement".to_owned();
        lines[2].title = "Mettre à jour le changelog, la documentation du paiement \
                          et les captures de l'écran des réglages avant la démo"
            .to_owned();
        let l = laid(lines, false);
        let shown: Vec<(usize, bool)> = l.rows.iter().map(|r| (r.shown.len(), r.cut)).collect();
        assert_eq!(shown, [(1, false), (2, false), (3, true)]);
        assert_eq!(l.rows[1].shown, ["Relire la spécification", "du paiement"]);
        assert!(l.rows[2].shown[2].ends_with('…'), "{:?}", l.rows[2].shown);
        // 22 px, 18 more a row past the first.
        assert_eq!(
            l.rows.iter().map(|r| r.full).collect::<Vec<_>>(),
            [22.0, 40.0, 58.0]
        );
        assert_eq!(l.rows[2].top, 18.0 + 22.0 + 40.0);
        assert_eq!(l.height, 18.0 + 22.0 + 40.0 + 58.0);
        // In the popover, whole.
        let (all, cut) = title_rows(&l.rows[2].title, 150.0, 150.0, None, |t| {
            t.chars().count() as f32 * 6.5
        });
        assert!(all.len() > 3 && !cut, "{all:?}");
    }

    #[test]
    fn the_add_and_the_boxes_sit_4_px_past_the_groups_sides() {
        let add = add_rect();
        assert_eq!(add.x + add.width, WIDTH + 4.0);
        assert_eq!(add.size(), Size::new(22.0, 18.0));
        let button = button_rect(18.0);
        assert_eq!((button.x, button.y, button.width), (-4.0, 18.0, 22.0));
        // The box centred in it, from the group's left; the title 4 px
        // after the button.
        assert_eq!(button.center_x() - BOX / 2.0, 0.0);
        assert_eq!(title_x(), 22.0);
    }
}
