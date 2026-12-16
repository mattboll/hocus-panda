//! The connections' surface, above the levels, as the 3.5 and 3.6 mockups
//! draw it (variant B, rows; bar.md §4 group 9, §4.3, §5).
//!
//! Full form: one 30 px row per connection, 2 px apart, like a level's (an
//! 18 px icon, the name at 14.5 px cut with an ellipsis), the lowest 14 px
//! above the levels' group: the Wi-Fi's, then Bluetooth's under it. The
//! Wi-Fi's icon lights one to four parts with the signal and its name
//! follows; else "Connexion…", "Hors ligne" or "Wi-Fi coupé" (the icon
//! slashed), or a cable and "Câble". A 7 px orange dot on the icon when a
//! sign-in page waits. Bluetooth's row is [`crate::bluetooth::draw`]'s,
//! the keyboard layout's under it [`crate::layouts::draw`]'s (with two
//! layouts or more; in the mini form the layout's button is on the levels'
//! surface, under the battery). Mini form: 44 × 38 buttons, 2 px apart,
//! with a 20 px icon, 14 px above the sound's gauge.
//!
//! It is a surface of its own, so that a connection's change draws only it,
//! and a level's never does. It is as tall as its rows (one when there is
//! none, taking no pointer then: the bar under it does). It follows the
//! levels' group as that grows or shrinks (a row coming or going): the
//! levels say where their top is ([`levels_moved`]) and the
//! surface moves, by its margins, without drawing anything else; the
//! desktops' surface above follows it in turn ([`group_tops`]). A row
//! opens its popover (§9) as the sound's row does its own.

use std::{
    collections::HashMap,
    sync::{Mutex, PoisonError},
};

use hocus_link::{CONNECTIONS_NAMESPACE, EDGE, Form};
use iced::{
    Color, Pixels, Point, Radians, Rectangle, Renderer, Size, Theme, alignment, keyboard, mouse,
    widget::{
        canvas::{self, Frame, Geometry, Path},
        text::{Alignment, LineHeight, Shaping},
    },
    window,
};

use super::model::{Link, Network};
use crate::theme::Ink;
use crate::{
    bluetooth::{self, draw::RowState, model::Row},
    levels::{
        draw::{
            DIM, FAINT, HOVER, ITEM_HEIGHT, ITEM_OUT, ITEM_RADIUS, LINE, MANROPE, MINI_ITEM_RADIUS,
            MUTED_FILL, OPEN, SIDE, TEXT, faded, pointer, ring, stroke,
        },
        model::Words,
    },
    popover::{self, Item},
};

/// The surface with one row: as wide as the bar inside its rim; its row
/// (or button) with room around for the keyboard's ring. Each more row
/// adds its height and the 2 px between.
pub const FULL_SURFACE: (u32, u32) = (194, 40);
pub const MINI_SURFACE: (u32, u32) = (54, 48);
/// Around the items: the keyboard's ring, 2 px out and 3 px wide.
const ROOM: f32 = 5.0;
/// Between the bar's groups.
const GAP: f32 = 14.0;
/// Between two rows, or two buttons.
const ROW_GAP: f32 = 2.0;
const LABEL: f32 = 14.5;
const ICON: f32 = 18.0;
const ICON_GAP: f32 = 8.0;
const MINI_BUTTON: Size = Size::new(44.0, 38.0);
const MINI_ICON: f32 = 20.0;
/// A drive's ⏏ lit, ringed (#898).
const EJECT_RADIUS: f32 = 6.0;
/// The sign-in page's dot, and its ring of the bar's colour.
const DOT: f32 = 7.0;
const DOT_COLOUR: Ink = Ink::Dark(crate::levels::draw::rgb(0xF2945B));
const DOT_RING: Ink = Ink::Dark(Color::from_rgba8(14, 17, 28, 0.9));

/// The connections shown in the full form, from the top: the Wi-Fi's
/// while NetworkManager is there, Bluetooth's while BlueZ has an adapter,
/// one a paired phone or tablet (#957), one a removable drive mounted
/// (#898), the keyboard layout's with two layouts or more.
pub fn shown(
    network: &Network,
    bluetooth: &bluetooth::Bluetooth,
    phones: &[crate::phone::Row],
    drives: &[crate::removable::Drive],
    layouts: &crate::layouts::Layouts,
) -> Vec<Item> {
    let mut items = Vec::new();
    if network.link() != Link::Hidden {
        items.push(Item::Wifi);
    }
    if bluetooth.row() != Row::Hidden {
        items.push(Item::Bluetooth);
    }
    items.extend(phones.iter().map(|p| Item::Phone(p.key)));
    items.extend(drives.iter().map(|d| Item::Drive(d.serial)));
    if layouts.shown().is_some() {
        items.push(Item::Keyboard);
    }
    items
}

/// Those of `shown` this surface draws in `form`: in the mini form the
/// layout's button is the levels', and the drives show none (#898); a
/// phone shows its button (#957).
fn shown_in(shown: &[Item], form: Form) -> impl DoubleEndedIterator<Item = Item> + '_ {
    shown
        .iter()
        .copied()
        .filter(move |item| form == Form::Full || !matches!(item, Item::Keyboard | Item::Drive(_)))
}

// --- Where the surface goes ----------------------------------------------------

/// A bar's connections' surface, as last placed.
#[derive(Debug, Clone, Copy)]
struct Place {
    id: window::Id,
    form: Form,
    switching: bool,
    /// The levels' group's tops above their surface's bottom (full, mini).
    tops: (f32, f32),
    /// The rows it is tall for in each form (full, mini): one at least.
    rows: (usize, usize),
    /// The surface's bottom above the levels' surface's bottom.
    bottom: f32,
    asked: Option<((u32, u32), i32)>,
    /// Whether it takes the pointer, as last asked.
    input: Option<bool>,
}

static PLACES: Mutex<Option<HashMap<String, Place>>> = Mutex::new(None);

/// Each bar's levels' group's tops (full, mini) as the levels last said
/// them, its connections' surface open or not: one opened after starts
/// there. A loaded machine's levels said them before that surface opened,
/// which then sat at a default's place for good, over the levels' items,
/// and the desktops above it too low: the levels' surface over their
/// tiles and over Today's last rows (`bar_desktops::`, `today::`).
static LEVELS_TOPS: Mutex<Option<HashMap<String, (f32, f32)>>> = Mutex::new(None);

fn levels_tops<T>(with: impl FnOnce(&mut HashMap<String, (f32, f32)>) -> T) -> T {
    let mut tops = LEVELS_TOPS.lock().unwrap_or_else(PoisonError::into_inner);
    with(tops.get_or_insert_with(HashMap::new))
}

/// A surface placed: its id, its size and its layer-shell margins.
pub type Placed = (window::Id, (u32, u32), (i32, i32, i32, i32));

fn places<T>(with: impl FnOnce(&mut HashMap<String, Place>) -> T) -> T {
    let mut places = PLACES.lock().unwrap_or_else(PoisonError::into_inner);
    with(places.get_or_insert_with(HashMap::new))
}

/// The surface's height for `rows` rows in `form`.
fn height(form: Form, rows: usize) -> f32 {
    let more = rows.max(1) as f32 - 1.0;
    match form {
        Form::Full => FULL_SURFACE.1 as f32 + more * (ITEM_HEIGHT + ROW_GAP),
        Form::Mini => MINI_SURFACE.1 as f32 + more * (MINI_BUTTON.height + ROW_GAP),
    }
}

/// The surface's size and its bottom above the levels' surface's, for
/// `form` (both while the bar switches) over levels whose tops are `tops`,
/// tall for `rows` rows in each form (full, mini).
pub fn placement(
    form: Form,
    switching: bool,
    (full, mini): (f32, f32),
    (full_rows, mini_rows): (usize, usize),
) -> ((u32, u32), f32) {
    let full_bottom = full + GAP - ROOM;
    let mini_bottom = mini + GAP - ROOM;
    let full_top = full_bottom + height(Form::Full, full_rows);
    let mini_top = mini_bottom + height(Form::Mini, mini_rows);
    match (switching, form) {
        (true, _) => {
            let bottom = full_bottom.min(mini_bottom).floor();
            let top = full_top.max(mini_top);
            ((FULL_SURFACE.0, (top - bottom).ceil() as u32), bottom)
        }
        (false, Form::Full) => (
            (FULL_SURFACE.0, height(Form::Full, full_rows) as u32),
            full_bottom.floor(),
        ),
        (false, Form::Mini) => (
            (MINI_SURFACE.0, height(Form::Mini, mini_rows) as u32),
            mini_bottom.floor(),
        ),
    }
}

/// The layer-shell margins of a surface `bottom` above the levels'.
fn margin(bottom: f32) -> (i32, i32, i32, i32) {
    let bottom = EDGE + crate::levels::draw::BOTTOM + bottom as i32;
    (0, EDGE + 1, bottom, 0)
}

/// The rows shown now in each form (full, mini).
fn rows_now() -> (usize, usize) {
    let shown = shown(
        &super::snapshot(),
        &bluetooth::snapshot(),
        &crate::phone::rows(),
        &crate::removable::mounted(),
        &crate::layouts::snapshot(),
    );
    (
        shown_in(&shown, Form::Full).count(),
        shown_in(&shown, Form::Mini).count(),
    )
}

/// Bar `bar`'s surface `id` opens in `form`: its size and margins.
pub fn opened(bar: &str, id: window::Id, form: Form) -> ((u32, u32), (i32, i32, i32, i32)) {
    let rows = rows_now();
    let said = levels_tops(|tops| tops.get(bar).copied());
    let opened = places(|places| {
        let tops = places
            .get(bar)
            .map(|p| p.tops)
            .or(said)
            .unwrap_or((20.0, 0.0));
        let (size, bottom) = placement(form, false, tops, rows);
        let margin = margin(bottom);
        places.insert(
            bar.to_owned(),
            Place {
                id,
                form,
                switching: false,
                tops,
                rows,
                bottom,
                asked: Some((size, margin.2)),
                // A surface takes the pointer everywhere until told.
                input: Some(true),
            },
        );
        (size, margin)
    });
    // The desktops above, opened before it, placed on a default's tops.
    crate::desktops::draw::follow(bar);
    opened
}

pub fn forget(bar: &str) {
    places(|places| places.remove(bar));
    levels_tops(|tops| tops.remove(bar));
}

/// What bar `bar`'s surface needs now, if it changed: its id, size and
/// margins.
fn refit(place: &mut Place) -> Option<Placed> {
    let (size, bottom) = placement(place.form, place.switching, place.tops, place.rows);
    place.bottom = bottom;
    let margin = margin(bottom);
    if place.asked == Some((size, margin.2)) {
        return None;
    }
    place.asked = Some((size, margin.2));
    Some((place.id, size, margin))
}

/// Bar `bar` in `form`, switching or not: the surface's new size and
/// margins, if they change.
pub fn form(bar: &str, form: Form, switching: bool) -> Option<Placed> {
    places(|places| {
        let place = places.get_mut(bar)?;
        place.form = form;
        place.switching = switching;
        refit(place)
    })
}

/// Bar `bar`'s levels' group's tops are now `tops`: the surface follows,
/// moved by layer-shell actions, and draws itself again (no other surface
/// does).
pub fn levels_moved(bar: &str, tops: (f32, f32)) {
    levels_tops(|known| known.insert(bar.to_owned(), tops));
    let moved = places(|places| {
        let place = places.get_mut(bar)?;
        if (place.tops.0 - tops.0).abs() < 0.01 && (place.tops.1 - tops.1).abs() < 0.01 {
            return None;
        }
        place.tops = tops;
        Some(refit(place))
    });
    if let Some(placed) = moved {
        let mut effects = Vec::new();
        if let Some((id, size, margin)) = placed {
            tracing::debug!(bar, ?margin, "the connections follow the levels");
            effects.push(popover::Effect::Resize {
                id,
                size,
                margin: Some(margin),
            });
        }
        // Its rows sit on the levels' top, to the fraction of a pixel the
        // surface's whole margins leave out: drawn again, moved or not.
        // A surface moved at its size is not drawn again by itself, and
        // showed its rows where they were drawn, a pixel off, until the
        // next change (#841).
        effects.push(popover::Effect::Wake(CONNECTIONS_NAMESPACE));
        popover::send(effects);
    }
    crate::desktops::draw::follow(bar);
}

/// The connections' group's tops above the levels' surface's bottom (full,
/// mini): their highest row's, or the levels' group's where none shows.
/// The desktops sit above them.
pub fn group_tops(bar: &str) -> (f32, f32) {
    let (tops, rows) = places(|places| {
        places
            .get(bar)
            .map_or(((20.0, 0.0), (0, 0)), |p| (p.tops, p.rows))
    });
    let up = |top: f32, rows: usize, height: f32| {
        if rows == 0 {
            top
        } else {
            top + GAP + rows as f32 * height + (rows - 1) as f32 * ROW_GAP
        }
    };
    (
        up(tops.0, rows.0, ITEM_HEIGHT),
        up(tops.1, rows.1, MINI_BUTTON.height),
    )
}

/// A connection came or went: every bar's surface to its rows' height,
/// once iced's thread takes it ([`refit_rows`]). The services' threads say
/// it: refitted on theirs, it could fall between a surface's rows being
/// read and its place being kept, or between its place being kept and its
/// opening being asked, and that size was lost; the surface kept its
/// former rows until the next change (#980).
pub fn rows_changed() {
    popover::send(vec![popover::Effect::ConnectionRows]);
}

/// Every bar's surface to its rows' height now, on iced's thread: where
/// the surfaces open, their rows read and their opening asked in one go.
pub fn refit_rows() {
    let rows = rows_now();
    let effects: Vec<popover::Effect> = places(|places| {
        places
            .values_mut()
            .filter_map(|place| {
                place.rows = rows;
                refit(place)
            })
            .map(|(id, size, margin)| popover::Effect::Resize {
                id,
                size,
                margin: Some(margin),
            })
            .collect()
    });
    if !effects.is_empty() {
        tracing::debug!(?rows, "the connections' rows change");
        popover::send(effects);
    }
    crate::desktops::draw::follow_all();
}

/// Bar `bar`'s surface takes the pointer (`takes`), or lets it through to
/// the bar where it draws no row: asked when it changes.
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
        tracing::debug!(bar, takes, "the connections' surface and the pointer");
        popover::send(vec![popover::Effect::Input { id, takes }]);
    }
}

/// Where bar `bar`'s connections are: their surface's bottom above the
/// levels' surface's, and the levels' group's tops.
fn where_is(bar: &str) -> (f32, (f32, f32)) {
    places(|places| {
        places
            .get(bar)
            .map_or((20.0 + GAP - ROOM, (20.0, 0.0)), |p| (p.bottom, p.tops))
    })
}

// --- The surface ----------------------------------------------------------------

/// The connections of one bar.
#[derive(Debug, Clone)]
pub struct Connections {
    /// The forms to draw and their opacity (two while the bar switches).
    pub forms: Vec<(Form, f32)>,
    /// The bar's width as drawn now; the surface's right edge is the bar's
    /// inside right edge.
    pub bar_width: f32,
    pub words: Words,
    /// Without glass: the bar's opaque colour behind.
    pub backdrop: Option<Color>,
    pub bar: String,
}

/// What the surface keeps between draws.
#[derive(Debug, Default)]
pub struct State {
    link: Option<Link>,
    warns: bool,
    /// The label as it fits, and what it was made from.
    label: String,
    made_for: String,
    bluetooth: RowState,
    keyboard: crate::layouts::draw::RowState,
    /// The drives' rows, in their order.
    drives: Vec<crate::removable::draw::RowState>,
    /// The phones' rows, in their order (#957).
    phones: Vec<crate::phone::draw::RowState>,
    /// The rows shown in the full form, from the top.
    shown: Vec<Item>,
    pointer: Option<Point>,
    hover: Option<Item>,
    last: Option<Point>,
}

impl<Message> canvas::Program<Message> for Connections {
    type State = State;

    fn update(
        &self,
        state: &mut State,
        event: &iced::Event,
        bounds: Rectangle,
        cursor: mouse::Cursor,
    ) -> Option<canvas::Action<Message>> {
        match event {
            iced::Event::Window(window::Event::RedrawRequested(_)) => {
                let layouts = crate::layouts::snapshot();
                let drives = crate::removable::mounted();
                let phones = crate::phone::rows();
                self.refresh(
                    state,
                    &super::snapshot(),
                    &bluetooth::snapshot(),
                    &phones,
                    &drives,
                    &layouts,
                );
                None
            }
            iced::Event::Mouse(event) => self.mouse(state, event, bounds, cursor),
            iced::Event::Keyboard(keyboard::Event::KeyPressed {
                key,
                modifiers,
                text,
                ..
            }) => popover::key(key, *modifiers, text.as_deref())
                .then(|| canvas::Action::request_redraw().and_capture()),
            _ => None,
        }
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
        let size = bounds.size();
        let items = self.items(state, size);
        // Where a file dragged over them lands (#957).
        if let [(Form::Full, _)] = self.forms.as_slice() {
            let phones = items
                .iter()
                .filter_map(|(item, rect)| match item {
                    Item::Phone(key) => Some((*key, *rect)),
                    _ => None,
                })
                .collect();
            crate::phone::drag::placed(&self.bar, phones);
        }
        let said = crate::a11y::Words::new(self.words.lang);
        let link = super::snapshot().link();
        let link = (link != Link::Hidden).then_some(link);
        let bt = bluetooth::snapshot().row();
        let bt = (bt != Row::Hidden).then_some(bt);
        let layout = crate::layouts::snapshot().shown().map(|l| l.name.clone());
        let spots = items
            .iter()
            .map(|(item, r)| crate::ui::ring::Spot {
                node: node(said, *item, link.as_ref(), bt.as_ref(), layout.as_deref()),
                ..crate::ui::ring::Spot::at(
                    *item,
                    Rectangle::new(self.in_bar(r.position(), size), r.size()),
                )
            })
            .collect();
        let declared = crate::ui::ring::Declared {
            spots,
            ..crate::ui::ring::Declared::default()
        };
        popover::with(|c| c.declare(&self.bar, CONNECTIONS_NAMESPACE, declared));
        if state.shown.is_empty() {
            return crate::backdrop::over(under, frame);
        }
        let radius = match self.forms.first() {
            Some((Form::Mini, _)) => MINI_ITEM_RADIUS,
            _ => ITEM_RADIUS,
        };
        // Under the signs and gauges, which are drawn in the column's clip.
        crate::backdrop::layer(&mut frame, Rectangle::with_size(size), |f| {
            for (item, rect) in items {
                let (open, focused) =
                    popover::with(|c| (c.shows(&self.bar, item), c.focused(&self.bar, item)));
                let lit = if open {
                    Some(OPEN)
                } else if state.hover == Some(item) {
                    Some(HOVER)
                } else {
                    None
                };
                // The ⏏ is a button of its own in its row.
                let radius = if matches!(item, Item::Eject(_)) {
                    EJECT_RADIUS
                } else {
                    radius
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
        let (right, left) = self.sides(size);
        let column = Rectangle::new(
            Point::new(left.max(0.0), 0.0),
            Size::new((right - left.max(0.0)).max(0.0), size.height),
        );
        frame.with_clip(column, |f| {
            for &(form, alpha) in &self.forms {
                for (slot, item) in shown_in(&state.shown, form).rev().enumerate() {
                    let rect = self.rect(form, size, slot);
                    match (item, form) {
                        (Item::Wifi, Form::Full) => {
                            if let Some(link) = &state.link {
                                full(f, rect, link, state, alpha);
                            }
                        }
                        (Item::Wifi, Form::Mini) => {
                            if let Some(link) = &state.link {
                                mini(f, rect, link, state.warns, alpha);
                            }
                        }
                        (Item::Bluetooth, Form::Full) => {
                            bluetooth::draw::full(f, rect, &state.bluetooth, alpha);
                        }
                        (Item::Bluetooth, Form::Mini) => {
                            bluetooth::draw::mini(f, rect, &state.bluetooth, alpha);
                        }
                        (Item::Keyboard, Form::Full) => {
                            crate::layouts::draw::full(f, rect, &state.keyboard, alpha);
                        }
                        (Item::Drive(serial), Form::Full) => {
                            if let Some(row) = state.drives.iter().find(|d| d.serial == serial) {
                                crate::removable::draw::full(f, rect, row, alpha);
                            }
                        }
                        (Item::Phone(key), Form::Full) => {
                            if let Some(row) = state.phones.iter().find(|p| p.key == key) {
                                let dropping = crate::phone::dropping() == Some(key);
                                crate::phone::draw::full(f, rect, row, dropping, alpha);
                            }
                        }
                        (Item::Phone(key), Form::Mini) => {
                            if let Some(row) = state.phones.iter().find(|p| p.key == key) {
                                crate::phone::draw::mini(f, rect, row, alpha);
                            }
                        }
                        // The clock's, never on this surface.
                        (Item::Calendar, _) => {}
                        (
                            Item::Sound
                            | Item::Brightness
                            | Item::Battery
                            | Item::Keyboard
                            | Item::Desktop { .. }
                            | Item::Sources
                            | Item::AnotherTool
                            | Item::Plug(_)
                            | Item::Decline
                            | Item::Agent(_)
                            | Item::Secretary
                            | Item::Notifications
                            | Item::Clipboard
                            | Item::Menu
                            | Item::User
                            | Item::InUse
                            | Item::Camera
                            | Item::Microphone
                            | Item::Music
                            | Item::Tray(_)
                            | Item::Meeting
                            | Item::Join
                            | Item::Transcribe
                            | Item::TranscribeStop
                            | Item::MeetingMark
                            | Item::TodayLine(_)
                            | Item::TodayMore
                            | Item::Tasks
                            | Item::TasksMore
                            | Item::TaskAdd
                            | Item::Task(_)
                            | Item::TaskAgent(_)
                            | Item::DayChoose
                            | Item::DayLater
                            | Item::Window(_)
                            | Item::WindowClose(_)
                            | Item::WindowsMore
                            | Item::Windows
                            | Item::WindowMenu(_)
                            | Item::NotifyLevels
                            | Item::Journal
                            | Item::Weather(_)
                            | Item::Drive(_)
                            | Item::Eject(_),
                            _,
                        ) => {}
                    }
                }
            }
        });
        crate::backdrop::over(under, frame)
    }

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

impl Connections {
    /// The surface's right edge (the bar's inside) and the bar's inside
    /// left edge, in the surface.
    fn sides(&self, size: Size) -> (f32, f32) {
        let right = size.width;
        (right, right + 2.0 - self.bar_width)
    }

    /// The row (full) or the button (mini) of `form` in `slot`, from the
    /// lowest (0), on the surface.
    fn rect(&self, form: Form, size: Size, slot: usize) -> Rectangle {
        let (right, left) = self.sides(size);
        let (bottom, (full, mini)) = where_is(&self.bar);
        // From the levels' surface's bottom to this surface's.
        let at = |above: f32| size.height - (above - bottom);
        let slot = slot as f32;
        match form {
            Form::Full => {
                let (from, to) = (left + SIDE - ITEM_OUT, right - SIDE + ITEM_OUT);
                let low = at(full + GAP) - slot * (ITEM_HEIGHT + ROW_GAP);
                Rectangle::new(
                    Point::new(from, low - ITEM_HEIGHT),
                    Size::new(to - from, ITEM_HEIGHT),
                )
            }
            Form::Mini => {
                let low = at(mini + GAP) - slot * (MINI_BUTTON.height + ROW_GAP);
                Rectangle::new(
                    Point::new(
                        (left + right - MINI_BUTTON.width) / 2.0,
                        low - MINI_BUTTON.height,
                    ),
                    MINI_BUTTON,
                )
            }
        }
    }

    /// The items shown and where they are, unless the bar is switching:
    /// a drive's row, then its ⏏ inside it.
    fn items(&self, state: &State, size: Size) -> Vec<(Item, Rectangle)> {
        let [(form, _)] = self.forms.as_slice() else {
            return Vec::new();
        };
        shown_in(&state.shown, *form)
            .rev()
            .enumerate()
            .map(|(slot, item)| (item, self.rect(*form, size, slot)))
            .flat_map(|(item, rect)| {
                let eject = match item {
                    Item::Drive(serial) => Some((
                        Item::Eject(serial),
                        crate::removable::draw::eject_rect(rect),
                    )),
                    _ => None,
                };
                std::iter::once((item, rect)).chain(eject)
            })
            .collect()
    }

    /// A point of the surface (`size`) in the bar's frame.
    fn in_bar(&self, at: Point, size: Size) -> Point {
        let (bottom, _) = where_is(&self.bar);
        let above = crate::levels::draw::BOTTOM as f32 + bottom;
        Point::new(
            at.x - size.width - 1.0,
            popover::with(|c| c.bar_height(&self.bar)) - above - size.height + at.y,
        )
    }

    /// What the rows show now, their labels cut to fit.
    fn refresh(
        &self,
        state: &mut State,
        network: &Network,
        bt: &bluetooth::Bluetooth,
        phones: &[crate::phone::Row],
        drives: &[crate::removable::Drive],
        layouts: &crate::layouts::Layouts,
    ) {
        let link = network.link();
        state.warns = network.warns();
        let label = self.words.label(&link).to_owned();
        if label != state.made_for {
            let room = FULL_SURFACE.0 as f32 - 2.0 * SIDE - ICON - ICON_GAP;
            state.label = match iced::advanced::graphics::text::font_system().write() {
                Ok(mut system) => crate::popover::kit::elide(&label, room, |t| {
                    crate::popover::kit::measure_in(system.raw(), t, LABEL, MANROPE)
                }),
                Err(_) => label.clone(),
            };
            state.made_for = label;
        }
        if state.link.as_ref() != Some(&link) {
            tracing::debug!(?link, "the connections' row shows it");
        }
        state.link = Some(link);
        let row = FULL_SURFACE.0 as f32 - 2.0 * SIDE + 2.0 * ITEM_OUT;
        state.bluetooth.refresh(self.words, bt, row);
        state.keyboard.refresh(layouts, row);
        state.drives.resize_with(drives.len(), Default::default);
        for (kept, drive) in state.drives.iter_mut().zip(drives) {
            kept.refresh(self.words.lang, drive, row);
        }
        state.phones.resize_with(phones.len(), Default::default);
        for (kept, phone) in state.phones.iter_mut().zip(phones) {
            kept.refresh(self.words.lang, phone.key, &phone.device, row);
        }
        state.shown = shown(network, bt, phones, drives, layouts);
        let form = self.forms.last().map_or(Form::Full, |(form, _)| *form);
        if state
            .hover
            .is_some_and(|h| !shown_in(&state.shown, form).any(|s| s == h))
        {
            state.hover = None;
        }
        takes_pointer(&self.bar, shown_in(&state.shown, form).next().is_some());
    }

    fn mouse<Message>(
        &self,
        state: &mut State,
        event: &mouse::Event,
        bounds: Rectangle,
        cursor: mouse::Cursor,
    ) -> Option<canvas::Action<Message>> {
        let size = bounds.size();
        let items = self.items(state, size);
        let at = pointer(event, bounds, cursor, state.pointer);
        state.pointer = at;
        // The innermost: a drive's ⏏ over its row.
        let over = at.and_then(|at| {
            items
                .iter()
                .filter(|(_, r)| r.contains(at))
                .min_by(|a, b| (a.1.width * a.1.height).total_cmp(&(b.1.width * b.1.height)))
                .copied()
        });
        let rect =
            |item: Rectangle| Rectangle::new(self.in_bar(item.position(), size), item.size());
        match event {
            mouse::Event::CursorEntered | mouse::Event::CursorMoved { .. } => {
                let at = at?;
                let bar_at = self.in_bar(at, size);
                state.last = Some(bar_at);
                let now = over.map(|(item, _)| item);
                if now == state.hover {
                    if now.is_none() {
                        popover::event(popover::Event::Pointer { at: bar_at });
                    }
                    return None;
                }
                if state.hover.take().is_some() {
                    popover::event(popover::Event::ItemLeave { at: bar_at });
                }
                state.hover = now;
                if let Some((item, r)) = over {
                    popover::event(popover::Event::ItemEnter {
                        bar: self.bar.clone(),
                        item,
                        rect: rect(r),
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
                let event = match over {
                    Some((item, r)) => popover::Event::ItemPress {
                        bar: self.bar.clone(),
                        item,
                        rect: rect(r),
                    },
                    None => popover::Event::PressElsewhere,
                };
                popover::event(event);
                Some(canvas::Action::request_redraw().and_capture())
            }
            _ => None,
        }
    }
}

impl Words {
    /// The row's words for `link`.
    pub fn label(self, link: &Link) -> &str {
        match link {
            Link::Hidden => "",
            Link::Wired => self.wired(),
            Link::Airplane => self.airplane_mode(),
            Link::Off => self.wifi_off(),
            Link::Offline => self.offline(),
            Link::Connecting => self.connecting(),
            Link::Connected { name, .. } => name,
        }
    }
}

/// The full form's row in `rect`: the icon, the label.
fn full(f: &mut Frame, rect: Rectangle, link: &Link, state: &State, alpha: f32) {
    let icon = Point::new(rect.x + ITEM_OUT, rect.center_y() - ICON / 2.0);
    glyph(f, icon, ICON, link, alpha);
    if state.warns {
        dot(
            f,
            Point::new(icon.x + ICON + 3.0 - DOT / 2.0, icon.y - 2.0 + DOT / 2.0),
            alpha,
        );
    }
    let colour = match link {
        Link::Connected { .. } | Link::Wired => TEXT,
        Link::Connecting => DIM,
        Link::Airplane => DIM,
        Link::Off | Link::Offline | Link::Hidden => FAINT,
    };
    f.fill_text(canvas::Text {
        content: state.label.clone(),
        position: Point::new(icon.x + ICON + ICON_GAP, rect.center_y()),
        max_width: f32::INFINITY,
        color: faded(colour.get(), alpha),
        size: Pixels(LABEL),
        line_height: LineHeight::Relative(LINE),
        font: MANROPE,
        align_x: Alignment::Left,
        align_y: alignment::Vertical::Center,
        shaping: Shaping::Advanced,
    });
}

/// The mini form's button in `rect`: the icon, 20 px.
fn mini(f: &mut Frame, rect: Rectangle, link: &Link, warns: bool, alpha: f32) {
    let icon = Point::new(
        rect.center_x() - MINI_ICON / 2.0,
        rect.center_y() - MINI_ICON / 2.0,
    );
    glyph(f, icon, MINI_ICON, link, alpha);
    if warns {
        // The mockup's: 9 px from the button's right, 7 from its top.
        let centre = Point::new(
            rect.x + rect.width - 9.0 - DOT / 2.0,
            rect.y + 7.0 + DOT / 2.0,
        );
        dot(f, centre, alpha);
    }
}

/// The row's icon for `link`, `size` px at `at`.
fn glyph(f: &mut Frame, at: Point, size: f32, link: &Link, alpha: f32) {
    match link {
        Link::Wired => ethernet(f, at, size, faded(TEXT.get(), alpha)),
        Link::Connected { bars, .. } => {
            wifi(f, at, size, *bars, faded(TEXT.get(), alpha), false, alpha)
        }
        Link::Connecting => wifi(f, at, size, 4, faded(DIM.get(), alpha), false, alpha),
        Link::Airplane => airplane(f, at, size, faded(DIM.get(), alpha)),
        Link::Off | Link::Offline | Link::Hidden => {
            wifi(f, at, size, 0, faded(TEXT.get(), alpha), true, alpha);
        }
    }
}

pub(crate) fn dot(f: &mut Frame, centre: Point, alpha: f32) {
    f.fill(
        &Path::circle(centre, DOT / 2.0 + 2.0),
        faded(DOT_RING.get(), alpha),
    );
    f.fill(
        &Path::circle(centre, DOT / 2.0),
        faded(DOT_COLOUR.get(), alpha),
    );
}

// --- Icons, from the mockup's SVGs (a 24-unit box) ------------------------------

/// The plane of airplane mode, `size` px at `at` (the 6.6 mockup's).
pub(crate) fn airplane(f: &mut Frame, at: Point, size: f32, colour: Color) {
    let s = size / 24.0;
    let p = |x: f32, y: f32| Point::new(at.x + x * s, at.y + y * s);
    let plane = Path::new(|b| {
        b.move_to(p(10.6, 4.0));
        b.bezier_curve_to(p(10.6, 2.6), p(13.4, 2.6), p(13.4, 4.0));
        for (x, y) in [
            (13.4, 9.6),
            (21.0, 14.2),
            (21.0, 16.2),
            (13.4, 13.8),
            (13.4, 18.4),
            (15.8, 20.2),
            (15.8, 21.4),
            (12.0, 20.4),
            (8.2, 21.4),
            (8.2, 20.2),
            (10.6, 18.4),
            (10.6, 13.8),
            (3.0, 16.2),
            (3.0, 14.2),
            (10.6, 9.6),
        ] {
            b.line_to(p(x, y));
        }
        b.close();
    });
    f.stroke(&plane, stroke(1.8 * s, colour));
}

/// The Wi-Fi's icon, `size` px at `at`: its dot and three arcs, the first
/// `bars` in `colour`, the others unlit; slashed when off or offline.
pub(crate) fn wifi(
    f: &mut Frame,
    at: Point,
    size: f32,
    bars: u8,
    colour: Color,
    slash: bool,
    alpha: f32,
) {
    let s = size / 24.0;
    let unlit = faded(MUTED_FILL.get(), alpha);
    let lit = |n: u8| if bars >= n { colour } else { unlit };
    // `M2.5 9a13.5 13.5 0 0 1 19 0`, `M5.5 12.3a9.3 9.3 0 0 1 13 0`,
    // `M8.5 15.5a5 5 0 0 1 7 0`: arcs over their chords, bulging up.
    for (n, (x, y, chord, r)) in [
        (4, (2.5, 9.0, 19.0, 13.5)),
        (3, (5.5, 12.3, 13.0, 9.3)),
        (2, (8.5, 15.5, 7.0, 5.0)),
    ] {
        arc_up(f, at, s, (x, y), chord, r, stroke(2.2 * s, lit(n)));
    }
    f.fill(
        &Path::circle(Point::new(at.x + 12.0 * s, at.y + 19.0 * s), 1.6 * s),
        lit(1),
    );
    if slash {
        let line = Path::line(
            Point::new(at.x + 4.0 * s, at.y + 3.0 * s),
            Point::new(at.x + 20.0 * s, at.y + 21.0 * s),
        );
        f.stroke(&line, stroke(2.2 * s, faded(FAINT.get(), alpha)));
    }
}

/// An SVG `a r r 0 0 1 chord 0` from `(x, y)`: the arc over the chord.
fn arc_up(
    f: &mut Frame,
    at: Point,
    s: f32,
    (x, y): (f32, f32),
    chord: f32,
    r: f32,
    stroke: canvas::Stroke<'_>,
) {
    let half = chord / 2.0;
    let depth = (r * r - half * half).max(0.0).sqrt();
    let angle = (half / r).asin();
    let up = -std::f32::consts::FRAC_PI_2;
    let arc = Path::new(|b| {
        b.arc(canvas::path::Arc {
            center: Point::new(at.x + (x + half) * s, at.y + (y + depth) * s),
            radius: r * s,
            start_angle: Radians(up - angle),
            end_angle: Radians(up + angle),
        });
    });
    f.stroke(&arc, stroke);
}

/// The cable's icon: `rect x4 y3 w16 h12 rx2` and its plug.
pub(crate) fn ethernet(f: &mut Frame, at: Point, size: f32, colour: Color) {
    let s = size / 24.0;
    let p = |x: f32, y: f32| Point::new(at.x + x * s, at.y + y * s);
    let line = stroke(2.0 * s, colour);
    f.stroke(
        &Path::rounded_rectangle(p(4.0, 3.0), Size::new(16.0 * s, 12.0 * s), (2.0 * s).into()),
        line,
    );
    let path = Path::new(|b| {
        b.move_to(p(8.0, 15.0));
        b.line_to(p(8.0, 18.0));
        b.line_to(p(16.0, 18.0));
        b.line_to(p(16.0, 15.0));
        for (from, to) in [
            ((12.0, 18.0), (12.0, 21.0)),
            ((9.0, 7.0), (9.0, 10.0)),
            ((12.0, 7.0), (12.0, 10.0)),
            ((15.0, 7.0), (15.0, 10.0)),
        ] {
            b.move_to(p(from.0, from.1));
            b.line_to(p(to.0, to.1));
        }
    });
    f.stroke(&path, line);
}

/// A connection's item as screen readers read it: the Wi-Fi's `link`,
/// Bluetooth's `bluetooth` row, the keyboard's `layout`.
pub fn node(
    words: crate::a11y::Words,
    item: Item,
    link: Option<&Link>,
    bluetooth: Option<&Row>,
    layout: Option<&str>,
) -> Option<hocus_a11y::Node> {
    use hocus_a11y::{Act, Node, Role};
    let drive = |serial: u32| {
        crate::removable::mounted()
            .into_iter()
            .find(|d| d.serial == serial)
    };
    let lang = words.lang;
    let name = match item {
        Item::Wifi => words.wifi(link?),
        Item::Bluetooth => words.bluetooth(bluetooth?),
        Item::Keyboard => words.layout(layout?),
        Item::Drive(serial) => {
            let drive = drive(serial)?;
            let name = crate::removable::said_name(&drive, lang);
            match drive.free {
                Some(free) => format!(
                    "{name}, {}",
                    hocus_words::shell::removable::free(
                        lang,
                        crate::removable::row_free(lang, free)
                    )
                ),
                None => name,
            }
        }
        Item::Eject(serial) => hocus_words::shell::removable::eject_it(
            lang,
            crate::removable::said_name(&drive(serial)?, lang),
        ),
        Item::Phone(key) => crate::phone::said_row(&crate::phone::row(key)?.device, lang),
        _ => return None,
    };
    Some(Node::new(crate::ui::items::key(item), Role::Button, name).act(Act::Click))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The levels said where their top is before the connections' surface
    /// opened, as a loaded machine's do: it opens there, above them, not
    /// at a default's place over their items.
    #[test]
    fn a_surface_opened_after_the_levels_said_their_tops_sits_above_them() {
        let bar = "a_surface_opened_after_the_levels";
        let tops = (151.5, 83.1);
        levels_moved(bar, tops);
        let (_, margin) = opened(bar, window::Id::unique(), Form::Full);
        let (_, bottom) = placement(Form::Full, false, tops, rows_now());
        assert_eq!(margin, super::margin(bottom));
        assert_eq!(places(|p| p.get(bar).map(|p| p.tops)), Some(tops));
        forget(bar);
    }

    #[test]
    fn the_surface_sits_14_px_above_the_levels_and_follows_them() {
        // The levels' group's top (the sound's item's) 133 px above their
        // surface's bottom.
        let tops = (133.0, 83.1);
        let (size, bottom) = placement(Form::Full, false, tops, (1, 1));
        assert_eq!(size, FULL_SURFACE);
        // The row's bottom 14 px above, its ring's room under it.
        assert_eq!(bottom, 142.0);
        let (size, bottom) = placement(Form::Mini, false, tops, (1, 1));
        assert_eq!(size, MINI_SURFACE);
        assert_eq!(bottom, 92.0);
        // While switching, both.
        let (size, bottom) = placement(Form::Mini, true, tops, (1, 1));
        assert_eq!(bottom, 92.0);
        assert_eq!(size, (194, 90));
        // A taller group: up by as much.
        let (_, higher) = placement(Form::Full, false, (151.5, 83.1), (1, 1));
        assert!(higher > 142.0);
        assert_eq!(margin(142.0), (0, 9, 8 + 41 + 142, 0));
        // None shown: as tall as one. Two: the second row 2 px above the
        // first, the bottom where it was.
        assert_eq!(placement(Form::Full, false, tops, (0, 0)).0, FULL_SURFACE);
        assert_eq!(
            placement(Form::Full, false, tops, (2, 2)),
            ((194, 40 + 32), 142.0)
        );
        assert_eq!(
            placement(Form::Mini, false, tops, (2, 2)),
            ((54, 48 + 40), 92.0)
        );
        assert_eq!(placement(Form::Mini, true, tops, (2, 2)).0, (194, 50 + 72));
        // The keyboard layout's row: one more in the full form only.
        assert_eq!(
            placement(Form::Full, false, tops, (3, 2)),
            ((194, 40 + 64), 142.0)
        );
        assert_eq!(
            placement(Form::Mini, false, tops, (3, 2)),
            ((54, 48 + 40), 92.0)
        );
    }

    #[test]
    fn a_mounted_drives_row_comes_after_bluetooths_in_the_full_form_only() {
        let drive = |serial| crate::removable::Drive {
            serial,
            name: "KINGSTON".to_owned(),
            kind: crate::removable::Kind::Stick,
            size: 32_000_000_000,
            free: Some(14_200_000_000),
            mount: Some("/media/alex/KINGSTON".into()),
            encrypted: false,
        };
        let bt = bluetooth::Bluetooth {
            adapter: true,
            ..bluetooth::Bluetooth::default()
        };
        let all = shown(
            &Network::default(),
            &bt,
            &[],
            &[drive(2), drive(5)],
            &crate::layouts::Layouts::default(),
        );
        assert_eq!(all, [Item::Bluetooth, Item::Drive(2), Item::Drive(5)]);
        assert_eq!(shown_in(&all, Form::Full).count(), 3);
        assert_eq!(
            shown_in(&all, Form::Mini).collect::<Vec<_>>(),
            [Item::Bluetooth]
        );
        // Each row is one more: the desktops and the column above move up
        // by it (#599's room).
        let tops = (133.0, 83.1);
        assert_eq!(placement(Form::Full, false, tops, (3, 1)).0, (194, 40 + 64));
    }

    #[test]
    fn the_rows_words() {
        let fr = Words::new(crate::clock::time::Lang::French);
        assert_eq!(fr.label(&Link::Off), "Wi-Fi coupé");
        assert_eq!(fr.label(&Link::Connecting), "Connexion…");
        assert_eq!(
            fr.label(&Link::Connected {
                name: "Livebox-A3F2".to_owned(),
                bars: 3
            }),
            "Livebox-A3F2"
        );
        assert_eq!(fr.label(&Link::Wired), "Câble");
    }
}
