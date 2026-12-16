//! A Planka board as the bar's tasks (#566), through the workers as the
//! shell starts them, against a fake Planka server of this test's own on
//! 127.0.0.1: never the network. Its answers have the shapes of Planka's
//! REST API (`GET /api/boards/{id}` with its `included` lists and cards,
//! `POST /api/lists/{listId}/cards`, `PATCH /api/cards/{id}`,
//! `GET /api/users/me`, `GET /api/bootstrap`). Each test waits on the
//! snapshots the workers send, never on the clock.

use std::{
    collections::HashMap,
    io::{BufRead, BufReader, Read, Write},
    net::{TcpListener, TcpStream},
    path::Path,
    sync::{Arc, Mutex, PoisonError, mpsc},
    time::Duration,
};

use hocus_day::{
    Change, Clock, Day, Env, Login, Snapshot, SourceError, State, Update, Workers, config,
    model::{Edit, TaskId},
    secrets::{Secrets, Token},
};
use serde_json::{Value, json};

const TOKEN: &str = "eyJhbGciOiJIUzI1NiJ9.e30.test";

/// A list of the fake board: Planka's `active` and `closed` lists are its
/// columns; `archive` and `trash` have no name and no position.
#[derive(Clone)]
struct List {
    id: &'static str,
    name: Option<&'static str>,
    position: Option<f64>,
    kind: &'static str,
}

#[derive(Clone)]
struct Card {
    id: String,
    list: String,
    name: String,
    position: f64,
    due: Option<String>,
    description: Option<String>,
}

struct Board {
    /// The token it takes, and the paired `httpOnlyToken` cookie its
    /// session was made with, if any (Planka 2's web sign-in).
    token: String,
    http_only: Option<String>,
    /// It closes every connection without a word.
    offline: bool,
    /// `/api/bootstrap`'s `oidc`: none, or whether it is enforced.
    oidc: Option<bool>,
    /// The token's user only views the board: its writes get `403`.
    viewer: bool,
    lists: Vec<List>,
    cards: Vec<Card>,
    /// Its labels (id, name) and which card wears which (card, label).
    labels: Vec<(String, String)>,
    card_labels: Vec<(String, String)>,
    /// What it was asked to change: `POST …` and `PATCH …` with their
    /// bodies.
    asked: Vec<(String, Value)>,
    next: u64,
    /// Its cards' comments (card, text, time), the oldest first; how many
    /// times a card's were read.
    comments: Vec<(String, String, String)>,
    comments_read: u32,
}

impl Board {
    fn cards_of(&self, list: &str) -> Vec<&Card> {
        let mut cards: Vec<&Card> = self.cards.iter().filter(|c| c.list == list).collect();
        cards.sort_by(|a, b| a.position.total_cmp(&b.position));
        cards
    }

    fn card_json(&self, card: &Card) -> Value {
        json!({
            "id": card.id,
            "boardId": "1",
            "listId": card.list,
            "creatorUserId": "100",
            "prevListId": null,
            "coverAttachmentId": null,
            "type": "project",
            "position": card.position,
            "name": card.name,
            "description": card.description,
            "dueDate": card.due,
            "isDueCompleted": false,
            "stopwatch": null,
            "commentsTotal": self.comments.iter().filter(|c| c.0 == card.id).count(),
            "isClosed": false,
            "listChangedAt": "2026-11-01T09:00:00.000Z",
            "createdAt": "2026-11-01T09:00:00.000Z",
            "updatedAt": null,
            "isSubscribed": false,
        })
    }

    fn board_json(&self) -> Value {
        let finite = |l: &List| l.kind == "active" || l.kind == "closed";
        let lists: Vec<Value> = self
            .lists
            .iter()
            .map(|l| {
                json!({
                    "id": l.id,
                    "boardId": "1",
                    "type": l.kind,
                    "position": l.position,
                    "name": l.name,
                    "color": null,
                    "createdAt": "2026-11-01T09:00:00.000Z",
                    "updatedAt": null,
                })
            })
            .collect();
        // Planka gives the cards of its finite lists only.
        let cards: Vec<Value> = self
            .cards
            .iter()
            .filter(|c| self.lists.iter().any(|l| l.id == c.list && finite(l)))
            .map(|c| self.card_json(c))
            .collect();
        json!({
            "item": {
                "id": "1",
                "projectId": "2",
                "position": 65536,
                "name": "Sprint",
                "defaultView": "kanban",
                "defaultCardType": "story",
                "limitCardTypesToDefaultOne": false,
                "alwaysDisplayCardCreator": false,
                "displayCardAges": false,
                "expandTaskListsByDefault": false,
                "createdAt": "2026-11-01T09:00:00.000Z",
                "updatedAt": null,
                "isSubscribed": false,
            },
            "included": {
                "users": [{"id": "100", "name": "Alex", "username": "alex"}],
                "projects": [{"id": "2", "name": "Équipe"}],
                "boardMemberships": [],
                "labels": self.labels.iter().map(|(id, name)| json!({
                    "id": id, "boardId": "1", "position": 65536, "name": name, "color": "berry-red",
                })).collect::<Vec<_>>(),
                "lists": lists,
                "cards": cards,
                "cardMemberships": [],
                "cardLabels": self.card_labels.iter().map(|(card, label)| json!({
                    "id": format!("{card}-{label}"), "cardId": card, "labelId": label,
                })).collect::<Vec<_>>(),
                "taskLists": [],
                "tasks": [],
                "attachments": [],
                "customFieldGroups": [],
                "customFields": [],
                "customFieldValues": [],
            },
        })
    }
}

/// The fake server: its address, and its board to set and read.
#[derive(Clone)]
struct Fake {
    address: String,
    board: Arc<Mutex<Board>>,
}

impl Fake {
    /// A board with the lists Backlog, TODO, Done (closed), an archive and
    /// a trash; its cards as `cards` says (list, id, title, position).
    fn start(cards: &[(&str, &str, &str, f64)]) -> anyhow::Result<Self> {
        let listener = TcpListener::bind("127.0.0.1:0")?;
        let address = format!("http://{}", listener.local_addr()?);
        let board = Arc::new(Mutex::new(Board {
            token: TOKEN.to_owned(),
            http_only: None,
            offline: false,
            oidc: None,
            viewer: false,
            lists: vec![
                List {
                    id: "10",
                    name: Some("Backlog"),
                    position: Some(65536.0),
                    kind: "active",
                },
                // Out of order: the columns are by position.
                List {
                    id: "12",
                    name: Some("Done"),
                    position: Some(196608.0),
                    kind: "closed",
                },
                List {
                    id: "11",
                    name: Some("TODO"),
                    position: Some(131072.0),
                    kind: "active",
                },
                List {
                    id: "13",
                    name: None,
                    position: None,
                    kind: "archive",
                },
                List {
                    id: "14",
                    name: None,
                    position: None,
                    kind: "trash",
                },
            ],
            cards: cards
                .iter()
                .map(|(list, id, name, position)| Card {
                    id: (*id).to_owned(),
                    list: (*list).to_owned(),
                    name: (*name).to_owned(),
                    position: *position,
                    due: None,
                    description: None,
                })
                .collect(),
            labels: Vec::new(),
            card_labels: Vec::new(),
            asked: Vec::new(),
            next: 0,
            comments: Vec::new(),
            comments_read: 0,
        }));
        let served = board.clone();
        std::thread::Builder::new()
            .name("fake planka".to_owned())
            .spawn(move || {
                for stream in listener.incoming().flatten() {
                    serve(stream, &served);
                }
            })?;
        Ok(Self { address, board })
    }

    fn with<T>(&self, f: impl FnOnce(&mut Board) -> T) -> T {
        f(&mut self.board.lock().unwrap_or_else(PoisonError::into_inner))
    }

    /// The ids of `list`'s cards, in its order.
    fn ids(&self, list: &str) -> Vec<String> {
        self.with(|b| b.cards_of(list).iter().map(|c| c.id.clone()).collect())
    }

    fn asked(&self) -> Vec<(String, Value)> {
        self.with(|b| b.asked.clone())
    }
}

/// One request, one answer, the connection closed.
fn serve(mut stream: TcpStream, board: &Mutex<Board>) {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(10)));
    let Ok(reader) = stream.try_clone() else {
        return;
    };
    let mut reader = BufReader::new(reader);
    let mut line = String::new();
    if reader.read_line(&mut line).is_err() {
        return;
    }
    let mut words = line.split_whitespace();
    let (method, path) = (
        words.next().unwrap_or("").to_owned(),
        words.next().unwrap_or("").to_owned(),
    );
    let mut headers = HashMap::new();
    loop {
        let mut header = String::new();
        if reader.read_line(&mut header).is_err() || header.trim().is_empty() {
            break;
        }
        if let Some((name, value)) = header.split_once(':') {
            headers.insert(name.trim().to_lowercase(), value.trim().to_owned());
        }
    }
    let length: usize = headers
        .get("content-length")
        .and_then(|l| l.parse().ok())
        .unwrap_or(0);
    let mut body = vec![0; length];
    if reader.read_exact(&mut body).is_err() {
        return;
    }
    let mut board = board.lock().unwrap_or_else(PoisonError::into_inner);
    if board.offline {
        // Not a word: as a server that is not there.
        return;
    }
    let (status, answer) = answer(&mut board, &method, &path, &headers, &body);
    drop(board);
    let text = answer.to_string();
    let reason = match status {
        200 => "OK",
        401 => "Unauthorized",
        404 => "Not Found",
        _ => "Unprocessable Entity",
    };
    let _ = write!(
        stream,
        "HTTP/1.1 {status} {reason}\r\nContent-Type: application/json; charset=utf-8\r\n\
         Content-Length: {}\r\nConnection: close\r\n\r\n{text}",
        text.len()
    );
}

fn answer(
    board: &mut Board,
    method: &str,
    path: &str,
    headers: &HashMap<String, String>,
    body: &[u8],
) -> (u16, Value) {
    let not_found = |what: &str| (404, json!({"code": "E_NOT_FOUND", "problems": [what]}));
    if method == "GET" && path == "/api/bootstrap" {
        let oidc = board.oidc.map(|enforced| {
            json!({
                "authorizationUrl": "https://sso.example.org/auth",
                "endSessionUrl": null,
                "isEnforced": enforced,
            })
        });
        return (200, json!({"item": {"oidc": oidc, "version": "2.0.0"}}));
    }
    let bearer = headers
        .get("authorization")
        .and_then(|a| a.strip_prefix("Bearer "));
    let cookie = headers.get("cookie").cloned().unwrap_or_default();
    let paired = board.http_only.as_ref().is_none_or(|pair| {
        cookie
            .split(';')
            .any(|c| c.trim() == format!("httpOnlyToken={pair}"))
    });
    if bearer != Some(board.token.as_str()) || !paired {
        return (
            401,
            json!({"code": "E_UNAUTHORIZED", "message": "Access token is missing"}),
        );
    }
    let body: Value = serde_json::from_slice(body).unwrap_or(Value::Null);
    let segments: Vec<&str> = path.trim_start_matches('/').split('/').collect();
    match (method, segments.as_slice()) {
        ("GET", ["api", "users", "me"]) => (
            200,
            json!({
                "item": {"id": "100", "name": "Alex", "username": "alex", "role": "boardUser"},
                "included": {"notificationServices": []},
            }),
        ),
        ("GET", ["api", "boards", "1"]) => (200, board.board_json()),
        ("GET", ["api", "boards", _]) => not_found("Board not found"),
        ("POST", ["api", "lists", list, "cards"]) => {
            board
                .asked
                .push((format!("POST /api/lists/{list}/cards"), body.clone()));
            if !board.lists.iter().any(|l| l.id == *list) {
                return not_found("List not found");
            }
            let (Some(kind), Some(name)) = (body["type"].as_str(), body["name"].as_str()) else {
                return (400, json!({"code": "E_MISSING_OR_INVALID_PARAMS"}));
            };
            if !["project", "story"].contains(&kind) {
                return (400, json!({"code": "E_MISSING_OR_INVALID_PARAMS"}));
            }
            let Some(position) = body["position"].as_f64().filter(|p| *p >= 0.0) else {
                return (422, json!({"code": "E_UNPROCESSABLE_ENTITY"}));
            };
            board.next += 1;
            let card = Card {
                id: format!("n{}", board.next),
                list: (*list).to_owned(),
                name: name.to_owned(),
                position,
                due: body["dueDate"].as_str().map(str::to_owned),
                description: body["description"].as_str().map(str::to_owned),
            };
            let item = board.card_json(&card);
            board.cards.push(card);
            (200, json!({"item": item}))
        }
        ("PATCH", ["api", "cards", id]) => {
            board
                .asked
                .push((format!("PATCH /api/cards/{id}"), body.clone()));
            if board.viewer {
                return (
                    403,
                    json!({"code": "E_FORBIDDEN", "problems": ["Not enough rights"]}),
                );
            }
            let Some(list) = body["listId"].as_str().map(str::to_owned) else {
                // Its name, due date or description.
                let Some(card) = board.cards.iter_mut().find(|c| c.id == *id) else {
                    return not_found("Card not found");
                };
                if let Some(name) = body["name"].as_str() {
                    name.clone_into(&mut card.name);
                }
                if let Some(due) = body.get("dueDate") {
                    card.due = due.as_str().map(str::to_owned);
                }
                if let Some(description) = body.get("description") {
                    card.description = description.as_str().map(str::to_owned);
                }
                let card = card.clone();
                return (200, json!({"item": board.card_json(&card)}));
            };
            let trash = board
                .lists
                .iter()
                .any(|l| l.id == list && (l.kind == "trash" || l.kind == "archive"));
            if trash {
                // Planka 2's trash: no position.
                let Some(card) = board.cards.iter_mut().find(|c| c.id == *id) else {
                    return not_found("Card not found");
                };
                card.list = list;
                let card = card.clone();
                return (200, json!({"item": board.card_json(&card)}));
            }
            let Some(position) = body["position"].as_f64().filter(|p| *p >= 0.0) else {
                return (
                    422,
                    json!({"code": "E_UNPROCESSABLE_ENTITY", "problems": ["Position must be present"]}),
                );
            };
            if !board.lists.iter().any(|l| l.id == list) {
                return not_found("List not found");
            }
            let Some(card) = board.cards.iter_mut().find(|c| c.id == *id) else {
                return not_found("Card not found");
            };
            card.list = list;
            card.position = position;
            let card = card.clone();
            (200, json!({"item": board.card_json(&card)}))
        }
        ("POST", ["api", "boards", "1", "labels"]) => {
            board
                .asked
                .push(("POST /api/boards/1/labels".to_owned(), body.clone()));
            let Some(name) = body["name"].as_str() else {
                return (400, json!({"code": "E_MISSING_OR_INVALID_PARAMS"}));
            };
            board.next += 1;
            let id = format!("l{}", board.next);
            board.labels.push((id.clone(), name.to_owned()));
            (
                200,
                json!({"item": {"id": id, "boardId": "1", "name": name, "color": body["color"]}}),
            )
        }
        ("POST", ["api", "cards", id, "card-labels"]) => {
            board
                .asked
                .push((format!("POST /api/cards/{id}/card-labels"), body.clone()));
            let Some(label) = body["labelId"].as_str() else {
                return (400, json!({"code": "E_MISSING_OR_INVALID_PARAMS"}));
            };
            if !board.labels.iter().any(|(l, _)| l == label) {
                return not_found("Label not found");
            }
            board.card_labels.push(((*id).to_owned(), label.to_owned()));
            (
                200,
                json!({"item": {"id": "x", "cardId": id, "labelId": label}}),
            )
        }
        ("DELETE", ["api", "cards", id, "card-labels", label]) => {
            board.asked.push((
                format!("DELETE /api/cards/{id}/card-labels/{label}"),
                Value::Null,
            ));
            let label = label.trim_start_matches("labelId:");
            let before = board.card_labels.len();
            board.card_labels.retain(|(c, l)| !(c == id && l == label));
            if board.card_labels.len() == before {
                return not_found("Card label not found");
            }
            (200, json!({"item": {"cardId": id, "labelId": label}}))
        }
        ("POST", ["api", "cards", id, "comments"]) => {
            board
                .asked
                .push((format!("POST /api/cards/{id}/comments"), body.clone()));
            let Some(text) = body["text"].as_str() else {
                return (400, json!({"code": "E_MISSING_OR_INVALID_PARAMS"}));
            };
            board.next += 1;
            let at = format!("2026-11-04T14:{:02}:00.000Z", board.next);
            board
                .comments
                .push(((*id).to_owned(), text.to_owned(), at.clone()));
            (
                200,
                json!({"item": {"id": format!("m{}", board.next), "cardId": id, "userId": "100", "text": text, "createdAt": at, "updatedAt": null}}),
            )
        }
        ("GET", ["api", "cards", id, "comments"]) => {
            board.comments_read += 1;
            let items: Vec<Value> = board
                .comments
                .iter()
                .rev()
                .filter(|c| c.0 == *id)
                .map(|c| json!({"id": "m", "cardId": c.0, "userId": "100", "text": c.1, "createdAt": c.2, "updatedAt": null}))
                .collect();
            (200, json!({"items": items, "included": {"users": []}}))
        }
        ("DELETE", ["api", "cards", id]) => {
            board
                .asked
                .push((format!("DELETE /api/cards/{id}"), Value::Null));
            board.cards.retain(|c| c.id != *id);
            (200, json!({"item": {"id": id}}))
        }
        _ => not_found("Not found"),
    }
}

/// The workers for `[day]`, the token kept for its board's account (none
/// when `token` is `None`).
struct Running {
    workers: Workers,
    day: Day,
    snapshots: mpsc::Receiver<Update>,
    secrets: Secrets,
    account: hocus_day::model::AccountId,
    _dir: tempfile::TempDir,
}

fn start(day_toml: &str, token: Option<&str>) -> anyhow::Result<Running> {
    let dir = tempfile::tempdir()?;
    let config = config::from_toml(day_toml).map_err(anyhow::Error::msg)?;
    let now = jiff::civil::date(2026, 11, 4)
        .at(14, 0, 0, 0)
        .to_zoned(jiff::tz::TimeZone::UTC)?;
    // Files only: no bus, so never the session's keyring.
    let secrets = Secrets::new(None, Some(dir.path().join("state/accounts")));
    let (account, _) = config
        .tasks_account(Some(dir.path()))
        .ok_or_else(|| anyhow::anyhow!("no tasks' account"))?;
    if let Some(token) = token {
        secrets.keep(&account.id, &Token::new(token))?;
    }
    let env = Env {
        clock: Clock::new(move || now.clone()),
        secrets: secrets.clone(),
        state_dir: Some(dir.path().join("state")),
        cache_dir: Some(dir.path().join("cache")),
        config_dir: Some(dir.path().to_path_buf()),
        session_bus: None,
        google_api: hocus_day::google::API.to_owned(),
    };
    let (out, snapshots) = mpsc::channel();
    let (workers, day) = Workers::start(&config, &env, &out);
    Ok(Running {
        workers,
        day,
        snapshots,
        secrets,
        account: account.id,
        _dir: dir,
    })
}

impl Running {
    /// The snapshots, until `ok` says the bar's tasks are as expected.
    fn until(&mut self, ok: impl Fn(&Snapshot) -> bool) -> anyhow::Result<Snapshot> {
        loop {
            if let Some(tasks) = self.day.tasks().filter(|t| ok(t)) {
                return Ok(tasks.clone());
            }
            let update = self
                .snapshots
                .recv_timeout(Duration::from_secs(20))
                .map_err(|_| {
                    anyhow::anyhow!("not as expected: {:?}", self.day.tasks().map(summary))
                })?;
            self.day.apply(update);
        }
    }

    fn change(&mut self, change: Change) {
        assert!(self.workers.change(change).is_some(), "the board's worker");
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        self.workers.flush(Duration::from_secs(10));
    }
}

fn summary(s: &Snapshot) -> String {
    format!(
        "{:?} tasks={:?} pending={:?} dropped={:?}",
        s.state,
        s.tasks
            .iter()
            .map(|t| (t.title.as_str(), t.due, &t.labels))
            .collect::<Vec<_>>(),
        s.pending,
        s.dropped
    )
}

fn titles(s: &Snapshot) -> Vec<&str> {
    s.tasks.iter().map(|t| t.title.as_str()).collect()
}

fn fresh(s: &Snapshot) -> bool {
    matches!(s.state, State::Fresh { .. })
}

fn planka(fake: &Fake, rest: &str) -> String {
    format!(
        "[[day.tasks]]\nkind = \"planka\"\naddress = \"{}\"\nboard = \"1\"\n{rest}",
        fake.address
    )
}

/// The cards of a sprint: three to do (out of order), one done, one in
/// the backlog.
fn sprint() -> anyhow::Result<Fake> {
    let fake = Fake::start(&[
        ("11", "c3", "Écrire le bilan", 196608.0),
        ("11", "c1", "Relire la spec", 65536.0),
        ("10", "b1", "Un jour", 65536.0),
        ("11", "c2", "Appeler Sam", 131072.0),
        ("12", "d1", "Fait hier", 4096.0),
    ])?;
    fake.with(|b| {
        if let Some(c) = b.cards.iter_mut().find(|c| c.id == "c1") {
            c.due = Some("2026-11-05T17:00:00.000Z".to_owned());
        }
    });
    Ok(fake)
}

#[test]
fn the_boards_todo_cards_are_the_bars_tasks_in_the_columns_order() -> anyhow::Result<()> {
    let fake = sprint()?;
    let mut run = start(&planka(&fake, ""), Some(TOKEN))?;
    let tasks = run.until(fresh)?;
    assert_eq!(
        titles(&tasks),
        ["Relire la spec", "Appeler Sam", "Écrire le bilan"]
    );
    let ids: Vec<&str> = tasks.tasks.iter().map(|t| t.id.as_str()).collect();
    assert_eq!(ids, ["c1", "c2", "c3"]);
    assert_eq!(
        tasks.tasks[0].due,
        Some("2026-11-05T17:00:00Z".parse::<jiff::Timestamp>()?)
    );
    assert_eq!(tasks.tasks[1].due, None);
    // The board's columns, in their order; no archive, no trash.
    let board = tasks
        .board
        .as_ref()
        .ok_or_else(|| anyhow::anyhow!("a board"))?;
    assert_eq!(board.name, "Sprint");
    let columns: Vec<&str> = board.columns.iter().map(|c| c.name.as_str()).collect();
    assert_eq!(columns, ["Backlog", "TODO", "Done"]);
    // A server that does not enforce SSO: its own sign-in too.
    assert_eq!(tasks.login, Some(Login::Password));
    Ok(())
}

#[test]
fn a_tick_moves_the_card_to_the_top_of_done() -> anyhow::Result<()> {
    let fake = sprint()?;
    let mut run = start(&planka(&fake, ""), Some(TOKEN))?;
    run.until(fresh)?;
    run.change(Change::Tick {
        task: TaskId::new("c2"),
    });
    let tasks = run.until(|s| s.pending.is_empty() && !titles(s).contains(&"Appeler Sam"))?;
    assert_eq!(titles(&tasks), ["Relire la spec", "Écrire le bilan"]);
    assert_eq!(fake.ids("12"), ["c2", "d1"]);
    let asked = fake.asked();
    assert_eq!(asked.len(), 1, "{asked:?}");
    assert_eq!(asked[0].0, "PATCH /api/cards/c2");
    assert_eq!(asked[0].1["listId"], "12");
    let position = asked[0].1["position"].as_f64().unwrap_or(-1.0);
    assert!((0.0..4096.0).contains(&position), "{position}");
    Ok(())
}

/// The bar unticks within its 1.5 s (Day.4); the board's worker puts the
/// card back in its column at the position it had.
#[test]
fn an_untick_puts_the_card_back_where_it_was() -> anyhow::Result<()> {
    let fake = sprint()?;
    let mut run = start(&planka(&fake, ""), Some(TOKEN))?;
    run.until(fresh)?;
    let task = TaskId::new("c2");
    run.change(Change::Tick { task: task.clone() });
    run.until(|s| s.pending.is_empty() && s.tasks.len() == 2)?;
    run.change(Change::Untick { task });
    let tasks = run.until(|s| s.pending.is_empty() && s.tasks.len() == 3)?;
    assert_eq!(
        titles(&tasks),
        ["Relire la spec", "Appeler Sam", "Écrire le bilan"]
    );
    assert_eq!(fake.ids("11"), ["c1", "c2", "c3"]);
    assert_eq!(fake.ids("12"), ["d1"]);
    let asked = fake.asked();
    assert_eq!(asked.len(), 2, "{asked:?}");
    assert_eq!(asked[1].0, "PATCH /api/cards/c2");
    assert_eq!(
        asked[1].1,
        json!({"listId": "11", "position": 131072.0}),
        "back where it was"
    );
    Ok(())
}

/// #1016: with "En cours" set, a task an agent takes goes to its top and
/// shows first; let go, it is back where it was.
#[test]
fn a_start_moves_the_card_to_en_cours_and_a_stop_puts_it_back() -> anyhow::Result<()> {
    let fake = sprint()?;
    fake.with(|b| {
        b.lists.push(List {
            id: "15",
            name: Some("En cours"),
            position: Some(160000.0),
            kind: "active",
        });
    });
    let mut run = start(&planka(&fake, "doing = \"en cours\"\n"), Some(TOKEN))?;
    let read = run.until(fresh)?;
    assert_eq!(read.doing, Some(Vec::new()));
    let task = TaskId::new("c2");
    run.change(Change::Start { task: task.clone() });
    let started = run.until(|s| s.pending.is_empty() && s.is_doing(&task))?;
    assert_eq!(
        titles(&started),
        ["Appeler Sam", "Relire la spec", "Écrire le bilan"]
    );
    assert_eq!(fake.ids("15"), ["c2"]);
    assert_eq!(fake.ids("11"), ["c1", "c3"]);
    // Read again: as the board has it.
    run.workers.refresh();
    let again = run.until(|s| s.pending.is_empty() && s.is_doing(&task))?;
    assert_eq!(again.doing, Some(vec![task.clone()]));
    assert_eq!(again.doing_count(), 1);
    run.change(Change::Stop { task: task.clone() });
    let stopped = run.until(|s| s.pending.is_empty() && !s.is_doing(&task))?;
    assert_eq!(
        titles(&stopped),
        ["Relire la spec", "Appeler Sam", "Écrire le bilan"]
    );
    assert!(fake.ids("15").is_empty());
    assert_eq!(fake.ids("11"), ["c1", "c2", "c3"]);
    let asked = fake.asked();
    assert_eq!(asked.len(), 2, "{asked:?}");
    assert_eq!(asked[0].1["listId"], "15");
    assert_eq!(
        asked[1].1,
        json!({"listId": "11", "position": 131072.0}),
        "back where it was"
    );
    Ok(())
}

/// Without "En cours" ("Aucune"), a task an agent takes stays where it is.
#[test]
fn without_en_cours_a_start_moves_nothing() -> anyhow::Result<()> {
    let fake = sprint()?;
    let mut run = start(&planka(&fake, ""), Some(TOKEN))?;
    let read = run.until(fresh)?;
    assert_eq!(read.doing, None);
    run.change(Change::Start {
        task: TaskId::new("c2"),
    });
    let after = run.until(|s| s.pending.is_empty() && s.taken.is_some())?;
    assert_eq!(
        titles(&after),
        ["Relire la spec", "Appeler Sam", "Écrire le bilan"]
    );
    assert!(fake.asked().is_empty(), "{:?}", fake.asked());
    Ok(())
}

#[test]
fn add_creates_a_card_at_the_top_of_the_add_column() -> anyhow::Result<()> {
    let fake = sprint()?;
    // The tasks' column by default.
    let mut run = start(&planka(&fake, ""), Some(TOKEN))?;
    run.until(fresh)?;
    run.change(Change::add("Nouvelle tâche"));
    let tasks = run.until(|s| s.pending.is_empty() && s.tasks.len() == 4)?;
    assert_eq!(titles(&tasks)[0], "Nouvelle tâche");
    let asked = fake.asked();
    assert_eq!(asked[0].0, "POST /api/lists/11/cards");
    // The board's own type for new cards, a position above the first's.
    assert_eq!(asked[0].1["type"], "story");
    assert_eq!(asked[0].1["name"], "Nouvelle tâche");
    let position = asked[0].1["position"].as_f64().unwrap_or(-1.0);
    assert!((0.0..65536.0).contains(&position), "{position}");
    drop(run);

    // A column of its own: its top, the bar's tasks unchanged.
    let fake = sprint()?;
    let mut run = start(&planka(&fake, "add = \"backlog\"\n"), Some(TOKEN))?;
    run.until(fresh)?;
    run.change(Change::add("Plus tard"));
    // Nothing changes in the bar: done once the worker is.
    run.workers.flush(Duration::from_secs(20));
    assert_eq!(fake.asked()[0].0, "POST /api/lists/10/cards");
    let backlog = fake.with(|b| {
        b.cards_of("10")
            .iter()
            .map(|c| c.name.clone())
            .collect::<Vec<_>>()
    });
    assert_eq!(backlog, ["Plus tard", "Un jour"]);
    assert_eq!(
        run.day.tasks().map(|s| s.tasks.len()),
        Some(3),
        "the tasks' column has what it had"
    );
    Ok(())
}

#[test]
fn a_refused_token_turns_the_account_to_sign_in_again() -> anyhow::Result<()> {
    let fake = sprint()?;
    let mut run = start(&planka(&fake, ""), Some("an.old.token"))?;
    let failed = run.until(|s| matches!(s.state, State::Failed { .. }))?;
    assert!(
        matches!(
            &failed.state,
            State::Failed {
                error: SourceError::SignIn(_),
                ..
            }
        ),
        "{:?}",
        failed.state
    );
    assert!(failed.tasks.is_empty());
    // A new token pasted (`hocus day planka-token`): read at the next read.
    run.secrets.keep(&run.account, &Token::new(TOKEN))?;
    run.workers.refresh();
    let tasks = run.until(fresh)?;
    assert_eq!(tasks.tasks.len(), 3);
    // Expired while in use: sign in again, the tasks read before kept.
    fake.with(|b| b.token = "another".to_owned());
    run.workers.refresh();
    let failed = run.until(|s| matches!(s.state, State::Failed { .. }))?;
    assert!(matches!(
        &failed.state,
        State::Failed {
            error: SourceError::SignIn(_),
            fetched: Some(_)
        }
    ));
    assert_eq!(failed.tasks.len(), 3);
    drop(run);

    // No token kept at all: the same.
    let mut run = start(&planka(&fake, ""), None)?;
    let failed = run.until(|s| matches!(s.state, State::Failed { .. }))?;
    assert!(matches!(
        &failed.state,
        State::Failed {
            error: SourceError::SignIn(_),
            ..
        }
    ));
    Ok(())
}

#[test]
fn offline_the_change_is_kept_and_sent_when_the_server_answers() -> anyhow::Result<()> {
    let fake = sprint()?;
    let mut run = start(&planka(&fake, ""), Some(TOKEN))?;
    run.until(fresh)?;
    fake.with(|b| b.offline = true);
    run.change(Change::Tick {
        task: TaskId::new("c1"),
    });
    run.change(Change::add("Hors ligne"));
    let kept = run.until(|s| {
        s.pending.len() == 2
            && s.pending
                .iter()
                .all(|p| matches!(p.refused, Some(SourceError::Offline(_))))
    })?;
    // What was read before is kept meanwhile.
    assert_eq!(kept.tasks.len(), 3);
    assert!(fake.asked().is_empty());
    // The server answers again: read on the schedule or on resume.
    fake.with(|b| b.offline = false);
    run.workers.refresh();
    let tasks = run.until(|s| fresh(s) && s.pending.is_empty())?;
    assert_eq!(
        titles(&tasks),
        ["Hors ligne", "Appeler Sam", "Écrire le bilan"]
    );
    let asked: Vec<String> = fake.asked().into_iter().map(|(what, _)| what).collect();
    assert_eq!(asked, ["PATCH /api/cards/c1", "POST /api/lists/11/cards"]);
    assert_eq!(fake.ids("12"), ["c1", "d1"]);
    Ok(())
}

#[test]
fn columns_are_found_by_name_case_insensitively() -> anyhow::Result<()> {
    let fake = sprint()?;
    // The board by its address, the columns named in another case.
    let toml = format!(
        "[[day.tasks]]\nkind = \"planka\"\naddress = \"{}/boards/1\"\n\
         tasks = \"backlog\"\ndone = \"done\"\nadd = \"todo\"\n",
        fake.address
    );
    let mut run = start(&toml, Some(TOKEN))?;
    let tasks = run.until(fresh)?;
    assert_eq!(titles(&tasks), ["Un jour"]);
    run.change(Change::Tick {
        task: TaskId::new("b1"),
    });
    run.until(|s| s.pending.is_empty() && s.tasks.is_empty())?;
    assert_eq!(fake.ids("12"), ["b1", "d1"]);
    drop(run);

    // A column named that the board does not have: said.
    let mut run = start(&planka(&fake, "tasks = \"En cours\"\n"), Some(TOKEN))?;
    let failed = run.until(|s| matches!(s.state, State::Failed { .. }))?;
    assert!(
        matches!(&failed.state, State::Failed { error: SourceError::Invalid(why), .. } if why.contains("En cours")),
        "{:?}",
        failed.state
    );
    Ok(())
}

#[test]
fn a_board_not_shared_is_gone_and_sso_and_the_cookie_pair_are_known() -> anyhow::Result<()> {
    let fake = sprint()?;
    let toml = format!(
        "[[day.tasks]]\nkind = \"planka\"\naddress = \"{}\"\nboard = \"{}/boards/77\"\n",
        fake.address, fake.address
    );
    let mut run = start(&toml, Some(TOKEN))?;
    let failed = run.until(|s| matches!(s.state, State::Failed { .. }))?;
    assert_eq!(
        failed.state,
        State::Failed {
            error: SourceError::Gone,
            fetched: None
        }
    );
    drop(run);

    // A server signing in through SSO only, whose web sessions pair the
    // token with an `httpOnlyToken` cookie: the cookies pasted whole.
    fake.with(|b| {
        b.oidc = Some(true);
        b.http_only = Some("29aa3e38-8d24".to_owned());
    });
    let mut run = start(&planka(&fake, ""), Some(TOKEN))?;
    let failed = run.until(|s| matches!(s.state, State::Failed { .. }))?;
    assert!(matches!(
        &failed.state,
        State::Failed {
            error: SourceError::SignIn(_),
            ..
        }
    ));
    let cookies = format!("accessToken={TOKEN}; httpOnlyToken=29aa3e38-8d24; lang=fr");
    run.secrets.keep(&run.account, &Token::new(cookies))?;
    run.workers.refresh();
    let tasks = run.until(fresh)?;
    assert_eq!(tasks.tasks.len(), 3);
    assert_eq!(tasks.login, Some(Login::SsoOnly));
    Ok(())
}

/// The account's id is the one `hocus day planka-token` keeps the token
/// under, whatever the configuration's folder.
#[test]
fn the_tasks_account_is_the_one_the_workers_start() -> anyhow::Result<()> {
    let config = config::from_toml(
        "[[day.calendars]]\nkind = \"fixture\"\nfile = \"day.toml\"\n\
         [[day.tasks]]\nkind = \"planka\"\naddress = \"https://planka.example.org/boards/1234\"\n",
    )
    .map_err(anyhow::Error::msg)?;
    let (account, entry) = config
        .tasks_account(Some(Path::new("/nowhere")))
        .ok_or_else(|| anyhow::anyhow!("an account"))?;
    assert_eq!(account.id.as_str(), "planka-tasks-planka.example.org-1234");
    assert_eq!(entry.kind, config::TaskKind::Planka);
    Ok(())
}

// --- Reordering (#1003, T1) ---------------------------------------------------------------

fn patches(fake: &Fake) -> Vec<(String, Value)> {
    fake.asked()
        .into_iter()
        .filter(|(what, _)| what.starts_with("PATCH"))
        .collect()
}

fn moved(task: &str, after: Option<&str>) -> Change {
    Change::Move {
        task: TaskId::new(task),
        after: after.map(TaskId::new),
    }
}

/// Spec §11 T1: one `PATCH`, its position between `top()` and the former
/// first's.
#[test]
fn a_move_to_the_top_sends_one_patch_above_the_first() -> anyhow::Result<()> {
    let fake = sprint()?;
    let mut run = start(&planka(&fake, ""), Some(TOKEN))?;
    run.until(fresh)?;
    run.change(moved("c3", None));
    let tasks = run.until(|s| s.pending.is_empty() && titles(s)[0] == "Écrire le bilan")?;
    assert_eq!(
        titles(&tasks),
        ["Écrire le bilan", "Relire la spec", "Appeler Sam"]
    );
    assert_eq!(fake.ids("11"), ["c3", "c1", "c2"]);
    let asked = patches(&fake);
    assert_eq!(asked.len(), 1, "{asked:?}");
    assert_eq!(asked[0].0, "PATCH /api/cards/c3");
    assert_eq!(asked[0].1["listId"], "11");
    let position = asked[0].1["position"].as_f64().unwrap_or(-1.0);
    assert!(position > 0.0 && position < 65536.0, "{position}");
    Ok(())
}

/// Spec §2.6 (a filtered view, the bottom): a move after a card is
/// halfway to the one that follows it, whatever lies between in the view;
/// after the last, the last's + 65536; no other card is touched.
#[test]
fn a_move_after_a_card_goes_halfway_to_the_next_and_past_the_last() -> anyhow::Result<()> {
    let fake = sprint()?;
    let mut run = start(&planka(&fake, ""), Some(TOKEN))?;
    run.until(fresh)?;
    // As a view showing c1 and c3 only would: c3 right after c1.
    run.change(moved("c3", Some("c1")));
    run.until(|s| s.pending.is_empty() && titles(s)[1] == "Écrire le bilan")?;
    assert_eq!(fake.ids("11"), ["c1", "c3", "c2"]);
    run.change(moved("c1", Some("c2")));
    run.until(|s| s.pending.is_empty() && titles(s)[2] == "Relire la spec")?;
    assert_eq!(fake.ids("11"), ["c3", "c2", "c1"]);
    let asked = patches(&fake);
    assert_eq!(asked.len(), 2, "{asked:?}");
    assert_eq!(asked[0].1, json!({"listId": "11", "position": 98304.0}));
    assert_eq!(asked[1].1, json!({"listId": "11", "position": 196608.0}));
    Ok(())
}

/// Spec §11 T1: a card moved by another client between the drag and the
/// send; the task still lands after the card it was dropped after. And
/// two moves of one task queued offline send one `PATCH`, the last.
#[test]
fn moves_queued_offline_send_the_last_after_the_card_wherever_it_went() -> anyhow::Result<()> {
    let fake = sprint()?;
    let mut run = start(&planka(&fake, ""), Some(TOKEN))?;
    run.until(fresh)?;
    fake.with(|b| b.offline = true);
    run.change(moved("c1", Some("c3")));
    run.change(moved("c1", Some("c2")));
    // The first move can be refused before the second is queued: wait for
    // the one pending to be the last move, refused (#1026).
    let kept = run.until(|s| {
        s.pending.len() == 1
            && s.pending[0].change == moved("c1", Some("c2"))
            && matches!(s.pending[0].refused, Some(SourceError::Offline(_)))
    })?;
    assert_eq!(kept.pending[0].change, moved("c1", Some("c2")));
    // Meanwhile another client puts c2 at the top.
    fake.with(|b| {
        if let Some(c) = b.cards.iter_mut().find(|c| c.id == "c2") {
            c.position = 1024.0;
        }
    });
    fake.with(|b| b.offline = false);
    run.workers.refresh();
    let tasks =
        run.until(|s| fresh(s) && s.pending.is_empty() && titles(s)[1] == "Relire la spec")?;
    assert_eq!(
        titles(&tasks),
        ["Appeler Sam", "Relire la spec", "Écrire le bilan"]
    );
    assert_eq!(fake.ids("11"), ["c2", "c1", "c3"]);
    let asked = patches(&fake);
    assert_eq!(asked.len(), 1, "{asked:?}");
    assert_eq!(asked[0].0, "PATCH /api/cards/c1");
    Ok(())
}

/// Spec §2.3, §10 9: a `403` on a move drops it (said in `dropped`),
/// nothing more is sent; a move queued then its task ticked is dropped.
#[test]
fn a_refused_move_is_dropped_and_a_tick_drops_a_queued_move() -> anyhow::Result<()> {
    let fake = sprint()?;
    let mut run = start(&planka(&fake, ""), Some(TOKEN))?;
    run.until(fresh)?;
    fake.with(|b| b.viewer = true);
    run.change(moved("c2", None));
    let refused = run.until(|s| s.pending.is_empty() && !s.dropped.is_empty())?;
    assert_eq!(refused.dropped[0].change, moved("c2", None));
    assert!(matches!(
        refused.dropped[0].refused,
        Some(SourceError::Refused(_))
    ));
    assert_eq!(fake.ids("11"), ["c1", "c2", "c3"]);
    run.workers.refresh();
    run.until(|s| fresh(s) && s.pending.is_empty())?;
    assert_eq!(patches(&fake).len(), 1, "not tried again");
    // Offline, a move then the task's tick: the tick alone is sent.
    fake.with(|b| {
        b.viewer = false;
        b.offline = true;
    });
    run.change(moved("c3", None));
    run.change(Change::Tick {
        task: TaskId::new("c3"),
    });
    run.until(|s| s.pending.len() == 1)?;
    fake.with(|b| b.offline = false);
    run.workers.refresh();
    run.until(|s| fresh(s) && s.pending.is_empty() && s.tasks.len() == 2)?;
    let asked = patches(&fake);
    assert_eq!(asked.len(), 2, "{asked:?}");
    assert_eq!(asked[1].1["listId"], "12");
    Ok(())
}

/// The requests that changed something, without their bodies.
fn changes(fake: &Fake) -> Vec<String> {
    fake.asked().into_iter().map(|(what, _)| what).collect()
}

#[test]
fn rename_due_project_and_delete_are_one_call_each() -> anyhow::Result<()> {
    let fake = sprint()?;
    let mut run = start(&planka(&fake, ""), Some(TOKEN))?;
    let read = run.until(fresh)?;
    // A board this user edits: everything offered.
    assert!(read.caps.rename && read.caps.due && read.caps.project && read.caps.delete);

    run.change(Change::Edit {
        task: TaskId::new("c2"),
        edit: Edit {
            title: Some("Appeler Sam demain".to_owned()),
            ..Edit::default()
        },
    });
    let tasks = run.until(|s| s.pending.is_empty() && titles(s).contains(&"Appeler Sam demain"))?;
    assert_eq!(titles(&tasks)[1], "Appeler Sam demain");
    assert_eq!(changes(&fake), ["PATCH /api/cards/c2"]);
    assert_eq!(fake.asked()[0].1, json!({"name": "Appeler Sam demain"}));

    // "Demain": the end of tomorrow (the clock's 4 November, UTC).
    let tomorrow: jiff::Timestamp = "2026-11-05T23:59:59Z".parse()?;
    run.change(Change::Edit {
        task: TaskId::new("c2"),
        edit: Edit {
            due: Some(Some(tomorrow)),
            ..Edit::default()
        },
    });
    run.until(|s| s.pending.is_empty() && s.tasks[1].due == Some(tomorrow))?;
    assert_eq!(fake.asked().len(), 2);
    assert_eq!(
        fake.asked()[1].1,
        json!({"dueDate": "2026-11-05T23:59:59Z"})
    );

    // A project: its label made on the board, then put on the card.
    run.change(Change::Project {
        task: TaskId::new("c2"),
        project: Some("hocus-site".to_owned()),
        was: None,
    });
    let tasks = run.until(|s| s.pending.is_empty() && s.tasks[1].labels == ["hocus-site"])?;
    assert_eq!(
        changes(&fake)[2..],
        [
            "POST /api/boards/1/labels",
            "POST /api/cards/c2/card-labels"
        ]
    );
    assert_eq!(
        tasks.tasks[1].project_in(&["Hocus-Site".to_owned()]),
        Some("Hocus-Site")
    );
    // Another card to the same project: the label is the board's already
    // (case and accents ignored).
    run.change(Change::Project {
        task: TaskId::new("c1"),
        project: Some("HOCUS-SITE".to_owned()),
        was: None,
    });
    run.until(|s| s.pending.is_empty() && !s.tasks[0].labels.is_empty())?;
    assert_eq!(changes(&fake)[4..], ["POST /api/cards/c1/card-labels"]);
    // Taken off.
    run.change(Change::Project {
        task: TaskId::new("c1"),
        project: None,
        was: Some("hocus-site".to_owned()),
    });
    run.until(|s| s.pending.is_empty() && s.tasks[0].labels.is_empty())?;
    assert_eq!(
        changes(&fake)[5..],
        [format!(
            "DELETE /api/cards/c1/card-labels/labelId:{}",
            fake.with(|b| b.labels[0].0.clone())
        )]
    );

    // Deleted: Planka 2's trash, one call.
    run.change(Change::Delete {
        task: TaskId::new("c3"),
    });
    let tasks = run.until(|s| s.pending.is_empty() && s.tasks.len() == 2)?;
    assert_eq!(titles(&tasks), ["Relire la spec", "Appeler Sam demain"]);
    assert_eq!(changes(&fake)[6..], ["PATCH /api/cards/c3"]);
    assert_eq!(fake.asked()[6].1, json!({"listId": "14"}));
    assert_eq!(fake.ids("14"), ["c3"]);
    Ok(())
}

#[test]
fn planka_1_deletes_for_good_and_the_done_columns_top_is_read() -> anyhow::Result<()> {
    let fake = sprint()?;
    // Planka 1: no archive, no trash lists.
    fake.with(|b| b.lists.retain(|l| l.kind == "active" || l.kind == "closed"));
    fake.with(|b| {
        for i in 0..6 {
            b.cards.push(Card {
                id: format!("d{}", i + 2),
                list: "12".to_owned(),
                name: format!("Fait {i}"),
                position: 8192.0 * f64::from(i + 1),
                due: None,
                description: None,
            });
        }
    });
    let mut run = start(&planka(&fake, ""), Some(TOKEN))?;
    let read = run.until(fresh)?;
    // The latest ticked: the done column's first 5.
    let done: Vec<&str> = read.done.iter().map(|t| t.title.as_str()).collect();
    assert_eq!(done, ["Fait hier", "Fait 0", "Fait 1", "Fait 2", "Fait 3"]);
    run.change(Change::Delete {
        task: TaskId::new("c3"),
    });
    run.until(|s| s.pending.is_empty() && s.tasks.len() == 2)?;
    assert_eq!(changes(&fake), ["DELETE /api/cards/c3"]);
    // Unticking one of them: back to the top of the tasks.
    run.change(Change::Untick {
        task: TaskId::new("d3"),
    });
    let tasks = run.until(|s| s.pending.is_empty() && s.tasks.len() == 3)?;
    assert_eq!(titles(&tasks)[0], "Fait 1");
    Ok(())
}

#[test]
fn a_refused_edit_is_put_back_and_dropped() -> anyhow::Result<()> {
    let fake = sprint()?;
    fake.with(|b| b.viewer = true);
    let mut run = start(&planka(&fake, ""), Some(TOKEN))?;
    run.until(fresh)?;
    run.change(Change::Edit {
        task: TaskId::new("c2"),
        edit: Edit {
            title: Some("Autre".to_owned()),
            ..Edit::default()
        },
    });
    let tasks = run.until(|s| s.pending.is_empty() && !s.dropped.is_empty())?;
    assert_eq!(titles(&tasks)[1], "Appeler Sam");
    assert!(matches!(
        tasks.dropped[0].refused,
        Some(SourceError::Refused(_))
    ));
    Ok(())
}

/// #1016: a note is one comment on its card, shown at once; a comment
/// written elsewhere is read when the board's count says so, and only
/// then; the last 5, the latest first.
#[test]
fn a_note_is_a_comment_and_comments_are_read_when_their_count_changes() -> anyhow::Result<()> {
    let fake = sprint()?;
    let mut run = start(&planka(&fake, ""), Some(TOKEN))?;
    let read = run.until(fresh)?;
    assert!(read.caps.note);
    assert_eq!(fake.with(|b| b.comments_read), 0, "no comment, none read");
    run.change(Change::Note {
        task: TaskId::new("c1"),
        text: "Claude · PR ouverte".to_owned(),
    });
    let noted = run.until(|s| s.pending.is_empty() && s.tasks[0].notes.len() == 1)?;
    assert_eq!(noted.tasks[0].notes[0].text, "Claude · PR ouverte");
    let asked = fake.asked();
    assert_eq!(asked.len(), 1, "{asked:?}");
    assert_eq!(asked[0].0, "POST /api/cards/c1/comments");
    assert_eq!(asked[0].1["text"], "Claude · PR ouverte");
    // Six comments on c2 from elsewhere: its last 5 read, once.
    fake.with(|b| {
        for n in 1..=6 {
            let at = format!("2026-11-03T09:0{n}:00.000Z");
            b.comments.push(("c2".to_owned(), format!("Vu {n}"), at));
        }
    });
    run.workers.refresh();
    let read = run.until(|s| fresh(s) && s.tasks[1].notes.len() == 5)?;
    let notes: Vec<&str> = read.tasks[1]
        .notes
        .iter()
        .map(|n| n.text.as_str())
        .collect();
    assert_eq!(notes, ["Vu 6", "Vu 5", "Vu 4", "Vu 3", "Vu 2"]);
    assert_eq!(read.tasks[0].notes[0].text, "Claude · PR ouverte");
    let reads = fake.with(|b| b.comments_read);
    run.workers.refresh();
    run.until(fresh)?;
    run.workers.refresh();
    let again = run.until(fresh)?;
    assert_eq!(
        fake.with(|b| b.comments_read),
        reads,
        "read again unchanged"
    );
    assert_eq!(again.tasks[1].notes.len(), 5);
    Ok(())
}
