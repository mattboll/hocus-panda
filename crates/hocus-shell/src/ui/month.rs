//! A month's days (Day.5's grid, #429): the weekdays' letters, Monday
//! first, the ISO weeks' numbers when there is a column for them, then a
//! button a day: today ringed, the day chosen filled, a dot under a day
//! with events, the keyboard's outline on its day. The calendar's popover
//! shows it, and a task's "Échéance › Choisir…" as a picker (#1015, spec
//! §3).
//!
//! The days are one stop for the keyboard, the control of the day it is
//! on, named as that day: `←` `→` a day, `↑` `↓` a week, `Page Up`
//! `Page Down` a month, `Home` `End` the week's ends ([`key`]); its owner
//! turns the month with it.

use hocus_a11y::Role;
use iced::{
    Color, Element, Font, Length, Padding, Point, Rectangle, Size,
    alignment::{Horizontal, Vertical},
    keyboard::key::Named,
    widget::{
        button,
        canvas::{Path, Stroke},
        container, pin,
        text::{LineHeight, Shaping, Wrapping},
    },
};
use jiff::{
    ToSpan,
    civil::{Date, Weekday},
};

use crate::{
    levels::draw::{ACCENT, DIM, FAINT, LINE, TEXT, rgb, stroke},
    popover::kit,
    theme::Ink,
    ui::{control, parts::drawn_out, style},
};

/// The days' numbers and the weeks': Martian Mono, its line as CSS's
/// `normal`.
pub const MARTIAN: Font = Font::with_name("Martian Mono");
pub const MONO_LINE: f32 = 1.2;
/// A day's dot, 4 px under its number.
pub const DOT: f32 = 4.0;
const DOT_GAP: f32 = 4.0;
/// The calendar shows six weeks whatever the month.
const WEEKS: usize = 6;

/// A day lit under the pointer; chosen; chosen and today.
const DAY_LIT: Ink = Ink::Dark(Color::from_rgba8(255, 255, 255, 0.06));
const DAY_CHOSEN: Ink = Ink::Dark(Color::from_rgba8(255, 255, 255, 0.16));
const TODAY_CHOSEN: Ink = Ink::Accent(0.24);
/// Today's ring inside its button.
const TODAY_RING: f32 = 1.5;
/// The keyboard's outline: 2 px, 1 px outside, white.
const OUTLINE: f32 = 2.0;
const OUTLINE_OUT: f32 = 1.0;
const OUTLINE_COLOUR: Ink = Ink::Dark(rgb(0xEEF1F6));
/// A day's dot, in the month and around it.
const DOT_IN: Ink = Ink::Dark(Color::from_rgba8(238, 241, 246, 0.6));
const DOT_AROUND: Ink = Ink::Dark(Color::from_rgba8(140, 150, 168, 0.6));

/// How many weeks a grid shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Weeks {
    /// Six, whatever the month: its height never changes.
    Six,
    /// Those the month spans, four to six.
    Spanned,
}

/// A grid's sizes, at ×1.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Sizes {
    /// Its room across, the weeks' column's included.
    pub room: f32,
    /// The weeks' numbers' column before the days; none at 0.
    pub week_column: f32,
    /// The letters' row; their size and font; "sem." over the weeks.
    pub letters_row: f32,
    pub letter: f32,
    pub letter_font: Font,
    pub week_word: f32,
    pub week_number: f32,
    /// A week's row, and the gap above each.
    pub row: f32,
    pub row_gap: f32,
    /// A day's button, its corners, its number (line height 1) from its
    /// top.
    pub day: Size,
    pub radius: f32,
    pub number: f32,
    pub number_top: f32,
    pub weeks: Weeks,
}

/// A day of the month, laid out.
#[derive(Debug, Clone, PartialEq)]
pub struct Cell {
    pub date: Date,
    pub rect: Rectangle,
    /// Of the month shown (else of the months around).
    pub in_month: bool,
    pub weekend: bool,
    pub today: bool,
    pub selected: bool,
    /// The keyboard's outline.
    pub outlined: bool,
    pub busy: bool,
    /// Its number's middle, and its dot's.
    pub number_middle: f32,
    pub dot_middle: f32,
}

/// A week's row.
#[derive(Debug, Clone, PartialEq)]
pub struct Week {
    pub number: i8,
    pub middle: f32,
    pub days: Vec<Cell>,
}

/// The grid laid out, but its weeks.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Grid {
    pub letters_middle: f32,
    /// The weeks' column's middle.
    pub week_centre: f32,
    /// The days' columns' middles.
    pub columns: [f32; 7],
    /// Under its last row.
    pub end: f32,
}

/// What its days show.
pub struct Days<'a> {
    /// The month shown, its first day.
    pub month: Date,
    pub today: Date,
    pub selected: Option<Date>,
    /// The day outlined, when the keyboard was used on the days.
    pub outlined: Option<Date>,
    /// Whether a day has events.
    pub busy: &'a dyn Fn(Date) -> bool,
}

/// The six weeks shown for `month` (its first day): from the Monday on or
/// before its first.
pub fn grid_start(month: Date) -> Date {
    let lead = i64::from(month.weekday().to_monday_zero_offset());
    month.checked_sub(lead.days()).unwrap_or(month)
}

/// The day after the six weeks.
pub fn grid_end(month: Date) -> Date {
    let start = grid_start(month);
    start
        .checked_add(((WEEKS * 7) as i64).days())
        .unwrap_or(start)
}

/// The weeks `month` spans, Monday first.
fn spanned(month: Date) -> usize {
    let lead = month.weekday().to_monday_zero_offset();
    usize::try_from(lead + month.days_in_month()).map_or(WEEKS, |days| days.div_ceil(7))
}

/// The same day `by` months on, or that month's last when it has fewer.
pub fn months_on(day: Date, by: i32) -> Date {
    // jiff's months clamp to the month's last day.
    day.checked_add(by.months()).unwrap_or(day)
}

/// The day `by` days on.
pub fn days_on(day: Date, by: i64) -> Date {
    day.checked_add(by.days()).unwrap_or(day)
}

/// The Monday (`back`), else the Sunday, of `day`'s week.
pub fn week_end(day: Date, back: bool) -> Date {
    let offset = i64::from(day.weekday().to_monday_zero_offset());
    if back {
        days_on(day, -offset)
    } else {
        days_on(day, 6 - offset)
    }
}

/// Where a key on the days takes the keyboard from `from`; `None`: not
/// a key that moves it (`Enter`, `Space` choose).
pub fn key(from: Date, named: Named) -> Option<Date> {
    Some(match named {
        Named::ArrowLeft => days_on(from, -1),
        Named::ArrowRight => days_on(from, 1),
        Named::ArrowUp => days_on(from, -7),
        Named::ArrowDown => days_on(from, 7),
        Named::PageUp => months_on(from, -1),
        Named::PageDown => months_on(from, 1),
        Named::Home => week_end(from, true),
        Named::End => week_end(from, false),
        _ => return None,
    })
}

/// The grid of `days` laid out at `sizes`, its letters' row's top left at
/// `at`, and its weeks.
pub fn lay_out(sizes: &Sizes, at: Point, days: &Days<'_>) -> (Grid, Vec<Week>) {
    let letters_middle = at.y + sizes.letters_row / 2.0;
    let column = (sizes.room - sizes.week_column) / 7.0;
    let left = at.x + sizes.week_column;
    let columns: [f32; 7] = std::array::from_fn(|i| left + (i as f32 + 0.5) * column);
    let start = grid_start(days.month);
    let count = match sizes.weeks {
        Weeks::Six => WEEKS,
        Weeks::Spanned => spanned(days.month),
    };
    let weeks = (0..count)
        .map(|w| {
            let row_top =
                at.y + sizes.letters_row + sizes.row_gap + w as f32 * (sizes.row + sizes.row_gap);
            let monday = days_on(start, 7 * w as i64);
            let cells = (0..7)
                .map(|i| {
                    let date = days_on(monday, i as i64);
                    let rect = Rectangle::new(
                        Point::new(
                            columns[i] - sizes.day.width / 2.0,
                            row_top + (sizes.row - sizes.day.height) / 2.0,
                        ),
                        sizes.day,
                    );
                    let number_top = rect.y + sizes.number_top;
                    Cell {
                        date,
                        rect,
                        in_month: date.first_of_month() == days.month,
                        weekend: matches!(date.weekday(), Weekday::Saturday | Weekday::Sunday),
                        today: date == days.today,
                        selected: days.selected == Some(date),
                        outlined: days.outlined == Some(date),
                        busy: (days.busy)(date),
                        number_middle: number_top + sizes.number / 2.0,
                        dot_middle: number_top + sizes.number + DOT_GAP + DOT / 2.0,
                    }
                })
                .collect();
            Week {
                number: monday.iso_week_date().week(),
                middle: row_top + sizes.row / 2.0,
                days: cells,
            }
        })
        .collect();
    let grid = Grid {
        letters_middle,
        week_centre: at.x + sizes.week_column / 2.0,
        columns,
        end: at.y + sizes.letters_row + count as f32 * (sizes.row_gap + sizes.row),
    };
    (grid, weeks)
}

/// `content` at `size` in `font`, its line `line` em high, unwrapped.
pub fn text<'a, M: 'a>(
    content: impl Into<String>,
    size: f32,
    line: f32,
    font: Font,
    ink: Color,
) -> Element<'a, M> {
    iced::widget::text(content.into())
        .size(size)
        .font(font)
        .line_height(LineHeight::Relative(line))
        .shaping(Shaping::Advanced)
        .wrapping(Wrapping::None)
        .color(ink)
        .into()
}

/// `content` with its top left corner at `point` in its stack.
pub fn at<'a, M: 'a>(content: impl Into<Element<'a, M>>, point: Point) -> Element<'a, M> {
    pin(content).x(point.x).y(point.y).into()
}

/// A text's line, `height` high, on `middle`, from `x` on the side
/// `align` says, in a stack `width` across.
pub fn placed<'a, M: 'a>(
    content: Element<'a, M>,
    (x, middle): (f32, f32),
    height: f32,
    align: Horizontal,
    width: f32,
) -> Element<'a, M> {
    // Room on the side it grows to, within the stack: a pin past it is
    // laid out narrower.
    let (left, room) = match align {
        Horizontal::Left => (x, width - x),
        Horizontal::Center => {
            let half = x.min(width - x);
            (x - half, 2.0 * half)
        }
        Horizontal::Right => (0.0, x),
    };
    at(
        container(content)
            .width(room)
            .height(height)
            .align_x(align)
            .align_y(Vertical::Center),
        Point::new(left, middle - height / 2.0),
    )
}

/// What the grid says and asks.
pub struct Said<'s, M> {
    /// The columns' letters, Monday first; over the weeks' numbers.
    pub letters: [&'s str; 7],
    pub week: &'s str,
    /// The days' stop: its id, the day it is on and that day's name;
    /// whether it holds the keyboard, and what it tells as the ring comes
    /// to it.
    pub id: &'s str,
    pub on: Date,
    pub name: String,
    pub holds: bool,
    pub on_focus: M,
}

/// The grid's layers as laid out, in a stack `width` across; a day
/// pressed asks `pick`.
pub fn layers<'a, M: Clone + 'static>(
    layers: &mut Vec<Element<'a, M>>,
    (grid, weeks): (&Grid, &[Week]),
    sizes: &Sizes,
    width: f32,
    said: Said<'_, M>,
    pick: impl Fn(Date) -> M,
) {
    let mut name = Some(said.name);
    if sizes.week_column > 0.0 {
        layers.push(placed(
            text(
                said.week,
                sizes.week_word,
                LINE,
                kit::MANROPE_SEMIBOLD,
                FAINT.get(),
            ),
            (grid.week_centre, grid.letters_middle),
            sizes.week_word * LINE,
            Horizontal::Center,
            width,
        ));
    }
    for (letter, x) in said.letters.into_iter().zip(grid.columns) {
        layers.push(placed(
            text(letter, sizes.letter, LINE, sizes.letter_font, FAINT.get()),
            (x, grid.letters_middle),
            sizes.letter * LINE,
            Horizontal::Center,
            width,
        ));
    }
    let radius = sizes.radius;
    for week in weeks {
        if sizes.week_column > 0.0 {
            layers.push(placed(
                text(
                    week.number.to_string(),
                    sizes.week_number,
                    MONO_LINE,
                    MARTIAN,
                    FAINT.get(),
                ),
                (grid.week_centre, week.middle),
                sizes.week_number * MONO_LINE,
                Horizontal::Center,
                width,
            ));
        }
        for cell in &week.days {
            let (today, busy, in_month, outlined) =
                (cell.today, cell.busy, cell.in_month, cell.outlined);
            let rect = cell.rect;
            let dot_middle = cell.dot_middle - rect.y;
            let out = OUTLINE_OUT + OUTLINE;
            let marks = drawn_out(rect.width, rect.height, out, move |f, s| {
                let bounds = Rectangle::new(Point::ORIGIN, s);
                if today {
                    let inset = TODAY_RING / 2.0;
                    let ring = Rectangle::new(
                        Point::new(inset, inset),
                        Size::new(s.width - TODAY_RING, s.height - TODAY_RING),
                    );
                    f.stroke(
                        &kit::rounded(ring, radius - inset),
                        Stroke {
                            width: TODAY_RING,
                            ..stroke(TODAY_RING, ACCENT.get())
                        },
                    );
                }
                if busy {
                    f.fill(
                        &Path::circle(Point::new(s.width / 2.0, dot_middle), DOT / 2.0),
                        if in_month { DOT_IN } else { DOT_AROUND },
                    );
                }
                if outlined {
                    let out = OUTLINE_OUT + OUTLINE / 2.0;
                    let outline = Rectangle::new(
                        Point::new(bounds.x - out, bounds.y - out),
                        Size::new(bounds.width + 2.0 * out, bounds.height + 2.0 * out),
                    );
                    f.stroke(
                        &kit::rounded(outline, radius + out),
                        stroke(OUTLINE, OUTLINE_COLOUR.get()),
                    );
                }
            });
            // White on the chosen day's fill; on light, the text.
            let ink = if cell.selected {
                crate::theme::ink(Color::WHITE)
            } else if !cell.in_month {
                FAINT.get()
            } else if cell.weekend {
                DIM.get()
            } else {
                TEXT.get()
            };
            let number = container(text(
                cell.date.day().to_string(),
                sizes.number,
                1.0,
                MARTIAN,
                ink,
            ))
            .width(Length::Fill)
            .align_x(Horizontal::Center)
            .padding(Padding {
                top: cell.number_middle - sizes.number / 2.0 - rect.y,
                ..Padding::ZERO
            });
            let (selected, chosen) = (
                cell.selected,
                if cell.today { TODAY_CHOSEN } else { DAY_CHOSEN },
            );
            let picked = pick(cell.date);
            let pressed = button(iced::widget::stack![marks, number])
                .padding(0)
                .width(rect.width)
                .height(rect.height)
                .style(move |_, status| {
                    let fill = if selected {
                        Some(chosen.get())
                    } else if style::lit(status) {
                        Some(DAY_LIT.get())
                    } else {
                        None
                    };
                    iced::widget::button::Style {
                        background: fill.map(Into::into),
                        border: style::round(radius),
                        ..iced::widget::button::Style::default()
                    }
                })
                .on_press(picked.clone());
            // The days are one stop, on the day the keyboard is on: its
            // outline says it holds the keyboard.
            let day: Element<'a, M> = match name.take_if(|_| cell.date == said.on) {
                Some(name) => control(pressed, said.id, Role::Button, name)
                    .node(|n| n.selected(cell.selected))
                    .focus(said.holds, said.on_focus.clone(), radius)
                    .ringless()
                    .activate(picked)
                    .into(),
                None => pressed.into(),
            };
            layers.push(at(day, rect.position()));
        }
    }
}

#[cfg(test)]
mod tests {
    use jiff::civil::date;

    use super::*;

    #[test]
    fn a_picker_shows_the_weeks_its_month_spans() {
        // December 2026 starts on a Tuesday: five weeks; August 2026 on a
        // Saturday: six; February 2027 on a Monday: four.
        assert_eq!(spanned(date(2026, 12, 1)), 5);
        assert_eq!(spanned(date(2026, 8, 1)), 6);
        assert_eq!(spanned(date(2027, 2, 1)), 4);
        assert_eq!(
            key(date(2026, 12, 15), Named::End),
            Some(date(2026, 12, 20))
        );
        assert_eq!(key(date(2026, 12, 15), Named::Enter), None);
    }
}
