//! The bar's to-do list (Day.4, issue #428, variant C; bar.md §4 group 5,
//! §5): the open tasks of the day's tasks' account ([`crate::day`]), up to
//! 3 in the full form's group ([`draw`]), all of them in the tasks'
//! popover ([`crate::popover::tasks`]), which the mini form's item and the
//! group's "+ N autres" open.
//!
//! What the views show is the account's tasks in its column's order, as
//! the last snapshot says, with what the user did here over it: a task
//! ticked stays 1.5 s, ticked (a second click in that time unticks it),
//! then its line goes; a change the source refused shows "Pas enregistré"
//! in place of the title for 3 s, the box as the source has it; a task
//! added shows at the top, its box inert, until the source made its card.
//! The source is told at once, off the loop (`day::change`); its answer
//! comes back in a later snapshot, which wakes the views
//! ([`crate::day::on_change`]): nothing here is polled.
//!
//! The field to add a task opens as the first line of the group or the
//! popover, one at a time: one line of text, wrapped as it is typed, the
//! field growing to [`FIELD_ROWS`] rows, then scrolling; `Enter` adds (no
//! line break goes in), `Esc` closes, a click elsewhere closes it when
//! empty and lets the keyboard go when not.

pub mod agents;
pub mod draw;

use hocus_words::shell::tasks as txt;
use std::{
    collections::{HashMap, HashSet},
    sync::{
        Mutex, PoisonError,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};

use hocus_day::{
    Change, ChangeId, Day, Kind, Snapshot,
    due::Said,
    model::{Caps, Edit, Task, TaskId, move_task},
};
use hocus_link::{POPOVER_NAMESPACE, TASKS_NAMESPACE};

use crate::{
    clock::time::Lang,
    field::{self, Entry, Place, Took, view::Look as FieldLook},
    popover::{self, Effect, Item, Pressed},
};

/// The group's lines in the full form; the popover's, past which it
/// scrolls.
pub const GROUP_LINES: usize = 3;
pub const POPOVER_LINES: usize = 6;
/// A task ticked stays this long, and a second click in that time unticks
/// it.
pub const STAYS: Duration = Duration::from_millis(1500);
/// Then its line fades and closes (with motion only).
pub const CLOSE: Duration = Duration::from_millis(300);
/// "Pas enregistré" shows this long in place of the title.
pub const UNSAVED: Duration = Duration::from_secs(3);
/// Moves by the keys closer than this are one move, written once the keys
/// rest (#1003, spec §2.4: five `Alt+↓` are one card move).
pub const PAUSE: Duration = Duration::from_millis(600);
/// A task deleted shows "Supprimée · Annuler" this long, then goes and is
/// sent (spec §3.4: Planka 1's `DELETE` is final, hence the hold).
pub const HOLD: Duration = Duration::from_secs(5);
/// The longest title the field takes, in characters.
const LONGEST: usize = 200;
/// The field's rows in view at most as its text wraps; past them it
/// scrolls.
pub const FIELD_ROWS: usize = 5;

// --- What the views show ---------------------------------------------------------------

/// A line's key: a task of the source, or a task added not made yet.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Key {
    Task(TaskId),
    Adding(ChangeId),
}

/// How a line shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Look {
    Open,
    /// Ticked here, for its 1.5 s (and its close).
    Ticked,
    /// Its change refused: "Pas enregistré", the box as the source has it.
    Unsaved {
        ticked: bool,
    },
    /// Added here, its card not made yet: its box does nothing.
    Adding,
    /// Its move refused (#1003): back in its place, its title kept,
    /// "Pas enregistré" over it.
    Unmoved,
    /// Deleted here (#1015, spec §3.4): "Supprimée · Annuler" in its
    /// place for [`HOLD`], only then sent.
    Deleted,
}

impl Look {
    /// Whether its box is ticked.
    pub fn ticked(self) -> bool {
        matches!(self, Self::Ticked | Self::Unsaved { ticked: true })
    }

    /// Whether it counts as open.
    pub fn open(self) -> bool {
        !self.ticked() && self != Self::Deleted
    }
}

/// A line of the list.
#[derive(Debug, Clone, PartialEq)]
pub struct Line {
    pub key: Key,
    pub title: String,
    pub look: Look,
    /// While it goes (with motion): its close's share of its way, 0 to 1.
    pub going: Option<f32>,
    /// Its due date, said against today (#1015, spec §3.3).
    pub due: Option<Said>,
    /// Its labels: the one named as a project is its project (spec §3.8).
    pub labels: Vec<String>,
}

impl Line {
    /// Whether it carries `project`'s label (case and accents ignored).
    pub fn has_label(&self, project: &str) -> bool {
        let key = hocus_day::model::name_key(project);
        self.labels
            .iter()
            .any(|l| hocus_day::model::name_key(l) == key)
    }

    /// Its project among `projects`, as `projects` writes it.
    pub fn project_in<'a>(&self, projects: &'a [String]) -> Option<&'a str> {
        projects
            .iter()
            .find(|p| self.has_label(p))
            .map(String::as_str)
    }
}

/// What the views show now.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Lines {
    /// Whether the group and the mini item show: a board is set (Day.1),
    /// or the local list has a task.
    pub shows: bool,
    pub lines: Vec<Line>,
}

impl Lines {
    /// The open tasks: the mini item's and the popover's count.
    pub fn open(&self) -> usize {
        self.lines
            .iter()
            .filter(|l| l.going.is_none() && l.look.open())
            .count()
    }

    /// Whether a line moves.
    pub fn moving(&self) -> bool {
        self.lines.iter().any(|l| l.going.is_some())
    }
}

/// What the user did to a task, over what the source says.
#[derive(Debug, Clone)]
enum Mark {
    /// Ticked here at `at`, its line then at `index`: it stays 1.5 s.
    /// `sent`: its tick, once sent.
    Ticked {
        task: Task,
        index: usize,
        at: Instant,
        sent: Option<ChangeId>,
    },
    /// Its 1.5 s over, its line closing since then (with motion).
    Closing {
        task: Task,
        index: usize,
        since: Instant,
        sent: Option<ChangeId>,
    },
    /// Its line gone: hidden while the source still lists it, until a
    /// later day says it is open with nothing pending and the change that
    /// hid it (`sent`, a tick or a deletion) [`over`]: it came back.
    Gone {
        generation: u64,
        sent: Option<ChangeId>,
    },
    /// Unticked here: shown at `index` until the source lists it again,
    /// or its untick (`sent`, once sent) is [`over`].
    Back {
        task: Task,
        index: usize,
        sent: Option<ChangeId>,
    },
    /// Deleted here at `at`, its line then at `index`: "Supprimée ·
    /// Annuler" for [`HOLD`], then sent and gone.
    Deleted {
        task: Task,
        index: usize,
        at: Instant,
    },
    /// The source refused its change at `at`: "Pas enregistré" for 3 s;
    /// a move (`moved`) over its title, else in its place.
    Unsaved {
        task: Task,
        index: usize,
        at: Instant,
        ticked: bool,
        moved: bool,
    },
}

/// A move of the user's, shown over what the source says until the
/// source has it (#1003): right after `after` among the column's cards,
/// or at the top.
#[derive(Debug, Clone)]
struct Moved {
    task: TaskId,
    after: Option<TaskId>,
    sending: Sending,
    /// Where it was made: a refusal slides it back there.
    at: At,
}

/// A move made by the user's hand or keys, or put back: only these slide
/// lines under the eyes (spec §1); what changes otherwise lands at once.
#[derive(Debug, Clone, PartialEq)]
pub struct Slide {
    /// Counts the slides: a view slides each once.
    pub n: u64,
    pub task: TaskId,
    /// Where it was made: the others show it at once (spec §2.3).
    pub at: At,
    pub by: By,
}

/// What moved a task.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum By {
    Keys,
    Hand,
    /// Refused, it goes back.
    Back,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Sending {
    /// Moved by the keys, last at `since`: written once they rest
    /// [`PAUSE`].
    Waiting { since: Instant },
    /// Told to the source as that change.
    Sent(ChangeId),
}

/// Where the keys move a task (spec §2.4).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Way {
    /// `Alt+↑`: one place up.
    Up,
    /// `Alt+↓`: one place down.
    Down,
    /// `Alt+Home`: to the top, into the bar.
    First,
    /// `Alt+End`: to the bottom.
    Last,
}

impl Way {
    /// The move a key asks, if any: `Alt` with an arrow, `Home` or `End`,
    /// no other modifier.
    pub fn of(pressed: &Pressed) -> Option<Self> {
        use iced::keyboard::{Key as K, key::Named};
        let m = pressed.modifiers;
        if !m.alt() || m.control() || m.shift() || m.logo() {
            return None;
        }
        match &pressed.key {
            K::Named(Named::ArrowUp) => Some(Self::Up),
            K::Named(Named::ArrowDown) => Some(Self::Down),
            K::Named(Named::Home) => Some(Self::First),
            K::Named(Named::End) => Some(Self::Last),
            _ => None,
        }
    }
}

/// Where the field to add a task is open.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum At {
    /// The group of the bar on that screen.
    Group(String),
    Popover,
}

/// The field to add a task, as it is: where, what is typed in it, and
/// whether it holds the keyboard.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Field {
    pub at: At,
    pub text: String,
    /// It holds the keyboard (else it waits, its text kept, for a click).
    pub focused: bool,
    /// It renames this task in its line (#1015, spec §3.2), not adds one.
    pub renaming: Option<TaskId>,
    /// The words of a due date recognised at its end (spec §3.3), tinted.
    pub due: Option<String>,
}

/// The field open: the shell's text field (#771), one line of text
/// wrapped onto rows.
#[derive(Debug)]
struct Open {
    at: At,
    focused: bool,
    entry: Entry,
    renaming: Option<TaskId>,
    /// The words `Ctrl+Z` kept as words (spec §3.3), if any.
    kept: Option<Kept>,
}

/// A due date's words `Ctrl+Z` kept as words in the field: the title
/// before them and the words, so that typing on after them (" 14h")
/// makes words the field recognises again.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Kept {
    before: String,
    words: String,
}

impl Kept {
    fn of(text: &str, typed: &hocus_day::due::Typed) -> Option<Self> {
        Some(Self {
            before: text.get(..typed.words.start)?.trim().to_owned(),
            words: text.get(typed.words.clone())?.to_owned(),
        })
    }
}

/// The due date the field's `text` ends with (spec §3.3), unless `kept`
/// keeps those words as words.
fn due_in(text: &str, kept: Option<&Kept>, now: &jiff::Zoned) -> Option<hocus_day::due::Typed> {
    let typed = hocus_day::due::typed(text, now)?;
    let words = Kept::of(text, &typed)?;
    (kept != Some(&words)).then_some(typed)
}

impl Open {
    /// The due date its text ends with, unless kept as words; a rename
    /// sets none.
    fn due(&self, now: &jiff::Zoned) -> Option<hocus_day::due::Typed> {
        if self.renaming.is_some() {
            return None;
        }
        due_in(self.entry.text(), self.kept.as_ref(), now)
    }

    fn said(&self) -> Field {
        Field {
            at: self.at.clone(),
            text: self.entry.text().to_owned(),
            focused: self.focused,
            renaming: self.renaming.clone(),
            due: self
                .due(&crate::notifications::wall())
                .and_then(|t| self.entry.text().get(t.words).map(str::to_owned)),
        }
    }
}

#[derive(Debug, Default)]
struct Ui {
    marks: HashMap<TaskId, Mark>,
    /// The user's moves the source does not have yet, in their order.
    moves: Vec<Moved>,
    /// Adds refused, since then: "Pas enregistré" on their lines.
    adds_unsaved: HashMap<ChangeId, Instant>,
    /// The refusals already said.
    seen: HashSet<ChangeId>,
    field: Option<Open>,
    /// A paste awaited (its number), and how many were asked.
    paste: Option<u64>,
    pastes: u64,
    /// What was said last, for the log.
    said: Option<(Lines, Option<Field>)>,
    /// The last move to slide, if any.
    slide: Option<Slide>,
    slides: u64,
    /// While a line is dragged: the lines as it was taken, what the views
    /// show until the drop (a sync waits for it, spec §2.2).
    held: Option<Lines>,
    /// The task whose detail is open in the popover (spec §3.5): one at a
    /// time.
    detail: Option<Detail>,
    /// The bar the popover opened on last: its screen's desktop's project
    /// is the one it shows (spec §3.8).
    popover_on: Option<String>,
    /// "Tout" chosen in the popover over a project's desktop.
    everything: bool,
}

static UI: Mutex<Option<Ui>> = Mutex::new(None);
/// The day's changes seen, counted on the day's thread.
static GENERATION: AtomicU64 = AtomicU64::new(0);
/// Whether the change `id` is over (carried out, dropped or undone):
/// its worker took it and holds it pending no more. A snapshot from
/// before the worker took it does not list it either, so pending alone
/// cannot say (#1025, #1027).
fn over(tasks: &Snapshot, id: ChangeId) -> bool {
    tasks.taken >= Some(id) && !tasks.pending.iter().any(|p| p.id == id)
}

/// The tasks as last seen by the day's waker: a change of the day that
/// leaves them as they are wakes nothing.
static SEEN: Mutex<Option<Seen>> = Mutex::new(None);

type Seen = (
    Kind,
    Vec<Task>,
    Vec<hocus_day::Pending>,
    Vec<ChangeId>,
    Option<ChangeId>,
);

fn ui<T>(with: impl FnOnce(&mut Ui) -> T) -> T {
    let mut ui = UI.lock().unwrap_or_else(PoisonError::into_inner);
    with(ui.get_or_insert_with(Ui::default))
}

/// Whether the shell moves things (not with reduced motion, nor on the
/// CPU): the popovers' controller knows.
fn motion() -> bool {
    popover::with(|c| c.motion)
}

/// From now on, a change of the day's tasks wakes the group's surfaces and
/// the tasks' popover, if open.
pub fn start() {
    crate::day::on_change(|| {
        GENERATION.fetch_add(1, Ordering::Relaxed);
        let day = crate::day::snapshot();
        let now: Option<Seen> = day.tasks().map(|s| {
            (
                s.account.kind,
                s.tasks.clone(),
                s.pending.clone(),
                s.dropped.iter().map(|p| p.id).collect(),
                s.taken,
            )
        });
        let changed = {
            let mut seen = SEEN.lock().unwrap_or_else(PoisonError::into_inner);
            let changed = *seen != now;
            *seen = now;
            changed
        };
        if changed {
            // Settled before the views wake: what the day says now (a move
            // refused) may set a deadline, which the effects' loop reads
            // as it takes the wake.
            let motion = motion();
            ui(|ui| settle(ui, &day, Instant::now(), motion));
            wake();
        }
        true
    });
}

/// The last move made by the user's hand or keys, or put back.
pub fn slide() -> Option<Slide> {
    ui(|ui| ui.slide.clone())
}

fn slid(ui: &mut Ui, task: &TaskId, at: &At, by: By) {
    ui.slides += 1;
    ui.slide = Some(Slide {
        n: ui.slides,
        task: task.clone(),
        at: at.clone(),
        by,
    });
}

/// A line is taken by the hand (`true`) or let go: while it is, the views
/// show the lines as they were, what the day says meanwhile waiting.
pub fn hold(on: bool) {
    let day = crate::day::snapshot();
    let now = Instant::now();
    let changed = ui(|ui| {
        let was = ui.held.is_some();
        ui.held = on.then(|| lines_of(ui, &day, now));
        was && !on
    });
    tracing::debug!(on, "the tasks are held by a drag");
    if changed {
        wake();
        // An agent's change waited for the drop (spec §6.3).
        agents::let_go_if_free();
    }
}

/// Whether the user holds the list: a drag, a title being renamed, or a
/// task's menu open (spec §6.3). Another hand's change waits: the user
/// wins.
pub fn held() -> bool {
    ui(|ui| ui.held.is_some() || ui.field.as_ref().is_some_and(|f| f.renaming.is_some()))
        || popover::tasks::menu_open()
}

/// The group comes or goes (`[panel] tasks`, 6.4): its surfaces lay out
/// again.
pub fn shown_changed() {
    wake();
}

/// The group's surfaces and the tasks' popover draw again.
fn wake() {
    popover::send(vec![Effect::Wake(TASKS_NAMESPACE)]);
    popover::changed(Item::Tasks);
    popover::changed(Item::TasksMore);
}

/// The lines now, from the day's snapshot and what the user did.
pub fn lines() -> Lines {
    let day = crate::day::snapshot();
    let now = Instant::now();
    let motion = motion();
    let (lines, sooner) = ui(|ui| {
        if let Some(held) = &ui.held {
            return (held.clone(), false);
        }
        let before = deadline_of(ui);
        settle(ui, &day, now, motion);
        let after = deadline_of(ui);
        let lines = lines_of(ui, &day, now);
        say(ui, &lines);
        (lines, after.is_some_and(|a| before.is_none_or(|b| a < b)))
    });
    if sooner {
        // Settled in a draw, not by the day's waker nor the effects'
        // loop: the loop sleeps on the deadline it last read (none, it
        // may be), and must read this sooner one or a "not saved" never
        // ends (#1030).
        popover::send(Vec::new());
    }
    lines
}

/// The lines as last settled, without settling them: for what the
/// popovers' controller asks while it holds itself (a popover's height).
pub fn peek() -> Lines {
    let day = crate::day::snapshot();
    let now = Instant::now();
    ui(|ui| ui.held.clone().unwrap_or_else(|| lines_of(ui, &day, now)))
}

/// The lines the view at `at` shows: on a project's desktop, that
/// project's only (spec §3.8).
pub fn lines_at(at: &At) -> Lines {
    let project = project_at(at);
    only(lines(), project.as_deref())
}

/// As [`lines_at`], without settling them (see [`peek`]).
pub fn peek_at(at: &At) -> Lines {
    let project = project_at(at);
    only(peek(), project.as_deref())
}

/// `lines`, `project`'s only when one is given.
fn only(mut lines: Lines, project: Option<&str>) -> Lines {
    if let Some(project) = project {
        lines.lines.retain(|l| l.has_label(project));
    }
    lines
}

/// The project desktop bar `bar`'s screen shows, if it shows one.
pub fn desktop_project(bar: &str) -> Option<String> {
    crate::desktops::project(bar, crate::desktops::current(bar)).map(|p| p.name)
}

/// The project whose tasks the view at `at` shows, if one: the group's
/// screen's desktop's; the popover's, unless "Tout" is chosen.
pub fn project_at(at: &At) -> Option<String> {
    match at {
        At::Group(bar) => desktop_project(bar),
        At::Popover => {
            let (bar, everything) = ui(|ui| (ui.popover_on.clone(), ui.everything));
            if everything {
                None
            } else {
                bar.as_deref().and_then(desktop_project)
            }
        }
    }
}

/// The project of the screen the popover is open on, "Ici" or "Tout"
/// alike: what its header names, and what a task added there gets.
pub fn popover_project() -> Option<String> {
    let bar = ui(|ui| ui.popover_on.clone());
    bar.as_deref().and_then(desktop_project)
}

/// The project a task added in the field at `at` gets (spec §3.8).
fn added_to(at: &At) -> Option<String> {
    match at {
        At::Group(bar) => desktop_project(bar),
        At::Popover => popover_project(),
    }
}

/// The tasks' popover opens on bar `bar`: its screen's project's tasks
/// shown, "Ici".
pub fn popover_opens(bar: &str) {
    ui(|ui| {
        ui.popover_on = Some(bar.to_owned());
        ui.everything = false;
    });
}

/// "Ici · Tout" in the popover: everything, or the project's only.
pub fn show_everything(everything: bool) {
    let project = popover_project();
    tracing::debug!(everything, ?project, "the tasks' popover shows its tasks");
    ui(|ui| ui.everything = everything);
    wake();
}

/// Whether the popover shows everything, "Tout" chosen.
pub fn everything() -> bool {
    ui(|ui| ui.everything)
}

/// The projects a task can be given (spec §3.8): the open ones first,
/// then the others, each once.
pub fn projects() -> Vec<String> {
    let rows = crate::project::rows();
    let mut open: Vec<String> = Vec::new();
    let mut closed: Vec<String> = Vec::new();
    for row in rows {
        let list = match row.state {
            hocus_link::ProjectState::Open { .. } => &mut open,
            hocus_link::ProjectState::Closed { .. } => &mut closed,
        };
        let key = hocus_day::model::name_key(&row.name);
        if !list.iter().any(|n| hocus_day::model::name_key(n) == key) {
            list.push(row.name);
        }
    }
    closed.retain(|c| {
        let key = hocus_day::model::name_key(c);
        !open.iter().any(|o| hocus_day::model::name_key(o) == key)
    });
    open.extend(closed);
    open
}

/// "Projet ▸" on line `key`: its project set (`None`: none), the one it
/// had taken off.
pub fn set_project(key: &Key, project: Option<String>) {
    let Key::Task(id) = key else {
        return;
    };
    let projects = projects();
    let was = task(id).and_then(|t| {
        t.labels.iter().find_map(|l| {
            let key = hocus_day::model::name_key(l);
            projects
                .iter()
                .find(|p| hocus_day::model::name_key(p) == key)
                .map(|_| l.clone())
        })
    });
    let same = match (&project, &was) {
        (Some(p), Some(w)) => hocus_day::model::name_key(p) == hocus_day::model::name_key(w),
        (None, None) => true,
        _ => false,
    };
    if same {
        tracing::debug!(task = id.0, "a task's project left as it was");
        return;
    }
    // Logged once the change is told the day: its line comes first (#1034).
    crate::day::change(Change::Project {
        task: id.clone(),
        project: project.clone(),
        was: was.clone(),
    });
    tracing::info!(task = id.0, ?project, ?was, "a task's project set");
    wake();
}

/// "Donner à ▸" (#1016, spec #1003 §4.1): task `key` given to agent
/// `agent`; the compositor types its prompt into the agent's window,
/// without `Enter`, and links the task to it.
pub fn give(key: &Key, agent: u64) {
    let Key::Task(id) = key else {
        return;
    };
    let Some(task) = task(id) else {
        return;
    };
    let prompt = prompt(&task, card_address(key).as_deref());
    tracing::info!(task = id.0, agent, "a task given to an agent");
    crate::popover::tell(hocus_link::ToCompositor::GiveTask {
        agent,
        task: id.0.clone(),
        prompt,
    });
}

/// The project "Lancer un agent" opens for task `key`: its own, only
/// (spec #1003 §10 13).
pub fn launch_project(key: &Key) -> Option<String> {
    let Key::Task(id) = key else {
        return None;
    };
    let projects = projects();
    task(id)?.project_in(&projects).map(str::to_owned)
}

/// "Lancer un agent" (#1016, spec #1003 §4.1) on task `key`: the
/// compositor opens its project if it is closed and a terminal in its
/// folder, running the agent the Settings choose with the task as its
/// first prompt, which asks a coding agent to note, not tick.
pub fn launch(key: &Key) {
    let Key::Task(id) = key else {
        return;
    };
    let (Some(task), Some(project)) = (task(id), launch_project(key)) else {
        return;
    };
    let lang = crate::clock::time::Lang::of_messages();
    let prompt = format!(
        "{} — {}",
        prompt(&task, card_address(key).as_deref()),
        hocus_words::shell::tasks::LAUNCH_NOTE.get(lang)
    );
    tracing::info!(task = id.0, "an agent launched on a task");
    crate::popover::tell(hocus_link::ToCompositor::LaunchTask {
        task: id.0.clone(),
        project,
        prompt,
    });
}

/// A task as an agent's prompt (spec #1003 §4.1): its title, its
/// description, its card's address and "task id: …", on one line, since
/// a line break would send it.
pub fn prompt(task: &Task, address: Option<&str>) -> String {
    let description = task.description.split_whitespace().collect::<Vec<_>>();
    let mut parts = vec![task.title.clone()];
    if !description.is_empty() {
        parts.push(description.join(" "));
    }
    parts.extend(address.map(str::to_owned));
    parts.push(format!("task id: {}", task.id.0));
    parts.join(" — ")
}

/// An agent's mood as a task's line says it (spec #1003 §4.2), from the
/// compositor's word for its state.
pub fn mood_word(lang: hocus_words::Lang, state: &str) -> &'static str {
    use crate::agents::Look;
    use hocus_words::shell::agents as words;
    match Look::of(state) {
        Look::Working => words::AT_WORK_2.get(lang),
        Look::Waiting => words::WAITING_2.get(lang),
        Look::Stuck => words::STUCK_2.get(lang),
        Look::ToSee | Look::News => words::TO_SEE_2.get(lang),
        Look::Background | Look::Resting => words::RESTING_2.get(lang),
    }
}

/// The field, if open at `at`, closes without a word to the popovers'
/// controller: it is the one closing the popover.
pub fn drop_field_at(at: &At) {
    let dropped = ui(|ui| {
        if ui.field.as_ref().is_some_and(|f| f.at == *at) {
            ui.paste = None;
            ui.field = None;
            true
        } else {
            false
        }
    });
    if dropped {
        tracing::debug!(?at, "the field to add a task closes with its popover");
        popover::send(vec![Effect::Wake(TASKS_NAMESPACE)]);
    }
}

/// The tasks' snapshot, and whether the views show it: a board is set, or
/// the local list has a task (or shows one still).
fn tasks_of(day: &Day) -> Option<&Snapshot> {
    day.tasks()
}

fn lines_of(ui: &Ui, day: &Day, now: Instant) -> Lines {
    // Hidden (`[panel] tasks`, 6.4): nothing, as without a source.
    if !crate::column::groups().tasks {
        return Lines::default();
    }
    let Some(tasks) = tasks_of(day) else {
        return Lines::default();
    };
    let mut lines: Vec<Line> = Vec::new();
    let wall = crate::notifications::wall();
    // Tasks added here, their cards not made yet: the latest first, as
    // the source puts them at its column's top.
    for pending in tasks.pending.iter().rev() {
        if let Change::Add { card, project } = &pending.change {
            let title = &card.title;
            let due = card.due.map(|d| hocus_day::due::said(d, &wall));
            let unsaved = ui
                .adds_unsaved
                .get(&pending.id)
                .is_some_and(|at| now.saturating_duration_since(*at) < UNSAVED);
            lines.push(Line {
                key: Key::Adding(pending.id),
                title: title.clone(),
                look: if unsaved {
                    Look::Unsaved { ticked: false }
                } else {
                    Look::Adding
                },
                going: None,
                due,
                labels: project.iter().cloned().collect(),
            });
        }
    }
    let close = |since: Instant| {
        (now.saturating_duration_since(since).as_secs_f32() / CLOSE.as_secs_f32()).min(1.0)
    };
    for task in &column_of(ui, tasks) {
        let line = |look| Line {
            key: Key::Task(task.id.clone()),
            title: task.title.clone(),
            look,
            going: None,
            due: task.due.map(|d| hocus_day::due::said(d, &wall)),
            labels: task.labels.clone(),
        };
        match ui.marks.get(&task.id) {
            None | Some(Mark::Back { .. }) => lines.push(line(Look::Open)),
            Some(Mark::Ticked { .. }) => lines.push(line(Look::Ticked)),
            Some(Mark::Closing { since, .. }) => lines.push(Line {
                going: Some(close(*since)),
                ..line(Look::Ticked)
            }),
            Some(Mark::Unsaved { moved: true, .. }) => lines.push(line(Look::Unmoved)),
            Some(Mark::Deleted { .. }) => lines.push(line(Look::Deleted)),
            Some(Mark::Unsaved { ticked, .. }) => {
                lines.push(line(Look::Unsaved { ticked: *ticked }));
            }
            Some(Mark::Gone { .. }) => {}
        }
    }
    // Those the source no longer lists (or not yet again), where they were.
    let mut kept: Vec<(usize, Line)> = ui
        .marks
        .iter()
        .filter(|(id, _)| !tasks.tasks.iter().any(|t| t.id == **id))
        .filter_map(|(id, mark)| {
            let (task, index, look, going) = match mark {
                Mark::Ticked { task, index, .. } => (task, *index, Look::Ticked, None),
                Mark::Closing {
                    task, index, since, ..
                } => (task, *index, Look::Ticked, Some(close(*since))),
                Mark::Back { task, index, .. } => (task, *index, Look::Open, None),
                Mark::Deleted { task, index, .. } => (task, *index, Look::Deleted, None),
                Mark::Unsaved {
                    task,
                    index,
                    ticked,
                    ..
                } => (task, *index, Look::Unsaved { ticked: *ticked }, None),
                Mark::Gone { .. } => return None,
            };
            Some((
                index,
                Line {
                    key: Key::Task(id.clone()),
                    title: task.title.clone(),
                    look,
                    going,
                    due: task.due.map(|d| hocus_day::due::said(d, &wall)),
                    labels: task.labels.clone(),
                },
            ))
        })
        .collect();
    kept.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.title.cmp(&b.1.title)));
    for (index, line) in kept {
        lines.insert(index.min(lines.len()), line);
    }
    let shows = tasks.account.kind != Kind::Local || !lines.is_empty();
    Lines { shows, lines }
}

/// The tasks' column as the user ordered it: the source's, the user's
/// moves over it.
fn column_of(ui: &Ui, tasks: &Snapshot) -> Vec<Task> {
    let mut column = tasks.tasks.clone();
    for moved in &ui.moves {
        move_task(&mut column, &moved.task, moved.after.as_ref());
    }
    // A title or a date the user set shows at once (#1015), as a move.
    for task in &mut column {
        edited(task, tasks);
    }
    column
}

/// `task` with the user's edits the source does not have yet over it.
fn edited(task: &mut Task, tasks: &Snapshot) {
    for pending in tasks.pending.iter().filter(|p| p.refused.is_none()) {
        if let Change::Edit { task: id, edit } = &pending.change
            && *id == task.id
        {
            if let Some(title) = &edit.title {
                title.clone_into(&mut task.title);
            }
            if let Some(due) = edit.due {
                task.due = due;
            }
        }
        // A project set shows at once too (spec §3.8).
        if let Change::Project {
            task: id,
            project,
            was,
        } = &pending.change
            && *id == task.id
        {
            for off in was.iter().chain(project.iter()) {
                let key = hocus_day::model::name_key(off);
                task.labels.retain(|l| hocus_day::model::name_key(l) != key);
            }
            task.labels.extend(project.iter().cloned());
        }
    }
}

/// What the day and the time say of the marks: refusals, the 1.5 s over,
/// lines closed, tasks back.
fn settle(ui: &mut Ui, day: &Day, now: Instant, motion: bool) {
    let generation = GENERATION.load(Ordering::Relaxed);
    let Some(tasks) = tasks_of(day) else {
        ui.marks.clear();
        return;
    };
    settle_moves(ui, tasks, now);
    let listed = |id: &TaskId| tasks.tasks.iter().find(|t| t.id == *id);
    let pending = |id: &TaskId, tick: bool| {
        tasks.pending.iter().any(|p| match &p.change {
            // A deletion sent hides it as a tick does.
            Change::Tick { task } | Change::Delete { task } => tick && task == id,
            Change::Untick { task } => !tick && task == id,
            _ => false,
        })
    };
    // Refusals, each said once.
    let here: Vec<(usize, TaskId)> = lines_of(ui, day, now)
        .lines
        .iter()
        .enumerate()
        .filter_map(|(i, l)| match &l.key {
            Key::Task(id) => Some((i, id.clone())),
            Key::Adding(_) => None,
        })
        .collect();
    let index_of = |id: &TaskId| here.iter().find(|(_, t)| t == id).map(|(i, _)| *i);
    for refused in tasks.pending.iter().filter(|p| p.refused.is_some()) {
        if !ui.seen.insert(refused.id) {
            continue;
        }
        let why = refused
            .refused
            .as_ref()
            .map(ToString::to_string)
            .unwrap_or_default();
        let (task, ticked) = match &refused.change {
            Change::Add { .. } => {
                tracing::debug!(id = refused.id.0, why, "a task added was not saved");
                ui.adds_unsaved.insert(refused.id, now);
                continue;
            }
            Change::Tick { task } => (task, false),
            Change::Untick { task } => (task, true),
            // Offline: kept, the order shown stays the user's (#1003);
            // so are a title, a date, a project the user set (#1015).
            Change::Move { .. }
            | Change::Edit { .. }
            | Change::Project { .. }
            | Change::Delete { .. }
            // An agent's: kept and sent again, the agent answered.
            | Change::Note { .. }
            // Its agent's taking it, or letting it go (#1016): the line
            // stays where the board has it.
            | Change::Start { .. }
            | Change::Stop { .. } => continue,
        };
        let known = listed(task).cloned().or_else(|| match ui.marks.get(task) {
            Some(
                Mark::Ticked { task, .. }
                | Mark::Closing { task, .. }
                | Mark::Back { task, .. }
                | Mark::Unsaved { task, .. },
            ) => Some(task.clone()),
            _ => None,
        });
        let Some(known) = known else {
            continue;
        };
        tracing::debug!(
            task = task.0,
            why,
            ticked,
            "a change of a task was not saved"
        );
        let index = index_of(task).unwrap_or(0);
        ui.marks.insert(
            task.clone(),
            Mark::Unsaved {
                task: known,
                index,
                at: now,
                ticked,
                moved: false,
            },
        );
    }
    ui.seen.retain(|id| {
        tasks.pending.iter().any(|p| p.id == *id) || tasks.dropped.iter().any(|p| p.id == *id)
    });
    ui.adds_unsaved
        .retain(|id, _| tasks.pending.iter().any(|p| p.id == *id));
    // The marks' times, and what the source says of them.
    let ids: Vec<TaskId> = ui.marks.keys().cloned().collect();
    for id in ids {
        let Some(mark) = ui.marks.get(&id).cloned() else {
            continue;
        };
        // Some(None): done with, the source's word alone.
        let next: Option<Option<Mark>> = match mark {
            Mark::Ticked {
                task,
                index,
                at,
                sent,
            } if now.saturating_duration_since(at) >= STAYS => {
                tracing::debug!(
                    task = id.0,
                    after_ms = now.saturating_duration_since(at).as_millis() as u64,
                    "a ticked task's line goes"
                );
                if motion {
                    Some(Some(Mark::Closing {
                        task,
                        index,
                        since: now,
                        sent,
                    }))
                } else {
                    Some(Some(Mark::Gone { generation, sent }))
                }
            }
            Mark::Closing { since, sent, .. } if now.saturating_duration_since(since) >= CLOSE => {
                Some(Some(Mark::Gone { generation, sent }))
            }
            Mark::Gone {
                generation: then,
                sent,
            } => {
                let back = listed(&id).is_some()
                    && generation > then
                    && sent.is_none_or(|sent| over(tasks, sent))
                    && !pending(&id, true);
                (listed(&id).is_none() || back).then_some(None)
            }
            Mark::Back { sent, .. } => (listed(&id).is_some()
                || sent.is_some_and(|sent| over(tasks, sent) && !pending(&id, false)))
            .then_some(None),
            Mark::Unsaved { at, ticked, .. } if now.saturating_duration_since(at) >= UNSAVED => {
                tracing::debug!(
                    task = id.0,
                    shown_ms = now.saturating_duration_since(at).as_millis() as u64,
                    ticked,
                    "a task's \"not saved\" ends"
                );
                Some(None)
            }
            _ => None,
        };
        match next {
            Some(None) => {
                ui.marks.remove(&id);
            }
            Some(Some(next)) => {
                ui.marks.insert(id, next);
            }
            None => {}
        }
    }
}

/// The user's moves the source answered: done ones forgotten (the
/// source's order has them), refused ones put back and said, those of a
/// task no longer listed dropped. A move is done once [`over`] and not
/// dropped. A task's move done takes its earlier ones with it: the
/// source's order has the last (one merged into it by the worker is over
/// too).
fn settle_moves(ui: &mut Ui, tasks: &Snapshot, now: Instant) {
    let dropped = |id: ChangeId| tasks.dropped.iter().any(|p| p.id == id);
    let done = |m: &Moved| match m.sending {
        Sending::Sent(id) => over(tasks, id) && !dropped(id),
        Sending::Waiting { .. } => false,
    };
    let last_done: HashMap<TaskId, usize> = ui
        .moves
        .iter()
        .enumerate()
        .filter(|(_, m)| done(m))
        .map(|(i, m)| (m.task.clone(), i))
        .collect();
    let mut refused = Vec::new();
    let mut index = 0;
    ui.moves.retain(|m| {
        let i = index;
        index += 1;
        if !tasks.tasks.iter().any(|t| t.id == m.task) {
            return false;
        }
        let Sending::Sent(id) = m.sending else {
            return true;
        };
        if last_done.get(&m.task).is_some_and(|&last| last >= i) {
            return false;
        }
        if dropped(id) {
            refused.push((m.task.clone(), id, m.at.clone()));
            return false;
        }
        true
    });
    let words = Words::new(Lang::of_messages());
    for (task, id, at) in refused {
        if !ui.seen.insert(id) {
            continue;
        }
        let column = column_of(ui, tasks);
        let Some((index, known)) = column.iter().enumerate().find(|(_, t)| t.id == task) else {
            continue;
        };
        let said = words.not_moved(&known.title, index + 1);
        tracing::info!(task = task.0, said, "a move of a task was not saved");
        crate::a11y::say(said);
        slid(ui, &task, &at, By::Back);
        ui.marks.insert(
            task.clone(),
            Mark::Unsaved {
                task: known.clone(),
                index,
                at: now,
                ticked: false,
                moved: true,
            },
        );
    }
}

/// Logged when what shows changes, for tests.
fn say(ui: &mut Ui, lines: &Lines) {
    let said = Some((lines.clone(), ui.field.as_ref().map(Open::said)));
    if ui.said == said {
        return;
    }
    ui.said = said;
    let words = Words::new(Lang::of_messages());
    let shown: Vec<String> = lines
        .lines
        .iter()
        .map(|l| {
            let sign = match l.look {
                Look::Open => "[ ]",
                Look::Ticked => "[x]",
                Look::Unsaved { ticked: false } => "[!]",
                Look::Unsaved { ticked: true } => "[x!]",
                Look::Unmoved => "[ !]",
                Look::Adding => "[+]",
                Look::Deleted => "[-]",
            };
            let title = match l.look {
                Look::Unsaved { .. } => words.unsaved(),
                _ => &l.title,
            };
            format!("{sign} {title}")
        })
        .collect();
    let field = ui.field.as_ref().map(|f| {
        let due = f
            .due(&crate::notifications::wall())
            .and_then(|t| f.entry.text().get(t.words).map(|w| format!(" due=«{w}»")));
        format!(
            "{:?} «{}» focused={}{}",
            f.at,
            f.entry.text(),
            f.focused,
            due.unwrap_or_default()
        )
    });
    tracing::debug!(
        shows = lines.shows,
        open = lines.open(),
        lines = shown.join("; "),
        field = field.as_deref().unwrap_or("none"),
        "the tasks show"
    );
}

// --- What the user does ----------------------------------------------------------------

/// The box of the line `key` clicked (or `Space` on it): ticked, or
/// unticked within its 1.5 s; the source told at once.
pub fn toggle(key: &Key) -> bool {
    let Key::Task(id) = key else {
        return false;
    };
    let now = Instant::now();
    let day = crate::day::snapshot();
    let all = ui(|ui| lines_of(ui, &day, now));
    let Some((index, line)) = all.lines.iter().enumerate().find(|(_, l)| l.key == *key) else {
        return false;
    };
    if line.going.is_some() {
        return false;
    }
    let listed = tasks_of(&day).and_then(|s| s.tasks.iter().find(|t| t.id == *id).cloned());
    let change = ui(|ui| {
        let known = |ui: &Ui| {
            listed.clone().or_else(|| match ui.marks.get(id) {
                Some(
                    Mark::Ticked { task, .. }
                    | Mark::Back { task, .. }
                    | Mark::Unsaved { task, .. }
                    | Mark::Closing { task, .. },
                ) => Some(task.clone()),
                _ => None,
            })
        };
        let task = known(ui)?;
        match ui.marks.get(id) {
            Some(Mark::Ticked { at, .. }) => {
                tracing::debug!(
                    task = id.0,
                    after_ms = now.saturating_duration_since(*at).as_millis() as u64,
                    "a task unticked"
                );
                ui.marks.insert(
                    id.clone(),
                    Mark::Back {
                        task,
                        index,
                        sent: None,
                    },
                );
                Some(Change::Untick { task: id.clone() })
            }
            Some(Mark::Unsaved { ticked: true, .. }) => None,
            _ => {
                tracing::debug!(task = id.0, "a task ticked");
                ui.marks.insert(
                    id.clone(),
                    Mark::Ticked {
                        task,
                        index,
                        at: now,
                        sent: None,
                    },
                );
                Some(Change::Tick { task: id.clone() })
            }
        }
    });
    let toggled = change.is_some();
    if let Some(change) = change {
        let sent = crate::day::change(change);
        ui(|ui| match (ui.marks.get_mut(id), sent) {
            (
                Some(
                    Mark::Back { sent: s, .. }
                    | Mark::Ticked { sent: s, .. }
                    | Mark::Closing { sent: s, .. },
                ),
                Some(_),
            ) => *s = sent,
            // No account took the untick: the line is what the source says.
            (Some(Mark::Back { .. }), None) => {
                ui.marks.remove(id);
            }
            _ => {}
        });
    }
    // Drawn now; the effects' stream waits for the 1.5 s.
    wake();
    toggled
}

/// The line `key` moved `way` by the keys, at `at`: its place now among
/// the tasks that move (the open ones, in their order), if it is one.
/// Said; written once the keys rest [`PAUSE`].
pub fn move_by_key(key: &Key, way: Way, at: &At) -> Option<usize> {
    let Key::Task(id) = key else {
        return None;
    };
    let now = Instant::now();
    let day = crate::day::snapshot();
    let words = Words::new(Lang::of_messages());
    // A filtered view moves among what it shows (spec §2.6): below a
    // task shown is right after it in the column.
    let project = project_at(at);
    let moved = ui(|ui| {
        let order = movable(&only(lines_of(ui, &day, now), project.as_deref()));
        let from = order.iter().position(|(t, _)| t == id)?;
        let last = order.len().saturating_sub(1);
        let to = match way {
            Way::Up => from.saturating_sub(1),
            Way::Down => (from + 1).min(last),
            Way::First => 0,
            Way::Last => last,
        };
        if to == from {
            let said = if from == 0 && matches!(way, Way::Up | Way::First) {
                words.already_first()
            } else {
                words.already_last()
            };
            tracing::info!(task = id.0, said, "a task is not moved");
            crate::a11y::say(said.to_owned());
            return Some((from, false));
        }
        let mut ids: Vec<&TaskId> = order.iter().map(|(t, _)| t).collect();
        let taken = ids.remove(from);
        ids.insert(to, taken);
        let after = to
            .checked_sub(1)
            .and_then(|i| ids.get(i))
            .map(|t| (*t).clone());
        let title = order.get(from).map(|(_, t)| t.as_str()).unwrap_or_default();
        let said = words.moved(title, to + 1, order.len());
        tracing::info!(task = id.0, said, "a task moved by the keys");
        crate::a11y::say(said);
        place(ui, id, after, at, By::Keys, now);
        Some((to, true))
    });
    let (to, moved) = moved?;
    if moved {
        wake();
    }
    Some(to)
}

/// The line `key` dropped by the hand at `at`, right after `after` (a task
/// shown above it) or at the top: written at once, said. Dropped where it
/// was, or the task gone meanwhile: nothing (spec §2.3).
pub fn drop(key: &Key, after: Option<&Key>, at: &At) -> bool {
    let Key::Task(id) = key else {
        return false;
    };
    let after = match after {
        Some(Key::Task(after)) => Some(after.clone()),
        Some(Key::Adding(_)) | None => None,
    };
    let now = Instant::now();
    let day = crate::day::snapshot();
    let words = Words::new(Lang::of_messages());
    let project = project_at(at);
    let moved = ui(|ui| {
        let order = movable(&only(lines_of(ui, &day, now), project.as_deref()));
        let from = order.iter().position(|(t, _)| t == id)?;
        let mut ids: Vec<TaskId> = order.iter().map(|(t, _)| t.clone()).collect();
        let taken = ids.remove(from);
        let to = match &after {
            Some(after) => ids.iter().position(|t| t == after)? + 1,
            None => 0,
        };
        if to == from {
            return None;
        }
        ids.insert(to, taken);
        let said = words.moved(&order[from].1, to + 1, order.len());
        tracing::info!(task = id.0, said, "a task dropped by the hand");
        crate::a11y::say(said);
        place(ui, id, after.clone(), at, By::Hand, now);
        Some(())
    });
    if moved.is_none() {
        tracing::debug!(task = id.0, "a task dropped where it was, or gone");
        return false;
    }
    send_moves(now, Some(id));
    wake();
    true
}

/// Task `id` put right after `after` (or at the top) over what the source
/// says, one move a task while it waits to be written, the last.
fn place(ui: &mut Ui, id: &TaskId, after: Option<TaskId>, at: &At, by: By, now: Instant) {
    ui.moves
        .retain(|m| !(m.task == *id && matches!(m.sending, Sending::Waiting { .. })));
    ui.moves.push(Moved {
        task: id.clone(),
        after,
        sending: Sending::Waiting { since: now },
        at: at.clone(),
    });
    slid(ui, id, at, by);
}

/// The hand lifts a line past 4 px (the Settings' screens' threshold); a
/// neighbour makes room once the line's middle passed its own by 4 px.
pub const LIFT_FROM: f32 = 4.0;
const HYSTERESIS: f32 = 4.0;
/// Past the first or last slot, a line follows the hand 18 px at most.
const BAND: f32 = 18.0;

/// A line's top `top` in the list, `most` its lowest: past the ends, it
/// follows the hand less and less, 18 px at most (spec §2.2).
pub fn banded(top: f32, most: f32) -> f32 {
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
pub fn slot_of(others: &[f32], height: f32, slot: usize, middle: f32) -> usize {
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

/// The tasks that move, in their order, with their titles: open, staying.
fn movable(lines: &Lines) -> Vec<(TaskId, String)> {
    lines
        .lines
        .iter()
        .filter(|l| l.going.is_none() && l.look.open() && l.look != Look::Adding)
        .filter_map(|l| match &l.key {
            Key::Task(id) => Some((id.clone(), l.title.clone())),
            Key::Adding(_) => None,
        })
        .collect()
}

/// The moves whose keys rested [`PAUSE`] by `now` (and task `dropped`'s,
/// dropped by the hand, at once), told to the source; a move no account
/// takes is put back.
fn send_moves(now: Instant, dropped: Option<&TaskId>) {
    let due: Vec<(TaskId, Option<TaskId>)> = ui(|ui| {
        ui.moves
            .iter()
            .filter(|m| match m.sending {
                Sending::Waiting { since } => since + PAUSE <= now || Some(&m.task) == dropped,
                Sending::Sent(_) => false,
            })
            .map(|m| (m.task.clone(), m.after.clone()))
            .collect()
    });
    let mut sent = Vec::new();
    for (task, after) in due {
        let id = crate::day::change(Change::Move {
            task: task.clone(),
            after,
        });
        sent.extend(id);
        ui(|ui| match id {
            Some(id) => {
                for m in ui
                    .moves
                    .iter_mut()
                    .filter(|m| m.task == task && matches!(m.sending, Sending::Waiting { .. }))
                {
                    m.sending = Sending::Sent(id);
                }
            }
            None => ui
                .moves
                .retain(|m| !(m.task == task && matches!(m.sending, Sending::Waiting { .. }))),
        });
    }
    // The worker may answer a move (refused, or done) before it is marked
    // sent above: the day's waker then settled it as still waiting, and
    // the day changes no more to settle it again. Settled now, so that a
    // refusal shows and its 3 s run at once (#1030).
    if sent.is_empty() {
        return;
    }
    let day = crate::day::snapshot();
    let answered = tasks_of(&day).is_some_and(|tasks| {
        sent.iter()
            .any(|&id| over(tasks, id) || tasks.dropped.iter().any(|p| p.id == id))
    });
    if answered {
        let motion = motion();
        ui(|ui| settle(ui, &day, now, motion));
        wake();
    }
}

/// The field to add a task, as it is.
pub fn field() -> Option<Field> {
    ui(|ui| ui.field.as_ref().map(Open::said))
}

/// The field at `at` drawn at `place`: what is typed, its selection, and
/// its caret while it holds the keyboard; else its placeholder.
pub fn draw_field(
    at: &At,
    f: &mut iced::widget::canvas::Frame,
    place: Place,
    placeholder: &str,
    look: &FieldLook,
) {
    ui(|ui| {
        if let Some(open) = ui.field.as_ref().filter(|open| open.at == *at) {
            // A due date recognised at its end, on a chip's tint as it is
            // typed (spec §3.3); a rename sets no date.
            let mark = open
                .due(&crate::notifications::wall())
                .map(|typed| field::view::Mark {
                    range: typed.words,
                    color: crate::theme::Ink::Accent(0.28).get(),
                });
            open.entry
                .draw_marked(f, place, placeholder, look, open.focused, mark.as_ref());
        }
    });
}

/// The height of the field's text, if open at `at`, laid out `width`
/// across in `style`: its rows in view, which its box grows by.
pub fn field_height(at: &At, width: f32, style: field::view::Style) -> Option<f32> {
    ui(|ui| {
        let open = ui.field.as_ref().filter(|open| open.at == *at)?;
        // The placeholder is one row: what it says counts for nothing.
        Some(open.entry.height(width, style, ""))
    })
}

/// `with` the popover's field, if it is open there (the kit's field,
/// [`crate::ui::field::Field`]).
pub fn popover_entry(with: &mut dyn FnMut(&mut Entry)) {
    ui(|ui| {
        if let Some(open) = ui.field.as_mut().filter(|open| open.at == At::Popover) {
            with(&mut open.entry);
        }
    });
}

/// A press at `p` in the field at `at`, as it was drawn: its caret goes
/// there.
pub fn field_press(at: &At, p: iced::Point) {
    ui(|ui| {
        if let Some(open) = ui.field.as_mut().filter(|open| open.at == *at) {
            open.entry.press(p);
        }
    });
}

/// The press held in the field dragged to `p`: `None` if none is held,
/// else whether its selection changed.
pub fn field_drag(p: Option<iced::Point>) -> Option<bool> {
    ui(|ui| {
        let open = ui.field.as_mut().filter(|open| open.entry.pressed())?;
        Some(p.is_some_and(|p| open.entry.drag(p)))
    })
}

/// The press in the field let go.
pub fn field_release() {
    ui(|ui| {
        if let Some(open) = &mut ui.field {
            open.entry.release();
        }
    });
}

/// The field opens at `at`, empty, holding the keyboard; open there
/// already, it takes the keyboard again. One at a time: one open elsewhere
/// closes.
pub fn open_field(at: At) {
    let before = ui(|ui| {
        let before = ui.field.as_ref().map(Open::said);
        match &mut ui.field {
            Some(field) if field.at == at && field.renaming.is_none() => field.focused = true,
            _ => {
                ui.field = Some(Open {
                    at: at.clone(),
                    focused: true,
                    entry: Entry::new(field::Kind::Line, LONGEST),
                    renaming: None,
                    kept: None,
                });
                ui.paste = None;
            }
        }
        before
    });
    // Its surface, for the keys' log (`hocuspanda_shell::keys`).
    let surface = match &at {
        At::Group(bar) => draw::surface(bar),
        At::Popover => None,
    };
    tracing::debug!(?at, ?surface, "the field to add a task opens");
    let mut effects = Vec::new();
    if let Some(before) = before.filter(|b| b.at != at) {
        effects.extend(let_keyboard_go(&before.at));
    }
    match &at {
        At::Group(bar) => {
            if let Some(id) = draw::surface(bar) {
                effects.push(Effect::Keyboard(
                    id,
                    iced_exwlshell::reexport::KeyboardInteractivity::Exclusive,
                ));
            }
        }
        // Opened by hovering, the popover takes the keyboard now.
        At::Popover => popover::event(popover::Event::Hold),
    }
    popover::send(effects);
    wake();
}

/// What lets the keyboard go from a field at `at`: the group's surface's,
/// unless its `+` holds it (the field was opened from it with `Enter`).
fn let_keyboard_go(at: &At) -> Vec<Effect> {
    let At::Group(bar) = at else {
        return Vec::new();
    };
    if popover::with(|c| c.focused(bar, Item::TaskAdd)) {
        return Vec::new();
    }
    draw::surface(bar)
        .map(|id| Effect::Keyboard(id, iced_exwlshell::reexport::KeyboardInteractivity::None))
        .into_iter()
        .collect()
}

/// The field closes (`why`, for the log), what was typed gone.
pub fn close_field(why: &str) {
    let closed = ui(|ui| {
        ui.paste = None;
        ui.field.take()
    });
    let Some(closed) = closed else {
        return;
    };
    tracing::debug!(why, at = ?closed.at, "the field to add a task closes");
    popover::send(let_keyboard_go(&closed.at));
    wake();
}

/// The field at `at` closes if it is there (its group's bar changed form,
/// the popover closed).
pub fn close_field_at(at: &At, why: &str) {
    if field().is_some_and(|f| f.at == *at) {
        close_field(why);
    }
}

/// A press anywhere but in the field: empty, it closes; else it keeps its
/// text and lets the keyboard go.
pub fn pressed_elsewhere() {
    let Some(field) = field() else {
        return;
    };
    // Leaving a rename writes it (spec §3.2).
    if let Some(id) = &field.renaming {
        renamed(id, &field.text);
        close_field("a press elsewhere");
        return;
    }
    if field.text.trim().is_empty() {
        close_field("a press elsewhere");
        return;
    }
    if !field.focused {
        return;
    }
    ui(|ui| {
        if let Some(f) = &mut ui.field {
            f.focused = false;
        }
        ui.paste = None;
    });
    tracing::debug!("the field to add a task lets the keyboard go, its text kept");
    popover::send(let_keyboard_go(&field.at));
    wake();
}

/// The task the field's `text` adds: a due date typed at its end
/// ("… demain", #1015 spec §3.3) taken out of its title.
/// On a project's desktop it gets `project`'s label (spec §3.8).
fn added(text: &str, kept: Option<&Kept>, now: &jiff::Zoned, project: Option<String>) -> Change {
    let typed = due_in(text, kept, now);
    let title = typed.as_ref().map_or(text, |t| t.title(text));
    let due = typed.map(|t| t.due);
    match &due {
        Some(due) => tracing::debug!(title, %due, ?project, "a task added, due"),
        None => tracing::debug!(title, ?project, "a task added"),
    }
    Change::Add {
        card: hocus_day::model::NewCard {
            title: title.to_owned(),
            due,
            ..Default::default()
        },
        project,
    }
}

/// A key for the field at `at`, while it holds the keyboard: whether it
/// took it.
pub fn field_key(at: &At, pressed: &Pressed) -> bool {
    use iced::keyboard::{Key as K, key::Named};
    let Some(field) = field().filter(|f| f.at == *at && f.focused) else {
        return false;
    };
    let modifiers = pressed.modifiers;
    match &pressed.key {
        K::Named(Named::Escape) => {
            close_field("Escape");
            // Opened by `Super+T`, `Esc` gives the keyboard back to where
            // it was (spec §3.7): the popover goes with the field.
            if field.at == At::Popover
                && field.renaming.is_none()
                && popover::with(|c| c.by_shortcut())
            {
                popover::event(popover::Event::Escape);
            }
        }
        K::Named(Named::Enter) => {
            let text = field.text.trim();
            match &field.renaming {
                Some(id) => renamed(id, text),
                None if !text.is_empty() => {
                    let kept = ui(|ui| ui.field.as_ref().and_then(|f| f.kept.clone()));
                    let now = crate::notifications::wall();
                    let project = added_to(&field.at);
                    crate::day::change(added(text, kept.as_ref(), &now, project));
                }
                None => {}
            }
            close_field("Enter");
        }
        // The keyboard stays in the field.
        K::Named(Named::Tab) => {}
        // Once, on a due date recognised: its words stay words (spec
        // §3.3); else the field's own undo.
        K::Character(c)
            if c.as_str() == "z"
                && modifiers.control()
                && !modifiers.shift()
                && field.renaming.is_none()
                && keep_words() =>
        {
            wake();
        }
        _ => {
            let took = ui(|ui| {
                ui.field.as_mut().map_or(Took::No, |f| {
                    f.entry
                        .key(&pressed.key, modifiers, pressed.text.as_deref())
                })
            });
            match took {
                Took::No => return false,
                Took::Same => {}
                Took::Moved | Took::Edited => wake(),
                Took::Paste => paste(),
            }
        }
    }
    true
}

/// `Ctrl+Z` on a due date the field recognises at its end: its words kept
/// as words. Whether there was one.
fn keep_words() -> bool {
    let now = crate::notifications::wall();
    ui(|ui| {
        let Some(open) = ui.field.as_mut() else {
            return false;
        };
        let text = open.entry.text();
        let Some(kept) = due_in(text, open.kept.as_ref(), &now).and_then(|t| Kept::of(text, &t))
        else {
            return false;
        };
        tracing::debug!("the due date's words in the field kept as words");
        open.kept = Some(kept);
        true
    })
}

/// An input method's preedit or commit in the field at `at`, while it
/// holds the keyboard: whether it draws again.
pub fn field_input_method(at: &At, event: &iced::advanced::input_method::Event) -> bool {
    ui(|ui| {
        ui.field
            .as_mut()
            .filter(|f| f.at == *at && f.focused)
            .is_some_and(|f| f.entry.input_method(event).draws())
    })
}

/// `text` in the field at its caret, whole if it fits: whether it did.
fn pasted(text: &str) -> bool {
    ui(|ui| ui.field.as_mut().is_some_and(|f| f.entry.paste(text)))
}

/// The clipboard's text at the field's caret on one line (Day.4b): its
/// line breaks and runs of white space one space, its ends trimmed, whole
/// if it fits or not at all; it lands only in the field that asked, open
/// and holding the keyboard.
fn paste() {
    let (n, at) = match ui(|ui| {
        if ui.paste.is_some() {
            return None;
        }
        let at = ui.field.as_ref().filter(|f| f.focused)?.at.clone();
        ui.pastes += 1;
        ui.paste = Some(ui.pastes);
        Some((ui.pastes, at))
    }) {
        Some(asked) => asked,
        None => return,
    };
    let asked = crate::paste::request(crate::paste::Clean::Spaced, move |text| {
        let awaited = ui(|ui| {
            let awaited =
                ui.paste == Some(n) && ui.field.as_ref().is_some_and(|f| f.at == at && f.focused);
            if ui.paste == Some(n) {
                ui.paste = None;
            }
            awaited
        });
        let Some(text) = text.filter(|t| !t.is_empty()) else {
            return;
        };
        if !awaited {
            return;
        }
        if pasted(text) {
            tracing::debug!("the clipboard's text pasted into the field to add a task");
            wake();
        } else {
            tracing::debug!("the clipboard's text does not fit in the field to add a task");
        }
    });
    if !asked {
        ui(|ui| {
            if ui.paste == Some(n) {
                ui.paste = None;
            }
        });
    }
}

/// What an item of the group does, clicked or with `Enter` or `Space`
/// while it holds the keyboard.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Act {
    /// The `+` of bar `bar`'s group: the field opens.
    Add { bar: String },
    /// The box of line `slot` of bar `bar`'s group.
    Toggle { bar: String, slot: u8 },
}

/// Carries out `act`.
pub fn act(act: Act) {
    match act {
        // With `Enter`, its `+` keeps the keyboard's ring for when the
        // field closes; the field takes the keys meanwhile.
        Act::Add { bar } => open_field(At::Group(bar)),
        Act::Toggle { bar, slot } => {
            if let Some(key) = draw::slot(&bar, slot) {
                toggle(&key);
            }
        }
    }
}

// --- The user's list (#1015) -----------------------------------------------------------

/// What the tasks' source can do (spec §3.1: what it cannot is not
/// offered).
pub fn caps() -> Caps {
    tasks_of(&crate::day::snapshot()).map_or(Caps::NONE, |s| s.caps)
}

/// Line `key`'s card in Planka's own page, on a Planka board: the
/// server's address (the account's name), `/cards/ID`.
pub fn card_address(key: &Key) -> Option<String> {
    let Key::Task(id) = key else {
        return None;
    };
    card_server().map(|server| card_page(&server, id))
}

/// The Planka server the tasks come from, if they do: their cards'
/// pages are there.
pub fn card_server() -> Option<String> {
    let day = crate::day::snapshot();
    let tasks = tasks_of(&day)?;
    (tasks.account.kind == Kind::Planka).then(|| tasks.account.name.clone())
}

/// Card `id`'s page on the Planka server at `server`.
fn card_page(server: &str, id: &TaskId) -> String {
    format!("{}/cards/{}", server.trim_end_matches('/'), id.0)
}

/// Line `key`'s card opened in the browser (spec §3.1): `xdg-open`, started
/// by the compositor's launch.
pub fn open_card(key: &Key) {
    let Some(address) = card_address(key) else {
        return;
    };
    tracing::debug!(address, "a task opened in Planka");
    open_link(&address);
}

/// Task `id` as the views show it: the source's, the user's edits over
/// it.
pub fn task(id: &TaskId) -> Option<Task> {
    let day = crate::day::snapshot();
    let tasks = tasks_of(&day)?;
    ui(|ui| column_of(ui, tasks).into_iter().find(|t| t.id == *id))
}

/// The open line `key`'s title, as shown.
fn shown_title(key: &Key) -> Option<String> {
    let day = crate::day::snapshot();
    let now = Instant::now();
    ui(|ui| {
        lines_of(ui, &day, now)
            .lines
            .into_iter()
            .find(|l| l.key == *key && l.look.open() && l.going.is_none())
            .map(|l| l.title)
    })
}

/// "Renommer", `F2` or a double click on line `key` in the popover: its
/// title becomes the field's editor in its place, whole and selected
/// (spec §3.2).
pub fn rename(key: &Key) {
    let Key::Task(id) = key else {
        return;
    };
    if !caps().rename {
        return;
    }
    let Some(title) = shown_title(key) else {
        return;
    };
    if field().is_some() {
        close_field("a rename");
    }
    ui(|ui| {
        let mut entry = Entry::new(field::Kind::Line, LONGEST);
        entry.set(&title);
        entry.select_all();
        ui.field = Some(Open {
            at: At::Popover,
            focused: true,
            entry,
            renaming: Some(id.clone()),
            kept: None,
        });
        ui.paste = None;
        ui.detail = None;
    });
    tracing::debug!(task = id.0, "a task is renamed in its line");
    popover::event(popover::Event::Hold);
    wake();
}

/// The rename's `text` written as task `id`'s title, said, unless empty
/// or the same.
fn renamed(id: &TaskId, text: &str) {
    let text = text.trim();
    let same = task(id).is_some_and(|t| t.title == text);
    if text.is_empty() || same {
        tracing::debug!(task = id.0, "a rename left as it was");
        return;
    }
    let said = Words::new(Lang::of_messages()).renamed(text);
    crate::day::change(Change::Edit {
        task: id.clone(),
        edit: Edit {
            title: Some(text.to_owned()),
            ..Edit::default()
        },
    });
    tracing::info!(task = id.0, said, "a task renamed");
    crate::a11y::say(said);
}

/// "Échéance ▸" on line `key`: its due date set, or taken away (`None`).
pub fn set_due(key: &Key, due: Option<jiff::Timestamp>) {
    let Key::Task(id) = key else {
        return;
    };
    crate::day::change(Change::Edit {
        task: id.clone(),
        edit: Edit {
            due: Some(due),
            ..Edit::default()
        },
    });
    tracing::debug!(task = id.0, ?due, "a task's due date set");
    wake();
}

/// "Monter en haut" on line `key`: to the top, written at once.
pub fn to_top(key: &Key, at: &At) {
    if !drop(key, None, at) {
        crate::a11y::say(Words::new(Lang::of_messages()).already_first().to_owned());
    }
}

/// "Supprimer" or `Suppr` on line `key`: "Supprimée · Annuler" in its
/// place for [`HOLD`], only then sent (spec §3.4).
pub fn delete(key: &Key) {
    let Key::Task(id) = key else {
        return;
    };
    if !caps().delete {
        return;
    }
    let now = Instant::now();
    let day = crate::day::snapshot();
    let held = ui(|ui| {
        let lines = lines_of(ui, &day, now);
        let index = lines.lines.iter().position(|l| l.key == *key)?;
        let task =
            tasks_of(&day).and_then(|s| column_of(ui, s).into_iter().find(|t| t.id == *id))?;
        ui.marks.insert(
            id.clone(),
            Mark::Deleted {
                task,
                index,
                at: now,
            },
        );
        if ui.detail.as_ref().is_some_and(|d| d.task == *id) {
            ui.detail = None;
        }
        Some(())
    });
    if held.is_some() {
        tracing::info!(task = id.0, "a task deleted, held 5 s");
        crate::a11y::say(Words::new(Lang::of_messages()).deleted().to_owned());
        wake();
    }
}

/// "Annuler" on a deleted line (`key`), or `Ctrl+Z` in the popover (the
/// last deleted, `None`): it comes back, nothing sent.
pub fn undelete(key: Option<&Key>) -> bool {
    let back = ui(|ui| {
        let id = match key {
            Some(Key::Task(id)) => id.clone(),
            Some(Key::Adding(_)) => return None,
            None => {
                ui.marks
                    .iter()
                    .filter_map(|(id, m)| match m {
                        Mark::Deleted { at, .. } => Some((*at, id.clone())),
                        _ => None,
                    })
                    .max()?
                    .1
            }
        };
        matches!(ui.marks.get(&id), Some(Mark::Deleted { .. })).then(|| {
            ui.marks.remove(&id);
            id
        })
    });
    let Some(id) = back else {
        return false;
    };
    tracing::info!(task = id.0, "a task deleted comes back");
    wake();
    true
}

/// The deletions held [`HOLD`] sent, their lines gone: whether any was.
fn send_deletes(now: Instant) -> bool {
    let generation = GENERATION.load(Ordering::Relaxed);
    let sent: Vec<TaskId> = ui(|ui| {
        let due: Vec<TaskId> = ui
            .marks
            .iter()
            .filter(|(_, m)| matches!(m, Mark::Deleted { at, .. } if *at + HOLD <= now))
            .map(|(id, _)| id.clone())
            .collect();
        for id in &due {
            ui.marks.insert(
                id.clone(),
                Mark::Gone {
                    generation,
                    sent: None,
                },
            );
        }
        due
    });
    for id in &sent {
        let change = crate::day::change(Change::Delete { task: id.clone() });
        tracing::info!(task = id.0, "a task deleted is sent");
        ui(|ui| {
            if let Some(Mark::Gone { sent, .. }) = ui.marks.get_mut(id) {
                *sent = change;
            }
        });
    }
    !sent.is_empty()
}

/// The done column's last tasks (spec §3.6), those unticked here left out.
pub fn done() -> Vec<Task> {
    let day = crate::day::snapshot();
    let Some(tasks) = tasks_of(&day) else {
        return Vec::new();
    };
    tasks
        .done
        .iter()
        .filter(|t| {
            !tasks.pending.iter().any(|p| {
                p.refused.is_none() && matches!(&p.change, Change::Untick { task } if *task == t.id)
            })
        })
        .cloned()
        .collect()
}

/// A box of "Fait · N" clicked: the task goes back to the open column.
pub fn untick_done(id: &TaskId) {
    crate::day::change(Change::Untick { task: id.clone() });
    tracing::debug!(task = id.0, "a done task unticked");
    wake();
}

/// A task's detail open, and how much of its description it shows.
#[derive(Debug, Clone)]
struct Detail {
    task: TaskId,
    /// Its whole description shown ("Plus"), not 3 rows.
    whole: bool,
}

impl Detail {
    fn of(task: &TaskId) -> Self {
        Self {
            task: task.clone(),
            whole: false,
        }
    }
}

/// The task whose detail is open in the popover.
pub fn detail() -> Option<TaskId> {
    ui(|ui| ui.detail.as_ref().map(|d| d.task.clone()))
}

/// A click on line `key`'s title: its detail opens, another's closing;
/// a second click on it closes it (spec §3.5).
pub fn show_detail(key: &Key) {
    let Key::Task(id) = key else {
        return;
    };
    let open = ui(|ui| {
        ui.detail = if ui.detail.as_ref().is_some_and(|d| d.task == *id) {
            None
        } else {
            Some(Detail::of(id))
        };
        ui.detail.is_some()
    });
    tracing::debug!(task = id.0, open, "a task's detail");
    wake();
}

/// A task's title on its project's card (#1016): the tasks' popover
/// opens on `output`'s bar on task `key`, its detail open and its line in
/// view; "Tout" when that screen's desktop is another project's, so that
/// the task is listed.
pub fn open_on(output: &str, key: &Key) {
    popover::open_asked(output, Item::Tasks, None);
    let Key::Task(id) = key else {
        return;
    };
    let listed = project_at(&At::Popover).is_none_or(|project| {
        task(id).is_some_and(|t| {
            let key = hocus_day::model::name_key(&project);
            t.labels
                .iter()
                .any(|l| hocus_day::model::name_key(l) == key)
        })
    });
    ui(|ui| {
        ui.everything |= !listed;
        ui.detail = Some(Detail::of(id));
    });
    tracing::debug!(
        task = id.0,
        everything = !listed,
        "a task's detail opens from its card"
    );
    popover::tasks::reveal(key);
    wake();
}

/// `Esc` on an open detail: it closes. Whether one was open.
pub fn close_detail() -> bool {
    let was = ui(|ui| ui.detail.take().is_some());
    if was {
        wake();
    }
    was
}

/// Whether the open detail shows its whole description.
pub fn detail_whole() -> bool {
    ui(|ui| ui.detail.as_ref().is_some_and(|d| d.whole))
}

/// "Plus" in the open detail: its whole description (spec §3.5).
pub fn show_whole_detail() {
    let id = ui(|ui| {
        let detail = ui.detail.as_mut()?;
        detail.whole = true;
        Some(detail.task.clone())
    });
    tracing::debug!(task = ?id.map(|i| i.0), "a task's detail shows its whole description");
    wake();
}

/// `address` (a link in a task's description) opened in the browser:
/// `xdg-open`, started by the compositor's launch.
pub fn open_link(address: &str) {
    tracing::debug!(address, "a task's link opened");
    let Some(opener) = crate::launcher::program("xdg-open") else {
        tracing::warn!("no xdg-open in PATH: the link does not open");
        return;
    };
    let launch = hocus_link::Launch {
        id: "xdg-open".to_owned(),
        terminal: false,
        dir: String::new(),
        argv: vec![opener, address.to_owned()],
    };
    if launch.fits() {
        crate::popover::tell(hocus_link::ToCompositor::Launch(launch));
    }
}

// --- Time ------------------------------------------------------------------------------

/// When something is due: a ticked line's 1.5 s, a close, a "not saved"'s
/// 3 s.
pub fn deadline() -> Option<Instant> {
    ui(|ui| deadline_of(ui))
}

fn deadline_of(ui: &Ui) -> Option<Instant> {
    let marks = ui.marks.values().filter_map(|m| match m {
        Mark::Ticked { at, .. } => Some(*at + STAYS),
        Mark::Closing { since, .. } => Some(*since + CLOSE),
        Mark::Unsaved { at, .. } => Some(*at + UNSAVED),
        Mark::Deleted { at, .. } => Some(*at + HOLD),
        Mark::Gone { .. } | Mark::Back { .. } => None,
    });
    let adds = ui.adds_unsaved.values().map(|at| *at + UNSAVED);
    let moves = ui.moves.iter().filter_map(|m| match m.sending {
        Sending::Waiting { since } => Some(since + PAUSE),
        Sending::Sent(_) => None,
    });
    marks.chain(adds).chain(moves).min()
}

/// What is due at `now`: the views draw again.
pub fn tick(now: Instant) -> Vec<Effect> {
    send_moves(now, None);
    let mut effects = Vec::new();
    let deleted = send_deletes(now);
    let due = deleted
        || ui(|ui| {
            let marks = ui.marks.values().any(|m| match m {
                Mark::Ticked { at, .. } => *at + STAYS <= now,
                Mark::Closing { since, .. } => *since + CLOSE <= now,
                Mark::Unsaved { at, .. } => *at + UNSAVED <= now,
                Mark::Deleted { .. } | Mark::Gone { .. } | Mark::Back { .. } => false,
            });
            marks || ui.adds_unsaved.values().any(|at| *at + UNSAVED <= now)
        });
    if due {
        // Settled now, so that the deadline moves on.
        let day = crate::day::snapshot();
        let motion = motion();
        ui(|ui| settle(ui, &day, now, motion));
        effects.push(Effect::Wake(TASKS_NAMESPACE));
        let open = popover::with(|c| {
            matches!(c.open_item(), Some(Item::Tasks | Item::TasksMore)).then(|| c.refit())
        });
        if let Some(refit) = open {
            effects.extend(refit);
            effects.push(Effect::Wake(POPOVER_NAMESPACE));
        }
    }
    effects
}

// --- Words -----------------------------------------------------------------------------

/// The list's words, in the bar's language.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Words {
    pub(crate) lang: Lang,
}

impl Words {
    pub fn new(lang: Lang) -> Self {
        Self { lang }
    }

    /// The group's header.
    pub fn header(self) -> &'static str {
        txt::TO_DO.get(self.lang)
    }

    /// The popover's title.
    pub fn title(self) -> &'static str {
        txt::TO_DO_2.get(self.lang)
    }

    /// The `+`'s name.
    pub fn add(self) -> &'static str {
        txt::ADD_A_TASK.get(self.lang)
    }

    pub fn placeholder(self) -> &'static str {
        txt::NEW_TASK.get(self.lang)
    }

    pub fn nothing(self) -> &'static str {
        txt::NOTHING_TO_DO.get(self.lang)
    }

    /// "+ 4 autres", "+ 1 autre".
    pub fn more(self, n: usize) -> String {
        match ((self.lang == Lang::French), n) {
            (true, 1) => "+ 1 autre".to_owned(),
            (true, n) => format!("+ {n} autres"),
            (false, n) => format!("+ {n} more"),
        }
    }

    /// A due date, terse: "aujourd'hui", "ven.", "12 janv.", "hier",
    /// "3 j de retard".
    pub fn due(self, said: Said) -> String {
        let name = |list: hocus_words::List, i: usize| {
            list.get(self.lang).get(i).copied().unwrap_or_default()
        };
        match said {
            Said::Today => txt::DUE_TODAY.get(self.lang).to_owned(),
            Said::Tomorrow => txt::DUE_TOMORROW.get(self.lang).to_owned(),
            Said::Yesterday => txt::DUE_YESTERDAY.get(self.lang).to_owned(),
            Said::Late(n) => txt::due_late(self.lang, usize::try_from(n).unwrap_or(0)),
            Said::Weekday(day) => name(
                hocus_words::date::SHORT_WEEKDAYS,
                usize::try_from(day.to_monday_zero_offset()).unwrap_or(0),
            )
            .to_owned(),
            Said::Date { day, month } => format!(
                "{day} {}",
                name(
                    hocus_words::date::SHORT_MONTHS,
                    usize::try_from(month - 1).unwrap_or(0)
                )
            ),
        }
    }

    /// A box's name: what a click does.
    pub fn tick(self, title: &str, ticked: bool) -> String {
        match ticked {
            false => txt::tick(self.lang, title),
            true => txt::untick(self.lang, title),
        }
    }

    pub fn unsaved(self) -> &'static str {
        txt::NOT_SAVED.get(self.lang)
    }

    /// A task moved to `rank` (from 1) of `count`, said.
    pub fn moved(self, title: &str, rank: usize, count: usize) -> String {
        txt::moved(
            self.lang,
            txt::Moved {
                count,
                rank: self.rank(rank),
                title,
            },
        )
    }

    /// A move refused: back at `rank`.
    pub fn not_moved(self, title: &str, rank: usize) -> String {
        txt::not_moved(
            self.lang,
            txt::NotMoved {
                rank: self.rank(rank),
                title,
            },
        )
    }

    /// A rename, said: "Renommée : « … »".
    pub fn renamed(self, title: &str) -> String {
        txt::renamed(self.lang, title)
    }

    /// A line deleted, held: "Supprimée".
    pub fn deleted(self) -> &'static str {
        txt::DELETED.get(self.lang)
    }

    pub fn undo(self) -> &'static str {
        txt::UNDO.get(self.lang)
    }

    /// "Fait · N" (spec §3.6).
    pub fn done(self, n: usize) -> String {
        txt::done(self.lang, n)
    }

    pub fn detail_due(self, when: &str) -> String {
        txt::detail_due(self.lang, when)
    }

    pub fn detail_project(self, name: &str) -> String {
        txt::detail_project(self.lang, name)
    }

    /// "Ici · Tout" (spec §3.8).
    pub fn scope_here(self) -> &'static str {
        txt::SCOPE_HERE.get(self.lang)
    }

    pub fn scope_all(self) -> &'static str {
        txt::SCOPE_ALL.get(self.lang)
    }

    /// "Plus": a detail's whole description.
    pub fn more_rows(self) -> &'static str {
        txt::MORE_ROWS.get(self.lang)
    }

    pub fn open_in_planka(self) -> &'static str {
        txt::MENU_OPEN_IN_PLANKA.get(self.lang)
    }

    pub fn rename_field(self) -> &'static str {
        txt::RENAME_FIELD.get(self.lang)
    }

    /// An agent's mark, said (spec §6.6): "Ajoutée par Claude · 10:42".
    pub fn added_by(self, agent: &str, at: &str) -> String {
        txt::added_by(self.lang, txt::AddedBy { agent, at })
    }

    /// A task's agent's panda's name (spec #1003 §8): "Aller à Claude ·
    /// hocus-site".
    pub fn go_to_agent(self, on: &agents::OnIt) -> String {
        txt::go_to_agent(
            self.lang,
            txt::GoToAgent {
                who: &on.who,
                name: &on.name,
            },
        )
    }

    /// How a task's agent is said (spec #1003 §4.2): "Claude y
    /// travaille", "Claude t'attend".
    pub fn agent_on_it(self, on: &agents::OnIt) -> String {
        use crate::agents::Look;
        let who = on.who.as_str();
        match on.look {
            Look::Working => txt::agent_works_on_it(self.lang, who),
            Look::Waiting => txt::agent_waits_for_you(self.lang, who),
            Look::Stuck => txt::agent_is_stuck(self.lang, who),
            Look::ToSee | Look::News => txt::agent_is_done(self.lang, who),
            Look::Background | Look::Resting => txt::agent_rests(self.lang, who),
        }
    }

    pub fn already_first(self) -> &'static str {
        txt::ALREADY_FIRST.get(self.lang)
    }

    pub fn already_last(self) -> &'static str {
        txt::ALREADY_LAST.get(self.lang)
    }

    /// A place in the list: "1re", "2e" in French, "1", "2" in English.
    fn rank(self, rank: usize) -> String {
        match (self.lang == Lang::French, rank) {
            (true, 1) => "1re".to_owned(),
            (true, n) => format!("{n}e"),
            (false, n) => n.to_string(),
        }
    }

    /// The mini item's name: how many tasks are open.
    pub fn count(self, n: usize) -> String {
        match n {
            1 => txt::TO_DO_1_TASK.get(self.lang).to_owned(),
            n => txt::to_do_tasks(self.lang, n),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cards_page_is_under_its_servers_address() {
        let id = TaskId::new("1650");
        assert_eq!(
            card_page("https://planka.example/", &id),
            "https://planka.example/cards/1650"
        );
        assert_eq!(
            card_page("https://example.org/planka", &id),
            "https://example.org/planka/cards/1650"
        );
    }

    #[test]
    fn due_dates_said_tersely_late_ones_in_amber() {
        let fr = Words::new(Lang::French);
        assert_eq!(fr.due(Said::Yesterday), "hier");
        assert_eq!(fr.due(Said::Today), "aujourd’hui");
        assert_eq!(fr.due(Said::Late(3)), "3 j de retard");
        assert_eq!(fr.due(Said::Weekday(jiff::civil::Weekday::Friday)), "ven.");
        assert_eq!(fr.due(Said::Date { day: 12, month: 1 }), "12 janv.");
        assert_eq!(Words::new(Lang::English).due(Said::Tomorrow), "tomorrow");
        assert!(Said::Yesterday.late() && !Said::Today.late());
    }

    #[test]
    fn a_day_typed_at_the_end_is_the_tasks_due_date_not_its_title() {
        let now = jiff::civil::date(2026, 11, 4)
            .at(14, 0, 0, 0)
            .to_zoned(jiff::tz::TimeZone::UTC)
            .expect("a time");
        let Change::Add { card, project } = added("Appeler Sam demain", None, &now, None) else {
            panic!("an addition");
        };
        assert_eq!(card.title, "Appeler Sam");
        assert_eq!(
            card.due,
            Some(hocus_day::due::end_of_day(
                now.date().tomorrow().expect("a day"),
                &jiff::tz::TimeZone::UTC
            ))
        );
        assert_eq!(project, None);
        assert_eq!(added("demain", None, &now, None), Change::add("demain"));
    }

    #[test]
    fn ctrl_z_keeps_a_due_dates_words_as_words_until_more_is_typed() {
        let now = jiff::civil::date(2026, 11, 4)
            .at(14, 0, 0, 0)
            .to_zoned(jiff::tz::TimeZone::UTC)
            .expect("a time");
        let text = "Appeler Sam demain";
        let typed = due_in(text, None, &now).expect("a due date");
        assert_eq!(&text[typed.words.clone()], "demain");
        let kept = Kept::of(text, &typed).expect("its words");
        assert_eq!(due_in(text, Some(&kept), &now), None);
        assert_eq!(added(text, Some(&kept), &now, None), Change::add(text));
        // Typed on, the words are another date's: recognised again.
        let more = "Appeler Sam demain 14h";
        assert!(due_in(more, Some(&kept), &now).is_some());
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
    fn its_words_in_french_and_english() {
        let fr = Words {
            lang: hocus_words::Lang::French,
        };
        let en = Words {
            lang: hocus_words::Lang::English,
        };
        assert_eq!(fr.header(), "À FAIRE");
        assert_eq!(en.header(), "TO DO");
        assert_eq!(fr.more(4), "+ 4 autres");
        assert_eq!(fr.more(1), "+ 1 autre");
        assert_eq!(en.more(4), "+ 4 more");
        assert_eq!(en.more(1), "+ 1 more");
        assert_eq!(fr.tick("Relire", false), "Cocher « Relire »");
        assert_eq!(fr.tick("Relire", true), "Décocher « Relire »");
        assert_eq!(en.tick("Read", false), "Tick \"Read\"");
        assert_eq!(en.tick("Read", true), "Untick \"Read\"");
        assert_eq!(fr.unsaved(), "Pas enregistré");
        assert_eq!(en.unsaved(), "Not saved");
        assert_eq!(fr.placeholder(), "Nouvelle tâche…");
        assert_eq!(en.nothing(), "Nothing to do.");
        assert_eq!(fr.count(3), "À faire : 3 tâches");
    }
}
