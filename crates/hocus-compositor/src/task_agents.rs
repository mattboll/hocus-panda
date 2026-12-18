//! Which agent works on which task (#1016, spec #1003 §4.1): the link is
//! Hocuspanda's, not the card's. An agent's session (its tool's session
//! id, as its hooks say it) takes a task with `claim_task` and lets it go
//! with `release_task`; the link is kept in `$XDG_STATE_HOME/hocuspanda/
//! task-agents.json`, written by the projects' thread, so that it holds
//! across a restart and a project's close and reopen (its agent resumed
//! is the same session). A task is held by one session at a time.
//!
//! The shell is told each agent's task with the agents
//! ([`hocus_link::AgentShown::task`]): it names the task on the agent's
//! row and wears the agent's panda on the task's line.

use std::path::Path;

use serde::{Deserialize, Serialize};

/// The state file the links are kept in.
pub const FILE: &str = "task-agents.json";

/// An agent's session: its source (`claude-code`, `codex`, `hocus`, …, or
/// `mcp` for a caller no agent is known for) and its key there (the
/// session's id, or the name the agent gave).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Session {
    pub source: String,
    pub key: String,
}

/// A task taken by a session; `name` says the agent to the user (a
/// refusal names it).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Link {
    pub task: String,
    #[serde(flatten)]
    pub session: Session,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Links {
    pub links: Vec<Link>,
}

/// Why a claim or a release is refused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Refused {
    /// Another session holds the task: its name.
    Held(String),
    /// The caller does not hold it.
    NotHeld,
}

impl Links {
    pub fn parse(text: &str) -> Result<Self, String> {
        serde_json::from_str(text).map_err(|e| e.to_string())
    }

    pub fn text(&self) -> String {
        serde_json::to_string_pretty(self).unwrap_or_default()
    }

    /// Reads the file in `dir`: none, or one that does not read, is no link.
    pub fn read(dir: &Path) -> Self {
        let file = dir.join(FILE);
        match std::fs::read_to_string(&file) {
            Ok(text) => Self::parse(&text).unwrap_or_else(|err| {
                tracing::warn!(file = %file.display(), %err, "the tasks' agents do not read");
                Self::default()
            }),
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => Self::default(),
            Err(err) => {
                tracing::warn!(file = %file.display(), %err, "the tasks' agents not read");
                Self::default()
            }
        }
    }

    /// Who holds `task`.
    pub fn holder(&self, task: &str) -> Option<&Link> {
        self.links.iter().find(|l| l.task == task)
    }

    /// The tasks held, in a steady order.
    pub fn held(&self) -> Vec<String> {
        let mut held: Vec<String> = self.links.iter().map(|l| l.task.clone()).collect();
        held.sort();
        held
    }

    /// The task `session` holds, if it holds one.
    pub fn task_of(&self, session: &Session) -> Option<&str> {
        self.links
            .iter()
            .find(|l| l.session == *session)
            .map(|l| l.task.as_str())
    }

    /// `session` takes `task`: refused when another holds it. A session
    /// holds one task at a time: taking another lets the first go. Whether
    /// anything changed.
    pub fn claim(&mut self, task: &str, session: &Session, name: &str) -> Result<bool, Refused> {
        match self.holder(task) {
            Some(l) if l.session == *session => return Ok(false),
            Some(l) => return Err(Refused::Held(l.name.clone())),
            None => {}
        }
        self.links.retain(|l| l.session != *session);
        self.links.push(Link {
            task: task.to_owned(),
            session: session.clone(),
            name: name.to_owned(),
        });
        Ok(true)
    }

    /// Whether `session` may let `task` go.
    pub fn may_release(&self, task: &str, session: &Session) -> Result<(), Refused> {
        match self.holder(task) {
            Some(l) if l.session == *session => Ok(()),
            Some(l) => Err(Refused::Held(l.name.clone())),
            None => Err(Refused::NotHeld),
        }
    }

    /// Checked as [`Self::claim`] would, changing nothing.
    pub fn may_claim(&self, task: &str, session: &Session) -> Result<(), Refused> {
        match self.holder(task) {
            Some(l) if l.session != *session => Err(Refused::Held(l.name.clone())),
            _ => Ok(()),
        }
    }

    /// `task` is nobody's.
    pub fn release(&mut self, task: &str) -> bool {
        let before = self.links.len();
        self.links.retain(|l| l.task != task);
        self.links.len() != before
    }
}

impl Refused {
    /// What the agent reads.
    pub fn says(&self, task: &str) -> String {
        match self {
            Self::Held(name) => format!("task {task:?} is held by another agent: {name}"),
            Self::NotHeld => format!("task {task:?} is not yours: claim_task takes it"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn session(key: &str) -> Session {
        Session {
            source: "claude-code".to_owned(),
            key: key.to_owned(),
        }
    }

    #[test]
    fn a_task_is_held_by_one_session_and_a_session_holds_one_task() {
        let mut links = Links::default();
        assert_eq!(links.claim("t1", &session("a"), "Claude · site"), Ok(true));
        assert_eq!(links.claim("t1", &session("a"), "Claude · site"), Ok(false));
        assert_eq!(
            links.claim("t1", &session("b"), "Codex · docs"),
            Err(Refused::Held("Claude · site".to_owned()))
        );
        assert_eq!(
            links.may_release("t1", &session("b")),
            Err(Refused::Held("Claude · site".to_owned()))
        );
        assert_eq!(
            links.may_release("t2", &session("a")),
            Err(Refused::NotHeld)
        );
        // Another task: the first is let go.
        assert_eq!(links.claim("t2", &session("a"), "Claude · site"), Ok(true));
        assert_eq!(links.holder("t1"), None);
        assert_eq!(links.task_of(&session("a")), Some("t2"));
        let again = Links::parse(&links.text()).expect("reads");
        assert_eq!(again, links);
        assert!(links.release("t2"));
        assert!(!links.release("t2"));
    }
}
