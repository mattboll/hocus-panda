//! The agents' group in the bar (bar.md §4 group 3; 4.0, 4.1, 4.6), last
//! of the bar's column, under the to-do list (`crate::column`): at its
//! head the secretary (§7 B), her ear in the moment's colour, "AGENTS" and
//! how many run over her line; a click on her opens her briefing, where
//! "Sources" is. Under her one row per agent (4.1): its panda, its name,
//! and what it is doing, in the order of what concerns the user first, at
//! most five (fewer on a short bar: they give way last) and a line for
//! the rest. Before any tool is plugged in, the card that proposes to plug in
//! the tools found; with the tools followed and no agent, "Aucun agent en
//! cours.". With no tool followed and none to propose, it does not show at
//! all (variant B). In the mini form, an item under the to-do item holds
//! her head, a badge with how many need the user and how many work (4.7).
//!
//! The compositor owns the agents and the tools: it says which tools are
//! there and what each is (`agent-tools`), and which agents run
//! (`agents`), as the shell connects and when they change. The link keeps
//! them here without a message, lays the group out (its text measured
//! once), resizes its surface if its height changed and wakes it
//! ([`draw`]); an open briefing, Sources or consent popover draws again
//! for them. A working agent's minutes, and the briefing's, go on with the
//! clock's minute ([`minute`]): nothing draws for them in between.

pub mod draw;
pub mod peek;
pub mod trip;

use hocus_words::shell::agents as txt;
use std::sync::{
    Mutex, PoisonError,
    atomic::{AtomicBool, AtomicU32, Ordering},
};

use hocus_link::{AGENTS_NAMESPACE, AgentNews, AgentShown, AgentTool, Note, ToolState};
use iced::{Color, Font, Point, Rectangle, Size};

use crate::theme::Ink;
use crate::{
    clock::time::Lang,
    levels::draw::{LINE, MANROPE, MANROPE_BOLD, rgb},
    popover::{self, Item, kit::MANROPE_SEMIBOLD},
};

/// A tool that hooks plug in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Tool {
    ClaudeCode,
    Codex,
}

impl Tool {
    pub const ALL: [Self; 2] = [Self::ClaudeCode, Self::Codex];

    /// The compositor's word for it.
    pub const fn word(self) -> &'static str {
        match self {
            Self::ClaudeCode => "claude-code",
            Self::Codex => "codex",
        }
    }

    pub const fn title(self) -> &'static str {
        match self {
            Self::ClaudeCode => "Claude Code",
            Self::Codex => "Codex",
        }
    }

    /// Its mark: a letter on its colour (the mockup's).
    pub const fn mark(self) -> (&'static str, Color) {
        match self {
            Self::ClaudeCode => ("C", rgb(0xE8A87C)),
            Self::Codex => ("X", rgb(0xA9B2C2)),
        }
    }
}

/// herdr's mark.
pub const HERDR_MARK: (&str, Color) = ("H", rgb(0x8FB3FF));
/// A mark's letter.
// On the tools' marks, their own colours in both themes (#1046 §5).
pub const MARK_INK: Ink = Ink::Fixed(rgb(0x0B1020));

/// The tools and the agents as last said.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Said {
    pub tools: Vec<AgentTool>,
    pub agents: Vec<AgentShown>,
    /// The agents acting on the desktop through `hocus mcp`
    /// (docs/design/mcp.md), as rows of their own ([`crate::mcp`]).
    pub mcp: Vec<AgentShown>,
    /// The task each agent works on, by its id (#1016).
    pub on_tasks: Vec<(u64, String)>,
}

impl Said {
    /// Every agent with a row: the tools' and herdr's, then the MCP ones.
    /// An agent on a task the day lists is named by the task, instead of
    /// its folder (spec #1003 §4.2).
    pub fn all(&self) -> Vec<AgentShown> {
        let day = (!self.on_tasks.is_empty()).then(crate::day::snapshot);
        let title = |id: u64| {
            let (_, task) = self.on_tasks.iter().find(|(a, _)| *a == id)?;
            let tasks = day.as_ref()?.tasks()?;
            tasks
                .tasks
                .iter()
                .chain(&tasks.done)
                .find(|t| t.id.0 == *task)
                .map(|t| t.title.clone())
        };
        self.agents
            .iter()
            .chain(&self.mcp)
            .map(|a| match title(a.id) {
                Some(name) => AgentShown { name, ..a.clone() },
                None => a.clone(),
            })
            .collect()
    }

    /// `tool`'s state, absent when not said.
    pub fn state(&self, tool: &str) -> ToolState {
        self.tools
            .iter()
            .find(|t| t.tool == tool)
            .map_or(ToolState::Absent, |t| t.state)
    }

    /// The file plugging `tool` in changes, as the user knows it.
    pub fn file(&self, tool: Tool) -> String {
        self.tools
            .iter()
            .find(|t| t.tool == tool.word())
            .map(|t| t.file.clone())
            .unwrap_or_default()
    }

    /// What the group shows at `now` (microseconds of `CLOCK_MONOTONIC`,
    /// the agents' `since`'s clock).
    pub fn shows(&self, now: u64) -> Shows {
        let to_plug: Vec<Tool> = Tool::ALL
            .into_iter()
            .filter(|t| self.state(t.word()) == ToolState::Found)
            .collect();
        let mut followed: Vec<&'static str> = Tool::ALL
            .into_iter()
            .filter(|t| self.state(t.word()).followed())
            .map(Tool::title)
            .collect();
        if self.state("herdr").followed() {
            followed.push("herdr");
        }
        let all = self.all();
        match (
            // An MCP agent's row shows over the card.
            to_plug.is_empty() || !self.mcp.is_empty(),
            followed.is_empty(),
            all.is_empty(),
        ) {
            (false, _, _) => Shows::Card(to_plug),
            (true, true, true) => Shows::Hidden,
            (true, false, true) => Shows::Idle(followed),
            (true, _, false) => Shows::Lines(Lines::of_at_most_keeping(
                &all,
                now,
                rows_that_fit(&looks(&all), rows_room()),
                trip::kept(),
            )),
        }
    }
}

/// What an agent's row says (4.1), from its state.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Look {
    /// It waits for the user: "t'attend", amber.
    Waiting,
    /// It failed: "bloqué", orange.
    Stuck,
    /// It finished and the user has not seen it yet: "à voir", green;
    /// "au vert" when its tests all passed (#810).
    ToSee,
    /// It has good news (#809, `hocus celebrate`): a card, violet, saying
    /// why, for as long as the compositor says it.
    News,
    /// It works: for how long.
    Working,
    /// Finished and seen, and something it started still runs (#831): "en
    /// fond", a blue dot; it will come back by itself.
    Background,
    /// Idle, or finished and seen: "repos", its panda asleep.
    Resting,
}

impl Look {
    /// Whether its row is a card with what the agent asks or why it failed
    /// (#649): waiting or stuck.
    pub fn carded(self) -> bool {
        matches!(self, Self::Waiting | Self::Stuck | Self::News)
    }

    /// Whether its row says it with a 9 px dot in place of its word, the
    /// word on hover (#831): the calm rows, to see, in the background,
    /// resting.
    pub fn dotted(self) -> bool {
        matches!(self, Self::ToSee | Self::Background | Self::Resting)
    }

    /// An agent's row's: its good news's while said, else its state's.
    pub fn of_agent(agent: &AgentShown) -> Self {
        match agent.news {
            Some(AgentNews::Good { .. }) => Self::News,
            _ => Self::of(&agent.state),
        }
    }

    /// The compositor's word for the state (bar.md §10, `hocus-link`).
    pub fn of(state: &str) -> Self {
        match state {
            "waiting" => Self::Waiting,
            "failed" => Self::Stuck,
            "done" => Self::ToSee,
            "working" => Self::Working,
            "background" => Self::Background,
            _ => Self::Resting,
        }
    }
}

/// The rows shown, at most.
pub const MOST_ROWS: usize = 5;

/// How long an agent has worked, as its row says it: "12 min", "1 h 05"
/// from an hour.
fn minutes(minutes: u64) -> String {
    if minutes >= 60 {
        format!("{}\u{a0}h\u{a0}{:02}", minutes / 60, minutes % 60)
    } else {
        format!("{minutes}\u{a0}min")
    }
}

/// A row's height: a card for a waiting or stuck agent (#649).
pub fn row_height(look: Look) -> f32 {
    if look.carded() { CARD } else { AGENT_ROW }
}

/// How many of the rows of `looks` (in their order) show in `room` px
/// (the group's whole height): all of them, five at most, when they fit,
/// else as many as fit over "+ N", none at the least (the header and
/// "+ N" alone).
pub fn rows_that_fit(looks: &[Look], room: f32) -> usize {
    let head = HEADER + GAP;
    let all = looks.len().min(MOST_ROWS);
    let more = if looks.len() > all { MORE } else { 0.0 };
    let tall = |n: usize| looks[..n].iter().map(|l| row_height(*l)).sum::<f32>();
    if head + tall(all) + more <= room {
        return MOST_ROWS;
    }
    (0..=all)
        .rev()
        .find(|&n| head + tall(n) + MORE <= room)
        .unwrap_or(0)
}

/// `agents` in their rows' order: waiting (the longest first), stuck, to
/// see, working, in the background, resting, in the order they came
/// otherwise.
fn ordered(agents: &[AgentShown]) -> Vec<(Look, &AgentShown)> {
    let mut ordered: Vec<(Look, &AgentShown)> =
        agents.iter().map(|a| (Look::of_agent(a), a)).collect();
    ordered.sort_by_key(|(look, a)| {
        let waited = if *look == Look::Waiting { a.since } else { 0 };
        (*look, waited, a.id)
    });
    ordered
}

/// The looks of `agents`' rows, in their order.
pub fn looks(agents: &[AgentShown]) -> Vec<Look> {
    ordered(agents).into_iter().map(|(look, _)| look).collect()
}

/// The room the bar's column leaves the group's rows, as last measured
/// (`draw::fit_rows`): unbounded until a bar measured it.
static ROWS_ROOM: AtomicU32 = AtomicU32::new(f32::INFINITY.to_bits());

pub fn rows_room() -> f32 {
    f32::from_bits(ROWS_ROOM.load(Ordering::Relaxed))
}

/// The rows' room is `room` now: whether that changes how many rows the
/// agents running now show.
pub fn set_rows_room(room: f32) -> bool {
    let before = f32::from_bits(ROWS_ROOM.swap(room.to_bits(), Ordering::Relaxed));
    let looks = looks(&said().all());
    rows_that_fit(&looks, before) != rows_that_fit(&looks, room)
}

/// How many rows the agents running now show at most.
pub fn rows_shown() -> usize {
    rows_that_fit(&looks(&said().all()), rows_room())
}

/// The agents' rows, as the group shows them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Lines {
    /// How many agents run, in the header.
    pub total: usize,
    /// The rows shown, from the top.
    pub rows: Vec<Line>,
    /// How many are not shown, and whether they all rest.
    pub hidden: usize,
    pub hidden_rest: bool,
}

/// An agent's row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Line {
    pub id: u64,
    pub look: Look,
    pub name: String,
    /// How long it has worked, whole minutes (working only).
    pub minutes: u64,
    /// What it asks for, or why it failed (its card says it, #649); its
    /// good news (#809).
    pub note: Option<Note>,
    /// Its tests all passed as it finished (#810).
    pub green: bool,
}

impl Lines {
    /// `agents` in their rows' order at `now`: waiting (the longest first),
    /// stuck, to see, working, resting, in the order they came otherwise;
    /// the first five shown.
    #[cfg(test)]
    pub fn of(agents: &[AgentShown], now: u64) -> Self {
        Self::of_at_most(agents, now, MOST_ROWS)
    }

    /// The same, the first `most` shown.
    pub fn of_at_most(agents: &[AgentShown], now: u64, most: usize) -> Self {
        Self::of_at_most_keeping(agents, now, most, None)
    }

    /// The same, agent `kept`'s row shown even when it would be under
    /// "+ N": its panda is out of the bar and back (#1038), the last row
    /// shown going under "+ N" meanwhile.
    pub fn of_at_most_keeping(
        agents: &[AgentShown],
        now: u64,
        most: usize,
        kept: Option<u64>,
    ) -> Self {
        let mut ordered = ordered(agents);
        let cut = ordered.len().min(most);
        if let Some(at) = kept.and_then(|id| ordered.iter().position(|(_, a)| a.id == id))
            && at >= cut
            && cut > 0
        {
            let row = ordered.remove(at);
            ordered.insert(cut - 1, row);
        }
        let hidden = &ordered[cut..];
        Self {
            total: agents.len(),
            hidden: hidden.len(),
            hidden_rest: hidden.iter().all(|(look, _)| *look == Look::Resting),
            rows: ordered
                .iter()
                .take(most)
                .map(|(look, a)| Line {
                    id: a.id,
                    look: *look,
                    name: a.name.clone(),
                    minutes: match look {
                        Look::Working => now.saturating_sub(a.since) / 60_000_000,
                        _ => 0,
                    },
                    note: match (&a.news, look) {
                        (Some(AgentNews::Good { why }), Look::News) => Note::says(why),
                        _ => a.note.clone().filter(|_| look.carded()),
                    },
                    green: matches!(a.news, Some(AgentNews::TestsPassed { .. })),
                })
                .collect(),
        }
    }
}

/// The secretary's mood (§7 B): what her ear and her line say. Someone
/// waiting comes first, as in the halo.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Mood {
    /// Nothing waits, nothing is stuck: green.
    Calm,
    /// An agent waits for the user: amber.
    Waiting,
    /// An agent failed: orange.
    Stuck,
}

/// What the secretary knows (4.6): who waits (the longest first), who is
/// stuck, who finished and is not seen yet, each with since when and what
/// its tool said; who works and who rests (the mini form's briefing lists
/// them, 4.7; the full form's counts them).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Brief {
    pub waiting: Vec<Entry>,
    pub stuck: Vec<Entry>,
    pub to_see: Vec<Entry>,
    pub working: Vec<Entry>,
    pub resting: Vec<Entry>,
}

/// An agent in the briefing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub id: u64,
    pub name: String,
    /// Since when, microseconds of `CLOCK_MONOTONIC`.
    pub since: u64,
    pub note: Option<Note>,
}

impl Brief {
    /// `agents` as the secretary sees them, in their rows' order.
    pub fn of(agents: &[AgentShown]) -> Self {
        let mut brief = Self::default();
        for (_, a) in ordered(agents) {
            // Good news needs nothing of the user: its agent as its state
            // says.
            let look = Look::of(&a.state);
            let entry = || Entry {
                id: a.id,
                name: a.name.clone(),
                since: a.since,
                note: a.note.clone(),
            };
            match look {
                Look::Waiting => brief.waiting.push(entry()),
                Look::Stuck => brief.stuck.push(entry()),
                Look::ToSee => brief.to_see.push(entry()),
                Look::Working => brief.working.push(entry()),
                // Calm, needing nothing of the user (#831).
                Look::Background | Look::Resting | Look::News => brief.resting.push(entry()),
            }
        }
        brief
    }

    pub fn mood(&self) -> Mood {
        match (self.waiting.is_empty(), self.stuck.is_empty()) {
            (false, _) => Mood::Waiting,
            (true, false) => Mood::Stuck,
            (true, true) => Mood::Calm,
        }
    }

    /// How many agents need the user (waiting, stuck, to see): the mini
    /// form's badge (4.7).
    pub fn needs(&self) -> usize {
        self.waiting.len() + self.stuck.len() + self.to_see.len()
    }
}

/// Now, in microseconds of `CLOCK_MONOTONIC`: the clock of the agents'
/// `since`.
pub fn now_us() -> u64 {
    let clock = rustix::time::clock_gettime(rustix::time::ClockId::Monotonic);
    (clock.tv_sec as u64)
        .saturating_mul(1_000_000)
        .saturating_add(clock.tv_nsec as u64 / 1_000)
}

/// What the agents' group shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Shows {
    /// No tool followed, none to propose (variant B).
    Hidden,
    /// The card, for these tools found and not plugged in.
    Card(Vec<Tool>),
    /// No agent running: the tools followed.
    Idle(Vec<&'static str>),
    /// Agents run: a row for each (4.1).
    Lines(Lines),
}

static SAID: Mutex<Option<Said>> = Mutex::new(None);

/// The tools and agents as last said.
pub fn said() -> Said {
    SAID.lock()
        .unwrap_or_else(PoisonError::into_inner)
        .clone()
        .unwrap_or_default()
}

fn change(with: impl FnOnce(&mut Said)) {
    let words = Words::new(Lang::of_messages());
    let (before, after) = {
        let mut said = SAID.lock().unwrap_or_else(PoisonError::into_inner);
        let said = said.get_or_insert_with(Said::default);
        let before = said.clone();
        with(said);
        (before, said.clone())
    };
    if before == after {
        return;
    }
    // The tasks' lines wear their agents' pandas, in their moods.
    if before.on_tasks != after.on_tasks
        || (!after.on_tasks.is_empty()
            && (before.agents != after.agents || before.mcp != after.mcp))
    {
        crate::tasks::agents::on_tasks_changed(&after.on_tasks);
    }
    let shows = after.shows(now_us());
    let brief = Brief::of(&after.all());
    tracing::debug!(
        shows = %words.said(&shows),
        secretary = %words.line(&brief),
        mood = ?brief.mood(),
        mini = %words.mini(&shows, &brief),
        agents = after.agents.len(),
        "the agents group shows it"
    );
    draw::stale();
    popover::send(vec![popover::Effect::Wake(AGENTS_NAMESPACE)]);
    popover::changed(Item::Sources);
    popover::changed(Item::Secretary);
    for tool in Tool::ALL {
        popover::changed(Item::Plug(tool));
    }
}

/// The group laid out for what was last said, its text measured with the
/// shell's fonts (as it draws: they are loaded by then).
pub fn lay_out() -> Layout {
    let said = said();
    // Hidden (`[panel] agents`, 6.4): nothing, as with no tool followed.
    let shows = if crate::column::groups().agents {
        // The rows of those that left stay a moment, not counted.
        let kept = kept();
        let mut with = said.clone();
        with.agents.extend(kept.iter().cloned());
        let mut shows = with.shows(now_us());
        if let Shows::Lines(lines) = &mut shows {
            lines.total = lines.total.saturating_sub(kept.len());
        }
        shows
    } else {
        Shows::Hidden
    };
    let words = Words::new(Lang::of_messages());
    layout(
        &words,
        &shows,
        &Brief::of(&said.all()),
        crate::popover::kit::measure,
    )
}

/// The clock's minute changed: the working agents' minutes, if one shows
/// and they changed, are drawn again (only then: nothing draws for them in
/// between).
pub fn minute() {
    // The briefing's "since when", if it is open.
    popover::changed(Item::Secretary);
    let Some(laid) = draw::layout() else {
        return;
    };
    let Shows::Lines(before) = &laid.shows else {
        return;
    };
    if !before.rows.iter().any(|r| r.look == Look::Working) {
        return;
    }
    let now = said().shows(now_us());
    // Once for every bar's clock.
    static WOKEN: Mutex<Option<Shows>> = Mutex::new(None);
    let mut woken = WOKEN.lock().unwrap_or_else(PoisonError::into_inner);
    if now != laid.shows && woken.as_ref() != Some(&now) {
        let words = Words::new(Lang::of_messages());
        tracing::debug!(shows = %words.said(&now), "the agents' minutes go on");
        *woken = Some(now);
        draw::stale();
        popover::send(vec![popover::Effect::Wake(AGENTS_NAMESPACE)]);
    }
}

/// The group comes or goes (`[panel] agents`, 6.4): laid out again as it
/// next draws.
pub fn shown_changed() {
    draw::stale();
    popover::send(vec![popover::Effect::Wake(AGENTS_NAMESPACE)]);
}

/// Whether the rows show the agents' pandas, else a dot of their state's
/// colour (`[agents] pandas`, 6.16).
static PANDAS: AtomicBool = AtomicBool::new(true);

pub fn pandas() -> bool {
    PANDAS.load(Ordering::Relaxed)
}

/// The compositor says whether the rows show pandas: the group draws
/// again if that changed.
pub fn set_pandas(on: bool) {
    if PANDAS.swap(on, Ordering::Relaxed) != on {
        let rows = if on { "pandas" } else { "dots" };
        tracing::debug!(%rows, "the agents' rows show them");
        shown_changed();
    }
}

/// The compositor says the tools.
pub fn set_tools(tools: Vec<AgentTool>) {
    change(|said| said.tools = tools);
}

/// The compositor says the agents.
pub fn set_agents(agents: Vec<AgentShown>) {
    left(&agents);
    change(|said| said.agents = agents);
}

/// The compositor says which task each agent works on (#1016).
pub fn set_on_tasks(on_tasks: Vec<(u64, String)>) {
    tracing::debug!(agents = on_tasks.len(), "the agents' tasks");
    change(|said| said.on_tasks = on_tasks);
}

/// The agent working on task `task` (its id), as the compositor said it:
/// its own name (its folder), not the task's (spec #1003 §4.2).
pub fn on_task(task: &str) -> Option<AgentShown> {
    let said = SAID.lock().unwrap_or_else(PoisonError::into_inner);
    let said = said.as_ref()?;
    let (id, _) = said.on_tasks.iter().find(|(_, t)| t == task)?;
    said.agents
        .iter()
        .chain(&said.mcp)
        .find(|a| a.id == *id)
        .cloned()
}

/// Who an agent is in a few letters: its tool's short name ("Claude",
/// "Codex"), else its own name.
pub fn who(agent: &AgentShown) -> String {
    agent
        .source
        .split('+')
        .find_map(|s| match s {
            "claude-code" => Some("Claude"),
            "codex" => Some("Codex"),
            _ => None,
        })
        .map_or_else(|| agent.name.clone(), str::to_owned)
}

/// The halo's reminders of a waiting agent (§6, 5 min by default), as
/// the compositor says them: how many, and the latest's agent. Each bar's
/// group runs the wave over its pandas once for each.
static REMINDED: Mutex<(u64, u64)> = Mutex::new((0, 0));

/// The compositor says the halo reminded the user of waiting agent `id`.
pub fn reminded(id: u64) {
    {
        let mut reminded = REMINDED.lock().unwrap_or_else(PoisonError::into_inner);
        *reminded = (reminded.0 + 1, id);
    }
    tracing::debug!(id, "the halo reminds of a waiting agent");
    popover::send(vec![popover::Effect::Wake(AGENTS_NAMESPACE)]);
}

/// How many reminders came, and the latest's agent.
pub fn reminders() -> (u64, u64) {
    *REMINDED.lock().unwrap_or_else(PoisonError::into_inner)
}

/// How long the row of an agent that left stays, its panda leaving
/// (#946: it waves, bows, hops and falls out); then it folds.
pub const LEAVE: std::time::Duration = std::time::Duration::from_millis(2300);

/// The agents that left with a row shown, as last said, and since when:
/// their rows kept [`LEAVE`] while their pandas play it; none when the
/// pandas do not move or are not shown.
static LEFT: Mutex<Vec<(AgentShown, std::time::Instant)>> = Mutex::new(Vec::new());

/// The agents are now `agents`: those gone that had a row keep it a moment.
fn left(agents: &[AgentShown]) {
    let gone = |id: u64| !agents.iter().any(|a| a.id == id);
    let mut left = LEFT.lock().unwrap_or_else(PoisonError::into_inner);
    left.retain(|(a, _)| gone(a.id));
    if !(crate::pandas::lively() && pandas()) {
        left.clear();
        return;
    }
    let shown: Vec<u64> =
        draw::layout().map_or_else(Vec::new, |l| l.rows.iter().map(|r| r.id).collect());
    let now = std::time::Instant::now();
    for agent in said().agents {
        if gone(agent.id)
            && shown.contains(&agent.id)
            && !left.iter().any(|(a, _)| a.id == agent.id)
        {
            tracing::debug!(id = agent.id, "an agent's row stays as its panda leaves");
            left.push((agent, now));
        }
    }
}

/// Whether agent `id` left, its row kept while its panda leaves.
pub fn leaving(id: u64) -> bool {
    LEFT.lock()
        .unwrap_or_else(PoisonError::into_inner)
        .iter()
        .any(|(a, _)| a.id == id)
}

/// Whether a row kept for an agent that left is due to fold by `now`:
/// the group is to be laid out again.
pub fn left_due(now: std::time::Instant) -> bool {
    LEFT.lock()
        .unwrap_or_else(PoisonError::into_inner)
        .iter()
        .any(|(_, since)| now.saturating_duration_since(*since) >= LEAVE)
}

/// The agents whose rows are kept now, those due folded.
fn kept() -> Vec<AgentShown> {
    let mut left = LEFT.lock().unwrap_or_else(PoisonError::into_inner);
    let now = std::time::Instant::now();
    left.retain(|(_, since)| now.saturating_duration_since(*since) < LEAVE);
    left.iter().map(|(a, _)| a.clone()).collect()
}

/// The MCP agents' rows ([`crate::mcp`]): drawn again when their words
/// change too.
pub fn set_mcp(rows: Vec<AgentShown>) {
    let words: Vec<String> = rows.iter().map(|r| crate::mcp::row_word(r.id)).collect();
    static WORDS: Mutex<Vec<String>> = Mutex::new(Vec::new());
    let changed = {
        let mut kept = WORDS.lock().unwrap_or_else(PoisonError::into_inner);
        let changed = *kept != words;
        *kept = words;
        changed
    };
    change(|said| said.mcp = rows);
    if changed {
        draw::stale();
        popover::send(vec![popover::Effect::Wake(AGENTS_NAMESPACE)]);
    }
}

// --- Words ----------------------------------------------------------------------

/// The group's and its popovers' words, in the shell's language.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Words {
    pub(crate) lang: Lang,
}

impl Words {
    pub fn new(lang: Lang) -> Self {
        Self { lang }
    }

    fn pick(self, text: hocus_words::Text) -> &'static str {
        text.get(self.lang)
    }

    pub fn header(self) -> &'static str {
        "AGENTS"
    }

    pub fn sources(self) -> &'static str {
        "Sources"
    }

    /// The secretary's line (§7 B, 4.6): the names of who waits (the
    /// longest first), else of who is stuck, her mood's colour saying
    /// which (#503); else how many work, and how many are to see.
    pub fn line(self, brief: &Brief) -> String {
        let names = |entries: &[Entry]| {
            entries
                .iter()
                .map(|e| e.name.as_str())
                .collect::<Vec<_>>()
                .join(", ")
        };
        match brief.mood() {
            Mood::Waiting => names(&brief.waiting),
            Mood::Stuck => names(&brief.stuck),
            Mood::Calm => {
                let working = self.working(brief.working.len());
                match brief.to_see.len() {
                    0 => working,
                    n if (self.lang == Lang::French) => format!("{working} · {n} à voir"),
                    n => format!("{working} · {n} to see"),
                }
            }
        }
    }

    /// "3 au travail".
    pub fn working(self, n: usize) -> String {
        txt::working(self.lang, n)
    }

    /// The briefing's footer: "3 au travail · 1 au repos".
    pub fn footer(self, brief: &Brief) -> String {
        let resting = brief.resting.len();
        let resting = txt::resting_4(self.lang, resting);
        format!("{} · {resting}", self.working(brief.working.len()))
    }

    /// The briefing's title.
    pub fn briefing(self) -> &'static str {
        self.pick(txt::BRIEFING)
    }

    /// Its sections' labels; the last two in the mini form's (4.7).
    pub fn section(self, look: Look) -> &'static str {
        match look {
            Look::Waiting => self.pick(txt::WAITING),
            Look::Stuck => self.pick(txt::STUCK),
            Look::ToSee => self.pick(txt::TO_SEE),
            Look::Working => self.pick(txt::AT_WORK),
            Look::Background | Look::Resting | Look::News => self.pick(txt::RESTING),
        }
    }

    /// The mini form's item, under how many work (4.7).
    pub fn at_work(self) -> &'static str {
        self.pick(txt::AT_WORK_2)
    }

    /// Since when, after a name: "· 2 min" (waiting, stuck), "· il y a
    /// 4 min" for a finished one (`ago`); "· à l'instant" within the
    /// minute; "1 h 05" from an hour.
    pub fn since(self, minutes: u64, ago: bool) -> String {
        if minutes == 0 {
            return format!("· {}", self.pick(txt::JUST_NOW));
        }
        let time = if minutes >= 60 {
            format!("{}\u{a0}h\u{a0}{:02}", minutes / 60, minutes % 60)
        } else {
            format!("{minutes}\u{a0}min")
        };
        match ago {
            false => format!("· {time}"),
            true => txt::ago(self.lang, &time),
        }
    }

    /// What the peek's bubble says after the agent's name (4.5).
    pub fn peek(self, kind: hocus_link::PeekKind) -> &'static str {
        match kind {
            hocus_link::PeekKind::Waiting => self.pick(txt::IS_WAITING),
            hocus_link::PeekKind::Done => self.pick(txt::IS_DONE),
        }
    }

    /// What a waiting or stuck agent's tool said, as the briefing words
    /// it: a request "Autoriser Bash : npm install ?", a text as it is.
    pub fn note(self, note: &Note) -> String {
        match note {
            Note::Says(text) => text.clone(),
            Note::Allow { tool, what } if what.is_empty() => txt::allow(self.lang, tool),
            Note::Allow { tool, what } => txt::allow_2(
                self.lang,
                txt::Allow2 {
                    tool: &tool,
                    what: &what,
                },
            ),
        }
    }

    pub fn intro(self) -> &'static str {
        self.pick(txt::TO_FOLLOW_YOUR_AGENTS_PLUG_IN)
    }

    pub fn plug(self) -> &'static str {
        self.pick(txt::PLUG_IN)
    }

    pub fn another(self) -> &'static str {
        self.pick(txt::ANOTHER_TOOL)
    }

    pub fn decline(self) -> &'static str {
        self.pick(txt::PLUG_NOTHING_IN)
    }

    pub fn no_agent(self) -> &'static str {
        self.pick(txt::NO_AGENT_RUNNING)
    }

    pub fn followed(self, names: &[&str]) -> String {
        let list = names.join(", ");
        txt::following(self.lang, &list)
    }

    /// What the mini form's item says (4.7), for the log: its badge and
    /// its colour, and how many work.
    pub fn mini(self, shows: &Shows, brief: &Brief) -> String {
        match shows {
            Shows::Hidden => "nothing".to_owned(),
            Shows::Card(_) => "badge + green".to_owned(),
            Shows::Idle(_) | Shows::Lines(_) => {
                let working = format!("{} {}", brief.working.len(), self.at_work());
                match brief.needs() {
                    0 => working,
                    n => format!("badge {n} {} · {working}", badge_colour(brief).1),
                }
            }
        }
    }

    /// What the group says, for the log (and screen readers, once iced
    /// has their tree).
    pub fn said(self, shows: &Shows) -> String {
        match shows {
            Shows::Hidden => "nothing".to_owned(),
            Shows::Card(tools) => {
                let names: Vec<&str> = tools.iter().map(|t| t.title()).collect();
                format!("{} {}", self.intro(), names.join(", "))
            }
            Shows::Idle(names) => format!("{} {}", self.no_agent(), self.followed(names)),
            Shows::Lines(lines) => {
                let mut said = vec![format!("{} {}", self.header(), lines.total)];
                said.extend(
                    lines
                        .rows
                        .iter()
                        .map(|line| format!("{} {}", line.name, self.word(line))),
                );
                if lines.hidden > 0 {
                    said.push(self.more(lines.hidden, lines.hidden_rest));
                }
                said.join(" · ")
            }
        }
    }

    /// What an agent's row says on its right.
    pub fn word(self, line: &Line) -> String {
        match line.look {
            Look::Waiting => self.pick(txt::WAITING_2).to_owned(),
            Look::Stuck => self.pick(txt::STUCK_2).to_owned(),
            Look::ToSee if line.green => self.pick(txt::TESTS_PASSED).to_owned(),
            Look::ToSee => self.pick(txt::TO_SEE_2).to_owned(),
            Look::News => self.pick(txt::HAS_GOOD_NEWS).to_owned(),
            Look::Background => self.pick(txt::IN_THE_BACKGROUND).to_owned(),
            Look::Resting => self.pick(txt::RESTING_2).to_owned(),
            Look::Working => minutes(line.minutes),
        }
    }

    /// What an agent's row says on hover (#831): its dot's word, and why
    /// it matters ("en fond : il reviendra tout seul"); how long it has
    /// worked ("au travail depuis 12 min"). None for a card, which says it.
    pub fn tip(self, line: &Line) -> Option<String> {
        Some(match line.look {
            Look::Waiting | Look::Stuck | Look::News => return None,
            Look::Working => txt::working_for(self.lang, minutes(line.minutes)),
            Look::ToSee => self.word(line),
            Look::Background => self.pick(txt::IN_THE_BACKGROUND_TIP).to_owned(),
            Look::Resting => self.pick(txt::RESTING_TIP).to_owned(),
        })
    }

    /// The line for the agents not shown: "+ 2 au repos" when they all
    /// rest, else "+ 2 autres".
    pub fn more(self, hidden: usize, rest: bool) -> String {
        let what = match rest {
            true => self.pick(txt::RESTING_3),
            false => self.pick(txt::MORE),
        };
        format!("+\u{a0}{hidden} {what}")
    }

    pub fn plug_title(self, tool: Tool) -> String {
        txt::plug_in_2(self.lang, tool.title())
    }

    pub fn what(self, tool: Tool) -> &'static str {
        match tool {
            Tool::ClaudeCode => self.pick(txt::HOCUSPANDA_ADDS_ITS_HOOKS_TO_CLAUDE),
            Tool::Codex => self.pick(txt::HOCUSPANDA_ADDS_ITS_HOOKS_AND_ITS),
        }
    }

    pub fn file_changed(self) -> &'static str {
        self.pick(txt::FILE_CHANGED)
    }

    pub fn copy_kept(self) -> &'static str {
        self.pick(txt::A_COPY_OF_THE_ORIGINAL_IS)
    }

    pub fn cancel(self) -> &'static str {
        self.pick(txt::CANCEL)
    }

    pub fn sources_title(self) -> &'static str {
        self.pick(txt::AGENTS_SOURCES)
    }

    /// A tool's state in Sources, and whether it shows in green.
    pub fn tool_state(self, state: ToolState) -> (&'static str, bool) {
        match state {
            ToolState::Plugged => (self.pick(txt::PLUGGED_IN), true),
            ToolState::Found | ToolState::Declined => (self.pick(txt::FOUND_NOT_PLUGGED_IN), false),
            ToolState::Absent => (self.pick(txt::NOT_ON_THIS_COMPUTER), false),
            ToolState::Running => (self.pick(txt::RUNNING_FOLLOWED_BY_ITSELF), true),
            ToolState::Ignored => (self.pick(txt::RUNNING_NOT_FOLLOWED), false),
            ToolState::Stopped => (self.pick(txt::NOT_RUNNING), false),
        }
    }

    /// Sources' button for a herdr declined.
    pub fn follow(self) -> &'static str {
        self.pick(txt::FOLLOW)
    }

    pub fn unplug(self) -> &'static str {
        self.pick(txt::UNPLUG)
    }

    pub fn another_label(self) -> &'static str {
        self.pick(txt::ANOTHER_TOOL_2)
    }

    pub fn any_tool(self) -> &'static str {
        self.pick(txt::ANY_TOOL_CAN_SAY_HOW_ITS)
    }

    pub fn command(self) -> &'static str {
        "hocus agent build waiting"
    }

    pub fn copy(self, copied: bool) -> &'static str {
        match copied {
            false => self.pick(txt::COPY),
            true => self.pick(txt::COPIED),
        }
    }

    pub fn states_note(self) -> &'static str {
        self.pick(txt::STATES_WORKING_WAITING_DONE_FAILED_IDLE)
    }
}

// --- The group's layout, at ×1 (the mockup's) -----------------------------------

/// The group's width, inside the bar's padding.
pub const WIDTH: f32 = 172.0;
/// The header, the secretary (4.6, variant B): a row as wide as the
/// agents' (6 px past the group's sides), 2 px above and under her 56 px
/// head (#649), radius 9; 8 px after her head, "AGENTS" 11.5 px 700
/// `text.dim` and the total, over her line (12 px), 1 px apart.
pub const HEADER: f32 = 60.0;
pub const HEAD: f32 = 56.0;
pub const HEAD_TOP: f32 = 2.0;
pub const HEAD_GAP: f32 = 8.0;
pub const HEADER_RADIUS: f32 = 9.0;
pub const LABEL: f32 = 11.5;
pub const LINK: f32 = 12.0;
/// Her line, 1 px under "AGENTS".
pub const SAYS: f32 = 12.0;
const SAYS_GAP: f32 = 1.0;
/// Under the header.
pub const GAP: f32 = 6.0;
/// The card: 10 px in, radius 10, its parts 6 px apart.
const CARD_PAD: f32 = 10.0;
pub const CARD_RADIUS: f32 = 10.0;
const CARD_GAP: f32 = 6.0;
pub const INTRO: f32 = 13.0;
pub const INTRO_LINE: f32 = 1.4;
/// A tool's row: 28 px; its 18 px mark, 8 px before its name (14 px); its
/// button 24 px high, 9 px in, radius 12, 12.5 px 700.
pub const ROW: f32 = 28.0;
pub const MARK: f32 = 18.0;
pub const MARK_RADIUS: f32 = 5.0;
pub const MARK_LETTER: f32 = 11.0;
pub const MARK_GAP: f32 = 8.0;
pub const NAME: f32 = 14.0;
pub const BUTTON: f32 = 24.0;
pub const BUTTON_PAD: f32 = 9.0;
pub const BUTTON_TEXT: f32 = 12.5;
/// The card's last line, 2 px more above.
const FOOT_PAD: f32 = 2.0;
/// "Aucun agent en cours." 13.5 px, 4 px above "Suivis : …" 12 px.
pub const IDLE: f32 = 13.5;
const IDLE_GAP: f32 = 4.0;
pub const FOLLOWED: f32 = 12.0;
/// The total, 3 px after "AGENTS" (spaced 0.08 em), Manrope 600.
const TOTAL_GAP: f32 = 3.0;
const LABEL_SPACING: f32 = 0.08 * LABEL;
/// An agent's row (4.1; bigger pandas since #649): 46 px, as wide as the
/// column (6 px past the group's sides), radius 7, 6 px in; its panda
/// 42 px, 7 px before its name (Manrope 600, 13.5 px), which ends 7 px
/// before the word on its right (12.5 px).
pub const AGENT_ROW: f32 = 46.0;
pub const ROW_OUT: f32 = 6.0;
pub const ROW_RADIUS: f32 = 7.0;
pub const ROW_PAD: f32 = 6.0;
pub const PANDA: f32 = 42.0;
pub const PANDA_GAP: f32 = 7.0;
pub const AGENT_NAME: f32 = 13.5;
pub const AGENT_WORD: f32 = 12.5;
/// A calm row's dot in place of its word (#831, the mockup's): 9 px, its
/// right edge 6 px in, in a room at least 14 px wide.
pub const ROW_DOT: f32 = 9.0;
pub const DOT_ROOM: f32 = 14.0;
/// A waiting or stuck agent's row is a card (#649, level C of the
/// mockup): 68 px, radius 9, its panda 60 px 2 px in, 8 px before its
/// name (13.5 px, line 1.2) over the state's word (12 px, 700) over what
/// it asks or why it failed (11.5 px, two lines at most, 1.25), 6 px
/// from its right.
pub const CARD: f32 = 68.0;
pub const CARD_ROW_RADIUS: f32 = 9.0;
pub const CARD_PANDA: f32 = 60.0;
pub const CARD_IN: f32 = 2.0;
pub const CARD_PANDA_GAP: f32 = 8.0;
pub const CARD_NAME_LINE: f32 = 1.2;
pub const CARD_WORD: f32 = 12.0;
pub const CARD_NOTE: f32 = 11.5;
pub const CARD_NOTE_LINE: f32 = 1.25;
const CARD_NOTE_LINES: usize = 2;
/// The line for the rest, 2 px under the rows (12.5 px, `text.faint`); the
/// group 20 px taller with it.
const MORE_TOP: f32 = 2.0;
const MORE: f32 = 20.0;
pub const MORE_TEXT: f32 = 12.5;

/// The group, laid out from its top left: what is where.
#[derive(Debug, Clone, PartialEq)]
pub struct Layout {
    pub shows: Shows,
    /// Its height; 0 when hidden.
    pub height: f32,
    /// The secretary's row, at its head; her mood, and her line cut to
    /// its room. "AGENTS"'s middle, and her line's.
    pub secretary: Rectangle,
    pub mood: Mood,
    pub line: String,
    pub label_middle: f32,
    pub line_middle: f32,
    pub card: Option<Card>,
    /// The idle lines' middles, and the second's text.
    pub idle: Option<(f32, f32, String)>,
    /// The total in the header, and where it starts.
    pub total: Option<(String, f32)>,
    /// The agents' rows (4.1), from the top.
    pub rows: Vec<Row>,
    /// The line for the rest, and its middle.
    pub more: Option<(String, f32)>,
    /// The mini form's item (4.7): none when the group is hidden.
    pub mini: Option<Mini>,
}

/// An agent's row, laid out: its name cut to its room, the word on its
/// right, where it is in the group (6 px past its sides).
#[derive(Debug, Clone, PartialEq)]
pub struct Row {
    pub id: u64,
    pub look: Look,
    pub name: String,
    /// The word on its right; empty on a dotted row (#831).
    pub word: String,
    /// What it says on hover, empty for none.
    pub tip: String,
    pub rect: Rectangle,
    /// A card's lines of what the agent asks or why it failed (none: a
    /// plain row, or a card with nothing said).
    pub note: Vec<String>,
}

impl Row {
    /// Whether it is a card (#649).
    pub fn card(&self) -> bool {
        self.look.carded()
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Card {
    pub rect: Rectangle,
    /// The intro's lines, and the first's middle.
    pub intro: Vec<String>,
    pub intro_top: f32,
    /// Each tool's row: its top and height, its name's lines, its button.
    pub rows: Vec<CardRow>,
    pub another: Rectangle,
    pub decline: Rectangle,
}

/// A tool's row in the card: 28 px, taller when its name takes two lines
/// beside its button (as a browser lays the mockup out: "Claude Code"
/// and "Brancher" do not fit side by side in its 152 px).
#[derive(Debug, Clone, PartialEq)]
pub struct CardRow {
    pub tool: Tool,
    pub top: f32,
    pub height: f32,
    pub name: Vec<String>,
    pub button: Rectangle,
}

/// The group for `shows`, `measure` giving a text's width at a size in a
/// font.
pub fn layout(
    words: &Words,
    shows: &Shows,
    brief: &Brief,
    mut measure: impl FnMut(&str, f32, Font) -> f32,
) -> Layout {
    let link_height = LINK * LINE;
    let secretary = Rectangle::new(
        Point::new(-ROW_OUT, 0.0),
        Size::new(WIDTH + 2.0 * ROW_OUT, HEADER),
    );
    let column = LABEL * LINE + SAYS_GAP + SAYS * LINE;
    let label_middle = (HEADER - column) / 2.0 + LABEL * LINE / 2.0;
    let line_middle = label_middle + LABEL * LINE / 2.0 + SAYS_GAP + SAYS * LINE / 2.0;
    let line = crate::popover::kit::elide(&words.line(brief), WIDTH - HEAD - HEAD_GAP, |t| {
        measure(t, SAYS, MANROPE)
    });
    let top = HEADER + GAP;
    let mut out = Layout {
        shows: shows.clone(),
        height: 0.0,
        secretary,
        mood: brief.mood(),
        line,
        label_middle,
        line_middle,
        card: None,
        idle: None,
        total: None,
        rows: Vec::new(),
        more: None,
        mini: match shows {
            Shows::Hidden => None,
            Shows::Card(_) => Some(Mini::card(&mut measure)),
            Shows::Idle(_) | Shows::Lines(_) => Some(Mini::of(brief, &mut measure)),
        },
    };
    match shows {
        Shows::Hidden => {}
        Shows::Lines(lines) => {
            let agents: f32 = words
                .header()
                .chars()
                .map(|ch| measure(&ch.to_string(), LABEL, MANROPE_BOLD) + LABEL_SPACING)
                .sum();
            out.total = Some((
                lines.total.to_string(),
                HEAD + HEAD_GAP + agents + TOTAL_GAP,
            ));
            let mut y = top;
            out.rows = lines
                .rows
                .iter()
                .map(|line| {
                    let row = row(words, line, y, &mut measure);
                    y += row.rect.height;
                    row
                })
                .collect();
            let end = y;
            out.height = end;
            if lines.hidden > 0 {
                let middle = end + MORE_TOP + MORE_TEXT * LINE / 2.0;
                out.more = Some((words.more(lines.hidden, lines.hidden_rest), middle));
                out.height = end + MORE;
            }
        }
        Shows::Idle(names) => {
            let first = top + IDLE * LINE / 2.0;
            let second = top + IDLE * LINE + IDLE_GAP + FOLLOWED * LINE / 2.0;
            out.idle = Some((first, second, words.followed(names)));
            out.height = top + IDLE * LINE + IDLE_GAP + FOLLOWED * LINE;
        }
        Shows::Card(tools) => {
            let inner = WIDTH - 2.0 * CARD_PAD;
            let intro =
                crate::popover::kit::wrap(words.intro(), inner, |t| measure(t, INTRO, MANROPE));
            let intro_top = top + CARD_PAD;
            let mut y = intro_top + intro.len() as f32 * INTRO * INTRO_LINE + CARD_GAP;
            let button_width = measure(words.plug(), BUTTON_TEXT, MANROPE_BOLD) + 2.0 * BUTTON_PAD;
            let name_room = inner - MARK - MARK_GAP - MARK_GAP - button_width;
            let rows = tools
                .iter()
                .map(|tool| {
                    let name = crate::popover::kit::wrap(tool.title(), name_room, |t| {
                        measure(t, NAME, MANROPE)
                    });
                    let height = ROW.max(name.len() as f32 * NAME * LINE);
                    let row = CardRow {
                        tool: *tool,
                        top: y,
                        height,
                        name,
                        button: Rectangle::new(
                            Point::new(
                                WIDTH - CARD_PAD - button_width,
                                y + (height - BUTTON) / 2.0,
                            ),
                            Size::new(button_width, BUTTON),
                        ),
                    };
                    y += height + CARD_GAP;
                    row
                })
                .collect();
            // Its two links on its last line, or one under the other when
            // they do not fit side by side.
            let foot = y + FOOT_PAD;
            let another_width = measure(words.another(), LINK, MANROPE);
            let decline_width = measure(words.decline(), LINK, MANROPE);
            let apart = another_width + MARK_GAP + decline_width <= inner;
            let another = Rectangle::new(
                Point::new(CARD_PAD, foot),
                Size::new(another_width, link_height),
            );
            let foot = if apart { foot } else { foot + link_height };
            let decline = Rectangle::new(
                Point::new(WIDTH - CARD_PAD - decline_width, foot),
                Size::new(decline_width, link_height),
            );
            let bottom = foot + link_height + CARD_PAD;
            out.card = Some(Card {
                rect: Rectangle::new(Point::new(0.0, top), Size::new(WIDTH, bottom - top)),
                intro,
                intro_top,
                rows,
                another,
                decline,
            });
            out.height = bottom;
        }
    }
    out
}

/// `line`'s row from `y`: a plain row, or a waiting or stuck agent's
/// card (#649).
fn row(
    words: &Words,
    line: &Line,
    y: f32,
    measure: &mut impl FnMut(&str, f32, Font) -> f32,
) -> Row {
    let width = WIDTH + 2.0 * ROW_OUT;
    let word = if crate::mcp::is_row(line.id) {
        crate::mcp::row_word(line.id)
    } else {
        words.word(line)
    };
    let height = row_height(line.look);
    let rect = Rectangle::new(Point::new(-ROW_OUT, y), Size::new(width, height));
    if crate::mcp::is_row(line.id) {
        // Its name over what it does, beside its mark (the mockup's
        // `.agent-row`).
        use crate::mcp::row::{GAP, MARK, NAME, WORD};
        let room = width - 2.0 * ROW_PAD - MARK - GAP;
        return Row {
            id: line.id,
            look: line.look,
            name: crate::popover::kit::elide(&line.name, room, |t| {
                measure(t, NAME, MANROPE_SEMIBOLD)
            }),
            word: crate::popover::kit::elide(&word, room, |t| measure(t, WORD, MANROPE)),
            tip: String::new(),
            rect,
            note: Vec::new(),
        };
    }
    let tip = words.tip(line).unwrap_or_default();
    if !line.look.carded() {
        // A calm row's dot (#831), in the room its word would take.
        let (word, word_width) = if line.look.dotted() {
            (String::new(), DOT_ROOM)
        } else {
            let width = measure(&word, AGENT_WORD, MANROPE);
            (word, width)
        };
        let room = width - 2.0 * ROW_PAD - PANDA - 2.0 * PANDA_GAP - word_width;
        return Row {
            id: line.id,
            look: line.look,
            name: crate::popover::kit::elide(&line.name, room, |t| {
                measure(t, AGENT_NAME, MANROPE_SEMIBOLD)
            }),
            word,
            tip,
            rect,
            note: Vec::new(),
        };
    }
    let room = card_room();
    let note = line.note.as_ref().map_or_else(Vec::new, |note| {
        let said = words.note(note);
        let mut lines = crate::popover::kit::wrap(&said, room, |t| measure(t, CARD_NOTE, MANROPE));
        if lines.len() > CARD_NOTE_LINES {
            let rest = lines[CARD_NOTE_LINES - 1..].join(" ");
            lines.truncate(CARD_NOTE_LINES - 1);
            lines.push(crate::popover::kit::elide(&rest, room, |t| {
                measure(t, CARD_NOTE, MANROPE)
            }));
        }
        lines
    });
    Row {
        id: line.id,
        look: line.look,
        name: crate::popover::kit::elide(&line.name, room, |t| {
            measure(t, AGENT_NAME, MANROPE_SEMIBOLD)
        }),
        word,
        tip,
        rect,
        note,
    }
}

/// The room of a card's text, right of its panda.
pub fn card_room() -> f32 {
    WIDTH + 2.0 * ROW_OUT - CARD_IN - CARD_PANDA - CARD_PANDA_GAP - ROW_PAD
}

// --- The mini form's item (4.7, variant A: the secretary), at ×1 ---------------

/// A button 48 px wide, radius 10, 4 px in above and 6 px under: her 46 px
/// head (#649), 4 px over how many work. Under her head, when someone
/// waits, the panda of the agent waiting the longest (44 px, 2 px in its
/// 48 px square on the amber tint, radius 10), 4 px from what is around.
pub const MINI_ITEM: f32 = 48.0;
pub const MINI_HEAD: f32 = 46.0;
pub const MINI_PANDA: f32 = 44.0;
pub const MINI_PANDA_IN: f32 = 2.0;
pub const MINI_RADIUS: f32 = 10.0;
pub const MINI_PAD_TOP: f32 = 4.0;
const MINI_PAD_BOTTOM: f32 = 6.0;
const MINI_GAP: f32 = 4.0;
/// "3" over "au travail": Manrope 600, 11 px, line height 1.25.
pub const MINI_TEXT: f32 = 11.0;
const MINI_LINE: f32 = 1.25;
/// The badge, at her head's bottom right (3 px past its right, 3 px under
/// its bottom): 16 px high and at least as wide, 4 px in, radius 8; its
/// number Manrope 700, 10 px; a 2 px ring in the bar's colour.
pub const BADGE: f32 = 16.0;
const BADGE_OUT: (f32, f32) = (3.0, 3.0);
const BADGE_PAD: f32 = 4.0;
pub const BADGE_TEXT: f32 = 10.0;
/// Its colours: amber when one waits, else orange when one is stuck, else
/// green (to see, and the card's "+").
const BADGE_WAITING: Color = rgb(0xF5B44A);
const BADGE_STUCK: Color = rgb(0xF2945B);
const BADGE_GREEN: Color = rgb(0x7EE0A0);

/// The badge's colour for `brief`, and its name for the log.
fn badge_colour(brief: &Brief) -> (Color, &'static str) {
    match brief.mood() {
        Mood::Waiting => (BADGE_WAITING, "amber"),
        Mood::Stuck => (BADGE_STUCK, "orange"),
        Mood::Calm => (BADGE_GREEN, "green"),
    }
}

/// The mini form's item, laid out from its top left (its button's, 48 px
/// wide).
#[derive(Debug, Clone, PartialEq)]
pub struct Mini {
    pub height: f32,
    /// Her head.
    pub head: Rectangle,
    /// The agent waiting the longest, and its panda's square (#649).
    pub waiting: Option<(u64, Rectangle)>,
    pub badge: Option<Badge>,
    /// How many work, and its two lines' middles; none on the card, where
    /// she is alone.
    pub working: Option<(String, f32, f32)>,
}

/// The mini item's badge: what it says, its colour, where it is.
#[derive(Debug, Clone, PartialEq)]
pub struct Badge {
    pub text: String,
    pub colour: Color,
    pub rect: Rectangle,
}

impl Badge {
    fn new(
        text: String,
        colour: Color,
        head: Rectangle,
        measure: &mut impl FnMut(&str, f32, Font) -> f32,
    ) -> Self {
        let width = (measure(&text, BADGE_TEXT, MANROPE_BOLD) + 2.0 * BADGE_PAD).max(BADGE);
        let right = head.x + head.width + BADGE_OUT.0;
        let bottom = head.y + head.height + BADGE_OUT.1;
        Self {
            text,
            colour,
            rect: Rectangle::new(
                Point::new(right - width, bottom - BADGE),
                Size::new(width, BADGE),
            ),
        }
    }
}

impl Mini {
    fn head() -> Rectangle {
        Rectangle::new(
            Point::new((MINI_ITEM - MINI_HEAD) / 2.0, MINI_PAD_TOP),
            Size::new(MINI_HEAD, MINI_HEAD),
        )
    }

    /// Agents followed: her head, the badge with how many need the user
    /// (none at 0), the panda of who waits the longest, and how many work.
    fn of(brief: &Brief, measure: &mut impl FnMut(&str, f32, Font) -> f32) -> Self {
        let head = Self::head();
        let needs = brief.needs();
        let (colour, _) = badge_colour(brief);
        let line = MINI_TEXT * MINI_LINE;
        let mut first = head.y + head.height + MINI_GAP;
        let waiting = brief.waiting.first().map(|entry| {
            let square = Rectangle::new(Point::new(0.0, first), Size::new(MINI_ITEM, MINI_ITEM));
            first += MINI_ITEM + MINI_GAP;
            (entry.id, square)
        });
        Self {
            height: first + 2.0 * line + MINI_PAD_BOTTOM,
            head,
            waiting,
            badge: (needs > 0).then(|| Badge::new(needs.to_string(), colour, head, measure)),
            working: Some((
                brief.working.len().to_string(),
                first + line / 2.0,
                first + line * 1.5,
            )),
        }
    }

    /// Tools to plug in (the card's place): she is alone, with a "+".
    fn card(measure: &mut impl FnMut(&str, f32, Font) -> f32) -> Self {
        let head = Self::head();
        Self {
            height: head.y + head.height + MINI_PAD_BOTTOM,
            head,
            waiting: None,
            badge: Some(Badge::new("+".to_owned(), BADGE_GREEN, head, measure)),
            working: None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tool(tool: &str, state: ToolState) -> AgentTool {
        AgentTool {
            tool: tool.into(),
            state,
            file: String::new(),
        }
    }

    fn agent() -> AgentShown {
        shown(1, "working", 0, "build")
    }

    #[test]
    fn an_agent_on_a_task_is_its_tools_short_name_else_its_own() {
        let mut a = shown(1, "working", 0, "site");
        a.source = "claude-code".into();
        assert_eq!(who(&a), "Claude");
        a.source = "herdr+codex".into();
        assert_eq!(who(&a), "Codex");
        a.source = "command".into();
        assert_eq!(who(&a), "site");
    }

    fn shown(id: u64, state: &str, since: u64, name: &str) -> AgentShown {
        AgentShown {
            id,
            state: state.into(),
            since,
            source: "command".into(),
            window: 0,
            name: name.into(),
            note: None,
            news: None,
        }
    }

    /// Good news (#809, #810): tests passing say "au vert" on a finished
    /// agent's row; news is a card under the waiting and the stuck, its
    /// why its note, needing nothing of the user.
    #[test]
    fn good_news_is_said_on_the_agents_row() {
        let fr = Words::new(Lang::French);
        let green = AgentShown {
            news: Some(AgentNews::TestsPassed { tests: Some(12) }),
            ..shown(1, "done", 0, "site")
        };
        let good = AgentShown {
            news: Some(AgentNews::Good {
                why: "#791 mergée".into(),
            }),
            ..shown(2, "working", 0, "infra")
        };
        let lines = Lines::of(
            &[good.clone(), green.clone(), shown(3, "waiting", 0, "x")],
            0,
        );
        let looks: Vec<Look> = lines.rows.iter().map(|l| l.look).collect();
        assert_eq!(looks, [Look::Waiting, Look::ToSee, Look::News]);
        assert_eq!(fr.word(&lines.rows[1]), "au vert");
        assert_eq!(fr.word(&lines.rows[2]), "bonne nouvelle");
        assert_eq!(lines.rows[2].note, Note::says("#791 mergée"));
        assert!(Look::News.carded());
        let brief = Brief::of(&[good, green]);
        assert_eq!((brief.needs(), brief.working.len()), (1, 1));
    }

    #[test]
    fn the_group_proposes_follows_or_hides() {
        let said = |tools: Vec<AgentTool>, agents: Vec<AgentShown>| {
            Said {
                tools,
                agents,
                mcp: Vec::new(),
                on_tasks: Vec::new(),
            }
            .shows(0)
        };
        // Both found: the card for both.
        assert_eq!(
            said(
                vec![
                    tool("claude-code", ToolState::Found),
                    tool("codex", ToolState::Found)
                ],
                vec![]
            ),
            Shows::Card(vec![Tool::ClaudeCode, Tool::Codex])
        );
        // One plugged, the other declined, herdr running: who is followed.
        assert_eq!(
            said(
                vec![
                    tool("claude-code", ToolState::Plugged),
                    tool("codex", ToolState::Declined),
                    tool("herdr", ToolState::Running),
                ],
                vec![]
            ),
            Shows::Idle(vec!["Claude Code", "herdr"])
        );
        // Declined, herdr's following too: no group (variant B).
        assert_eq!(
            said(
                vec![
                    tool("claude-code", ToolState::Declined),
                    tool("herdr", ToolState::Ignored),
                ],
                vec![]
            ),
            Shows::Hidden
        );
        assert_eq!(said(vec![], vec![]), Shows::Hidden);
        // Agents run: their rows.
        assert!(matches!(
            said(vec![tool("claude-code", ToolState::Plugged)], vec![agent()]),
            Shows::Lines(lines) if lines.total == 1
        ));
    }

    #[test]
    fn the_card_is_as_tall_as_the_mockups() {
        // A narrow font: each row and the links on one line.
        let measure = |t: &str, size: f32, _font: Font| t.chars().count() as f32 * size * 0.35;
        let words = Words::new(Lang::French);
        let two = layout(
            &words,
            &Shows::Card(vec![Tool::ClaudeCode, Tool::Codex]),
            &Brief::default(),
            measure,
        );
        let card = two.card.expect("a card");
        // The intro on two lines in its 152 px.
        assert_eq!(card.intro.len(), 2);
        // 10 + 2 × 18.2 + 6 + 2 × (28 + 6) + 2 + 16.4 + 10 under the header.
        let expected = 10.0 + 2.0 * 13.0 * 1.4 + 6.0 + 2.0 * 34.0 + 2.0 + 12.0 * LINE + 10.0;
        assert!(
            (card.rect.height - expected).abs() < 0.01,
            "{}",
            card.rect.height
        );
        // Under the secretary's 60 px and 6 px.
        assert_eq!(card.rect.y, 66.0);
        assert!((two.height - (66.0 + expected)).abs() < 0.01);
        // The buttons on the card's right, 10 px in; the links on its last line.
        let row = &card.rows[1];
        assert_eq!(row.button.x + row.button.width, WIDTH - 10.0);
        assert_eq!(row.button.y, row.top + 2.0);
        assert_eq!(card.decline.x + card.decline.width, WIDTH - 10.0);
        assert_eq!(card.another.x, 10.0);
        // Manrope's widths: "Claude Code" on two lines beside its button,
        // the links one under the other, as a browser lays the mockup out.
        let wide = |t: &str, size: f32, _font: Font| t.chars().count() as f32 * size * 0.55;
        let card = layout(
            &words,
            &Shows::Card(vec![Tool::ClaudeCode]),
            &Brief::default(),
            wide,
        )
        .card
        .expect("a card");
        assert_eq!(card.rows[0].name, ["Claude", "Code"]);
        assert!((card.rows[0].height - 2.0 * 14.0 * LINE).abs() < 0.01);
        assert!((card.decline.y - card.another.y - 12.0 * LINE).abs() < 0.01);
        let idle = layout(
            &words,
            &Shows::Idle(vec!["Claude Code"]),
            &Brief::default(),
            measure,
        );
        assert_eq!(
            idle.idle.map(|(_, _, t)| t),
            Some("Suivis\u{a0}: Claude Code.".into())
        );
        assert_eq!(
            layout(&words, &Shows::Hidden, &Brief::default(), measure).height,
            0.0
        );
    }

    #[test]
    fn the_rows_are_at_real_size() {
        // #649: 46 px rows, the "+ N" line 20 px, the width unchanged;
        // under the secretary (4.6), 60 px and 6 px.
        let measure = |t: &str, size: f32, _font: Font| t.chars().count() as f32 * size * 0.55;
        let words = Words::new(Lang::French);
        let agents: Vec<AgentShown> = (1..=7)
            .map(|i| shown(i, "working", 0, "refacto-du-panneau-des-agents"))
            .collect();
        let laid = layout(
            &words,
            &Shows::Lines(Lines::of(&agents, 0)),
            &Brief::of(&[shown(9, "waiting", 0, "refacto-du-panneau-des-agents")]),
            measure,
        );
        assert_eq!(laid.rows.len(), 5);
        for (i, row) in laid.rows.iter().enumerate() {
            assert_eq!(row.rect.y, 66.0 + i as f32 * 46.0);
            assert_eq!(row.rect.height, 46.0);
            assert_eq!(row.rect.width, WIDTH + 12.0);
            assert!(row.note.is_empty());
        }
        assert_eq!(laid.height, 66.0 + 5.0 * 46.0 + 20.0);
        // Her line cut to what her 56 px head leaves.
        assert_eq!(
            laid.secretary,
            Rectangle::new(Point::new(-6.0, 0.0), Size::new(184.0, 60.0))
        );
        assert!(laid.line.ends_with('…'), "{}", laid.line);
        assert!(measure(&laid.line, 12.0, MANROPE) <= WIDTH - 64.0 + 0.01);
        // The name at 13.5 px gives way to the word, at 12.5 px, and the
        // 42 px panda.
        let row = &laid.rows[0];
        let room = WIDTH + 12.0 - 12.0 - 42.0 - 14.0 - measure(&row.word, 12.5, MANROPE);
        assert!(
            row.name.starts_with("refacto-") && row.name.ends_with('…'),
            "{}",
            row.name
        );
        assert!(measure(&row.name, 13.5, MANROPE_SEMIBOLD) <= room + 0.01);
    }

    #[test]
    fn the_rows_put_what_concerns_the_user_first() {
        const MIN: u64 = 60_000_000;
        let agents = vec![
            shown(1, "working", 100 * MIN - 12 * MIN, "hocus-panda"),
            shown(2, "idle", 0, "notes"),
            shown(3, "waiting", 99 * MIN, "infra"),
            shown(4, "seen", 0, "site-web"),
            shown(5, "done", 0, "api"),
            shown(6, "failed", 0, "migration"),
            // Waiting longer: above infra.
            shown(7, "waiting", 90 * MIN, "docs"),
        ];
        let lines = Lines::of(&agents, 100 * MIN);
        let rows: Vec<(u64, Look)> = lines.rows.iter().map(|l| (l.id, l.look)).collect();
        assert_eq!(
            rows,
            [
                (7, Look::Waiting),
                (3, Look::Waiting),
                (6, Look::Stuck),
                (5, Look::ToSee),
                (1, Look::Working),
            ]
        );
        assert_eq!(lines.rows[4].minutes, 12);
        // The two resting ones, the lowest, are not shown.
        assert_eq!((lines.total, lines.hidden, lines.hidden_rest), (7, 2, true));
    }

    /// #831: in the background after working, before resting; the calm
    /// rows say their word on hover and draw a dot in its place; it counts
    /// with the calm, needing nothing of the user.
    #[test]
    fn in_the_background_a_row_is_a_dot_its_word_on_hover() {
        const MIN: u64 = 60_000_000;
        let fr = Words::new(Lang::French);
        let en = Words::new(Lang::English);
        let agents = vec![
            shown(1, "seen", 0, "notes"),
            shown(2, "background", 0, "docs"),
            shown(3, "working", 100 * MIN - 12 * MIN, "build"),
            shown(4, "done", 0, "api"),
        ];
        let lines = Lines::of(&agents, 100 * MIN);
        let looks: Vec<Look> = lines.rows.iter().map(|l| l.look).collect();
        assert_eq!(
            looks,
            [Look::ToSee, Look::Working, Look::Background, Look::Resting]
        );
        let tips: Vec<Option<String>> = lines.rows.iter().map(|l| fr.tip(l)).collect();
        assert_eq!(
            tips,
            [
                Some("à voir".to_owned()),
                Some("au travail depuis 12\u{a0}min".to_owned()),
                Some("en fond\u{a0}: il reviendra tout seul".to_owned()),
                Some("repos\u{a0}: tu peux le fermer".to_owned()),
            ]
        );
        assert_eq!(fr.word(&lines.rows[2]), "en fond");
        assert_eq!(en.word(&lines.rows[2]), "in the background");
        assert_eq!(
            en.tip(&lines.rows[2]).as_deref(),
            Some("in the background: it will come back by itself")
        );
        let measure = |t: &str, size: f32, _font: Font| t.chars().count() as f32 * size * 0.5;
        let laid = layout(&fr, &Shows::Lines(lines), &Brief::of(&agents), measure);
        let words: Vec<&str> = laid.rows.iter().map(|r| r.word.as_str()).collect();
        assert_eq!(words, ["", "12\u{a0}min", "", ""]);
        assert!(laid.rows.iter().all(|r| !r.tip.is_empty()));
        // A card says it: no tip.
        let card = Lines::of(&[shown(5, "waiting", 0, "x")], 0);
        assert_eq!(fr.tip(&card.rows[0]), None);
        let brief = Brief::of(&agents);
        assert_eq!((brief.needs(), brief.resting.len()), (1, 2));
        assert_eq!(brief.mood(), Mood::Calm);
    }

    #[test]
    fn the_secretary_says_who_waits_else_who_is_stuck_else_how_many_work() {
        const MIN: u64 = 60_000_000;
        let fr = Words::new(Lang::French);
        let en = Words::new(Lang::English);
        let mut agents = vec![
            shown(1, "working", 0, "build"),
            shown(2, "working", 0, "docs"),
            shown(3, "done", 0, "api"),
            shown(4, "idle", 0, "notes"),
        ];
        let calm = Brief::of(&agents);
        assert_eq!(calm.mood(), Mood::Calm);
        assert_eq!(fr.line(&calm), "2 au travail · 1 à voir");
        assert_eq!(en.line(&calm), "2 working · 1 to see");
        assert_eq!(fr.footer(&calm), "2 au travail · 1 au repos");
        // Nothing to see: how many work alone.
        assert_eq!(fr.line(&Brief::of(&agents[..2])), "2 au travail");
        // Stuck: orange, the stuck ones' names only.
        agents.push(shown(5, "failed", 0, "migration"));
        let stuck = Brief::of(&agents);
        assert_eq!(stuck.mood(), Mood::Stuck);
        assert_eq!(fr.line(&stuck), "migration");
        agents.push(shown(6, "failed", 0, "infra"));
        assert_eq!(en.line(&Brief::of(&agents)), "migration, infra");
        // Someone waiting comes first, amber, the waiting ones' names
        // only, the longest waiting first.
        agents.push(shown(7, "waiting", 9 * MIN, "site-web"));
        let waiting = Brief::of(&agents);
        assert_eq!(waiting.mood(), Mood::Waiting);
        assert_eq!(fr.line(&waiting), "site-web");
        agents.push(shown(8, "waiting", 2 * MIN, "infra-2"));
        let two = Brief::of(&agents);
        assert_eq!(fr.line(&two), "infra-2, site-web");
        assert_eq!(en.line(&two), "infra-2, site-web");
        assert_eq!(two.stuck.len(), 2);
        assert_eq!(two.to_see.len(), 1);
    }

    #[test]
    fn the_briefing_says_since_when_and_what_is_asked() {
        let fr = Words::new(Lang::French);
        let en = Words::new(Lang::English);
        assert_eq!(fr.since(0, false), "· à l'instant");
        assert_eq!(fr.since(2, false), "· 2\u{a0}min");
        assert_eq!(fr.since(4, true), "· il y a 4\u{a0}min");
        assert_eq!(en.since(65, true), "· 1\u{a0}h\u{a0}05 ago");
        let asks = Note::allow("Bash", "npm install");
        assert_eq!(fr.note(&asks), "Autoriser Bash\u{a0}: npm install\u{a0}?");
        assert_eq!(en.note(&asks), "Allow Bash: npm install?");
        assert_eq!(
            fr.note(&Note::allow("apply_patch", "")),
            "Autoriser apply_patch\u{a0}?"
        );
    }

    #[test]
    fn the_rest_is_said_resting_only_when_it_all_rests() {
        let fr = Words::new(Lang::French);
        let en = Words::new(Lang::English);
        assert_eq!(fr.more(3, true), "+\u{a0}3 au repos");
        assert_eq!(fr.more(2, false), "+\u{a0}2 autres");
        assert_eq!(en.more(3, true), "+\u{a0}3 resting");
        assert_eq!(en.more(2, false), "+\u{a0}2 more");
        // Six working, one resting: what is hidden does not all rest.
        let mut agents: Vec<AgentShown> = (1..=6).map(|i| shown(i, "working", 0, "a")).collect();
        agents.push(shown(7, "idle", 0, "b"));
        let lines = Lines::of(&agents, 0);
        assert_eq!((lines.hidden, lines.hidden_rest), (2, false));
        let working = |minutes| Line {
            id: 1,
            look: Look::Working,
            name: String::new(),
            minutes,
            note: None,
            green: false,
        };
        assert_eq!(fr.word(&working(12)), "12\u{a0}min");
        assert_eq!(fr.word(&working(65)), "1\u{a0}h\u{a0}05");
    }

    #[test]
    fn on_a_short_bar_the_rows_fold_into_the_rest_as_many_as_fit() {
        // The header (60) and its 6 px, 46 px a row, 68 a card, 20 for
        // "+ N".
        let head = 60.0 + 6.0;
        let working = |n| vec![Look::Working; n];
        // Room for all: five at most, "+ N" for the rest.
        assert_eq!(rows_that_fit(&working(3), f32::INFINITY), MOST_ROWS);
        assert_eq!(rows_that_fit(&working(3), head + 3.0 * 46.0), MOST_ROWS);
        assert_eq!(
            rows_that_fit(&working(8), head + 5.0 * 46.0 + 20.0),
            MOST_ROWS
        );
        // Three that do not all fit: two over "+ 1".
        assert_eq!(rows_that_fit(&working(3), head + 3.0 * 46.0 - 1.0), 2);
        assert_eq!(rows_that_fit(&working(8), head + 5.0 * 46.0 + 19.0), 4);
        // At the least, the header and "+ N" alone.
        assert_eq!(rows_that_fit(&working(3), head + 20.0), 0);
        assert_eq!(rows_that_fit(&working(3), 0.0), 0);
        // A waiting agent's card takes 68 px.
        let cards = [Look::Waiting, Look::Stuck, Look::Working];
        assert_eq!(rows_that_fit(&cards, head + 2.0 * 68.0 + 46.0), MOST_ROWS);
        assert_eq!(rows_that_fit(&cards, head + 2.0 * 68.0 + 46.0 - 1.0), 2);
        assert_eq!(rows_that_fit(&cards, head + 68.0 + 20.0), 1);
        let agents: Vec<AgentShown> = (1..=3).map(|i| shown(i, "working", 0, "a")).collect();
        let lines = Lines::of_at_most(
            &agents,
            0,
            rows_that_fit(&looks(&agents), head + 2.0 * 46.0 + 20.0),
        );
        assert_eq!((lines.rows.len(), lines.hidden), (2, 1));
        // A row under "+ N" whose panda is out and back shows meanwhile,
        // the last row shown under "+ N" for that time (#1038).
        let kept = Lines::of_at_most_keeping(&agents, 0, 2, Some(3));
        let ids: Vec<u64> = kept.rows.iter().map(|r| r.id).collect();
        assert_eq!((ids, kept.hidden), (vec![1, 3], 1));
        let shown = Lines::of_at_most_keeping(&agents, 0, 2, Some(1));
        assert_eq!(shown, lines);
    }

    #[test]
    fn a_waiting_or_stuck_agent_is_a_card_with_what_it_asks() {
        let measure = |t: &str, size: f32, _font: Font| t.chars().count() as f32 * size * 0.5;
        let words = Words::new(Lang::French);
        let mut waiting = shown(1, "waiting", 0, "site-web");
        waiting.note = Some(Note::allow(
            "Bash",
            "npm install --save-dev typescript eslint prettier",
        ));
        let mut stuck = shown(2, "failed", 0, "infra");
        stuck.note = Some(Note::Says("terraform plan a échoué".into()));
        let agents = vec![waiting, stuck, shown(3, "working", 0, "docs")];
        let laid = layout(
            &words,
            &Shows::Lines(Lines::of(&agents, 0)),
            &Brief::of(&agents),
            measure,
        );
        let rows: Vec<(f32, f32, bool)> = laid
            .rows
            .iter()
            .map(|r| (r.rect.y, r.rect.height, r.card()))
            .collect();
        assert_eq!(
            rows,
            [
                (66.0, 68.0, true),
                (134.0, 68.0, true),
                (202.0, 46.0, false)
            ]
        );
        // What it asks on two lines at most, cut, in the card's room.
        let card = &laid.rows[0];
        assert_eq!(card.note.len(), 2);
        assert!(
            card.note[0].starts_with("Autoriser Bash"),
            "{:?}",
            card.note
        );
        assert!(card.note[1].ends_with('…'), "{:?}", card.note);
        for line in &card.note {
            assert!(measure(line, CARD_NOTE, MANROPE) <= card_room() + 0.01);
        }
        assert_eq!(laid.rows[1].note, ["terraform plan a", "échoué"]);
        // Nothing said: a card all the same, its name and its word.
        let quiet = vec![shown(4, "waiting", 0, "api")];
        let laid = layout(
            &words,
            &Shows::Lines(Lines::of(&quiet, 0)),
            &Brief::of(&quiet),
            measure,
        );
        assert!(laid.rows[0].card() && laid.rows[0].note.is_empty());
        assert_eq!(laid.height, 66.0 + 68.0);
        // The bar's width stays: the card is the rows' width.
        assert_eq!(laid.rows[0].rect.width, WIDTH + 12.0);
    }

    #[test]
    fn the_mini_item_badges_who_needs_the_user_in_the_first_concerns_colour() {
        let measure = |t: &str, size: f32, _font: Font| t.chars().count() as f32 * size * 0.6;
        let words = Words::new(Lang::French);
        let mini = |agents: &[AgentShown]| {
            layout(
                &words,
                &Shows::Lines(Lines::of(agents, 0)),
                &Brief::of(agents),
                measure,
            )
            .mini
            .expect("an item")
        };
        let badge = |agents: &[AgentShown]| mini(agents).badge.map(|b| (b.text, b.colour));
        let mut agents = vec![shown(1, "working", 0, "a"), shown(2, "idle", 0, "b")];
        // Nobody needs the user: no badge; one works.
        let calm = mini(&agents);
        assert_eq!(calm.badge, None);
        assert_eq!(calm.working.as_ref().map(|w| w.0.as_str()), Some("1"));
        // 4 px, her 46 px head, 4 px, two lines of 11 px at 1.25, 6 px.
        assert!((calm.height - (4.0 + 46.0 + 4.0 + 2.0 * 13.75 + 6.0)).abs() < 0.01);
        assert_eq!(
            calm.head,
            Rectangle::new(Point::new(1.0, 4.0), Size::new(46.0, 46.0))
        );
        assert_eq!(calm.waiting, None);
        // To see: green; stuck: orange; waiting: amber, counting all three.
        agents.push(shown(3, "done", 0, "c"));
        assert_eq!(badge(&agents), Some(("1".into(), BADGE_GREEN)));
        agents.push(shown(4, "failed", 0, "d"));
        assert_eq!(badge(&agents), Some(("2".into(), BADGE_STUCK)));
        agents.push(shown(5, "waiting", 0, "e"));
        let three = mini(&agents);
        let b = three.badge.expect("a badge");
        assert_eq!((b.text.as_str(), b.colour), ("3", BADGE_WAITING));
        // 16 px, its right 3 px past her head's, its bottom 3 px under it.
        assert_eq!(
            b.rect,
            Rectangle::new(Point::new(34.0, 37.0), Size::new(16.0, 16.0))
        );
        // Under her, the panda of who waits (#649): a 48 px square, 4 px
        // apart, the item 52 px taller.
        assert_eq!(
            three.waiting,
            Some((
                5,
                Rectangle::new(Point::new(0.0, 54.0), Size::new(48.0, 48.0))
            ))
        );
        assert!((three.height - (calm.height + 52.0)).abs() < 0.01);
        // Wider with two figures, toward her head.
        agents.extend((6..=15).map(|i| shown(i, "waiting", 0, "f")));
        let wide = mini(&agents).badge.expect("a badge").rect;
        assert_eq!((wide.x + wide.width, wide.width), (50.0, 2.0 * 6.0 + 8.0));
        // The card: she is alone, with a green "+".
        let card = layout(
            &words,
            &Shows::Card(vec![Tool::Codex]),
            &Brief::default(),
            measure,
        )
        .mini
        .expect("an item");
        assert_eq!(card.working, None);
        assert_eq!(
            card.badge.map(|b| (b.text, b.colour)),
            Some(("+".into(), BADGE_GREEN))
        );
        assert_eq!(card.height, 56.0);
        // Hidden: no item.
        assert_eq!(
            layout(&words, &Shows::Hidden, &Brief::default(), measure).mini,
            None
        );
    }
}
