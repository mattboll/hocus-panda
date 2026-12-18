//! The local task list (Day.1, "On this computer"): a board of three
//! columns, "todo", "doing" (where a task an agent takes goes, #1016)
//! and "done", kept in `$XDG_STATE_HOME/hocuspanda/
//! tasks.json`. Read as its worker starts, written by that worker (never
//! the shell's loop) after each change, whole or not at all.
//!
//! ```json
//! {"todo": [{"id": "…", "title": "…", "due": null, "position": 0.0,
//!            "notes": [{"text": "Claude · …", "at": "…"}]}],
//!  "doing": [...],
//!  "done": [...]}
//! ```
//!
//! Each column's order is its array's (#1003): `position` is written as
//! the card's index, every card renumbered after each change.
//!
//! A file that does not read is left as it is: the list then refuses
//! changes rather than write over it.

use std::{
    collections::HashMap,
    path::PathBuf,
    sync::atomic::{AtomicU64, Ordering},
};

use serde::{Deserialize, Serialize};

use crate::{
    fixture::{delete_in, edit_in, label_in, move_in, new_card, note_in},
    model::{
        BoardId, Caps, Column, ColumnId, Edit, NewCard, Note, Place, Task, TaskBoard, TaskId,
        sort_tasks,
    },
    source::{KanbanSource, Result, SourceError},
};

pub const TODO: &str = "todo";
pub const DOING: &str = "doing";
pub const DONE: &str = "done";

#[derive(Debug, Default, Serialize, Deserialize)]
struct Stored {
    #[serde(default)]
    todo: Vec<Task>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    doing: Vec<Task>,
    #[serde(default)]
    done: Vec<Task>,
}

/// The local list.
#[derive(Debug)]
pub struct LocalList {
    /// Its file; `None` keeps it in memory only (no state directory).
    file: Option<PathBuf>,
    columns: HashMap<ColumnId, Vec<Task>>,
    /// Why its file does not read, if it does not.
    broken: Option<String>,
}

impl LocalList {
    /// The list in `file`, read now (on the worker's thread).
    pub fn open(file: Option<PathBuf>) -> Self {
        let (stored, broken) = match &file {
            None => (Stored::default(), None),
            Some(path) => match std::fs::read_to_string(path) {
                Ok(text) => match serde_json::from_str::<Stored>(&text) {
                    Ok(stored) => (stored, None),
                    Err(err) => {
                        let why = format!("{}: {err}", path.display());
                        tracing::warn!(%why, "the local task list does not read: left as it is");
                        (Stored::default(), Some(why))
                    }
                },
                Err(err) if err.kind() == std::io::ErrorKind::NotFound => (Stored::default(), None),
                Err(err) => {
                    let why = format!("{}: {err}", path.display());
                    tracing::warn!(%why, "the local task list is not read");
                    (Stored::default(), Some(why))
                }
            },
        };
        let columns = HashMap::from([
            (ColumnId::new(TODO), stored.todo),
            (ColumnId::new(DOING), stored.doing),
            (ColumnId::new(DONE), stored.done),
        ]);
        Self {
            file,
            columns,
            broken,
        }
    }

    fn writable(&self) -> Result<()> {
        match &self.broken {
            Some(why) => Err(SourceError::Invalid(why.clone())),
            None => Ok(()),
        }
    }

    /// Writes the list to its file.
    /// Each column in its order, its positions its indexes.
    fn renumber(&mut self) {
        for cards in self.columns.values_mut() {
            sort_tasks(cards);
            for (i, task) in cards.iter_mut().enumerate() {
                task.position = i as f64;
            }
        }
    }

    fn write(&mut self) -> Result<()> {
        self.renumber();
        let Some(file) = &self.file else {
            return Ok(());
        };
        let column = |name: &str| {
            self.columns
                .get(&ColumnId::new(name))
                .cloned()
                .unwrap_or_default()
        };
        let stored = Stored {
            todo: column(TODO),
            doing: column(DOING),
            done: column(DONE),
        };
        let text = serde_json::to_string_pretty(&stored)
            .map_err(|err| SourceError::Invalid(err.to_string()))?;
        crate::write_file(file, text.as_bytes())
            .map_err(|err| SourceError::Refused(format!("{}: {err}", file.display())))?;
        tracing::debug!(file = %file.display(), "the local task list written");
        Ok(())
    }
}

impl KanbanSource for LocalList {
    fn board(&mut self) -> Result<TaskBoard> {
        Ok(TaskBoard {
            id: BoardId::new("local"),
            name: "local".to_owned(),
            columns: [TODO, DOING, DONE]
                .into_iter()
                .map(|name| Column {
                    id: ColumnId::new(name),
                    name: name.to_owned(),
                })
                .collect(),
        })
    }

    fn cards(&mut self, column: &ColumnId) -> Result<Vec<Task>> {
        let mut cards = self.columns.get(column).cloned().unwrap_or_default();
        sort_tasks(&mut cards);
        Ok(cards)
    }

    fn create(&mut self, column: &ColumnId, card: &NewCard) -> Result<Task> {
        self.writable()?;
        let cards = self.columns.entry(column.clone()).or_default();
        let task = new_card(cards, new_id(), card);
        cards.push(task.clone());
        self.write()?;
        Ok(task)
    }

    fn move_card(&mut self, card: &TaskId, place: &Place) -> Result<()> {
        self.writable()?;
        move_in(&mut self.columns, card, place)?;
        self.write()
    }

    fn can(&self) -> Caps {
        Caps::ALL
    }

    fn edit(&mut self, card: &TaskId, edit: &Edit) -> Result<Task> {
        self.writable()?;
        let task = edit_in(&mut self.columns, card, edit)?;
        self.write()?;
        Ok(task)
    }

    fn set_project(
        &mut self,
        card: &TaskId,
        project: Option<&str>,
        was: Option<&str>,
    ) -> Result<()> {
        self.writable()?;
        label_in(&mut self.columns, card, project, was)?;
        self.write()
    }

    fn note(&mut self, card: &TaskId, text: &str, at: jiff::Timestamp) -> Result<Note> {
        self.writable()?;
        let note = note_in(&mut self.columns, card, text, at)?;
        self.write()?;
        Ok(note)
    }

    fn delete(&mut self, card: &TaskId) -> Result<()> {
        self.writable()?;
        delete_in(&mut self.columns, card)?;
        self.write()
    }
}

/// A task's id, unique on this computer: the time it was made and a
/// count.
fn new_id() -> TaskId {
    static MADE: AtomicU64 = AtomicU64::new(0);
    let nanos = jiff::Timestamp::now().as_nanosecond();
    TaskId::new(format!(
        "{:x}-{}",
        nanos,
        MADE.fetch_add(1, Ordering::Relaxed)
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Spot;

    fn titles(list: &mut LocalList, column: &str) -> Vec<String> {
        list.cards(&ColumnId::new(column))
            .expect("cards")
            .into_iter()
            .map(|t| t.title)
            .collect()
    }

    #[test]
    fn add_tick_untick_written_and_read_back() -> anyhow::Result<()> {
        let dir = tempfile::tempdir()?;
        let file = dir.path().join("hocuspanda/tasks.json");
        let mut list = LocalList::open(Some(file.clone()));
        let todo = ColumnId::new(TODO);
        let done = ColumnId::new(DONE);
        for title in ["Un", "Deux", "Trois"] {
            list.create(
                &todo,
                &NewCard {
                    title: title.to_owned(),
                    ..NewCard::default()
                },
            )?;
        }
        // Each at the top.
        assert_eq!(titles(&mut list, TODO), ["Trois", "Deux", "Un"]);
        // "Deux" ticked: to the top of done.
        let deux = list.cards(&todo)?[1].clone();
        let was = Place {
            column: todo.clone(),
            at: Spot::After(list.cards(&todo)?[0].id.clone()),
        };
        list.move_card(
            &deux.id,
            &Place {
                column: done.clone(),
                at: Spot::Top,
            },
        )?;
        assert_eq!(titles(&mut list, TODO), ["Trois", "Un"]);
        assert_eq!(titles(&mut list, DONE), ["Deux"]);
        // Read back as written.
        let mut again = LocalList::open(Some(file.clone()));
        assert_eq!(titles(&mut again, TODO), ["Trois", "Un"]);
        assert_eq!(titles(&mut again, DONE), ["Deux"]);
        // Unticked: back to its place, between the two.
        list.move_card(&deux.id, &was)?;
        assert_eq!(titles(&mut list, TODO), ["Trois", "Deux", "Un"]);
        assert!(titles(&mut list, DONE).is_empty());
        let mut again = LocalList::open(Some(file.clone()));
        assert_eq!(titles(&mut again, TODO), ["Trois", "Deux", "Un"]);
        // A card that is no more.
        assert_eq!(
            list.move_card(&TaskId::new("nope"), &was),
            Err(SourceError::Gone)
        );
        // Readable by the user alone.
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(&file)?.permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);
        Ok(())
    }

    /// #1003: the file's array is the order, `position` its index.
    #[test]
    fn a_move_is_the_files_array_order() -> anyhow::Result<()> {
        let dir = tempfile::tempdir()?;
        let file = dir.path().join("tasks.json");
        let mut list = LocalList::open(Some(file.clone()));
        let todo = ColumnId::new(TODO);
        for title in ["Quatre", "Trois", "Deux", "Un"] {
            list.create(
                &todo,
                &NewCard {
                    title: title.to_owned(),
                    ..NewCard::default()
                },
            )?;
        }
        let ids: Vec<TaskId> = list.cards(&todo)?.into_iter().map(|t| t.id).collect();
        let place = |at| Place {
            column: todo.clone(),
            at,
        };
        // "Quatre" after "Un", then "Un" after "Deux".
        list.move_card(&ids[3], &place(Spot::After(ids[0].clone())))?;
        list.move_card(&ids[0], &place(Spot::After(ids[1].clone())))?;
        assert_eq!(titles(&mut list, TODO), ["Quatre", "Deux", "Un", "Trois"]);
        let stored: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&file)?)?;
        let written: Vec<(&str, f64)> = stored["todo"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|t| {
                (
                    t["title"].as_str().unwrap_or(""),
                    t["position"].as_f64().unwrap_or(-1.0),
                )
            })
            .collect();
        assert_eq!(
            written,
            [("Quatre", 0.0), ("Deux", 1.0), ("Un", 2.0), ("Trois", 3.0)]
        );
        list.move_card(&ids[2], &place(Spot::Top))?;
        let mut again = LocalList::open(Some(file));
        assert_eq!(titles(&mut again, TODO), ["Trois", "Quatre", "Deux", "Un"]);
        Ok(())
    }

    #[test]
    fn a_file_that_does_not_read_is_left_as_it_is() -> anyhow::Result<()> {
        let dir = tempfile::tempdir()?;
        let file = dir.path().join("tasks.json");
        std::fs::write(&file, "{ not json")?;
        let mut list = LocalList::open(Some(file.clone()));
        assert!(matches!(
            list.create(
                &ColumnId::new(TODO),
                &NewCard {
                    title: "Un".to_owned(),
                    ..NewCard::default()
                }
            ),
            Err(SourceError::Invalid(_))
        ));
        assert_eq!(std::fs::read_to_string(&file)?, "{ not json");
        Ok(())
    }
}
