//! A desktop's list of windows (bar.md §4.4, §9; the 3.9b mockup), opened
//! by resting on its tile (or its dot) for 150 ms, or for the current
//! desktop by a click on the windows' "+ N autres" over the tiles (#604): "Bureau N" and "M
//! fenêtres" on the right; one 32 px row per window, front to back, its
//! application's icon (else its letter on a colour) and its title cut
//! with an ellipsis; then the minimised ones, greyed (3.9c); "Aucune
//! fenêtre." on an empty desktop. 240 px wide, its top on the tiles'.
//! Another screen's desktop (8.4) says which under its title: "sur
//! l'écran externe 34 pouces" (12 px, `text.faint`).
//! Past 8 rows it scrolls, as the Wi-Fi's list: the wheel, a touchpad,
//! the row holding the keyboard kept in view.
//!
//! A click on a row (or `Enter`, `Space` on the one holding the keyboard)
//! goes to that desktop and focuses that window, back from minimised, and
//! the list closes. `Tab`, `Shift+Tab` and the arrows go through the rows
//! once it holds the keyboard (clicked); `Esc` closes it. It follows
//! windows opening, closing and retitling while it shows: the
//! compositor's lines draw this surface alone ([`crate::desktops`]).
//!
//! A project's (docs/design/projects.md §3) is 300 px wide: its monogram,
//! its name and the count on the first line, its folder under it (Martian
//! Mono 10.5 px, `text.faint`); under its rows, a divider and "Fermer le
//! projet…" (34 px, a folder with a cross), which asks for its
//! confirmation (§5). Its windows on several screens (the screens linked,
//! #947), every screen's are listed, grouped by screen in the bar's rows'
//! order, each group under its screen's name in capitals ("ÉCRAN DU
//! PORTABLE", 10.5 px, 700, `text.faint`); a screen with no window there
//! has none, and no line says which screen.
//!
//! Built with the shell's widget kit ([`crate::ui`]), as the Wi-Fi's.

use hocus_words::shell::popover_desktop as txt;
use std::sync::{Mutex, PoisonError};

use hocus_a11y::Role;
use iced::{
    Element, Length, Padding, Point, Rectangle, Size,
    advanced::widget::Id,
    alignment::Vertical,
    keyboard,
    widget::{Space, column, container, keyed_column, mouse_area, row, space},
    window,
};

use super::{
    Effect, Event as Seen, Item, Pressed, event,
    kit::{self, FILL, List, SMALL_RADIUS},
};
use crate::{
    desktops::{self, Row},
    levels::{
        draw::{FAINT, LINE, MANROPE, MANROPE_BOLD, TEXT},
        model::Words,
    },
    ui::{
        self, Around, Later, control,
        parts::{self, drawn, gap},
        style::{self, said},
    },
};

type El<'a> = Element<'a, Msg>;

// --- The mockup's sizes, at ×1 ------------------------------------------------

/// Its width, narrower than the other popovers'; a project's wider.
pub const WIDTH: u32 = 240;
pub const PROJECT_WIDTH: u32 = 300;
const BORDER: f32 = 1.0;
const PAD_TOP: f32 = 10.0;
const PAD_SIDE: f32 = 12.0;
const PAD_BOTTOM: f32 = 12.0;
const LEFT: f32 = BORDER + PAD_SIDE;
const RIGHT: f32 = WIDTH as f32 - BORDER - PAD_SIDE;
/// A project's monogram before its name (9 px, 800, on the accent), its
/// folder's line under the title (10.5 px, Martian Mono).
const MONO: f32 = 9.0;
const MONO_GAP: f32 = 8.0;
const FOLDER: f32 = 10.5;
const MARTIAN: iced::Font = iced::Font::with_name("Martian Mono");
const MANROPE_EXTRABOLD: iced::Font = iced::Font {
    weight: iced::font::Weight::ExtraBold,
    ..MANROPE
};

/// A project's last row: a divider 4 px from what is around it, then
/// "Fermer le projet…", 34 px.
const CLOSE_RULE: f32 = 1.0;
const CLOSE_RULE_GAP: f32 = 4.0;
const CLOSE_ROW: f32 = 34.0;

/// The room "Fermer le projet…" takes under a project's rows.
fn close_room(project: bool) -> f32 {
    if project {
        2.0 * CLOSE_RULE_GAP + CLOSE_RULE + CLOSE_ROW
    } else {
        0.0
    }
}

/// How much wider than 240 px a list is: a project's 60.
fn wider(project: bool) -> f32 {
    if project {
        (PROJECT_WIDTH - WIDTH) as f32
    } else {
        0.0
    }
}

/// The list's width for desktop `index` of bar `bar`'s row `row`.
pub fn width(bar: &str, row: u8, index: u8) -> u32 {
    let output = desktops::output_of(bar, row);
    if desktops::project(&output, usize::from(index)).is_some() {
        PROJECT_WIDTH
    } else {
        WIDTH
    }
}
/// The header: "Bureau N" 14 px 700, "M fenêtres" 12 px; 26 px high, 4 px
/// above what follows.
const HEADER_TOP: f32 = BORDER + PAD_TOP;
const HEADER: f32 = 26.0;
const TITLE: f32 = 14.0;
const COUNT: f32 = 12.0;
const GAP: f32 = 4.0;
const CONTENT_TOP: f32 = HEADER_TOP + HEADER + GAP;
/// Another screen's line under the title: 12 px, `text.faint`, 18 px high.
const SCREEN: f32 = 12.0;
const SCREEN_LINE: f32 = 18.0;

/// Where the content starts: under the screen's line and the project's
/// folder's when there are.
fn content_top(screen: bool) -> f32 {
    CONTENT_TOP + if screen { SCREEN_LINE } else { 0.0 }
}

fn content_top_of(screen: bool, project: bool) -> f32 {
    content_top(screen) + if project { SCREEN_LINE } else { 0.0 }
}
/// "Aucune fenêtre.": 13 px, 2 px above and under; then the rows' (empty)
/// place, 4 px under it, as the mockup's column has it.
const EMPTY: f32 = 13.0;
const EMPTY_PAD: f32 = 2.0;
/// The rows: 32 px, 2 px apart, reaching 6 px past the content's sides;
/// their icon 16 px 6 px in, 9 px before their title (13.5 px).
const ROW: f32 = 32.0;
const ROW_GAP: f32 = 2.0;
const ROW_OUT: f32 = 6.0;
const ROW_PAD: f32 = 6.0;
const ICON: f32 = 16.0;
const ICON_RADIUS: f32 = 4.0;
const ICON_GAP: f32 = 9.0;
const NAME: f32 = 13.5;
/// An icon's letter, when the application has none.
const LETTER: f32 = 9.0;
/// The room a title has: from after the icon to the row's padding.
const TITLE_ROOM: f32 = RIGHT + ROW_OUT - ROW_PAD - (LEFT - ROW_OUT + ROW_PAD + ICON + ICON_GAP);
/// A minimised window's icon (3.9c).
const MINIMIZED_ICON: f32 = 0.5;
/// The rows shown at most; past them, the list scrolls (3.9c).
const MOST: usize = 8;
/// A notch of a mouse's wheel scrolls two rows, as the Wi-Fi's.
const NOTCH: f32 = 2.0 * (ROW + ROW_GAP);
/// A scrolled list's rows end this far left of the content's right, the
/// scrollbar beside them, as the Wi-Fi's.
const SCROLLED_END: f32 = 2.0;

/// The rows' height, `rows` long.
fn rows_height(rows: usize) -> f32 {
    (rows as f32 * (ROW + ROW_GAP) - ROW_GAP).max(0.0)
}

/// The room `labels` screens' names take over their rows (#947).
fn labels_height(labels: usize) -> f32 {
    labels as f32 * parts::SCREEN_LABEL
}

/// Where its content ends, `rows` windows long under `labels` screens'
/// names: 8 rows at most show, and the names over them.
fn end(rows: usize, labels: usize, top: f32) -> f32 {
    match rows {
        0 => top + EMPTY_PAD + EMPTY * LINE + EMPTY_PAD + GAP,
        n => top + rows_height(n.min(MOST)) + labels_height(labels),
    }
}

/// The list of `rows` windows under `labels` screens' names: its viewport
/// and its content's height, the list `more` px wider than 240.
fn list_of(rows: usize, labels: usize, top: f32, more: f32) -> List {
    List {
        view: Rectangle::new(
            Point::new(LEFT - ROW_OUT, top),
            Size::new(
                RIGHT + more - LEFT + 2.0 * ROW_OUT,
                rows_height(rows.min(MOST)) + labels_height(labels),
            ),
        ),
        content: rows_height(rows) + labels_height(labels),
    }
}

/// The room a title has in a list that scrolls or not.
fn title_room(scrolls: bool) -> f32 {
    if scrolls {
        TITLE_ROOM - ROW_OUT - SCROLLED_END
    } else {
        TITLE_ROOM
    }
}

/// Its height for `rows` windows under `labels` screens' names.
fn height_of(rows: usize, labels: usize, top: f32) -> u32 {
    (end(rows, labels, top) + PAD_BOTTOM + BORDER).round() as u32
}

/// Its height for desktop `index` of bar `bar`'s row `row` (its screen's,
/// 8.4) as it is now.
pub fn height(bar: &str, row: u8, index: u8) -> u32 {
    let output = desktops::output_of(bar, row);
    let project = desktops::project(&output, usize::from(index)).is_some();
    let (rows, labels) = desktops::listed_rows(bar, &output, usize::from(index));
    // Grouped by screen, no line says which.
    let screen = row > 0 && labels.is_empty();
    height_of(rows.len(), labels.len(), content_top_of(screen, project))
        + close_room(project) as u32
}

/// A desktop's list on its surface.
#[derive(Debug, Clone)]
pub struct Panel {
    /// Its surface: it reacts only while open, not while it fades out.
    pub id: window::Id,
    pub words: Words,
    /// On the compositor's glass (else opaque).
    pub glass: bool,
}

/// What it shows: whose, its rows, its title.
#[derive(Debug, Clone, PartialEq)]
struct Source {
    bar: String,
    item: Item,
    /// The bar's row (its screen, 8.4) and the desktop.
    row: u8,
    index: u8,
    /// Another screen's: the line saying which.
    screen: Option<String>,
    rows: Vec<Row>,
    /// A project on several screens (#947): each screen's name, over its
    /// first row.
    labels: Vec<(usize, String)>,
    /// Its name (its project's, else 6.14's) or "Bureau N", whole.
    title: String,
    /// Its project, if it is one: its monogram, its folder, shown, and its
    /// name.
    project: Option<(String, String, String)>,
}

/// What it shows now, as the controller and the compositor say (none
/// once closing).
fn source(id: window::Id, words: Words) -> Option<Source> {
    let (bar, item) = super::with(|c| match c.open_on() {
        Some((bar, item @ (Item::Desktop { .. } | Item::WindowsMore))) if c.is_open(id) => {
            Some((bar.to_owned(), item))
        }
        _ => None,
    })?;
    // The windows' "+ N" (#604): the current desktop's.
    let (row, index) = match item {
        Item::Desktop { row, index } => (row, index),
        _ => (0, u8::try_from(desktops::current(&bar)).unwrap_or(u8::MAX)),
    };
    let shown_screen = desktops::screen_of(&bar, row);
    let output = shown_screen
        .as_ref()
        .map_or_else(|| bar.clone(), |s| s.output.clone());
    let (rows, labels) = desktops::listed_rows(&bar, &output, usize::from(index));
    let screen = shown_screen
        .filter(|_| row > 0 && labels.is_empty())
        .map(|s| words.on_screen(s.built_in, s.inches, s.number));
    let labels = labels
        .iter()
        .map(|(at, s)| (*at, words.screen_label(s)))
        .collect();
    let title = words.desktop_title(
        usize::from(index) + 1,
        desktops::name_on(&output, usize::from(index)).as_deref(),
    );
    let project = desktops::project(&output, usize::from(index)).map(|p| {
        (
            p.monogram(),
            desktops::folder_shown(&p.folder),
            p.name.clone(),
        )
    });
    Some(Source {
        bar,
        item,
        row,
        index,
        screen,
        rows,
        labels,
        title,
        project,
    })
}

/// A row, by its window's id; a project's "Fermer le projet…".
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Target {
    Window(u64),
    CloseProject,
}

impl Target {
    /// Its control's id: what tests, and screen readers, know it by.
    fn id(self) -> String {
        format!("desktop:{self:?}")
    }
}

const LIST_ID: &str = "desktop:list";

#[derive(Debug, Default)]
struct Ui {
    focus: Option<Target>,
    /// What it showed last: closing, it shows it still.
    shown: Option<Source>,
    /// What was last said in the log.
    said: Option<Source>,
}

static UI: Mutex<Option<Ui>> = Mutex::new(None);

fn ui<T>(with: impl FnOnce(&mut Ui) -> T) -> T {
    let mut ui = UI.lock().unwrap_or_else(PoisonError::into_inner);
    with(ui.get_or_insert_with(Ui::default))
}

/// The list opens: no row holds the ring.
pub fn opening() {
    ui(|ui| ui.focus = None);
}

/// What a widget asks.
#[derive(Debug, Clone)]
pub enum Msg {
    /// A row pressed, or `Enter` on it: its window.
    Act(Target),
    /// A right click on a row: its window's menu, in the list's place
    /// (#723).
    Menu(Target),
    /// The ring comes to it.
    Focus(Target),
    /// A press anywhere on the popover.
    Pressed,
    /// What it shows changed under the view.
    Stale,
}

/// What waits for the tree built after a message: the list scrolled.
static LATER: Later = Later::new();

/// The list on its surface.
pub fn view<'a>(panel: &Panel) -> Element<'a, crate::Message> {
    let (id, words) = (panel.id, panel.words);
    let content = build(id, words);
    let (ids, subtitle) = ui(|ui| {
        let rows = ui.shown.as_ref().map_or(&[][..], |s| &s.rows[..]);
        let ids: Vec<u64> = rows.iter().map(|r| r.id).collect();
        (
            ids,
            ui.shown.as_ref().and_then(|s| words.windows(s.rows.len())),
        )
    });
    Around::new(id, content, handle, Msg::Stale)
        .rebuild(move || build(id, words))
        .stale_when(move || {
            source(id, words).is_some_and(|now| ui(|ui| ui.shown.as_ref() != Some(&now)))
        })
        .keys(move |pressed| arrows(pressed, &ids))
        .press(Msg::Pressed)
        .later(&LATER)
        .subtitle(subtitle)
        .on_glass(panel.glass)
}

/// Its content, from what it shows now (closing, what it showed).
fn build<'a>(id: window::Id, words: Words) -> El<'a> {
    let now = source(id, words);
    ui(|ui| {
        if now.is_some() {
            ui.shown = now;
        }
        let shown = ui.shown.clone();
        content(words, shown.as_ref(), ui)
    })
}

/// The arrows with no row holding the ring: the first (down), or the
/// last (up); the kit takes them round the rows after.
fn arrows(pressed: &Pressed, ids: &[u64]) -> Option<Msg> {
    use keyboard::{Key, key::Named};
    let down = match &pressed.key {
        Key::Named(Named::ArrowDown) => true,
        Key::Named(Named::ArrowUp) => false,
        _ => return None,
    };
    if ui(|ui| ui.focus.is_some()) {
        return None;
    }
    let id = if down { ids.first() } else { ids.last() };
    id.map(|id| Msg::Focus(Target::Window(*id)))
}

fn content<'a>(words: Words, shown: Option<&Source>, ui: &mut Ui) -> El<'a> {
    let mut all: Vec<El<'a>> = Vec::new();
    if let Some(shown) = shown {
        let count = words.windows(shown.rows.len()).unwrap_or_default();
        let more = wider(shown.project.is_some());
        let list = list_of(
            shown.rows.len(),
            shown.labels.len(),
            content_top_of(shown.screen.is_some(), shown.project.is_some()),
            more,
        );
        let room = title_room(list.scrolls()) + more;
        let titles: Vec<String> = shown
            .rows
            .iter()
            .map(|r| kit::elide(&r.title, room, |t| kit::measure(t, NAME, MANROPE)))
            .collect();
        say(words, shown, &count, &titles, ui);
        // A long name keeps 8 px before the count.
        let counted = kit::measure(&count, COUNT, MANROPE);
        let badge = shown.project.as_ref().map(|(mono, ..)| {
            let w = kit::measure(mono, MONO, MANROPE_EXTRABOLD) + 8.0;
            (mono.clone(), w.ceil())
        });
        let header_room = RIGHT + more
            - LEFT
            - if count.is_empty() { 0.0 } else { counted + 8.0 }
            - badge.as_ref().map_or(0.0, |(_, w)| w + MONO_GAP);
        let title = kit::elide(&shown.title, header_room, |t| {
            kit::measure(t, TITLE, MANROPE_BOLD)
        });
        let mut line = row![].align_y(Vertical::Center);
        if let Some((mono, w)) = badge {
            let height = (MONO * LINE + 4.0).round();
            let face = drawn(w, height, move |f, s| {
                let rect = Rectangle::new(Point::ORIGIN, s);
                f.fill(
                    &iced::widget::canvas::Path::rounded_rectangle(
                        rect.position(),
                        rect.size(),
                        4.0.into(),
                    ),
                    crate::theme::ACCENT.get(),
                );
                f.fill_text(iced::widget::canvas::Text {
                    content: mono.clone(),
                    position: rect.center(),
                    max_width: f32::INFINITY,
                    color: crate::theme::Ink::Token(|t| t.on_accent).get(),
                    size: iced::Pixels(MONO),
                    line_height: iced::widget::text::LineHeight::Relative(1.0),
                    font: MANROPE_EXTRABOLD,
                    align_x: iced::widget::text::Alignment::Center,
                    align_y: Vertical::Center,
                    shaping: iced::widget::text::Shaping::Basic,
                });
            });
            line = line.push(face).push(gap(MONO_GAP));
        }
        let line = line
            .push(said(title, TITLE, MANROPE_BOLD, TEXT.get()))
            .push(space::horizontal())
            .push(said(count, COUNT, MANROPE, FAINT.get()));
        all.push(parts::inset(
            container(line).height(HEADER).align_y(Vertical::Center),
        ));
        if let Some((_, folder, _)) = &shown.project {
            let folder = kit::elide_start(folder, RIGHT + more - LEFT, |t| {
                kit::measure(t, FOLDER, MARTIAN)
            });
            let line = container(said(folder.clone(), FOLDER, MARTIAN, FAINT.get()))
                .height(SCREEN_LINE)
                .align_y(Vertical::Center);
            all.push(ui::line(parts::inset(line), folder).into());
        }
        if let Some(screen) = &shown.screen {
            let line = container(said(screen.clone(), SCREEN, MANROPE, FAINT.get()))
                .height(SCREEN_LINE)
                .align_y(Vertical::Center);
            all.push(ui::line(parts::inset(line), screen.clone()).into());
        }
        all.push(Space::new().height(GAP).into());
        if shown.rows.is_empty() {
            let empty = container(said(words.no_window(), EMPTY, MANROPE, FAINT.get()))
                .padding(Padding {
                    top: EMPTY_PAD,
                    ..Padding::ZERO
                })
                .height(EMPTY_PAD + EMPTY * LINE + EMPTY_PAD + GAP);
            all.push(ui::line(parts::inset(empty), words.no_window()).into());
        } else {
            all.push(rows(words, shown, &titles, list, ui.focus));
        }
        if shown.project.is_some() {
            all.push(close_project(words, more, ui.focus));
        }
    }
    container(iced::widget::Column::with_children(all))
        .padding(Padding {
            top: HEADER_TOP,
            right: LEFT - ROW_OUT,
            bottom: PAD_BOTTOM + BORDER,
            left: LEFT - ROW_OUT,
        })
        .into()
}

/// The rows, in a list that scrolls past 8; another desktop's list from
/// its top.
fn rows<'a>(
    words: Words,
    shown: &Source,
    titles: &[String],
    list: List,
    focus: Option<Target>,
) -> El<'a> {
    let scrolls = list.scrolls();
    // A group a screen (#947): its name right over its rows, the groups
    // the rows' gap apart.
    let group = |label: Option<&str>, rows: iced::widget::Column<'a, Msg>| -> El<'a> {
        match label {
            Some(label) => column![parts::screen_label(label, ROW_PAD), rows].into(),
            None => rows.into(),
        }
    };
    let mut groups: Vec<El<'a>> = Vec::new();
    let mut label: Option<&str> = None;
    let mut column = column![].spacing(ROW_GAP);
    for (at, (row, title)) in shown.rows.iter().zip(titles).enumerate() {
        if let Some((_, next)) = shown.labels.iter().find(|(first, _)| *first == at) {
            if at > 0 {
                let rows = std::mem::replace(&mut column, column![].spacing(ROW_GAP));
                groups.push(group(label, rows));
            }
            label = Some(next);
        }
        let target = Target::Window(row.id);
        let found = desktops::icons::of(&row.app);
        let name = if row.app.is_empty() {
            row.title.clone()
        } else {
            letter_of(&row.app).to_owned()
        };
        // Minimised: greyed, its icon at half.
        let (opacity, colour) = if row.minimized {
            (MINIMIZED_ICON, FAINT)
        } else {
            (1.0, TEXT)
        };
        let icon = drawn(ICON, ICON, move |f, s| {
            kit::app_tile(
                f,
                Rectangle::new(Point::ORIGIN, s),
                (found.as_ref(), &name),
                (ICON_RADIUS, LETTER),
                opacity,
            );
        });
        let line = row![
            icon,
            gap(ICON_GAP),
            said(title.clone(), NAME, MANROPE, colour.get())
        ]
        .align_y(Vertical::Center);
        let pressed = iced::widget::button(container(line).center_y(Length::Fill))
            .padding(Padding {
                left: ROW_PAD,
                ..Padding::ZERO
            })
            .width(Length::Fill)
            .height(ROW)
            .style(|_, status| {
                if style::lit(status) {
                    style::hovered(FILL.get(), SMALL_RADIUS)
                } else {
                    style::clear()
                }
            })
            .on_press(Msg::Act(target));
        let mut said_as = row.title.clone();
        if row.minimized {
            said_as.push_str(txt::MINIMISED.get(words.lang()));
        }
        let declared = control(
            mouse_area(pressed).on_right_press(Msg::Menu(target)),
            target.id(),
            Role::ListItem,
            said_as,
        )
        .focus(focus == Some(target), Msg::Focus(target), SMALL_RADIUS)
        .activate(Msg::Act(target))
        .rows(0);
        column = column.push(container(declared).id(Id::from(target.id() + ":row")));
    }
    groups.push(group(label, column));
    let column = iced::widget::Column::with_children(groups).spacing(ROW_GAP);
    // The rows reach the scrollbar's 2 px short, as the canvas's.
    let rows = container(column).padding(Padding {
        right: if scrolls { SCROLLED_END } else { 0.0 },
        ..Padding::ZERO
    });
    let list = parts::list_by(rows.into(), LIST_ID, list.view.height, None, Some(NOTCH));
    // Keyed by whose it is: another desktop's starts at its top.
    let key = (u64::from(shown.row) << 8) | u64::from(shown.index);
    keyed_column([(key, list)]).into()
}

/// A project's "Fermer le projet…", under a divider.
fn close_project<'a>(words: Words, more: f32, focus: Option<Target>) -> El<'a> {
    let word = hocus_words::shell::project::CLOSE_PROJECT.get(words.lang());
    let line = row![
        drawn(ICON, ICON, |f, s| folder_closing(f, s, TEXT.get())),
        gap(10.0),
        said(word, NAME, MANROPE, TEXT.get())
    ]
    .align_y(Vertical::Center);
    let pressed = iced::widget::button(container(line).center_y(Length::Fill))
        .padding(Padding {
            left: ROW_PAD,
            ..Padding::ZERO
        })
        .width(Length::Fill)
        .height(CLOSE_ROW)
        .style(|_, status| {
            if style::lit(status) {
                style::hovered(FILL.get(), SMALL_RADIUS)
            } else {
                style::clear()
            }
        })
        .on_press(Msg::Act(Target::CloseProject));
    let target = Target::CloseProject;
    let declared = control(pressed, target.id(), Role::Button, word)
        .focus(focus == Some(target), Msg::Focus(target), SMALL_RADIUS)
        .activate(Msg::Act(target));
    let width = RIGHT + more - LEFT + 2.0 * ROW_OUT;
    column![
        Space::new().height(CLOSE_RULE_GAP),
        container(Space::new().width(width).height(CLOSE_RULE)).style(|_| container::Style {
            background: Some(iced::Color::from_rgba8(255, 255, 255, 0.06).into()),
            ..container::Style::default()
        }),
        Space::new().height(CLOSE_RULE_GAP),
        container(declared).width(width),
    ]
    .into()
}

/// A folder with a cross (the mockup's 24 px drawing), `size` large.
fn folder_closing(f: &mut iced::widget::canvas::Frame, size: Size, ink: iced::Color) {
    use iced::widget::canvas::{LineCap, LineJoin, Path, Stroke};
    let k = size.width / 24.0;
    let p = |x: f32, y: f32| Point::new(x * k, y * k);
    let stroke = Stroke {
        line_cap: LineCap::Round,
        line_join: LineJoin::Round,
        ..Stroke::default().with_color(ink).with_width(1.8 * k)
    };
    f.stroke(
        &Path::new(|b| {
            b.move_to(p(3.0, 7.0));
            b.quadratic_curve_to(p(3.0, 5.0), p(5.0, 5.0));
            b.line_to(p(9.0, 5.0));
            b.line_to(p(11.0, 7.0));
            b.line_to(p(19.0, 7.0));
            b.quadratic_curve_to(p(21.0, 7.0), p(21.0, 9.0));
            b.line_to(p(21.0, 17.0));
            b.quadratic_curve_to(p(21.0, 19.0), p(19.0, 19.0));
            b.line_to(p(5.0, 19.0));
            b.quadratic_curve_to(p(3.0, 19.0), p(3.0, 17.0));
            b.close();
            b.move_to(p(9.5, 11.5));
            b.line_to(p(14.5, 16.5));
            b.move_to(p(14.5, 11.5));
            b.line_to(p(9.5, 16.5));
        }),
        stroke,
    );
}

/// What it shows, said in the log as it changes.
fn say(words: Words, shown: &Source, count: &str, titles: &[String], ui: &mut Ui) {
    if ui.said.as_ref() == Some(shown) {
        return;
    }
    tracing::debug!(
        bar = %shown.bar,
        title = %shown.title,
        count = %count,
        empty = ?shown.rows.is_empty().then(|| words.no_window()),
        rows = ?titles,
        minimized = shown.rows.iter().filter(|r| r.minimized).count(),
        screen = ?shown.screen,
        screens = ?shown.labels,
        "the desktop's list shows it"
    );
    ui.said = Some(shown.clone());
}

/// What an application's letter tile is named by: its id's last part
/// (`org.gnome.Nautilus`'s `Nautilus`), else what is given.
fn letter_of(name: &str) -> &str {
    name.rsplit('.')
        .next()
        .filter(|n| !n.is_empty())
        .unwrap_or(name)
}

// --- What a message does -------------------------------------------------------

fn handle(message: Msg) {
    let before = ui(|ui| ui.focus);
    match message {
        Msg::Stale => {}
        Msg::Pressed => ui(|ui| ui.focus = None),
        Msg::Focus(target) => ui(|ui| ui.focus = Some(target)),
        Msg::Act(Target::Window(id)) => {
            tracing::debug!(window = id, "a desktop's list brings a window");
            super::send(vec![Effect::Bring(id)]);
            event(Seen::Chosen);
        }
        Msg::Act(Target::CloseProject) => {
            let name = ui(|ui| {
                ui.shown
                    .as_ref()
                    .and_then(|s| s.project.as_ref())
                    .map(|p| p.2.clone())
            });
            if let Some(name) = name {
                tracing::debug!(name, "a desktop's list closes its project");
                super::send(vec![Effect::Tell(
                    hocus_link::ToCompositor::ProjectCloseAsk(name),
                )]);
                event(Seen::Chosen);
            }
        }
        Msg::Menu(Target::CloseProject) => {}
        Msg::Menu(Target::Window(id)) => {
            let shown = ui(|ui| ui.shown.clone());
            if let Some(shown) = shown
                && let Some(row) = shown.rows.iter().find(|r| r.id == id)
            {
                super::window_menu::ask(&shown.bar, id, None, &row.title, &row.app);
            }
        }
    }
    let (focus, item) = ui(|ui| {
        let shown = ui.shown.as_ref();
        // A row gone takes the ring with it.
        if let Some(Target::Window(id)) = ui.focus
            && !shown.is_some_and(|s| s.rows.iter().any(|r| r.id == id))
        {
            ui.focus = None;
        }
        (ui.focus, shown.map(|s| s.item))
    });
    if let Some(target) = focus.filter(|f| Some(*f) != before) {
        LATER.push(ui::reveal(Id::new(LIST_ID), Id::from(target.id() + ":row")));
    }
    if let Some(item) = item {
        super::refit(item);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn its_height_follows_its_rows() {
        // The mockup's: 10 + 26 + 4 inside the rim, 12 under; 32 px rows
        // 2 px apart.
        assert_eq!(height_of(1, 0, CONTENT_TOP), 1 + 10 + 26 + 4 + 32 + 12 + 1);
        assert_eq!(
            height_of(3, 0, CONTENT_TOP),
            1 + 10 + 26 + 4 + 3 * 32 + 2 * 2 + 12 + 1
        );
        // Another screen's: its line under the title, 18 px.
        assert_eq!(
            height_of(1, 0, content_top(true)),
            height_of(1, 0, CONTENT_TOP) + 18
        );
        // Empty: its line, and the rows' empty place under it.
        assert_eq!(height_of(0, 0, CONTENT_TOP), 80);
        assert_eq!(TITLE_ROOM, 189.0);
        // Past 8 rows, 8 show and the rest scrolls.
        assert_eq!(height_of(12, 0, CONTENT_TOP), height_of(8, 0, CONTENT_TOP));
        assert!(!list_of(8, 0, CONTENT_TOP, 0.0).scrolls());
        assert_eq!(
            list_of(12, 0, CONTENT_TOP, 0.0).most_scroll(),
            4.0 * (ROW + ROW_GAP)
        );
        // A project's: its folder's line under its title.
        assert_eq!(
            height_of(1, 0, content_top_of(false, true)),
            height_of(1, 0, CONTENT_TOP) + 18
        );
        // A project on two screens (#947): each name over its rows, the
        // names not counted among the 8 rows.
        assert_eq!(
            height_of(3, 2, CONTENT_TOP),
            height_of(3, 0, CONTENT_TOP) + (2.0 * parts::SCREEN_LABEL).round() as u32
        );
        assert!(!list_of(8, 2, CONTENT_TOP, 0.0).scrolls());
    }
}
