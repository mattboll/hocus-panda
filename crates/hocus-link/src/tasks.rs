//! What an agent asks of the user's tasks through `hocus mcp` (#1015,
//! docs/design/mcp.md "Tasks"): the shell holds them (the day's tasks'
//! account), the compositor checks the right, shows, journals and undoes.

use serde::{Deserialize, Serialize};

/// A column of the tasks' board.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TaskColumn {
    Todo,
    /// "En cours" (#1016): empty unless the tasks' account has one.
    Doing,
    Done,
}

/// Where a task goes in the user's list.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum TaskTo {
    Top,
    Bottom,
    After(String),
}

/// A due date given, or taken off.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum TaskDue {
    Off,
    /// Milliseconds since the epoch.
    At(i64),
}

/// What an agent asks of the tasks, its right checked by the compositor.
/// Times are milliseconds since the epoch.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum TasksAsk {
    List {
        /// A project's name; `""`: those of none.
        project: Option<String>,
        column: Option<TaskColumn>,
        due_before: Option<i64>,
        limit: u32,
    },
    Get {
        id: String,
    },
    Add {
        title: String,
        description: Option<String>,
        due: Option<i64>,
        /// The project's label, resolved by the compositor (none: none).
        project: Option<String>,
        top: bool,
    },
    Tick {
        id: String,
    },
    Untick {
        id: String,
    },
    Move {
        id: String,
        to: TaskTo,
    },
    Edit {
        id: String,
        title: Option<String>,
        description: Option<String>,
        due: Option<TaskDue>,
        /// `Some("")`: none.
        project: Option<String>,
    },
    /// Taken by the agent's session (#1016): the compositor holds the
    /// link once the shell says the task is there to do.
    Claim {
        id: String,
    },
    /// Let go by the agent's session.
    Release {
        id: String,
    },
    /// A line written on it (#1016), on one line, under the agent's name.
    Note {
        id: String,
        text: String,
    },
}

/// A task as it was before an agent changed it, for « Annuler ».
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum TaskBefore {
    /// Added: its card removed, unless the user changed it since.
    Added {
        id: String,
        title: String,
    },
    Ticked {
        id: String,
    },
    Unticked {
        id: String,
    },
    /// Moved: back after the task it followed (none: the top).
    Moved {
        id: String,
        after: Option<String>,
    },
    /// Edited: what changed, as it was.
    Edited {
        id: String,
        title: Option<String>,
        description: Option<String>,
        due: Option<TaskDue>,
        /// `Some("")`: none.
        project: Option<String>,
    },
}

/// The tasks' answer to an agent's ask.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum TasksAnswer {
    /// What the agent reads, as JSON's text; for a change, how many tasks
    /// it touched, their project when it is one, the task « Voir » opens
    /// and its title, and what they were before.
    Done {
        value: String,
        count: u32,
        project: Option<String>,
        task: Option<String>,
        title: Option<String>,
        before: Vec<TaskBefore>,
    },
    Refused(String),
}
