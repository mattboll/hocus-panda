//! The user's tasks' tools (#1015, docs/design/mcp.md "Tasks"):
//! `list_tasks`, `get_task`, `add_task`, `tick_task`, `untick_task`,
//! `move_task` and `edit_task`; `claim_task` and `release_task` (#1016),
//! whose link the compositor keeps ([`crate::task_agents`]), and
//! `note_task`, a line on the task under the agent's name, never undone.
//! No deleting: that is the user's.
//!
//! The shell holds the tasks (the day's tasks' account): the loop checks
//! the right and the hour's additions, shows, journals and undoes as for
//! any call, and asks the shell ([`ToShell::AgentTasks`]), which answers
//! off its window's thread ([`hocus_link::ToCompositor::AgentTasks`], by
//! token). An ask the shell does not answer in [`ANSWER`] is answered with
//! an error, never waited for on the loop. Reading shows nothing; the
//! journal says how many, and the project, never a title.

use std::time::{Duration, Instant};

use hocus_agents::mcp::{
    ADDS_AN_HOUR, Call, MAX_DESCRIPTION, MAX_NOTE, MAX_TASKS, MAX_TITLE, TASKS, TaskAt,
};
use hocus_link::{McpKind, McpSaid, TaskDue, TaskTo, TasksAnswer, TasksAsk, ToShell};
use serde_json::Value;
use smithay::reexports::calloop::{
    RegistrationToken,
    timer::{TimeoutAction, Timer},
};

use super::{Entry, Waiting, clock, notes::when};
use crate::{State, model::WindowId, task_agents::Session};

/// How long the shell has to answer: an addition waits for its card.
pub const ANSWER: Duration = Duration::from_secs(8);
/// The additions counted against [`ADDS_AN_HOUR`].
const HOUR: Duration = Duration::from_secs(3600);

/// What waits for the shell's answer.
#[derive(Debug)]
pub(super) struct Asked {
    what: For,
    timer: Option<RegistrationToken>,
}

#[derive(Debug)]
enum For {
    /// A reading call: a list or one task.
    Read {
        session: u64,
        id: u64,
        agent: String,
        tool: &'static str,
    },
    /// A change, shown and now done.
    Act(Box<Waiting>),
}

/// A due date as the agent gives it: a date (its day's start) or RFC 3339.
fn due(text: &str) -> Result<i64, String> {
    when(text, false, &jiff::tz::TimeZone::system())
        .map_err(|_| format!("{text:?} is neither a date (2026-12-20) nor RFC 3339"))
}

/// A title as it goes in: one line, not empty, not too long.
fn title(text: &str) -> Result<String, String> {
    let line = text.split_whitespace().collect::<Vec<_>>().join(" ");
    match line.chars().count() {
        0 => Err("a task needs a title".to_owned()),
        n if n > MAX_TITLE => Err(format!("a title is {MAX_TITLE} characters at most")),
        _ => Ok(line),
    }
}

/// A note as it goes in: one line, not empty, not too long.
fn note(text: &str) -> Result<String, String> {
    let line = text.split_whitespace().collect::<Vec<_>>().join(" ");
    match line.chars().count() {
        0 => Err("note_task: say what you note".to_owned()),
        n if n > MAX_NOTE => Err(format!("a note is {MAX_NOTE} characters at most")),
        _ => Ok(line),
    }
}

fn description(text: &str) -> Result<String, String> {
    if text.chars().count() > MAX_DESCRIPTION {
        return Err(format!(
            "a description is {MAX_DESCRIPTION} characters at most"
        ));
    }
    Ok(text.to_owned())
}

/// What a call asks of the tasks; `project`: the add's project, resolved.
pub(super) fn ask_of(call: &Call, project: Option<String>) -> Result<TasksAsk, String> {
    Ok(match call {
        Call::ListTasks(c) => TasksAsk::List {
            project: c.project.clone(),
            column: c.column,
            due_before: c.due_before.as_deref().map(due).transpose()?,
            limit: c.limit.unwrap_or(TASKS).clamp(1, MAX_TASKS),
        },
        Call::GetTask(c) => TasksAsk::Get { id: c.id.clone() },
        Call::AddTask(c) => TasksAsk::Add {
            title: title(&c.title)?,
            description: c.description.as_deref().map(description).transpose()?,
            due: c.due.as_deref().map(due).transpose()?,
            project,
            top: c.at == Some(TaskAt::Top),
        },
        Call::TickTask(c) => TasksAsk::Tick { id: c.id.clone() },
        Call::UntickTask(c) => TasksAsk::Untick { id: c.id.clone() },
        Call::MoveTask(c) => TasksAsk::Move {
            id: c.id.clone(),
            to: match (&c.after, c.at) {
                (Some(after), None) => TaskTo::After(after.clone()),
                (None, Some(TaskAt::Top)) => TaskTo::Top,
                (None, Some(TaskAt::Bottom)) => TaskTo::Bottom,
                _ => return Err("move_task: say where, with after or at".to_owned()),
            },
        },
        Call::EditTask(c) => {
            if c.title.is_none()
                && c.description.is_none()
                && c.due.is_none()
                && c.project.is_none()
            {
                return Err("edit_task: say what changes".to_owned());
            }
            TasksAsk::Edit {
                id: c.id.clone(),
                title: c.title.as_deref().map(title).transpose()?,
                description: c.description.as_deref().map(description).transpose()?,
                due: match &c.due {
                    None => None,
                    Some(None) => Some(TaskDue::Off),
                    Some(Some(text)) => Some(TaskDue::At(due(text)?)),
                },
                project: c.project.clone(),
            }
        }
        Call::ClaimTask(c) => TasksAsk::Claim { id: c.id.clone() },
        Call::ReleaseTask(c) => TasksAsk::Release { id: c.id.clone() },
        Call::NoteTask(c) => TasksAsk::Note {
            id: c.id.clone(),
            text: note(&c.text)?,
        },
        _ => return Err("not a tool of the tasks".to_owned()),
    })
}

/// Whether a call of the tasks' can be done as asked.
pub(super) fn check(call: &Call) -> Result<(), String> {
    ask_of(call, None).map(|_| ())
}

impl State {
    /// The project an addition goes to: the one it names (as the
    /// projects write it), none for `""`, else the project of the desktop
    /// of the window `hocus mcp` runs in.
    fn mcp_task_project(&self, call: &Call) -> Result<Option<String>, String> {
        let Call::AddTask(c) = call else {
            return Ok(None);
        };
        match c.project.as_deref() {
            Some("") => Ok(None),
            Some(name) => {
                let key = hocus_link::projects::name_key(name);
                self.projects
                    .list
                    .iter()
                    .find(|p| hocus_link::projects::name_key(&p.name) == key)
                    .map(|p| Some(p.name.clone()))
                    .ok_or_else(|| format!("add_task: no project {name:?}"))
            }
            None => {
                let windows = self.windows_by_pid();
                let window = c
                    .from
                    .iter()
                    .find_map(|pid| windows.get(pid).and_then(|w| w.first()).copied());
                Ok(window
                    .and_then(|id: WindowId| self.project_of(id))
                    .map(|p| p.name.clone()))
            }
        }
    }

    /// The session a claim or a release is the caller's: the agent
    /// `hocus mcp` runs under, else the MCP agent itself (an assistant no
    /// hook follows); and how the user knows it.
    fn mcp_task_session(&self, agent: &str, from: &[u32]) -> (Session, String) {
        self.agent_session_of(from).unwrap_or_else(|| {
            (
                Session {
                    source: "mcp".to_owned(),
                    key: agent.to_owned(),
                },
                agent.to_owned(),
            )
        })
    }

    /// Whether a claim or a release may be done: another agent's task is
    /// refused, naming it.
    fn mcp_task_link_check(&self, agent: &str, call: &Call) -> Result<(), String> {
        let links = &self.projects.task_agents;
        match call {
            Call::ClaimTask(c) => {
                let (session, _) = self.mcp_task_session(agent, &c.from);
                links.may_claim(&c.id, &session).map_err(|r| r.says(&c.id))
            }
            Call::ReleaseTask(c) => {
                let (session, _) = self.mcp_task_session(agent, &c.from);
                links
                    .may_release(&c.id, &session)
                    .map_err(|r| r.says(&c.id))
            }
            _ => Ok(()),
        }
    }

    /// A claim or a release the shell found its task for: the link kept.
    /// A claim that took the task is given back, for « Annuler » to
    /// release it (spec #1003 §6 7).
    fn mcp_task_linked(
        &mut self,
        agent: &str,
        call: &Call,
    ) -> Result<Option<(String, Session)>, String> {
        let mut taken = None;
        let changed = match call {
            Call::ClaimTask(c) => {
                let (session, name) = self.mcp_task_session(agent, &c.from);
                let claimed = self.projects.task_agents.claim(&c.id, &session, &name);
                let claimed = claimed.map_err(|r| r.says(&c.id))?;
                if claimed {
                    taken = Some((c.id.clone(), session));
                }
                claimed
            }
            Call::ReleaseTask(c) => {
                let (session, _) = self.mcp_task_session(agent, &c.from);
                let links = &mut self.projects.task_agents;
                links
                    .may_release(&c.id, &session)
                    .map_err(|r| r.says(&c.id))?;
                links.release(&c.id)
            }
            _ => false,
        };
        if changed {
            tracing::info!(agent, tool = call.tool(), "a task's agent");
            self.task_agents_changed();
        }
        Ok(taken)
    }

    /// « Annuler » on claims (spec #1003 §6 7): each task let go, unless
    /// it changed hands since (released, then taken by another).
    pub(super) fn mcp_claims_undone(&mut self, claims: &[(String, Session)]) {
        let links = &mut self.projects.task_agents;
        let mut released = 0;
        for (task, session) in claims {
            if links.holder(task).is_some_and(|l| l.session == *session) && links.release(task) {
                released += 1;
            }
        }
        if !claims.is_empty() {
            tracing::info!(asked = claims.len(), released, "an agent's claims undone");
        }
        if released > 0 {
            self.task_agents_changed();
        }
    }

    /// Whether `agent` added its [`ADDS_AN_HOUR`] tasks in the last hour.
    pub(super) fn mcp_too_many_tasks(&self, agent: &str) -> bool {
        let now = Instant::now();
        self.mcp.added.get(agent).is_some_and(|times| {
            times
                .iter()
                .filter(|t| now.duration_since(**t) < HOUR)
                .count()
                >= ADDS_AN_HOUR
        })
    }

    /// Asks the shell `ask` for `what`.
    fn mcp_tasks_ask(
        &mut self,
        agent: &str,
        ask: TasksAsk,
        what: For,
    ) -> Result<(), (For, String)> {
        if !self.shell_linked() {
            return Err((
                what,
                "the tasks are not there: the desktop's shell is not running".to_owned(),
            ));
        }
        self.mcp.next_tasks += 1;
        let token = self.mcp.next_tasks;
        let timer = self
            .loop_handle
            .insert_source(Timer::from_duration(ANSWER), move |_, _, app| {
                app.state.mcp_tasks_answered(
                    token,
                    TasksAnswer::Refused("the tasks did not answer in time".to_owned()),
                );
                TimeoutAction::Drop
            })
            .map_err(|err| tracing::warn!(error = %err.error, "no timer for the tasks' answer"))
            .ok();
        self.mcp.tasks.insert(token, Asked { what, timer });
        self.tell_shell(ToShell::AgentTasks {
            token,
            agent: agent.to_owned(),
            ask,
        });
        Ok(())
    }

    /// A reading call of the tasks': asked, answered when the shell says.
    pub(super) fn mcp_tasks_read(
        &mut self,
        session: u64,
        id: u64,
        agent: &str,
        call: &Call,
    ) -> Option<Result<Value, String>> {
        let ask = match ask_of(call, None) {
            Ok(ask) => ask,
            Err(why) => return Some(Err(why)),
        };
        let what = For::Read {
            session,
            id,
            agent: agent.to_owned(),
            tool: call.tool(),
        };
        self.mcp_tasks_ask(agent, ask, what)
            .err()
            .map(|(_, why)| Err(why))
    }

    /// A change shown long enough: asked of the shell, the queue waiting
    /// for its answer.
    pub(super) fn mcp_tasks_do(&mut self, waiting: Waiting) {
        let ask = self
            .mcp_task_link_check(&waiting.agent, &waiting.call)
            .and_then(|()| self.mcp_task_project(&waiting.call))
            .and_then(|project| ask_of(&waiting.call, project));
        let ask = match ask {
            Ok(ask) => ask,
            Err(why) => {
                self.mcp_answer(waiting.session, waiting.id, Err(why));
                self.mcp_after(&waiting.agent);
                return self.mcp_next();
            }
        };
        self.mcp_request(&waiting.agent, &waiting.intent, McpKind::Tasks);
        self.mcp.busy = true;
        let agent = waiting.agent.clone();
        if let Err((For::Act(waiting), why)) =
            self.mcp_tasks_ask(&agent, ask, For::Act(Box::new(waiting)))
        {
            self.mcp.busy = false;
            self.mcp_answer(waiting.session, waiting.id, Err(why));
            self.mcp_after(&waiting.agent);
            self.mcp_next();
        }
    }

    /// The shell's answer to ask `token` (or its time ran out).
    pub(crate) fn mcp_tasks_answered(&mut self, token: u64, answer: TasksAnswer) {
        let Some(asked) = self.mcp.tasks.remove(&token) else {
            return;
        };
        if let Some(timer) = asked.timer {
            self.loop_handle.remove(timer);
        }
        self.mcp.dirty = true;
        match asked.what {
            For::Read {
                session,
                id,
                agent,
                tool,
            } => {
                let result = match answer {
                    TasksAnswer::Done { value, count, .. } => {
                        // How many, never what they say.
                        self.mcp_line_shown(&agent, McpSaid::ReadTasks { count });
                        self.mcp_journal(Entry {
                            at: clock(true),
                            agent: agent.clone(),
                            tool,
                            what: format!("{count} read"),
                            intent: None,
                            refused: None,
                        });
                        serde_json::from_str(&value).map_err(|e| e.to_string())
                    }
                    TasksAnswer::Refused(why) => Err(why),
                };
                self.mcp_answer(session, id, result);
            }
            For::Act(waiting) => {
                self.mcp.busy = false;
                let agent = waiting.agent.clone();
                match answer {
                    TasksAnswer::Done {
                        value,
                        count,
                        project,
                        task,
                        title,
                        before,
                    } => {
                        // Held by another meanwhile: refused still.
                        let claimed = match self.mcp_task_linked(&agent, &waiting.call) {
                            Ok(claimed) => claimed,
                            Err(why) => {
                                self.mcp_answer(waiting.session, waiting.id, Err(why));
                                self.mcp_after(&agent);
                                self.mcp_next();
                                return;
                            }
                        };
                        if matches!(waiting.call, Call::AddTask(_)) {
                            let now = Instant::now();
                            let times = self.mcp.added.entry(agent.clone()).or_default();
                            times.retain(|t| now.duration_since(*t) < HOUR);
                            times.push(now);
                        }
                        self.mcp_request(&agent, &waiting.intent, McpKind::Tasks);
                        if let Some(request) = self.mcp.open.get_mut(&agent) {
                            let s = &mut request.summary;
                            let first = s.tasks_added
                                + s.tasks_ticked
                                + s.tasks_unticked
                                + s.tasks_moved
                                + s.tasks_edited
                                + s.tasks_claimed
                                + s.tasks_released
                                + s.tasks_noted
                                == 0;
                            // One project for the whole request, else none
                            // said; a title only for a request of one task.
                            s.tasks_project = match project {
                                Some(p) if first || s.tasks_project.as_ref() == Some(&p) => Some(p),
                                _ => None,
                            };
                            s.task_title = if first && count == 1 { title } else { None };
                            if task.is_some() {
                                s.task = task;
                            }
                            match &waiting.call {
                                Call::AddTask(_) => s.tasks_added += count,
                                Call::TickTask(_) => s.tasks_ticked += count,
                                Call::UntickTask(_) => s.tasks_unticked += count,
                                Call::MoveTask(_) => s.tasks_moved += count,
                                Call::ClaimTask(_) => s.tasks_claimed += count,
                                Call::ReleaseTask(_) => s.tasks_released += count,
                                Call::NoteTask(_) => s.tasks_noted += count,
                                _ => s.tasks_edited += count,
                            }
                            request.before.tasks.extend(before);
                            request.before.claims.extend(claimed);
                        }
                        let what = format!("{count} tasks");
                        let result = serde_json::from_str::<Value>(&value)
                            .map(|v| (v, what))
                            .map_err(|e| e.to_string());
                        self.mcp_done(&waiting, result);
                    }
                    TasksAnswer::Refused(why) => {
                        self.mcp_answer(waiting.session, waiting.id, Err(why));
                        self.mcp_after(&agent);
                        self.mcp_next();
                    }
                }
            }
        }
    }

    /// The shell went: what waited for it is answered at once.
    pub(crate) fn mcp_tasks_gone(&mut self) {
        let tokens: Vec<u64> = self.mcp.tasks.keys().copied().collect();
        for token in tokens {
            self.mcp_tasks_answered(
                token,
                TasksAnswer::Refused("the tasks went: the desktop's shell restarts".to_owned()),
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_call_asks_the_tasks_what_it_says() {
        let add = Call::of("add_task", &json!({ "title": "  a\n b ", "at": "top" })).unwrap();
        assert_eq!(
            ask_of(&add, Some("p".into())),
            Ok(TasksAsk::Add {
                title: "a b".into(),
                description: None,
                due: None,
                project: Some("p".into()),
                top: true,
            })
        );
        let empty = Call::of("add_task", &json!({ "title": " " })).unwrap();
        assert!(check(&empty).is_err());
        let moved = Call::of("move_task", &json!({ "id": "3" })).unwrap();
        assert!(check(&moved).is_err());
        let off = Call::of("edit_task", &json!({ "id": "3", "due": null })).unwrap();
        assert!(matches!(
            ask_of(&off, None),
            Ok(TasksAsk::Edit {
                due: Some(TaskDue::Off),
                ..
            })
        ));
        let nothing = Call::of("edit_task", &json!({ "id": "3" })).unwrap();
        assert!(check(&nothing).is_err());
        let late = Call::of("add_task", &json!({ "title": "a", "due": "vendredi" })).unwrap();
        assert!(check(&late).is_err());
        let noted = Call::of("note_task", &json!({ "id": "3", "text": " PR\n ouverte " })).unwrap();
        assert_eq!(
            ask_of(&noted, None),
            Ok(TasksAsk::Note {
                id: "3".into(),
                text: "PR ouverte".into(),
            })
        );
        let blank = Call::of("note_task", &json!({ "id": "3", "text": " " })).unwrap();
        assert!(check(&blank).is_err());
        let long = "a".repeat(MAX_NOTE + 1);
        let long = Call::of("note_task", &json!({ "id": "3", "text": long })).unwrap();
        assert!(check(&long).is_err());
    }
}
