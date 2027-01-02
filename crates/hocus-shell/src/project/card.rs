//! What a project holds (docs/design/projects.md §4, board 5), its card
//! open (under its thumbnail) or closed (centred, from the launcher), on
//! the widget kit, the mockup's sizes.
//!
//! 600 px wide, 18 inside, its parts 14 apart, radius 16. Its monogram on
//! a 42 px badge (radius 12, the accent's gradient), its name (17 px,
//! 700) and the pill "ouvert · bureau 1" (11.5 px, 700, the accent's
//! tint), its folder under them (Martian Mono 11.5 px, `text.faint`),
//! "depuis 09:12" on the right (12 px). Then the desktop's sketch (160 ×
//! 100, as the bar's tiles draw it) beside "FENÊTRES · 3" and a 28 px row
//! per window: its icon, its title (13 px), where it is (11.5 px); the
//! sketch draws each window at its place, back to front. Then, past a
//! divider, "TERMINAUX" and a 28 px row per terminal: its folder (Martian
//! Mono 11.5 px) and its application. Then, on a faint ground, that private
//! windows are never read nor kept, and "Fermer le projet…" (open) or
//! "Rouvrir" (closed, the accent) on the right. Closed, its badge and pill
//! are grey and it says when it was closed.
//!
//! Then, past a divider each, a browser window's tabs (lot C): "ONGLETS ·
//! FIREFOX · 7" and a 26 px row per tab, its title (13 px) and its host
//! (11.5 px), four, then "3 de plus" (12.5 px, 600, the accent's text),
//! which shows them all ("Moins" again). Then "AGENTS" (lot D): a 40 px
//! row per agent, its panda in its state (30 px), "**Claude Code** · «
//! its first prompt »" (13 px), under it its session and folder, or,
//! closed, the command that will resume it (Martian Mono 11 px), and its
//! state on the right (11.5 px, the accent's text at work).
//!
//! Then "TÂCHES · 6" (#1016, spec #1003 §4.2): the project's tasks not
//! ticked, in the user's order ("En cours"'s first), a 26 px row each, its
//! title on one line; a task an agent works on, on the right, its panda
//! (20 px, still) and "Claude · au travail" in its mood's colour. Four,
//! then "2 de plus" / "Moins", as the tabs. A click on the title opens the
//! tasks' popover on it; on the panda, goes to the agent's window.
//!
//! A project on several screens (the screens linked, #947) lists its
//! windows grouped by screen, the card's own first, each group under its
//! screen's name in capitals ("ÉCRAN DU PORTABLE", 10.5 px, 700,
//! `text.faint`); a screen with no window there has none.

use hocus_a11y::Role;
use iced::{
    Color, Element, Length, Padding, Point, Rectangle, Renderer, Size, Theme,
    alignment::Vertical,
    mouse,
    widget::{
        Space,
        canvas::{self, Frame, Path, Stroke},
        column, container, row,
    },
    window,
};

use super::{Card, Projects, Words};
use crate::theme::Ink;
use crate::{
    levels::draw::{LINE, MANROPE, MANROPE_BOLD, TEXT, rgb},
    popover::{Effect, kit},
    surfaces::Lent,
    ui::{
        self, Around,
        parts::{drawn, gap, spaced_by},
        style::said,
    },
};

type El<'a> = Element<'a, Msg>;

const WIDTH: f32 = hocus_link::PROJECT_CARD_WIDTH as f32;
const BORDER: f32 = 1.0;
const PAD: f32 = 18.0;
const INNER: f32 = WIDTH - 2.0 * (BORDER + PAD);
const GAP: f32 = 14.0;
const RADIUS: f32 = hocus_link::PROJECT_CARD_RADIUS as f32;
const BADGE: f32 = 42.0;
const BADGE_RADIUS: f32 = 12.0;
const BADGE_TEXT: f32 = 14.0;
const NAME: f32 = 17.0;
const PILL: f32 = 11.5;
const FOLDER: f32 = 11.5;
const WHEN: f32 = 12.0;
const SKETCH: Size = Size::new(160.0, 100.0);
const HEADING: f32 = 11.0;
const HEADING_BOTTOM: f32 = 4.0;
const ROW: f32 = 28.0;
const ROW_GAP: f32 = 2.0;
const ROW_PAD: f32 = 6.0;
const ICON: f32 = 16.0;
const TITLE: f32 = 13.0;
const PLACE: f32 = 11.5;
const PRIVATE: f32 = 12.0;
const PRIVATE_PAD: (f32, f32) = (8.0, 10.0);
const DIVIDER: f32 = 1.0;
const TERMINAL_FOLDER: f32 = 11.5;
const BUTTON: f32 = 36.0;
const BUTTON_PAD: f32 = 16.0;
const BUTTON_TEXT: f32 = 13.5;
const BUTTON_RADIUS: f32 = 9.0;
const TAB_ROW: f32 = 26.0;
const AGENT_ROW: f32 = 40.0;
const AGENT_PANDA: f32 = 30.0;
const AGENT_LINE: f32 = 11.0;
const TAB_ICON: f32 = 12.0;
const MORE_TEXT: f32 = 12.5;
/// The tabs a window shows before "3 de plus".
const TABS_SHOWN: usize = 4;
/// The tasks shown before "N de plus", as the tabs.
const TASKS_SHOWN: usize = TABS_SHOWN;
const TASK_ROW: f32 = TAB_ROW;
const TASK_PANDA: f32 = 20.0;
/// The tabs' little squares, as the mockup colours them, by their hosts.
const TAB_COLOURS: [u32; 6] = [0xEEF1F6, 0xF2945B, 0x8FB3FF, 0xFF7A45, 0xD97757, 0xC3B4FF];
/// The windows listed at most; the sketch shows them all.
const MOST: usize = 8;

const MARTIAN: iced::Font = iced::Font::with_name("Martian Mono");
const MANROPE_EXTRABOLD: iced::Font = iced::Font {
    weight: iced::font::Weight::ExtraBold,
    ..MANROPE
};

const fn rgba(r: u8, g: u8, b: u8, a: f32) -> Color {
    Color::from_rgba8(r, g, b, a)
}

const GLASS_TOP: Ink = Ink::Dark(rgba(22, 27, 42, 0.97));
const GLASS_BOTTOM: Ink = Ink::Dark(rgba(14, 17, 28, 0.98));
const OPAQUE_TOP: Ink = Ink::Dark(rgb(0x161B2A));
const OPAQUE_BOTTOM: Ink = Ink::Dark(rgb(0x0E111C));
const RIM: Ink = Ink::Rim(rgba(255, 255, 255, 0.10));
const FAINT: Ink = Ink::Dark(rgb(0x8C96A8));
const PILL_FILL: Ink = Ink::Accent(0.18);
const PRIVATE_FILL: Ink = Ink::Dark(rgba(255, 255, 255, 0.035));
const ON_ACCENT: Ink = Ink::Fixed(rgb(0x0B1020));
const SKETCH_TOP: Ink = Ink::Dark(rgb(0x121B32));
const SKETCH_BOTTOM: Ink = Ink::Dark(rgb(0x090D1A));
const SKETCH_RIM: Ink = Ink::Dark(rgba(255, 255, 255, 0.10));
const WINDOW: Ink = Ink::Dark(rgb(0x1F2026));
const WINDOW_RIM: Ink = Ink::Dark(rgba(255, 255, 255, 0.30));
const WINDOW_FOCUSED_RIM: Ink = Ink::Dark(rgba(126, 224, 160, 0.90));
const RULE: Ink = Ink::Dark(rgba(255, 255, 255, 0.06));
const CLOSED_PILL: Ink = Ink::Dark(rgba(255, 255, 255, 0.08));
const CLOSED_PILL_TEXT: Ink = Ink::Dark(rgb(0xA9B2C2));
const BUTTON_FILL: Ink = Ink::Dark(rgba(255, 255, 255, 0.06));
const BUTTON_RIM: Ink = Ink::Dark(rgba(255, 255, 255, 0.12));
const BUTTON_HOVER: Ink = Ink::Dark(rgba(255, 255, 255, 0.10));
const MANROPE_SEMIBOLD: iced::Font = iced::Font {
    weight: iced::font::Weight::Semibold,
    ..MANROPE
};

/// What a widget asks.
#[derive(Debug, Clone)]
pub enum Msg {
    Key(crate::popover::Pressed),
    /// "Fermer le projet…" or "Rouvrir".
    Act,
    /// "3 de plus", or "Moins".
    More,
    /// The tasks' "2 de plus", or "Moins".
    TasksMore,
    /// A task's title: the tasks' popover opens on it.
    Task(crate::tasks::Key),
    /// A task's agent's panda: its window.
    TaskAgent(crate::tasks::Key),
    Stale,
}

/// A task of the card's project (#1016): its line's key and title.
#[derive(Debug, Clone, PartialEq)]
pub struct Task {
    pub key: crate::tasks::Key,
    pub title: String,
}

/// Project `project`'s tasks among `lines`: those with its label, not
/// ticked (nor deleted, nor going), in the lines' order, the user's, the
/// "En cours" column's first.
pub fn tasks_of(lines: &crate::tasks::Lines, project: &str) -> Vec<Task> {
    lines
        .lines
        .iter()
        .filter(|l| l.going.is_none() && l.look.open() && l.has_label(project))
        .map(|l| Task {
            key: l.key.clone(),
            title: l.title.clone(),
        })
        .collect()
}

/// How many of `count` tasks show: four, all with `more`.
fn tasks_shown(count: usize, more: bool) -> usize {
    if more { count } else { count.min(TASKS_SHOWN) }
}

/// The tasks' button's words: "2 de plus", "Moins", none for four or
/// fewer.
fn tasks_button(count: usize, more: bool, words: Words) -> Option<String> {
    use hocus_words::shell::project as txt;
    (count > TASKS_SHOWN).then(|| {
        if more {
            txt::TABS_FEWER.get(words.lang).to_owned()
        } else {
            txt::tabs_more(words.lang, count - TASKS_SHOWN)
        }
    })
}

fn tasks_height(count: usize, more: bool) -> f32 {
    if count == 0 {
        return 0.0;
    }
    let n = tasks_shown(count, more) as f32;
    let button = if count > TASKS_SHOWN {
        ROW_GAP + TASK_ROW
    } else {
        0.0
    };
    GAP + DIVIDER
        + GAP
        + HEADING * LINE
        + HEADING_BOTTOM
        + n * TASK_ROW
        + (n - 1.0) * ROW_GAP
        + button
}

/// A task's id as its controls name it.
fn task_id(key: &crate::tasks::Key) -> String {
    match key {
        crate::tasks::Key::Task(id) => id.0.clone(),
        crate::tasks::Key::Adding(change) => format!("adding-{}", change.0),
    }
}

/// A browser window's tabs as the card shows them: its heading, its tabs
/// shown, and its button's words when it has more than four.
struct Tabs {
    heading: String,
    shown: Vec<hocus_link::CardTab>,
    more: Option<String>,
}

/// The browsers' windows' tabs, front first.
fn tab_sections(shown: &hocus_link::ProjectCard, more: bool, words: Words) -> Vec<Tabs> {
    use hocus_words::shell::project as txt;
    shown
        .windows
        .iter()
        .filter_map(|w| {
            let tabs = w.tabs.as_ref().filter(|t| t.count > 0)?;
            let browser = super::app_name(&w.entry, &w.app).to_uppercase();
            let heading = txt::tabs_heading(
                words.lang,
                txt::TabsHeading {
                    browser: &browser,
                    count: tabs.count,
                },
            );
            let count = tabs.count as usize;
            let button = (count > TABS_SHOWN).then(|| {
                if more {
                    txt::TABS_FEWER.get(words.lang).to_owned()
                } else {
                    txt::tabs_more(words.lang, count - TABS_SHOWN)
                }
            });
            let shown = tabs
                .shown
                .iter()
                .take(if more { usize::MAX } else { TABS_SHOWN })
                .cloned()
                .collect();
            Some(Tabs {
                heading,
                shown,
                more: button,
            })
        })
        .collect()
}

/// The agents of its windows.
fn agents(shown: &hocus_link::ProjectCard) -> Vec<hocus_link::CardAgent> {
    shown
        .windows
        .iter()
        .filter_map(|w| w.agent.clone())
        .collect()
}

fn agents_height(count: usize) -> f32 {
    if count == 0 {
        return 0.0;
    }
    let n = count.min(MOST) as f32;
    GAP + DIVIDER + GAP + HEADING * LINE + HEADING_BOTTOM + n * AGENT_ROW + (n - 1.0) * ROW_GAP
}

/// An agent's state as the card says it.
fn agent_state(state: &str, lang: crate::clock::time::Lang) -> &'static str {
    use hocus_words::shell::project as txt;
    match state {
        "working" => txt::AGENT_STATE_WORKING,
        "waiting" => txt::AGENT_STATE_WAITING,
        "done" | "seen" => txt::AGENT_STATE_DONE,
        "failed" => txt::AGENT_STATE_FAILED,
        "background" => txt::AGENT_STATE_BACKGROUND,
        _ => txt::AGENT_STATE_IDLE,
    }
    .get(lang)
}

/// The line under an agent: its session and folder, or, closed, what will
/// resume it.
fn agent_line(agent: &hocus_link::CardAgent, lang: crate::clock::time::Lang) -> String {
    use hocus_words::shell::project as txt;
    match &agent.resume {
        Some(command) => txt::agent_resumes(lang, command),
        None => txt::agent_session(
            lang,
            txt::AgentSession {
                session: &agent.session,
                folder: &crate::desktops::folder_shown(&agent.folder),
            },
        ),
    }
}

fn tabs_height(sections: &[Tabs]) -> f32 {
    sections
        .iter()
        .map(|t| {
            let n = t.shown.len() as f32;
            let rows = if n > 0.0 {
                n * TAB_ROW + (n - 1.0) * ROW_GAP
            } else {
                0.0
            };
            let button = if t.more.is_some() {
                ROW_GAP + TAB_ROW
            } else {
                0.0
            };
            GAP + DIVIDER + GAP + HEADING * LINE + HEADING_BOTTOM + rows + button
        })
        .sum()
}

/// A window of the card: its id, icon's app, title and place.
#[derive(Debug, Clone, PartialEq)]
struct Row {
    id: u64,
    app: String,
    title: String,
    place: hocus_link::WindowPlace,
}

/// The windows' rows, front first: their titles, else their
/// applications' names. On several screens (#947), grouped by screen,
/// the card's own first, then the others as they come, each front
/// first; with each group's screen and its first row. A window whose
/// screen is not there (closed) comes back on the card's screen: it is
/// in its group.
fn rows(shown: &hocus_link::ProjectCard) -> (Vec<Row>, Vec<(usize, hocus_link::DeskScreen)>) {
    let row = |w: &hocus_link::CardWindow| Row {
        id: w.id,
        app: w.app.clone(),
        title: if w.title.trim().is_empty() {
            super::app_name(&w.entry, &w.app)
        } else {
            w.title.clone()
        },
        place: w.place,
    };
    if shown.windows.iter().all(|w| w.screen.is_none()) {
        return (shown.windows.iter().map(row).collect(), Vec::new());
    }
    let own = |w: &hocus_link::CardWindow| {
        w.screen
            .as_ref()
            .map_or(shown.output.as_str(), |s| s.output.as_str())
            .to_owned()
    };
    let mut order: Vec<String> = vec![shown.output.clone()];
    for w in &shown.windows {
        let output = own(w);
        if !order.contains(&output) {
            order.push(output);
        }
    }
    let mut all = Vec::new();
    let mut labels = Vec::new();
    for output in order {
        let theirs: Vec<&hocus_link::CardWindow> =
            shown.windows.iter().filter(|w| own(w) == output).collect();
        if theirs.is_empty() {
            continue;
        }
        let screen = theirs
            .iter()
            .find_map(|w| w.screen.clone())
            .or_else(|| crate::desktops::known_screen(&output));
        if let Some(screen) = screen {
            labels.push((all.len(), screen));
        }
        all.extend(theirs.into_iter().map(row));
    }
    (all, labels)
}

/// The screens' labels among the rows shown, 8 at most.
fn labels_shown(labels: &[(usize, hocus_link::DeskScreen)]) -> usize {
    labels.iter().filter(|(first, _)| *first < MOST).count()
}

/// The terminals' rows: their folders, shown, and their applications.
fn terminals(shown: &hocus_link::ProjectCard) -> Vec<(String, String)> {
    shown
        .windows
        .iter()
        .filter_map(|w| {
            let folder = w.terminal.as_ref()?;
            Some((
                crate::desktops::folder_shown(folder),
                super::app_name(&w.entry, &w.app),
            ))
        })
        .collect()
}

fn terminals_height(count: usize) -> f32 {
    if count == 0 {
        return 0.0;
    }
    let n = count.min(MOST) as f32;
    GAP + DIVIDER + GAP + HEADING * LINE + HEADING_BOTTOM + n * ROW + (n - 1.0) * ROW_GAP
}

/// The windows' part, `count` rows under `labels` screens' names
/// (#947).
fn windows_height(count: usize, labels: usize) -> f32 {
    let n = count.min(MOST) as f32;
    let rows = if n > 0.0 {
        n * ROW + (n - 1.0) * ROW_GAP
    } else {
        0.0
    };
    let labels = labels as f32 * crate::ui::parts::SCREEN_LABEL;
    (HEADING * LINE + HEADING_BOTTOM + rows + labels).max(SKETCH.height)
}

/// Its size, logical pixels, its tabs four a window, `tasks` tasks, four
/// shown.
pub fn size(shown: &hocus_link::ProjectCard, tasks: usize, words: Words) -> (u32, u32) {
    size_of(shown, false, (tasks, false), words)
}

/// Its size, logical pixels, its tabs all shown when `more`, and `tasks`'
/// count, all shown when its flag says.
pub fn size_of(
    shown: &hocus_link::ProjectCard,
    more: bool,
    tasks: (usize, bool),
    words: Words,
) -> (u32, u32) {
    let private = PRIVATE * LINE + 2.0 * PRIVATE_PAD.0;
    let height = 2.0 * (BORDER + PAD)
        + BADGE
        + GAP
        + windows_height(shown.windows.len(), labels_shown(&rows(shown).1))
        + terminals_height(terminals(shown).len())
        + tabs_height(&tab_sections(shown, more, words))
        + agents_height(agents(shown).len())
        + tasks_height(tasks.0, tasks.1)
        + GAP
        + private
        + GAP
        + BUTTON;
    (WIDTH as u32, height.ceil() as u32)
}

/// The card on its surface `id`, on the glass (else opaque).
pub fn view<'a>(
    projects: &'a Lent<Projects>,
    id: window::Id,
    words: Words,
    glass: bool,
) -> Element<'a, crate::Message> {
    Around::new(
        id,
        build(projects, id, words),
        move |m| handle(projects, m),
        Msg::Stale,
    )
    .own(hocus_link::PROJECT_CARD_NAMESPACE, move || {
        projects.read(|p| p.card_on(id).is_some()).unwrap_or(false)
    })
    .rebuild(move || build(projects, id, words))
    .keys(move |pressed| Some(Msg::Key(pressed.clone())))
    .on(iced::widget::canvas(Tint {
        radius: RADIUS,
        top: if glass { GLASS_TOP } else { OPAQUE_TOP },
        bottom: if glass { GLASS_BOTTOM } else { OPAQUE_BOTTOM },
        rim: RIM,
    })
    .width(Length::Fill)
    .height(Length::Fill))
}

fn handle(projects: &Lent<Projects>, message: Msg) {
    let now = std::time::Instant::now();
    let done = projects.change(|p| {
        let mut popover = None;
        let effects = match &message {
            Msg::Stale => Vec::new(),
            Msg::Act => act(p, now),
            Msg::More => more(p, |c| c.more = !c.more),
            Msg::TasksMore => more(p, |c| c.tasks_more = !c.tasks_more),
            Msg::Task(key) => {
                let mut effects = Vec::new();
                if let Some(card) = p.card.as_deref() {
                    tracing::info!(task = task_id(key), "the card opens a task in the popover");
                    popover = Some((card.shown.output.clone(), key.clone()));
                    p.close(now, &mut effects);
                }
                effects
            }
            Msg::TaskAgent(key) => to_agent(p, key, now),
            Msg::Key(pressed) => key(p, pressed, now),
        };
        (effects, p.due().is_some(), popover)
    });
    let Some((effects, due, popover)) = done else {
        return;
    };
    if !effects.is_empty() {
        crate::popover::send(effects);
    }
    // Once the card let go of the projects: the popover's opening closes
    // the others.
    if let Some((output, key)) = popover {
        crate::tasks::open_on(&output, &key);
    }
    if due {
        crate::surfaces::ask(crate::surfaces::Asked::Project(super::Come::Tick));
    }
}

/// A task's panda: the card closes and the compositor goes to its
/// agent's window, as the task's line's panda does.
fn to_agent(p: &mut Projects, key: &crate::tasks::Key, now: std::time::Instant) -> Vec<Effect> {
    let Some(on) = crate::tasks::agents::on_it(key) else {
        return Vec::new();
    };
    tracing::info!(
        agent = on.id,
        task = task_id(key),
        "the card's task goes to its agent"
    );
    let mut effects = vec![Effect::Tell(hocus_link::ToCompositor::GoToAgent {
        id: on.id,
        row: None,
    })];
    p.close(now, &mut effects);
    effects
}

/// "3 de plus" or "Moins", of the tabs or the tasks (`flip`): the card
/// grows or shrinks to them.
fn more(p: &mut Projects, flip: impl FnOnce(&mut Card)) -> Vec<Effect> {
    let Some(card) = p.card.as_deref_mut() else {
        return Vec::new();
    };
    flip(card);
    let size = size_of(
        &card.shown,
        card.more,
        (card.tasks.len(), card.tasks_more),
        super::words(),
    );
    let place = super::place(card.shown.at, size, card.shown.screen);
    let mut effects = vec![Effect::Resize {
        id: card.surface,
        size,
        margin: Some((place.1, 0, 0, place.0)),
    }];
    effects.extend(super::woken());
    effects
}

/// "Fermer le projet…" (its confirmation) or "Rouvrir": the card closes.
fn act(p: &mut Projects, now: std::time::Instant) -> Vec<Effect> {
    let Some(card) = p.card.as_deref() else {
        return Vec::new();
    };
    let name = card.shown.name.clone();
    let tell = match card.shown.state {
        hocus_link::ProjectState::Open { .. } => {
            tracing::info!(name, "the card closes its project");
            hocus_link::ToCompositor::ProjectCloseAsk(name)
        }
        hocus_link::ProjectState::Closed { .. } => {
            tracing::info!(name, "the card reopens its project");
            hocus_link::ToCompositor::ProjectOpen {
                output: card.shown.output.clone(),
                name,
            }
        }
    };
    let mut effects = vec![Effect::Tell(tell)];
    p.close(now, &mut effects);
    effects
}

/// A key on the card: `Esc` closes it, `Enter` is its button.
pub fn key(
    p: &mut Projects,
    pressed: &crate::popover::Pressed,
    now: std::time::Instant,
) -> Vec<Effect> {
    use iced::keyboard::{Key, key::Named};
    match pressed.key {
        Key::Named(Named::Escape) => {
            let mut effects = Vec::new();
            p.close(now, &mut effects);
            effects
        }
        Key::Named(Named::Enter) => act(p, now),
        _ => Vec::new(),
    }
}

fn build<'a>(projects: &'a Lent<Projects>, id: window::Id, words: Words) -> El<'a> {
    projects
        .change(|p| {
            let card = p.card.as_deref_mut().filter(|c| c.surface == id)?;
            let (rows, labels) = rows(&card.shown);
            let labels: Vec<(usize, String)> = labels
                .iter()
                .map(|(first, s)| {
                    (
                        *first,
                        crate::levels::model::Words::new(words.lang).screen_label(s),
                    )
                })
                .collect();
            let now = shows(card, &rows, &labels, words);
            if now != card.logged {
                tracing::debug!(said = %now, "the project's card shows it");
                card.logged = now;
            }
            Some(content(card, &rows, &labels, words))
        })
        .flatten()
        .unwrap_or_else(|| Space::new().into())
}

/// Since when it is open, as the clock says it.
fn since(seconds: i64) -> String {
    jiff::Timestamp::from_second(seconds)
        .map(|t| {
            t.to_zoned(jiff::tz::TimeZone::system())
                .strftime("%H:%M")
                .to_string()
        })
        .unwrap_or_default()
}

/// What it shows, in words, for the log and the tests.
fn shows(card: &Card, rows: &[Row], labels: &[(usize, String)], words: Words) -> String {
    let windows: Vec<String> = rows
        .iter()
        .map(|r| format!("{} ({})", r.title, words.place(r.place)))
        .collect();
    let (pill, when) = pill_and_when(&card.shown, words);
    let tabs: Vec<(String, Vec<String>)> = tab_sections(&card.shown, card.more, words)
        .into_iter()
        .map(|t| {
            (
                t.heading,
                t.shown
                    .iter()
                    .map(|tab| format!("{} ({})", tab.title, tab.host))
                    .collect(),
            )
        })
        .collect();
    let agents: Vec<String> = agents(&card.shown)
        .iter()
        .map(|a| {
            format!(
                "{} · {} · {} ({})",
                a.tool,
                a.prompt,
                agent_line(a, words.lang),
                agent_state(&a.state, words.lang)
            )
        })
        .collect();
    let tasks = if card.tasks.is_empty() {
        "none".to_owned()
    } else {
        let rows: Vec<String> = card
            .tasks
            .iter()
            .take(tasks_shown(card.tasks.len(), card.tasks_more))
            .map(|t| match crate::tasks::agents::on_it(&t.key) {
                Some(on) => format!("{} <{}>", t.title, on.said(words.lang)),
                None => t.title.clone(),
            })
            .collect();
        format!(
            "{:?} {rows:?} more={:?}",
            hocus_words::shell::project::tasks_heading(words.lang, card.tasks.len()),
            tasks_button(card.tasks.len(), card.tasks_more, words),
        )
    };
    format!(
        "name={:?} state={pill:?} folder={:?} when={when:?} windows={windows:?} screens={labels:?} terminals={:?} tabs={tabs:?} agents={agents:?} tasks={tasks}",
        card.shown.name,
        card.shown.folder,
        terminals(&card.shown),
    )
}

/// Its pill ("ouvert · bureau 1", "fermé") and when ("depuis 09:12",
/// "fermé hier à 18:40").
fn pill_and_when(shown: &hocus_link::ProjectCard, words: Words) -> (String, String) {
    match shown.state {
        hocus_link::ProjectState::Open { desktop, since: at } => (
            words.open_on(usize::from(desktop) + 1),
            words.since(&since(at)),
        ),
        hocus_link::ProjectState::Closed { at } => (
            hocus_words::shell::project::CLOSED_PILL
                .get(words.lang)
                .to_owned(),
            closed_when(at, words.lang),
        ),
    }
}

/// When a project was closed, as the user reads it: "fermé à 18:40",
/// "fermé hier à 18:40", "fermé le 2 novembre".
pub fn closed_when(seconds: i64, lang: crate::clock::time::Lang) -> String {
    use hocus_words::shell::project as txt;
    let Ok(at) = jiff::Timestamp::from_second(seconds) else {
        return String::new();
    };
    let tz = jiff::tz::TimeZone::system();
    let at = at.to_zoned(tz.clone());
    let today = jiff::Zoned::now().with_time_zone(tz).date();
    let time = at.strftime("%H:%M").to_string();
    if at.date() == today {
        txt::closed_today(lang, &time)
    } else if today.yesterday().is_ok_and(|y| y == at.date()) {
        txt::closed_yesterday(lang, &time)
    } else {
        let months = hocus_words::date::MONTHS.get(lang);
        let month = months
            .get(usize::try_from(at.month() - 1).unwrap_or(0))
            .copied()
            .unwrap_or_default();
        txt::closed_on(lang, format!("{} {month}", at.day()))
    }
}

fn content<'a>(card: &Card, rows: &[Row], labels: &[(usize, String)], words: Words) -> El<'a> {
    let shown = &card.shown;
    let open = matches!(shown.state, hocus_link::ProjectState::Open { .. });
    let mono = hocus_link::projects::monogram(&shown.name);
    let badge = drawn(BADGE, BADGE, move |f, s| {
        let rect = Rectangle::new(Point::ORIGIN, s);
        let (from, to) = if open {
            (crate::theme::ACCENT.get(), crate::theme::ACCENT_TEXT.get())
        } else {
            (rgb(0x3A4256), rgb(0x5C6678))
        };
        let fill = canvas::gradient::Linear::new(Point::ORIGIN, Point::new(s.width, s.height))
            .add_stop(0.0, from)
            .add_stop(1.0, to);
        f.fill(
            &Path::rounded_rectangle(rect.position(), rect.size(), BADGE_RADIUS.into()),
            canvas::Fill::from(fill),
        );
        f.fill_text(canvas::Text {
            content: mono.clone(),
            position: rect.center(),
            max_width: f32::INFINITY,
            color: if open { ON_ACCENT.get() } else { TEXT.get() },
            size: iced::Pixels(BADGE_TEXT),
            line_height: iced::widget::text::LineHeight::Relative(1.0),
            font: MANROPE_EXTRABOLD,
            align_x: iced::widget::text::Alignment::Center,
            align_y: Vertical::Center,
            shaping: iced::widget::text::Shaping::Basic,
        });
    });
    let (pill_text, when) = pill_and_when(shown, words);
    let pill = container(said(
        pill_text.clone(),
        PILL,
        MANROPE_BOLD,
        if open {
            crate::theme::ACCENT_TEXT.get()
        } else {
            CLOSED_PILL_TEXT.get()
        },
    ))
    .padding(Padding {
        top: 2.0,
        right: 8.0,
        bottom: 2.0,
        left: 8.0,
    })
    .style(move |_| container::Style {
        background: Some(if open { PILL_FILL } else { CLOSED_PILL }.get().into()),
        border: iced::Border {
            radius: 8.0.into(),
            ..iced::Border::default()
        },
        ..container::Style::default()
    });
    let when_w = kit::measure(&when, WHEN, MANROPE);
    let room = INNER - BADGE - 12.0 - when_w - 12.0;
    let pill_w = kit::measure(&pill_text, PILL, MANROPE_BOLD) + 16.0;
    let name = kit::elide(&shown.name, room - pill_w - 10.0, |t| {
        kit::measure(t, NAME, MANROPE_BOLD)
    });
    let folder = kit::elide_start(&crate::desktops::folder_shown(&shown.folder), room, |t| {
        kit::measure(t, FOLDER, MARTIAN)
    });
    let titles = column![
        row![
            ui::line(
                said(name, NAME, MANROPE_BOLD, TEXT.get()),
                shown.name.clone()
            ),
            gap(10.0),
            ui::line(pill, pill_text),
        ]
        .align_y(Vertical::Center),
        ui::line(said(folder.clone(), FOLDER, MARTIAN, FAINT.get()), folder),
    ]
    .spacing(2.0);
    let head = row![
        badge,
        gap(12.0),
        titles,
        iced::widget::space::horizontal(),
        ui::line(said(when.clone(), WHEN, MANROPE, FAINT.get()), when),
    ]
    .height(BADGE)
    .align_y(Vertical::Center);
    // The desktop's sketch, and its windows.
    let sketched: Vec<hocus_link::CardWindow> = shown
        .windows
        .iter()
        .filter(|w| w.place != hocus_link::WindowPlace::Minimized)
        .cloned()
        .collect();
    let sketch = drawn(SKETCH.width, SKETCH.height, move |f, s| {
        sketch_of(f, Rectangle::new(Point::ORIGIN, s), &sketched);
    });
    let heading = words.windows_heading(rows.len());
    let mut list = column![ui::line(
        container(spaced_by(
            &heading,
            HEADING,
            MANROPE_BOLD,
            FAINT.get(),
            0.08
        ))
        .padding(Padding {
            left: ROW_PAD,
            bottom: HEADING_BOTTOM,
            ..Padding::ZERO
        })
        .height(HEADING * LINE + HEADING_BOTTOM),
        heading.clone(),
    )]
    .spacing(0.0);
    let list_width = INNER - SKETCH.width - 14.0;
    // A group a screen (#947): its name right over its rows, the groups
    // the rows' gap apart.
    let group = |label: Option<&str>, rows: iced::widget::Column<'a, Msg>| -> El<'a> {
        match label {
            Some(label) => column![crate::ui::parts::screen_label(label, ROW_PAD), rows].into(),
            None => rows.into(),
        }
    };
    let mut groups: Vec<El<'a>> = Vec::new();
    let mut label: Option<&str> = None;
    let mut windows = column![].spacing(ROW_GAP);
    let mut shown_labels = 0;
    for (at, row) in rows.iter().enumerate().take(MOST) {
        if let Some((_, next)) = labels.iter().find(|(first, _)| *first == at) {
            if at > 0 {
                let rows = std::mem::replace(&mut windows, column![].spacing(ROW_GAP));
                groups.push(group(label, rows));
            }
            label = Some(next);
            shown_labels += 1;
        }
        windows = windows.push(window_row(row, words, list_width));
    }
    groups.push(group(label, windows));
    list = list.push(iced::widget::Column::with_children(groups).spacing(ROW_GAP));
    let middle = row![sketch, gap(14.0), list].height(windows_height(rows.len(), shown_labels));
    // That private windows are never read.
    let private = container(
        row![
            drawn(14.0, 14.0, |f, s| lock(f, s, FAINT.get())),
            gap(8.0),
            said(words.private().to_owned(), PRIVATE, MANROPE, FAINT.get()),
        ]
        .align_y(Vertical::Center),
    )
    .width(INNER)
    .padding(Padding {
        top: PRIVATE_PAD.0,
        right: PRIVATE_PAD.1,
        bottom: PRIVATE_PAD.0,
        left: PRIVATE_PAD.1,
    })
    .style(|_| container::Style {
        background: Some(PRIVATE_FILL.get().into()),
        border: iced::Border {
            radius: 10.0.into(),
            ..iced::Border::default()
        },
        ..container::Style::default()
    });
    let mut all = column![head, Space::new().height(GAP), middle];
    let terminals = terminals(shown);
    if !terminals.is_empty() {
        let heading = hocus_words::shell::project::TERMINALS_HEADING.get(words.lang);
        let mut list = column![ui::line(
            container(spaced_by(heading, HEADING, MANROPE_BOLD, FAINT.get(), 0.08))
                .padding(Padding {
                    left: ROW_PAD,
                    bottom: HEADING_BOTTOM,
                    ..Padding::ZERO
                })
                .height(HEADING * LINE + HEADING_BOTTOM),
            heading,
        )];
        let mut lines = column![].spacing(ROW_GAP);
        for (folder, app) in terminals.iter().take(MOST) {
            lines = lines.push(terminal_row(folder, app));
        }
        list = list.push(lines);
        all = all
            .push(Space::new().height(GAP))
            .push(rule())
            .push(Space::new().height(GAP))
            .push(list);
    }
    for tabs in tab_sections(shown, card.more, words) {
        all = all
            .push(Space::new().height(GAP))
            .push(rule())
            .push(Space::new().height(GAP))
            .push(tabs_list(tabs));
    }
    let agents = agents(shown);
    if !agents.is_empty() {
        let heading = hocus_words::shell::project::AGENTS_HEADING.get(words.lang);
        let mut list = column![ui::line(
            container(spaced_by(heading, HEADING, MANROPE_BOLD, FAINT.get(), 0.08))
                .padding(Padding {
                    left: ROW_PAD,
                    bottom: HEADING_BOTTOM,
                    ..Padding::ZERO
                })
                .height(HEADING * LINE + HEADING_BOTTOM),
            heading,
        )];
        let mut rows = column![].spacing(ROW_GAP);
        for agent in agents.iter().take(MOST) {
            rows = rows.push(agent_row(agent, words));
        }
        list = list.push(rows);
        all = all
            .push(Space::new().height(GAP))
            .push(rule())
            .push(Space::new().height(GAP))
            .push(list);
    }
    if !card.tasks.is_empty() {
        all = all
            .push(Space::new().height(GAP))
            .push(rule())
            .push(Space::new().height(GAP))
            .push(tasks_list(&card.tasks, card.tasks_more, words));
    }
    let all = all
        .push(Space::new().height(GAP))
        .push(ui::line(private, words.private()))
        .push(Space::new().height(GAP))
        .push(button_row(open, words));
    container(all)
        .padding(Padding {
            top: BORDER + PAD,
            right: BORDER + PAD,
            bottom: 0.0,
            left: BORDER + PAD,
        })
        .into()
}

/// An agent's row: its panda in its state, its tool and first prompt,
/// under them its session or what will resume it, its state.
fn agent_row<'a>(agent: &hocus_link::CardAgent, words: Words) -> El<'a> {
    let state = agent_state(&agent.state, words.lang);
    let state_w = kit::measure(state, PLACE, MANROPE);
    let room = INNER - 2.0 * ROW_PAD - AGENT_PANDA - 10.0 - state_w - 12.0;
    let tool_w = kit::measure(&agent.tool, TITLE, MANROPE_BOLD);
    let prompt = if agent.prompt.is_empty() {
        String::new()
    } else {
        let quoted = match words.lang {
            crate::clock::time::Lang::French => format!(" · « {} »", agent.prompt),
            _ => format!(" · “{}”", agent.prompt),
        };
        kit::elide(&quoted, room - tool_w, |t| kit::measure(t, TITLE, MANROPE))
    };
    let line = agent_line(agent, words.lang);
    let line_shown = kit::elide(&line, room, |t| kit::measure(t, AGENT_LINE, MARTIAN));
    let panda = iced::widget::svg(crate::pandas::still(crate::pandas::mood(
        crate::agents::Look::of(&agent.state),
    )))
    .width(AGENT_PANDA)
    .height(AGENT_PANDA);
    let state_ink = if agent.state == "working" {
        crate::theme::ACCENT_TEXT.get()
    } else {
        FAINT.get()
    };
    let said_as = format!("{}{prompt}, {line}, {state}", agent.tool);
    let text = column![
        row![
            said(agent.tool.clone(), TITLE, MANROPE_BOLD, TEXT.get()),
            said(prompt, TITLE, MANROPE, TEXT.get()),
        ],
        said(line_shown, AGENT_LINE, MARTIAN, FAINT.get()),
    ]
    .spacing(1.0);
    let row = row![
        panda,
        gap(10.0),
        text,
        iced::widget::space::horizontal(),
        said(state.to_owned(), PLACE, MANROPE, state_ink),
    ]
    .align_y(Vertical::Center);
    ui::line(
        container(row)
            .padding(Padding {
                left: ROW_PAD,
                right: ROW_PAD,
                ..Padding::ZERO
            })
            .width(INNER)
            .height(AGENT_ROW)
            .align_y(Vertical::Center),
        said_as,
    )
    .into()
}

/// The project's tasks: "TÂCHES · 6", four rows (all with `more`), then
/// "2 de plus" or "Moins".
fn tasks_list<'a>(tasks: &[Task], more: bool, words: Words) -> El<'a> {
    let heading = hocus_words::shell::project::tasks_heading(words.lang, tasks.len());
    let mut list = column![ui::line(
        container(spaced_by(
            &heading,
            HEADING,
            MANROPE_BOLD,
            FAINT.get(),
            0.08
        ))
        .padding(Padding {
            left: ROW_PAD,
            bottom: HEADING_BOTTOM,
            ..Padding::ZERO
        })
        .height(HEADING * LINE + HEADING_BOTTOM),
        heading.clone(),
    )];
    let mut rows = column![].spacing(ROW_GAP);
    for task in tasks.iter().take(tasks_shown(tasks.len(), more)) {
        rows = rows.push(task_row(task, words));
    }
    list = list.push(rows);
    if let Some(word) = tasks_button(tasks.len(), more, words) {
        let face = container(said(
            word.clone(),
            MORE_TEXT,
            MANROPE_SEMIBOLD,
            crate::theme::ACCENT_TEXT.get(),
        ))
        .center_y(Length::Fill)
        .padding(Padding {
            left: ROW_PAD,
            right: ROW_PAD,
            ..Padding::ZERO
        });
        let pressed = iced::widget::button(face)
            .padding(0)
            .height(TASK_ROW)
            .style(|_, _| crate::ui::style::clear())
            .on_press(Msg::TasksMore);
        list = list.push(Space::new().height(ROW_GAP)).push(
            ui::control(pressed, "project:TasksMore", Role::Button, word).activate(Msg::TasksMore),
        );
    }
    list.into()
}

/// A task's row: its title on one line, a button to the tasks' popover;
/// its agent's panda (a button to its window) and its mood, if one works
/// on it.
fn task_row<'a>(task: &Task, words: Words) -> El<'a> {
    let on = crate::tasks::agents::on_it(&task.key);
    let id = task_id(&task.key);
    let agent = on.as_ref().map(|on| {
        let said_as = on.said(words.lang);
        let width = kit::measure(&said_as, PLACE, MANROPE_BOLD);
        (said_as, width)
    });
    let agent_w = agent
        .as_ref()
        .map_or(0.0, |(_, w)| 12.0 + TASK_PANDA + 6.0 + w);
    let room = INNER - 2.0 * ROW_PAD - agent_w;
    let title = kit::elide(&task.title, room, |t| kit::measure(t, TITLE, MANROPE));
    let face = container(said(title, TITLE, MANROPE, TEXT.get()))
        .center_y(Length::Fill)
        .padding(Padding {
            left: ROW_PAD,
            right: ROW_PAD,
            ..Padding::ZERO
        });
    let opens = Msg::Task(task.key.clone());
    let pressed = iced::widget::button(face)
        .padding(0)
        .height(TASK_ROW)
        .style(|_, status| {
            if crate::ui::style::lit(status) {
                crate::ui::style::hovered(BUTTON_FILL.get(), 6.0)
            } else {
                crate::ui::style::clear()
            }
        })
        .on_press(opens.clone());
    let title = ui::control(
        pressed,
        format!("project:Task({id})"),
        Role::Button,
        hocus_words::shell::project::task_open(words.lang, &task.title),
    )
    .activate(opens);
    let mut line = row![title, iced::widget::space::horizontal()].align_y(Vertical::Center);
    if let (Some(on), Some((said_as, _))) = (on, agent) {
        let task_words = crate::tasks::Words::new(words.lang);
        let goes = Msg::TaskAgent(task.key.clone());
        let panda = iced::widget::svg(crate::pandas::still(crate::pandas::mood(on.look)))
            .width(TASK_PANDA)
            .height(TASK_PANDA);
        let pressed = iced::widget::button(panda)
            .padding(0)
            .style(|_, status| {
                if crate::ui::style::lit(status) {
                    crate::ui::style::hovered(BUTTON_FILL.get(), TASK_PANDA / 2.0)
                } else {
                    crate::ui::style::clear()
                }
            })
            .on_press(goes.clone());
        let described = task_words.agent_on_it(&on);
        let panda = ui::control(
            pressed,
            format!("project:TaskAgent({id})"),
            Role::Button,
            task_words.go_to_agent(&on),
        )
        .node(|n| n.describe(described))
        .activate(goes);
        line = line.push(panda).push(gap(6.0)).push(said(
            said_as,
            PLACE,
            MANROPE_BOLD,
            crate::agents::draw::mood_ink(on.look),
        ));
    }
    container(line)
        .padding(Padding {
            right: ROW_PAD,
            ..Padding::ZERO
        })
        .width(INNER)
        .height(TASK_ROW)
        .align_y(Vertical::Center)
        .into()
}

/// A browser window's tabs: its heading, a row each (its square, title
/// and host), then "3 de plus" when it has more.
fn tabs_list<'a>(tabs: Tabs) -> El<'a> {
    let heading = tabs.heading;
    let mut list = column![ui::line(
        container(spaced_by(
            &heading,
            HEADING,
            MANROPE_BOLD,
            FAINT.get(),
            0.08
        ))
        .padding(Padding {
            left: ROW_PAD,
            bottom: HEADING_BOTTOM,
            ..Padding::ZERO
        })
        .height(HEADING * LINE + HEADING_BOTTOM),
        heading.clone(),
    )];
    let mut rows = column![].spacing(ROW_GAP);
    for tab in &tabs.shown {
        rows = rows.push(tab_row(tab));
    }
    list = list.push(rows);
    if let Some(word) = tabs.more {
        let face = container(said(
            word.clone(),
            MORE_TEXT,
            MANROPE_SEMIBOLD,
            crate::theme::ACCENT_TEXT.get(),
        ))
        .center_y(Length::Fill)
        .padding(Padding {
            left: ROW_PAD,
            right: ROW_PAD,
            ..Padding::ZERO
        });
        let pressed = iced::widget::button(face)
            .padding(0)
            .height(TAB_ROW)
            .style(|_, _| crate::ui::style::clear())
            .on_press(Msg::More);
        list = list
            .push(Space::new().height(ROW_GAP))
            .push(ui::control(pressed, "project:More", Role::Button, word).activate(Msg::More));
    }
    list.into()
}

/// A tab's row: a little square of its host's colour, its title, its host.
fn tab_row<'a>(tab: &hocus_link::CardTab) -> El<'a> {
    let host_w = kit::measure(&tab.host, PLACE, MANROPE);
    let room = INNER - 2.0 * ROW_PAD - TAB_ICON - 10.0 - host_w - 12.0;
    let title = kit::elide(&tab.title, room, |t| kit::measure(t, TITLE, MANROPE));
    let colour = TAB_COLOURS
        .get(
            tab.host.bytes().fold(0usize, |h, b| {
                h.wrapping_mul(31).wrapping_add(usize::from(b))
            }) % TAB_COLOURS.len(),
        )
        .copied()
        .unwrap_or(0xEEF1F6);
    let square = drawn(TAB_ICON, TAB_ICON, move |f, s| {
        f.fill(
            &Path::rounded_rectangle(Point::ORIGIN, s, 3.0.into()),
            rgb(colour),
        );
    });
    let line = row![
        square,
        gap(10.0),
        said(title, TITLE, MANROPE, TEXT.get()),
        iced::widget::space::horizontal(),
        said(tab.host.clone(), PLACE, MANROPE, FAINT.get()),
    ]
    .align_y(Vertical::Center);
    ui::line(
        container(line)
            .padding(Padding {
                left: ROW_PAD,
                right: ROW_PAD,
                ..Padding::ZERO
            })
            .width(INNER)
            .height(TAB_ROW)
            .align_y(Vertical::Center),
        format!("{}, {}", tab.title, tab.host),
    )
    .into()
}

/// A 1 px divider across.
fn rule<'a>() -> El<'a> {
    container(Space::new().width(INNER).height(DIVIDER))
        .style(|_| container::Style {
            background: Some(RULE.get().into()),
            ..container::Style::default()
        })
        .into()
}

/// A terminal's row: its icon, its folder, its application.
fn terminal_row<'a>(folder: &str, app: &str) -> El<'a> {
    let room = INNER - 2.0 * ROW_PAD - ICON - 10.0 - kit::measure(app, PLACE, MANROPE) - 12.0;
    let shown = kit::elide_start(folder, room, |t| kit::measure(t, TERMINAL_FOLDER, MARTIAN));
    let line = row![
        drawn(ICON, ICON, |f, s| terminal_icon(f, s, rgb(0xA9B2C2))),
        gap(10.0),
        said(shown, TERMINAL_FOLDER, MARTIAN, TEXT.get()),
        iced::widget::space::horizontal(),
        said(app.to_owned(), PLACE, MANROPE, FAINT.get()),
    ]
    .align_y(Vertical::Center);
    ui::line(
        container(line)
            .padding(Padding {
                left: ROW_PAD,
                right: ROW_PAD,
                ..Padding::ZERO
            })
            .width(INNER)
            .height(ROW)
            .align_y(Vertical::Center),
        format!("{folder}, {app}"),
    )
    .into()
}

/// "Fermer le projet…" (open) or "Rouvrir" (closed, the accent), on the
/// right.
fn button_row<'a>(open: bool, words: Words) -> El<'a> {
    let word = if open {
        hocus_words::shell::project::CLOSE_PROJECT.get(words.lang)
    } else {
        hocus_words::shell::project::REOPEN.get(words.lang)
    };
    let (font, ink) = if open {
        (MANROPE_SEMIBOLD, TEXT.get())
    } else {
        (MANROPE_BOLD, ON_ACCENT.get())
    };
    let face = container(said(word.to_owned(), BUTTON_TEXT, font, ink))
        .center_y(Length::Fill)
        .padding(Padding {
            left: BUTTON_PAD,
            right: BUTTON_PAD,
            ..Padding::ZERO
        });
    let pressed = iced::widget::button(face)
        .padding(0)
        .height(BUTTON)
        .style(move |_, status| {
            let lit = crate::ui::style::lit(status);
            if open {
                iced::widget::button::Style {
                    background: Some(if lit { BUTTON_HOVER } else { BUTTON_FILL }.get().into()),
                    border: iced::Border {
                        color: BUTTON_RIM.get(),
                        width: 1.0,
                        radius: BUTTON_RADIUS.into(),
                    },
                    ..crate::ui::style::clear()
                }
            } else {
                crate::ui::style::filled(
                    crate::theme::ACCENT
                        .get()
                        .scale_alpha(if lit { 0.9 } else { 1.0 }),
                    BUTTON_RADIUS,
                    ON_ACCENT.get(),
                )
            }
        })
        .on_press(Msg::Act);
    let declared = ui::control(pressed, "project:Act", Role::Button, word).activate(Msg::Act);
    row![iced::widget::space::horizontal(), declared]
        .width(INNER)
        .height(BUTTON)
        .into()
}

/// A terminal (the mockup's 24 px drawing), `size` large.
fn terminal_icon(f: &mut Frame, size: Size, ink: Color) {
    let k = size.width / 24.0;
    let p = |x: f32, y: f32| Point::new(x * k, y * k);
    let stroke = Stroke {
        line_cap: canvas::LineCap::Round,
        line_join: canvas::LineJoin::Round,
        ..Stroke::default().with_color(ink).with_width(1.8 * k)
    };
    f.stroke(
        &Path::rounded_rectangle(p(3.0, 4.0), Size::new(18.0 * k, 16.0 * k), (3.0 * k).into()),
        stroke,
    );
    f.stroke(
        &Path::new(|b| {
            b.move_to(p(7.0, 9.0));
            b.line_to(p(10.0, 12.0));
            b.line_to(p(7.0, 15.0));
            b.move_to(p(12.0, 15.0));
            b.line_to(p(17.0, 15.0));
        }),
        stroke,
    );
}

/// A window's row: its icon, its title, where it is.
fn window_row<'a>(row: &Row, words: Words, width: f32) -> El<'a> {
    let place = words.place(row.place).to_owned();
    let place_w = kit::measure(&place, PLACE, MANROPE);
    let room = width - 2.0 * ROW_PAD - ICON - 10.0 - place_w - 8.0;
    let title = kit::elide(&row.title, room, |t| kit::measure(t, TITLE, MANROPE));
    let found = crate::desktops::icons::of(&row.app);
    let letter = row
        .app
        .rsplit('.')
        .next()
        .filter(|n| !n.is_empty())
        .unwrap_or(&row.app)
        .to_owned();
    let icon = drawn(ICON, ICON, move |f, s| {
        kit::app_tile(
            f,
            Rectangle::new(Point::ORIGIN, s),
            (found.as_ref(), &letter),
            (4.0, 9.0),
            1.0,
        );
    });
    let said_as = format!("{}, {place}", row.title);
    let line = row![
        icon,
        gap(10.0),
        said(title, TITLE, MANROPE, TEXT.get()),
        iced::widget::space::horizontal(),
        said(place, PLACE, MANROPE, FAINT.get()),
    ]
    .align_y(Vertical::Center);
    let _ = row.id;
    ui::control(
        container(line)
            .padding(Padding {
                left: ROW_PAD,
                right: ROW_PAD,
                ..Padding::ZERO
            })
            .width(width)
            .height(ROW)
            .align_y(Vertical::Center),
        format!("project:Window({})", row.id),
        Role::ListItem,
        said_as,
    )
    .into()
}

/// The desktop's sketch, as the bar's tiles draw it, larger: its ground,
/// each window at its place, back to front, in its rim (the focused one's
/// in the accent), its icon in its middle.
fn sketch_of(f: &mut Frame, rect: Rectangle, windows: &[hocus_link::CardWindow]) {
    let ground =
        canvas::gradient::Linear::new(rect.position(), Point::new(rect.width, rect.height))
            .add_stop(0.0, SKETCH_TOP.get())
            .add_stop(1.0, SKETCH_BOTTOM.get());
    let path = Path::rounded_rectangle(rect.position(), rect.size(), 6.0.into());
    f.fill(&path, canvas::Fill::from(ground));
    for window in windows.iter().rev() {
        let at = crate::desktops::draw::sketch(rect, window.rect);
        let shape = Path::rounded_rectangle(at.position(), at.size(), 2.0.into());
        f.fill(&shape, WINDOW.get());
        f.stroke(
            &shape,
            Stroke::default()
                .with_color(
                    if window.focused {
                        WINDOW_FOCUSED_RIM
                    } else {
                        WINDOW_RIM
                    }
                    .get(),
                )
                .with_width(1.0),
        );
        if let Some(place) = crate::desktops::draw::icon_in(at) {
            let found = crate::desktops::icons::of(&window.app);
            let letter = window
                .app
                .rsplit('.')
                .next()
                .unwrap_or(&window.app)
                .to_owned();
            let big = Rectangle::new(
                Point::new(place.center_x() - 8.0, place.center_y() - 8.0),
                Size::new(16.0, 16.0),
            );
            kit::app_tile(f, big, (found.as_ref(), &letter), (4.0, 9.0), 1.0);
        }
    }
    f.stroke(
        &Path::rounded_rectangle(
            Point::new(0.5, 0.5),
            Size::new(rect.width - 1.0, rect.height - 1.0),
            5.5.into(),
        ),
        Stroke::default()
            .with_color(SKETCH_RIM.get())
            .with_width(1.0),
    );
}

/// The padlock (the mockup's 24 px drawing), `size` large.
fn lock(f: &mut Frame, size: Size, ink: Color) {
    let k = size.width / 24.0;
    let p = |x: f32, y: f32| Point::new(x * k, y * k);
    let stroke = Stroke {
        line_cap: canvas::LineCap::Round,
        ..Stroke::default().with_color(ink).with_width(1.8 * k)
    };
    f.stroke(
        &Path::rounded_rectangle(p(5.0, 11.0), Size::new(14.0 * k, 9.0 * k), (2.0 * k).into()),
        stroke,
    );
    f.stroke(
        &Path::new(|b| {
            b.move_to(p(8.0, 11.0));
            b.line_to(p(8.0, 8.0));
            b.arc(canvas::path::Arc {
                center: p(12.0, 8.0),
                radius: 4.0 * k,
                start_angle: iced::Radians(std::f32::consts::PI),
                end_angle: iced::Radians(2.0 * std::f32::consts::PI),
            });
            b.line_to(p(16.0, 11.0));
        }),
        stroke,
    );
}

/// The form's and the card's background: their tint (opaque without
/// glass) and their rim.
#[derive(Debug, Clone, Copy)]
pub struct Tint {
    pub radius: f32,
    pub top: Ink,
    pub bottom: Ink,
    pub rim: Ink,
}

impl<M> canvas::Program<M> for Tint {
    type State = ();

    fn draw(
        &self,
        _state: &(),
        renderer: &Renderer,
        _theme: &Theme,
        bounds: Rectangle,
        _cursor: mouse::Cursor,
    ) -> Vec<canvas::Geometry> {
        let size = bounds.size();
        let mut f = Frame::new(renderer, size);
        let tint = canvas::gradient::Linear::new(Point::ORIGIN, Point::new(0.0, size.height))
            .add_stop(0.0, self.top.get())
            .add_stop(1.0, self.bottom.get());
        f.fill(
            &Path::rounded_rectangle(Point::ORIGIN, size, self.radius.into()),
            canvas::Fill::from(tint),
        );
        f.stroke(
            &Path::rounded_rectangle(
                Point::new(BORDER / 2.0, BORDER / 2.0),
                Size::new(size.width - BORDER, size.height - BORDER),
                (self.radius - BORDER / 2.0).into(),
            ),
            Stroke::default()
                .with_color(self.rim.get())
                .with_width(BORDER),
        );
        crate::theme::highlight(&mut f, size.width, self.radius);
        vec![f.into_geometry()]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_card_grows_with_its_windows_past_the_sketch() {
        let words = Words::new(crate::clock::time::Lang::French);
        let card = |n: usize, terminal: bool| hocus_link::ProjectCard {
            output: "eDP-1".into(),
            at: None,
            screen: (1440, 900),
            name: "hocus-panda".into(),
            folder: "/home/alex/github/hocus-panda".into(),
            state: hocus_link::ProjectState::Open {
                desktop: 0,
                since: 0,
            },
            windows: (0..n as u64)
                .map(|i| hocus_link::CardWindow {
                    id: i,
                    app: "foot".into(),
                    entry: "foot".into(),
                    title: String::new(),
                    place: hocus_link::WindowPlace::Floating,
                    rect: [0, 0, 100, 100],
                    focused: false,
                    terminal: terminal.then(|| "/home/alex".to_owned()),
                    tabs: None,
                    agent: None,
                    screen: None,
                })
                .collect(),
        };
        // Up to two windows the sketch is the tallest.
        assert_eq!(
            size(&card(0, false), 0, words),
            size(&card(2, false), 0, words)
        );
        assert!(size(&card(5, false), 0, words).1 > size(&card(3, false), 0, words).1);
        assert_eq!(
            size(&card(20, false), 0, words),
            size(&card(MOST, false), 0, words)
        );
        assert_eq!(size(&card(1, false), 0, words).0, 600);
        // Its terminals add their section.
        assert!(size(&card(1, true), 0, words).1 > size(&card(1, false), 0, words).1);
    }

    /// #947: on two screens, the card's own screen's windows first under
    /// its name, then the other's; a closed window whose screen is not
    /// there with the card's screen's; the names add their room.
    #[test]
    fn on_several_screens_its_windows_are_grouped_by_screen_its_own_first() {
        let screen = |output: &str, built_in, inches, number| hocus_link::DeskScreen {
            output: output.into(),
            width: 1920,
            height: 1080,
            built_in,
            inches,
            number,
        };
        let laptop = screen("eDP-1", true, 14, 1);
        let wide = screen("DP-1", false, 34, 2);
        let window = |id: u64, on: Option<&hocus_link::DeskScreen>| hocus_link::CardWindow {
            id,
            app: "foot".into(),
            entry: "foot".into(),
            title: format!("w{id}"),
            place: hocus_link::WindowPlace::Floating,
            rect: [0, 0, 100, 100],
            focused: false,
            terminal: None,
            tabs: None,
            agent: None,
            screen: on.cloned(),
        };
        let mut card = hocus_link::ProjectCard {
            output: "eDP-1".into(),
            at: None,
            screen: (1920, 1080),
            name: "hocus-site".into(),
            folder: "/home/alex/github/hocus-site".into(),
            state: hocus_link::ProjectState::Closed { at: 0 },
            windows: vec![
                window(1, Some(&wide)),
                window(2, Some(&laptop)),
                window(3, None),
                window(4, Some(&wide)),
            ],
        };
        let (listed, labels) = rows(&card);
        let ids: Vec<u64> = listed.iter().map(|r| r.id).collect();
        assert_eq!(ids, [2, 3, 1, 4]);
        assert_eq!(labels, [(0, laptop.clone()), (2, wide.clone())]);
        let words = crate::levels::model::Words::new(crate::clock::time::Lang::French);
        assert_eq!(words.screen_label(&laptop), "ÉCRAN DU PORTABLE");
        assert_eq!(words.screen_label(&wide), "ÉCRAN EXTERNE 34 POUCES");
        let grouped = size(&card, 0, Words::new(crate::clock::time::Lang::French)).1;
        // On one screen: no names, as before.
        for w in &mut card.windows {
            w.screen = None;
        }
        let (_, none) = rows(&card);
        assert!(none.is_empty());
        let plain = size(&card, 0, Words::new(crate::clock::time::Lang::French)).1;
        assert_eq!(
            grouped - plain,
            (2.0 * crate::ui::parts::SCREEN_LABEL).ceil() as u32
        );
    }
    /// #1016: the card lists its project's tasks not ticked, in the
    /// lines' order, its label's case aside; none, no section; four, then
    /// "2 de plus", all with "Moins".
    #[test]
    fn its_tasks_are_its_projects_open_ones_four_then_more() {
        use crate::tasks::{Key, Line, Lines, Look};
        let line = |id: &str, look: Look, label: &str| Line {
            key: Key::Task(hocus_day::model::TaskId::new(id)),
            title: id.to_owned(),
            look,
            going: None,
            due: None,
            labels: vec![label.to_owned()],
        };
        let lines = Lines {
            shows: true,
            lines: vec![
                line("g", Look::Open, "hocus-site"),
                line("a", Look::Open, "Hocus-Site"),
                line("b", Look::Open, "other"),
                line("c", Look::Ticked, "hocus-site"),
                line("d", Look::Deleted, "hocus-site"),
                line("e", Look::Unsaved { ticked: false }, "hocus-site"),
                line("f", Look::Open, "hocus-site"),
                line("h", Look::Open, "hocus-site"),
            ],
        };
        let titles: Vec<String> = tasks_of(&lines, "hocus-site")
            .into_iter()
            .map(|t| t.title)
            .collect();
        assert_eq!(titles, ["g", "a", "e", "f", "h"]);
        assert!(tasks_of(&lines, "nothing").is_empty());
        let words = Words::new(crate::clock::time::Lang::French);
        assert_eq!(tasks_shown(5, false), 4);
        assert_eq!(tasks_shown(5, true), 5);
        assert_eq!(tasks_button(5, false, words).as_deref(), Some("1 de plus"));
        assert_eq!(tasks_button(5, true, words).as_deref(), Some("Moins"));
        assert_eq!(tasks_button(4, false, words), None);
        assert_eq!(
            hocus_words::shell::project::tasks_heading(words.lang, 5),
            "TÂCHES · 5"
        );
        assert_eq!(tasks_height(0, false), 0.0);
        assert_eq!(tasks_height(4, false), tasks_height(4, true));
        assert_eq!(
            tasks_height(5, true) - tasks_height(5, false),
            TASK_ROW + ROW_GAP
        );
    }
}
