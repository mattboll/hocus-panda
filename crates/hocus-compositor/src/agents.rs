//! The agents and their states (bar.md §4 group 3, §10; 4.0), kept on the
//! loop and fed by their sources, each off the loop:
//!
//! - **The control socket**, `<socket>.control` (`HOCUS_SOCKET` for the
//!   programs the compositor starts): `hocus agent` and the tools' hooks
//!   (`hocus agent-hook`) write one line each. A thread of its own takes
//!   the connections, reads the agent's process's ancestry in `/proc`, and
//!   hands both to the loop. A question (`hocus msg idle`) is handed to
//!   the loop too, and its answer written back on the same connection; a
//!   subscriber's connection (`hocus msg subscribe`) is handed over and
//!   kept by the loop ([`crate::events`]). Its lines are a public
//!   interface, docs/api.md.
//! - **The tools' watcher** ([`hocus_agents::watch`]): which tools are on
//!   the computer and plugged in, as they change; plugging in, unplugging
//!   and declining, which write files, are done there.
//! - **herdr** ([`hocus_agents::herdr`]), when it runs and is not declined.
//!
//! The same agent seen by two sources (a Claude Code in a herdr pane) is
//! one: its process is among the pane's. An agent whose process descends
//! from another's (a background agent a session starts, #1008) shows in
//! that one's row ([`fold_started`]). An agent is named by its Claude
//! Code session's own name, given with `/rename` (its transcript's last
//! `custom-title`, read off the loop by the control socket's thread,
//! #886), else by herdr (its
//! tab's own name, else its workspace's label), else by its project's
//! folder, else by its process's working directory
//! ([`hocus_agents::agent_name`]); never by its tool. An agent is
//! forgotten when its session ends, or when its process does (a pidfd on
//! the loop, no polling). Its window is the one whose client is the
//! nearest process above it; for an agent herdr sees whose own processes
//! reach no window (they run under herdr's server, a daemon), herdr's
//! terminal's: the window of the terminal running herdr's client, its
//! clients looked for again off the loop as the user goes to it (#500). The shell is told
//! the tools and the agents in a line each, after the turn of the loop in
//! which they changed: a burst of reports is one line, and a report that
//! changes nothing sends none.
//!
//! Good news (#809, #810): an agent that finishes with all its tests
//! passing (the last run of its turn, as its hook or `hocus agent …
//! --tests-passed` says it) sets its fireworks off, and its row says so
//! while it is to see; `hocus celebrate WHY` (a line of its own,
//! [`hocus_agents::Celebration`]) sets the confetti off, and the row of
//! the agent whose process it is says why for [`GOOD_NEWS`] (a row of its
//! own when no agent is known for that process).
//!
//! A finished agent stays "not seen yet" (`done` to the shell) until the
//! user has seen it (4.1): its window gets the keyboard after it finished
//! (or has it as it finishes), or its row in the bar is clicked; it is then
//! `seen`, until it finishes again. herdr's terminal's window is shared by
//! all its panes: its getting the keyboard shows only the agent of the
//! pane herdr has focused (herdr also turns `done` into `idle` once a pane
//! is looked at).
//!
//! Seen, an agent of Claude Code's or Codex's hooks whose turn ended and
//! that left something running (a command in the background, a sub-agent,
//! a wake-up armed: [`running`], #831) is `background` to the shell, « en
//! fond », and `seen` (« repos ») once nothing runs; one that says it is
//! `background` itself (`hocus agent NAME background`) too, until it says
//! otherwise. Not seen yet, either is `done`: « à voir » wins.

mod running;

use std::{
    collections::{BTreeMap, HashMap},
    io::{BufRead, BufReader, Write},
    os::unix::net::{UnixListener, UnixStream},
    path::PathBuf,
    sync::Arc,
    time::Duration,
};

use anyhow::Context;
use hocus_agents::{
    Question, Report, Source, State,
    herdr::{self, News},
    runs::TestRun,
    tools::{Places, Tool},
    watch::{Ask, Snapshot, ToolState as Seen, Watcher},
};
use hocus_link::{AgentNews, AgentShown, AgentTool, Row, ToShell, ToolState};
use smithay::{
    reexports::{
        calloop::{
            Interest, LoopHandle, Mode, PostAction, RegistrationToken,
            channel::{self, Event},
            generic::Generic,
        },
        wayland_server::Resource,
    },
    wayland::seat::WaylandFocus,
};

use crate::{App, State as Compositor, model::WindowId};

/// A finished agent's state once seen, as the shell is told it: resting,
/// or something it started still runs (#831).
const SEEN: &str = "seen";
const BACKGROUND: &str = "background";

/// What a reporting connection may hold, lines, and how long it is read.
const MOST_LINES: usize = 64;
const READ: Duration = Duration::from_secs(1);
/// How long a question waits for the loop's answer.
const ANSWER: Duration = Duration::from_secs(2);
/// How long an agent's row says its good news (#809).
pub const GOOD_NEWS: Duration = Duration::from_secs(60);

/// What the sources hand the loop.
#[derive(Debug)]
pub enum Heard {
    /// A report, its process's ancestry, nearest first, the program of an
    /// agent whose conversation resumes, as its process finds it
    /// (docs/design/projects.md §8.1), and its session's own name as its
    /// transcript says it now, when the report gives a Claude Code
    /// transcript (#886).
    Report(
        Report,
        Vec<u32>,
        Option<std::path::PathBuf>,
        Option<Option<hocus_agents::titles::CustomTitle>>,
    ),
    /// Good news (`hocus celebrate`), and its process's ancestry.
    Celebrate(hocus_agents::Celebration, Vec<u32>),
    Tools(Snapshot),
    /// What a herdr session, by its name, said.
    Herdr(String, News),
    /// herdr's clients looked for again ([`herdr::terminal_processes`]),
    /// and the go-to that waited for them.
    Terminals(Vec<herdr::Client>, Option<GoingTo>),
    /// A question (`hocus msg`), and where its answer goes: the socket's
    /// thread writes it back.
    Asked(Question, std::sync::mpsc::Sender<String>),
    /// What is asked of the shell's program (`hocus msg shell restart`),
    /// answered the same way.
    Program(hocus_agents::ProgramAsk, std::sync::mpsc::Sender<String>),
    /// The `xdg-open` relay's line (#966): a token for the program it
    /// starts, from the user's process `pid`, answered the same way.
    RelayToken(Option<u32>, std::sync::mpsc::Sender<String>),
    /// The relay's link (#1014): where an address opened with a browser
    /// (its desktop entry's id) goes, answered the same way.
    LinkHere {
        pid: Option<u32>,
        app: String,
        address: String,
        reply: std::sync::mpsc::Sender<String>,
    },
    /// A Settings' line (`msg screens`, 6.9).
    Screens(crate::displays::FromSettings),
    /// A connection that follows the mice and touchpads (`hocus msg
    /// input-devices follow`): the loop writes to it as they change.
    Follow(std::os::unix::net::UnixStream),
    /// A subscriber to the desktop's events (`hocus msg subscribe`,
    /// docs/api.md): the loop writes to it as they happen.
    Subscribe(
        std::os::unix::net::UnixStream,
        hocus_agents::events::Subscription,
    ),
    /// An MCP agent's line (`hocus mcp`, docs/design/mcp.md).
    Mcp(crate::mcp::FromAgent),
    /// What a hook says runs on beside its agent's turns (#831).
    Ran(hocus_agents::background::Ran),
    /// The agents' children left running, as the worker read them.
    Running(Vec<(u64, hocus_agents::background::Found)>),
}

/// A go-to waiting for herdr's terminal to be found: the agent, its row,
/// and its row's colour as the click found it.
#[derive(Debug)]
pub struct GoingTo {
    id: u64,
    row: Option<Row>,
    colour: [u8; 3],
}

/// How an agent's window was found, as the journal says it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum How {
    /// Above its own process.
    Own,
    /// herdr's terminal's, the terminal running herdr's client.
    Herdr(Pick),
    /// No window: why.
    None(&'static str),
}

/// Which of herdr's terminal's windows (a terminal process may have
/// several, as kitty's).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Pick {
    Only,
    /// The one whose title names herdr.
    Titled,
    /// None named herdr: the most recently focused.
    Recent,
    /// The one its agent's prompt was last typed in.
    Prompted,
}

impl How {
    fn says(self) -> &'static str {
        match self {
            Self::Own => "above its process",
            Self::Herdr(Pick::Only) => "herdr's terminal, its only window",
            Self::Herdr(Pick::Titled) => "herdr's terminal, its window titled herdr",
            Self::Herdr(Pick::Recent) => "herdr's terminal, its most recently focused window",
            Self::Herdr(Pick::Prompted) => {
                "herdr's terminal, the window its agent's prompt was typed in"
            }
            Self::None(why) => why,
        }
    }
}

/// An agent as the shell is told it, how its window was found, and
/// whether that window getting the keyboard shows it (herdr's terminal
/// shows only herdr's focused pane); whether it left something running
/// (#831); its processes and those above them, and the agent whose state
/// it shows: its own, or that of an agent it started (#1008).
#[derive(Debug)]
struct Listed {
    shown: AgentShown,
    how: How,
    looks: bool,
    behind: bool,
    pids: Vec<u32>,
    above: Vec<u32>,
    from: u64,
}

/// An agent a hook or a command told about.
#[derive(Debug)]
struct Agent {
    id: u64,
    /// The sources' names for it.
    keys: Vec<(Source, String)>,
    /// Its processes.
    pids: Vec<u32>,
    /// Above its process, where its window is looked for.
    ancestry: Vec<u32>,
    /// Its project's folder (a hook's first `cwd`, else its process's
    /// working directory), or the command's name; empty while unknown.
    name: String,
    state: State,
    /// Since when, in microseconds of `CLOCK_MONOTONIC` (the shell's).
    since: u64,
    /// What it asks for, or why it failed, as its tool said it in this
    /// state (4.6); never logged but its length.
    note: Option<hocus_agents::Note>,
    /// How the last tests it ran this turn went (#810).
    tests: Option<TestRun>,
    /// It finished with all its tests passing: the `since` of that
    /// finish, and how many passed.
    green: Option<(u64, Option<u32>)>,
    /// Its good news (#809), and until when its row says it.
    good: Option<(String, Duration)>,
    /// Its conversation, as its hooks said it (docs/design/projects.md
    /// §8.1): the first `cwd`, the last transcript's path, the first
    /// prompt. Never logged.
    conversation: hocus_agents::Conversation,
    /// What it left running after its turn (#831).
    running: running::Running,
    /// Its tool's program, as its process found it (§8.1).
    program: Option<std::path::PathBuf>,
    /// The window that had the keyboard as its user last sent it a prompt,
    /// when that window's process is one above the agent's: of a terminal
    /// process with several windows (kitty's, foot's server, …), the one
    /// it runs in (bar.md, "A terminal process with several windows").
    prompted: Option<WindowId>,
    /// Its session's own name, given with `/rename` (#886): it names it
    /// first. Never logged.
    title: Option<hocus_agents::titles::CustomTitle>,
}

/// An agent's conversation as a project keeps it (docs/design/projects.md
/// §8.1): its window, as the bar finds it; the conversation; its state;
/// the herdr session whose pane it runs in, when its window is that
/// session's terminal's (#887).
#[derive(Debug, Clone)]
pub(crate) struct Conversation {
    pub window: WindowId,
    pub agent: crate::resume::SavedAgent,
    pub state: String,
    pub herdr: Option<String>,
}

/// Good news of a process no agent is known for: a row of its own, for
/// as long as it says it.
#[derive(Debug)]
struct NewsAlone {
    id: u64,
    name: String,
    why: String,
    until: Duration,
}

/// A herdr session, as last heard (#887: every running session is
/// followed, the default one and each named one).
#[derive(Debug, Default)]
struct Herdr {
    running: bool,
    /// Its agents, by pane: their state, since when.
    agents: Vec<(herdr::Agent, u64)>,
    /// For each of its clients, the processes it runs under (its
    /// terminal's), nearest first.
    terminals: Vec<Vec<u32>>,
    /// Ids for its panes' agents.
    ids: HashMap<String, u64>,
    /// The panes of the tab it shows, where each is across its terminal.
    layout: Option<herdr::Layout>,
    /// The window that had the keyboard as the user last sent a prompt to
    /// one of its agents, when that window is one of its terminal's: of a
    /// terminal process with several windows, the one it shows (bar.md,
    /// "A terminal process with several windows").
    prompted: Option<WindowId>,
}

impl Herdr {
    /// What session `name` said, at `now`.
    fn heard(&mut self, name: &str, news: News, now: u64) {
        match news {
            News::Agents {
                agents,
                terminals,
                layout,
            } => {
                self.running = true;
                self.layout = layout;
                let before: HashMap<String, (Option<State>, u64)> = self
                    .agents
                    .drain(..)
                    .map(|(a, since)| (a.pane.clone(), (a.state, since)))
                    .collect();
                self.agents = agents
                    .into_iter()
                    .map(|a| {
                        let since = match before.get(&a.pane) {
                            Some((state, since)) if *state == a.state => *since,
                            _ => now,
                        };
                        (a, since)
                    })
                    .collect();
                self.terminals = clients_of(name, terminals);
                // A pane gone keeps no id: panes come and go all day, and
                // herdr may name a new one as an old one was.
                self.ids
                    .retain(|pane, _| self.agents.iter().any(|(a, _)| a.pane == *pane));
            }
            News::Names(names) => {
                for (agent, _) in &mut self.agents {
                    if let Some((_, name)) = names.iter().find(|(pane, _)| *pane == agent.pane) {
                        agent.name.clone_from(name);
                    }
                }
            }
            News::State { pane, state } => {
                if let Some((agent, since)) = self.agents.iter_mut().find(|(a, _)| a.pane == pane)
                    && agent.state != state
                {
                    agent.state = state;
                    *since = now;
                }
            }
            News::Focused(pane) => {
                for (agent, _) in &mut self.agents {
                    agent.focused = agent.pane == pane;
                }
            }
            News::Layout(layout) => self.layout = Some(layout),
            News::Gone => {
                self.running = false;
                self.agents.clear();
                self.terminals.clear();
                self.layout = None;
                self.ids.clear();
                self.prompted = None;
            }
        }
    }

    /// Its pane `pane`'s agent's id, given one the first time.
    fn id_of(&mut self, pane: &str, next_id: &mut u64) -> u64 {
        if let Some(id) = self.ids.get(pane) {
            return *id;
        }
        *next_id += 1;
        self.ids.insert(pane.to_owned(), *next_id);
        *next_id
    }
}

/// The clients of session `name` among `all`: the processes each runs
/// under.
fn clients_of(name: &str, all: Vec<herdr::Client>) -> Vec<Vec<u32>> {
    all.into_iter()
        .filter(|c| c.session == name)
        .map(|c| c.above)
        .collect()
}

/// A task "Lancer un agent" started an agent on: linked once an agent
/// whose ancestors hold `pid` (the terminal's process, set by its thread)
/// shows up, for [`LAUNCH_WAIT`].
#[derive(Debug)]
struct Launching {
    task: String,
    pid: Arc<std::sync::atomic::AtomicU32>,
    since: std::time::Instant,
}

/// How long a launched agent has to show up and take its task.
const LAUNCH_WAIT: Duration = Duration::from_secs(600);

/// The agents' sources and model.
#[derive(Debug, Default)]
pub struct Agents {
    list: Vec<Agent>,
    next_id: u64,
    tools: Option<Snapshot>,
    /// herdr's sessions, by name.
    herdr: BTreeMap<String, Herdr>,
    watcher: Option<Watcher>,
    places: Option<Places>,
    /// Each agent process's exit, watched on the loop.
    exits: HashMap<u32, RegistrationToken>,
    /// The control socket.
    pub socket: Option<PathBuf>,
    /// Something changed since the shell was last told.
    dirty: bool,
    told_tools: Option<Vec<AgentTool>>,
    pub told: Option<Vec<AgentShown>>,
    /// The agents' tasks as last told (#1016).
    told_tasks: Option<Vec<(u64, String)>>,
    /// The tasks held as last told (#1016).
    told_held: Option<Vec<String>>,
    /// "Lancer un agent"'s tasks, until their agent shows up (#1016).
    launches: Vec<Launching>,
    /// The Settings' Agents page's line as last told (6.16), and how many
    /// agents run.
    told_settings: Option<String>,
    running: usize,
    /// Codex's approval asked of the watcher this session.
    codex_heard: bool,
    /// The finished agents seen, by id: since when they were finished
    /// when seen (finished again later, they are not seen yet).
    seen: HashMap<u64, u64>,
    /// Commits of the agents' surfaces, for tests: none at rest.
    pub commits: u64,
    /// Good news of processes no agent is known for (#809).
    alone: Vec<NewsAlone>,
    /// The timer that takes good news off the rows once said.
    news_timer: Option<RegistrationToken>,
    /// For the threads that look for herdr's clients, and the MCP
    /// agents' settings' threads.
    pub(crate) sender: Option<channel::Sender<Heard>>,
    /// The worker reading what the agents left running (#831), and the
    /// timer that has it read again.
    children: Option<std::sync::mpsc::Sender<Vec<running::Job>>>,
    children_timer: Option<RegistrationToken>,
}

/// Starts the sources: the control socket always (`hocus agent` works in
/// tests too); the tools' watcher and herdr when the configuration says
/// where they are (never in tests, unless they give a home of their own).
pub fn start(handle: &LoopHandle<'static, App>, state: &mut Compositor) -> anyhow::Result<()> {
    let (sender, heard) = channel::channel::<Heard>();
    handle
        .insert_source(heard, |event, _, app| {
            if let Event::Msg(heard) = event {
                app.state.agents_heard(heard);
            }
        })
        .map_err(|err| err.error)
        .context("could not hear the agents")?;
    state.agents.sender = Some(sender.clone());
    state.agents.children = running::start(sender.clone());
    let path = hocus_agents::socket_path(&state.socket_path);
    if path.exists() {
        std::fs::remove_file(&path)
            .with_context(|| format!("could not remove {}", path.display()))?;
    }
    let listener = UnixListener::bind(&path)
        .with_context(|| format!("could not listen on {}", path.display()))?;
    let reports = sender.clone();
    std::thread::Builder::new()
        .name("agents' reports".to_owned())
        .spawn({
            let perf = state.perf.counters.clone();
            // Where an agent's process's environment is read (`/proc`, a
            // test's table of its own); without the agents' places, never.
            let processes = state
                .config
                .agent_places
                .as_ref()
                .map(|p| p.processes.clone());
            move || listen(&listener, &reports, &perf, processes.as_deref())
        })
        .context("could not start the agents' reports' thread")?;
    tracing::info!(control = %path.display(), "agents' control socket");
    state.agents.socket = Some(path);
    if let Some(places) = state.config.agent_places.clone() {
        let tools = sender.clone();
        match Watcher::start(places.clone(), move |seen| {
            let _ = tools.send(Heard::Tools(seen));
        }) {
            Ok(watcher) => state.agents.watcher = Some(watcher),
            Err(err) => tracing::warn!(%err, "cannot watch for the agents' tools"),
        }
        let herdr = std::sync::Mutex::new(sender);
        if let Err(err) = herdr::start_sessions(
            places.herdr_socket.clone(),
            places.herdr_sessions(),
            places.processes.clone(),
            Arc::new(move |session: &str, news| {
                herdr
                    .lock()
                    .is_ok_and(|s| s.send(Heard::Herdr(session.to_owned(), news)).is_ok())
            }),
        ) {
            tracing::warn!(%err, "cannot follow herdr");
        }
        state.agents.places = Some(places);
    }
    state.agents.dirty = true;
    Ok(())
}

/// Takes the reporting connections, one at a time: each is a few lines,
/// read for a second at most.
fn listen(
    listener: &UnixListener,
    sender: &channel::Sender<Heard>,
    perf: &hocus_perf::Counters,
    processes: Option<&std::path::Path>,
) {
    // The sessions' own names, each transcript read on from where it was
    // left (#886).
    let mut titles = hocus_agents::titles::Titles::default();
    for stream in listener.incoming() {
        let stream = match stream {
            Ok(stream) => stream,
            Err(err) => {
                tracing::warn!(%err, "could not take an agent's report");
                continue;
            }
        };
        if stream.set_read_timeout(Some(READ)).is_err() {
            continue;
        }
        let Ok(reader) = stream.try_clone() else {
            continue;
        };
        // Kept whole: a line that stays open (the Settings', an agent's)
        // is handed what it read past its first line, which a client may
        // send at once (#884).
        let mut reader = BufReader::new(reader);
        let mut read = String::new();
        for _ in 0..MOST_LINES {
            read.clear();
            if !matches!(reader.read_line(&mut read), Ok(n) if n > 0) {
                break;
            }
            let line = read.strip_suffix('\n').unwrap_or(&read);
            let line = line.strip_suffix('\r').unwrap_or(line).to_owned();
            // The Settings' page, for the day's performance (#655): noted
            // here, the loop never told.
            if let Some((pid, page)) = hocus_perf::record::settings_said(&line) {
                perf.settings(pid);
                if !page.is_empty() {
                    perf.event(hocus_perf::EventKind::SettingsPage, page);
                }
                continue;
            }
            if line.trim_end() == "msg screens" {
                // The Settings' line stays open, on threads of its own.
                let sender = sender.clone();
                let started = std::thread::Builder::new()
                    .name("settings' line".to_owned())
                    .spawn(move || crate::displays::serve(reader, sender));
                if let Err(err) = started {
                    tracing::warn!(%err, "the Settings' line is not served");
                }
                break;
            }
            if let Some(agent) = hocus_agents::mcp::agent_of(&line) {
                // An agent's line stays open, on threads of its own.
                let sender = sender.clone();
                let started = std::thread::Builder::new()
                    .name("mcp line".to_owned())
                    .spawn(move || crate::mcp::serve(reader, sender, agent));
                if let Err(err) = started {
                    tracing::warn!(%err, "an MCP agent's line is not served");
                }
                break;
            }
            if let Some(subscribing) = hocus_agents::events::Subscription::read(&line) {
                // The loop keeps it, and writes without waiting; a kind
                // that is not one is refused here.
                match subscribing {
                    Ok(wants) => {
                        if let Ok(kept) = stream.try_clone()
                            && sender.send(Heard::Subscribe(kept, wants)).is_err()
                        {
                            return;
                        }
                    }
                    Err(why) => {
                        let _ = stream.set_write_timeout(Some(READ));
                        let refusal = format!("{}{why}\n", hocus_agents::REFUSED);
                        let _ = (&stream).write_all(refusal.as_bytes());
                    }
                }
                break;
            }
            if line == hocus_agents::ACTIVATION_TOKEN {
                relay_asks(&stream, sender, Heard::RelayToken);
                break;
            }
            if let Some((app, address)) = hocus_agents::LinkHere::asked(&line) {
                let (app, address) = (app.to_owned(), address.to_owned());
                relay_asks(&stream, sender, move |pid, reply| Heard::LinkHere {
                    pid,
                    app,
                    address,
                    reply,
                });
                break;
            }
            if Question::of(&line) == Some(Question::InputDevices { follow: true }) {
                // The loop keeps it, and writes without waiting.
                if let Ok(kept) = stream.try_clone()
                    && sender.send(Heard::Follow(kept)).is_err()
                {
                    return;
                }
                break;
            }
            let asked = match hocus_agents::ProgramAsk::of(&line) {
                Some(ask) => Some(Asked::Program(ask)),
                None => Question::of(&line).map(Asked::Question),
            };
            if let Some(asked) = asked {
                // The loop answers; the answer is written back here, off
                // the loop. One question a connection.
                let (reply, answer) = std::sync::mpsc::channel();
                let heard = match asked {
                    Asked::Question(question) => Heard::Asked(question, reply),
                    // A program given is looked at here, on this thread:
                    // one that cannot run never reaches the loop.
                    Asked::Program(ask) => match crate::given::refusal(&ask) {
                        Some(refusal) => {
                            tracing::info!(
                                refusal = refusal.trim_end(),
                                "a program given is refused"
                            );
                            let _ = stream.set_write_timeout(Some(READ));
                            let _ = (&stream).write_all(refusal.as_bytes());
                            break;
                        }
                        None => Heard::Program(ask, reply),
                    },
                };
                if sender.send(heard).is_err() {
                    return;
                }
                if let Ok(text) = answer.recv_timeout(ANSWER) {
                    let _ = stream.set_write_timeout(Some(READ));
                    let _ = (&stream).write_all(text.as_bytes());
                }
                break;
            }
            if let Ok(ran) = line.parse::<hocus_agents::background::Ran>() {
                if sender.send(Heard::Ran(ran)).is_err() {
                    return;
                }
                continue;
            }
            if let Ok(news) = line.parse::<hocus_agents::Celebration>() {
                let ancestry = news
                    .pid
                    .map(hocus_agents::process::ancestry)
                    .unwrap_or_default();
                if sender.send(Heard::Celebrate(news, ancestry)).is_err() {
                    return;
                }
                continue;
            }
            match line.parse::<Report>() {
                Ok(report) => {
                    let ancestry = report
                        .pid
                        .map(hocus_agents::process::ancestry)
                        .unwrap_or_default();
                    // Where its program is, for its conversation to resume
                    // in a session whose `PATH` lacks it.
                    let program = processes
                        .zip(report.pid)
                        .filter(|_| report.conversation.cwd.is_some())
                        .zip(crate::resume::SavedAgent::program_for(report.source.name()))
                        .and_then(|((processes, pid), program)| {
                            crate::resume::program_of_process(processes, pid, program)
                        });
                    let title = report
                        .conversation
                        .transcript
                        .as_deref()
                        .filter(|_| report.source == Source::ClaudeCode)
                        .map(|t| titles.of(std::path::Path::new(t)));
                    if sender
                        .send(Heard::Report(report, ancestry, program, title))
                        .is_err()
                    {
                        // The loop is gone.
                        return;
                    }
                }
                Err(err) => tracing::debug!(%err, "a report that does not read"),
            }
        }
    }
}

/// The `xdg-open` relay's lines (#966, #1014): answered to the session's
/// user's own processes only (the socket is in their runtime directory;
/// this says so of each connection), by the loop, which makes the token
/// or sends the link.
fn relay_asks(
    stream: &UnixStream,
    sender: &channel::Sender<Heard>,
    heard: impl FnOnce(Option<u32>, std::sync::mpsc::Sender<String>) -> Heard,
) {
    let _ = stream.set_write_timeout(Some(READ));
    let peer = match rustix::net::sockopt::socket_peercred(stream) {
        Ok(peer) => peer,
        Err(err) => {
            tracing::debug!(%err, "the xdg-open relay's credentials could not be read");
            return;
        }
    };
    if peer.uid != rustix::process::getuid() {
        tracing::info!(
            uid = peer.uid.as_raw(),
            "an activation token refused to another user"
        );
        let refusal = format!("{}not the session's user\n", hocus_agents::REFUSED);
        let _ = (&*stream).write_all(refusal.as_bytes());
        return;
    }
    let pid = u32::try_from(peer.pid.as_raw_nonzero().get()).ok();
    let (reply, answer) = std::sync::mpsc::channel();
    if sender.send(heard(pid, reply)).is_err() {
        return;
    }
    if let Ok(text) = answer.recv_timeout(ANSWER) {
        let _ = (&*stream).write_all(text.as_bytes());
    }
}

/// What a control line asks.
enum Asked {
    Question(Question),
    Program(hocus_agents::ProgramAsk),
}

impl Compositor {
    fn agents_heard(&mut self, heard: Heard) {
        match heard {
            Heard::Program(ask, reply) => {
                let _ = reply.send(self.program_asked(ask));
                return;
            }
            Heard::RelayToken(pid, reply) => {
                let _ = reply.send(self.relay_token(pid));
                return;
            }
            Heard::LinkHere {
                pid,
                app,
                address,
                reply,
            } => {
                let _ = reply.send(self.link_here(pid, &app, &address).answer());
                return;
            }
            Heard::Report(report, ancestry, program, title) => {
                self.agent_reported(report, ancestry, program, title);
            }
            Heard::Celebrate(news, ancestry) => self.agent_celebrates(news, &ancestry),
            Heard::Tools(seen) => {
                tracing::debug!(?seen, "the agents' tools");
                self.agents.tools = Some(seen);
            }
            Heard::Herdr(session, news) => self.herdr_said(&session, news),
            Heard::Follow(stream) => {
                self.follow_input_devices(stream);
                return;
            }
            Heard::Subscribe(stream, wants) => {
                self.subscribe(stream, wants);
                return;
            }
            Heard::Terminals(terminals, going) => self.herdr_terminals(Some(terminals), going),
            Heard::Screens(heard) => self.displays_heard(heard),
            Heard::Mcp(from) => {
                self.mcp_heard(from);
                return;
            }
            Heard::Ran(ran) => self.agent_ran(ran),
            Heard::Running(found) => {
                self.agents_children_found(found);
                return;
            }
            Heard::Asked(Question::A11y, reply) => {
                // The shell answers, a moment later.
                self.ask_a11y(reply);
                return;
            }
            Heard::Asked(question, reply) => {
                let answer = match question {
                    Question::A11y => return,
                    Question::Version => hocus_agents::version_line(env!("CARGO_PKG_VERSION")),
                    Question::Idle => {
                        // What changed this turn, judged first.
                        self.flush_idle();
                        format!("{}{}", self.idle_said(), self.away_said())
                    }
                    Question::Outputs => {
                        // The layout this turn asked for, applied first.
                        format!("{}\n", self.displays_json())
                    }
                    Question::Lock => {
                        tracing::info!("hocus msg lock: the session locks");
                        self.lock_now();
                        "locked\n".to_owned()
                    }
                    Question::InputDevices { .. } => {
                        let said = self.input_devices.said();
                        if said.is_empty() {
                            "no mouse or touchpad\n".to_owned()
                        } else {
                            said
                        }
                    }
                };
                let _ = reply.send(answer);
                return;
            }
        }
        self.agents.dirty = true;
    }

    /// Now, in microseconds of `CLOCK_MONOTONIC`.
    fn now_us(&self) -> u64 {
        crate::panel::micros(Duration::from(self.clock.now()))
    }

    fn agent_reported(
        &mut self,
        report: Report,
        ancestry: Vec<u32>,
        program: Option<std::path::PathBuf>,
        title: Option<Option<hocus_agents::titles::CustomTitle>>,
    ) {
        let now = self.now_us();
        let key = (report.source, report.key.clone());
        // Its user sent it a prompt: the window with the keyboard then, its
        // own when its process is the nearest above the agent's that has
        // windows (its terminal's). Read only as a prompt comes.
        let prompted = report
            .conversation
            .prompt
            .is_some()
            .then(|| self.model.focused())
            .flatten()
            .map(|id| (id, self.windows_by_pid()));
        // An agent in one of a herdr session's panes, prompted in one of
        // that session's terminal's windows: the session's window then.
        let herdr_prompted = prompted.as_ref().and_then(|(window, windows)| {
            let pid = report.pid?;
            self.agents
                .herdr
                .iter()
                .find(|(_, h)| h.agents.iter().any(|(a, _)| a.pids.contains(&pid)))
                .filter(|(_, h)| Self::herdr_candidates(h, windows).contains(window))
                .map(|(name, _)| (name.clone(), *window))
        });
        if let Some((name, window)) = herdr_prompted
            && let Some(herdr) = self.agents.herdr.get_mut(&name)
        {
            if herdr.prompted != Some(window) {
                tracing::debug!(
                    window = window.0,
                    "a herdr session's window: the one its agent's prompt was typed in"
                );
            }
            herdr.prompted = Some(window);
        }
        let agents = &mut self.agents;
        let Some(state) = report.state else {
            // Its session ended.
            for agent in &mut agents.list {
                agent.keys.retain(|k| *k != key);
            }
            let gone: Vec<u64> = agents
                .list
                .iter()
                .filter(|a| a.keys.is_empty())
                .map(|a| a.id)
                .collect();
            tracing::debug!(?key, "an agent's session ended");
            self.forget_agents(&gone);
            return;
        };
        let at = agents
            .list
            .iter()
            .position(|a| a.keys.contains(&key))
            .or_else(|| {
                let pid = report.pid?;
                // The same process seen by another source: the same
                // agent. One source's keys are its own agents.
                agents.list.iter().position(|a| {
                    a.pids.contains(&pid) && !a.keys.iter().any(|(s, _)| *s == report.source)
                })
            });
        let fresh = at.is_none();
        let at = match at {
            Some(index) => index,
            None => {
                agents.next_id += 1;
                agents.list.push(Agent {
                    id: agents.next_id,
                    keys: Vec::new(),
                    pids: Vec::new(),
                    ancestry: Vec::new(),
                    name: report.name.clone(),
                    state,
                    since: now,
                    note: None,
                    tests: None,
                    green: None,
                    good: None,
                    conversation: hocus_agents::Conversation::default(),
                    running: running::Running::new(),
                    program: None,
                    prompted: None,
                    title: None,
                });
                agents.list.len() - 1
            }
        };
        // A Codex hook that is not its turn's end ran: its hooks were
        // approved in its `/hooks` (6.16).
        if report.source == Source::Codex
            && state != hocus_agents::State::Done
            && !agents.codex_heard
            && let Some(watcher) = &agents.watcher
        {
            agents.codex_heard = true;
            watcher.ask(hocus_agents::watch::Ask::CodexHeard);
        }
        let Some(agent) = agents.list.get_mut(at) else {
            return;
        };
        if !agent.keys.contains(&key) {
            agent.keys.push(key);
        }
        let changed = agent.state != state;
        agent.running.turned(agent.state, state);
        if agent.state != state {
            agent.state = state;
            agent.since = now;
        }
        // Its turn ended: what it left running is read (#831).
        let ended = ((changed || fresh) && state == State::Done).then_some(agent.id);
        // Its tests (#810): the last run of its turn counts; finished with
        // all of them passing, its fireworks go off. Its turn over, they
        // are forgotten: the next needs a run of its own.
        if report.tests.is_some() {
            agent.tests = report.tests;
        }
        let mut green = None;
        if changed && matches!(state, State::Done | State::Failed | State::Idle) {
            if let (State::Done, Some(TestRun::Passed(n))) = (state, agent.tests) {
                agent.green = Some((now, n));
                green = Some(agent.name.clone());
            }
            agent.tests = None;
        }
        agent.note = hocus_agents::next_note(agent.note.take(), changed, report.note);
        // A hook's agent keeps the folder it was first named by: a later
        // event's `cwd` may be a directory the agent went down into.
        if !report.name.is_empty() && (agent.name.is_empty() || report.source == Source::Command) {
            agent.name = report.name;
        }
        if !ancestry.is_empty() {
            agent.ancestry = ancestry;
        }
        if let Some((window, windows)) = prompted {
            if Self::terminal_windows(agent, &windows).is_some_and(|ws| ws.contains(&window)) {
                if agent.prompted != Some(window) {
                    tracing::debug!(
                        agent = agent.id,
                        window = window.0,
                        "an agent's window: the one its prompt was typed in"
                    );
                }
                agent.prompted = Some(window);
            } else {
                tracing::debug!(
                    agent = agent.id,
                    "a prompt with another application's window focused: its window stays"
                );
            }
        }
        // Its conversation (§8.1): the folder it started in, as its name;
        // its transcript as last said; the first prompt of its session.
        let said = report.conversation;
        let folder_new = agent.conversation.cwd.is_none() && said.cwd.is_some();
        if folder_new {
            agent.conversation.cwd.clone_from(&said.cwd);
        }
        if said.transcript.is_some() {
            agent.conversation.transcript = said.transcript;
        }
        if agent.conversation.prompt.is_none() {
            agent.conversation.prompt = said.prompt;
        }
        if program.is_some() {
            agent.program = program;
        }
        // Its transcript as it is now: a `/rename` since names it (#886).
        if let Some(title) = title {
            agent.title = title;
        }
        let folder = folder_new.then(|| agent.conversation.cwd.clone()).flatten();
        let new_pid = report.pid.filter(|p| !agent.pids.contains(p));
        if let Some(pid) = new_pid {
            agent.pids.push(pid);
            self.watch_exit(pid);
        }
        if let Some(name) = green {
            tracing::info!(name, "an agent finished, its tests passing");
            self.fireworks_go_off();
            self.camera_moment();
        }
        if let Some(id) = ended {
            self.agent_turn_ended(id);
        }
        if let Some(folder) = folder {
            // The folders the hooks named, which the project's form and
            // the launcher propose (§2.3).
            self.projects_job(crate::projects::Job::Folder(folder.into()));
        }
        // A conversation resuming hears its agent (§8.1).
        if matches!(report.source, Source::ClaudeCode | Source::Codex) {
            self.comeback_agent_heard(&report.key);
        }
    }

    /// The conversations of the agents of Claude Code and Codex whose
    /// window is known (docs/design/projects.md §8.1): each window's id, the
    /// conversation as a project keeps it, its agent's state, and the herdr
    /// session whose pane it runs in (#887).
    pub(crate) fn agent_conversations(&self) -> Vec<Conversation> {
        // Their windows as the bar finds them: above their processes, else
        // their herdr session's terminal's for an agent in one of its panes.
        let windows = self.windows_by_pid();
        let followed = self.herdr_followed();
        self.agents
            .list
            .iter()
            .filter_map(|agent| {
                let (saved, session) = self.agent_conversation(agent, followed)?;
                let own = Self::agent_own_window(agent, &windows);
                let window = own.or_else(|| {
                    session
                        .as_deref()
                        .and_then(|name| self.herdr_window(name, &windows).0)
                })?;
                Some(Conversation {
                    window,
                    agent: saved,
                    state: agent.state.name().to_owned(),
                    herdr: session.filter(|_| own.is_none()),
                })
            })
            .collect()
    }

    /// An agent's session, as a task's link names it (#1016): its tool's
    /// session id first, else what its first source calls it.
    fn session_of(agent: &Agent) -> Option<crate::task_agents::Session> {
        let (source, key) = agent
            .keys
            .iter()
            .find(|(s, _)| matches!(s, Source::ClaudeCode | Source::Codex))
            .or_else(|| agent.keys.first())?;
        Some(crate::task_agents::Session {
            source: source.name().to_owned(),
            key: key.clone(),
        })
    }

    /// The agent `hocus mcp` runs under, from its pids (itself, then its
    /// parents; the nearest agent first): its session, and how the user
    /// knows it ("Claude Code · hocus-site").
    pub(crate) fn agent_session_of(
        &self,
        from: &[u32],
    ) -> Option<(crate::task_agents::Session, String)> {
        let agent = from
            .iter()
            .find_map(|pid| self.agents.list.iter().find(|a| a.pids.contains(pid)))?;
        Self::session_named(agent)
    }

    /// An agent's session and how the user knows it.
    fn session_named(agent: &Agent) -> Option<(crate::task_agents::Session, String)> {
        let session = Self::session_of(agent)?;
        let tool = crate::resume::tool_title(&session.source).to_owned();
        let name = agent
            .title
            .as_ref()
            .map(|t| t.0.clone())
            .filter(|t| !t.is_empty())
            .unwrap_or_else(|| agent.name.clone());
        let name = if name.is_empty() {
            tool
        } else {
            format!("{tool} · {name}")
        };
        Some((session, name))
    }

    /// "Donner à ▸" (#1016, spec #1003 §4.1): task `task` given to agent
    /// `id` by the user. Its window comes with the keyboard and `prompt` is
    /// typed there, without `Enter`: the user adds a word and sends. The
    /// task is linked to the agent's session, the user's choice taking it
    /// from another agent's. Only an agent whose window is known.
    pub fn give_task(&mut self, id: u64, task: &str, prompt: &str) {
        let Some(listed) = self.agents_listed().into_iter().find(|a| a.shown.id == id) else {
            tracing::debug!(id, "a task given to an agent that is gone");
            return;
        };
        let window = WindowId(listed.shown.window);
        if listed.shown.window == 0 || !self.windows.contains_key(&window) {
            tracing::info!(id, "a task given to an agent without a window: not typed");
            return;
        }
        let named = [id, listed.from]
            .iter()
            .find_map(|i| self.agents.list.iter().find(|a| a.id == *i))
            .and_then(Self::session_named);
        if let Some((session, name)) = named {
            let links = &mut self.projects.task_agents;
            if links.task_of(&session) != Some(task) {
                links.release(task);
                if links.claim(task, &session, &name).is_ok() {
                    self.task_agents_changed();
                }
            }
        }
        self.go_to_agent(id, None);
        let typed = self.type_for_user(window, prompt);
        // What is typed is the user's: its length alone.
        tracing::info!(id, window = window.0, typed, "a task given to an agent");
    }

    /// "Lancer un agent" (#1016, spec #1003 §4.1): task `task` of project
    /// `project` started in a new agent. The project opens if it is
    /// closed, or shows; a terminal opens on its desktop, in its folder,
    /// running the agent `[agents] launch` says on `prompt`. The task is
    /// linked to the agent once it shows up ([`Self::launches_land`]),
    /// taken from another agent if one held it: the user's choice.
    pub fn launch_task(&mut self, task: &str, project: &str, prompt: &str) {
        let Some(at) = self.project_at(project) else {
            tracing::info!("a task launched for a project that is gone");
            return;
        };
        let Some(found) = self.projects.list.get(at) else {
            return;
        };
        let folder = found.folder.clone();
        if found.open.is_some() {
            self.project_go(project);
        } else {
            let output = self
                .output_under_pointer()
                .map(|o| o.name())
                .unwrap_or_default();
            if let Err(why) = self.project_open(project, &output) {
                tracing::info!(why, "a task launched for a project that does not open");
                return;
            }
        }
        let tools = self.agent_tools();
        let plugged = |name: &str| {
            tools
                .iter()
                .any(|t| t.tool == name && t.state == ToolState::Plugged)
        };
        let agents = &self.config.agents;
        let with = agents.launch_with((plugged("claude-code"), plugged("codex")));
        let line = agents.launch_line(with, prompt);
        let pid = Arc::new(std::sync::atomic::AtomicU32::new(0));
        self.agents.launches.push(Launching {
            task: task.to_owned(),
            pid: pid.clone(),
            since: std::time::Instant::now(),
        });
        tracing::info!(?with, "an agent launched on a task");
        crate::programs::spawn_agent_terminal(
            self.config.programs.terminal.clone(),
            folder,
            line,
            crate::programs::Env::of(self),
            pid,
        );
    }

    /// The launched agents that showed up take their tasks; those that
    /// did not in [`LAUNCH_WAIT`] are forgotten.
    fn launches_land(&mut self) {
        if self.agents.launches.is_empty() {
            return;
        }
        let mut changed = false;
        for launching in std::mem::take(&mut self.agents.launches) {
            let pid = launching.pid.load(std::sync::atomic::Ordering::Relaxed);
            let agent = (pid != 0)
                .then(|| {
                    self.agents
                        .list
                        .iter()
                        .find(|a| a.pids.contains(&pid) || a.ancestry.contains(&pid))
                })
                .flatten()
                .and_then(Self::session_named);
            match agent {
                Some((session, name)) => {
                    let links = &mut self.projects.task_agents;
                    links.release(&launching.task);
                    changed |= links.claim(&launching.task, &session, &name).is_ok();
                    tracing::info!(pid, "a launched agent takes its task");
                }
                None if launching.since.elapsed() > LAUNCH_WAIT => {
                    tracing::info!(pid, "a launched agent never showed up");
                }
                None => self.agents.launches.push(launching),
            }
        }
        if changed {
            self.task_agents_changed();
        }
    }

    /// The task each agent known works on (#1016), by its id.
    pub(crate) fn agents_on_tasks(&self) -> Vec<(u64, String)> {
        let links = &self.projects.task_agents;
        self.agents
            .list
            .iter()
            .filter_map(|a| {
                let session = Self::session_of(a)?;
                links.task_of(&session).map(|t| (a.id, t.to_owned()))
            })
            .collect()
    }

    /// The links changed: written, and the shell told.
    pub(crate) fn task_agents_changed(&mut self) {
        if let Some(worker) = &self.projects.worker {
            let text = self.projects.task_agents.text();
            if worker.send(crate::projects::Job::TaskAgents(text)).is_err() {
                tracing::warn!("the projects' thread is gone: the tasks' agents not written");
            }
        }
        self.agents.dirty = true;
    }

    /// The conversations of the agents in herdr's panes, by their
    /// session's name, whatever window shows it (#967: a terminal read
    /// as the session ends shows a session herdr's follower may not know
    /// it does).
    pub(crate) fn herdr_agents(&self) -> Vec<(String, crate::resume::SavedAgent)> {
        let followed = self.herdr_followed();
        self.agents
            .list
            .iter()
            .filter_map(|agent| {
                let (saved, session) = self.agent_conversation(agent, followed)?;
                Some((session?, saved))
            })
            .collect()
    }

    /// Agent `agent`'s conversation, of Claude Code or Codex, as a project
    /// keeps it; the herdr session whose pane it runs in, herdr
    /// `followed`.
    fn agent_conversation(
        &self,
        agent: &Agent,
        followed: bool,
    ) -> Option<(crate::resume::SavedAgent, Option<String>)> {
        let session = self
            .agents
            .herdr
            .iter()
            .filter(|_| followed)
            .find(|(_, h)| {
                h.agents
                    .iter()
                    .any(|(pane, _)| pane.pids.iter().any(|p| agent.pids.contains(p)))
            })
            .map(|(name, _)| name.clone());
        let (source, key) = agent
            .keys
            .iter()
            .find(|(s, _)| matches!(s, Source::ClaudeCode | Source::Codex))?;
        let c = &agent.conversation;
        let saved = crate::resume::SavedAgent {
            tool: source.name().to_owned(),
            session: key.clone(),
            folder: c.cwd.clone()?.into(),
            transcript: c.transcript.clone().unwrap_or_default().into(),
            first_prompt: c.prompt.clone().unwrap_or_default(),
            program: agent.program.clone(),
        };
        Some((saved, session))
    }

    /// The window of each herdr session followed that has one, and its
    /// name (#887): a project whose desktop holds it keeps the session.
    pub(crate) fn herdr_session_windows(&self) -> Vec<(WindowId, String)> {
        if !self.herdr_followed() {
            return Vec::new();
        }
        let windows = self.windows_by_pid();
        self.agents
            .herdr
            .iter()
            .filter(|(_, h)| h.running)
            .filter_map(|(name, _)| Some((self.herdr_window(name, &windows).0?, name.clone())))
            .collect()
    }

    /// Good news (#809): the row of the agent whose process (or one above
    /// it) has it says why, else a row of its own; the confetti fly.
    fn agent_celebrates(&mut self, news: hocus_agents::Celebration, ancestry: &[u32]) {
        let until = self.now() + GOOD_NEWS;
        let theirs = |a: &Agent| {
            news.pid.is_some_and(|p| a.pids.contains(&p))
                || ancestry.iter().any(|p| a.pids.contains(p))
        };
        let who = match self.agents.list.iter_mut().find(|a| theirs(a)) {
            Some(agent) => {
                agent.good = Some((news.why.clone(), until));
                agent.name.clone()
            }
            None => {
                self.agents.next_id += 1;
                let name = if news.name.is_empty() {
                    "agent".to_owned()
                } else {
                    news.name.clone()
                };
                self.agents.alone.push(NewsAlone {
                    id: self.agents.next_id,
                    name: name.clone(),
                    why: news.why.clone(),
                    until,
                });
                name
            }
        };
        // Never its news in the journal: its text is the agent's.
        tracing::info!(who, "an agent has good news");
        self.agents.dirty = true;
        self.news_timer();
        self.confetti_go_off();
        self.camera_moment();
    }

    /// The timer that takes the good news said long enough off the rows.
    fn news_timer(&mut self) {
        if let Some(token) = self.agents.news_timer.take() {
            self.loop_handle.remove(token);
        }
        let now = self.now();
        let next = self
            .agents
            .list
            .iter()
            .filter_map(|a| a.good.as_ref().map(|(_, until)| *until))
            .chain(self.agents.alone.iter().map(|a| a.until))
            .min();
        let Some(next) = next else {
            return;
        };
        let timer = smithay::reexports::calloop::timer::Timer::from_duration(
            next.saturating_sub(now) + Duration::from_millis(1),
        );
        match self.loop_handle.insert_source(timer, |_, _, app| {
            app.state.agents.news_timer = None;
            app.state.news_said();
            smithay::reexports::calloop::timer::TimeoutAction::Drop
        }) {
            Ok(token) => self.agents.news_timer = Some(token),
            Err(err) => tracing::warn!(%err.error, "no timer for the agents' good news"),
        }
    }

    /// The good news said long enough leaves the rows.
    pub(crate) fn news_said(&mut self) {
        let now = self.now();
        for agent in &mut self.agents.list {
            if agent.good.as_ref().is_some_and(|(_, until)| *until <= now) {
                agent.good = None;
                self.agents.dirty = true;
            }
        }
        let before = self.agents.alone.len();
        self.agents.alone.retain(|a| a.until > now);
        self.agents.dirty |= self.agents.alone.len() != before;
        self.news_timer();
    }

    /// Process `pid`'s end forgets its agents.
    fn watch_exit(&mut self, pid: u32) {
        if self.agents.exits.contains_key(&pid) {
            return;
        }
        let fd = match hocus_agents::process::exit_of(pid) {
            Ok(fd) => fd,
            // It ended before its report was read (a one-shot run's last
            // hook): its end is heard now, or its agent would stay for
            // the session (#827). Gone from the processes read too: the
            // tests' are of their own.
            Err(err)
                if err.raw_os_error() == Some(rustix::io::Errno::SRCH.raw_os_error())
                    && self.process_gone(pid) =>
            {
                tracing::debug!(pid, "an agent's process ended before it was watched");
                self.loop_handle
                    .insert_idle(move |app| app.state.agent_process_ended(pid));
                return;
            }
            Err(err) => {
                tracing::debug!(pid, %err, "cannot watch an agent's process");
                return;
            }
        };
        let token = self.loop_handle.insert_source(
            Generic::new(Arc::new(fd), Interest::READ, Mode::OneShot),
            move |_, _, app| {
                app.state.agent_process_ended(pid);
                Ok(PostAction::Remove)
            },
        );
        match token {
            Ok(token) => {
                self.agents.exits.insert(pid, token);
            }
            Err(err) => tracing::warn!(%err.error, "cannot watch an agent's process"),
        }
    }

    /// Process `pid` is not among the processes the agents are read from
    /// (`/proc`, the tests' own).
    fn process_gone(&self, pid: u32) -> bool {
        let processes = self.agents.places.as_ref().map_or_else(
            || PathBuf::from(hocus_agents::process::PROC),
            |places| places.processes.clone(),
        );
        !processes.join(pid.to_string()).exists()
    }

    fn agent_process_ended(&mut self, pid: u32) {
        self.agents.exits.remove(&pid);
        let gone: Vec<u64> = self
            .agents
            .list
            .iter()
            .filter(|a| a.pids.contains(&pid))
            .map(|a| a.id)
            .collect();
        tracing::debug!(pid, ?gone, "an agent's process ended");
        self.forget_agents(&gone);
        self.agents.dirty = true;
    }

    fn forget_agents(&mut self, ids: &[u64]) {
        let (gone, kept): (Vec<Agent>, Vec<Agent>) = std::mem::take(&mut self.agents.list)
            .into_iter()
            .partition(|a| ids.contains(&a.id));
        self.agents.list = kept;
        for pid in gone.iter().flat_map(|a| a.pids.iter()) {
            let used = self.agents.list.iter().any(|a| a.pids.contains(pid));
            if !used && let Some(token) = self.agents.exits.remove(pid) {
                self.loop_handle.remove(token);
            }
        }
    }

    fn herdr_said(&mut self, session: &str, news: News) {
        let now = self.now_us();
        self.agents
            .herdr
            .entry(session.to_owned())
            .or_default()
            .heard(session, news, now);
    }

    /// Whether herdr runs: one of its sessions does.
    fn herdr_running(&self) -> bool {
        self.agents.herdr.values().any(|h| h.running)
    }

    /// Whether herdr's agents are followed: it runs, and was not declined.
    fn herdr_followed(&self) -> bool {
        self.herdr_running() && !self.agents.tools.is_some_and(|t| t.herdr_declined)
    }

    /// The tools as the shell shows them.
    pub fn agent_tools(&self) -> Vec<AgentTool> {
        let shown = |seen: Seen| match seen {
            Seen::Absent => ToolState::Absent,
            Seen::Found => ToolState::Found,
            Seen::Declined => ToolState::Declined,
            Seen::Plugged => ToolState::Plugged,
        };
        let tools = self.agents.tools;
        let file = |tool: Tool| {
            self.agents
                .places
                .as_ref()
                .map(|p| p.settings_shown(tool))
                .unwrap_or_default()
        };
        let mut out: Vec<AgentTool> = [Tool::ClaudeCode, Tool::Codex]
            .into_iter()
            .map(|tool| AgentTool {
                tool: tool.word().to_owned(),
                state: tools.map_or(ToolState::Absent, |t| shown(t.of(tool))),
                file: file(tool),
            })
            .collect();
        let herdr = match (
            self.herdr_running(),
            tools.is_some_and(|t| t.herdr_declined),
        ) {
            (true, false) => ToolState::Running,
            (true, true) => ToolState::Ignored,
            (false, _) => ToolState::Stopped,
        };
        out.push(AgentTool {
            tool: "herdr".to_owned(),
            state: herdr,
            file: String::new(),
        });
        out
    }

    /// The agents as the shell shows them: the hooks' and the commands',
    /// and herdr's when it is followed, one agent where they share a
    /// process; the most recent state wins.
    pub fn agents_shown(&mut self) -> Vec<AgentShown> {
        self.agents_listed().into_iter().map(|l| l.shown).collect()
    }

    /// The same, with how each one's window was found.
    fn agents_listed(&mut self) -> Vec<Listed> {
        let windows = self.windows_by_pid();
        let own = |agent: &Agent| Self::agent_own_window(agent, &windows);
        let followed = self.herdr_followed();
        // Each running herdr session's window, and how it was found.
        let sessions: BTreeMap<String, (Option<WindowId>, How)> = if followed {
            self.agents
                .herdr
                .iter()
                .filter(|(_, h)| h.running)
                .map(|(name, _)| (name.clone(), self.herdr_window(name, &windows)))
                .collect()
        } else {
            BTreeMap::new()
        };
        // An agent in one of a herdr session's panes whose own processes
        // reach no window: that session's terminal's, which shows it when
        // its pane is the one focused.
        let in_herdr = |session: &str, focused: bool| match sessions.get(session) {
            Some((Some(w), how)) => (w.0, *how, focused),
            Some((None, how)) => (0, *how, false),
            None => (0, How::None("no herdr client found"), false),
        };
        let mut shown: Vec<Listed> = Vec::new();
        let mut merged: Vec<(String, String)> = Vec::new();
        for agent in &self.agents.list {
            let mut sources: Vec<Source> = agent.keys.iter().map(|(s, _)| *s).collect();
            let (mut state, mut since) = (agent.state, agent.since);
            // The hook's note, while its state is the one shown.
            let mut note = agent.note.clone();
            let (mut herdr_name, mut herdr_folder) = (None, None);
            let mut pane_focused = None;
            let mut pids = agent.pids.clone();
            let running = self.agents.herdr.iter().filter(|(_, h)| h.running);
            for (session, herdr) in running.filter(|_| followed) {
                for (pane, herdr_since) in &herdr.agents {
                    if pane.pids.iter().any(|p| agent.pids.contains(p)) {
                        merged.push((session.clone(), pane.pane.clone()));
                        sources.push(Source::Herdr);
                        herdr_name = pane.name.as_deref();
                        herdr_folder = pane.folder.as_deref();
                        pane_focused = Some((session.as_str(), pane.focused));
                        pids.extend(pane.pids.iter().filter(|p| !agent.pids.contains(p)));
                        if let Some(herdr_state) = pane.state
                            && *herdr_since > since
                        {
                            state = herdr_state;
                            since = *herdr_since;
                            note = None;
                        }
                    }
                }
            }
            sources.sort_unstable();
            sources.dedup();
            // Something it started still runs (#831): told `done` until
            // seen ([`Compositor::mark_seen`]); herdr's `idle`, once its
            // pane was looked at, is that seen.
            let behind = agent.state == State::Background
                || (agent.state == State::Done && agent.running.any());
            let word = match state {
                State::Background => State::Done.name(),
                State::Idle if behind => BACKGROUND,
                state => state.name(),
            };
            let source: Vec<&str> = sources.iter().map(|s| s.name()).collect();
            let name = hocus_agents::agent_name(
                agent.title.as_ref().map(|t| t.0.as_str()),
                herdr_name,
                Some(&agent.name),
                herdr_folder,
            )
            .or_else(|| agent.keys.first().map(|(_, key)| key.clone()))
            .unwrap_or_default();
            let (window, how, looks) = match (own(agent), pane_focused) {
                (Some(w), _) => (w.0, How::Own, true),
                (None, Some((session, focused))) => in_herdr(session, focused),
                (None, None) => (0, How::None("no window above its process"), false),
            };
            // Its good news while said; else its tests passing, while the
            // finish they came with is the state shown.
            let news = match (&agent.good, agent.green) {
                (Some((why, _)), _) => Some(AgentNews::Good { why: why.clone() }),
                (None, Some((at, tests))) if at == since && state == State::Done => {
                    Some(AgentNews::TestsPassed { tests })
                }
                _ => None,
            };
            shown.push(Listed {
                shown: AgentShown {
                    id: agent.id,
                    state: word.to_owned(),
                    since,
                    source: source.join("+"),
                    window,
                    name,
                    note,
                    news,
                },
                how,
                looks,
                behind,
                above: agent
                    .ancestry
                    .iter()
                    .copied()
                    .filter(|p| !pids.contains(p))
                    .collect(),
                pids,
                from: agent.id,
            });
        }
        for alone in &self.agents.alone {
            shown.push(Listed {
                shown: AgentShown {
                    id: alone.id,
                    state: State::Idle.name().to_owned(),
                    since: 0,
                    source: Source::Command.name().to_owned(),
                    window: 0,
                    name: alone.name.clone(),
                    note: None,
                    news: Some(AgentNews::Good {
                        why: alone.why.clone(),
                    }),
                },
                how: How::None("good news alone"),
                looks: false,
                behind: false,
                pids: Vec::new(),
                above: Vec::new(),
                from: alone.id,
            });
        }
        if followed {
            type Pending = (String, String, String, State, u64, bool, Vec<u32>);
            let pending: Vec<Pending> = self
                .agents
                .herdr
                .iter()
                .filter(|(_, h)| h.running)
                .flat_map(|(session, h)| h.agents.iter().map(move |a| (session, a)))
                .filter(|(session, (a, _))| {
                    !merged.iter().any(|(s, p)| s == *session && *p == a.pane)
                })
                .map(|(session, (a, since))| {
                    let name = hocus_agents::agent_name(
                        None,
                        a.name.as_deref(),
                        a.folder.as_deref(),
                        None,
                    )
                    .unwrap_or_else(|| a.pane.clone());
                    (
                        session.clone(),
                        a.pane.clone(),
                        name,
                        a.state.unwrap_or(State::Idle),
                        *since,
                        a.focused,
                        a.pids.clone(),
                    )
                })
                .collect();
            for (session, pane, name, state, since, focused, pids) in pending {
                let Agents { herdr, next_id, .. } = &mut self.agents;
                let Some(id) = herdr.get_mut(&session).map(|h| h.id_of(&pane, next_id)) else {
                    continue;
                };
                let (window, how, looks) = in_herdr(&session, focused);
                shown.push(Listed {
                    shown: AgentShown {
                        id,
                        state: state.name().to_owned(),
                        since,
                        source: Source::Herdr.name().to_owned(),
                        window,
                        name,
                        // herdr says no more than its state.
                        note: None,
                        news: None,
                    },
                    how,
                    looks,
                    behind: false,
                    pids,
                    above: Vec::new(),
                    from: id,
                });
            }
        }
        shown.sort_by_key(|a| a.shown.id);
        self.mark_seen(&mut shown);
        // Seen, its tests passing are said no more.
        for listed in &mut shown {
            if matches!(listed.shown.news, Some(AgentNews::TestsPassed { .. }))
                && listed.shown.state != State::Done.name()
            {
                listed.shown.news = None;
            }
        }
        fold_started(shown)
    }

    /// The windows of herdr session `herdr`'s terminals: of the nearest
    /// process above each of its clients that has some, all of them.
    fn herdr_candidates(herdr: &Herdr, windows: &BTreeMap<u32, Vec<WindowId>>) -> Vec<WindowId> {
        herdr
            .terminals
            .iter()
            .filter_map(|above| above.iter().find_map(|pid| windows.get(pid)))
            .flatten()
            .copied()
            .collect()
    }

    /// herdr session `session`'s terminal's window, and how it was found
    /// (#887): of the windows of the nearest process above each of its
    /// clients (told apart from other sessions' by their command lines)
    /// that has some, the only one; else the one its agent's prompt was
    /// last typed in; else, of those whose title names this session if
    /// any, else of those whose title names herdr, the most recently
    /// focused.
    fn herdr_window(
        &self,
        session: &str,
        windows: &BTreeMap<u32, Vec<WindowId>>,
    ) -> (Option<WindowId>, How) {
        let Some(herdr) = self
            .agents
            .herdr
            .get(session)
            .filter(|h| !h.terminals.is_empty())
        else {
            return (None, How::None("no herdr client found"));
        };
        let theirs = Self::herdr_candidates(herdr, windows);
        let candidates: Vec<(WindowId, String)> = self
            .model
            .stack()
            .iter()
            .filter(|w| theirs.contains(w))
            .map(|w| (*w, crate::windows::title_of(self, *w)))
            .collect();
        if candidates.len() > 1
            && let Some(window) = herdr
                .prompted
                .filter(|w| candidates.iter().any(|(c, _)| c == w))
        {
            return (Some(window), How::Herdr(Pick::Prompted));
        }
        let named: Vec<(WindowId, bool)> = candidates
            .iter()
            .filter(|(_, title)| names_session(title, session))
            .map(|(w, _)| (*w, true))
            .collect();
        let candidates: Vec<(WindowId, bool)> = if named.is_empty() {
            candidates
                .iter()
                .map(|(w, title)| (*w, names_herdr(title)))
                .collect()
        } else {
            named
        };
        match pick(&candidates, self.model.recent()) {
            Some((window, how)) => (Some(window), How::Herdr(how)),
            None => (None, How::None("no window above herdr's clients")),
        }
    }

    /// The agents as the halo sees them (4.4): an agent is looked at when
    /// its window has the keyboard and shows it, as a finished one is seen
    /// (herdr's terminal shows only herdr's focused pane).
    fn halo_seen(&self, listed: &[Listed]) -> Vec<crate::halo::Seen> {
        let focused = self.model.focused().map(|w| w.0);
        listed
            .iter()
            .map(
                |Listed {
                     shown: agent,
                     looks,
                     ..
                 }| crate::halo::Seen {
                    id: agent.id,
                    concern: crate::halo::Concern::of_agent(&agent.state),
                    since: Duration::from_micros(agent.since),
                    looked_at: agent.window != 0 && *looks && focused == Some(agent.window),
                },
            )
            .collect()
    }

    /// The finished agents among `listed` whose window has the keyboard
    /// and shows them are seen; those seen say so: `background` while
    /// something they started runs (#831), else `seen`.
    fn mark_seen(&mut self, listed: &mut [Listed]) {
        let focused = self.model.focused().map(|w| w.0);
        let seen = &mut self.agents.seen;
        seen.retain(|id, _| listed.iter().any(|a| a.shown.id == *id));
        for Listed {
            shown: agent,
            looks,
            behind,
            ..
        } in listed
            .iter_mut()
            .filter(|a| a.shown.state == State::Done.name())
        {
            if agent.window != 0 && *looks && focused == Some(agent.window) {
                seen.insert(agent.id, agent.since);
            }
            if seen.get(&agent.id) == Some(&agent.since) {
                let word = if *behind { BACKGROUND } else { SEEN };
                word.clone_into(&mut agent.state);
            }
        }
    }

    /// The user goes to agent `id` from its `row`: its window, if it has
    /// one, on its desktop with the keyboard, the streak running from the
    /// row to it in the row's colour (4.3); herdr's pane selected when it
    /// is herdr's; finished, it is seen.
    pub fn go_to_agent(&mut self, id: u64, row: Option<Row>) {
        // Its panda goes back at once, gone or not (§8 step 5, 4.5).
        self.peek_gone_to(id);
        let Some(listed) = self.agents_listed().into_iter().find(|a| a.shown.id == id) else {
            tracing::debug!(id, "the shell goes to an agent that is gone");
            return;
        };
        let agent = &listed.shown;
        // Of an agent it started whose state it shows (#1008), that
        // agent's finish is the one seen.
        if agent.state == State::Done.name() {
            self.agents.seen.insert(listed.from, agent.since);
        }
        // Its good news, looked at, is said (#809).
        for a in self
            .agents
            .list
            .iter_mut()
            .filter(|a| a.id == id || a.id == listed.from)
        {
            a.good = None;
        }
        self.agents.alone.retain(|a| a.id != id);
        // Its halo ends (§8 step 5), whatever it waits for or failed at.
        self.halo.acknowledge(id);
        let going = GoingTo {
            id,
            row,
            colour: crate::going::colour(&agent.state),
        };
        match self.herdr_pane(id) {
            Some((session, pane)) if listed.how != How::Own => {
                self.select_herdr_pane(&session, pane);
                // Its window is herdr's terminal's: its clients are looked
                // for again, as one may have attached since its agents
                // were listed (herdr's server outlives them).
                self.look_for_herdr_terminals(Some(going));
            }
            pane => {
                if let Some((session, pane)) = pane {
                    self.select_herdr_pane(&session, pane);
                }
                self.go_to_agent_window(&listed, going);
            }
        }
        self.agents.dirty = true;
    }

    /// The go-to's window, if the agent has one, with the keyboard and
    /// the streak; said in the journal either way (never the agent's
    /// name: its text is the user's).
    fn go_to_agent_window(&mut self, listed: &Listed, going: GoingTo) {
        let agent = &listed.shown;
        let window = WindowId(agent.window);
        if agent.window != 0 && self.windows.contains_key(&window) {
            tracing::info!(
                id = agent.id,
                source = agent.source,
                window = agent.window,
                how = listed.how.says(),
                "going to an agent's window"
            );
            let from = going.row.and_then(|row| self.row_start(&row));
            self.go_to(window, from, going.colour);
        } else {
            tracing::info!(
                id = agent.id,
                source = agent.source,
                why = listed.how.says(),
                "going to an agent: no window"
            );
        }
    }

    /// herdr's clients looked for on a thread (it reads every process),
    /// then `going` goes on.
    fn look_for_herdr_terminals(&mut self, going: Option<GoingTo>) {
        let (Some(sender), Some(proc)) = (
            self.agents.sender.clone(),
            self.agents.places.as_ref().map(|p| p.processes.clone()),
        ) else {
            if let Some(going) = going {
                self.herdr_terminals(None, Some(going));
            }
            return;
        };
        crate::programs::on_a_thread("herdr's clients".to_owned(), move || {
            let terminals = herdr::terminal_processes(&proc);
            let _ = sender.send(Heard::Terminals(terminals, going));
        });
    }

    /// herdr's clients as just found; the go-to that waited for them goes
    /// to their terminal's window.
    fn herdr_terminals(&mut self, terminals: Option<Vec<herdr::Client>>, going: Option<GoingTo>) {
        if let Some(terminals) = terminals {
            for (name, herdr) in self.agents.herdr.iter_mut().filter(|(_, h)| h.running) {
                herdr.terminals = clients_of(name, terminals.clone());
            }
        }
        let Some(going) = going else {
            return;
        };
        match self
            .agents_listed()
            .into_iter()
            .find(|a| a.shown.id == going.id)
        {
            Some(listed) => self.go_to_agent_window(&listed, going),
            None => tracing::debug!(id = going.id, "the agent gone to is gone"),
        }
    }

    /// Where the streak starts from `row`, global: its edge toward the
    /// windows, at its middle. The shell knows where the row is in its bar,
    /// the compositor where the bar is.
    fn row_start(&self, row: &Row) -> Option<(f64, f64)> {
        let output = self.space.outputs().find(|o| o.name() == row.output)?;
        let screen = self.space.output_geometry(output)?;
        let edge = self.bar_edge();
        // The bar's frame starts at its right edge; on the left, the
        // streak leaves from the row's right edge, toward the windows.
        let x = match self.bar_side() {
            hocus_link::Side::Right => screen.loc.x + screen.size.w - edge + row.x,
            hocus_link::Side::Left => {
                let bar = self.bar_width(&row.output).unwrap_or(0);
                screen.loc.x + edge + bar + row.x + row.width
            }
        };
        Some((
            f64::from(x),
            f64::from(screen.loc.y + edge + row.y) + f64::from(row.height) / 2.0,
        ))
    }

    /// Agent `id`'s herdr session and pane, when it is herdr's (its own, or
    /// a hook's agent in one of its panes) and herdr is followed.
    fn herdr_pane(&self, id: u64) -> Option<(String, String)> {
        if !self.herdr_followed() {
            return None;
        }
        let sessions = self.agents.herdr.iter().filter(|(_, h)| h.running);
        for (name, herdr) in sessions.clone() {
            let listed = |pane: &String| herdr.agents.iter().any(|(a, _)| a.pane == *pane);
            if let Some((pane, _)) = herdr.ids.iter().find(|(p, i)| **i == id && listed(p)) {
                return Some((name.clone(), pane.clone()));
            }
        }
        let agent = self.agents.list.iter().find(|a| a.id == id)?;
        sessions
            .flat_map(|(name, h)| h.agents.iter().map(move |(pane, _)| (name, pane)))
            .find(|(_, pane)| pane.pids.iter().any(|p| agent.pids.contains(p)))
            .map(|(name, pane)| (name.clone(), pane.pane.clone()))
    }

    /// Where agent `id`'s pane is across herdr's terminal when herdr shows
    /// it (it is in the tab herdr shows, #796): its first column's share
    /// of the terminal's width, and its width's.
    pub(crate) fn herdr_pane_shown(&self, id: u64) -> Option<(f64, f64)> {
        let (session, pane) = self.herdr_pane(id)?;
        let layout = self.agents.herdr.get(&session)?.layout.as_ref()?;
        let columns = f64::from(layout.columns.max(1));
        layout
            .panes
            .iter()
            .find(|(p, _, _)| *p == pane)
            .map(|(_, x, w)| (f64::from(*x) / columns, f64::from(*w) / columns))
    }

    /// Whether agent `id` runs in one of herdr's panes.
    pub(crate) fn in_herdr(&self, id: u64) -> bool {
        self.herdr_pane(id).is_some()
    }

    /// herdr session `session` selects `pane` (§8 step 3), on its own
    /// socket (#887), on a thread: its socket is no work for the loop.
    fn select_herdr_pane(&self, session: &str, pane: String) {
        let Some(socket) = self
            .agents
            .places
            .as_ref()
            .map(|p| p.herdr_socket_of(session))
        else {
            return;
        };
        tracing::debug!(pane, "herdr selects the agent's pane");
        crate::programs::on_a_thread("herdr's pane".to_owned(), move || {
            if let Err(err) = herdr::select(&socket, &pane) {
                tracing::warn!(pane, %err, "herdr did not select the agent's pane");
            }
        });
    }

    /// The keyboard went to another window: a finished agent's may be
    /// seen now. herdr's clients are looked for again (off the loop): the
    /// window may be a terminal herdr attached to since.
    pub fn agents_focus_changed(&mut self) {
        let herdr_agents = self.agents.herdr.values().any(|h| !h.agents.is_empty());
        if !self.agents.list.is_empty() || herdr_agents {
            self.agents.dirty = true;
        }
        if self.herdr_followed() && herdr_agents {
            self.look_for_herdr_terminals(None);
        }
    }

    /// For tests: as if every agent had been in its state `by` longer.
    pub fn backdate_agents(&mut self, by: Duration) {
        let by = crate::panel::micros(by);
        for agent in &mut self.agents.list {
            agent.since = agent.since.saturating_sub(by);
        }
        for (_, since) in self
            .agents
            .herdr
            .values_mut()
            .flat_map(|h| h.agents.iter_mut())
        {
            *since = since.saturating_sub(by);
        }
        self.agents.dirty = true;
    }

    /// The mapped windows by their client's process, bottom first: the
    /// last one of each process is its topmost.
    /// Agent `agent`'s own window, `windows` by their processes: the one
    /// its last prompt was typed in while that window is still its
    /// process's, else the topmost of the first process above it that has
    /// windows.
    fn agent_own_window(agent: &Agent, windows: &BTreeMap<u32, Vec<WindowId>>) -> Option<WindowId> {
        let theirs = Self::terminal_windows(agent, windows)?;
        agent
            .prompted
            .filter(|w| theirs.contains(w))
            .or_else(|| theirs.last().copied())
    }

    /// The windows of the nearest process above `agent`'s that has some
    /// (its terminal's), `windows` by their processes.
    fn terminal_windows<'a>(
        agent: &Agent,
        windows: &'a BTreeMap<u32, Vec<WindowId>>,
    ) -> Option<&'a Vec<WindowId>> {
        agent.ancestry.iter().find_map(|pid| windows.get(pid))
    }

    pub(crate) fn windows_by_pid(&self) -> BTreeMap<u32, Vec<WindowId>> {
        let mut out: BTreeMap<u32, Vec<WindowId>> = BTreeMap::new();
        for id in self.model.stack() {
            let Some(managed) = self.windows.get(id) else {
                continue;
            };
            let pid = match managed.window.x11_surface() {
                Some(x11) => x11.pid(),
                None => managed.window.wl_surface().and_then(|surface| {
                    let client = self.display_handle.get_client(surface.id()).ok()?;
                    let credentials = client.get_credentials(&self.display_handle).ok()?;
                    u32::try_from(credentials.pid).ok()
                }),
            };
            if let Some(pid) = pid {
                out.entry(pid).or_default().push(*id);
            }
        }
        out
    }

    /// The halo and the shell are told what changed, once per turn of the
    /// loop.
    pub fn flush_agents(&mut self) {
        if !self.agents.dirty {
            return;
        }
        self.agents.dirty = false;
        self.launches_land();
        let listed = self.agents_listed();
        let seen = self.halo_seen(&listed);
        let agents: Vec<AgentShown> = listed.into_iter().map(|l| l.shown).collect();
        // The control socket's subscribers (docs/api.md).
        self.events_agents(&agents);
        self.halo_agents(&seen);
        // The overview's badges (8.5 A).
        self.overview_agents(&agents);
        // The creatures on their windows (#796).
        self.creatures_agents(&agents);
        self.agents.running = agents.len();
        self.agents_tell_settings();
        if !self.shell_linked() {
            // Told everything once it connects (`tell_agents`); nothing
            // peeks out meanwhile.
            self.halo.take_news();
            return;
        }
        let tools = self.agent_tools();
        if self.agents.told_tools.as_ref() != Some(&tools) {
            self.agents.told_tools = Some(tools.clone());
            self.tell_shell(ToShell::AgentTools(tools));
        }
        if self.agents.told.as_ref() != Some(&agents) {
            tracing::debug!(?agents, "the agents");
            self.agents.told = Some(agents.clone());
            self.tell_shell(ToShell::Agents(agents));
            // The lock's count of who waits (7.1).
            self.lock_agents_changed();
        }
        let tasks = self.agents_on_tasks();
        if self.agents.told_tasks.as_ref() != Some(&tasks) {
            tracing::debug!(agents = tasks.len(), "the agents' tasks");
            self.agents.told_tasks = Some(tasks.clone());
            self.tell_shell(ToShell::AgentsOnTasks(tasks));
        }
        let held = self.projects.task_agents.held();
        if self.agents.told_held.as_ref() != Some(&held) {
            tracing::debug!(tasks = held.len(), "the tasks held");
            self.agents.told_held = Some(held.clone());
            self.tell_shell(ToShell::TasksHeld(held));
        }
        // The panda peeking out (4.5), after the agents' line: its agent is
        // there.
        self.peek_follows();
        self.peek_news();
    }

    /// What the Settings' Agents page is told (6.16): each tool and its
    /// state, whether herdr is there and declined, whether Codex's hooks
    /// were approved, how many agents run. One JSON line.
    pub(crate) fn agents_settings_line(&self) -> String {
        let tools: Vec<serde_json::Value> = self
            .agent_tools()
            .into_iter()
            .map(|t| serde_json::json!({ "tool": t.tool, "state": t.state.name(), "file": t.file }))
            .collect();
        let snapshot = self.agents.tools;
        serde_json::json!({ "agent-tools": {
            "tools": tools,
            "watched": self.agents.places.is_some(),
            "herdr_found": snapshot.is_some_and(|t| t.herdr_found),
            "herdr_declined": snapshot.is_some_and(|t| t.herdr_declined),
            "codex_approved": snapshot.is_some_and(|t| t.codex_approved),
            "running": self.agents.running,
        } })
        .to_string()
    }

    /// The line a Settings' line opening is told, kept as told.
    pub(crate) fn agents_settings_opened(&mut self) -> String {
        let line = self.agents_settings_line();
        self.agents.told_settings = Some(line.clone());
        line
    }

    /// The Settings' lines told the tools again, if they changed.
    fn agents_tell_settings(&mut self) {
        if self.displays.sessions.is_empty() {
            return;
        }
        let line = self.agents_settings_line();
        if self.agents.told_settings.as_ref() == Some(&line) {
            return;
        }
        self.displays_send(None, &line);
        self.agents.told_settings = Some(line);
    }

    /// The shell connected: it is told everything again.
    pub fn tell_agents(&mut self) {
        self.agents.told_tools = None;
        self.agents.told = None;
        self.agents.told_tasks = None;
        self.agents.told_held = None;
        self.agents.dirty = true;
    }

    /// Windows came or went: the agents' windows may have.
    pub fn agents_windows_changed(&mut self) {
        if !self.agents.list.is_empty() || self.agents.herdr.values().any(|h| !h.agents.is_empty())
        {
            self.agents.dirty = true;
        }
    }

    /// The shell copies `text` (the Sources popover's command): the
    /// clipboard offers it, as a client's selection would be.
    pub fn copy_text(&mut self, text: String) {
        let types = [
            "text/plain;charset=utf-8",
            "text/plain",
            "UTF8_STRING",
            "TEXT",
            "STRING",
        ]
        .map(str::to_owned)
        .to_vec();
        tracing::debug!(text, "the shell copies");
        smithay::wayland::selection::data_device::set_data_device_selection(
            &self.display_handle,
            &self.seat,
            types,
            Some(Arc::from(text.into_bytes())),
        );
    }

    /// The user plugs a tool in, unplugs it, or declines them.
    pub fn agent_tools_asked(&mut self, ask: Ask) {
        match &self.agents.watcher {
            Some(watcher) => watcher.ask(ask),
            None => tracing::warn!(?ask, "no agents' tools here"),
        }
    }
}

/// A tool by the shell's word for it.
pub fn tool(word: &str) -> Option<Tool> {
    Tool::from_word(word)
}

/// Whether a window's title names herdr: its first word, as the shell
/// titles a terminal with the command it runs ("herdr", "herdr session
/// attach work"); not a file of that name being edited.
fn names_herdr(title: &str) -> bool {
    title
        .split_whitespace()
        .next()
        .is_some_and(|word| word.eq_ignore_ascii_case("herdr"))
}

/// Whether a window's title names herdr session `session`, as the shell
/// titles a terminal with the command it runs: "herdr --session work",
/// "herdr session attach work"; the default session's, "herdr" without
/// one.
fn names_session(title: &str, session: &str) -> bool {
    if !names_herdr(title) {
        return false;
    }
    let words: Vec<&str> = title.split_whitespace().skip(1).collect();
    let named = words.windows(2).find_map(|pair| match pair {
        ["--session" | "attach", name] => Some(*name),
        _ => None,
    });
    let named = named.or_else(|| words.iter().find_map(|w| w.strip_prefix("--session=")));
    match named {
        Some(name) => name == session,
        None => session == herdr::DEFAULT,
    }
}

/// An agent whose process descends from another listed agent's, in that
/// agent's window or in none, is that agent (#1008: a background agent a
/// Claude Code session starts reports from a process of its own): it has
/// no row of its own, and the most pressing of their states shows on the
/// other's, in the rows' order (4.1). Once it ends, the other's own state
/// shows again.
fn fold_started(listed: Vec<Listed>) -> Vec<Listed> {
    // The agent each one's process descends from, the one farthest up.
    let parent = |i: usize| -> Option<usize> {
        let child = listed.get(i)?;
        child.above.iter().rev().find_map(|pid| {
            listed.iter().enumerate().position(|(j, p)| {
                j != i
                    && p.pids.contains(pid)
                    && (child.shown.window == 0 || child.shown.window == p.shown.window)
            })
        })
    };
    let into: Vec<Option<usize>> = (0..listed.len())
        .map(|i| {
            // The topmost: one descends from one that may descend from
            // another; never more steps than agents.
            let mut at = parent(i)?;
            for _ in 0..listed.len() {
                match parent(at) {
                    Some(up) if up != i => at = up,
                    _ => break,
                }
            }
            Some(at)
        })
        .collect();
    if into.iter().all(Option::is_none) {
        return listed;
    }
    let mut kept: Vec<Option<Listed>> = listed.into_iter().map(Some).collect();
    for (i, root) in into.iter().enumerate() {
        // A row that is itself folded keeps nothing (a loop, which
        // processes never make).
        let Some(root) = root.filter(|r| into.get(*r).is_some_and(Option::is_none)) else {
            continue;
        };
        let Some(child) = kept.get_mut(i).and_then(Option::take) else {
            continue;
        };
        let Some(row) = kept.get_mut(root).and_then(Option::as_mut) else {
            continue;
        };
        tracing::debug!(
            agent = child.shown.id,
            into = row.shown.id,
            "an agent started by another, shown in its row"
        );
        if pressing(&child.shown.state) < pressing(&row.shown.state) {
            row.shown.state = child.shown.state;
            row.shown.since = child.shown.since;
            row.shown.note = child.shown.note;
            row.from = child.from;
        }
        if row.shown.news.is_none() {
            row.shown.news = child.shown.news;
        }
    }
    kept.into_iter().flatten().collect()
}

/// How pressing a state the shell is told is: the rows' order (4.1),
/// waiting first, resting last.
fn pressing(state: &str) -> u8 {
    match state {
        "waiting" => 0,
        "failed" => 1,
        "done" => 2,
        "working" => 3,
        BACKGROUND => 4,
        _ => 5,
    }
}

/// Among herdr's terminal's windows (`candidates`, bottom first, with
/// whether each one's title names herdr), the one to go to: the only one;
/// else, of those named herdr if any, the most recently focused
/// (`recent`, the most recent first), the topmost of those never focused.
fn pick(candidates: &[(WindowId, bool)], recent: &[WindowId]) -> Option<(WindowId, Pick)> {
    let titled: Vec<WindowId> = candidates
        .iter()
        .filter(|(_, titled)| *titled)
        .map(|(w, _)| *w)
        .collect();
    let all: Vec<WindowId> = candidates.iter().map(|(w, _)| *w).collect();
    let (among, how) = match (all.len(), titled.len()) {
        (0, _) => return None,
        (1, _) => (all, Pick::Only),
        (_, 0) => (all, Pick::Recent),
        _ => (titled, Pick::Titled),
    };
    let rank = |w: &WindowId| recent.iter().position(|r| r == w).unwrap_or(usize::MAX);
    // The first of equals: the topmost.
    among
        .iter()
        .rev()
        .min_by_key(|w| rank(w))
        .map(|w| (*w, how))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_title_names_herdr_by_its_first_word() {
        assert!(names_herdr("herdr"));
        assert!(names_herdr("  HERDR session attach work"));
        assert!(!names_herdr("vim herdr.rs"));
        assert!(!names_herdr("herdr.rs"));
        assert!(!names_herdr("zsh"));
        assert!(!names_herdr(""));
    }

    /// herdr's panes come and go all day: their ids go with them (#827).
    #[test]
    fn herdrs_pane_ids_go_with_their_panes() {
        let pane = |name: &str| herdr::Agent {
            pane: name.to_owned(),
            workspace: "w".to_owned(),
            tab: "t".to_owned(),
            name: None,
            folder: None,
            state: Some(State::Working),
            pids: Vec::new(),
            focused: false,
        };
        let listed = |panes: &[&str]| News::Agents {
            agents: panes.iter().map(|p| pane(p)).collect(),
            terminals: Vec::new(),
            layout: None,
        };
        let mut herdr = Herdr::default();
        for round in 0..100u64 {
            let (old, new) = (format!("w1:p{round}"), format!("w1:p{}", round + 1));
            herdr.heard("default", listed(&[&old, &new]), round);
            // As the agents' list gives them ids.
            for p in [old, new] {
                herdr.ids.entry(p).or_insert(round);
            }
        }
        assert_eq!(herdr.ids.len(), 2, "{:?}", herdr.ids.keys());
        let kept = herdr.ids["w1:p100"];
        herdr.heard("default", listed(&["w1:p100"]), 100);
        assert_eq!(herdr.ids.len(), 1);
        assert_eq!(
            herdr.ids["w1:p100"], kept,
            "a pane still listed keeps its id"
        );
        herdr.heard("default", News::Gone, 101);
        assert!(herdr.ids.is_empty());
    }

    #[test]
    fn herdrs_window_is_the_one_titled_herdr_else_the_last_focused() {
        let w = WindowId;
        // Two of kitty's windows: the one titled herdr, though behind and
        // focused longer ago.
        assert_eq!(
            pick(&[(w(1), true), (w(2), false)], &[w(2), w(1)]),
            Some((w(1), Pick::Titled))
        );
        // None titled: the most recently focused, not the topmost.
        assert_eq!(
            pick(&[(w(1), false), (w(2), false)], &[w(1), w(2)]),
            Some((w(1), Pick::Recent))
        );
        // Never focused: the topmost.
        assert_eq!(
            pick(&[(w(1), false), (w(2), false), (w(3), false)], &[]),
            Some((w(3), Pick::Recent))
        );
        // Two titled (two terminals attached): the last focused of them.
        assert_eq!(
            pick(&[(w(1), true), (w(2), false), (w(3), true)], &[w(2), w(1)]),
            Some((w(1), Pick::Titled))
        );
        assert_eq!(pick(&[(w(4), false)], &[]), Some((w(4), Pick::Only)));
        assert_eq!(pick(&[], &[w(1)]), None);
    }
}
