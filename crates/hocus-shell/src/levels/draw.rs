//! The levels' surface, near the bar's bottom, as the 3.3 mockup draws it
//! at the larger sizes of #378.
//!
//! Full form: a row for the sound, the brightness and the battery (icon,
//! 8 px gauge with its gradient, value in tabular figures; a bolt in the
//! battery whenever the machine is on AC, the power profile's mark on its
//! corner; on battery, the time left in place of its percentage); no line
//! under them (#900); the group's bottom sits 61 px above the bar's, above
//! the footer's place. Mini form: the sound's vertical gauge, then the
//! battery's sign (26 × 15, filled to its level, a bolt on AC) over its
//! percentage, as the 3.7 mockup draws them, and under them the keyboard
//! layout's code in its button (with two layouts or more; 3.8). A row
//! whose service is missing is not drawn, and the group closes up from the
//! bottom.
//!
//! A gauge's length moves to a new value over 160 ms, CSS's `ease-out`;
//! with reduced motion, or on the CPU, it changes at once. The surface asks
//! to be drawn again only while one moves.
//!
//! Each row opens its popover (§9, [`crate::popover`]) with a click: the
//! sound's, the brightness's, the battery's; in the mini form the sound's
//! gauge and the battery's sign, a hover opening them too; the layout's
//! button asks for the next layout. An item lights up under the pointer
//! and while its popover is open, and wears a ring while it holds the
//! keyboard; the wheel over the sound's changes the volume, over the
//! brightness's the brightness, 5 % a notch. All of it draws this surface
//! alone.
//!
//! With boost (`[sound] boost`, #897), the sound's gauge goes to 150 %:
//! a thin notch marks 100 % two thirds along, and the fill beyond it is
//! amber.

use std::time::{Duration, Instant};

use hocus_link::{Form, LevelKey};
use iced::{
    Color, Font, Pixels, Point, Radians, Rectangle, Renderer, Size, Theme, alignment, font,
    keyboard, mouse,
    widget::{
        canvas::{self, Frame, Geometry, Path, Stroke, Style, gradient},
        text::{Alignment, LineHeight, Shaping},
    },
    window,
};

use super::model::{Band, Mark, RowValue, Snapshot, Words};
use crate::theme::Ink;
use crate::{
    clock::{self, motion::bezier},
    popover::{self, Item},
};

/// The surface: as wide as the bar inside its rim, from 41 px above the
/// bar's bottom; tall enough for its form's group (the full one while the
/// form switches), and the sound's item lit and ringed above it. The mini
/// form's grows by the keyboard layout's button and the gap over it when
/// it shows ([`mini_surface`]); it reaches down over the footer's place
/// (its bell and the user's avatar, 5.5), where it draws nothing.
pub const BOTTOM: i32 = 41;
pub const FULL_SURFACE: (u32, u32) = (194, 175);
pub const MINI_SURFACE: (u32, u32) = (54, 176);
/// The full group's bottom above the surface's: the footer's place.
const FULL_RAISE: f32 = 20.0;
/// The layout's button's bottom above the surface's: 14 px over the
/// footer's bell (5.5), the battery's percentage 14 px over it.
const KEY_BOTTOM: f32 = crate::footer::MINI_HEIGHT + MINI_GAP - BOTTOM as f32;
/// The mini group's: its battery's item, lit and ringed, 14 px over the
/// footer's bell without the layout's button (the 3.7 mockup's gap).
const MINI_RAISE: f32 = KEY_BOTTOM + 4.0;
const MINI_KEY: Size = crate::layouts::draw::MINI_BUTTON;
/// From the bar's inside edges to the group's: 12 px padding less the rim.
pub(crate) const SIDE: f32 = 11.0;

pub(crate) const MANROPE: Font = Font::with_name("Manrope");
pub(crate) const MANROPE_BOLD: Font = Font {
    weight: font::Weight::Bold,
    ..MANROPE
};
/// CSS's `normal` line height for Manrope.
pub(crate) const LINE: f32 = 1.366;
pub(crate) const VALUE: f32 = 14.5;
const MINI_VALUE: f32 = 14.0;
const ROW: f32 = VALUE * LINE;
const ROW_GAP: f32 = 10.0;
const ICON: f32 = 18.0;
const ICON_GAP: f32 = 8.0;
/// The values' column, as wide as a percentage; wider, the three rows'
/// alike, while the battery's shows its time left ([`value_box`]).
const VALUE_BOX: f32 = 36.0;
const GAUGE: f32 = 8.0;
const MINI_GAUGE: f32 = 48.0;
/// The mini form's battery: its sign over its percentage, 4 px apart, in
/// a 44 × 46 item 14 px under the gauge's.
const MINI_SIGN: Size = Size::new(26.0, 15.0);
const SIGN_GAP: f32 = 4.0;
const MINI_BATTERY: Size = Size::new(44.0, 46.0);
const MINI_GAP: f32 = 14.0;

/// The sound's item: the whole row in the full form (30 px, 6 px past the
/// group's sides), around the gauge in the mini (44 × 64), as the 3.4
/// mockup's buttons; lit under the pointer, more while its popover is
/// open; the keyboard's ring 3 px wide, 2 px out, in the accent.
pub(crate) const ITEM_HEIGHT: f32 = 30.0;
pub(crate) const ITEM_OUT: f32 = 6.0;
pub(crate) const ITEM_RADIUS: f32 = 8.0;
const MINI_ITEM: Size = Size::new(44.0, 64.0);
pub(crate) const MINI_ITEM_RADIUS: f32 = 10.0;
pub(crate) const HOVER: Ink = Ink::Dark(Color::from_rgba8(255, 255, 255, 0.06));
pub(crate) const OPEN: Ink = Ink::Dark(Color::from_rgba8(255, 255, 255, 0.08));
pub(crate) const ACCENT: Ink = crate::theme::ACCENT;
/// The keyboard's ring (bar.md §11): 2 px wide, 3 px out from what holds
/// the keyboard; with what it rings, it never reaches further than their
/// sum, which the items' places leave room for.
pub(crate) use crate::ui::ring::{RING, RING_OUT};

pub(crate) const fn rgb(hex: u32) -> Color {
    Color::from_rgb8((hex >> 16) as u8, (hex >> 8) as u8, hex as u8)
}

/// `text`, `text.dim`, `text.faint` (bar.md §13).
pub(crate) const TEXT: Ink = crate::theme::TEXT;
pub(crate) const DIM: Ink = crate::theme::DIM;
pub(crate) const FAINT: Ink = crate::theme::FAINT;
pub(crate) const TRACK: Ink = Ink::Dark(Color::from_rgba8(255, 255, 255, 0.10));
pub(crate) const MUTED_FILL: Ink = Ink::Dark(Color::from_rgba8(255, 255, 255, 0.22));
/// `gauge.sound`, `gauge.light`, `gauge.battery`, and the battery's low
/// and critical ones, from the left (or the bottom) to the right (the top).
pub(crate) const SOUND: (Color, Color) = (rgb(0x5B8DEF), rgb(0x8FB3FF));
const LIGHT: (Color, Color) = (rgb(0xE8B44E), rgb(0xFFE08A));
pub(crate) const LIGHT_GAUGE: (Color, Color) = LIGHT;
const BATTERY: (Color, Color) = (rgb(0x3FA66B), rgb(0x7EE0A0));
pub(crate) const LOW: (Color, Color) = (rgb(0xE8A13A), rgb(0xF5C46E));
pub(crate) const CRITICAL: (Color, Color) = (rgb(0xE5793F), rgb(0xF7B98A));
/// The sound's fill above 100 %, with boost (#897).
pub(crate) const BOOSTED: Color = rgb(0xF5B44A);
/// The notch at 100 %: 2 px, 3 px past the track on each side.
pub(crate) const NOTCH: Ink = Ink::Dark(Color::from_rgba8(255, 255, 255, 0.55));
pub(crate) const NOTCH_WIDTH: f32 = 2.0;
pub(crate) const NOTCH_OUT: f32 = 3.0;
/// The battery's green, its level's as the gauges' (the same in both
/// themes, #1046 §5), and the bolt's.
pub(crate) const BOLT: Ink = Ink::Fixed(rgb(0x7EE0A0));
/// The bolt's outline over a battery's fill, which stays as drawn.
const BOLT_EDGE: Ink = Ink::Fixed(rgb(0x0B1020));
/// The power profile's marks on the battery (#900): the power saver's
/// leaf, performance's flame.
const LEAF: Ink = Ink::Dark(rgb(0x7EE0A0));
const FLAME: Ink = Ink::Dark(rgb(0xF2945B));
const FLAME_HEART: Ink = Ink::Dark(rgb(0xFFD6AE));
/// A mark's box, and its centre from the battery icon's top left: on the
/// icon's top right corner, clear of its outline, its tip and the gauge.
const MARK: f32 = 8.0;
const MARK_AT: (f32, f32) = (20.0, 2.5);

/// A gauge's motion: 160 ms, `ease-out`.
const MOVE: Duration = Duration::from_millis(160);
const EASE_OUT: (f32, f32, f32, f32) = (0.0, 0.0, 0.58, 1.0);

/// The levels of one bar, as the shell sees them at its last update.
#[derive(Debug, Clone)]
pub struct Levels {
    /// The forms to draw and their opacity (two while the bar switches).
    pub forms: Vec<(Form, f32)>,
    /// The bar's width as drawn now; the surface's right edge is the
    /// bar's inside right edge.
    pub bar_width: f32,
    pub motion: bool,
    pub words: Words,
    /// Without glass: the bar's opaque colour behind (no alpha on the CPU).
    pub backdrop: Option<Color>,
    /// Its bar's output: where its items are in the bar's frame, for the
    /// popovers.
    pub bar: String,
}

/// A gauge's length, moving or still.
#[derive(Debug, Clone, Copy, Default)]
struct Tween {
    from: f32,
    to: f32,
    since: Option<Instant>,
}

impl Tween {
    fn at(&self, now: Instant) -> f32 {
        let Some(since) = self.since else {
            return self.to;
        };
        let t = now.saturating_duration_since(since).as_secs_f32() / MOVE.as_secs_f32();
        if t >= 1.0 {
            self.to
        } else {
            self.from + (self.to - self.from) * bezier(EASE_OUT, t)
        }
    }

    fn moving(&self, now: Instant) -> bool {
        self.since
            .is_some_and(|since| now.saturating_duration_since(since) < MOVE)
    }

    /// Toward `to` from where it is at `now`; at once without motion, or
    /// when it was not shown.
    fn toward(&mut self, to: Option<f32>, now: Instant, motion: bool, shown: bool) {
        let Some(to) = to.map(|t| t.clamp(0.0, hocus_sound::boost::BOOST_MOST)) else {
            return;
        };
        if to == self.to {
            return;
        }
        *self = if motion && shown {
            Self {
                from: self.at(now),
                to,
                since: Some(now),
            }
        } else {
            Self {
                from: to,
                to,
                since: None,
            }
        };
    }
}

/// What the surface keeps between draws.
#[derive(Debug, Default)]
pub struct State {
    levels: Snapshot,
    /// The battery's time left as its row shows it, and the values'
    /// column it asks for.
    left: Option<(String, f32)>,
    /// Sound, brightness, battery.
    gauges: [Tween; 3],
    at: Option<Instant>,
    /// The `0`'s advance of the values' fonts, for tabular figures.
    zero: Option<(f32, f32)>,
    /// The pointer on the surface; the item it is on; and where it was
    /// last seen, in the bar's frame.
    pointer: Option<Point>,
    hover: Option<Item>,
    last: Option<Point>,
    /// The wheel and the touchpad, counted as the lists' (the kit's).
    wheel: popover::kit::Wheel,
    /// The keyboard layout's button (the mini form).
    keyboard: crate::layouts::draw::RowState,
}

impl State {
    /// Whether the layout's button shows.
    fn keys(&self) -> bool {
        self.keyboard.layout.is_some()
    }
}

/// The mini form's surface, with the layout's button (`keys`) or not.
pub fn mini_surface(keys: bool) -> (u32, u32) {
    let more = if keys {
        (MINI_KEY.height + MINI_GAP + KEY_BOTTOM - MINI_RAISE) as u32
    } else {
        0
    };
    (MINI_SURFACE.0, MINI_SURFACE.1 + more)
}

impl<Message> canvas::Program<Message> for Levels {
    type State = State;

    fn update(
        &self,
        state: &mut State,
        event: &iced::Event,
        bounds: Rectangle,
        cursor: mouse::Cursor,
    ) -> Option<canvas::Action<Message>> {
        let now = match event {
            iced::Event::Window(window::Event::RedrawRequested(now)) => *now,
            iced::Event::Mouse(event) => return self.mouse(state, event, bounds, cursor),
            iced::Event::Keyboard(keyboard::Event::KeyPressed {
                key,
                modifiers,
                text,
                ..
            }) => {
                return popover::key(key, *modifiers, text.as_deref())
                    .then(|| canvas::Action::request_redraw().and_capture());
            }
            _ => return None,
        };
        let levels = super::snapshot();
        let before = state.levels;
        if levels != before {
            // The battery's value and mark, for the tests (#900).
            tracing::debug!(
                battery = ?levels.battery.map(|b| b.value()),
                mark = ?levels.mark(),
                "the levels' surface shows the change"
            );
        }
        let targets = [
            (levels.sound.map(|s| s.volume), before.sound.is_some()),
            (levels.brightness, before.brightness.is_some()),
            (levels.battery.map(|b| b.percent), before.battery.is_some()),
        ];
        let shown = state.at.is_some();
        for (gauge, (to, was)) in state.gauges.iter_mut().zip(targets) {
            gauge.toward(to, now, self.motion, shown && was);
        }
        state.levels = levels;
        state.at = Some(now);
        state
            .keyboard
            .refresh(&crate::layouts::snapshot(), FULL_SURFACE.0 as f32);
        let left = levels.battery.and_then(|b| match b.value() {
            RowValue::Left(left) => Some(left),
            RowValue::Percent(_) => None,
        });
        if state.left.as_ref().map(|(l, _)| l) != left.as_ref() {
            state.left = left.map(|left| {
                let column = value_box(|text| popover::kit::measure(text, VALUE, MANROPE), &left);
                (left, column)
            });
        }
        // The connections sit above the group: they follow its top.
        let (full, mini) = group_tops(&levels, state.keys());
        crate::network::draw::levels_moved(
            &self.bar,
            (full + self.lift(Form::Full), mini + self.lift(Form::Mini)),
        );
        if state.zero.is_none()
            && let Ok(mut system) = iced::advanced::graphics::text::font_system().write()
        {
            let mut zero = |font, size| clock::measure(system.raw(), font, size, size * LINE);
            state.zero = zero(MANROPE, VALUE)
                .zip(zero(MANROPE_BOLD, MINI_VALUE))
                .map(|(a, b)| (a.zero, b.zero));
        }
        state
            .gauges
            .iter()
            .any(|g| g.moving(now))
            .then(canvas::Action::request_redraw)
    }

    fn draw(
        &self,
        state: &State,
        renderer: &Renderer,
        _theme: &Theme,
        bounds: Rectangle,
        _cursor: mouse::Cursor,
    ) -> Vec<Geometry> {
        let mut frame = Frame::new(renderer, bounds.size());
        let under = crate::backdrop::under(renderer, bounds.size(), self.backdrop);
        let Some(at) = state.at else {
            return crate::backdrop::over(under, frame);
        };
        let right = bounds.width;
        let left = right + 2.0 - self.bar_width;
        let column = Rectangle::new(
            Point::new(left.max(0.0), 0.0),
            Size::new((right - left.max(0.0)).max(0.0), bounds.height),
        );
        let radius = match self.forms.first() {
            Some((Form::Mini, _)) => MINI_ITEM_RADIUS,
            _ => ITEM_RADIUS,
        };
        let size = bounds.size();
        let items = self.items(state, size);
        let in_bar: Vec<(Item, Rectangle)> = items
            .iter()
            .map(|(item, rect)| (*item, self.in_bar_rect(*rect, size)))
            .collect();
        let said = crate::a11y::Words::new(self.words.lang);
        let spots = in_bar
            .into_iter()
            .map(|(item, rect)| crate::ui::ring::Spot {
                node: node(said, item, &state.levels),
                ..crate::ui::ring::Spot::at(item, rect)
            })
            .collect();
        let declared = crate::ui::ring::Declared {
            spots,
            ..crate::ui::ring::Declared::default()
        };
        popover::with(|c| c.declare(&self.bar, hocus_link::LEVELS_NAMESPACE, declared));
        // Under the signs and gauges, which are drawn in the column's clip.
        crate::backdrop::layer(&mut frame, Rectangle::with_size(size), |f| {
            for (item, rect) in items {
                let radius = if item == Item::Keyboard {
                    crate::layouts::draw::MINI_RADIUS
                } else {
                    radius
                };
                let (open, focused) =
                    popover::with(|c| (c.shows(&self.bar, item), c.focused(&self.bar, item)));
                let lit = if open {
                    Some(OPEN)
                } else if state.hover == Some(item) {
                    Some(HOVER)
                } else {
                    None
                };
                if let Some(colour) = lit {
                    f.fill(
                        &Path::rounded_rectangle(rect.position(), rect.size(), radius.into()),
                        colour.get(),
                    );
                }
                if focused {
                    ring(f, rect, radius);
                }
            }
        });
        let gauges = state.gauges.map(|g| g.at(at));
        let (zero, zero_bold) = state.zero.unwrap_or((VALUE * 0.6, MINI_VALUE * 0.65));
        let mut drawn = Drawn {
            levels: &state.levels,
            time_left: state.left.as_ref().map(|(l, _)| l.as_str()),
            value_box: state.left.as_ref().map_or(VALUE_BOX, |(_, w)| *w),
            gauges,
            words: self.words,
            left: left + SIDE,
            right: right - SIDE,
            bottom: bounds.height,
            zero,
            zero_bold,
            keyboard: &state.keyboard,
        };
        frame.with_clip(column, |f| {
            for &(form, alpha) in &self.forms {
                drawn.bottom = bounds.height - self.lift(form);
                match form {
                    Form::Full => drawn.full(f, alpha),
                    Form::Mini => drawn.mini(f, (left + right) / 2.0, alpha),
                }
            }
        });
        crate::backdrop::over(under, frame)
    }

    /// A hand over the items, which a click acts on (#468).
    fn mouse_interaction(
        &self,
        state: &State,
        _bounds: Rectangle,
        _cursor: mouse::Cursor,
    ) -> mouse::Interaction {
        if state.hover.is_some() {
            mouse::Interaction::Pointer
        } else {
            mouse::Interaction::default()
        }
    }
}

impl Levels {
    /// Where the items are on the surface (`size`), those that show, if the
    /// bar is not switching.
    fn items(&self, state: &State, size: Size) -> Vec<(Item, Rectangle)> {
        let [(form, _)] = self.forms.as_slice() else {
            return Vec::new();
        };
        if state.at.is_none() {
            return Vec::new();
        }
        let levels = &state.levels;
        let right = size.width;
        let left = right + 2.0 - self.bar_width;
        let mut items = Vec::new();
        // The group's foot, over the tray's (5.14).
        let size = Size::new(size.width, size.height - self.lift(*form));
        match form {
            Form::Full => {
                let [battery, light, sound] = full_rows(levels, size.height);
                let (from, to) = (left + SIDE - ITEM_OUT, right - SIDE + ITEM_OUT);
                let row = |top: f32, bottom: f32| {
                    Rectangle::new(Point::new(from, top), Size::new(to - from, bottom - top))
                };
                let half = ITEM_HEIGHT / 2.0;
                // Without a battery, nothing here opens the power modes
                // (#900), as in the mini form: Settings › Power has them.
                for (item, middle) in [
                    (Item::Sound, sound),
                    (Item::Brightness, light),
                    (Item::Battery, battery),
                ] {
                    if let Some(middle) = middle {
                        items.push((item, row(middle - half, middle + half)));
                    }
                }
            }
            Form::Mini => {
                let centre = (left + right) / 2.0;
                if levels.sound.is_some() {
                    let middle =
                        mini_gauge_bottom(levels, size.height, state.keys()) - MINI_GAUGE / 2.0;
                    items.push((
                        Item::Sound,
                        Rectangle::new(
                            Point::new(
                                centre - MINI_ITEM.width / 2.0,
                                middle - MINI_ITEM.height / 2.0,
                            ),
                            MINI_ITEM,
                        ),
                    ));
                }
                if levels.battery.is_some() {
                    let bottom = size.height - mini_raise(state.keys()) + mini_battery_pad();
                    items.push((
                        Item::Battery,
                        Rectangle::new(
                            Point::new(
                                centre - MINI_BATTERY.width / 2.0,
                                bottom - MINI_BATTERY.height,
                            ),
                            MINI_BATTERY,
                        ),
                    ));
                }
                if state.keys() {
                    items.push((Item::Keyboard, mini_key(centre, size.height)));
                }
            }
        }
        items
    }

    /// How far `form`'s group goes up over the tray (5.14).
    fn lift(&self, form: Form) -> f32 {
        crate::tray::draw::lift(&self.bar, form)
    }

    /// A point of the surface (`size`) in the bar's frame: the surface's
    /// right edge is 1 px inside the bar's, its bottom [`BOTTOM`] px above
    /// the bar's.
    fn in_bar(&self, at: Point, size: Size) -> Point {
        Point::new(
            at.x - size.width - 1.0,
            popover::with(|c| c.bar_height(&self.bar)) - BOTTOM as f32 - size.height + at.y,
        )
    }

    fn in_bar_rect(&self, rect: Rectangle, size: Size) -> Rectangle {
        Rectangle::new(self.in_bar(rect.position(), size), rect.size())
    }

    /// The pointer on the surface: an item lights up, its popover opens or
    /// stays; the wheel over the sound's or the brightness's changes it.
    fn mouse<Message>(
        &self,
        state: &mut State,
        event: &mouse::Event,
        bounds: Rectangle,
        cursor: mouse::Cursor,
    ) -> Option<canvas::Action<Message>> {
        let size = bounds.size();
        let at = pointer(event, bounds, cursor, state.pointer);
        state.pointer = at;
        let under = at.and_then(|at| {
            self.items(state, size)
                .into_iter()
                .find(|(_, rect)| rect.contains(at))
        });
        let over = under.map(|(item, _)| item);
        match event {
            mouse::Event::CursorEntered | mouse::Event::CursorMoved { .. } => {
                let at = at?;
                let bar_at = self.in_bar(at, size);
                state.last = Some(bar_at);
                if over == state.hover {
                    if over.is_none() {
                        popover::event(popover::Event::Pointer { at: bar_at });
                    }
                    return None;
                }
                if state.hover.take().is_some() {
                    popover::event(popover::Event::ItemLeave { at: bar_at });
                }
                state.hover = over;
                if let Some((item, rect)) = under {
                    popover::event(popover::Event::ItemEnter {
                        bar: self.bar.clone(),
                        item,
                        rect: self.in_bar_rect(rect, size),
                    });
                }
                Some(canvas::Action::request_redraw())
            }
            mouse::Event::CursorLeft => {
                state.hover.take()?;
                let at = state.last.unwrap_or_default();
                popover::event(popover::Event::ItemLeave { at });
                Some(canvas::Action::request_redraw())
            }
            mouse::Event::ButtonPressed(mouse::Button::Left) => {
                let event = match under {
                    Some((item, rect)) => popover::Event::ItemPress {
                        bar: self.bar.clone(),
                        item,
                        rect: self.in_bar_rect(rect, size),
                    },
                    None => popover::Event::PressElsewhere,
                };
                popover::event(event);
                Some(canvas::Action::request_redraw().and_capture())
            }
            mouse::Event::WheelScrolled { delta } => {
                let (up, down) = match over {
                    Some(Item::Sound) => (LevelKey::VolumeUp, LevelKey::VolumeDown),
                    Some(Item::Brightness) => (LevelKey::BrightnessUp, LevelKey::BrightnessDown),
                    _ => return None,
                };
                let notches = state.wheel.notches(delta);
                for _ in 0..notches.unsigned_abs() {
                    super::key(if notches > 0 { up } else { down });
                }
                Some(canvas::Action::capture())
            }
            _ => None,
        }
    }
}

/// Where the pointer is on a canvas at `bounds` as of `event`, which was
/// at `before`: iced hands every event of a batch the cursor as it is after
/// the batch, which may have left already when a press and a move away
/// came together.
pub(crate) fn pointer(
    event: &mouse::Event,
    bounds: Rectangle,
    cursor: mouse::Cursor,
    before: Option<Point>,
) -> Option<Point> {
    match event {
        mouse::Event::CursorMoved { position } => {
            Some(Point::new(position.x - bounds.x, position.y - bounds.y))
        }
        mouse::Event::CursorEntered => crate::pointer::on_enter(cursor).position_in(bounds),
        mouse::Event::CursorLeft => None,
        _ => before,
    }
}

/// The full form's rows' middles, from the surface's bottom: the
/// battery's, the brightness's and the sound's, each if it shows.
fn full_rows(levels: &Snapshot, bottom: f32) -> [Option<f32>; 3] {
    let mut bottom = bottom - FULL_RAISE;
    let mut middles = [None; 3];
    let shown = [
        levels.battery.is_some(),
        levels.brightness.is_some(),
        levels.sound.is_some(),
    ];
    for (middle, shown) in middles.iter_mut().zip(shown) {
        if shown {
            *middle = Some(bottom - ROW / 2.0);
            bottom -= ROW + ROW_GAP;
        }
    }
    middles
}

/// How far above the surface's bottom the group's top is, in the full
/// form and in the mini: its first row's item (30 px) in the full form, the
/// gauge (or the battery's item, or the layout's button: `keys`) in the
/// mini; nothing shown, the group's bottom.
pub fn group_tops(levels: &Snapshot, keys: bool) -> (f32, f32) {
    let height = FULL_SURFACE.1 as f32;
    let rows = full_rows(levels, height);
    let full = match rows.iter().flatten().copied().reduce(f32::min) {
        Some(middle) => height - (middle - ITEM_HEIGHT / 2.0),
        None => FULL_RAISE,
    };
    let height = mini_surface(keys).1 as f32;
    let mini = match (levels.sound, levels.battery) {
        (Some(_), _) => height - (mini_gauge_bottom(levels, height, keys) - MINI_GAUGE),
        (None, Some(_)) => mini_raise(keys) - mini_battery_pad() + MINI_BATTERY.height,
        (None, None) if keys => KEY_BOTTOM + MINI_KEY.height,
        (None, None) => KEY_BOTTOM,
    };
    (full, mini)
}

/// The mini form's battery's percentage's bottom above the surface's:
/// 14 px over the layout's button when it shows (`keys`).
fn mini_raise(keys: bool) -> f32 {
    if keys {
        KEY_BOTTOM + MINI_KEY.height + MINI_GAP
    } else {
        MINI_RAISE
    }
}

/// The layout's button, centred on `centre`, over a surface `bottom` tall.
fn mini_key(centre: f32, bottom: f32) -> Rectangle {
    Rectangle::new(
        Point::new(
            centre - MINI_KEY.width / 2.0,
            bottom - KEY_BOTTOM - MINI_KEY.height,
        ),
        MINI_KEY,
    )
}

/// The mini form's battery's sign and percentage, together.
fn mini_battery_content() -> f32 {
    MINI_SIGN.height + SIGN_GAP + MINI_VALUE * LINE
}

/// Its item's room above and under them.
fn mini_battery_pad() -> f32 {
    (MINI_BATTERY.height - mini_battery_content()) / 2.0
}

/// The mini form's sound gauge's bottom: 14 px over the battery's item;
/// without it, its item 14 px over the layout's button (`keys`), or over
/// the footer's bell.
fn mini_gauge_bottom(levels: &Snapshot, bottom: f32, keys: bool) -> f32 {
    let lit = (MINI_ITEM.height - MINI_GAUGE) / 2.0;
    match levels.battery {
        Some(_) => bottom - mini_raise(keys) + mini_battery_pad() - MINI_BATTERY.height - MINI_GAP,
        None if keys => bottom - KEY_BOTTOM - MINI_KEY.height - MINI_GAP - lit,
        None => bottom - KEY_BOTTOM - lit,
    }
}

/// A level's item as screen readers read it, `levels` as it shows them:
/// the volume and the brightness sliders, the battery's charge.
pub fn node(words: crate::a11y::Words, item: Item, levels: &Snapshot) -> Option<hocus_a11y::Node> {
    use hocus_a11y::{Act, Node, Role};
    let key = crate::ui::items::key(item);
    Some(match item {
        Item::Sound => {
            let sound = levels.sound?;
            let value = if sound.muted {
                words.muted().to_owned()
            } else {
                words.percent(sound.volume)
            };
            let most = hocus_sound::boost::most(levels.boost);
            Node::new(key, Role::Slider, words.volume())
                .value(value)
                .range(f64::from(sound.volume), 0.0, f64::from(most), Some(5.0))
                .act(Act::Click)
                .act(Act::Increment)
                .act(Act::Decrement)
        }
        Item::Brightness => {
            let brightness = levels.brightness?;
            Node::new(key, Role::Slider, Words::new(words.lang()).brightness())
                .value(words.percent(brightness))
                .range(f64::from(brightness), 0.0, 100.0, Some(5.0))
                .act(Act::Click)
                .act(Act::Increment)
                .act(Act::Decrement)
        }
        Item::Battery => {
            let battery = levels.battery?;
            Node::new(key, Role::ProgressBar, words.battery())
                .value(words.battery_value(&battery, levels))
                .range(f64::from(battery.shown()), 0.0, 100.0, None)
                .act(Act::Click)
        }
        Item::Keyboard => {
            let layout = crate::layouts::snapshot().shown().map(|l| l.name.clone())?;
            crate::network::draw::node(words, item, None, None, Some(&layout))?
        }
        _ => return None,
    })
}

/// The keyboard's ring around `rect` (bar.md §11): the kit's.
pub(crate) use crate::ui::ring::draw as ring;

/// One draw of the levels.
struct Drawn<'a> {
    levels: &'a Snapshot,
    /// The battery's time left, shown in place of its percentage.
    time_left: Option<&'a str>,
    /// The values' column.
    value_box: f32,
    /// The gauges' lengths as drawn now, in percent.
    gauges: [f32; 3],
    words: Words,
    /// The full group's sides, in the surface's coordinates.
    left: f32,
    right: f32,
    bottom: f32,
    zero: f32,
    zero_bold: f32,
    /// The keyboard layout's button.
    keyboard: &'a crate::layouts::draw::RowState,
}

impl Drawn<'_> {
    fn full(&self, f: &mut Frame, alpha: f32) {
        let levels = self.levels;
        let middles = full_rows(levels, self.bottom);
        let band = levels.battery.map_or(Band::Ok, |b| b.band());
        let track_at = |middle: f32| {
            let x = self.left + ICON + ICON_GAP;
            Rectangle::new(
                Point::new(x, middle - GAUGE / 2.0),
                Size::new(self.right - self.value_box - ICON_GAP - x, GAUGE),
            )
        };
        let row = |f: &mut Frame,
                   middle: f32,
                   icon: Icon,
                   (gauge, scale): (f32, Scale),
                   fill: Fill,
                   value: Value| {
            icon.draw(f, Point::new(self.left, middle - ICON / 2.0), alpha);
            bar(
                f,
                track_at(middle),
                (gauge, scale),
                fill,
                Direction::Right,
                alpha,
            );
            value.draw(f, Point::new(self.right, middle), self.zero, alpha);
        };
        if let (Some(battery), Some(middle)) = (levels.battery, middles[0]) {
            let (fill, colour) = match band {
                Band::Ok => (BATTERY, DIM.get()),
                Band::Low => (LOW, LOW.1),
                Band::Critical => (CRITICAL, CRITICAL.1),
            };
            let value = match self.time_left {
                Some(left) => Value::Text(left, colour),
                None => Value::Number(battery.shown(), colour),
            };
            row(
                f,
                middle,
                Icon::Battery {
                    bolt: battery.bolt(),
                    mark: levels.mark(),
                },
                (self.gauges[2], Scale::Plain),
                Fill::Gradient(fill),
                value,
            );
            if let Some(limit) = levels.charge_limit {
                limit_mark(f, track_at(middle), limit, alpha);
            }
        }
        if let (Some(brightness), Some(middle)) = (levels.brightness, middles[1]) {
            let value = Value::Number(brightness.round() as u32, DIM.get());
            row(
                f,
                middle,
                Icon::Sun,
                (self.gauges[1], Scale::Plain),
                Fill::Gradient(LIGHT),
                value,
            );
        }
        if let (Some(sound), Some(middle)) = (levels.sound, middles[2]) {
            let (fill, value) = if sound.muted {
                (
                    Fill::Flat(MUTED_FILL.get()),
                    Value::Text(self.words.muted(), FAINT.get()),
                )
            } else {
                (
                    Fill::Gradient(SOUND),
                    Value::Number(sound.volume.round() as u32, DIM.get()),
                )
            };
            row(
                f,
                middle,
                Icon::Speaker { muted: sound.muted },
                (self.gauges[0], Scale::of(levels.boost)),
                fill,
                value,
            );
        }
    }

    fn mini(&self, f: &mut Frame, centre: f32, alpha: f32) {
        let bottom = self.bottom;
        let levels = self.levels;
        let keys = self.keyboard.layout.is_some();
        if keys {
            crate::layouts::draw::mini(f, mini_key(centre, bottom), self.keyboard, alpha);
        }
        let raise = mini_raise(keys);
        if let Some(battery) = levels.battery {
            let colour = band_colour(battery.band());
            let digits = battery.shown().to_string();
            let middle = bottom - raise - MINI_VALUE * LINE / 2.0;
            let mut x = centre - self.zero_bold * digits.len() as f32 / 2.0;
            for ch in digits.chars() {
                cell(
                    f,
                    ch,
                    x + self.zero_bold / 2.0,
                    middle,
                    MINI_VALUE,
                    MANROPE_BOLD,
                    faded(colour, alpha),
                );
                x += self.zero_bold;
            }
            let top = bottom - raise - mini_battery_content();
            battery_sign(
                f,
                Rectangle::new(Point::new(centre - MINI_SIGN.width / 2.0, top), MINI_SIGN),
                Sign {
                    percent: battery.percent,
                    fill: colour,
                    bolt: battery.bolt(),
                    outline: 1.6,
                },
                alpha,
            );
        }
        if let Some(sound) = levels.sound {
            let bottom = mini_gauge_bottom(levels, bottom, keys);
            let fill = if sound.muted {
                Fill::Flat(MUTED_FILL.get())
            } else {
                Fill::Gradient(SOUND)
            };
            let track = Rectangle::new(
                Point::new(centre - GAUGE / 2.0, bottom - MINI_GAUGE),
                Size::new(GAUGE, MINI_GAUGE),
            );
            let scale = Scale::of(levels.boost);
            bar(
                f,
                track,
                (self.gauges[0], scale),
                fill,
                Direction::Up,
                alpha,
            );
        }
    }
}

/// The charge limit's mark on the battery's gauge (#896): a 2 px line
/// across the track at `limit` percent, `text` at 70 %.
fn limit_mark(f: &mut Frame, track: Rectangle, limit: u8, alpha: f32) {
    let x = track.x + track.width * f32::from(limit.min(100)) / 100.0;
    f.fill_rectangle(
        Point::new(x - LIMIT_MARK / 2.0, track.y),
        Size::new(LIMIT_MARK, track.height),
        faded(TEXT.get(), 0.7 * alpha),
    );
}

/// The charge limit's mark's width.
const LIMIT_MARK: f32 = 2.0;

#[derive(Debug, Clone, Copy)]
enum Fill {
    Gradient((Color, Color)),
    Flat(Color),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Direction {
    Right,
    Up,
}

/// A gauge's scale: to 100 %, or the sound's with boost, to 150 % (#897).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Scale {
    Plain,
    Boost,
}

impl Scale {
    fn of(boost: bool) -> Self {
        if boost { Self::Boost } else { Self::Plain }
    }
}

/// A gauge: its track, rounded, and its fill to `percent` on its `scale`,
/// from the left or from the bottom; with boost, the notch at 100 % and
/// the fill beyond it amber.
fn bar(
    f: &mut Frame,
    track: Rectangle,
    (percent, scale): (f32, Scale),
    fill: Fill,
    way: Direction,
    alpha: f32,
) {
    let radius = GAUGE / 2.0;
    f.fill(
        &Path::rounded_rectangle(track.position(), track.size(), radius.into()),
        faded(TRACK.get(), alpha),
    );
    let boost = scale == Scale::Boost;
    let share = hocus_sound::boost::share_of(percent, boost);
    fill_to(f, track, share, fill, way, alpha, boost);
    if boost {
        notch(f, track, way, alpha);
    }
}

/// The notch at 100 % across a boosted gauge's track.
fn notch(f: &mut Frame, track: Rectangle, way: Direction, alpha: f32) {
    let mark = hocus_sound::boost::MARK;
    let rect = match way {
        Direction::Right => Rectangle::new(
            Point::new(
                track.x + track.width * mark - NOTCH_WIDTH / 2.0,
                track.y - NOTCH_OUT,
            ),
            Size::new(NOTCH_WIDTH, track.height + 2.0 * NOTCH_OUT),
        ),
        Direction::Up => Rectangle::new(
            Point::new(
                track.x - NOTCH_OUT,
                track.y + track.height * (1.0 - mark) - NOTCH_WIDTH / 2.0,
            ),
            Size::new(track.width + 2.0 * NOTCH_OUT, NOTCH_WIDTH),
        ),
    };
    f.fill(
        &Path::rounded_rectangle(rect.position(), rect.size(), (NOTCH_WIDTH / 2.0).into()),
        faded(NOTCH.get(), alpha),
    );
}

/// A gauge's fill to `share` of its track; with `boost` and past 100 %,
/// its gradient ends at 100 % and the rest is amber, drawn under it.
fn fill_to(
    f: &mut Frame,
    track: Rectangle,
    share: f32,
    fill: Fill,
    way: Direction,
    alpha: f32,
    boost: bool,
) {
    let radius = GAUGE / 2.0;
    let mark = hocus_sound::boost::MARK;
    if boost
        && share > mark
        && let Fill::Gradient(colours) = fill
    {
        fill_to(f, track, share, Fill::Flat(BOOSTED), way, alpha, false);
        // The gradient to 100 %, its end square where the amber starts.
        let path = match way {
            Direction::Right => Path::rounded_rectangle(
                track.position(),
                Size::new(track.width * mark, track.height),
                iced::border::Radius {
                    top_left: radius,
                    top_right: 0.0,
                    bottom_right: 0.0,
                    bottom_left: radius,
                },
            ),
            Direction::Up => track_below(track, track.y + track.height * (1.0 - mark)),
        };
        let (start, end) = match way {
            Direction::Right => {
                let y = track.center_y();
                (
                    Point::new(track.x, y),
                    Point::new(track.x + track.width * mark, y),
                )
            }
            Direction::Up => {
                let x = track.center_x();
                let bottom = track.y + track.height;
                (
                    Point::new(x, bottom),
                    Point::new(x, bottom - track.height * mark),
                )
            }
        };
        let gradient = gradient::Linear::new(start, end)
            .add_stop(0.0, faded(colours.0, alpha))
            .add_stop(1.0, faded(colours.1, alpha));
        f.fill(&path, canvas::Fill::from(gradient));
        return;
    }
    let (rect, start, end) = match way {
        Direction::Right => {
            let w = track.width * share;
            let rect = Rectangle::new(track.position(), Size::new(w, track.height));
            let y = track.center_y();
            (rect, Point::new(track.x, y), Point::new(track.x + w, y))
        }
        Direction::Up => {
            let h = track.height * share;
            let rect = Rectangle::new(
                Point::new(track.x, track.y + track.height - h),
                Size::new(track.width, h),
            );
            let x = track.center_x();
            (rect, Point::new(x, rect.y + h), Point::new(x, rect.y))
        }
    };
    if rect.width < 0.25 || rect.height < 0.25 {
        return;
    }
    // Across, the fill is rounded at both ends, as the mockup's; upward,
    // it is the track's shape cut flat at its level (drawn as that shape:
    // the CPU renderer does not clip a canvas's paths).
    let path = match way {
        Direction::Right => Path::rounded_rectangle(
            rect.position(),
            rect.size(),
            radius.min(rect.width / 2.0).into(),
        ),
        Direction::Up => track_below(track, rect.y),
    };
    match fill {
        Fill::Gradient((from, to)) => {
            let gradient = gradient::Linear::new(start, end)
                .add_stop(0.0, faded(from, alpha))
                .add_stop(1.0, faded(to, alpha));
            f.fill(&path, canvas::Fill::from(gradient));
        }
        Fill::Flat(colour) => f.fill(&path, faded(colour, alpha)),
    }
}

/// The part of an upright track (rounded at its ends, as wide as their
/// diameter) below `top`: its outline, down its left side and up its right.
fn track_below(track: Rectangle, top: f32) -> Path {
    const STEPS: usize = 8;
    let radius = track.width / 2.0;
    let (centre, bottom) = (track.center_x(), track.y + track.height);
    let top = top.clamp(track.y, bottom);
    // The track's half width at `y`.
    let half = |y: f32| {
        let from_end = (y - track.y).min(bottom - y);
        if from_end >= radius {
            radius
        } else {
            let d = radius - from_end;
            (radius * radius - d * d).max(0.0).sqrt()
        }
    };
    // Points close together in the rounded ends, none needed between.
    let span =
        |from: f32, to: f32| (0..=STEPS).map(move |i| from + (to - from) * i as f32 / STEPS as f32);
    let mut ys = vec![top];
    if top < track.y + radius {
        ys.extend(span(top, track.y + radius));
    }
    ys.extend(span(top.max(bottom - radius), bottom));
    Path::new(|p| {
        p.move_to(Point::new(centre - half(top), top));
        for &y in &ys {
            p.line_to(Point::new(centre - half(y), y));
        }
        for &y in ys.iter().rev() {
            p.line_to(Point::new(centre + half(y), y));
        }
        p.close();
    })
}

/// A value at the right of its row.
#[derive(Debug, Clone, Copy)]
enum Value<'a> {
    /// Tabular figures: each in a cell as wide as a `0`.
    Number(u32, Color),
    Text(&'a str, Color),
}

impl Value<'_> {
    fn draw(self, f: &mut Frame, right_middle: Point, zero: f32, alpha: f32) {
        match self {
            Self::Number(n, colour) => {
                let digits = n.to_string();
                let mut x = right_middle.x - zero * digits.len() as f32;
                for ch in digits.chars() {
                    cell(
                        f,
                        ch,
                        x + zero / 2.0,
                        right_middle.y,
                        VALUE,
                        MANROPE,
                        faded(colour, alpha),
                    );
                    x += zero;
                }
            }
            Self::Text(text, colour) => f.fill_text(canvas::Text {
                content: text.to_owned(),
                position: right_middle,
                max_width: f32::INFINITY,
                color: faded(colour, alpha),
                size: Pixels(VALUE),
                line_height: LineHeight::Relative(LINE),
                font: MANROPE,
                align_x: Alignment::Right,
                align_y: alignment::Vertical::Center,
                shaping: Shaping::Advanced,
            }),
        }
    }
}

/// The values' column while the battery's row shows `left` (#900), as
/// `width` measures text in the values' font: as wide as the widest time
/// under ten hours ("00 min"), or `left` when wider, never narrower than a
/// percentage's; whole pixels. One width for the three rows, which keeps
/// their gauges aligned, and still as the minutes go.
fn value_box(mut width: impl FnMut(&str) -> f32, left: &str) -> f32 {
    width("00 min").max(width(left)).ceil().max(VALUE_BOX)
}

/// `ch` centred on `x`, its line centred on `y`.
pub(crate) fn cell(f: &mut Frame, ch: char, x: f32, y: f32, size: f32, font: Font, colour: Color) {
    f.fill_text(canvas::Text {
        content: ch.to_string(),
        position: Point::new(x, y),
        max_width: f32::INFINITY,
        color: colour,
        size: Pixels(size),
        line_height: LineHeight::Relative(LINE),
        font,
        align_x: Alignment::Center,
        align_y: alignment::Vertical::Center,
        shaping: Shaping::Basic,
    });
}

/// The rows' icons, from the mockup's SVGs (a 24-unit box drawn 18 px).
#[derive(Debug, Clone, Copy)]
enum Icon {
    Speaker { muted: bool },
    Sun,
    Battery { bolt: bool, mark: Option<Mark> },
}

impl Icon {
    fn draw(self, f: &mut Frame, at: Point, alpha: f32) {
        // The SVGs' units, drawn in a box `scale` px a unit.
        let line = |f: &mut Frame, scale: f32, width: f32, colour: Color, points: &[(f32, f32)]| {
            let p = |(x, y): (f32, f32)| Point::new(at.x + x * scale, at.y + y * scale);
            let path = Path::new(|b| {
                if let Some((first, rest)) = points.split_first() {
                    b.move_to(p(*first));
                    for point in rest {
                        b.line_to(p(*point));
                    }
                }
            });
            f.stroke(&path, stroke(width * scale, faded(colour, alpha)));
        };
        let s = ICON / 24.0;
        match self {
            Self::Speaker { muted } => {
                let colour = if muted { FAINT } else { TEXT };
                let cone = [
                    (11.0, 5.0),
                    (6.0, 9.0),
                    (2.0, 9.0),
                    (2.0, 15.0),
                    (6.0, 15.0),
                    (11.0, 19.0),
                    (11.0, 5.0),
                    (6.0, 9.0),
                ];
                line(f, s, 2.2, colour.get(), &cone);
                if muted {
                    line(f, s, 2.2, colour.get(), &[(16.0, 9.0), (21.0, 15.0)]);
                    line(f, s, 2.2, colour.get(), &[(21.0, 9.0), (16.0, 15.0)]);
                } else {
                    // `a5 5 0 0 1 0 7` from (15.5, 8.5): the circle's
                    // centre is 3.57 units left of the chord.
                    let half = 3.5_f32;
                    let cx = 15.5 - (25.0 - half * half).sqrt();
                    let angle = (half / 5.0).asin();
                    let arc = Path::new(|b| {
                        b.arc(canvas::path::Arc {
                            center: Point::new(at.x + cx * s, at.y + 12.0 * s),
                            radius: 5.0 * s,
                            start_angle: Radians(-angle),
                            end_angle: Radians(angle),
                        });
                    });
                    f.stroke(&arc, stroke(2.2 * s, faded(colour.get(), alpha)));
                }
            }
            Self::Sun => {
                let circle = Path::circle(Point::new(at.x + 12.0 * s, at.y + 12.0 * s), 4.0 * s);
                f.stroke(&circle, stroke(2.2 * s, faded(TEXT.get(), alpha)));
                for ray in [
                    [(12.0, 2.0), (12.0, 4.0)],
                    [(12.0, 20.0), (12.0, 22.0)],
                    [(2.0, 12.0), (4.0, 12.0)],
                    [(20.0, 12.0), (22.0, 12.0)],
                    [(4.9, 4.9), (6.3, 6.3)],
                    [(17.7, 17.7), (19.1, 19.1)],
                    [(4.9, 19.1), (6.3, 17.7)],
                    [(17.7, 6.3), (19.1, 4.9)],
                ] {
                    line(f, s, 2.2, TEXT.get(), &ray);
                }
            }
            Self::Battery { bolt, mark } => {
                // A 28 × 16 box, as wide as the others: centred.
                let s = ICON / 28.0;
                let top = at.y + (ICON - 16.0 * s) / 2.0;
                let body = Path::rounded_rectangle(
                    Point::new(at.x + 1.0 * s, top + 2.0 * s),
                    Size::new(22.0 * s, 12.0 * s),
                    (3.0 * s).into(),
                );
                f.stroke(&body, stroke(1.8 * s, faded(TEXT.get(), alpha)));
                let tip = Path::rounded_rectangle(
                    Point::new(at.x + 24.5 * s, top + 6.0 * s),
                    Size::new(2.0 * s, 4.0 * s),
                    (1.0 * s).into(),
                );
                f.fill(&tip, faded(TEXT.get(), alpha));
                if bolt {
                    // `M13.5 4 9 9h3.5l-1.5 4L15.5 8H12z`.
                    let at = Point::new(at.x, top);
                    let p = |(x, y): (f32, f32)| Point::new(at.x + x * s, at.y + y * s);
                    let path = polygon(&[
                        p((13.5, 4.0)),
                        p((9.0, 9.0)),
                        p((12.5, 9.0)),
                        p((11.0, 13.0)),
                        p((15.5, 8.0)),
                        p((12.0, 8.0)),
                    ]);
                    f.fill(&path, faded(BOLT.get(), alpha));
                }
                if let Some(mark) = mark {
                    let centre = Point::new(at.x + MARK_AT.0, at.y + MARK_AT.1);
                    profile_mark(f, centre, mark, alpha);
                }
            }
        }
    }
}

/// The power profile's mark (#900), `MARK` px, centred on `centre`: a
/// leaf, its stem toward the battery's corner, with a dark vein; or a
/// flame with a light heart.
fn profile_mark(f: &mut Frame, centre: Point, mark: Mark, alpha: f32) {
    // A 10-unit box.
    let s = MARK / 10.0;
    let p = |x: f32, y: f32| Point::new(centre.x + (x - 5.0) * s, centre.y + (y - 5.0) * s);
    match mark {
        Mark::Leaf => {
            // The popover's leaf, filled: from its stem at the bottom left
            // to its point at the top right.
            let leaf = Path::new(|b| {
                b.move_to(p(0.8, 9.2));
                b.bezier_curve_to(p(0.8, 4.0), p(4.0, 1.0), p(9.6, 0.4));
                b.bezier_curve_to(p(9.6, 6.0), p(6.4, 9.2), p(1.4, 9.2));
                b.close();
            });
            f.fill(&leaf, faded(LEAF.get(), alpha));
            f.stroke(
                &Path::line(p(1.2, 8.8), p(6.2, 3.8)),
                stroke(1.0 * s, faded(BOLT_EDGE.get(), alpha)),
            );
        }
        Mark::Flame => {
            // A flame, its tip leaning right, and a light heart low in it.
            let flame = Path::new(|b| {
                b.move_to(p(5.4, 0.0));
                b.bezier_curve_to(p(8.6, 2.6), p(9.4, 5.0), p(9.0, 7.0));
                b.bezier_curve_to(p(8.6, 9.0), p(7.0, 10.0), p(5.0, 10.0));
                b.bezier_curve_to(p(2.8, 10.0), p(1.0, 8.6), p(1.0, 6.6));
                b.bezier_curve_to(p(1.0, 5.0), p(2.0, 3.8), p(3.0, 3.0));
                b.bezier_curve_to(p(3.0, 4.2), p(3.4, 5.0), p(4.2, 5.4));
                b.bezier_curve_to(p(4.0, 3.4), p(4.4, 1.6), p(5.4, 0.0));
                b.close();
            });
            f.fill(&flame, faded(FLAME.get(), alpha));
            let heart = Path::new(|b| {
                b.move_to(p(5.2, 5.6));
                b.bezier_curve_to(p(6.8, 6.8), p(7.0, 8.8), p(5.2, 8.9));
                b.bezier_curve_to(p(3.6, 8.9), p(3.6, 7.0), p(5.2, 5.6));
                b.close();
            });
            f.fill(&heart, faded(FLAME_HEART.get(), alpha));
        }
    }
}

/// The sun, 18 px, at `at`: the brightness's.
pub(crate) fn sun(f: &mut Frame, at: Point) {
    Icon::Sun.draw(f, at, 1.0);
}

/// A battery's level's colour: green, amber when low, orange when
/// critical (§4.2).
pub(crate) fn band_colour(band: Band) -> Color {
    match band {
        Band::Ok => BOLT.get(),
        Band::Low => LOW.1,
        Band::Critical => CRITICAL.1,
    }
}

/// A closed shape through `points`.
pub(crate) fn polygon(points: &[Point]) -> Path {
    Path::new(|b| {
        if let Some((first, rest)) = points.split_first() {
            b.move_to(*first);
            for point in rest {
                b.line_to(*point);
            }
            b.close();
        }
    })
}

/// How a battery's sign looks.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Sign {
    pub percent: f32,
    pub fill: Color,
    pub bolt: bool,
    /// Its outline's width, in its 28 × 16 units.
    pub outline: f32,
}

/// A battery's sign in `rect` (the mockup's 28 × 16 units, kept in
/// proportion and centred): its outline and its tip, filled to its level,
/// and a bolt over it while on AC.
pub(crate) fn battery_sign(f: &mut Frame, rect: Rectangle, sign: Sign, alpha: f32) {
    let s = (rect.width / 28.0).min(rect.height / 16.0);
    let at = Point::new(
        rect.x + (rect.width - 28.0 * s) / 2.0,
        rect.y + (rect.height - 16.0 * s) / 2.0,
    );
    let p = |x: f32, y: f32| Point::new(at.x + x * s, at.y + y * s);
    let body =
        Path::rounded_rectangle(p(1.0, 2.0), Size::new(22.0 * s, 12.0 * s), (3.0 * s).into());
    f.stroke(&body, stroke(sign.outline * s, faded(TEXT.get(), alpha)));
    let tip = Path::rounded_rectangle(p(24.5, 6.0), Size::new(2.0 * s, 4.0 * s), s.into());
    f.fill(&tip, faded(TEXT.get(), alpha));
    let width = 18.0 * (sign.percent / 100.0).clamp(0.0, 1.0) * s;
    if width >= 0.25 {
        let level = Path::rounded_rectangle(
            p(3.0, 4.0),
            Size::new(width, 8.0 * s),
            (1.5 * s).min(width / 2.0).into(),
        );
        f.fill(&level, faded(sign.fill, alpha));
    }
    if sign.bolt {
        // `M13.5 3 9 9h3.5l-1.5 4.5L16 7.5h-3.5z`, outlined in the dark.
        let bolt = polygon(&[
            p(13.5, 3.0),
            p(9.0, 9.0),
            p(12.5, 9.0),
            p(11.0, 13.5),
            p(16.0, 7.5),
            p(12.5, 7.5),
        ]);
        f.fill(&bolt, faded(TEXT.get(), alpha));
        f.stroke(
            &bolt,
            Stroke {
                style: Style::Solid(faded(BOLT_EDGE.get(), alpha)),
                width: 0.8 * s,
                line_join: canvas::LineJoin::Miter,
                ..Stroke::default()
            },
        );
    }
}

pub(crate) fn stroke(width: f32, colour: Color) -> Stroke<'static> {
    Stroke {
        style: Style::Solid(colour),
        width,
        line_cap: canvas::LineCap::Round,
        line_join: canvas::LineJoin::Round,
        ..Stroke::default()
    }
}

pub(crate) fn faded(colour: Color, alpha: f32) -> Color {
    Color {
        a: colour.a * alpha,
        ..colour
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_gauge_moves_in_160_ms_and_only_with_motion() {
        let t0 = Instant::now();
        let ms = Duration::from_millis;
        let mut gauge = Tween::default();
        // First shown: no motion.
        gauge.toward(Some(62.0), t0, true, false);
        assert_eq!(gauge.at(t0), 62.0);
        assert!(!gauge.moving(t0));
        gauge.toward(Some(67.0), t0, true, true);
        assert!(gauge.moving(t0 + ms(100)));
        let mid = gauge.at(t0 + ms(80));
        // Ease-out: past halfway at half the time.
        assert!(mid > 64.5 && mid < 67.0, "{mid}");
        assert_eq!(gauge.at(t0 + ms(160)), 67.0);
        assert!(!gauge.moving(t0 + ms(160)));
        // Without motion, at once; up to 150 % (the gauge full at 100 %
        // without boost, its scale's).
        gauge.toward(Some(120.0), t0, false, true);
        assert_eq!(gauge.at(t0), 120.0);
        assert_eq!(hocus_sound::boost::share_of(gauge.at(t0), false), 1.0);
        gauge.toward(Some(180.0), t0, false, true);
        assert_eq!(gauge.at(t0), 150.0);
        // A service gone keeps the gauge where it was.
        gauge.toward(None, t0, true, true);
        assert_eq!(gauge.at(t0), 150.0);
    }

    #[test]
    fn the_sound_row_sits_over_the_others() {
        let levels = Snapshot {
            sound: Some(super::super::model::Sound {
                volume: 62.0,
                muted: false,
            }),
            brightness: Some(70.0),
            ..Snapshot::default()
        };
        // No battery: brightness at the bottom, sound over.
        let [battery, light, sound] = full_rows(&levels, 175.0);
        assert_eq!(battery, None);
        let light = light.expect("brightness");
        let sound = sound.expect("sound");
        assert!((light - (175.0 - FULL_RAISE - ROW / 2.0)).abs() < 0.01);
        assert!((light - sound - ROW - ROW_GAP).abs() < 0.01);
        // Alone in the mini form, the gauge's item 14 px over the footer's
        // bell, as over the layout's button: its item 14 px above it.
        let lit = (MINI_ITEM.height - MINI_GAUGE) / 2.0;
        assert_eq!(lit, 8.0);
        assert_eq!(
            mini_gauge_bottom(&levels, 176.0, false),
            176.0 - KEY_BOTTOM - lit
        );
        assert_eq!(
            mini_gauge_bottom(&levels, 216.0, true),
            216.0 - KEY_BOTTOM - 30.0 - 14.0 - lit
        );
    }

    #[test]
    fn the_values_column_widens_for_the_time_left_and_stays_as_it_goes() {
        // Eight pixels a character: "00 min", 48 px.
        let width = |t: &str| t.chars().count() as f32 * 8.0;
        assert_eq!(value_box(width, "3 h 40"), 48.0);
        assert_eq!(value_box(width, "45 min"), 48.0);
        assert_eq!(value_box(width, "1 h"), 48.0);
        // Ten hours and more: wider.
        assert_eq!(value_box(width, "12 h 05"), 56.0);
        // Never narrower than a percentage's; whole pixels.
        assert_eq!(value_box(|t: &str| t.len() as f32 * 2.1, "1 h"), VALUE_BOX);
        assert_eq!(value_box(|t: &str| t.len() as f32 * 6.1, "1 h"), 37.0);
    }

    #[test]
    fn the_battery_icon_wears_its_mark_clear_of_its_outline_and_the_gauge() {
        // In the icon's 18 px box: the battery's body is 22 × 12 of its
        // 28 × 16 units, centred upright; its tip 2 × 4 at its right.
        let s = ICON / 28.0;
        let top = (ICON - 16.0 * s) / 2.0;
        let body_right = 23.0 * s + 0.9 * s;
        let tip_top = top + 6.0 * s;
        let (x, y) = MARK_AT;
        let half = MARK / 2.0;
        // Right of the body's outline, above its tip, a pixel apart.
        assert!(x - half >= body_right + 0.5, "{}", x - half);
        assert!(y + half <= tip_top - 1.0, "{}", y + half);
        // Before the gauge, and inside the row's item (30 px around the
        // row's 18 px icon).
        assert!(x + half <= ICON + ICON_GAP - 2.0);
        assert!(y - half >= -(ITEM_HEIGHT - ICON) / 2.0);
    }

    #[test]
    fn an_upright_fill_is_the_tracks_shape_below_its_level() {
        let track = Rectangle::new(Point::new(10.0, 0.0), Size::new(6.0, 40.0));
        for top in [0.0, 1.5, 20.0, 38.0, 40.0] {
            let path = track_below(track, top);
            let points: Vec<_> = path.raw().iter().flat_map(|e| [e.from(), e.to()]).collect();
            assert!(
                points.iter().all(|p| p.y >= top - 0.01 && p.y <= 40.01),
                "{top}"
            );
            assert!(points.iter().all(|p| p.x >= 9.99 && p.x <= 16.01), "{top}");
        }
        // Half way: as wide as the track at its level, both sides, and a
        // point at its end.
        let points: Vec<_> = track_below(track, 20.0)
            .raw()
            .iter()
            .map(|e| e.to())
            .collect();
        for (x, y) in [
            (10.0, 20.0),
            (16.0, 20.0),
            (13.0, 40.0),
            (10.0, 37.0),
            (16.0, 37.0),
        ] {
            assert!(
                points
                    .iter()
                    .any(|p| (p.x - x).abs() < 0.01 && (p.y - y).abs() < 0.01),
                "{x}, {y}"
            );
        }
    }

    #[test]
    fn the_groups_fit_their_surfaces() {
        // Full: three rows, above the footer's place, and the sound's row
        // lit and ringed.
        let full = 3.0 * ROW + 2.0 * ROW_GAP + FULL_RAISE;
        let lit = (ITEM_HEIGHT - ROW) / 2.0 + RING_OUT + RING;
        assert!(full + lit <= FULL_SURFACE.1 as f32, "{full} + {lit}");
        // Mini: the gauge 14 px over the battery's item, the gauge lit and
        // ringed, as wide as the surface at most; the battery's item ringed
        // above the surface's bottom.
        let mini = MINI_RAISE - mini_battery_pad() + MINI_BATTERY.height + MINI_GAP + MINI_GAUGE;
        let lit = (MINI_ITEM.height - MINI_GAUGE) / 2.0 + RING_OUT + RING;
        assert!(mini + lit <= MINI_SURFACE.1 as f32, "{mini} + {lit}");
        assert!(MINI_ITEM.width + 2.0 * (RING_OUT + RING) <= MINI_SURFACE.0 as f32);
        assert!(MINI_RAISE - mini_battery_pad() >= RING_OUT + RING);
        // The sign and the percentage, 4 px apart, centred in the item.
        assert!((mini_battery_pad() - (46.0 - 15.0 - 4.0 - 14.0 * LINE) / 2.0).abs() < 0.01);
        // The full group's bottom is 61 px above the bar's: 12 px of
        // padding, the footer's 34 px and 14 px between, and the rim.
        assert_eq!(BOTTOM as f32 + FULL_RAISE, 1.0 + 12.0 + 34.0 + 14.0);
        // The mini's battery item's bottom, 95 px: 10 px of padding, the
        // footer's avatar and bell (34 px each, 2 px apart, 5.5) and 14 px
        // between, and the rim.
        let footer = 1.0 + 10.0 + 34.0 + 2.0 + 34.0 + 14.0;
        let item_bottom = BOTTOM as f32 + MINI_RAISE - mini_battery_pad();
        assert!((item_bottom - footer).abs() < 0.1, "{item_bottom}");
        // With the layout's button there, 44 × 30 (the 3.8 mockup): its
        // bottom there, the battery's percentage 14 px over its top, and
        // the whole group still lit and ringed on its taller surface.
        assert_eq!(BOTTOM as f32 + KEY_BOTTOM, footer);
        const { assert!(KEY_BOTTOM >= RING_OUT + RING) };
        assert_eq!(mini_raise(true), KEY_BOTTOM + 30.0 + 14.0);
        let keys = mini_surface(true);
        assert_eq!(keys, (54, 216));
        let mini =
            mini_raise(true) - mini_battery_pad() + MINI_BATTERY.height + MINI_GAP + MINI_GAUGE;
        assert!(mini + lit <= keys.1 as f32, "{mini} + {lit}");
        assert_eq!(mini_surface(false), MINI_SURFACE);
    }

    fn levels(form: Form) -> Levels {
        with_backdrop(form, None)
    }

    fn with_backdrop(form: Form, backdrop: Option<Color>) -> Levels {
        Levels {
            forms: vec![(form, 1.0)],
            bar_width: form.width() as f32,
            motion: false,
            words: Words::new(crate::clock::time::Lang::French),
            backdrop,
            bar: "eDP-1".to_owned(),
        }
    }

    #[test]
    fn the_icons_and_gauges_show_the_same_on_the_opaque_bar_as_on_glass() {
        // Opaque (reduced transparency, high contrast, the CPU), the bar's
        // colour drawn under the levels: their signs and gauges over it as
        // on glass, not under it as the GPU had them.
        use super::super::model::{Battery, Charge, Sound};
        let all = Snapshot {
            sound: Some(Sound {
                volume: 62.0,
                muted: false,
            }),
            brightness: Some(70.0),
            battery: Some(Battery {
                percent: 82.0,
                charge: Charge::Discharging,
                left: None,
                health: None,
            }),
            ..Snapshot::default()
        };
        let colour = Color::from_rgb8(0x1b, 0x1d, 0x22);
        for (form, (w, h)) in [(Form::Full, FULL_SURFACE), (Form::Mini, MINI_SURFACE)] {
            let mut state = state(all);
            let now = state.at.expect("drawn at");
            for (gauge, to) in state.gauges.iter_mut().zip([62.0, 70.0, 82.0]) {
                gauge.toward(Some(to), now, false, false);
            }
            let drawn = crate::backdrop::tests::drawn(
                |backdrop| with_backdrop(form, backdrop),
                &state,
                Size::new(w, h),
                colour,
            );
            crate::backdrop::tests::assert_drawn_over(&drawn, &format!("{form:?}"));
        }
    }

    #[test]
    fn a_hovered_items_sign_and_gauge_show_over_its_hover() {
        // Its hover drawn under what the column's clip draws, on both
        // renderers (crate::backdrop::layer): what the sound's row shows
        // opaque, unlit, is the same pixel for pixel once the row is lit,
        // the translucent hover under it, and the row lit around it. (The
        // GPU's order is not drawn here: the tests have only the CPU.)
        use super::super::model::Sound;
        let sound = Snapshot {
            sound: Some(Sound {
                volume: 62.0,
                muted: false,
            }),
            ..Snapshot::default()
        };
        let (w, h) = FULL_SURFACE;
        let size = Size::new(w as f32, h as f32);
        let mut unlit = state(sound);
        let now = unlit.at.expect("drawn at");
        unlit.gauges[0].toward(Some(62.0), now, false, false);
        let program = levels(Form::Full);
        let items = program.items(&unlit, size);
        let [(Item::Sound, row)] = items.as_slice() else {
            panic!("{items:?}");
        };
        let lit = State {
            hover: Some(Item::Sound),
            gauges: unlit.gauges,
            ..state(sound)
        };
        let surface = iced::Size::new(w, h);
        let before = crate::backdrop::tests::pixels_of(&program, &unlit, surface);
        let after = crate::backdrop::tests::pixels_of(&program, &lit, surface);
        let at = |x: u32, y: u32| ((y * w + x) * 4) as usize;
        let corner = at(row.x as u32 + 6, row.y as u32 + 2);
        assert_ne!(after[corner..corner + 4], before[corner..corner + 4], "lit");
        let mut opaque = 0;
        for y in row.y as u32..(row.y + row.height) as u32 {
            for x in row.x as u32..(row.x + row.width) as u32 {
                let i = at(x, y);
                if before[i + 3] == 255 {
                    opaque += 1;
                    assert_eq!(
                        after[i..i + 4],
                        before[i..i + 4],
                        "({x}, {y}) under the hover"
                    );
                }
            }
        }
        assert!(opaque > 50, "the sign and the gauge are drawn: {opaque}");
    }

    fn state(levels: Snapshot) -> State {
        State {
            levels,
            at: Some(Instant::now()),
            ..State::default()
        }
    }

    #[test]
    fn each_row_is_an_item_and_nothing_under_them() {
        use super::super::model::{Battery, Charge, Profile, Profiles, Sound};
        let battery = Battery {
            percent: 82.0,
            charge: Charge::Discharging,
            left: None,
            health: None,
        };
        let all = Snapshot {
            sound: Some(Sound {
                volume: 62.0,
                muted: false,
            }),
            brightness: Some(70.0),
            battery: Some(battery),
            profile: Some(Profile::Balanced),
            profiles: Profiles::from_names(["power-saver", "balanced", "performance"]),
            ..Snapshot::default()
        };
        let size = Size::new(FULL_SURFACE.0 as f32, FULL_SURFACE.1 as f32);
        let items = levels(Form::Full).items(&state(all), size);
        let kinds: Vec<Item> = items.iter().map(|(i, _)| *i).collect();
        assert_eq!(kinds, [Item::Sound, Item::Brightness, Item::Battery]);
        for (i, (item, rect)) in items.iter().enumerate() {
            // Inside the surface with their ring, apart, each its row's
            // 30 px.
            assert!(rect.y >= RING_OUT + RING, "{item:?}");
            assert!(
                rect.y + rect.height <= size.height - RING_OUT - RING,
                "{item:?}"
            );
            assert!((rect.height - ITEM_HEIGHT).abs() < 0.01, "{item:?}");
            for (_, other) in &items[i + 1..] {
                assert!(rect.y + rect.height <= other.y + 0.5, "{item:?}");
            }
        }
        // The battery's row last, its middle a row's half over the
        // group's bottom: no line under it (#900).
        let (_, battery) = items[2];
        assert!((battery.center_y() - (size.height - FULL_RAISE - ROW / 2.0)).abs() < 0.01);
        let top = FULL_RAISE + 2.5 * ROW + 2.0 * ROW_GAP + ITEM_HEIGHT / 2.0;
        assert!((group_tops(&all, false).0 - top).abs() < 0.01);
        // No battery: nothing opens the power modes in the bar, profiles
        // or not.
        let modes = Snapshot {
            battery: None,
            ..all
        };
        let items = levels(Form::Full).items(&state(modes), size);
        assert!(items.iter().all(|(i, _)| *i != Item::Battery));
        let none = Snapshot {
            profiles: Profiles::default(),
            ..modes
        };
        let items = levels(Form::Full).items(&state(none), size);
        assert!(items.iter().all(|(i, _)| *i != Item::Battery));
        // Mini: the gauge and the battery's 44 × 46, apart.
        let size = Size::new(MINI_SURFACE.0 as f32, MINI_SURFACE.1 as f32);
        let items = levels(Form::Mini).items(&state(all), size);
        let [(Item::Sound, gauge), (Item::Battery, sign)] = items.as_slice() else {
            panic!("{items:?}");
        };
        assert_eq!(sign.size(), MINI_BATTERY);
        assert!(gauge.y + gauge.height + 5.0 < sign.y);
        assert!(gauge.y >= RING_OUT + RING);
        // With two layouts, their button under the battery, apart, and
        // everything within its taller surface.
        let (w, h) = mini_surface(true);
        let size = Size::new(w as f32, h as f32);
        let mut with_keys = state(all);
        with_keys.keyboard.refresh(
            &crate::layouts::Layouts {
                list: vec![
                    crate::layouts::Layout {
                        name: "Français".into(),
                        code: "FR".into(),
                    },
                    crate::layouts::Layout {
                        name: "Anglais (US)".into(),
                        code: "US".into(),
                    },
                ],
                active: 0,
            },
            194.0,
        );
        let items = levels(Form::Mini).items(&with_keys, size);
        let [
            (Item::Sound, gauge),
            (Item::Battery, sign),
            (Item::Keyboard, key),
        ] = items.as_slice()
        else {
            panic!("{items:?}");
        };
        assert_eq!(key.size(), Size::new(44.0, 30.0));
        assert_eq!(key.y + key.height, size.height - KEY_BOTTOM);
        assert!(sign.y + sign.height < key.y);
        assert!(gauge.y + gauge.height + 5.0 < sign.y);
        assert!(gauge.y >= RING_OUT + RING);
    }
}
