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

use std::{
    collections::HashMap,
    sync::{Mutex, PoisonError},
    time::Instant,
};

use hocus_a11y::Role;
use hocus_link::POPOVER_WIDTH;
use iced::{
    Element, Length, Padding, Point, Rectangle, Size, Vector,
    alignment::Vertical,
    widget::{Id, button, column, container, row, space, stack},
    window,
};

use super::{
    Pressed,
    kit::{self, BORDER, LEFT, RIGHT},
};
use crate::{
    field::view::{Look as FieldLook, Style},
    levels::draw::{DIM, FAINT, HOVER, MANROPE, MANROPE_BOLD, TEXT},
    tasks::{
        self, At, FIELD_ROWS, Key, Lines, Look, POPOVER_LINES, Words,
        draw::{
            FIELD_BORDER, FIELD_FILL, POPOVER_LIFT, TITLE_ROW, lifted, plus, tick_box, title,
            title_rows, unmoved, unsaved,
        },
    },
    ui::{
        self, Around, Later, control,
        field::Field,
        held::{self, EDGE, Hold},
        moved,
        parts::{drawn, drawn_out, gap, list_by},
        spring::{LAND, LIFT, PX, SCALE, SETTLE, Spring},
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
/// The hand lifts a line past 4 px (the Settings' screens' threshold); a
/// neighbour makes room once the line's middle passed its own by 4 px.
const LIFT_FROM: f32 = 4.0;
const HYSTERESIS: f32 = 4.0;
/// Past the first or last slot, a line follows the hand 18 px at most.
const BAND: f32 = 18.0;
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
}

impl Target {
    /// Its control's id: what tests, and screen readers, know it by.
    fn id(&self) -> String {
        match self {
            Self::Box(Key::Task(id)) => format!("tasks:Box({})", id.as_str()),
            Self::Box(Key::Adding(n)) => format!("tasks:Adding({n:?})"),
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
    end: f32,
}

/// The room across for a title.
fn title_room() -> f32 {
    RIGHT - (LEFT - BUTTON_OUT + BUTTON + TITLE_GAP)
}

/// A title's rows: whole, wrapped.
fn rows_of(title: &str) -> Vec<String> {
    title_rows(title, title_room(), None, |t| {
        kit::measure(t, LINE_TEXT, MANROPE)
    })
    .0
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
    let style = field_style();
    tasks::field_height(&At::Popover, RIGHT - LEFT - 2.0 * FIELD_PAD, style)
        .map(|text| FIELD + (text - style.line).max(0.0))
}

/// `lines` laid out, `heights` tall, under the field if open (`field` px
/// tall).
fn lay_out(lines: &Lines, heights: &[f32], field: Option<f32>, words: Words) -> Laid {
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
    out.end = y;
    out
}

/// The lines' heights, their titles wrapped.
fn heights(lines: &Lines) -> Vec<f32> {
    lines
        .lines
        .iter()
        .map(|l| line_height(rows_of(&l.title).len()))
        .collect()
}

/// Its height for what it shows now.
pub fn height() -> u32 {
    let lines = tasks::peek();
    kit::height(
        lay_out(
            &lines,
            &heights(&lines),
            field_height(),
            Words::new(crate::clock::time::Lang::of_messages()),
        )
        .end,
    )
}

/// It opens: nothing holds the ring, nothing said yet.
pub fn opening() {
    ui(|ui| *ui = Ui::default());
}

/// It closes: its field with it, and a line held goes back.
pub fn closing() {
    tasks::drop_field_at(&At::Popover);
    if ui(|ui| matches!(std::mem::take(&mut ui.grip), Grip::Lifted(_))) {
        tasks::hold(false);
    }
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
}

/// The popover on its surface.
pub fn view<'a>(panel: &Panel) -> Element<'a, crate::Message> {
    let words = panel.words;
    Around::new(panel.id, build(words), handle, Msg::Stale)
        .rebuild(move || build(words))
        .stale_when(|| tasks::peek().moving())
        .keys(|pressed: &Pressed| {
            let escape =
                pressed.key == iced::keyboard::Key::Named(iced::keyboard::key::Named::Escape);
            if escape && ui(|ui| matches!(ui.grip, Grip::Lifted(_))) {
                return Some(Msg::Cancel);
            }
            if tasks::field_key(&At::Popover, pressed) {
                return Some(Msg::Stale);
            }
            let way = tasks::Way::of(pressed)?;
            match ui(|ui| ui.focus.clone()) {
                Some(Target::Box(key)) => Some(Msg::Move(key, way)),
                _ => None,
            }
        })
        .subtitle(Some(words.count(tasks::peek().open())))
        .later(&LATER)
        .press(Msg::Pressed)
        .on_glass(panel.glass)
}

/// Its content, as the tasks are now.
fn build<'a>(words: Words) -> El<'a> {
    let lines = tasks::lines();
    let field = tasks::field().filter(|f| f.at == At::Popover);
    let heights = heights(&lines);
    let laid = lay_out(&lines, &heights, field_height(), words);
    let motion = super::with(|c| c.motion);
    let now = Instant::now();
    ui(|ui| {
        let rows = arrange(&lines, &heights, &ui.grip);
        slide(ui, &lines, &rows, motion, now);
        say(words, &lines, &laid, field.as_ref(), ui);
        content(words, &lines, &rows, &laid, field.as_ref(), ui)
    })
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
                    let kind = match fresh {
                        Some(s) if *key == Key::Task(s.task.clone()) && s.by != tasks::By::Hand => {
                            LAND
                        }
                        _ => SETTLE,
                    };
                    let (by, speed) = ui
                        .slides
                        .get(key)
                        .map_or((0.0, 0.0), |s| (s.value(now), s.velocity(now)));
                    ui.slides.insert(
                        key.clone(),
                        Spring::from(old + by - top, speed, 0.0, kind, PX, now),
                    );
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
    field: Option<&tasks::Field>,
    ui: &Ui,
) -> El<'a> {
    let focus = ui.focus.as_ref();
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
    let header = row![
        gap(BUTTON_OUT),
        said(words.title(), TITLE, MANROPE_BOLD, TEXT.get()),
        gap(COUNT_GAP),
        said(lines.open().to_string(), COUNT, MANROPE, DIM.get()),
        space::horizontal(),
        add,
        gap(right - (RIGHT + ADD_OUT)),
    ]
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
            list = list.push(moved(
                line_of(words, line, focus, slid),
                move |now| Vector::new(0.0, slid.map_or(0.0, |s| s.value(now))),
                move |now| slid.is_some_and(|s| !s.rests(now)),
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
            Grip::Lifted(lift) => lifted_of(words, lines, lift, rows),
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
fn lifted_of<'a>(
    words: Words,
    lines: &Lines,
    lift: &Lift,
    rows: &[(Option<usize>, f32)],
) -> El<'a> {
    let Some(line) = lines.lines.iter().find(|l| l.key == lift.key) else {
        return space().into();
    };
    let _ = words;
    let others: f32 = rows.iter().filter(|r| r.0.is_some()).map(|r| r.1).sum();
    let top = banded(lift.y - lift.grab.y, others) - lift.view.y;
    let said = rows_of(&line.title);
    let ticked = line.look.ticked();
    let (height, grab, spring) = (lift.height, lift.grab, lift.lift);
    let width = BUTTON + TITLE_GAP + title_room();
    let drawn = drawn_out(width, height, LIFT_OUT, move |f, _| {
        let up = spring.value(Instant::now()).clamp(0.0, 1.2);
        let rect = Rectangle::new(Point::ORIGIN, Size::new(width, height));
        lifted(f, rect, POPOVER_LIFT, up, grab, |f| {
            let button = Rectangle::new(
                Point::new(0.0, (LINE - BUTTON) / 2.0),
                Size::new(BUTTON, BUTTON),
            );
            tick_box(f, button, ticked, false, 1.0);
            for (i, row) in said.iter().enumerate() {
                let at = Point::new(BUTTON + TITLE_GAP, LINE / 2.0 + i as f32 * TITLE_ROW);
                title(f, row, at, LINE_TEXT, ticked, 1.0);
            }
        });
    });
    moved(
        drawn,
        move |_| Vector::new(0.0, top),
        move |now| !spring.rests(now),
    )
}

/// A line's top `top` in the list, `most` its lowest: past the ends, it
/// follows the hand less and less, 18 px at most (spec §2.2).
fn banded(top: f32, most: f32) -> f32 {
    let band = |d: f32| BAND * (1.0 - (-0.3 * d / BAND).exp());
    if top < 0.0 {
        -band(-top)
    } else if top > most {
        most + band(top - most)
    } else {
        top
    }
}

/// Where a line `height` tall, its middle at `middle`, lands among lines
/// `others` tall, its room at `slot` now: a neighbour makes room once the
/// middle passed its own by 4 px, so a hesitant hand does not make them
/// flicker.
fn slot_of(others: &[f32], height: f32, slot: usize, middle: f32) -> usize {
    let mut slot = slot.min(others.len());
    let top_of = |slot: usize, j: usize| {
        others[..j].iter().sum::<f32>() + if j >= slot { height } else { 0.0 }
    };
    for _ in 0..=others.len() {
        if slot > 0 {
            let j = slot - 1;
            if middle < top_of(slot, j) + others[j] / 2.0 - HYSTERESIS {
                slot -= 1;
                continue;
            }
        }
        if slot < others.len() {
            let j = slot;
            if middle > top_of(slot, j) + others[j] / 2.0 + HYSTERESIS {
                slot += 1;
                continue;
            }
        }
        break;
    }
    slot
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
) -> El<'a> {
    let alpha = line.going.map_or(1.0, |t| 1.0 - t);
    let ticked = line.look.ticked();
    let target = Target::Box(line.key.clone());
    let acts = acts(line.look, &line.key);
    let tick = button(drawn(BUTTON, BUTTON, move |f, s| {
        tick_box(f, Rectangle::new(Point::ORIGIN, s), ticked, false, alpha);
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
    let mut declared = control(tick, target.id(), Role::CheckBox, line.title.clone()).node(|n| {
        let n = n.checked(ticked);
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
    let said = rows_of(&line.title);
    let height = line_height(said.len());
    // The first row beside the box, the others under it.
    let shown = drawn(title_room(), height, move |f, size| {
        let at = Point::new(0.0, LINE / 2.0);
        match look {
            Look::Unsaved { .. } => unsaved(f, words, at, alpha),
            look => {
                for (i, said) in said.iter().enumerate() {
                    let at = at + iced::Vector::new(0.0, i as f32 * TITLE_ROW);
                    title(f, said, at, LINE_TEXT, look.ticked(), alpha);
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
    row![tick, gap(TITLE_GAP), shown]
        .height(height)
        .align_y(Vertical::Top)
        .into()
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
                _ => name,
            }
        })
        .collect();
    // How many rows each title takes.
    let titles: Vec<String> = lines
        .lines
        .iter()
        .take(POPOVER_LINES)
        .map(|l| rows_of(&l.title).len().to_string())
        .collect();
    let list = laid
        .list
        .map_or_else(|| "none".to_owned(), |(r, _)| format!("{},{}", r.x, r.y));
    let said = format!(
        "count={} rows=[{}] more={} empty={} field={} titles=[{}] field_height={} list_at={list}",
        lines.open(),
        rows.join("; "),
        laid.more.as_ref().map_or("none", |(m, _)| m.as_str()),
        laid.empty.is_some(),
        field.map_or_else(|| "none".to_owned(), |f| format!("«{}»", f.text)),
        titles.join(","),
        laid.field.map_or(0.0, |f| f.height),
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
                std::mem::take(&mut ui.in_field)
            });
            if !in_field {
                tasks::pressed_elsewhere();
            }
        }
        Msg::Focus(target) => {
            tracing::debug!(target = target.id(), "the tasks' popover's ring moves");
            LATER.push(ui::reveal(Id::new(LIST_ID), Id::from(target.id())));
            ui(|ui| ui.focus = Some(target));
        }
        Msg::Act(Target::Add | Target::Field) => tasks::open_field(At::Popover),
        Msg::Act(Target::Box(key)) => tasks::toggle(&key),
        Msg::Hold(hold) => self::hold(hold),
        Msg::Cancel => cancel(),
        Msg::Move(key, way) => {
            tasks::move_by_key(&key, way, &At::Popover);
            // The ring rides with its line: kept in view as it goes.
            let target = Target::Box(key);
            LATER.push(ui::reveal(Id::new(LIST_ID), Id::from(target.id())));
        }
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
    let lines = tasks::peek();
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
                let slot = slot_of(&others, lift.height, lift.slot, top + lift.height / 2.0);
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
            if let Grip::Lifted(lift) = grip {
                land(lift, &lines, &heights, motion);
            }
        }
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
    let lines = tasks::peek();
    let heights = heights(&lines);
    lift.slot = lift.from;
    lift.speed = 0.0;
    land(lift, &lines, &heights, motion);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tasks::Line;
    use hocus_day::model::TaskId;

    fn lines(n: usize) -> Lines {
        Lines {
            shows: true,
            lines: (0..n)
                .map(|i| Line {
                    key: Key::Task(TaskId::new(i.to_string())),
                    title: format!("Task {i}"),
                    look: Look::Open,
                    going: None,
                })
                .collect(),
        }
    }

    #[test]
    fn up_to_six_lines_of_30_px_then_the_rest_and_the_list_scrolls() {
        let words = Words::new(crate::clock::time::Lang::French);
        let lay_out = |lines: &Lines, field: bool, words| {
            let heights = vec![LINE; lines.lines.len()];
            lay_out(lines, &heights, field.then_some(FIELD), words)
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
    fn a_neighbour_makes_room_past_its_middle_by_4_px_and_the_ends_band() {
        // Five others of 30 px, the held line 30 px, its room 4th (90).
        let others = [30.0; 5];
        // Its middle at 105 (its room's): it stays.
        assert_eq!(slot_of(&others, 30.0, 3, 105.0), 3);
        // Over the 3rd's middle (75) by 3 px: not yet; by 5: it makes room.
        assert_eq!(slot_of(&others, 30.0, 3, 72.0), 3);
        assert_eq!(slot_of(&others, 30.0, 3, 70.0), 2);
        // Thrown to the top in one move: first.
        assert_eq!(slot_of(&others, 30.0, 3, -10.0), 0);
        assert_eq!(slot_of(&others, 30.0, 0, 200.0), 5);
        // Past the ends, 18 px at most.
        assert_eq!(banded(40.0, 120.0), 40.0);
        assert!(banded(-1000.0, 120.0) >= -18.0 && banded(-10.0, 120.0) < 0.0);
        assert!(banded(1000.0, 120.0) <= 138.0);
    }

    #[test]
    fn taller_lines_the_six_first_in_view_and_a_grown_field() {
        let words = Words::new(crate::clock::time::Lang::French);
        // A title on 3 rows: 30 + 2 × 18 px.
        assert_eq!(line_height(3), 66.0);
        let heights = [30.0, 66.0, 30.0, 48.0, 30.0, 30.0, 66.0];
        let laid = lay_out(&lines(7), &heights, Some(70.0), words);
        let (view, content) = laid.list.expect("a list");
        assert_eq!((view.height, content), (234.0, 300.0));
        assert_eq!(laid.field.map(|f| f.height), Some(70.0));
        assert_eq!(view.y, HEADER_TOP + HEADER + 70.0 + 8.0);
    }
}
