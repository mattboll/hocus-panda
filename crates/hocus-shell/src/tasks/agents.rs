//! Other hands on the user's tasks (#1015, spec #1003 §5 and §6;
//! docs/design/mcp.md "Tasks"): an agent's asks through `hocus mcp`,
//! their right checked and shown by the compositor, done here on the
//! day's tasks' account, and what they leave on the lines for the session.
//!
//! Each ask is answered at once (`ToCompositor::AgentTasks`), but two: an
//! addition, answered once its card is made (the first snapshot whose
//! worker took its change and holds it pending no more), and a change
//! while the user holds the list (a drag), done once they let go. What an
//! agent touched wears a violet tint for [`TINT`]; what it added carries
//! its mark (its initial) for the session; what it ticked fills its box in
//! violet. Nothing of this is written to the card.

use std::{
    collections::{HashMap, HashSet},
    sync::{Mutex, Once, PoisonError},
    time::{Duration, Instant},
};

use hocus_day::{
    Change, ChangeId, Snapshot,
    model::{Edit, NOTE_BY, NOTES_READ, NewCard, Task, TaskId},
};
use hocus_link::{TaskBefore, TaskColumn, TaskDue, TaskTo, TasksAnswer, TasksAsk, ToCompositor};
use jiff::Timestamp;
use serde_json::{Value, json};

use super::Key;

/// How long the lines an agent touched are tinted.
pub const TINT: Duration = Duration::from_secs(2);
/// A change held while the user holds the list is dropped past this: the
/// compositor stopped waiting for it.
const HELD_AT_MOST: Duration = Duration::from_secs(7);

/// An agent's mark on a task it added, for the session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mark {
    pub agent: String,
    /// The clock's time it was added (`10:42`).
    pub at: String,
}

impl Mark {
    /// Its initial, on violet.
    pub fn initial(&self) -> String {
        self.agent
            .chars()
            .find(|c| c.is_alphanumeric())
            .map(|c| c.to_uppercase().collect())
            .unwrap_or_default()
    }
}

/// An addition waiting for its card.
struct Adding {
    token: u64,
    agent: String,
    change: ChangeId,
    title: String,
    project: Option<String>,
    /// The cards there were: the new one is not among them.
    known: HashSet<TaskId>,
}

#[derive(Default)]
struct Others {
    marks: HashMap<TaskId, Mark>,
    tints: HashMap<TaskId, Instant>,
    violet: HashSet<TaskId>,
    adding: Vec<Adding>,
    /// Asks waiting for the user to let go, and since when.
    held: Vec<(u64, String, TasksAsk, Instant)>,
}

static OTHERS: Mutex<Option<Others>> = Mutex::new(None);
static FOLLOWED: Once = Once::new();

fn others<T>(with: impl FnOnce(&mut Others) -> T) -> T {
    let mut others = OTHERS.lock().unwrap_or_else(PoisonError::into_inner);
    with(others.get_or_insert_with(Others::default))
}

/// The mark of an agent on task `key`, if one added it.
pub fn mark(key: &Key) -> Option<Mark> {
    let Key::Task(id) = key else {
        return None;
    };
    others(|o| o.marks.get(id).cloned())
}

/// The agent working on a task (#1016, spec #1003 §4.2), as its line
/// shows it: its panda in its mood, "Claude · au travail"; a click on the
/// panda goes to the agent's window.
#[derive(Debug, Clone, PartialEq)]
pub struct OnIt {
    pub id: u64,
    /// Its tool's short name ("Claude"), else its own.
    pub who: String,
    /// Its own name: its folder.
    pub name: String,
    /// The compositor's word for its state, and as its row looks.
    pub state: String,
    pub look: crate::agents::Look,
    /// Its panda: it arrives with its hop the first time it shows on the
    /// task, plays its mood as it changes, then holds still.
    pub panda: crate::pandas::Played,
}

impl OnIt {
    /// "Claude · au travail".
    pub fn said(&self, lang: hocus_words::Lang) -> String {
        format!("{} · {}", self.who, super::mood_word(lang, &self.state))
    }
}

/// An agent's panda on a task drops into its place from this high, in
/// drawing units: one panda's height.
const DROP: f32 = 120.0;

/// The tasks agents hold, as the compositor last said (#1016); `None`
/// until it first says.
static HELD: Mutex<Option<HashSet<String>>> = Mutex::new(None);

/// The compositor says which tasks agents hold (#1016, spec #1003 §4.2):
/// one newly taken (claimed, given, launched) goes to the "En cours"
/// column, one let go (released, a claim undone, another taken) comes
/// back, when the tasks' account has that column ("Aucune": nothing
/// moves). The first word after the shell starts moves those held that
/// are not there yet, and brings none back.
pub fn held(held: Vec<String>) {
    let now: HashSet<String> = held.into_iter().collect();
    let was = HELD
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .replace(now.clone());
    let day = crate::day::snapshot();
    let Some(s) = day.tasks().filter(|s| s.doing.is_some()) else {
        return;
    };
    let open = |task: &TaskId| s.tasks.iter().any(|t| t.id == *task);
    for id in &now {
        let task = TaskId::new(id.as_str());
        if was.as_ref().is_none_or(|w| !w.contains(id)) && open(&task) && !s.is_doing(&task) {
            tracing::info!(task = id, "a task taken: to \"En cours\"");
            crate::day::change(Change::Start { task });
        }
    }
    // Sent even while its start is not seen yet: the worker drops both
    // when neither went, and leaves a task not in "En cours" where it is.
    for id in was.iter().flat_map(|w| w.difference(&now)) {
        let task = TaskId::new(id.as_str());
        if open(&task) {
            tracing::info!(task = id, "a task let go: back from \"En cours\"");
            crate::day::change(Change::Stop { task });
        }
    }
}

/// The pandas on the tasks' lines, by task and agent: its mood and its
/// rig, shared by the bar and the popover.
static PANDAS: Mutex<Vec<OnTask>> = Mutex::new(Vec::new());

/// A panda on a task: the task's id and its agent's, its mood, its rig.
type OnTask = ((String, u64), crate::pandas::Mood, crate::pandas::Played);

/// The agent on task `key`, if one works on it.
pub fn on_it(key: &Key) -> Option<OnIt> {
    let Key::Task(id) = key else {
        return None;
    };
    let agent = crate::agents::on_task(&id.0)?;
    let look = crate::agents::Look::of(&agent.state);
    let mood = crate::pandas::mood(look);
    let at = (id.0.clone(), agent.id);
    let mut pandas = PANDAS.lock().unwrap_or_else(PoisonError::into_inner);
    let panda = match pandas.iter_mut().find(|(k, ..)| *k == at) {
        Some((_, m, panda)) if *m == mood => panda.clone(),
        Some((_, m, panda)) => {
            // A new mood plays once, as in the agents' group.
            let mut actor = hocus_pandas::rig::Actor::still(mood);
            if crate::pandas::lively() {
                actor.replay();
            }
            *m = mood;
            *panda = crate::pandas::Played::new(actor, Instant::now());
            panda.clone()
        }
        None => {
            let mut actor = hocus_pandas::rig::Actor::still(mood);
            if crate::pandas::lively() {
                actor.arrive(DROP);
            }
            tracing::debug!(task = id.0, agent = agent.id, "a panda arrives on a task");
            let panda = crate::pandas::Played::new(actor, Instant::now());
            pandas.push((at, mood, panda.clone()));
            panda
        }
    };
    Some(OnIt {
        id: agent.id,
        who: crate::agents::who(&agent),
        name: agent.name,
        state: agent.state,
        look,
        panda,
    })
}

/// The compositor said which agent works on which task, or an agent on
/// one changed: the pandas of links gone are let go, the lines drawn again.
pub fn on_tasks_changed(on_tasks: &[(u64, String)]) {
    PANDAS
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .retain(|((task, agent), ..)| on_tasks.iter().any(|(a, t)| a == agent && t == task));
    super::wake();
}

/// An agent's tint on a line it touched (spec §6.3): full as the change
/// lands, fading over [`TINT`]; a step with reduced motion (spec §1).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Tint {
    since: Instant,
    fades: bool,
}

impl Tint {
    /// How much of it shows at `now`, 0 to 1.
    pub fn value(&self, now: Instant) -> f32 {
        let t = now.saturating_duration_since(self.since).as_secs_f32() / TINT.as_secs_f32();
        match (t >= 1.0, self.fades) {
            (true, _) => 0.0,
            (false, true) => 1.0 - t,
            (false, false) => 1.0,
        }
    }

    /// Whether it changes at `now`: what draws it asks for frames.
    pub fn goes(&self, now: Instant) -> bool {
        self.fades && now < self.since + TINT
    }
}

/// Task `key`'s tint, while it wears one.
pub fn tint(key: &Key) -> Option<Tint> {
    let Key::Task(id) = key else {
        return None;
    };
    let since = others(|o| o.tints.get(id).copied()).filter(|at| at.elapsed() < TINT)?;
    Some(Tint {
        since,
        fades: super::motion(),
    })
}

/// Whether an agent ticked task `key`: its box violet.
pub fn violet(key: &Key) -> bool {
    let Key::Task(id) = key else {
        return false;
    };
    others(|o| o.violet.contains(id))
}

fn tell(token: u64, answer: TasksAnswer) {
    crate::popover::tell(ToCompositor::AgentTasks { token, answer });
}

fn refused(why: impl Into<String>) -> Option<TasksAnswer> {
    Some(TasksAnswer::Refused(why.into()))
}

/// Agent `agent`'s ask `token`.
pub fn ask(token: u64, agent: String, ask: TasksAsk) {
    FOLLOWED.call_once(|| {
        crate::day::on_change(|| {
            settle();
            true
        });
    });
    let changes = !matches!(ask, TasksAsk::List { .. } | TasksAsk::Get { .. });
    if changes && super::held() {
        tracing::debug!(token, "an agent's change waits for the user to let go");
        others(|o| o.held.push((token, agent, ask, Instant::now())));
        return;
    }
    match answer_of(token, &agent, ask) {
        Some(answer) => tell(token, answer),
        // An addition: its card may have been made, on the day's thread,
        // before it was kept here, with no change of the day to come.
        None => settle(),
    }
}

/// What waited for the user is done, if they let go of the list (a
/// drop, a rename ended, a menu closed).
pub fn let_go_if_free() {
    if others(|o| !o.held.is_empty()) && !super::held() {
        let_go();
    }
}

/// The user let go of the list: what waited is done.
fn let_go() {
    let held = others(|o| std::mem::take(&mut o.held));
    for (token, agent, ask, since) in held {
        if since.elapsed() > HELD_AT_MOST {
            continue;
        }
        match answer_of(token, &agent, ask) {
            Some(answer) => tell(token, answer),
            None => settle(),
        }
    }
}

/// A task as an agent reads it; `server` the Planka server its card's
/// page is on, if it has one.
fn said(
    task: &Task,
    position: Option<usize>,
    projects: &[String],
    whole: bool,
    server: Option<&str>,
) -> Value {
    let mut said = json!({
        "id": task.id.0,
        "title": task.title,
        "due": task.due.map(|d| d.to_string()),
        "project": task.project_in(projects),
    });
    if let Some(p) = position {
        said["position"] = json!(p + 1);
    }
    // The latest note in a list, the last read whole (#1016).
    let note = |n: &hocus_day::model::Note| json!({ "text": n.text, "at": n.at.to_string() });
    if whole {
        said["description"] = json!(task.description);
        said["notes"] = task.notes.iter().take(NOTES_READ).map(note).collect();
    } else if let Some(latest) = task.notes.first() {
        said["note"] = note(latest);
    }
    // Its card's own page, when the source has one (Planka's).
    if let Some(server) = server {
        said["url"] = json!(super::card_page(server, &task.id));
    }
    said
}

fn no_task(id: &str) -> Option<TasksAnswer> {
    refused(format!(
        "no task {id:?} to do: list_tasks says which there are"
    ))
}

fn at(ms: i64) -> Option<Timestamp> {
    Timestamp::from_millisecond(ms).ok()
}

/// The answer to an ask now; none when it waits for a card.
fn answer_of(token: u64, agent: &str, ask: TasksAsk) -> Option<TasksAnswer> {
    let day = crate::day::snapshot();
    let Some(s) = day.tasks() else {
        return refused("the user has no tasks' list: they set one in Settings › Day");
    };
    let projects = super::projects();
    let caps = s.caps;
    let open = |id: &str| s.tasks.iter().position(|t| t.id.0 == id);
    let done = |value: Value, task: &Task, before: TaskBefore| {
        touched(&task.id);
        Some(TasksAnswer::Done {
            value: value.to_string(),
            count: 1,
            project: task.project_in(&projects).map(str::to_owned),
            task: Some(task.id.0.clone()),
            title: Some(task.title.clone()),
            before: vec![before],
        })
    };
    match ask {
        TasksAsk::List {
            project,
            column,
            due_before,
            limit,
        } => {
            // "En cours"'s are the open tasks' first (#1016).
            let doing = s.doing_count();
            let cards: &[Task] = match column.unwrap_or(TaskColumn::Todo) {
                TaskColumn::Todo => &s.tasks[doing..],
                TaskColumn::Doing => &s.tasks[..doing],
                TaskColumn::Done => &s.done,
            };
            let server = super::card_server();
            let listed: Vec<Value> = cards
                .iter()
                .enumerate()
                .filter(|(_, t)| match project.as_deref() {
                    None => true,
                    Some("") => t.project_in(&projects).is_none(),
                    Some(name) => t.has_label(name),
                })
                .filter(|(_, t)| {
                    due_before.is_none_or(|ms| t.due.is_some_and(|d| d.as_millisecond() < ms))
                })
                .take(limit as usize)
                .map(|(i, t)| said(t, Some(i), &projects, false, server.as_deref()))
                .collect();
            tracing::info!(count = listed.len(), "an agent reads the tasks");
            Some(TasksAnswer::Done {
                count: listed.len() as u32,
                value: json!({ "tasks": listed }).to_string(),
                project: None,
                task: None,
                title: None,
                before: Vec::new(),
            })
        }
        TasksAsk::Get { id } => {
            let (task, position) = match open(&id) {
                Some(i) => (&s.tasks[i], Some(i)),
                None => match s.done.iter().find(|t| t.id.0 == id) {
                    Some(t) => (t, None),
                    None => return refused(format!("no task {id:?}")),
                },
            };
            Some(TasksAnswer::Done {
                value: json!({ "task": said(task, position, &projects, true, super::card_server().as_deref()) }).to_string(),
                count: 1,
                project: None,
                task: None,
                title: None,
                before: Vec::new(),
            })
        }
        TasksAsk::Add {
            title,
            description,
            due,
            project,
            top,
        } => {
            if !caps.add {
                return refused("the user's tasks' list takes no additions");
            }
            let card = NewCard {
                title: title.clone(),
                due: due.and_then(at),
                description: description.unwrap_or_default(),
                bottom: !top,
            };
            let known = s
                .tasks
                .iter()
                .chain(&s.done)
                .map(|t| t.id.clone())
                .collect();
            let Some(change) = crate::day::change(Change::Add {
                card,
                project: project.clone(),
            }) else {
                return refused("the user's tasks' list takes no change now");
            };
            others(|o| {
                o.adding.push(Adding {
                    token,
                    agent: agent.to_owned(),
                    change,
                    title,
                    project,
                    known,
                });
            });
            None
        }
        // A claim or a release changes no card here: the compositor keeps
        // the link, once the task is there, and says the tasks held
        // ([`held`]), which moves it to "En cours" and back.
        TasksAsk::Claim { id } | TasksAsk::Release { id } => {
            let Some(i) = open(&id) else {
                return no_task(&id);
            };
            let task = &s.tasks[i];
            touched(&task.id);
            Some(TasksAnswer::Done {
                value: json!({ "task": said(task, Some(i), &projects, false, super::card_server().as_deref()) }).to_string(),
                count: 1,
                project: task.project_in(&projects).map(str::to_owned),
                task: Some(task.id.0.clone()),
                title: Some(task.title.clone()),
                before: Vec::new(),
            })
        }
        // A line under the agent's name, never undone (spec #1003 §6 7).
        TasksAsk::Note { id, text } => {
            let Some(task) = s.tasks.iter().chain(&s.done).find(|t| t.id.0 == id) else {
                return no_task(&id);
            };
            if !caps.note {
                return refused("the user's tasks' list takes no notes");
            }
            let text = format!("{agent}{NOTE_BY}{text}");
            let noted = crate::day::change(Change::Note {
                task: task.id.clone(),
                text: text.clone(),
            });
            if noted.is_none() {
                return refused("the user's tasks' list takes no change now");
            }
            let at = crate::notifications::wall().timestamp();
            touched(&task.id);
            Some(TasksAnswer::Done {
                value: json!({ "note": { "text": text, "at": at.to_string() } }).to_string(),
                count: 1,
                project: task.project_in(&projects).map(str::to_owned),
                task: Some(task.id.0.clone()),
                title: Some(task.title.clone()),
                before: Vec::new(),
            })
        }
        TasksAsk::Tick { id } => {
            let Some(i) = open(&id) else {
                return no_task(&id);
            };
            if !caps.tick {
                return refused("the user's tasks' list takes no ticks");
            }
            let task = &s.tasks[i];
            // Ticked as the user ticks, its box violet.
            others(|o| o.violet.insert(task.id.clone()));
            // Not "ticked" unless it was: its line closing, or not shown.
            if !super::toggle(&Key::Task(task.id.clone())) {
                others(|o| o.violet.remove(&task.id));
                return refused(format!("task {id:?} cannot be ticked now"));
            }
            done(
                json!({ "ticked": id }),
                task,
                TaskBefore::Ticked { id: id.clone() },
            )
        }
        TasksAsk::Untick { id } => {
            let Some(task) = s.done.iter().find(|t| t.id.0 == id) else {
                return refused(format!(
                    "no task {id:?} done: list_tasks with column \"done\" says which there are"
                ));
            };
            crate::day::change(Change::Untick {
                task: task.id.clone(),
            });
            done(
                json!({ "unticked": id }),
                task,
                TaskBefore::Unticked { id: id.clone() },
            )
        }
        TasksAsk::Move { id, to } => {
            let Some(i) = open(&id) else {
                return no_task(&id);
            };
            if !caps.order {
                return refused("the user's tasks' list keeps no order");
            }
            let task = &s.tasks[i];
            let others: Vec<&Task> = s.tasks.iter().filter(|t| t.id.0 != id).collect();
            let after = match &to {
                TaskTo::Top => None,
                TaskTo::Bottom => others.last().map(|t| t.id.clone()),
                TaskTo::After(after) => match others.iter().find(|t| t.id.0 == *after) {
                    Some(t) => Some(t.id.clone()),
                    None => return no_task(after),
                },
            };
            let position = after
                .as_ref()
                .and_then(|a| others.iter().position(|t| t.id == *a))
                .map_or(1, |p| p + 2);
            let was = i.checked_sub(1).map(|p| s.tasks[p].id.0.clone());
            crate::day::change(Change::Move {
                task: task.id.clone(),
                after,
            });
            done(
                json!({ "position": position }),
                task,
                TaskBefore::Moved {
                    id: id.clone(),
                    after: was,
                },
            )
        }
        TasksAsk::Edit {
            id,
            title,
            description,
            due,
            project,
        } => {
            let Some(i) = open(&id) else {
                return no_task(&id);
            };
            let task = &s.tasks[i];
            if (title.is_some() && !caps.rename)
                || (due.is_some() && !caps.due)
                || (description.is_some() && !caps.description)
                || (project.is_some() && !caps.project)
            {
                return refused("the user's tasks' list cannot change that of a task");
            }
            let project = match project.as_deref() {
                None => None,
                Some("") => Some(None),
                Some(name) => {
                    let key = hocus_day::model::name_key(name);
                    match projects
                        .iter()
                        .find(|p| hocus_day::model::name_key(p) == key)
                    {
                        Some(p) => Some(Some(p.clone())),
                        None => return refused(format!("no project {name:?}")),
                    }
                }
            };
            let was_project = task.project_in(&projects).map(str::to_owned);
            let due_said = |d: Option<Timestamp>| d.map(|d| d.to_string());
            let mut before = json!({});
            let mut after = json!({});
            let edit = Edit {
                title: title.clone(),
                due: due.map(|d| match d {
                    TaskDue::Off => None,
                    TaskDue::At(ms) => at(ms),
                }),
                description: description.clone(),
            };
            if let Some(t) = &edit.title {
                before["title"] = json!(task.title);
                after["title"] = json!(t);
            }
            if let Some(d) = &edit.due {
                before["due"] = json!(due_said(task.due));
                after["due"] = json!(due_said(*d));
            }
            if let Some(d) = &edit.description {
                before["description"] = json!(task.description);
                after["description"] = json!(d);
            }
            if let Some(p) = &project {
                before["project"] = json!(was_project);
                after["project"] = json!(p);
            }
            if edit != Edit::default() {
                crate::day::change(Change::Edit {
                    task: task.id.clone(),
                    edit: edit.clone(),
                });
            }
            if let Some(p) = &project {
                crate::day::change(Change::Project {
                    task: task.id.clone(),
                    project: p.clone(),
                    was: was_project.clone(),
                });
            }
            let undo = TaskBefore::Edited {
                id: id.clone(),
                title: edit.title.is_some().then(|| task.title.clone()),
                description: edit.description.is_some().then(|| task.description.clone()),
                due: edit.due.is_some().then(|| match task.due {
                    Some(d) => TaskDue::At(d.as_millisecond()),
                    None => TaskDue::Off,
                }),
                project: project
                    .is_some()
                    .then(|| was_project.clone().unwrap_or_default()),
            };
            done(json!({ "before": before, "after": after }), task, undo)
        }
    }
}

/// Task `id` touched by an agent: tinted, and drawn again as the tint
/// goes.
fn touched(id: &TaskId) {
    others(|o| o.tints.insert(id.clone(), Instant::now()));
    super::wake();
    // Faded by the views' own frames (none with reduced motion, where
    // it is a step); they draw again once it is over, whichever.
    let spawned = std::thread::Builder::new()
        .name("tasks-tint".into())
        .spawn(|| {
            std::thread::sleep(TINT);
            super::wake();
        });
    if let Err(err) = spawned {
        tracing::warn!(%err, "the tint of an agent's task does not go");
    }
}

/// The day changed, or an addition was asked: the additions whose card
/// is made are answered, each once (taken from the list under its lock,
/// whichever thread settles). An addition is over once the tasks' worker
/// took it and it is no longer pending: a snapshot from before it took
/// it does not list it either (#1027).
fn settle() {
    let day = crate::day::snapshot();
    let Some(s) = day.tasks() else {
        return;
    };
    let over =
        |a: &Adding| s.taken >= Some(a.change) && !s.pending.iter().any(|p| p.id == a.change);
    let ready: Vec<(Adding, Option<Task>)> = others(|o| {
        let (gone, kept): (Vec<Adding>, Vec<Adding>) =
            std::mem::take(&mut o.adding).into_iter().partition(over);
        o.adding = kept;
        gone.into_iter()
            .map(|a| {
                let made = made_of(s, &a);
                (a, made)
            })
            .collect()
    });
    let projects = super::projects();
    for (adding, made) in ready {
        let answer = match made {
            Some(task) => {
                let position = s.tasks.iter().position(|t| t.id == task.id);
                others(|o| {
                    o.marks.insert(
                        task.id.clone(),
                        Mark {
                            agent: adding.agent.clone(),
                            at: crate::notifications::wall().strftime("%H:%M").to_string(),
                        },
                    )
                });
                touched(&task.id);
                TasksAnswer::Done {
                    value: json!({ "task": said(&task, position, &projects, false, super::card_server().as_deref()) }).to_string(),
                    count: 1,
                    project: adding.project.clone(),
                    task: Some(task.id.0.clone()),
                    title: Some(task.title.clone()),
                    before: vec![TaskBefore::Added {
                        id: task.id.0.clone(),
                        title: task.title.clone(),
                    }],
                }
            }
            None => match s.dropped.iter().find(|p| p.id == adding.change) {
                Some(p) => TasksAnswer::Refused(format!(
                    "the user's tasks' list refused it: {:?}",
                    p.refused
                )),
                None => TasksAnswer::Refused("the task was not made".to_owned()),
            },
        };
        tell(adding.token, answer);
    }
}

/// The card an addition made: one of its title that was not there.
fn made_of(s: &Snapshot, adding: &Adding) -> Option<Task> {
    s.tasks
        .iter()
        .find(|t| t.title == adding.title && !adding.known.contains(&t.id))
        .cloned()
}

/// « Annuler » of an agent's changes, the latest first.
pub fn undo(befores: Vec<TaskBefore>) {
    let day = crate::day::snapshot();
    let Some(s) = day.tasks() else {
        return;
    };
    for before in befores.into_iter().rev() {
        let change = match before {
            TaskBefore::Added { id, title } => {
                // Not when the user changed it since.
                let task = s.tasks.iter().find(|t| t.id.0 == id && t.title == title);
                others(|o| o.marks.remove(&TaskId::new(&id)));
                task.map(|t| Change::Delete { task: t.id.clone() })
            }
            TaskBefore::Ticked { id } => {
                others(|o| o.violet.remove(&TaskId::new(&id)));
                Some(Change::Untick {
                    task: TaskId::new(id),
                })
            }
            TaskBefore::Unticked { id } => Some(Change::Tick {
                task: TaskId::new(id),
            }),
            TaskBefore::Moved { id, after } => Some(Change::Move {
                task: TaskId::new(id),
                after: after.map(TaskId::new),
            }),
            TaskBefore::Edited {
                id,
                title,
                description,
                due,
                project,
            } => {
                if let Some(project) = project {
                    let was = s
                        .tasks
                        .iter()
                        .find(|t| t.id.0 == id)
                        .and_then(|t| t.project_in(&super::projects()).map(str::to_owned));
                    crate::day::change(Change::Project {
                        task: TaskId::new(&id),
                        project: (!project.is_empty()).then_some(project),
                        was,
                    });
                }
                let edit = Edit {
                    title,
                    due: due.map(|d| match d {
                        TaskDue::Off => None,
                        TaskDue::At(ms) => at(ms),
                    }),
                    description,
                };
                (edit != Edit::default()).then(|| Change::Edit {
                    task: TaskId::new(id),
                    edit,
                })
            }
        };
        if let Some(change) = change {
            tracing::info!(?change, "an agent's change to the tasks undone");
            crate::day::change(change);
        }
    }
    super::wake();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_task_read_gives_its_cards_page_when_its_source_has_one() {
        let task = Task::new("42", "Relire la spec", 0.0);
        let planka = said(&task, Some(0), &[], false, Some("https://planka.example/"));
        assert_eq!(planka["url"], "https://planka.example/cards/42", "{planka}");
        assert_eq!(planka["position"], 1);
        let local = said(&task, Some(0), &[], false, None);
        assert!(local.get("url").is_none(), "{local}");
    }
}
