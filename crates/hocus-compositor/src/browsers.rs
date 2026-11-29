//! Browsers' tabs (docs/design/projects.md §8.3, lot C of #789): read from
//! the browsers' own session files, which they keep for their crash
//! recovery, on a worker thread (never on the loop); no extension, nothing
//! in the browser changed.
//!
//! - **Which windows**: those whose app id (or desktop entry) is Firefox's
//!   or a Chromium's ([`of_app`]).
//! - **Firefox**: its profiles (`profiles.ini`) in its four places; the one
//!   running is the one whose `lock` names a process alive on this
//!   machine, else the one whose session was written last. Its file is
//!   `sessionstore-backups/recovery.jsonlz4` (`sessionstore.jsonlz4` once
//!   it quit): mozLz4 ([`mozlz4`]), JSON inside ([`firefox_session`]).
//!   Private windows are not written; one that would be is left out.
//! - **Chromium**: the profile last used (`Local State`), its newest
//!   `Sessions/Session_*`: SNSS ([`snss`]), its commands read as
//!   Chromium's `components/sessions` (BSD) writes them; incognito windows
//!   are not written.
//! - **Matching** a window to the file's open ones ([`matched`]): its title
//!   without the browser's suffix against each saved window's selected
//!   tab's title; two alike are told apart by their size. Those left (a
//!   Chromium writes a page's title only when it rebuilds its file, so
//!   most of its tabs have none there) by elimination, when as many of the
//!   browser's windows as the file's are left, in the order they opened
//!   against the file's. A window the file says closed is never one open
//!   (#913: Firefox keeps earlier copies of a window in `_closedWindows`).
//!   A private window (its title says so) is never matched.
//!
//! Addresses and titles are never logged ([`Tab`]'s `Debug` says neither).

use std::{
    collections::HashMap,
    path::{Path, PathBuf},
};

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// A browser's family, as the project's file says it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Kind {
    #[default]
    Firefox,
    Chromium,
}

/// A browser a window is of: its family, and for a Chromium its folder
/// under the configuration's home.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Browser {
    pub kind: Kind,
    pub folder: &'static str,
}

/// Firefox's app ids and entries' ids (§8.3).
const FIREFOXES: [&str; 4] = [
    "firefox",
    "org.mozilla.firefox",
    "firefox-esr",
    "firefox_firefox",
];

/// The Chromiums' app ids and entries' ids, and their folders.
const CHROMIUMS: [(&str, &str); 11] = [
    ("chromium", "chromium"),
    ("chromium-browser", "chromium"),
    ("google-chrome", "google-chrome"),
    ("google-chrome-stable", "google-chrome"),
    ("brave-browser", "BraveSoftware/Brave-Browser"),
    ("brave-browser-stable", "BraveSoftware/Brave-Browser"),
    ("com.brave.browser", "BraveSoftware/Brave-Browser"),
    ("vivaldi", "vivaldi"),
    ("vivaldi-stable", "vivaldi"),
    ("microsoft-edge", "microsoft-edge"),
    ("microsoft-edge-stable", "microsoft-edge"),
];

/// The browser of an app id or a desktop entry's id, if it is one.
pub fn of_app(id: &str) -> Option<Browser> {
    let id = id.to_lowercase();
    if FIREFOXES.contains(&id.as_str()) {
        return Some(Browser {
            kind: Kind::Firefox,
            folder: "",
        });
    }
    CHROMIUMS
        .iter()
        .find(|(app, _)| *app == id)
        .map(|(_, folder)| Browser {
            kind: Kind::Chromium,
            folder,
        })
}

/// Where the browsers keep their files: the home, and the configuration's
/// home (`$XDG_CONFIG_HOME`, else `~/.config`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Places {
    pub home: PathBuf,
    pub config: PathBuf,
}

/// A tab: its address, its title, whether it is pinned. Never logged.
#[derive(Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Tab {
    pub url: String,
    #[serde(default)]
    pub title: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub pinned: bool,
}

impl std::fmt::Debug for Tab {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Tab")
    }
}

/// A browser window as a project keeps it (§6, `[window.browser]`): its
/// tabs in order and the one shown (from 1); none, and `selected` 0, when
/// they could not be read (the window was not found in the file).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct SavedBrowser {
    pub kind: Kind,
    #[serde(default)]
    pub selected: usize,
    #[serde(default, rename = "tab", skip_serializing_if = "Vec::is_empty")]
    pub tabs: Vec<Tab>,
}

impl SavedBrowser {
    /// Whether its tabs were read.
    pub fn read(&self) -> bool {
        !self.tabs.is_empty()
    }

    /// The title of the tab it shows.
    pub fn shown_title(&self) -> Option<&str> {
        self.tabs
            .get(self.selected.saturating_sub(1))
            .map(|t| t.title.as_str())
    }

    /// The addresses it opens again, in order: those a browser takes from
    /// its command line (a scheme, never an option), 200 at most.
    pub fn addresses(&self) -> Vec<String> {
        self.tabs
            .iter()
            .map(|t| t.url.trim())
            .filter(|u| openable(u))
            .take(200)
            .map(str::to_owned)
            .collect()
    }
}

/// Whether `url` may be given on a browser's command line: a scheme, and
/// nothing an option could be read in.
fn openable(url: &str) -> bool {
    let Some((scheme, _)) = url.split_once(':') else {
        return false;
    };
    !url.starts_with('-')
        && !url.chars().any(char::is_whitespace)
        && scheme
            .chars()
            .next()
            .is_some_and(|c| c.is_ascii_alphabetic())
        && scheme
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '.' | '-'))
}

/// An address's host, as the card shows it (§4, §10: never the whole
/// address): `github.com`, `localhost:4321`; a scheme without one, its
/// scheme (`about`, `file`).
pub fn host_of(url: &str) -> String {
    let Some((scheme, rest)) = url.split_once(':') else {
        return String::new();
    };
    let Some(rest) = rest.strip_prefix("//") else {
        return scheme.to_owned();
    };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    let host = authority.rsplit('@').next().unwrap_or_default();
    if host.is_empty() {
        scheme.to_owned()
    } else {
        host.to_owned()
    }
}

/// What a command line opening `addresses` in one new window adds (§8.3):
/// Chromium's `--new-window URL…`; Firefox's `--new-window URL` for one,
/// and the addresses alone for several, which Firefox opens together in
/// one new window (`nsDefaultCommandLineHandler`: more than one address
/// for the default window never goes to an existing one).
pub fn new_window_args(kind: Kind, addresses: &[String]) -> Vec<String> {
    match (kind, addresses) {
        (_, []) => Vec::new(),
        (Kind::Firefox, [one]) => vec!["--new-window".to_owned(), one.clone()],
        (Kind::Firefox, many) => many.to_vec(),
        (Kind::Chromium, many) => std::iter::once("--new-window".to_owned())
            .chain(many.iter().cloned())
            .collect(),
    }
}

// --- What a file says ----------------------------------------------------------------------

/// A window as a session file says it: its tabs, the one shown (from 0),
/// its size when the file has it, and whether it was closed.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct FileWindow {
    pub tabs: Vec<Tab>,
    pub selected: usize,
    pub size: Option<(i32, i32)>,
    pub closed: bool,
}

impl FileWindow {
    fn shown_title(&self) -> &str {
        self.tabs
            .get(self.selected)
            .or_else(|| self.tabs.first())
            .map_or("", |t| t.title.as_str())
    }

    /// As a project keeps it.
    pub fn saved(&self, kind: Kind) -> SavedBrowser {
        SavedBrowser {
            kind,
            selected: self.selected.min(self.tabs.len().saturating_sub(1)) + 1,
            tabs: self.tabs.clone(),
        }
    }
}

/// mozLz4's content: the 8 bytes `mozLz40\0`, the size as 4 little-endian
/// bytes, then one LZ4 block (lz4's block format).
pub fn mozlz4(bytes: &[u8]) -> Option<Vec<u8>> {
    let rest = bytes.strip_prefix(b"mozLz40\0")?;
    let size = u32::from_le_bytes(rest.get(..4)?.try_into().ok()?);
    // A session larger than this is not one.
    if size > 256 << 20 {
        return None;
    }
    lz4_block(rest.get(4..)?, size as usize)
}

/// An LZ4 block of `size` bytes once decompressed: sequences of a token,
/// literals, then a match (an offset back and a length) but for the last.
pub fn lz4_block(input: &[u8], size: usize) -> Option<Vec<u8>> {
    let mut out: Vec<u8> = Vec::with_capacity(size);
    let mut at = 0;
    let byte = |at: &mut usize| -> Option<u8> {
        let b = *input.get(*at)?;
        *at += 1;
        Some(b)
    };
    let length = |at: &mut usize, first: usize| -> Option<usize> {
        let mut n = first;
        if first == 15 {
            loop {
                let more = byte(at)?;
                n += usize::from(more);
                if more != 255 {
                    break;
                }
            }
        }
        Some(n)
    };
    while at < input.len() {
        let token = byte(&mut at)?;
        let literals = length(&mut at, usize::from(token >> 4))?;
        out.extend_from_slice(input.get(at..at.checked_add(literals)?)?);
        at += literals;
        if at >= input.len() {
            break;
        }
        let offset = usize::from(u16::from_le_bytes([byte(&mut at)?, byte(&mut at)?]));
        if offset == 0 || offset > out.len() {
            return None;
        }
        let count = length(&mut at, usize::from(token & 15))? + 4;
        if out.len() + count > size {
            return None;
        }
        let from = out.len() - offset;
        // Byte by byte: a match may overlap what it writes.
        for i in 0..count {
            let b = *out.get(from + i)?;
            out.push(b);
        }
    }
    (out.len() == size).then_some(out)
}

/// Firefox's session (its JSON): its windows, then those closed
/// (`_closedWindows`). Private windows are left out.
pub fn firefox_session(json: &[u8]) -> Option<Vec<FileWindow>> {
    let value: Value = serde_json::from_slice(json).ok()?;
    let windows = |key: &str, closed: bool| -> Vec<FileWindow> {
        value
            .get(key)
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter(|w| !w.get("isPrivate").and_then(Value::as_bool).unwrap_or(false))
            .filter_map(|w| firefox_window(w, closed))
            .collect()
    };
    let mut out = windows("windows", false);
    out.extend(windows("_closedWindows", true));
    Some(out)
}

fn firefox_window(w: &Value, closed: bool) -> Option<FileWindow> {
    let number = |v: &Value, key: &str| v.get(key).and_then(Value::as_i64);
    let tabs: Vec<Tab> = w
        .get("tabs")
        .and_then(Value::as_array)?
        .iter()
        .filter_map(|tab| {
            let entries = tab.get("entries").and_then(Value::as_array)?;
            let index = usize::try_from(number(tab, "index").unwrap_or(1)).unwrap_or(1);
            let entry = entries.get(index.saturating_sub(1)).or(entries.last())?;
            let text = |key: &str| {
                entry
                    .get(key)
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_owned()
            };
            Some(Tab {
                url: text("url"),
                title: text("title"),
                pinned: tab.get("pinned").and_then(Value::as_bool).unwrap_or(false),
            })
        })
        .filter(|t| !t.url.is_empty())
        .collect();
    if tabs.is_empty() {
        return None;
    }
    let selected = usize::try_from(number(w, "selected").unwrap_or(1).max(1) - 1).unwrap_or(0);
    let size = number(w, "width")
        .zip(number(w, "height"))
        .and_then(|(w, h)| Some((i32::try_from(w).ok()?, i32::try_from(h).ok()?)));
    Some(FileWindow {
        tabs,
        selected,
        size,
        closed,
    })
}

// --- Chromium's SNSS ------------------------------------------------------------------------

/// SNSS's commands read (`components/sessions/core/session_service_commands.cc`).
mod command {
    pub const SET_TAB_WINDOW: u8 = 0;
    pub const SET_TAB_INDEX_IN_WINDOW: u8 = 2;
    pub const PRUNED_FROM_BACK: u8 = 5;
    pub const UPDATE_TAB_NAVIGATION: u8 = 6;
    pub const SELECTED_NAVIGATION_INDEX: u8 = 7;
    pub const SELECTED_TAB_IN_INDEX: u8 = 8;
    pub const SET_WINDOW_TYPE: u8 = 9;
    pub const PINNED_STATE: u8 = 12;
    pub const WINDOW_BOUNDS: u8 = 14;
    pub const TAB_CLOSED: u8 = 16;
    pub const WINDOW_CLOSED: u8 = 17;
    pub const PRUNED: u8 = 24;
}

#[derive(Debug, Default)]
struct SnssTab {
    window: i32,
    index: i32,
    navigations: std::collections::BTreeMap<i32, (String, String)>,
    shown: Option<i32>,
    pinned: bool,
    closed: bool,
}

#[derive(Debug, Default)]
struct SnssWindow {
    selected: i32,
    normal: bool,
    size: Option<(i32, i32)>,
    closed: bool,
}

/// A command's payload, read as its structures are laid out (4-byte
/// integers, little-endian).
fn int(payload: &[u8], at: usize) -> Option<i32> {
    Some(i32::from_le_bytes(
        payload.get(at..at + 4)?.try_into().ok()?,
    ))
}

/// A pickle (`base::Pickle`): its 4-byte header, then its fields, each
/// aligned to 4 bytes.
struct Pickle<'a> {
    data: &'a [u8],
    at: usize,
}

impl<'a> Pickle<'a> {
    fn new(data: &'a [u8]) -> Self {
        Self { data, at: 4 }
    }

    fn int(&mut self) -> Option<i32> {
        let v = int(self.data, self.at)?;
        self.at += 4;
        Some(v)
    }

    fn bytes(&mut self, len: usize) -> Option<&'a [u8]> {
        let out = self.data.get(self.at..self.at.checked_add(len)?)?;
        self.at += len.div_ceil(4) * 4;
        Some(out)
    }

    fn string(&mut self) -> Option<String> {
        let len = usize::try_from(self.int()?).ok()?;
        Some(String::from_utf8_lossy(self.bytes(len)?).into_owned())
    }

    fn string16(&mut self) -> Option<String> {
        let len = usize::try_from(self.int()?).ok()?;
        let raw = self.bytes(len.checked_mul(2)?)?;
        let units: Vec<u16> = raw
            .as_chunks::<2>()
            .0
            .iter()
            .map(|c| u16::from_le_bytes(*c))
            .collect();
        Some(String::from_utf16_lossy(&units))
    }
}

/// Chromium's session file (SNSS): the 4 bytes `SNSS`, a version (1 or 3;
/// 2 and 4 are encrypted, not read), then commands, each a 16-bit size, an
/// 8-bit id and its payload. Its normal windows, those closed too, each
/// with its tabs in order.
pub fn snss(bytes: &[u8]) -> Option<Vec<FileWindow>> {
    let rest = bytes.strip_prefix(b"SNSS")?;
    let version = int(rest, 0)?;
    if !matches!(version, 1 | 3) {
        return None;
    }
    let mut at = 4;
    let mut tabs: HashMap<i32, SnssTab> = HashMap::new();
    let mut windows: HashMap<i32, SnssWindow> = HashMap::new();
    let mut order: Vec<i32> = Vec::new();
    let mut window = |id: i32, windows: &mut HashMap<i32, SnssWindow>| {
        if !order.contains(&id) {
            order.push(id);
        }
        windows.entry(id).or_insert_with(|| SnssWindow {
            normal: true,
            ..SnssWindow::default()
        });
    };
    while let Some(Ok(head)) = rest.get(at..at + 2).map(<[u8; 2]>::try_from) {
        let size = usize::from(u16::from_le_bytes(head));
        let Some(body) = rest.get(at + 2..at + 2 + size) else {
            // A file cut short: what was read stays.
            break;
        };
        at += 2 + size;
        let Some((&id, payload)) = body.split_first() else {
            continue;
        };
        let pair = || Some((int(payload, 0)?, int(payload, 4)?));
        match id {
            command::SET_TAB_WINDOW => {
                if let Some((w, t)) = pair() {
                    window(w, &mut windows);
                    tabs.entry(t).or_default().window = w;
                }
            }
            command::SET_TAB_INDEX_IN_WINDOW => {
                if let Some((t, index)) = pair() {
                    tabs.entry(t).or_default().index = index;
                }
            }
            command::PRUNED_FROM_BACK => {
                if let Some((t, count)) = pair() {
                    tabs.entry(t)
                        .or_default()
                        .navigations
                        .retain(|i, _| *i < count);
                }
            }
            command::PRUNED => {
                if let (Some((t, index)), Some(count)) = (pair(), int(payload, 8)) {
                    let tab = tabs.entry(t).or_default();
                    let kept = std::mem::take(&mut tab.navigations);
                    tab.navigations = kept
                        .into_iter()
                        .filter(|(i, _)| *i < index || *i >= index + count)
                        .map(|(i, n)| (if i >= index + count { i - count } else { i }, n))
                        .collect();
                }
            }
            command::UPDATE_TAB_NAVIGATION => {
                let mut pickle = Pickle::new(payload);
                let read = (|| {
                    let tab = pickle.int()?;
                    let index = pickle.int()?;
                    let url = pickle.string()?;
                    let title = pickle.string16()?;
                    Some((tab, index, url, title))
                })();
                if let Some((t, index, url, title)) = read {
                    tabs.entry(t)
                        .or_default()
                        .navigations
                        .insert(index, (url, title));
                }
            }
            command::SELECTED_NAVIGATION_INDEX => {
                if let Some((t, index)) = pair() {
                    tabs.entry(t).or_default().shown = Some(index);
                }
            }
            command::SELECTED_TAB_IN_INDEX => {
                if let Some((w, index)) = pair() {
                    window(w, &mut windows);
                    if let Some(win) = windows.get_mut(&w) {
                        win.selected = index;
                    }
                }
            }
            command::SET_WINDOW_TYPE => {
                if let Some((w, kind)) = pair() {
                    window(w, &mut windows);
                    if let Some(win) = windows.get_mut(&w) {
                        win.normal = kind == 0;
                    }
                }
            }
            command::PINNED_STATE => {
                if let (Some(t), Some(&pinned)) = (int(payload, 0), payload.get(4)) {
                    tabs.entry(t).or_default().pinned = pinned != 0;
                }
            }
            command::WINDOW_BOUNDS => {
                if let (Some(w), Some(width), Some(height)) =
                    (int(payload, 0), int(payload, 12), int(payload, 16))
                {
                    window(w, &mut windows);
                    if let Some(win) = windows.get_mut(&w) {
                        win.size = Some((width, height));
                    }
                }
            }
            command::TAB_CLOSED => {
                if let Some(t) = int(payload, 0) {
                    tabs.entry(t).or_default().closed = true;
                }
            }
            command::WINDOW_CLOSED => {
                if let Some(w) = int(payload, 0)
                    && let Some(win) = windows.get_mut(&w)
                {
                    win.closed = true;
                }
            }
            _ => {}
        }
    }
    let mut out = Vec::new();
    for id in order {
        let Some(win) = windows.get(&id).filter(|w| w.normal) else {
            continue;
        };
        let mut theirs: Vec<&SnssTab> = tabs
            .values()
            .filter(|t| t.window == id && !t.closed && !t.navigations.is_empty())
            .collect();
        theirs.sort_by_key(|t| t.index);
        let tabs: Vec<Tab> = theirs
            .iter()
            .filter_map(|t| {
                let shown = t
                    .shown
                    .and_then(|i| t.navigations.get(&i))
                    .or_else(|| t.navigations.values().last())?;
                Some(Tab {
                    url: shown.0.clone(),
                    title: shown.1.clone(),
                    pinned: t.pinned,
                })
            })
            .collect();
        if tabs.is_empty() {
            continue;
        }
        out.push(FileWindow {
            selected: usize::try_from(win.selected).unwrap_or(0),
            tabs,
            size: win.size,
            closed: win.closed,
        });
    }
    Some(out)
}

// --- Matching --------------------------------------------------------------------------------

/// What a browser window's title says: its page's title, or that it is
/// private.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Shown {
    Page(String),
    Private,
}

const PRIVATE_WORDS: [&str; 5] = [
    "private browsing",
    "navigation privée",
    "incognito",
    "inprivate",
    "privé",
];
const BROWSER_WORDS: [&str; 7] = [
    "firefox", "mozilla", "chromium", "chrome", "brave", "vivaldi", "edge",
];

/// A browser window's title without its browser's suffix ("hocus-site ·
/// Accueil — Mozilla Firefox", "… - Chromium"), or that it is private.
pub fn shown(title: &str) -> Shown {
    let title = title.trim();
    let split = [" — ", " – ", " - "]
        .iter()
        .filter_map(|sep| title.rfind(sep).map(|at| (at, sep.len())))
        .max_by_key(|(at, _)| *at);
    let (page, tail) = match split {
        Some((at, len)) => (
            title.get(..at).unwrap_or_default(),
            title.get(at + len..).unwrap_or_default(),
        ),
        None => ("", title),
    };
    let tail_low = tail.to_lowercase();
    if PRIVATE_WORDS.iter().any(|w| tail_low.contains(w)) {
        return Shown::Private;
    }
    if BROWSER_WORDS.iter().any(|w| tail_low.contains(w)) {
        Shown::Page(page.trim().to_owned())
    } else {
        Shown::Page(title.to_owned())
    }
}

/// A window to match: its title as [`shown`] says it, its size, and when
/// it opened among its browser's windows (its id).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Seen {
    pub title: String,
    pub size: (i32, i32),
    pub order: u64,
}

/// Which of `file`'s open windows each of `seen` is (in order), none for
/// one not found; each file window taken once. First by the shown tab's
/// title, the nearest size telling two alike apart. Then, when as many of
/// `seen` as of the file's open windows are left (the same windows, their
/// titles unknown or out of date in the file), those left in the order
/// they opened take those of the file in its order (a browser writes its
/// windows in the order they opened).
pub fn matched(seen: &[Seen], file: &[FileWindow]) -> Vec<Option<usize>> {
    // A closed window is never one still open: its tabs are what it had
    // when it closed, maybe long ago.
    let mut taken: Vec<bool> = file.iter().map(|w| w.closed).collect();
    let mut out: Vec<Option<usize>> = seen
        .iter()
        .map(|s| {
            if s.title.is_empty() {
                return None;
            }
            let pick = file
                .iter()
                .enumerate()
                .filter(|(i, w)| {
                    !taken.get(*i).copied().unwrap_or(true) && w.shown_title().trim() == s.title
                })
                .min_by_key(|(i, w)| {
                    let distance = w.size.map_or(0, |(width, height)| {
                        (width - s.size.0).abs() + (height - s.size.1).abs()
                    });
                    (distance, *i)
                })
                .map(|(i, _)| i);
            if let Some(slot) = pick.and_then(|i| taken.get_mut(i)) {
                *slot = true;
            }
            pick
        })
        .collect();
    let mut left: Vec<usize> = (0..seen.len())
        .filter(|k| out.get(*k).is_some_and(Option::is_none))
        .collect();
    let free: Vec<usize> = (0..file.len())
        .filter(|i| !taken.get(*i).copied().unwrap_or(true))
        .collect();
    if left.len() == free.len() {
        left.sort_by_key(|k| seen.get(*k).map_or(u64::MAX, |s| s.order));
        for (k, i) in left.into_iter().zip(free) {
            if let Some(slot) = out.get_mut(k) {
                *slot = Some(i);
            }
        }
    }
    out
}

/// Which of `kept` (a closed project's, each with a window it keeps) a
/// window showing `title` is a copy of, which its browser reopened by
/// itself at log in (#915: Firefox, ended before it wrote that the
/// project's window closed, brings it back): the window it keeps shows the
/// same tab, its tabs read. Never when one of the last session's windows
/// of that browser, which it reopens too, showed that tab or a tab not
/// known (`session`, none then): unsure, the window stays. Never a private
/// window, nor one without its page's title.
pub fn ghost_of<'a, T>(
    title: &str,
    session: &[Option<&str>],
    kept: impl IntoIterator<Item = (T, &'a SavedBrowser)>,
) -> Option<T> {
    let Shown::Page(page) = shown(title) else {
        return None;
    };
    let page = page.trim();
    if page.is_empty() || session.iter().any(|t| t.is_none_or(|t| t.trim() == page)) {
        return None;
    }
    kept.into_iter()
        .find(|(_, b)| b.read() && b.shown_title().is_some_and(|t| t.trim() == page))
        .map(|(of, _)| of)
}

// --- Profiles --------------------------------------------------------------------------------

/// The paths `profiles.ini` in `root` names.
fn profiles_in(root: &Path) -> Vec<PathBuf> {
    let Ok(text) = std::fs::read_to_string(root.join("profiles.ini")) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    let mut path: Option<String> = None;
    let mut relative = true;
    let flush = |path: &mut Option<String>, relative: bool, out: &mut Vec<PathBuf>| {
        if let Some(p) = path.take() {
            let p = if relative {
                root.join(p)
            } else {
                PathBuf::from(p)
            };
            if !out.contains(&p) {
                out.push(p);
            }
        }
    };
    for line in text.lines().map(str::trim) {
        if line.starts_with('[') {
            flush(&mut path, relative, &mut out);
            relative = true;
        } else if let Some(p) = line.strip_prefix("Path=") {
            path = Some(p.to_owned());
        } else if let Some(r) = line.strip_prefix("IsRelative=") {
            relative = r != "0";
        }
    }
    flush(&mut path, relative, &mut out);
    out
}

/// Whether profile `dir`'s `lock` names a process alive here
/// (`IP:+PID`).
fn locked_here(dir: &Path) -> bool {
    let Ok(target) = std::fs::read_link(dir.join("lock")) else {
        return false;
    };
    target
        .to_string_lossy()
        .rsplit_once(":+")
        .and_then(|(_, pid)| pid.parse::<u32>().ok())
        .is_some_and(|pid| Path::new("/proc").join(pid.to_string()).exists())
}

/// Firefox's session files in profile `dir`, the newest first.
fn firefox_files(dir: &Path) -> [PathBuf; 2] {
    [
        dir.join("sessionstore-backups/recovery.jsonlz4"),
        dir.join("sessionstore.jsonlz4"),
    ]
}

fn modified(path: &Path) -> Option<std::time::SystemTime> {
    std::fs::metadata(path).and_then(|m| m.modified()).ok()
}

/// Firefox's profile running: the one locked here, else the one whose
/// session was written last.
pub fn firefox_profile(places: &Places) -> Option<PathBuf> {
    let roots = [
        places.home.join(".mozilla/firefox"),
        places.config.join("mozilla/firefox"),
        places
            .home
            .join(".var/app/org.mozilla.firefox/.mozilla/firefox"),
        places.home.join("snap/firefox/common/.mozilla/firefox"),
    ];
    let profiles: Vec<PathBuf> = roots.iter().flat_map(|r| profiles_in(r)).collect();
    if let Some(running) = profiles.iter().find(|p| locked_here(p)) {
        return Some(running.clone());
    }
    profiles
        .into_iter()
        .filter_map(|p| {
            let newest = firefox_files(&p).iter().filter_map(|f| modified(f)).max()?;
            Some((newest, p))
        })
        .max_by_key(|(at, _)| *at)
        .map(|(_, p)| p)
}

/// A Chromium's profile last used, in its `folder` of the configuration's
/// home: `Local State`'s `profile.last_used`, else `Default`.
pub fn chromium_profile(places: &Places, folder: &str) -> PathBuf {
    let root = places.config.join(folder);
    let last = std::fs::read(root.join("Local State"))
        .ok()
        .and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok())
        .and_then(|v| {
            v.pointer("/profile/last_used")
                .and_then(Value::as_str)
                .filter(|p| !p.is_empty() && !p.contains('/'))
                .map(str::to_owned)
        });
    root.join(last.unwrap_or_else(|| "Default".to_owned()))
}

/// A Chromium profile's newest `Sessions/Session_*`.
fn chromium_file(profile: &Path) -> Option<PathBuf> {
    std::fs::read_dir(profile.join("Sessions"))
        .ok()?
        .filter_map(Result::ok)
        .filter(|e| e.file_name().to_string_lossy().starts_with("Session_"))
        .map(|e| e.path())
        .max_by_key(|p| (modified(p), p.clone()))
}

/// Whether a browser reopens its own windows as it starts (§8.3, §13 D):
/// Firefox's `browser.startup.page` 3, or its last session ended abruptly
/// (it resumes it), Chromium's `session.restore_on_startup` 1.
pub fn restores_itself(browser: Browser, places: &Places) -> bool {
    match browser.kind {
        Kind::Firefox => firefox_profile(places).is_some_and(|profile| {
            let prefs = std::fs::read_to_string(profile.join("prefs.js")).unwrap_or_default();
            let set = |pref: &str| {
                prefs.lines().any(|l| {
                    let l: String = l.chars().filter(|c| !c.is_whitespace()).collect();
                    l == pref
                })
            };
            set("user_pref(\"browser.startup.page\",3);")
                || (!set("user_pref(\"browser.sessionstore.resume_from_crash\",false);")
                    && firefox_ended_abruptly(&profile))
        }),
        Kind::Chromium => {
            std::fs::read(chromium_profile(places, browser.folder).join("Preferences"))
                .ok()
                .and_then(|b| serde_json::from_slice::<Value>(&b).ok())
                .and_then(|v| {
                    v.pointer("/session/restore_on_startup")
                        .and_then(Value::as_i64)
                })
                == Some(1)
        }
    }
}

/// Whether Firefox's last session in profile `dir` ended without its
/// final write, which it then reopens itself, every window (its
/// `resume_from_crash`): as a log out's `SIGTERM` ends it while its handler
/// of it is not installed (Mozilla's bug 2086801). Its checkpoints
/// (`sessionCheckpoints.json`) lack `sessionstore-final-state-write-complete`;
/// without them, there is a recovery file and no clean one.
fn firefox_ended_abruptly(dir: &Path) -> bool {
    match std::fs::read(dir.join("sessionCheckpoints.json")) {
        Ok(bytes) => {
            serde_json::from_slice::<Value>(&bytes).ok().and_then(|v| {
                v.get("sessionstore-final-state-write-complete")
                    .and_then(Value::as_bool)
            }) != Some(true)
        }
        Err(_) => {
            !dir.join("sessionstore.jsonlz4").exists()
                && dir.join("sessionstore-backups/recovery.jsonlz4").exists()
        }
    }
}

/// Reads the browsers' files for windows, off the loop; remembers each
/// browser's profile, for a read once its lock went (Firefox quit).
#[derive(Debug, Default)]
pub struct Reader {
    profiles: HashMap<Browser, PathBuf>,
}

/// A browser window handed to the reader: its browser, its title, its
/// size, and when it opened among the others (its id).
#[derive(Debug, Clone)]
pub struct Asked {
    pub browser: Browser,
    pub title: String,
    pub size: (i32, i32),
    pub order: u64,
}

impl Asked {
    /// As it is matched; none for a private window.
    fn seen(&self) -> Option<Seen> {
        match shown(&self.title) {
            Shown::Private => None,
            Shown::Page(title) => Some(Seen {
                title,
                size: self.size,
                order: self.order,
            }),
        }
    }
}

/// Where a browser window's tabs come from, or why it has none: what the
/// journal says of it, never an address or a title (§9).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    /// Its browser's file, the window found by its shown tab's title.
    Title,
    /// Its browser's file, the window found by elimination ([`matched`]).
    Elimination,
    /// Not found in its browser's file: the tabs it came back with, one of
    /// which it shows (its browser had not written it yet, #976).
    CameBack,
    /// A private window, which its browser never writes.
    Private,
    /// No profile of its browser.
    NoProfile,
    /// Its browser's session file is missing or could not be read.
    NoFile,
    /// Not among its browser's file's `open` windows, that file written
    /// `written` seconds before.
    NotFound { open: usize, written: Option<u64> },
}

impl std::fmt::Display for Source {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Title => f.write_str("its browser's file, by its tab's title"),
            Self::Elimination => f.write_str("its browser's file, by elimination"),
            Self::CameBack => f.write_str("the tabs it came back with, not in its browser's file"),
            Self::Private => f.write_str("a private window: none written"),
            Self::NoProfile => f.write_str("no profile of its browser"),
            Self::NoFile => f.write_str("its browser's session file missing or unreadable"),
            Self::NotFound { open, written } => {
                write!(f, "not among the {open} open windows of its browser's file")?;
                match written {
                    Some(s) => write!(f, ", written {s} s before"),
                    None => Ok(()),
                }
            }
        }
    }
}

/// What the reader found of a window: its tabs (none for a private
/// window, empty when not read), and where from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Read {
    pub browser: Option<SavedBrowser>,
    pub from: Source,
}

/// A browser's file as read: its windows, and how long ago it was written
/// (seconds).
struct File {
    windows: Vec<FileWindow>,
    written: Option<u64>,
}

impl Reader {
    fn windows_of(&mut self, browser: Browser, places: &Places) -> Result<File, Source> {
        let profile = match browser.kind {
            Kind::Firefox => firefox_profile(places),
            Kind::Chromium => Some(chromium_profile(places, browser.folder)),
        }
        .or_else(|| self.profiles.get(&browser).cloned())
        .ok_or(Source::NoProfile)?;
        self.profiles.insert(browser, profile.clone());
        let read = match browser.kind {
            Kind::Firefox => firefox_files(&profile).into_iter().find_map(|f| {
                let bytes = std::fs::read(&f).ok()?;
                Some((firefox_session(&mozlz4(&bytes)?)?, f))
            }),
            Kind::Chromium => chromium_file(&profile).and_then(|f| {
                let bytes = std::fs::read(&f).ok()?;
                Some((snss(&bytes)?, f))
            }),
        };
        let (windows, path) = read.ok_or(Source::NoFile)?;
        let written = modified(&path)
            .and_then(|at| std::time::SystemTime::now().duration_since(at).ok())
            .map(|d| d.as_secs());
        Ok(File { windows, written })
    }

    /// What each of `asked` holds: its tabs, empty when it was not found
    /// in its browser's file; none for a private window. Read while they
    /// are open (#913): a browser writes a window it closed seconds later
    /// (Firefox every 15 s), and its file keeps earlier windows closed.
    /// `others`, its browsers' other windows, are matched too, so that
    /// those left are told apart by elimination ([`matched`]). A window
    /// not found that shows a tab of one of `came_back` (the windows its
    /// project came back with, not in the file until its browser writes
    /// it, #976) keeps those.
    pub fn read(
        &mut self,
        places: &Places,
        asked: &[Asked],
        others: &[Asked],
        came_back: &[SavedBrowser],
    ) -> Vec<Read> {
        let mut out: Vec<Read> = asked
            .iter()
            .map(|a| Read {
                browser: Some(SavedBrowser {
                    kind: a.browser.kind,
                    ..SavedBrowser::default()
                }),
                from: Source::NoFile,
            })
            .collect();
        let mut browsers: Vec<Browser> = asked.iter().map(|a| a.browser).collect();
        browsers.sort_by_key(|b| (b.kind == Kind::Chromium, b.folder));
        browsers.dedup();
        for browser in browsers {
            let theirs: Vec<(usize, Seen)> = asked
                .iter()
                .enumerate()
                .filter(|(_, a)| a.browser == browser)
                .filter_map(|(i, a)| {
                    let seen = a.seen();
                    if seen.is_none()
                        && let Some(slot) = out.get_mut(i)
                    {
                        *slot = Read {
                            browser: None,
                            from: Source::Private,
                        };
                    }
                    Some((i, seen?))
                })
                .collect();
            if theirs.is_empty() {
                continue;
            }
            let file = match self.windows_of(browser, places) {
                Ok(file) => file,
                Err(why) => {
                    for (i, _) in &theirs {
                        if let Some(slot) = out.get_mut(*i) {
                            slot.from = why;
                        }
                    }
                    continue;
                }
            };
            // Its other windows after them, matched but not answered.
            let theirs_too = others.iter().filter(|a| a.browser == browser);
            let seen: Vec<Seen> = theirs
                .iter()
                .map(|(_, s)| s.clone())
                .chain(theirs_too.filter_map(Asked::seen))
                .collect();
            let found = matched(&seen, &file.windows);
            let open = file.windows.iter().filter(|w| !w.closed).count();
            for ((i, s), m) in theirs.iter().zip(found) {
                let Some(slot) = out.get_mut(*i) else {
                    continue;
                };
                match m.and_then(|m| file.windows.get(m)) {
                    Some(w) => {
                        *slot = Read {
                            browser: Some(w.saved(browser.kind)),
                            from: if w.shown_title().trim() == s.title {
                                Source::Title
                            } else {
                                Source::Elimination
                            },
                        };
                    }
                    None => {
                        slot.from = Source::NotFound {
                            open,
                            written: file.written,
                        };
                    }
                }
            }
        }
        keep_came_back(asked, &mut out, came_back);
        out
    }
}

/// Each window of `asked` not read that shows a tab of one of `came_back`,
/// none of the windows read showing one, takes it, that tab the one shown.
fn keep_came_back(asked: &[Asked], out: &mut [Read], came_back: &[SavedBrowser]) {
    let shows = |b: &SavedBrowser, title: &str| {
        b.tabs
            .iter()
            .position(|t| !title.is_empty() && t.title.trim() == title)
    };
    let titles: Vec<Option<String>> = asked.iter().map(|a| a.seen().map(|s| s.title)).collect();
    let mut taken: Vec<bool> = came_back
        .iter()
        .map(|b| {
            !b.read()
                || out.iter().zip(&titles).any(|(r, t)| {
                    r.browser.as_ref().is_some_and(SavedBrowser::read)
                        && t.as_deref().is_some_and(|t| shows(b, t).is_some())
                })
        })
        .collect();
    for ((slot, a), title) in out.iter_mut().zip(asked).zip(&titles) {
        let (Some(title), Some(mine)) = (title, slot.browser.as_ref()) else {
            continue;
        };
        if mine.read() {
            continue;
        }
        let pick = came_back.iter().enumerate().find_map(|(k, b)| {
            let free = !taken.get(k).copied().unwrap_or(true);
            let at = shows(b, title).filter(|_| free && b.kind == a.browser.kind)?;
            Some((k, at))
        });
        if let Some((k, at)) = pick
            && let Some(b) = came_back.get(k)
        {
            if let Some(t) = taken.get_mut(k) {
                *t = true;
            }
            *slot = Read {
                browser: Some(SavedBrowser {
                    selected: at + 1,
                    ..b.clone()
                }),
                from: Source::CameBack,
            };
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// An LZ4 block of literals only: valid, if not small.
    pub fn lz4_literals(data: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        let n = data.len();
        if n >= 15 {
            out.push(0xF0);
            let mut rest = n - 15;
            while rest >= 255 {
                out.push(255);
                rest -= 255;
            }
            out.push(rest as u8);
        } else {
            out.push((n as u8) << 4);
        }
        out.extend_from_slice(data);
        out
    }

    /// mozLz4 of `data`.
    pub fn mozlz4_of(data: &[u8]) -> Vec<u8> {
        let mut out = b"mozLz40\0".to_vec();
        out.extend_from_slice(&(data.len() as u32).to_le_bytes());
        out.extend(lz4_literals(data));
        out
    }

    #[test]
    fn mozlz4_reads_literals_and_overlapping_matches() {
        let text = b"{\"windows\":[]} and a long enough line to need more than fifteen".to_vec();
        assert_eq!(mozlz4(&mozlz4_of(&text)), Some(text));
        // "abcabcabcabc": three literals, then a match 3 back, 9 long.
        let block = [0x35, b'a', b'b', b'c', 3, 0];
        assert_eq!(lz4_block(&block, 12).as_deref(), Some(&b"abcabcabcabc"[..]));
        assert_eq!(lz4_block(&block, 11), None, "the size it says");
        assert_eq!(lz4_block(&[0x15, b'a', 9, 0], 6), None, "an offset too far");
        assert_eq!(mozlz4(b"mozLz40\0\x01"), None);
        assert_eq!(mozlz4(b"notlz4\0\0\0\0\0\0"), None);
    }

    #[test]
    fn firefoxs_session_its_tabs_in_order_and_never_a_private_window() {
        let json = r#"{"version":["sessionrestore",1],"windows":[
            {"tabs":[
              {"entries":[{"url":"https://a.example/1","title":"Old"},{"url":"http://localhost:4321/","title":"hocus-site · Accueil"}],"index":2,"pinned":true},
              {"entries":[{"url":"https://docs.rs/iced","title":"iced"}],"index":1}],
             "selected":1,"width":1180,"height":1584},
            {"isPrivate":true,"tabs":[{"entries":[{"url":"https://secret.example/","title":"Secret"}],"index":1}],"selected":1}
          ],
          "_closedWindows":[{"tabs":[{"entries":[{"url":"https://github.com/x","title":"PR"}],"index":1}],"selected":1}]}"#;
        let windows = firefox_session(json.as_bytes()).expect("read");
        assert_eq!(windows.len(), 2);
        let first = &windows[0];
        assert_eq!(first.tabs.len(), 2);
        assert_eq!(first.tabs[0].url, "http://localhost:4321/");
        assert_eq!(first.tabs[0].title, "hocus-site · Accueil");
        assert!(first.tabs[0].pinned && !first.tabs[1].pinned);
        assert_eq!(
            (first.selected, first.size, first.closed),
            (0, Some((1180, 1584)), false)
        );
        assert!(windows[1].closed);
        assert!(
            !windows
                .iter()
                .flat_map(|w| &w.tabs)
                .any(|t| t.title == "Secret")
        );
        let saved = first.saved(Kind::Firefox);
        assert_eq!(
            (saved.selected, saved.shown_title()),
            (1, Some("hocus-site · Accueil"))
        );
        assert_eq!(format!("{:?}", first.tabs[0]), "Tab", "never said");
    }

    /// An SNSS file, as Chromium writes one: its commands' payloads laid
    /// out as their structures and pickles are.
    pub fn snss_file() -> Vec<u8> {
        fn cmd(out: &mut Vec<u8>, id: u8, payload: &[u8]) {
            out.extend_from_slice(&((payload.len() + 1) as u16).to_le_bytes());
            out.push(id);
            out.extend_from_slice(payload);
        }
        fn ints(v: &[i32]) -> Vec<u8> {
            v.iter().flat_map(|i| i.to_le_bytes()).collect()
        }
        fn pad(p: &mut Vec<u8>) {
            while !p.len().is_multiple_of(4) {
                p.push(0);
            }
        }
        fn navigation(tab: i32, index: i32, url: &str, title: &str) -> Vec<u8> {
            let mut p = ints(&[tab, index, url.len() as i32]);
            p.extend_from_slice(url.as_bytes());
            pad(&mut p);
            let units: Vec<u16> = title.encode_utf16().collect();
            p.extend_from_slice(&(units.len() as i32).to_le_bytes());
            p.extend(units.iter().flat_map(|u| u.to_le_bytes()));
            pad(&mut p);
            // The rest of an entry: its page state, transition… not read.
            p.extend_from_slice(&ints(&[0, 0, 0]));
            let mut out = (p.len() as u32).to_le_bytes().to_vec();
            out.extend(p);
            out
        }
        let mut out = b"SNSS".to_vec();
        out.extend_from_slice(&3i32.to_le_bytes());
        // Window 1, normal, 1200 × 800, two tabs, the second shown.
        cmd(&mut out, command::SET_WINDOW_TYPE, &ints(&[1, 0]));
        cmd(
            &mut out,
            command::WINDOW_BOUNDS,
            &ints(&[1, 0, 0, 1200, 800, 1]),
        );
        for (tab, index) in [(10, 0), (11, 1), (12, 2)] {
            cmd(&mut out, command::SET_TAB_WINDOW, &ints(&[1, tab]));
            cmd(
                &mut out,
                command::SET_TAB_INDEX_IN_WINDOW,
                &ints(&[tab, index]),
            );
        }
        cmd(
            &mut out,
            command::UPDATE_TAB_NAVIGATION,
            &navigation(10, 0, "https://github.com/a/b/pull/1", "Pull request #1"),
        );
        cmd(
            &mut out,
            command::UPDATE_TAB_NAVIGATION,
            &navigation(11, 0, "https://example.org/", "Example"),
        );
        cmd(
            &mut out,
            command::UPDATE_TAB_NAVIGATION,
            &navigation(11, 1, "https://docs.rs/smithay", "smithay · docs.rs"),
        );
        cmd(
            &mut out,
            command::SELECTED_NAVIGATION_INDEX,
            &ints(&[11, 1]),
        );
        cmd(
            &mut out,
            command::UPDATE_TAB_NAVIGATION,
            &navigation(12, 0, "https://closed.example/", "Closed"),
        );
        cmd(&mut out, command::TAB_CLOSED, &ints(&[12, 0, 0, 0]));
        cmd(&mut out, command::PINNED_STATE, &[10, 0, 0, 0, 1, 0, 0, 0]);
        cmd(&mut out, command::SELECTED_TAB_IN_INDEX, &ints(&[1, 1]));
        // Window 2, a popup: not read.
        cmd(&mut out, command::SET_WINDOW_TYPE, &ints(&[2, 1]));
        cmd(&mut out, command::SET_TAB_WINDOW, &ints(&[2, 20]));
        cmd(
            &mut out,
            command::UPDATE_TAB_NAVIGATION,
            &navigation(20, 0, "https://popup.example/", "Popup"),
        );
        // Window 3, closed with its tab.
        cmd(&mut out, command::SET_WINDOW_TYPE, &ints(&[3, 0]));
        cmd(&mut out, command::SET_TAB_WINDOW, &ints(&[3, 30]));
        cmd(
            &mut out,
            command::UPDATE_TAB_NAVIGATION,
            &navigation(30, 0, "https://gone.example/", "Gone"),
        );
        cmd(&mut out, command::WINDOW_CLOSED, &ints(&[3, 0, 0, 0]));
        // A command this reader does not know, and a last one cut short.
        cmd(&mut out, 21, &ints(&[11, 0, 0]));
        out.extend_from_slice(&[40, 0, command::TAB_CLOSED, 1]);
        out
    }

    /// The committed file, written again with `HOCUS_SNSS_WRITE=1`.
    #[test]
    fn the_committed_snss_file_is_the_one_built_here() {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/data/Session_13400000000000000"
        );
        if std::env::var_os("HOCUS_SNSS_WRITE").is_some() {
            std::fs::write(path, snss_file()).expect("written");
        }
        let committed = std::fs::read(path).expect("committed");
        assert_eq!(
            &committed[..],
            &snss_file()[..],
            "regenerate it: see this test"
        );
    }

    #[test]
    fn snss_commands_make_windows_their_tabs_and_the_one_shown() {
        let windows = snss(&snss_file()).expect("read");
        assert_eq!(windows.len(), 2, "{windows:?}");
        let first = &windows[0];
        let urls: Vec<&str> = first.tabs.iter().map(|t| t.url.as_str()).collect();
        assert_eq!(
            urls,
            ["https://github.com/a/b/pull/1", "https://docs.rs/smithay"]
        );
        assert_eq!(first.tabs[1].title, "smithay · docs.rs");
        assert!(first.tabs[0].pinned);
        assert_eq!(
            (first.selected, first.size, first.closed),
            (1, Some((1200, 800)), false)
        );
        assert!(windows[1].closed);
        assert_eq!(windows[1].tabs[0].title, "Gone");
        assert_eq!(snss(b"SNSS\x02\0\0\0"), None, "encrypted");
        assert_eq!(snss(b"XXXX\x01\0\0\0"), None);
    }

    #[test]
    fn a_window_is_matched_by_its_title_then_its_size_never_a_private_one() {
        assert_eq!(
            shown("hocus-site · Accueil — Mozilla Firefox"),
            Shown::Page("hocus-site · Accueil".into())
        );
        assert_eq!(shown("a - b - Chromium"), Shown::Page("a - b".into()));
        assert_eq!(shown("Mozilla Firefox"), Shown::Page(String::new()));
        assert_eq!(
            shown("Secret — Mozilla Firefox Private Browsing"),
            Shown::Private
        );
        assert_eq!(shown("Secret - Chromium (Incognito)"), Shown::Private);
        assert_eq!(shown("Notes - plain"), Shown::Page("Notes - plain".into()));
        let window = |title: &str, size: (i32, i32), closed: bool| FileWindow {
            tabs: vec![Tab {
                url: "https://x/".into(),
                title: title.into(),
                pinned: false,
            }],
            selected: 0,
            size: Some(size),
            closed,
        };
        let file = [
            window("Docs", (800, 600), false),
            window("Site", (1200, 900), false),
            window("Docs", (1600, 1000), false),
            window("Site", (1200, 900), true),
        ];
        let seen = |title: &str, size| Seen {
            title: title.into(),
            size,
            order: 0,
        };
        assert_eq!(
            matched(
                &[
                    seen("Docs", (1590, 1000)),
                    seen("Docs", (100, 100)),
                    seen("Other", (1, 1)),
                    seen("Elsewhere", (1, 1))
                ],
                &file
            ),
            [Some(2), Some(0), None, None],
            "two left for one: none told apart"
        );
        assert_eq!(matched(&[seen("Site", (1200, 900))], &file), [Some(1)]);
        // #913: an earlier copy of the window, closed, with the same tab
        // shown, is never the window open.
        let file = [
            window("Site", (1200, 900), true),
            window("Site", (500, 400), false),
        ];
        assert_eq!(matched(&[seen("Site", (1200, 900))], &file), [Some(1)]);
    }

    /// #913: Chromium writes a page's title only as it rebuilds its file
    /// (at its start), so the tabs a window showed since have none there
    /// and no title finds them: those left are told apart by elimination,
    /// in the order they opened, when the browser's windows and the file's
    /// left are as many.
    #[test]
    fn windows_whose_titles_their_file_lacks_are_found_by_elimination() {
        let window = |title: &str, closed: bool| FileWindow {
            tabs: vec![Tab {
                url: "https://x/".into(),
                title: title.into(),
                pinned: false,
            }],
            selected: 0,
            size: None,
            closed,
        };
        let file = [
            window("", false),
            window("", true),
            window("", false),
            window("Docs", false),
        ];
        let seen = |title: &str, order| Seen {
            title: title.into(),
            size: (800, 600),
            order,
        };
        assert_eq!(
            matched(
                &[seen("Page B", 7), seen("Docs", 9), seen("Page A", 3)],
                &file
            ),
            [Some(2), Some(3), Some(0)]
        );
        assert_eq!(
            matched(
                &[
                    seen("Page B", 7),
                    seen("Docs", 9),
                    seen("Page A", 3),
                    seen("Page C", 12)
                ],
                &file
            ),
            [None, Some(3), None, None],
            "more windows than the file's: none guessed"
        );
        // As Chrome 154 writes it: its pages' titles not there.
        let real = std::fs::read(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/data/Session_chrome_untitled"
        ))
        .expect("committed");
        let windows = snss(&real).expect("read");
        let urls: Vec<Vec<&str>> = windows
            .iter()
            .map(|w| w.tabs.iter().map(|t| t.url.as_str()).collect())
            .collect();
        assert_eq!(
            urls,
            [
                vec![
                    "http://127.0.0.1:8737/Alpha.html",
                    "http://127.0.0.1:8737/Beta.html",
                    "http://127.0.0.1:8737/Gamma.html"
                ],
                vec!["http://127.0.0.1:8737/Delta.html"]
            ]
        );
        assert!(
            windows
                .iter()
                .flat_map(|w| &w.tabs)
                .all(|t| t.title.is_empty())
        );
    }

    /// #976: a project's window its browser has not written yet (it came
    /// back seconds before) keeps the tabs it came back with, the one it
    /// shows selected; never a set a window read from the file shows, nor
    /// one it shows no tab of, nor for a private window.
    #[test]
    fn a_window_not_written_yet_keeps_the_tabs_it_came_back_with() {
        let firefox = of_app("firefox").expect("a browser");
        let set = |titles: &[&str]| SavedBrowser {
            kind: Kind::Firefox,
            selected: 1,
            tabs: titles
                .iter()
                .map(|t| Tab {
                    url: format!("https://{t}/"),
                    title: (*t).to_owned(),
                    pinned: false,
                })
                .collect(),
        };
        let asked = |title: &str| Asked {
            browser: firefox,
            title: format!("{title} — Mozilla Firefox"),
            size: (800, 600),
            order: 0,
        };
        let unread = || Read {
            browser: Some(SavedBrowser::default()),
            from: Source::NotFound {
                open: 1,
                written: Some(14),
            },
        };
        let came_back = [set(&["Mail", "Inbox"]), set(&["Merge requests", "Board"])];
        let asked = [
            asked("Board"),
            asked("Elsewhere"),
            asked("Inbox"),
            Asked {
                title: "Secret — Mozilla Firefox Private Browsing".into(),
                ..asked("x")
            },
        ];
        let mut out = vec![
            unread(),
            unread(),
            Read {
                browser: Some(set(&["Inbox"])),
                from: Source::Title,
            },
            Read {
                browser: None,
                from: Source::Private,
            },
        ];
        keep_came_back(&asked, &mut out, &came_back);
        assert_eq!(
            out[0],
            Read {
                browser: Some(SavedBrowser {
                    selected: 2,
                    ..came_back[1].clone()
                }),
                from: Source::CameBack,
            }
        );
        assert_eq!(out[1], unread(), "it shows none of their tabs");
        assert_eq!(out[2].from, Source::Title);
        assert_eq!(out[3].browser, None);
        // The set the window read from the file shows is never another's.
        let mut out = vec![unread(), out[2].clone()];
        keep_came_back(&[asked[2].clone(), asked[2].clone()], &mut out, &came_back);
        assert_eq!(out[0], unread());
    }

    /// #915: a window a browser reopened by itself is a closed project's
    /// copy when it shows the tab the project's window showed, and none
    /// of the last session's windows showed it or a tab not known.
    #[test]
    fn a_closed_projects_copy_is_told_by_its_tab_never_when_unsure() {
        let kept = |title: &str| SavedBrowser {
            kind: Kind::Firefox,
            selected: 2,
            tabs: ["A", title, "C"]
                .iter()
                .map(|t| Tab {
                    url: "https://x/".into(),
                    title: (*t).into(),
                    pinned: false,
                })
                .collect(),
        };
        let (board, docs) = (kept("chapito · board"), kept("Docs"));
        let projects = [("chapito", &board), ("blog", &docs)];
        let title = "chapito · board — Mozilla Firefox";
        assert_eq!(ghost_of(title, &[Some("Inbox")], projects), Some("chapito"));
        assert_eq!(
            ghost_of("Docs — Mozilla Firefox", &[], projects),
            Some("blog")
        );
        // Not a closed project's tab.
        assert_eq!(ghost_of("Inbox — Mozilla Firefox", &[], projects), None);
        // The session's own window showed it, or a tab not known.
        assert_eq!(ghost_of(title, &[Some("chapito · board")], projects), None);
        assert_eq!(ghost_of(title, &[Some("Inbox"), None], projects), None);
        // No page's title yet, a private window.
        assert_eq!(ghost_of("Mozilla Firefox", &[], projects), None);
        assert_eq!(ghost_of("firefox", &[], projects), None);
        assert_eq!(
            ghost_of(
                "chapito · board — Mozilla Firefox Private Browsing",
                &[],
                projects
            ),
            None
        );
        // A kept window whose tabs were not read is never told.
        let unread = SavedBrowser::default();
        assert_eq!(ghost_of(title, &[], [("chapito", &unread)]), None);
    }

    #[test]
    fn addresses_open_in_one_new_window_never_as_options() {
        let saved = SavedBrowser {
            kind: Kind::Firefox,
            selected: 1,
            tabs: [
                "https://a/",
                "-new-instance",
                "about:config",
                "javascript alert",
            ]
            .iter()
            .map(|u| Tab {
                url: (*u).into(),
                ..Tab::default()
            })
            .collect(),
        };
        let addresses = saved.addresses();
        assert_eq!(addresses, ["https://a/", "about:config"]);
        assert_eq!(new_window_args(Kind::Firefox, &addresses), addresses);
        assert_eq!(
            new_window_args(Kind::Firefox, &addresses[..1]),
            ["--new-window", "https://a/"]
        );
        assert_eq!(
            new_window_args(Kind::Chromium, &addresses),
            ["--new-window", "https://a/", "about:config"]
        );
        assert_eq!(host_of("https://user@github.com:443/a?b"), "github.com:443");
        assert_eq!(host_of("http://localhost:4321/"), "localhost:4321");
        assert_eq!(host_of("about:newtab"), "about");
        assert_eq!(host_of("file:///home/a"), "file");
        assert!(of_app("org.mozilla.firefox").is_some_and(|b| b.kind == Kind::Firefox));
        assert_eq!(
            of_app("brave-browser").map(|b| b.folder),
            Some("BraveSoftware/Brave-Browser")
        );
        assert!(of_app("foot").is_none());
    }

    #[test]
    fn the_running_profile_is_the_locked_one_else_the_last_written() -> std::io::Result<()> {
        let home = tempfile::tempdir()?;
        let root = home.path().join(".mozilla/firefox");
        for p in ["a.default", "b.work"] {
            std::fs::create_dir_all(root.join(p).join("sessionstore-backups"))?;
        }
        std::fs::write(
            root.join("profiles.ini"),
            "[Profile0]\nName=a\nIsRelative=1\nPath=a.default\n\n[Profile1]\nName=b\nIsRelative=1\nPath=b.work\n",
        )?;
        let places = Places {
            home: home.path().to_path_buf(),
            config: home.path().join(".config"),
        };
        std::fs::write(
            root.join("a.default/sessionstore-backups/recovery.jsonlz4"),
            b"x",
        )?;
        assert_eq!(firefox_profile(&places), Some(root.join("a.default")));
        std::os::unix::fs::symlink(
            format!("127.0.1.1:+{}", std::process::id()),
            root.join("b.work/lock"),
        )?;
        assert_eq!(firefox_profile(&places), Some(root.join("b.work")));
        std::fs::write(
            root.join("b.work/prefs.js"),
            "user_pref(\"browser.startup.page\", 3);\n",
        )?;
        let firefox = of_app("firefox").expect("firefox");
        assert!(restores_itself(firefox, &places));
        let chromium = of_app("chromium").expect("chromium");
        assert!(!restores_itself(chromium, &places));
        Ok(())
    }

    /// A Firefox ended by a signal (a log out's) resumes its session
    /// itself whatever its start page, unless told not to after a crash.
    #[test]
    fn a_firefox_that_ended_abruptly_reopens_its_windows_itself() -> std::io::Result<()> {
        let home = tempfile::tempdir()?;
        let profile = home.path().join(".mozilla/firefox/a.default");
        std::fs::create_dir_all(profile.join("sessionstore-backups"))?;
        std::fs::write(
            home.path().join(".mozilla/firefox/profiles.ini"),
            "[Profile0]\nName=a\nIsRelative=1\nPath=a.default\n",
        )?;
        let places = Places {
            home: home.path().to_path_buf(),
            config: home.path().join(".config"),
        };
        let firefox = of_app("firefox").expect("firefox");
        std::fs::write(profile.join("sessionstore-backups/recovery.jsonlz4"), b"x")?;
        // No checkpoints: a recovery file and no clean one.
        assert!(restores_itself(firefox, &places));
        std::fs::write(profile.join("sessionstore.jsonlz4"), b"x")?;
        assert!(!restores_itself(firefox, &places), "it quit cleanly");
        let checkpoints = profile.join("sessionCheckpoints.json");
        std::fs::write(
            &checkpoints,
            r#"{"profile-after-change":true,"final-ui-startup":true}"#,
        )?;
        assert!(restores_itself(firefox, &places), "no final write");
        std::fs::write(
            profile.join("prefs.js"),
            "user_pref(\"browser.sessionstore.resume_from_crash\", false);\n",
        )?;
        assert!(!restores_itself(firefox, &places), "told not to");
        std::fs::write(profile.join("prefs.js"), "")?;
        std::fs::write(
            &checkpoints,
            r#"{"quit-application":true,"sessionstore-final-state-write-complete":true}"#,
        )?;
        assert!(!restores_itself(firefox, &places), "its final write done");
        Ok(())
    }
}
