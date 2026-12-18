//! The to-do list in the bar (Day.4, issue #428, variant C): the real
//! shell, headless and on the CPU, its tasks from a fixture's board
//! (docs/design/day.md) in a folder of the test's own, its language
//! French, no session bus.
//!
//! One test per point of the approved spec that can be measured: the
//! group's three tasks in the column's order and "+ N autres", which opens
//! the tasks' popover; a tick reaching the source at once, the line going
//! 1.5 s after, a second click within them unticking; a refused change
//! unticking and saying "Pas enregistré" for 3 s; adding through the
//! field, `Enter` and `Esc`, a click elsewhere; a long title wrapping
//! onto 3 rows, its line taller, cut past them; the field growing as a
//! long task is typed (#792); the mini form's item, its
//! count, its popover after a 150 ms hover; the keyboard (`Tab`, `Space`,
//! `Enter`); no board, no group, an empty board "Rien à faire."; at rest,
//! nothing drawn.
//!
//! The shell runs on its own clock: what it waits (1.5 s, 3 s, 150 ms) it
//! says in its log as it measured it, and the tests read that, waiting on
//! what the shell says, never on a guessed time. With `HOCUS_SHOTS` naming
//! a folder, each test saves what the bar shows there.

use crate::common;

use std::{
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use common::{
    BTN_LEFT, Clip, Command, Event, KEY_DOWN, KEY_ESC, KEY_LEFTALT, KEY_LEFTCTRL, KEY_LEFTSHIFT,
    KEY_TAB, KEY_UP, WAIT, chord, wait,
};
use hocus_compositor::{Config, Headless, HeadlessConfig, RendererChoice};

const KEY_ENTER: u32 = 28;
const KEY_SPACE: u32 = 57;
const KEY_V: u32 = 47;
const KEY_HOME: u32 = 102;
const KEY_END: u32 = 107;

/// Seven tasks: three in the group, "+ 4 autres".
const SEVEN: &str = r#"
[tasks]
board = "Sprint"

[[tasks.cards]]
id = "t1"
title = "Relire la spec"

[[tasks.cards]]
id = "t2"
title = "Écrire le ticket"

[[tasks.cards]]
id = "t3"
title = "Mettre à jour le changelog et la documentation du paiement"

[[tasks.cards]]
id = "t4"
title = "Préparer la démo"

[[tasks.cards]]
id = "t5"
title = "Réserver la salle"

[[tasks.cards]]
id = "t6"
title = "Envoyer le compte rendu"

[[tasks.cards]]
id = "t7"
title = "Appeler le client"
"#;

/// A title that wraps past 3 rows, one on 2, one short.
const LONG: &str = r#"
[tasks]
board = "Sprint"

[[tasks.cards]]
id = "t1"
title = "Relire la spec"

[[tasks.cards]]
id = "t2"
title = "Préparer la démo du paiement pour le client : les captures des réglages, le changelog, la documentation et le compte rendu de lundi"

[[tasks.cards]]
id = "t3"
title = "Mettre à jour le changelog du paiement"

[[tasks.cards]]
id = "t4"
title = "Appeler le client"
"#;

const WITH_TASKS: &str = "[[day.tasks]]\nkind = \"fixture\"\nfile = \"day.toml\"\n";

struct Bed {
    hp: Headless,
    _dir: tempfile::TempDir,
    log: PathBuf,
    fixture: PathBuf,
    name: &'static str,
}

impl Bed {
    /// The compositor on a `screen` screen with the real shell, its
    /// configuration `config` and, beside it, `day.toml` holding
    /// `fixture`.
    fn start(
        name: &'static str,
        screen: &str,
        config: &str,
        fixture: &str,
    ) -> anyhow::Result<Option<Self>> {
        Self::start_with(name, screen, config, fixture, None)
    }

    /// As [`Self::start`], the local list's file holding `local` if given.
    fn start_with(
        name: &'static str,
        screen: &str,
        config: &str,
        fixture: &str,
        local: Option<&str>,
    ) -> anyhow::Result<Option<Self>> {
        let shell = common::shell_program();
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        for sub in ["home", "config", "cache", "state/hocuspanda", "data"] {
            std::fs::create_dir_all(root.join(sub))?;
        }
        if let Some(local) = local {
            std::fs::write(root.join("state/hocuspanda/tasks.json"), local)?;
        }
        // Day.1's first-run card, which takes the list's place without a
        // source, set aside ("Plus tard"): these tests measure the list.
        std::fs::write(root.join("state/hocuspanda/day-sources"), "later\n")?;
        let settings = root.join("config").join("config.toml");
        std::fs::write(&settings, config)?;
        let fixture_file = root.join("config").join("day.toml");
        std::fs::write(&fixture_file, fixture)?;
        let log = root.join("shell.log");
        let script = root.join("shell");
        let at = |sub: &str| root.join(sub).display().to_string();
        std::fs::write(
            &script,
            format!(
                "#!/bin/sh\nunset DBUS_SESSION_BUS_ADDRESS\n\
                 export DBUS_SYSTEM_BUS_ADDRESS='unix:path=/nonexistent' \
                 PIPEWIRE_REMOTE=/nonexistent HOCUS_BACKLIGHT_DIR=/nonexistent \
                 LC_ALL=fr_FR.UTF-8 LANG=fr_FR.UTF-8 HOME='{}' XDG_CONFIG_HOME='{}' \
                 XDG_CACHE_HOME='{}' XDG_STATE_HOME='{}' XDG_DATA_HOME='{}' \
                 XDG_DATA_DIRS='{}' TZ=UTC HOCUS_CLOCK_AT='2026-11-04T14:00:00' \
                 RUST_LOG=warn,hocuspanda_shell=debug,hocuspanda_shell::keys=trace\n\
                 exec '{}' \"$@\" 2>>'{}'\n",
                at("home"),
                at("config"),
                at("cache"),
                at("state"),
                at("data"),
                at("data"),
                shell.display(),
                log.display()
            ),
        )?;
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755))?;
        let mut settings_config = Config {
            file: Some(settings),
            ..Config::default()
        };
        settings_config.keyboard.layouts = vec!["us".to_owned()];
        let hp = Headless::start_with_shell(
            HeadlessConfig {
                outputs: vec![screen.parse()?],
                renderer: RendererChoice::Pixman,
                ..HeadlessConfig::default()
            },
            settings_config,
            Some(script),
        )?;
        let mut bed = Self {
            hp,
            _dir: dir,
            log,
            fixture: fixture_file,
            name,
        };
        let up = bed.hp.dispatch_until(WAIT, |hp| hp.bar_commits() > 0)?;
        anyhow::ensure!(up, "no bar");
        bed.hp.pointer_move(400.0, 300.0);
        Ok(Some(bed))
    }

    fn plain(&self) -> String {
        plain(&self.log)
    }

    fn mark(&self) -> usize {
        self.plain().len()
    }

    /// Waits for the shell to log a line holding all of `holds` after
    /// `from`: the last such line.
    fn logged_after(&mut self, from: usize, holds: &[&str]) -> anyhow::Result<String> {
        let log = self.log.clone();
        let find = |text: &str| {
            text.lines()
                .rev()
                .find(|l| holds.iter().all(|h| l.contains(h)))
                .map(str::to_owned)
        };
        let done = self
            .hp
            .dispatch_until(WAIT, |_| plain(&log).get(from..).and_then(find).is_some())?;
        let after = plain(&log).get(from..).unwrap_or_default().to_owned();
        anyhow::ensure!(
            done,
            "the shell never logged {holds:?}; it logged:\n{after}"
        );
        Ok(find(&after).unwrap_or_default())
    }

    /// The lines logged after `from` that hold `what`.
    fn lines_since(&self, from: usize, what: &str) -> Vec<String> {
        self.plain()
            .get(from..)
            .unwrap_or_default()
            .lines()
            .filter(|l| l.contains(what))
            .map(str::to_owned)
            .collect()
    }

    /// Waits until the group shows all of `holds` (after `from`).
    fn group_after(&mut self, from: usize, holds: &[&str]) -> anyhow::Result<String> {
        let mut all = vec!["the tasks' group shows it"];
        all.extend_from_slice(holds);
        self.logged_after(from, &all)
    }

    /// Where the group's `item` is on the screen (its middle), as last
    /// logged, once the surface the compositor has reaches there.
    fn item(&mut self, item: &str) -> anyhow::Result<(f64, f64)> {
        let log = self.log.clone();
        let found = |text: &str| logged_item(text, item);
        let done = self
            .hp
            .dispatch_until(WAIT, |_| found(&plain(&log)).is_some())?;
        anyhow::ensure!(done, "no {item} in the group: {}", plain(&log));
        let (x, y) = found(&plain(&log)).unwrap_or_default();
        let right = f64::from(self.hp.outputs()[0].1.width) - 8.0;
        let at = (right + x, 8.0 + y);
        let inside = |r: &hocus_compositor::model::Rect| {
            at.0 >= f64::from(r.x)
                && at.1 >= f64::from(r.y)
                && at.0 < f64::from(r.x + r.width)
                && at.1 < f64::from(r.y + r.height)
        };
        let reached = self.hp.dispatch_until(WAIT, |hp| {
            hp.drawn_layers(hocus_link::TASKS_NAMESPACE)
                .first()
                .is_some_and(|(_, r)| inside(r))
        })?;
        anyhow::ensure!(
            reached,
            "{item} at {at:?} is off {:?}",
            self.hp.drawn_layers(hocus_link::TASKS_NAMESPACE)
        );
        Ok(at)
    }

    /// A click on the group's `item`.
    fn click_item(&mut self, item: &str) -> anyhow::Result<()> {
        let at = self.item(item)?;
        common::click_on(&mut self.hp, at, hocus_link::TASKS_NAMESPACE)
    }

    /// A click at `at`, once what is there is drawn.
    fn click(&mut self, at: (f64, f64)) -> anyhow::Result<()> {
        common::point(&mut self.hp, at)?;
        wait(&mut self.hp, Duration::from_millis(60))?;
        self.hp.button(BTN_LEFT, true);
        self.hp.button(BTN_LEFT, false);
        Ok(())
    }

    fn press(&mut self, key: u32) {
        self.hp.key(key, true);
        self.hp.key(key, false);
    }

    /// `Alt` held, `key` pressed.
    fn alt(&mut self, key: u32) {
        self.hp.key(KEY_LEFTALT, true);
        self.press(key);
        self.hp.key(KEY_LEFTALT, false);
    }

    /// The ring onto the group's box `slot` (0 to 2), from "+ N autres"'s
    /// popover closed by `Esc` (the ring comes to the bar from a popover).
    fn ring_on_box(&mut self, slot: u8) -> anyhow::Result<()> {
        self.click_item("TasksMore")?;
        self.popover()?;
        let from = self.mark();
        self.press(KEY_ESC);
        self.closed()?;
        self.logged_after(from, &["the keyboard on an item", "item=TasksMore"])?;
        for to in (slot..3).rev() {
            let from = self.mark();
            self.shift_tab();
            self.logged_after(
                from,
                &["the keyboard on an item", &format!("item=Task({to})")],
            )?;
        }
        Ok(())
    }

    /// The changes of `kind` (`"Move {"`, `"Edit {"`…) the shell told the
    /// day's tasks since `from`, once it told `count` of them or `WAIT`
    /// passed (#1034). Never read at once: the line a test waits for first
    /// (a task renamed, the day holds…) may reach the log before the
    /// change's, logged after it or on the day's thread.
    fn changes(&mut self, from: usize, kind: &str, count: usize) -> anyhow::Result<Vec<String>> {
        let log = self.log.clone();
        let told = |text: &str| {
            text.lines()
                .filter(|l| l.contains("a change of the day's tasks") && l.contains(kind))
                .count()
        };
        self.hp
            .dispatch_until(WAIT, |_| plain(&log).get(from..).map_or(0, told) >= count)?;
        Ok(self
            .lines_since(from, "a change of the day's tasks")
            .into_iter()
            .filter(|l| l.contains(kind))
            .collect())
    }

    fn shift_tab(&mut self) {
        self.hp.key(KEY_LEFTSHIFT, true);
        self.press(KEY_TAB);
        self.hp.key(KEY_LEFTSHIFT, false);
    }

    /// Types `text`, lower-case letters and spaces, on the US layout.
    fn type_text(&mut self, text: &str) {
        for ch in text.chars() {
            if let Some(code) = key_code(ch) {
                self.press(code);
            }
        }
    }

    /// Waits for the field to open (after `from`) and hold the keyboard:
    /// keys typed before the compositor gives it go elsewhere.
    fn field_opens(&mut self, from: usize) -> anyhow::Result<()> {
        self.logged_after(from, &["the field to add a task opens"])?;
        self.keyboard_in_field()
    }

    fn keyboard_in_field(&mut self) -> anyhow::Result<()> {
        let held = self.hp.dispatch_until(WAIT, |hp| {
            hp.keyboard_layer().as_deref() == Some(hocus_link::TASKS_NAMESPACE)
        })?;
        anyhow::ensure!(
            held,
            "the field has no keyboard: {:?}",
            self.hp.keyboard_layer()
        );
        Ok(())
    }

    /// Waits for the group's surface to be `height` px tall, drawn.
    fn group_height(&mut self, height: i32) -> anyhow::Result<hocus_compositor::model::Rect> {
        let done = self.hp.dispatch_until(WAIT, |hp| {
            hp.drawn_layers(hocus_link::TASKS_NAMESPACE)
                .first()
                .is_some_and(|(_, r)| r.height == height)
        })?;
        anyhow::ensure!(
            done,
            "not {height} px: {:?}",
            self.hp.drawn_layers(hocus_link::TASKS_NAMESPACE)
        );
        Ok(self.hp.drawn_layers(hocus_link::TASKS_NAMESPACE)[0].1)
    }

    /// The popover open, once it is there and drawn.
    fn popover(&mut self) -> anyhow::Result<hocus_compositor::model::Rect> {
        let open = self
            .hp
            .dispatch_until(WAIT, |hp| common::drawn_popovers(hp).len() == 1)?;
        anyhow::ensure!(open, "no popover: {:?}", self.hp.popover_surfaces());
        common::at_rest(&mut self.hp)?;
        Ok(self.hp.popover_surfaces()[0].1)
    }

    /// Waits for the group's surface to draw no more: what it shows
    /// now is on the screen.
    fn settled(&mut self) -> anyhow::Result<()> {
        let mut last = self.hp.tasks_commits();
        let mut still = 0;
        let quiet = self.hp.dispatch_until(WAIT, |hp| {
            let now = hp.tasks_commits();
            if now == last {
                still += 1;
            } else {
                (last, still) = (now, 0);
            }
            still >= 10 && hp.at_rest()
        })?;
        anyhow::ensure!(quiet, "the group kept drawing");
        wait(&mut self.hp, Duration::from_millis(150))
    }

    fn closed(&mut self) -> anyhow::Result<()> {
        let closed = self
            .hp
            .dispatch_until(WAIT, |hp| hp.popover_surfaces().is_empty())?;
        anyhow::ensure!(closed, "the popover stayed");
        Ok(())
    }

    /// With `HOCUS_SHOTS` naming a folder: the bar's top right as it is
    /// now, the popover's room beside it, saved there as `NAME-what.png`.
    fn shot(&mut self, what: &str) -> anyhow::Result<()> {
        self.shot_in(what, (560, 560))
    }

    /// The same, `size` of the screen's top right.
    fn shot_in(&mut self, what: &str, size: (i32, i32)) -> anyhow::Result<()> {
        let Some(folder) = std::env::var_os("HOCUS_SHOTS") else {
            return Ok(());
        };
        common::at_rest(&mut self.hp)?;
        let (width, height, bytes) = self.hp.screenshot(0)?;
        let (w, h) = (size.0.min(width), size.1.min(height));
        let x0 = width - w;
        let mut image = image::RgbaImage::new(w as u32, h as u32);
        for y in 0..h {
            for x in 0..w {
                let at = usize::try_from(y * width + x0 + x)? * 4;
                let p = &bytes[at..at + 4];
                image.put_pixel(x as u32, y as u32, image::Rgba([p[2], p[1], p[0], 255]));
            }
        }
        let path = Path::new(&folder).join(format!("{}-{what}.png", self.name));
        image.save(&path)?;
        Ok(())
    }
}

/// Where the group's `item` is, from its surface's top right, as the
/// shell's log `text` last said.
pub(crate) fn logged_item(text: &str, item: &str) -> Option<(f64, f64)> {
    let wanted = format!(" {item}@");
    text.lines()
        .rev()
        .find(|l| l.contains("the tasks' items"))
        .and_then(|l| {
            let l = l.replace("items=", "items= ");
            let at = l.split(&wanted).nth(1)?;
            let at = at.split_whitespace().next()?;
            let (x, y) = at.split_once(',')?;
            Some((x.parse::<f64>().ok()?, y.parse::<f64>().ok()?))
        })
}

/// The shell's log, without its colours' escape sequences.
pub(crate) fn plain(log: &Path) -> String {
    let text = String::from_utf8_lossy(&std::fs::read(log).unwrap_or_default()).into_owned();
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        if c == '\u{1b}' {
            for c in chars.by_ref() {
                if c == 'm' {
                    break;
                }
            }
        } else {
            out.push(c);
        }
    }
    out
}

/// A lower-case letter's or a space's key on the US layout.
fn key_code(ch: char) -> Option<u32> {
    const LETTERS: [u32; 26] = [
        30, 48, 46, 32, 18, 33, 34, 35, 23, 36, 37, 38, 50, 49, 24, 25, 16, 19, 31, 20, 22, 47, 17,
        45, 21, 44,
    ];
    match ch {
        ' ' => Some(KEY_SPACE),
        'a'..='z' => Some(LETTERS[(ch as u8 - b'a') as usize]),
        _ => None,
    }
}

/// The number a line says after `name=`.
fn number(line: &str, name: &str) -> Option<u64> {
    let at = line.find(&format!("{name}="))? + name.len() + 1;
    line[at..]
        .split(|c: char| !c.is_ascii_digit())
        .next()?
        .parse()
        .ok()
}

/// The rows each title takes in a "shows it" line, and whether it was
/// cut past them.
fn titles(line: &str) -> Vec<(i32, bool)> {
    let Some(start) = line.find("titles=[") else {
        return Vec::new();
    };
    let rest = &line[start + 8..];
    let end = rest.find(']').unwrap_or(rest.len());
    rest[..end]
        .split(',')
        .filter(|t| !t.is_empty())
        .map(|t| {
            let cut = t.ends_with('…');
            (t.trim_end_matches('…').parse().unwrap_or(0), cut)
        })
        .collect()
}

/// The group's lines' heights for what a "shows it" line says: 22 px,
/// 18 more a title's row past the first.
fn lines_height(line: &str) -> i32 {
    titles(line)
        .iter()
        .map(|(rows, _)| 22 + 18 * (rows - 1))
        .sum()
}

/// The rows a "shows it" line gives.
fn rows(line: &str) -> Vec<String> {
    let Some(start) = line.find("rows=[") else {
        return Vec::new();
    };
    let rest = &line[start + 6..];
    let end = rest.find("] more=").unwrap_or(rest.len());
    if rest[..end].is_empty() {
        return Vec::new();
    }
    rest[..end].split("; ").map(str::to_owned).collect()
}

#[test]
fn the_group_shows_three_tasks_in_the_columns_order_and_the_rest_in_its_popover()
-> anyhow::Result<()> {
    let Some(mut bed) = Bed::start("group", "1920x1080", WITH_TASKS, SEVEN)? else {
        return Ok(());
    };
    // The column's order, three of them, the rest under "+ 4 autres".
    let line = bed.group_after(0, &["form=full", "more=+ 4 autres"])?;
    assert_eq!(
        rows(&line),
        [
            "Cocher « Relire la spec »",
            "Cocher « Écrire le ticket »",
            "Cocher « Mettre à jour le changelog et la documentation du paiement »",
        ],
        "{line}"
    );
    assert!(line.contains("add=«Ajouter une tâche»"), "{line}");
    // 18 px of header, the lines (22 px, the third's title wrapped, taller)
    // and the 20 px "+ N" line, with 5 px around; 14 px under where the
    // agents' group would be (hidden: nothing followed), the bar inside
    // its rim.
    let rect = bed.group_height(18 + lines_height(&line) + 20 + 10)?;
    assert_eq!(rect.width, 194);
    assert_eq!(rect.x, 1920 - 8 - 1 - 194);
    assert_eq!(rect.y, 8 + 100 - 5);
    bed.shot("full")?;
    // "+ 4 autres" opens the popover beside it, every task, six at once.
    let from = bed.mark();
    let more = bed.item("TasksMore")?;
    bed.click_item("TasksMore")?;
    let pop = bed.popover()?;
    let line = bed.logged_after(from, &["the tasks' popover shows it", "count=7"])?;
    assert_eq!(rows(&line).len(), 6, "{line}");
    assert!(line.contains("more=+ 1 autre "), "{line}");
    // 280 wide, 8 px left of the bar, its top on the line that opened it.
    assert_eq!(pop.width, 280);
    assert_eq!(pop.x + pop.width, 1920 - 8 - 196 - 8);
    assert!(
        (f64::from(pop.y) - (more.1 - 10.0)).abs() <= 1.0,
        "{pop:?} {more:?}"
    );
    bed.shot("popover")?;
    // A click elsewhere closes it.
    bed.click((400.0, 300.0))?;
    bed.closed()?;
    Ok(())
}

#[test]
fn a_tick_reaches_the_source_at_once_and_its_line_goes_after_1_5_s() -> anyhow::Result<()> {
    let Some(mut bed) = Bed::start("tick", "1920x1080", WITH_TASKS, SEVEN)? else {
        return Ok(());
    };
    bed.group_after(0, &["more=+ 4 autres"])?;
    let from = bed.mark();
    bed.click_item("Task(0)")?;
    bed.logged_after(from, &["a task ticked", "task=\"t1\""])?;
    let ticked = Instant::now();
    // Off the box, for the screenshot.
    bed.hp.pointer_move(400.0, 300.0);
    // The source told at once: the fixture's board no longer lists it.
    bed.logged_after(from, &["the day holds", "tasks=6=["])?;
    // Ticked, struck through, still there.
    let line = bed.group_after(from, &["Décocher « Relire la spec »"])?;
    assert_eq!(rows(&line).len(), 3, "{line}");
    bed.shot("ticked")?;
    if ticked.elapsed() < Duration::from_secs(1) {
        assert!(
            bed.lines_since(from, "a ticked task's line goes")
                .is_empty(),
            "gone within a second"
        );
    }
    // Its line goes 1.5 s after the tick, as the shell measured it; the
    // next comes in at the bottom.
    let gone = bed.logged_after(from, &["a ticked task's line goes", "task=\"t1\""])?;
    let after = number(&gone, "after_ms").unwrap_or_default();
    assert!((1500..2500).contains(&after), "{gone}");
    let line = bed.group_after(from, &["more=+ 3 autres"])?;
    assert_eq!(
        rows(&line),
        [
            "Cocher « Écrire le ticket »",
            "Cocher « Mettre à jour le changelog et la documentation du paiement »",
            "Cocher « Préparer la démo »",
        ],
        "{line}"
    );
    Ok(())
}

#[test]
fn a_second_click_within_1_5_s_unticks_and_tells_the_source_again() -> anyhow::Result<()> {
    let Some(mut bed) = Bed::start("untick", "1920x1080", WITH_TASKS, SEVEN)? else {
        return Ok(());
    };
    bed.group_after(0, &["more=+ 4 autres"])?;
    let from = bed.mark();
    bed.click_item("Task(0)")?;
    bed.logged_after(from, &["a task ticked", "task=\"t1\""])?;
    bed.logged_after(from, &["the day holds", "tasks=6=["])?;
    bed.click_item("Task(0)")?;
    let untick = bed.logged_after(from, &["a task unticked", "task=\"t1\""])?;
    assert!(
        number(&untick, "after_ms").is_some_and(|ms| ms < 1500),
        "{untick}"
    );
    // Back where it was in the column, and in the group, unticked.
    bed.logged_after(
        from,
        &["the day holds", "tasks=7=[t1 «Relire la spec»", "pending=0"],
    )?;
    let line = bed.group_after(from, &["Cocher « Relire la spec »", "more=+ 4 autres"])?;
    assert_eq!(rows(&line)[0], "Cocher « Relire la spec »", "{line}");
    // Its line stays: past 1.5 s, nothing went.
    wait(&mut bed.hp, Duration::from_secs(2))?;
    assert!(
        bed.lines_since(from, "a ticked task's line goes")
            .is_empty(),
        "{}",
        bed.plain()
    );
    Ok(())
}

#[test]
fn a_refused_change_unticks_and_says_not_saved_for_3_s() -> anyhow::Result<()> {
    let refusing = SEVEN.replace("board = \"Sprint\"", "board = \"Sprint\"\nrefuse = true");
    let Some(mut bed) = Bed::start("refused", "1920x1080", WITH_TASKS, &refusing)? else {
        return Ok(());
    };
    bed.group_after(0, &["more=+ 4 autres"])?;
    let from = bed.mark();
    bed.click_item("Task(0)")?;
    bed.logged_after(from, &["a change of a task was not saved", "task=\"t1\""])?;
    bed.hp.pointer_move(400.0, 300.0);
    // The box unticked, "Pas enregistré" in the title's place.
    let line = bed.group_after(from, &["Cocher « Relire la spec »: Pas enregistré"])?;
    assert_eq!(rows(&line).len(), 3, "{line}");
    bed.shot("not-saved")?;
    // For 3 s, then the title again; the task stays, its change kept to
    // be tried again.
    let ended = bed.logged_after(from, &["\"not saved\" ends", "task=\"t1\""])?;
    let shown = number(&ended, "shown_ms").unwrap_or_default();
    assert!((3000..4000).contains(&shown), "{ended}");
    let line = bed.group_after(from, &["rows=[Cocher « Relire la spec »;"])?;
    assert!(!line.contains("Pas enregistré"), "{line}");
    assert!(
        bed.lines_since(from, "a ticked task's line goes")
            .is_empty(),
        "the refused task's line went"
    );
    let day = bed
        .plain()
        .lines()
        .rev()
        .find(|l| l.contains("the day holds"))
        .unwrap_or_default()
        .to_owned();
    assert!(day.contains("tasks=7=[t1 «Relire la spec»"), "{day}");
    assert!(day.contains("pending=1"), "{day}");
    Ok(())
}

#[test]
fn enter_adds_the_task_at_the_top_and_esc_or_a_click_elsewhere_closes_the_empty_field()
-> anyhow::Result<()> {
    let Some(mut bed) = Bed::start("add", "1920x1080", WITH_TASKS, SEVEN)? else {
        return Ok(());
    };
    bed.group_after(0, &["more=+ 4 autres"])?;
    // `+` opens the field as the first line, holding the keyboard.
    let from = bed.mark();
    bed.click_item("TaskAdd")?;
    bed.field_opens(from)?;
    let line = bed.group_after(from, &["field_rows=1"])?;
    bed.group_height(18 + 30 + lines_height(&line) + 20 + 10)?;
    bed.shot("field-empty")?;
    // Counted before the keys: the commit that shows them may come before
    // the shell's line is read, and waiting for one more after it took the
    // whole wait.
    let commits = bed.hp.tasks_commits();
    bed.type_text("acheter du pain");
    bed.logged_after(from, &["the tasks show", "«acheter du pain» focused=true"])?;
    let drawn = bed
        .hp
        .dispatch_until(WAIT, |hp| hp.tasks_commits() > commits)?;
    anyhow::ensure!(drawn, "the field was not drawn again");
    bed.shot("field")?;
    // `Enter`: at the top of the column, no due date; the third goes into
    // "+ N".
    let from = bed.mark();
    bed.press(KEY_ENTER);
    bed.logged_after(from, &["a task added", "acheter du pain"])?;
    bed.logged_after(from, &["the field to add a task closes", "Enter"])?;
    bed.logged_after(
        from,
        &["the day holds", "tasks=8=[", "«acheter du pain»; t1"],
    )?;
    let line = bed.group_after(from, &["more=+ 5 autres"])?;
    assert_eq!(
        rows(&line),
        [
            "Cocher « acheter du pain »",
            "Cocher « Relire la spec »",
            "Cocher « Écrire le ticket »",
        ],
        "{line}"
    );
    let gone = bed
        .hp
        .dispatch_until(WAIT, |hp| hp.keyboard_layer().is_none())?;
    assert!(gone, "the keyboard stayed: {:?}", bed.hp.keyboard_layer());
    // `Esc` closes it, adding nothing.
    let from = bed.mark();
    bed.click_item("TaskAdd")?;
    bed.field_opens(from)?;
    bed.type_text("rien");
    bed.logged_after(from, &["the tasks show", "«rien»"])?;
    bed.press(KEY_ESC);
    bed.logged_after(from, &["the field to add a task closes", "Escape"])?;
    // Empty, a click elsewhere closes it.
    let from = bed.mark();
    bed.click_item("TaskAdd")?;
    bed.field_opens(from)?;
    bed.click((400.0, 300.0))?;
    bed.logged_after(
        from,
        &["the field to add a task closes", "a press elsewhere"],
    )?;
    // With text, a click elsewhere keeps it, the keyboard let go; a click
    // in it takes the keyboard again, and `Enter` adds.
    let from = bed.mark();
    bed.click_item("TaskAdd")?;
    bed.field_opens(from)?;
    bed.type_text("lait");
    bed.logged_after(from, &["the tasks show", "«lait» focused=true"])?;
    bed.click((400.0, 300.0))?;
    bed.logged_after(from, &["the tasks show", "«lait» focused=false"])?;
    let gone = bed
        .hp
        .dispatch_until(WAIT, |hp| hp.keyboard_layer().is_none())?;
    assert!(gone, "the keyboard stayed: {:?}", bed.hp.keyboard_layer());
    let add = bed.item("TaskAdd")?;
    // The field's middle: under the header, across the group.
    bed.click((add.0 - 80.0, add.1 + 9.0 + 2.0 + 13.0))?;
    bed.logged_after(from, &["the tasks show", "«lait» focused=true"])?;
    bed.keyboard_in_field()?;
    bed.press(KEY_ENTER);
    bed.logged_after(from, &["the day holds", "tasks=9=[", "«lait»; "])?;
    assert_eq!(bed.lines_since(from, "a task added").len(), 1);
    Ok(())
}

#[test]
fn ctrl_v_pastes_the_clipboards_text_into_the_field_on_one_line() -> anyhow::Result<()> {
    let Some(mut bed) = Bed::start("paste", "1920x1080", WITH_TASKS, SEVEN)? else {
        return Ok(());
    };
    bed.group_after(0, &["more=+ 4 autres"])?;
    // A window copies a text on two lines.
    let (rect, copier) = common::open_with(&mut bed.hp, "test.copy", (300, 200), false)?;
    bed.click((
        f64::from(rect.x + rect.width / 2),
        f64::from(rect.y + rect.height / 2),
    ))?;
    copier.commands.send(Command::Copy(Clip {
        types: &["text/plain;charset=utf-8", "text/plain"],
        text: "Appeler\nInès\n",
        hang: false,
    }))?;
    let copied = bed.hp.dispatch_until(WAIT, |_| {
        copier.events.try_iter().any(|e| e == Event::Copied)
    })?;
    anyhow::ensure!(copied, "the clipboard was never taken");
    let from = bed.mark();
    bed.click_item("TaskAdd")?;
    bed.field_opens(from)?;
    bed.type_text("a ");
    bed.logged_after(from, &["the tasks show", "«a » focused=true"])?;
    chord(&mut bed.hp, &[KEY_LEFTCTRL, KEY_V]);
    bed.logged_after(
        from,
        &["the clipboard's text pasted into the field to add a task"],
    )?;
    bed.logged_after(from, &["the tasks show", "«a Appeler Inès» focused=true"])?;
    bed.press(KEY_ENTER);
    bed.logged_after(from, &["the day holds", "«a Appeler Inès»; t1"])?;
    Ok(())
}

#[test]
fn a_long_title_wraps_onto_3_rows_its_line_taller_then_ends_cut_shown_whole_on_a_rest()
-> anyhow::Result<()> {
    let Some(mut bed) = Bed::start("long", "1920x1080", WITH_TASKS, LONG)? else {
        return Ok(());
    };
    let line = bed.group_after(0, &["form=full", "more=+ 1 autre "])?;
    // The short title on one row, the long one on 3 and cut past them,
    // the third on 2: not cut to one line.
    let titles = titles(&line);
    assert_eq!(titles.len(), 3, "{line}");
    assert_eq!(titles[0], (1, false), "{line}");
    assert_eq!(titles[1], (3, true), "{line}");
    assert!(titles[2].0 > 1 && !titles[2].1, "{line}");
    // The lines grow with their titles: 22 px, 18 more a row.
    let height = 22 + 58 + (22 + 18 * (titles[2].0 - 1));
    assert_eq!(lines_height(&line), height);
    bed.group_height(18 + height + 20 + 10)?;
    // Still cut past its 3 rows: resting on it shows it whole.
    let from = bed.mark();
    let long = bed.item("Task(1)")?;
    common::point(&mut bed.hp, (long.0 + 40.0, long.1 + 18.0))?;
    bed.logged_after(
        from,
        &[
            "a tooltip shows",
            "name=\"Préparer la démo du paiement pour le client : les captures des réglages, \
             le changelog, la documentation et le compte rendu de lundi\"",
        ],
    )?;
    // A title whole in its rows has none.
    let from = bed.mark();
    let third = bed.item("Task(2)")?;
    common::point(&mut bed.hp, (third.0 + 40.0, third.1))?;
    wait(&mut bed.hp, Duration::from_millis(900))?;
    assert!(
        bed.lines_since(from, "a tooltip shows").is_empty(),
        "{}",
        bed.plain()
    );
    Ok(())
}

#[test]
fn the_field_wraps_and_grows_to_5_rows_as_one_types_and_enter_adds_it_on_one_line()
-> anyhow::Result<()> {
    let Some(mut bed) = Bed::start("grows", "1920x1080", WITH_TASKS, SEVEN)? else {
        return Ok(());
    };
    let line = bed.group_after(0, &["more=+ 4 autres"])?;
    let lines = lines_height(&line);
    let from = bed.mark();
    bed.click_item("TaskAdd")?;
    bed.field_opens(from)?;
    bed.group_height(18 + 30 + lines + 20 + 10)?;
    // Typed on, it wraps: the field grows a row (19 px) at a time.
    let short = "preparer la demo du paiement pour";
    bed.type_text(short);
    bed.logged_after(
        from,
        &["the tasks show", &format!("«{short}» focused=true")],
    )?;
    bed.group_after(from, &["field_rows=2"])?;
    bed.group_height(18 + 30 + 19 + lines + 20 + 10)?;
    // Up to 5 rows, then it scrolls: no taller.
    let long = " le client avec les captures des reglages le changelog \
                la documentation et le compte rendu de la reunion de lundi \
                et les notes de version";
    bed.type_text(long);
    let title = format!("{short}{long}");
    bed.logged_after(
        from,
        &["the tasks show", &format!("«{title}» focused=true")],
    )?;
    bed.group_after(from, &["field_rows=5"])?;
    bed.group_height(18 + 30 + 4 * 19 + lines + 20 + 10)?;
    // `Enter` adds it, whole and on one line, and closes the field.
    let from = bed.mark();
    bed.press(KEY_ENTER);
    bed.logged_after(from, &["a task added", &title])?;
    bed.logged_after(from, &["the field to add a task closes", "Enter"])?;
    bed.logged_after(from, &["the day holds", &format!("«{title}»; t1")])?;
    bed.group_after(from, &["field_rows=0", "more=+ 5 autres"])?;
    Ok(())
}

/// The screenshots of #792 under `HOCUS_SHOTS` (`long-…`): long tasks in
/// the bar, the popover with them whole, the field growing while a long
/// task is typed (the group's, then the popover's).
#[test]
#[ignore = "writes the screenshots under HOCUS_SHOTS"]
fn long_titles_shots() -> anyhow::Result<()> {
    let long = LONG.to_owned()
        + r#"
[[tasks.cards]]
id = "t5"
title = "Réserver la salle du conseil pour la rétrospective du trimestre avec toute l'équipe"

[[tasks.cards]]
id = "t6"
title = "Envoyer le compte rendu"
"#;
    let Some(mut bed) = Bed::start("long", "1920x1080", WITH_TASKS, &long)? else {
        return Ok(());
    };
    let line = bed.group_after(0, &["form=full", "more=+ 3 autres"])?;
    bed.group_height(18 + lines_height(&line) + 20 + 10)?;
    bed.settled()?;
    bed.shot_in("bar", (560, 560))?;
    // The popover, every title whole.
    let from = bed.mark();
    bed.click_item("TasksMore")?;
    bed.popover()?;
    bed.logged_after(from, &["the tasks' popover shows it", "count=6"])?;
    bed.hp.pointer_move(400.0, 300.0);
    bed.settled()?;
    bed.shot_in("popover", (560, 900))?;
    bed.click((400.0, 300.0))?;
    bed.closed()?;
    // The group's field, a long task typed in it.
    let from = bed.mark();
    bed.click_item("TaskAdd")?;
    bed.field_opens(from)?;
    bed.hp.pointer_move(400.0, 300.0);
    let typed = "preparer la demo du paiement pour le client avec les captures des \
                 reglages et le changelog";
    bed.type_text(typed);
    bed.logged_after(
        from,
        &["the tasks show", &format!("«{typed}» focused=true")],
    )?;
    let shows = bed.group_after(from, &[])?;
    bed.group_height(18 + 30 + 19 * field_rows(&shows) + lines_height(&shows) + 20 + 10)?;
    bed.settled()?;
    bed.shot_in("field", (560, 560))?;
    let more = " puis la documentation et le compte rendu de la reunion de lundi \
                et les notes de version";
    bed.type_text(more);
    bed.logged_after(
        from,
        &["the tasks show", &format!("«{typed}{more}» focused=true")],
    )?;
    let shows = bed.group_after(from, &["field_rows=5"])?;
    bed.group_height(18 + 30 + 19 * 4 + lines_height(&shows) + 20 + 10)?;
    bed.settled()?;
    bed.shot_in("field-full", (560, 560))?;
    bed.press(KEY_ESC);
    bed.logged_after(from, &["the field to add a task closes", "Escape"])?;
    // The popover's field.
    let from = bed.mark();
    bed.click_item("TasksMore")?;
    bed.popover()?;
    bed.logged_after(from, &["the tasks' popover shows it", "count=6"])?;
    let pop = bed.hp.popover_surfaces()[0].1;
    // Its `+`, on the header's right: 22 px wide, 4 px past the content's
    // right (14 px in), in the 30 px header 13 px down.
    let add = (
        f64::from(pop.x + pop.width) - 22.0,
        f64::from(pop.y) + 13.0 + 15.0,
    );
    bed.click(add)?;
    bed.logged_after(from, &["the field to add a task opens", "Popover"])?;
    bed.hp.pointer_move(400.0, 300.0);
    bed.type_text(typed);
    bed.logged_after(
        from,
        &["the tasks' popover shows it", &format!("field=«{typed}»")],
    )?;
    bed.settled()?;
    bed.shot_in("popover-field", (560, 900))?;
    Ok(())
}

/// The field's rows a group's "shows it" line says.
fn field_rows(line: &str) -> i32 {
    number(line, "field_rows")
        .map_or(0, |n| n as i32 - 1)
        .max(0)
}

#[test]
fn the_mini_item_counts_the_open_tasks_and_opens_the_popover_after_150_ms() -> anyhow::Result<()> {
    let Some(mut bed) = Bed::start("mini", "1366x768", WITH_TASKS, SEVEN)? else {
        return Ok(());
    };
    let line = bed.group_after(0, &["form=mini", "count=7"])?;
    assert!(line.contains("item=«À faire : 7 tâches»"), "{line}");
    // 44 × 34 with 5 px around, in the 54 px column, 14 px under where
    // the agents' item would be.
    let rect = bed.group_height(44)?;
    assert_eq!(rect.width, 54);
    assert_eq!(rect.x, 1366 - 8 - 1 - 54);
    assert_eq!(rect.y, 8 + 68 - 5);
    bed.shot("mini")?;
    // Resting on it: after 150 ms, as the shell measured, its popover.
    let from = bed.mark();
    let at = bed.item("Tasks")?;
    common::over(&mut bed.hp, at, hocus_link::TASKS_NAMESPACE)?;
    let hovered = bed.logged_after(from, &["hovered long enough", "item=Tasks"])?;
    assert!(
        number(&hovered, "hovered_ms").is_some_and(|ms| ms >= 150),
        "{hovered}"
    );
    let pop = bed.popover()?;
    let line = bed.logged_after(from, &["the tasks' popover shows it", "count=7"])?;
    assert_eq!(rows(&line).len(), 6, "{line}");
    assert_eq!(pop.x + pop.width, 1366 - 8 - 56 - 8);
    bed.shot("mini-popover")?;
    // Its boxes tick as the group's: the count goes down.
    let first = (
        f64::from(pop.x) + 15.0 - 5.0 + 13.0,
        f64::from(pop.y) + 13.0 + 30.0 + 15.0,
    );
    let from = bed.mark();
    common::point(&mut bed.hp, (first.0, first.1))?;
    wait(&mut bed.hp, Duration::from_millis(60))?;
    bed.hp.button(BTN_LEFT, true);
    bed.hp.button(BTN_LEFT, false);
    bed.logged_after(from, &["a task ticked", "task=\"t1\""])?;
    bed.logged_after(
        from,
        &[
            "the tasks' popover shows it",
            "count=6",
            "Décocher « Relire la spec »",
        ],
    )?;
    bed.group_after(from, &["form=mini", "count=6"])?;
    // The pointer leaving both: it closes.
    bed.hp.pointer_move(300.0, 300.0);
    bed.hp.pointer_move(301.0, 300.0);
    bed.closed()?;
    Ok(())
}

#[test]
fn tab_goes_through_the_add_and_each_box_space_ticks_and_enter_opens_the_field()
-> anyhow::Result<()> {
    let Some(mut bed) = Bed::start("keys", "1920x1080", WITH_TASKS, SEVEN)? else {
        return Ok(());
    };
    bed.group_after(0, &["more=+ 4 autres"])?;
    // The keyboard comes to the bar's items from a popover: "+ 4 autres"'s,
    // which `Esc` closes, giving it to its line.
    bed.click_item("TasksMore")?;
    bed.popover()?;
    let from = bed.mark();
    bed.press(KEY_ESC);
    bed.closed()?;
    bed.logged_after(from, &["the keyboard on an item", "item=TasksMore"])?;
    // Back up through the boxes to the `+`.
    for item in ["Task(2)", "Task(1)", "Task(0)", "TaskAdd"] {
        let from = bed.mark();
        // A key the shell never hears (#937) says where the compositor
        // had the keyboard as it was typed, and what the shell's saw.
        let holder = bed.hp.keyboard_layer();
        bed.shift_tab();
        bed.logged_after(from, &["the keyboard on an item", &format!("item={item}")])
            .map_err(|e| {
                anyhow::anyhow!(
                    "{e}\nthe compositor's keyboard on {holder:?} at the key\nthe keys:\n{}",
                    bed.lines_since(0, "hocuspanda_shell::keys").join("\n")
                )
            })?;
    }
    // And down: `Space` on the first box ticks it.
    let from = bed.mark();
    let commits = bed.hp.tasks_commits();
    bed.press(KEY_TAB);
    bed.logged_after(from, &["the keyboard on an item", "item=Task(0)"])?;
    // Its ring drawn.
    let drawn = bed
        .hp
        .dispatch_until(WAIT, |hp| hp.tasks_commits() > commits)?;
    assert!(drawn, "the ring was not drawn");
    bed.shot("focused")?;
    bed.press(KEY_SPACE);
    bed.logged_after(from, &["a task ticked", "task=\"t1\""])?;
    bed.logged_after(from, &["the day holds", "tasks=6=["])?;
    // `Enter` on the `+` opens the field, which takes the keys.
    let from = bed.mark();
    bed.shift_tab();
    bed.logged_after(from, &["the keyboard on an item", "item=TaskAdd"])?;
    bed.press(KEY_ENTER);
    bed.field_opens(from)?;
    bed.type_text("ok");
    // Lost letters (#677) say where they went: the keyboard's enters and
    // each key's window, from the start (the field's surface is on the
    // line "the field to add a task opens").
    bed.logged_after(from, &["the tasks show", "«ok» focused=true"])
        .map_err(|e| {
            anyhow::anyhow!(
                "{e}\nthe keys:\n{}",
                bed.lines_since(0, "hocuspanda_shell::keys").join("\n")
            )
        })?;
    bed.press(KEY_ENTER);
    bed.logged_after(from, &["the day holds", "«ok»"])?;
    Ok(())
}

#[test]
fn no_board_no_group_and_an_empty_board_says_nothing_to_do() -> anyhow::Result<()> {
    // No board set, and the local list empty: no group, no item.
    let Some(mut bed) = Bed::start("none", "1920x1080", "", "")? else {
        return Ok(());
    };
    let line = bed.group_after(0, &["form=full", "shows=false"])?;
    assert!(line.contains("count=none"), "{line}");
    let one = bed.hp.dispatch_until(WAIT, |hp| {
        hp.layer_rects(hocus_link::TASKS_NAMESPACE)
            .first()
            .is_some_and(|(_, r)| r.height == 1)
    })?;
    assert!(one, "{:?}", bed.hp.layer_rects(hocus_link::TASKS_NAMESPACE));
    drop(bed);
    // A board with nothing open: its header and "Rien à faire.", so that
    // `+` stays at hand.
    let empty = "[tasks]\nboard = \"Sprint\"\n";
    let Some(mut bed) = Bed::start("empty", "1920x1080", WITH_TASKS, empty)? else {
        return Ok(());
    };
    let line = bed.group_after(0, &["form=full", "shows=true", "empty=true"])?;
    assert!(rows(&line).is_empty(), "{line}");
    bed.group_height(18 + 22 + 10)?;
    bed.shot("nothing")?;
    Ok(())
}

#[test]
fn at_rest_the_list_draws_nothing_and_another_change_of_the_day_neither() -> anyhow::Result<()> {
    let with_events = format!(
        "[[calendars]]\nname = \"Travail\"\n[[events]]\ntitle = \"Point produit\"\n\
         start = \"now+25m\"\n{SEVEN}"
    );
    let config =
        format!("{WITH_TASKS}[[day.calendars]]\nkind = \"fixture\"\nfile = \"day.toml\"\n");
    let Some(mut bed) = Bed::start("rest", "1920x1080", &config, &with_events)? else {
        return Ok(());
    };
    bed.group_after(0, &["more=+ 4 autres"])?;
    common::at_rest(&mut bed.hp)?;
    wait(&mut bed.hp, Duration::from_millis(500))?;
    let commits = bed.hp.tasks_commits();
    wait(&mut bed.hp, Duration::from_secs(3))?;
    assert_eq!(bed.hp.tasks_commits(), commits, "the list drew at rest");
    // An event changes: the day does, the tasks do not; nothing drawn.
    let from = bed.mark();
    std::fs::write(
        &bed.fixture,
        with_events.replace("Point produit", "Point d'équipe"),
    )?;
    bed.logged_after(from, &["the day holds", "«Point d'équipe»"])?;
    wait(&mut bed.hp, Duration::from_millis(500))?;
    assert_eq!(
        bed.hp.tasks_commits(),
        commits,
        "the list drew for an event"
    );
    // A task changes: drawn, then at rest again.
    let from = bed.mark();
    std::fs::write(
        &bed.fixture,
        with_events
            .replace("Point produit", "Point d'équipe")
            .replace("Relire la spec", "Relire la maquette"),
    )?;
    bed.group_after(from, &["Cocher « Relire la maquette »"])?;
    let drawn = bed
        .hp
        .dispatch_until(WAIT, |hp| hp.tasks_commits() > commits)?;
    assert!(drawn, "the list did not draw the change");
    wait(&mut bed.hp, Duration::from_millis(500))?;
    let commits = bed.hp.tasks_commits();
    wait(&mut bed.hp, Duration::from_secs(2))?;
    assert_eq!(bed.hp.tasks_commits(), commits, "the list kept drawing");
    Ok(())
}

#[test]
fn the_group_goes_14_px_under_today_when_today_lists_something() -> anyhow::Result<()> {
    // The meeting card, then two events for Today.
    let day = format!(
        "[[calendars]]\nname = \"Travail\"\n\
         [[events]]\ntitle = \"Point produit\"\nstart = \"today 14:25\"\nend = \"today 14:55\"\n\
         [[events]]\ntitle = \"Entretien\"\nstart = \"today 15:00\"\nend = \"today 15:45\"\n\
         [[events]]\ntitle = \"Atelier\"\nstart = \"today 16:30\"\nend = \"today 17:30\"\n{SEVEN}"
    );
    let config =
        format!("{WITH_TASKS}[[day.calendars]]\nkind = \"fixture\"\nfile = \"day.toml\"\n");
    let Some(mut bed) = Bed::start("today", "1920x1080", &config, &day)? else {
        return Ok(());
    };
    bed.group_after(0, &["more=+ 4 autres"])?;
    let today = common::drawn(&mut bed.hp, hocus_link::TODAY_NAMESPACE)?[0].1;
    // Today's group ends 5 px over its surface's bottom; this one starts
    // 14 px under it, 5 px under its surface's top.
    let under = bed.hp.dispatch_until(WAIT, |hp| {
        let today = hp.drawn_layers(hocus_link::TODAY_NAMESPACE);
        let tasks = hp.drawn_layers(hocus_link::TASKS_NAMESPACE);
        match (today.first(), tasks.first()) {
            (Some((_, t)), Some((_, g))) => g.y == t.y + t.height - 5 + 14 - 5 && g.height > 1,
            _ => false,
        }
    })?;
    assert!(
        under,
        "today {today:?}, the list {:?}",
        bed.hp.drawn_layers(hocus_link::TASKS_NAMESPACE)
    );
    bed.shot("under-today")?;
    Ok(())
}

/// The popover in its main state (seven tasks, from "+ 4 autres"), shot
/// under `HOCUS_KIT_SHOTS` (#772's side-by-sides; see `wifi::kit_shot`).
#[test]
#[ignore = "writes screenshots under HOCUS_KIT_SHOTS"]
fn kit_shot() -> anyhow::Result<()> {
    let Some(mut bed) = Bed::start("kit", "1920x1080", WITH_TASKS, SEVEN)? else {
        return Ok(());
    };
    bed.group_after(0, &["form=full", "more=+ 4 autres"])?;
    let from = bed.mark();
    bed.click_item("TasksMore")?;
    bed.popover()?;
    bed.logged_after(from, &["the tasks' popover shows it", "count=7"])?;
    bed.hp.pointer_move(400.0, 300.0);
    common::popover_shot(&mut bed.hp, "tasks")
}

/// The tasks' group at rest, hovered and ringed, shot under
/// `HOCUS_KIT_SHOTS` (#785's side-by-sides).
#[test]
#[ignore = "writes screenshots under HOCUS_KIT_SHOTS"]
fn bar_shot() -> anyhow::Result<()> {
    let Some(mut bed) = Bed::start("kit", "1920x1080", WITH_TASKS, SEVEN)? else {
        return Ok(());
    };
    bed.group_after(0, &["form=full", "more=+ 4 autres"])?;
    let at = bed.item("Task(0)")?;
    let log = bed.log.clone();
    common::bar_shots(
        &mut bed.hp,
        &log,
        (hocus_link::TASKS_NAMESPACE, "tasks"),
        at,
        "Task(1)",
    )
}

// --- Reordering (#1003, T1) ---------------------------------------------------------------

/// Spec §11 T1: `Alt+↑` on the 2nd box makes it first, said; `Alt+End`
/// sends it last (out of the group); five `Alt+↓` within 600 ms are one
/// write. The ring rides with its line while it stays in the group.
#[test]
fn alt_arrows_move_a_task_said_and_quick_moves_are_one_write() -> anyhow::Result<()> {
    let Some(mut bed) = Bed::start("move-keys", "1920x1080", WITH_TASKS, SEVEN)? else {
        return Ok(());
    };
    bed.group_after(0, &["more=+ 4 autres"])?;
    bed.ring_on_box(1)?;
    let from = bed.mark();
    bed.alt(KEY_UP);
    bed.logged_after(
        from,
        &[
            "a task moved by the keys",
            "« Écrire le ticket » déplacée en 1re position sur 7",
        ],
    )?;
    bed.logged_after(from, &["the keyboard on an item", "item=Task(0)"])?;
    bed.group_after(from, &["rows=[Cocher « Écrire le ticket »"])?;
    bed.logged_after(
        from,
        &["the day holds", "tasks=7=[t2 «Écrire le ticket»; t1 «"],
    )?;
    let moves = bed.changes(from, "Move {", 1)?;
    assert_eq!(moves.len(), 1, "{moves:?}");
    // Already first.
    let from = bed.mark();
    bed.alt(KEY_HOME);
    bed.logged_after(from, &["a task is not moved", "Déjà en tête"])?;
    // To the bottom: out of the group, the ring going with it into
    // "+ 4 autres".
    let from = bed.mark();
    bed.alt(KEY_END);
    bed.logged_after(from, &["a task moved by the keys", "en 7e position sur 7"])?;
    bed.logged_after(
        from,
        &[
            "the day holds",
            "t7 «Appeler le client»; t2 «Écrire le ticket»]",
        ],
    )?;
    bed.group_after(from, &["rows=[Cocher « Relire la spec »"])?;
    bed.logged_after(from, &["the keyboard on an item", "item=TasksMore"])?;
    // In the popover, opened by the keyboard from "+ 4 autres", where the
    // ring rides with its line all the way: five `Alt+↓` at once on the
    // first, one move, after the 6th.
    let from = bed.mark();
    bed.press(KEY_ENTER);
    bed.popover()?;
    // In the order the source has now: the first move, done long ago,
    // no longer over it (#1025).
    bed.logged_after(
        from,
        &[
            "the tasks' popover shows it",
            "rows=[Cocher « Relire la spec »",
        ],
    )?;
    // Its `+` first, then the first box (wherever the ring starts).
    for _ in 0..3 {
        let tabbed = bed.mark();
        bed.press(KEY_TAB);
        bed.logged_after(tabbed, &["the tasks' popover's ring moves"])?;
        if !bed.lines_since(from, "Box(t1)").is_empty() {
            break;
        }
    }
    bed.logged_after(from, &["the tasks' popover's ring moves", "Box(t1)"])?;
    let from = bed.mark();
    for _ in 0..5 {
        bed.alt(KEY_DOWN);
    }
    bed.logged_after(
        from,
        &[
            "a task moved by the keys",
            "« Relire la spec » déplacée en 6e position sur 7",
        ],
    )?;
    bed.logged_after(
        from,
        &[
            "the day holds",
            "t7 «Appeler le client»; t1 «Relire la spec»; t2 «Écrire le ticket»]",
        ],
    )?;
    let moves = bed.changes(from, "Move {", 1)?;
    assert_eq!(moves.len(), 1, "{moves:?}");
    assert!(moves[0].contains("\"t7\""), "{moves:?}");
    Ok(())
}

/// Spec §11 T1: a move refused (a viewer's `403`) puts the line back and
/// shows "Pas enregistré" 3 s, said; nothing more is sent.
#[test]
fn a_refused_move_puts_the_line_back_and_says_not_saved_for_3_s() -> anyhow::Result<()> {
    let viewer = SEVEN.replace("board = \"Sprint\"", "board = \"Sprint\"\nviewer = true");
    let Some(mut bed) = Bed::start("move-refused", "1920x1080", WITH_TASKS, &viewer)? else {
        return Ok(());
    };
    bed.group_after(0, &["more=+ 4 autres"])?;
    bed.ring_on_box(1)?;
    let from = bed.mark();
    bed.alt(KEY_UP);
    bed.group_after(from, &["rows=[Cocher « Écrire le ticket »"])?;
    bed.logged_after(
        from,
        &[
            "a move of a task was not saved",
            "Pas enregistré : « Écrire le ticket » revient en 2e position",
        ],
    )?;
    bed.group_after(
        from,
        &["rows=[Cocher « Relire la spec »; Cocher « Écrire le ticket »: Pas enregistré"],
    )?;
    let ended = bed.logged_after(from, &["a task's \"not saved\" ends", "task=\"t2\""])?;
    let shown = number(&ended, "shown_ms").unwrap_or(0);
    assert!((3000..3600).contains(&shown), "{ended}");
    bed.group_after(
        from,
        &["rows=[Cocher « Relire la spec »; Cocher « Écrire le ticket »;"],
    )?;
    assert_eq!(bed.changes(from, "Move {", 1)?.len(), 1, "not sent again");
    let holds = bed.lines_since(from, "the day holds");
    assert!(
        holds.last().is_some_and(|l| l.contains("pending=0")),
        "{holds:?}"
    );
    Ok(())
}

/// Spec §11 T1: the local list's file holds the new order, `position`
/// its index.
#[test]
fn a_move_in_the_local_list_is_its_files_order() -> anyhow::Result<()> {
    let local = r#"{"todo": [
        {"id": "a", "title": "Un", "due": null, "position": 0.0},
        {"id": "b", "title": "Deux", "due": null, "position": 1.0},
        {"id": "c", "title": "Trois", "due": null, "position": 2.0},
        {"id": "d", "title": "Quatre", "due": null, "position": 3.0}
    ], "done": []}"#;
    let Some(mut bed) = Bed::start_with("move-local", "1920x1080", "", "", Some(local))? else {
        return Ok(());
    };
    bed.group_after(0, &["more=+ 1 autre"])?;
    bed.ring_on_box(2)?;
    let from = bed.mark();
    bed.alt(KEY_UP);
    bed.logged_after(
        from,
        &[
            "a task moved by the keys",
            "« Trois » déplacée en 2e position sur 4",
        ],
    )?;
    bed.logged_after(
        from,
        &[
            "the day holds",
            "tasks=4=[a «Un»; c «Trois»; b «Deux»; d «Quatre»]",
        ],
    )?;
    // The day holds the move before its worker writes it (#1034).
    let file = bed._dir.path().join("state/hocuspanda/tasks.json");
    let written_of = |file: &Path| -> Vec<(String, f64)> {
        std::fs::read_to_string(file)
            .ok()
            .and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok())
            .and_then(|l| l["todo"].as_array().cloned())
            .unwrap_or_default()
            .iter()
            .map(|t| {
                (
                    t["id"].as_str().unwrap_or_default().to_owned(),
                    t["position"].as_f64().unwrap_or(-1.0),
                )
            })
            .collect()
    };
    let want: Vec<(String, f64)> = [("a", 0.0), ("c", 1.0), ("b", 2.0), ("d", 3.0)]
        .into_iter()
        .map(|(id, p)| (id.to_owned(), p))
        .collect();
    bed.hp.dispatch_until(WAIT, |_| written_of(&file) == want)?;
    assert_eq!(written_of(&file), want);
    // At rest after a move, nothing draws.
    common::at_rest(&mut bed.hp)?;
    wait(&mut bed.hp, Duration::from_millis(500))?;
    let commits = bed.hp.tasks_commits();
    wait(&mut bed.hp, Duration::from_secs(2))?;
    assert_eq!(bed.hp.tasks_commits(), commits, "the list drew at rest");
    Ok(())
}

/// Where the popover's list is on its surface, as a "shows it" line says.
fn list_at(line: &str) -> Option<(f64, f64)> {
    let at = line.split("list_at=").nth(1)?.split_whitespace().next()?;
    let (x, y) = at.split_once(',')?;
    Some((x.parse().ok()?, y.parse().ok()?))
}

/// The popover's lines' tops in its list, from their titles' rows: 30 px,
/// 18 more a row past the first.
fn popover_tops(line: &str) -> Vec<f64> {
    let mut top = 0.0;
    titles(line)
        .iter()
        .map(|(rows, _)| {
            let at = top;
            top += f64::from(30 + 18 * (rows - 1));
            at
        })
        .collect()
}

impl Bed {
    /// The pointer from `from` to `to` in steps of 6 px, a frame apart,
    /// the left button held from the start; let go at the end if `drop`.
    fn drag(&mut self, from: (f64, f64), to: (f64, f64), drop: bool) -> anyhow::Result<()> {
        common::point(&mut self.hp, from)?;
        wait(&mut self.hp, Duration::from_millis(60))?;
        self.hp.button(BTN_LEFT, true);
        let steps = ((to.1 - from.1).abs().max((to.0 - from.0).abs()) / 6.0)
            .ceil()
            .max(1.0);
        for i in 1..=steps as u32 {
            let t = f64::from(i) / steps;
            self.hp
                .pointer_move(from.0 + (to.0 - from.0) * t, from.1 + (to.1 - from.1) * t);
            wait(&mut self.hp, Duration::from_millis(16))?;
        }
        if drop {
            self.hp.button(BTN_LEFT, false);
        }
        Ok(())
    }

    /// Nothing more drawn by the group nor the popover for 2 s.
    fn draws_nothing(&mut self) -> anyhow::Result<()> {
        common::at_rest(&mut self.hp)?;
        wait(&mut self.hp, Duration::from_millis(500))?;
        let drawn = (self.hp.tasks_commits(), self.hp.popover_commits());
        wait(&mut self.hp, Duration::from_secs(2))?;
        anyhow::ensure!(
            (self.hp.tasks_commits(), self.hp.popover_commits()) == drawn,
            "it drew at rest"
        );
        Ok(())
    }
}

/// Spec §11 T1: the 5th task dragged above the 1st in the popover: the
/// others make room while it moves; dropped, it is first, written once,
/// said; the bar's group shows it first and its former third goes into
/// "+ N". `Esc` while one is held puts it back, nothing written. At rest
/// after, nothing draws.
#[test]
fn dragging_the_5th_above_the_1st_in_the_popover_makes_it_first() -> anyhow::Result<()> {
    let Some(mut bed) = Bed::start("drag-popover", "1920x1080", WITH_TASKS, SEVEN)? else {
        return Ok(());
    };
    bed.group_after(0, &["more=+ 4 autres"])?;
    let from = bed.mark();
    bed.click_item("TasksMore")?;
    let popover = bed.popover()?;
    let shows = bed.logged_after(from, &["the tasks' popover shows it", "list_at="])?;
    let (x, y) = list_at(&shows).ok_or_else(|| anyhow::anyhow!("no list: {shows}"))?;
    let tops = popover_tops(&shows);
    let left = f64::from(popover.x) + x + 80.0;
    let line = |i: usize| f64::from(popover.y) + y + tops[i] + 15.0;
    // `Esc` while held: back in its place, nothing written.
    let held = bed.mark();
    bed.drag((left, line(4)), (left, line(2)), false)?;
    bed.logged_after(held, &["a task is lifted by the hand"])?;
    bed.logged_after(held, &["a task held makes room", "slot=2"])?;
    bed.press(KEY_ESC);
    bed.logged_after(held, &["a task held goes back"])?;
    bed.logged_after(held, &["a task held is let go", "moved=false"])?;
    bed.hp.button(BTN_LEFT, false);
    assert!(bed.changes(held, "Move {", 0)?.is_empty(), "written");
    assert_eq!(
        common::drawn_popovers(&bed.hp).len(),
        1,
        "the popover closed"
    );
    // Up above the first, the others making room one by one.
    let from = bed.mark();
    bed.drag((left, line(4)), (left, line(0) - 12.0), false)?;
    for slot in ["slot=3", "slot=2", "slot=1", "slot=0"] {
        bed.logged_after(from, &["a task held makes room", slot])?;
    }
    let dropped = bed.mark();
    bed.hp.button(BTN_LEFT, false);
    bed.logged_after(
        dropped,
        &[
            "a task dropped by the hand",
            "« Réserver la salle » déplacée en 1re position sur 7",
        ],
    )?;
    bed.group_after(
        dropped,
        &[
            "rows=[Cocher « Réserver la salle »; Cocher « Relire la spec »; Cocher « Écrire le \
             ticket »]",
            "more=+ 4 autres",
        ],
    )?;
    bed.logged_after(
        dropped,
        &["the day holds", "tasks=7=[t5 «Réserver la salle»; t1 «"],
    )?;
    let moves = bed.changes(from, "Move {", 1)?;
    assert_eq!(moves.len(), 1, "{moves:?}");
    bed.draws_nothing()
}

/// Spec §11 T1: in the bar, the third line dropped on "+ N autres" makes
/// it fourth, written once, said; the fourth rises into the three. At rest
/// after, nothing draws.
#[test]
fn in_the_bar_the_third_line_dropped_on_more_makes_it_fourth() -> anyhow::Result<()> {
    let Some(mut bed) = Bed::start("drag-bar", "1920x1080", WITH_TASKS, SEVEN)? else {
        return Ok(());
    };
    bed.group_after(0, &["more=+ 4 autres"])?;
    let third = bed.item("Task(2)")?;
    let more = bed.item("TasksMore")?;
    let from = bed.mark();
    bed.drag((third.0 + 40.0, third.1), (third.0 + 40.0, more.1), false)?;
    bed.logged_after(from, &["a task is lifted by the hand in the bar"])?;
    bed.logged_after(from, &["a task held over \"+ N autres\"", "over=true"])?;
    bed.hp.button(BTN_LEFT, false);
    bed.logged_after(
        from,
        &[
            "a task dropped by the hand",
            "« Mettre à jour le changelog et la documentation du paiement » déplacée en 4e \
             position sur 7",
        ],
    )?;
    bed.group_after(
        from,
        &[
            "rows=[Cocher « Relire la spec »; Cocher « Écrire le ticket »; Cocher « Préparer la \
             démo »]",
            "more=+ 4 autres",
        ],
    )?;
    bed.logged_after(
        from,
        &[
            "the day holds",
            "t2 «Écrire le ticket»; t4 «Préparer la démo»; t3 «Mettre",
        ],
    )?;
    let moves = bed.changes(from, "Move {", 1)?;
    assert_eq!(moves.len(), 1, "{moves:?}");
    bed.draws_nothing()
}

// --- The user's list (#1015) ------------------------------------------------------------

const KEY_F2: u32 = 60;
const KEY_F10: u32 = 68;
const KEY_DELETE: u32 = 111;
const KEY_RIGHT: u32 = 106;
const KEY_Z: u32 = 44;

/// SEVEN, the first due yesterday, the second today, the third next
/// week; two tasks done.
fn dated() -> String {
    SEVEN
        .replace(
            "title = \"Relire la spec\"",
            "title = \"Relire la spec\"\ndue = \"yesterday\"",
        )
        .replace(
            "title = \"Écrire le ticket\"",
            "title = \"Écrire le ticket\"\ndue = \"today\"",
        )
        + r#"
[[tasks.cards]]
id = "d1"
title = "Fermer le sprint"
column = "done"

[[tasks.cards]]
id = "d2"
title = "Trier les retours"
column = "done"
"#
}

impl Bed {
    /// The popover opened by the keys from "+ N autres", which it holds.
    fn popover_by_keys(&mut self) -> anyhow::Result<()> {
        self.click_item("TasksMore")?;
        self.popover()?;
        let from = self.mark();
        self.press(KEY_ESC);
        self.closed()?;
        self.logged_after(from, &["the keyboard on an item", "item=TasksMore"])?;
        self.press(KEY_ENTER);
        self.popover()?;
        Ok(())
    }

    /// `Tab` in the popover until its ring is on `target` (its id's end).
    fn ring_to(&mut self, target: &str) -> anyhow::Result<()> {
        for _ in 0..24 {
            let tabbed = self.mark();
            self.press(KEY_TAB);
            let line = self.logged_after(tabbed, &["the tasks' popover's ring moves"])?;
            if line.contains(target) {
                return Ok(());
            }
        }
        anyhow::bail!("the ring never came to {target}")
    }

    /// `modifier` held, `key` pressed.
    fn with(&mut self, modifier: u32, key: u32) {
        self.hp.key(modifier, true);
        self.press(key);
        self.hp.key(modifier, false);
    }
}

/// Spec §11 T2: a task due yesterday shows "hier", one due today
/// "aujourd'hui", in the bar's group as in the popover; one due next week
/// shows in the popover only.
#[test]
fn due_dates_show_late_today_and_tomorrow_in_the_group() -> anyhow::Result<()> {
    let fixture = dated().replace(
        "title = \"Préparer la démo\"",
        "title = \"Préparer la démo\"\ndue = \"today+6\"",
    );
    let Some(mut bed) = Bed::start("due-group", "1920x1080", WITH_TASKS, &fixture)? else {
        return Ok(());
    };
    bed.group_after(0, &["titles=[1 (hier),2 (aujourd", "more=+ 4 autres"])?;
    let from = bed.mark();
    bed.click_item("TasksMore")?;
    bed.popover()?;
    bed.logged_after(from, &["the tasks' popover shows it", "(hier)", "(aujourd"])?;
    Ok(())
}

/// Spec §11 T2: rename (`F2`), a due date ("Demain", from the menu by
/// `Shift+F10`) and a deletion each reach the source as one change; a
/// deletion only after 5 s, none when undone within them.
#[test]
fn rename_due_and_delete_from_the_keys_each_one_change_delete_held_5_s() -> anyhow::Result<()> {
    let Some(mut bed) = Bed::start("menu-keys", "1920x1080", WITH_TASKS, &dated())? else {
        return Ok(());
    };
    bed.group_after(0, &["more=+ 4 autres"])?;
    bed.popover_by_keys()?;
    bed.ring_to("Box(t4)")?;
    // Renamed in its line, its whole title selected: typing replaces it.
    let from = bed.mark();
    bed.press(KEY_F2);
    bed.logged_after(from, &["a task is renamed in its line", "t4"])?;
    bed.type_text("demo");
    bed.press(KEY_ENTER);
    bed.logged_after(from, &["a task renamed", "Renommée : « demo »"])?;
    let renames = bed.changes(from, "Edit {", 1)?;
    assert_eq!(renames.len(), 1, "{renames:?}");
    assert!(renames[0].contains("title: Some(\"demo\")"), "{renames:?}");
    bed.logged_after(from, &["the day holds", "t4 «demo»"])?;
    // Its menu by the keys: "Échéance ▸", "Demain".
    let from = bed.mark();
    bed.with(KEY_LEFTSHIFT, KEY_F10);
    bed.logged_after(
        from,
        &[
            "the tasks' popover shows it",
            "menu=[Renommer, Échéance, Projet, Monter en haut, Supprimer]",
        ],
    )?;
    bed.press(KEY_DOWN);
    bed.press(KEY_RIGHT);
    bed.logged_after(
        from,
        &["the tasks' popover shows it", "[Aujourd’hui, Demain"],
    )?;
    bed.press(KEY_DOWN);
    bed.press(KEY_ENTER);
    bed.logged_after(from, &["a task's due date set", "t4"])?;
    let dues = bed.changes(from, "Edit {", 1)?;
    assert_eq!(dues.len(), 1, "{dues:?}");
    assert!(dues[0].contains("due: Some(Some(2026-11-05T"), "{dues:?}");
    bed.logged_after(from, &["the tasks' popover shows it", "menu=none"])?;
    // Deleted, undone by `Ctrl+Z` within the 5 s: nothing sent.
    let from = bed.mark();
    bed.press(KEY_DELETE);
    bed.logged_after(from, &["the tasks' popover shows it", "Supprimée: demo"])?;
    bed.with(KEY_LEFTCTRL, KEY_Z);
    bed.logged_after(from, &["a task deleted comes back", "t4"])?;
    wait(&mut bed.hp, Duration::from_millis(5500))?;
    assert!(bed.changes(from, "Delete {", 0)?.is_empty());
    // Deleted again: sent once, 5 s later.
    let from = bed.mark();
    let pressed = Instant::now();
    bed.press(KEY_DELETE);
    bed.logged_after(from, &["a task deleted is sent", "t4"])?;
    let held = pressed.elapsed();
    assert!(held >= Duration::from_secs(5), "{held:?}");
    bed.logged_after(from, &["the day holds", "pending=0"])?;
    assert_eq!(bed.changes(from, "Delete {", 1)?.len(), 1);
    let holds = bed.lines_since(from, "the day holds");
    assert!(
        holds.last().is_some_and(|l| !l.contains("«demo»")),
        "{holds:?}"
    );
    Ok(())
}

/// Spec §3 and board T2: "Échéance ▸ Choisir…" opens a month in the
/// menu's place, on today; `Esc` closes it and sends nothing; a day
/// picked by the calendar's keys is written as the due date, one change.
#[test]
fn choisir_writes_the_date() -> anyhow::Result<()> {
    const KEY_PAGEDOWN: u32 = 109;
    let Some(mut bed) = Bed::start("menu-choose", "1920x1080", WITH_TASKS, &dated())? else {
        return Ok(());
    };
    bed.group_after(0, &["more=+ 4 autres"])?;
    bed.popover_by_keys()?;
    bed.ring_to("Box(t4)")?;
    // "Échéance ▸", then "Choisir…" after "Aujourd'hui" and "Demain".
    let choose = |bed: &mut Bed| -> anyhow::Result<()> {
        let from = bed.mark();
        bed.with(KEY_LEFTSHIFT, KEY_F10);
        bed.press(KEY_DOWN);
        bed.press(KEY_RIGHT);
        bed.logged_after(
            from,
            &[
                "the tasks' popover shows it",
                "[Aujourd’hui, Demain, Choisir…]",
            ],
        )?;
        bed.press(KEY_DOWN);
        bed.press(KEY_DOWN);
        bed.press(KEY_ENTER);
        bed.logged_after(
            from,
            &[
                "the tasks' popover shows it",
                "menu=[Choisir… 2026-11 on=2026-11-04 keyed]",
            ],
        )?;
        Ok(())
    };
    choose(&mut bed)?;
    let from = bed.mark();
    bed.press(KEY_ESC);
    bed.logged_after(from, &["the tasks' popover shows it", "menu=none"])?;
    // A day on, a month on: Saturday 5 December.
    choose(&mut bed)?;
    bed.press(KEY_RIGHT);
    bed.press(KEY_PAGEDOWN);
    bed.logged_after(
        from,
        &[
            "the tasks' popover shows it",
            "menu=[Choisir… 2026-12 on=2026-12-05 keyed]",
        ],
    )?;
    bed.press(KEY_ENTER);
    bed.logged_after(from, &["a task's due date set", "t4"])?;
    bed.logged_after(from, &["the tasks' popover shows it", "menu=none"])?;
    let dues = bed.changes(from, "Edit {", 1)?;
    assert_eq!(dues.len(), 1, "{dues:?}");
    assert!(dues[0].contains("due: Some(Some(2026-12-05T"), "{dues:?}");
    Ok(())
}

/// Spec §11 T2 and §3.8: on a project's desktop the group lists only its
/// tasks, and `Alt+↓` there lands a task after the one shown below it,
/// whatever lies between (§2.6); `Super+T` adds a task with the project's
/// label; the popover names the project, "Tout" lists every task with its
/// project's monogram, and "Projet ▸" sets a task's project as one change.
#[test]
fn a_projects_desktop_lists_its_tasks_and_adds_them_with_its_label() -> anyhow::Result<()> {
    const KEY_T: u32 = 20;
    let fixture = SEVEN
        .replace(
            "title = \"Écrire le ticket\"",
            "title = \"Écrire le ticket\"\nlabels = [\"hocus-site\"]",
        )
        .replace(
            "title = \"Réserver la salle\"",
            "title = \"Réserver la salle\"\nlabels = [\"Hocus-Site\"]",
        );
    let Some(mut bed) = Bed::start("project", "1920x1080", WITH_TASKS, &fixture)? else {
        return Ok(());
    };
    bed.group_after(0, &["more=+ 4 autres"])?;
    let from = bed.mark();
    let folder = bed._dir.path().join("hocus-site");
    common::make_project(&mut bed.hp, &folder, "hocus-site")?;
    bed.group_after(
        from,
        &[
            "rows=[Cocher « Écrire le ticket »; Cocher « Réserver la salle »]",
            "more=none",
        ],
    )?;
    // `Super+T` there: the task added gets the project's label.
    let from = bed.mark();
    chord(&mut bed.hp, &[common::KEY_LEFTMETA, KEY_T]);
    bed.logged_after(from, &["the field to add a task opens", "at=Popover"])?;
    bed.popover()?;
    bed.type_text("ecrire la doc");
    bed.logged_after(from, &["the tasks show", "«ecrire la doc» focused=true"])?;
    bed.press(KEY_ENTER);
    bed.logged_after(from, &["a task added", "project=Some(\"hocus-site\")"])?;
    let adds = bed.changes(from, "Add {", 1)?;
    assert_eq!(adds.len(), 1, "{adds:?}");
    assert!(
        adds[0].contains("project: Some(\"hocus-site\")"),
        "{adds:?}"
    );
    bed.logged_after(
        from,
        &[
            "the tasks' popover shows it",
            "count=3",
            "scope=hocus-site/here",
        ],
    )?;
    // Moved down among those shown: right after t5 in the column.
    bed.ring_to("Box(t2)")?;
    let from = bed.mark();
    bed.alt(KEY_DOWN);
    bed.logged_after(from, &["a task moved by the keys"])?;
    bed.logged_after(
        from,
        &[
            "the day holds",
            "t5 «Réserver la salle»; t2 «Écrire le ticket»",
        ],
    )?;
    let moves = bed.changes(from, "Move {", 1)?;
    assert_eq!(moves.len(), 1, "{moves:?}");
    assert!(moves[0].contains("\"t5\""), "{moves:?}");
    // "Tout": every task, each of the project's with its monogram.
    bed.ring_to("tasks:Everything")?;
    let from = bed.mark();
    bed.press(KEY_ENTER);
    bed.logged_after(
        from,
        &[
            "the tasks' popover shows it",
            "count=8",
            "scope=hocus-site/all",
            "[HS]",
        ],
    )?;
    // "Projet ▸" on t1: the project, one change.
    bed.ring_to("Box(t1)")?;
    let from = bed.mark();
    bed.with(KEY_LEFTSHIFT, KEY_F10);
    bed.logged_after(
        from,
        &[
            "the tasks' popover shows it",
            "menu=[Renommer, Échéance, Projet,",
        ],
    )?;
    bed.press(KEY_DOWN);
    bed.press(KEY_DOWN);
    bed.press(KEY_RIGHT);
    bed.logged_after(
        from,
        &["the tasks' popover shows it", "[hocus-site, Aucun]"],
    )?;
    bed.press(KEY_ENTER);
    bed.logged_after(from, &["a task's project set", "t1"])?;
    let set = bed.changes(from, "Project {", 1)?;
    assert_eq!(set.len(), 1, "{set:?}");
    assert!(set[0].contains("project: Some(\"hocus-site\")"), "{set:?}");
    Ok(())
}

/// #1043: on a project's desktop with no task of its own the group says
/// "Rien à faire.", and a click on its header "À FAIRE" opens the tasks'
/// popover on "Ici"; "Tout" there lists the other tasks.
#[test]
fn the_header_opens_the_popover_where_all_is_on_a_projects_desktop_without_tasks()
-> anyhow::Result<()> {
    let Some(mut bed) = Bed::start("header", "1920x1080", WITH_TASKS, SEVEN)? else {
        return Ok(());
    };
    bed.group_after(0, &["more=+ 4 autres"])?;
    let from = bed.mark();
    let folder = bed._dir.path().join("hocus-site");
    common::make_project(&mut bed.hp, &folder, "hocus-site")?;
    bed.group_after(from, &["rows=[]", "more=none", "empty=true"])?;
    // The header is the group's first stop of the ring, before the `+`.
    bed.logged_after(from, &["the tasks' items", "items=Tasks@", " TaskAdd@"])?;
    let from = bed.mark();
    bed.click_item("Tasks")?;
    bed.popover()?;
    bed.logged_after(
        from,
        &[
            "the tasks' popover shows it",
            "count=0 rows=[]",
            "scope=hocus-site/here",
        ],
    )?;
    bed.ring_to("tasks:Everything")?;
    let from = bed.mark();
    bed.press(KEY_ENTER);
    bed.logged_after(
        from,
        &[
            "the tasks' popover shows it",
            "count=7 rows=",
            "scope=hocus-site/all",
        ],
    )?;
    Ok(())
}

/// Spec §3.7: the palette's "Ajouter une tâche" opens the popover's
/// field, holding the keyboard, as `Super+T` does.
#[test]
fn the_palettes_add_a_task_opens_the_popovers_field() -> anyhow::Result<()> {
    const KEY_P: u32 = 25;
    let Some(mut bed) = Bed::start("palette-add", "1920x1080", WITH_TASKS, SEVEN)? else {
        return Ok(());
    };
    bed.group_after(0, &["more=+ 4 autres"])?;
    let from = bed.mark();
    chord(&mut bed.hp, &[common::KEY_LEFTMETA, KEY_P]);
    let opened = bed
        .hp
        .dispatch_until(WAIT, |hp| hp.actions_surfaces().len() == 1)?;
    anyhow::ensure!(opened, "no palette");
    bed.logged_after(from, &["query=\"\""])?;
    bed.type_text("ajouter une tache");
    bed.logged_after(from, &["query=\"ajouter une tache\""])?;
    bed.press(KEY_ENTER);
    bed.logged_after(from, &["the palette runs", "action=\"add-task\""])?;
    bed.logged_after(from, &["the field to add a task opens", "at=Popover"])?;
    bed.popover()?;
    let held = bed.hp.dispatch_until(WAIT, |hp| {
        hp.keyboard_layer().as_deref() == Some(hocus_link::POPOVER_NAMESPACE)
    })?;
    anyhow::ensure!(held, "no keyboard: {:?}", bed.hp.keyboard_layer());
    Ok(())
}

/// Spec §11 T2: a source without `delete` does not offer "Supprimer".
#[test]
fn a_source_without_delete_does_not_offer_it() -> anyhow::Result<()> {
    let fixture = dated().replace(
        "board = \"Sprint\"",
        "board = \"Sprint\"\ncannot = [\"delete\"]",
    );
    let Some(mut bed) = Bed::start("menu-no-delete", "1920x1080", WITH_TASKS, &fixture)? else {
        return Ok(());
    };
    bed.group_after(0, &["more=+ 4 autres"])?;
    bed.popover_by_keys()?;
    bed.ring_to("Box(t1)")?;
    let from = bed.mark();
    bed.with(KEY_LEFTSHIFT, KEY_F10);
    bed.logged_after(
        from,
        &[
            "the tasks' popover shows it",
            "menu=[Renommer, Échéance, Projet, Monter en haut]",
        ],
    )?;
    // `Suppr` does nothing either.
    bed.press(KEY_ESC);
    let from = bed.mark();
    bed.press(KEY_DELETE);
    wait(&mut bed.hp, Duration::from_millis(300))?;
    assert!(bed.lines_since(from, "a task deleted").is_empty());
    Ok(())
}

/// Spec §11 T2: "Fait · N" lists the done column's tasks; unticking one
/// puts it back among the open ones.
#[test]
fn done_lists_the_done_tasks_and_unticking_one_puts_it_back() -> anyhow::Result<()> {
    let Some(mut bed) = Bed::start("done", "1920x1080", WITH_TASKS, &dated())? else {
        return Ok(());
    };
    bed.group_after(0, &["more=+ 4 autres"])?;
    bed.popover_by_keys()?;
    bed.logged_after(0, &["the tasks' popover shows it", "done=Fait · 2/0"])?;
    bed.ring_to("tasks:Done\"")?;
    let from = bed.mark();
    bed.press(KEY_ENTER);
    bed.logged_after(from, &["the tasks' popover shows it", "done=Fait · 2/2"])?;
    bed.ring_to("Done(d1)")?;
    let from = bed.mark();
    bed.press(KEY_SPACE);
    bed.logged_after(from, &["a done task unticked", "d1"])?;
    let unticks = bed.changes(from, "Untick {", 1)?;
    assert_eq!(unticks.len(), 1, "{unticks:?}");
    bed.logged_after(from, &["the day holds", "«Fermer le sprint»"])?;
    bed.logged_after(from, &["the tasks' popover shows it", "done=Fait · 1/1"])?;
    Ok(())
}

/// Spec §3.5 and §10 2: a click on a title opens its detail (a second
/// closes it), a double click renames it in place; a right click opens
/// its menu.
#[test]
fn a_click_on_a_title_opens_its_detail_a_double_click_renames_a_right_click_its_menu()
-> anyhow::Result<()> {
    const BTN_RIGHT: u32 = 0x111;
    // No due dates: the lines' tops are read from their rows alone.
    let fixture = SEVEN.replace(
        "title = \"Écrire le ticket\"",
        "title = \"Écrire le ticket\"\ndescription = \"Le ticket du paiement\"",
    );
    let Some(mut bed) = Bed::start("detail", "1920x1080", WITH_TASKS, &fixture)? else {
        return Ok(());
    };
    bed.group_after(0, &["more=+ 4 autres"])?;
    let from = bed.mark();
    bed.click_item("TasksMore")?;
    let popover = bed.popover()?;
    let shows = bed.logged_after(from, &["the tasks' popover shows it", "list_at="])?;
    let (x, y) = list_at(&shows).ok_or_else(|| anyhow::anyhow!("no list: {shows}"))?;
    let tops = popover_tops(&shows);
    let left = f64::from(popover.x) + x + 80.0;
    let line = |i: usize| f64::from(popover.y) + y + tops[i] + 15.0;
    let from = bed.mark();
    bed.click((left, line(1)))?;
    bed.logged_after(from, &["a task's detail", "t2", "open=true"])?;
    bed.logged_after(from, &["the tasks' popover shows it", "detail=t2"])?;
    wait(&mut bed.hp, Duration::from_millis(450))?;
    let from = bed.mark();
    bed.click((left, line(1)))?;
    bed.logged_after(from, &["the tasks' popover shows it", "detail=none"])?;
    wait(&mut bed.hp, Duration::from_millis(450))?;
    // A right click: its menu.
    let from = bed.mark();
    common::point(&mut bed.hp, (left, line(0)))?;
    bed.hp.button(BTN_RIGHT, true);
    bed.hp.button(BTN_RIGHT, false);
    bed.logged_after(from, &["a task's menu opens", "t1"])?;
    bed.logged_after(from, &["the tasks' popover shows it", "menu=[Renommer"])?;
    bed.press(KEY_ESC);
    bed.logged_after(from, &["the tasks' popover shows it", "menu=none"])?;
    // A double click: renamed in place.
    let from = bed.mark();
    common::point(&mut bed.hp, (left, line(2)))?;
    for _ in 0..2 {
        bed.hp.button(BTN_LEFT, true);
        bed.hp.button(BTN_LEFT, false);
    }
    bed.logged_after(from, &["a task is renamed in its line", "t3"])?;
    bed.logged_after(from, &["the tasks show", "Popover «Mettre à jour"])?;
    Ok(())
}

/// A right click on a line of the bar's group opens the tasks' popover
/// with that line's menu open, which acts there (spec §3.1).
#[test]
fn a_right_click_in_the_bars_group_opens_the_lines_menu() -> anyhow::Result<()> {
    const BTN_RIGHT: u32 = 0x111;
    let Some(mut bed) = Bed::start("group-menu", "1920x1080", WITH_TASKS, SEVEN)? else {
        return Ok(());
    };
    bed.group_after(0, &["more=+ 4 autres"])?;
    let (x, y) = bed.item("Task(1)")?;
    let from = bed.mark();
    common::point(&mut bed.hp, (x + 80.0, y))?;
    bed.hp.button(BTN_RIGHT, true);
    bed.hp.button(BTN_RIGHT, false);
    bed.logged_after(from, &["a task's menu opens from the bar", "t2"])?;
    bed.popover()?;
    bed.logged_after(from, &["the tasks' popover shows it", "menu=[Renommer"])?;
    // Its first entry by the keys: renamed in the popover's line.
    bed.press(KEY_DOWN);
    bed.press(KEY_ENTER);
    bed.logged_after(from, &["a task is renamed in its line", "t2"])?;
    Ok(())
}

/// Spec §11 T2: `Super+T` opens the tasks' popover, its field holding the
/// keyboard; "… demain" typed at its end is recognised as it is typed and
/// adds the task without it, due tomorrow; `Ctrl+Z` once keeps the words
/// as words; `Esc` gives the keyboard back, the popover gone.
#[test]
fn super_t_opens_the_field_and_a_day_typed_at_its_end_is_the_due_date() -> anyhow::Result<()> {
    const KEY_T: u32 = 20;
    let Some(mut bed) = Bed::start("capture", "1920x1080", WITH_TASKS, SEVEN)? else {
        return Ok(());
    };
    bed.group_after(0, &["more=+ 4 autres"])?;
    let from = bed.mark();
    chord(&mut bed.hp, &[common::KEY_LEFTMETA, KEY_T]);
    bed.logged_after(from, &["the field to add a task opens", "at=Popover"])?;
    bed.popover()?;
    let held = bed.hp.dispatch_until(WAIT, |hp| {
        hp.keyboard_layer().as_deref() == Some(hocus_link::POPOVER_NAMESPACE)
    })?;
    anyhow::ensure!(held, "no keyboard: {:?}", bed.hp.keyboard_layer());
    bed.type_text("appeler sam demain");
    bed.logged_after(
        from,
        &[
            "the tasks show",
            "«appeler sam demain» focused=true due=«demain»",
        ],
    )?;
    bed.press(KEY_ENTER);
    bed.logged_after(from, &["a task added, due", "title=\"appeler sam\""])?;
    bed.logged_after(
        from,
        &[
            "the tasks' popover shows it",
            "« appeler sam »",
            "titles=[1 (demain)",
        ],
    )?;
    // `Ctrl+Z` once: "demain" stays in the title.
    let from = bed.mark();
    chord(&mut bed.hp, &[common::KEY_LEFTMETA, KEY_T]);
    bed.logged_after(from, &["the field to add a task opens", "at=Popover"])?;
    bed.type_text("lire demain");
    bed.logged_after(
        from,
        &["the tasks show", "«lire demain» focused=true due=«demain»"],
    )?;
    let typed = bed.mark();
    bed.with(KEY_LEFTCTRL, KEY_Z);
    bed.logged_after(typed, &["the due date's words in the field kept as words"])?;
    let line = bed.logged_after(typed, &["the tasks show", "«lire demain» focused=true"])?;
    anyhow::ensure!(!line.contains("due="), "still recognised: {line}");
    bed.press(KEY_ENTER);
    bed.logged_after(typed, &["a task added", "title=\"lire demain\""])?;
    // `Esc` in the field: the keyboard back, the popover closed.
    let from = bed.mark();
    chord(&mut bed.hp, &[common::KEY_LEFTMETA, KEY_T]);
    bed.logged_after(from, &["the field to add a task opens", "at=Popover"])?;
    bed.press(KEY_ESC);
    bed.logged_after(from, &["the field to add a task closes", "Escape"])?;
    bed.closed()?;
    Ok(())
}

/// Spec §3.5: a detail shows 3 rows of its description, then "Plus",
/// which shows the rest; its links are buttons of the ring.
#[test]
fn a_details_description_shows_3_rows_then_more_its_links_buttons() -> anyhow::Result<()> {
    let fixture = SEVEN.replace(
        "title = \"Écrire le ticket\"",
        "title = \"Écrire le ticket\"\n\
         description = \"Voir https://example.org/spec avant.\\nDeux\\nTrois\\nQuatre\"",
    );
    let Some(mut bed) = Bed::start("detail-more", "1920x1080", WITH_TASKS, &fixture)? else {
        return Ok(());
    };
    bed.group_after(0, &["more=+ 4 autres"])?;
    bed.popover_by_keys()?;
    bed.ring_to("Title(t2)")?;
    let from = bed.mark();
    bed.press(KEY_ENTER);
    bed.logged_after(
        from,
        &[
            "the tasks' popover shows it",
            "detail=t2[Voir <https://example.org/spec> avant. | Deux | Trois | Plus]",
        ],
    )?;
    bed.ring_to("tasks:Link(0)")?;
    bed.ring_to("tasks:More")?;
    let from = bed.mark();
    bed.press(KEY_ENTER);
    bed.logged_after(from, &["a task's detail shows its whole description"])?;
    bed.logged_after(from, &["the tasks' popover shows it", "| Trois | Quatre]"])?;
    Ok(())
}

/// Spec #1003 §4.2 and §11 T3 (#1016): a task an agent works on wears
/// the agent's panda in its state, "Claude · au travail", in the group
/// and in the popover; it follows the agent's state; a click on it goes
/// to the agent's window. With `HOCUS_SHOTS`, `agent-panda-bar.png` and
/// `agent-panda-popover.png`.
#[test]
fn a_task_an_agent_works_on_wears_its_panda_in_its_state() -> anyhow::Result<()> {
    use crate::task_agents::{agent_with_window, hocus, working};
    let Some(mut bed) = Bed::start("agent-panda", "1920x1080", WITH_TASKS, SEVEN)? else {
        return Ok(());
    };
    bed.group_after(0, &["form=full", "more=+ 4 autres"])?;
    let (_, _terminal) = common::open_showing(
        &mut bed.hp,
        "test.terminal",
        common::Shows::Listening {
            app_id: "test.terminal",
            size: (640, 320),
        },
    )?;
    working(&bed.hp)?;
    let agent = agent_with_window(&mut bed.hp)?;
    // Nothing linked: no panda.
    let line = bed.group_after(0, &["titles=["])?;
    assert!(!line.contains('<'), "{line}");

    let from = bed.mark();
    bed.hp.give_task(agent, "t1", "Relire la spec task id: t1");
    bed.group_after(from, &["titles=[1 <Claude · au travail>,"])?;
    let item = format!("TaskAgent({agent})");
    bed.item(&item)?;
    bed.shot("bar")?;

    // Its state follows the agent's.
    let from = bed.mark();
    let asks = serde_json::json!({ "session_id": "s1", "cwd": "/home/alex/site",
        "hook_event_name": "PermissionRequest", "tool_name": "Bash",
        "tool_input": { "command": "ls" } });
    hocus(&bed.hp, &["agent-hook", "claude-code"], &asks.to_string())?;
    bed.group_after(from, &["titles=[1 <Claude · t'attend>,"])?;

    // The popover's line, on the row under its title.
    let from = bed.mark();
    bed.click_item("TasksMore")?;
    bed.popover()?;
    bed.logged_after(
        from,
        &[
            "the tasks' popover shows it",
            "titles=[1 <Claude · t'attend>,",
        ],
    )?;
    bed.hp.pointer_move(400.0, 300.0);
    bed.shot_in("popover", (560, 900))?;
    bed.click((400.0, 300.0))?;
    bed.closed()?;

    // A click on it goes to the agent's window: its rim pulses.
    anyhow::ensure!(bed.hp.pulse("test.terminal").is_none(), "a pulse already");
    bed.click_item(&item)?;
    let gone = bed
        .hp
        .dispatch_until(WAIT, |hp| hp.pulse("test.terminal").is_some())?;
    anyhow::ensure!(gone, "the panda did not go to the agent's window");
    Ok(())
}

impl Bed {
    /// The card of the project on desktop `desktop` (from 0) of the first
    /// screen, opened from its name in the overview, once it says all of
    /// `holds`.
    fn project_card(&mut self, desktop: usize, holds: &[&str]) -> anyhow::Result<String> {
        const KEY_W: u32 = 17;
        let from = self.mark();
        chord(&mut self.hp, &[common::KEY_LEFTMETA, KEY_W]);
        let named = self.hp.dispatch_until(WAIT, |hp| {
            hp.overview_project_name("HEADLESS-1", desktop).is_some()
        })?;
        anyhow::ensure!(named, "no project's name in the overview");
        common::at_rest(&mut self.hp)?;
        let name = self
            .hp
            .overview_project_name("HEADLESS-1", desktop)
            .ok_or_else(|| anyhow::anyhow!("no name"))?;
        self.click(name)?;
        let mut all = vec!["the project's card shows it"];
        all.extend_from_slice(holds);
        self.logged_after(from, &all)
    }

    /// Where the kit's control `id` of the project's card is on the
    /// screen (its middle), as the shell's log last placed it, once the
    /// card is drawn.
    fn card_control(&mut self, id: &str) -> anyhow::Result<(f64, f64)> {
        let log = self.log.clone();
        let key = format!("\"{id}\"");
        let place = |text: &str| -> Option<(f64, f64)> {
            let line = text
                .lines()
                .rev()
                .find(|l| l.contains(" shows {") && l.contains(&key))?;
            let at = line.find(" shows {")? + " shows ".len();
            let value: serde_json::Value = serde_json::from_str(&line[at..]).ok()?;
            let r = value.get(id)?.get("at")?;
            let n = |i: usize| r.get(i).and_then(serde_json::Value::as_f64);
            Some((n(0)? + n(2)? / 2.0, n(1)? + n(3)? / 2.0))
        };
        let found = self.hp.dispatch_until(WAIT, |hp| {
            place(&plain(&log)).is_some()
                && !hp
                    .drawn_layers(hocus_link::PROJECT_CARD_NAMESPACE)
                    .is_empty()
        })?;
        anyhow::ensure!(found, "no {id} on the card");
        common::at_rest(&mut self.hp)?;
        let (x, y) = place(&plain(&log)).unwrap_or_default();
        let card = self.hp.drawn_layers(hocus_link::PROJECT_CARD_NAMESPACE)[0].1;
        Ok((f64::from(card.x) + x, f64::from(card.y) + y))
    }

    /// With `HOCUS_SHOTS` naming a folder: the project's card, 20 px
    /// around it, saved there as `NAME-what.png`.
    fn shot_card(&mut self, what: &str) -> anyhow::Result<()> {
        let Some(folder) = std::env::var_os("HOCUS_SHOTS") else {
            return Ok(());
        };
        common::at_rest(&mut self.hp)?;
        let card = self.hp.drawn_layers(hocus_link::PROJECT_CARD_NAMESPACE)[0].1;
        let (width, height, bytes) = self.hp.screenshot(0)?;
        let x0 = (card.x - 20).max(0);
        let y0 = (card.y - 20).max(0);
        let w = (card.width + 40).min(width - x0);
        let h = (card.height + 40).min(height - y0);
        let mut image = image::RgbaImage::new(w as u32, h as u32);
        for y in 0..h {
            for x in 0..w {
                let at = usize::try_from((y0 + y) * width + x0 + x)? * 4;
                let p = &bytes[at..at + 4];
                image.put_pixel(x as u32, y as u32, image::Rgba([p[2], p[1], p[0], 255]));
            }
        }
        let path = Path::new(&folder).join(format!("{}-{what}.png", self.name));
        image.save(&path)?;
        eprintln!("{}", path.display());
        Ok(())
    }
}

/// #1016 (spec #1003 §4.2): a project's card lists "TÂCHES · N", its
/// tasks not ticked, the "En cours" column's first, then the user's
/// order; four, then "2 de plus", which shows them all and says "Moins";
/// a title opens the tasks' popover on that task, its detail open.
#[test]
fn a_projects_card_lists_its_tasks_four_then_more_a_title_opens_it() -> anyhow::Result<()> {
    let local = r#"{"todo": [
        {"id": "a", "title": "Un", "due": null, "position": 0.0, "labels": ["hocus-site"]},
        {"id": "b", "title": "Deux", "due": null, "position": 1.0},
        {"id": "c", "title": "Trois", "due": null, "position": 2.0, "labels": ["Hocus-Site"]},
        {"id": "d", "title": "Quatre", "due": null, "position": 3.0, "labels": ["hocus-site"]},
        {"id": "e", "title": "Cinq", "due": null, "position": 4.0, "labels": ["hocus-site"]},
        {"id": "f", "title": "Six", "due": null, "position": 5.0, "labels": ["hocus-site"]}
    ], "doing": [
        {"id": "g", "title": "Sept", "due": null, "position": 0.0, "labels": ["hocus-site"]}
    ], "done": [
        {"id": "h", "title": "Huit", "due": null, "position": 0.0, "labels": ["hocus-site"]}
    ]}"#;
    let Some(mut bed) = Bed::start_with("card-tasks", "1920x1080", "", "", Some(local))? else {
        return Ok(());
    };
    bed.group_after(0, &["more=+ 4 autres"])?;
    let folder = bed._dir.path().join("hocus-site");
    common::make_project(&mut bed.hp, &folder, "hocus-site")?;
    bed.group_after(0, &["more=+ 3 autres"])?;
    bed.project_card(
        0,
        &[r#"tasks="TÂCHES · 6" ["Sept", "Un", "Trois", "Quatre"] more=Some("2 de plus")"#],
    )?;
    // "2 de plus": all six, "Moins".
    let more = bed.card_control("project:TasksMore")?;
    let from = bed.mark();
    bed.click(more)?;
    bed.logged_after(
        from,
        &[
            "the project's card shows it",
            r#"tasks="TÂCHES · 6" ["Sept", "Un", "Trois", "Quatre", "Cinq", "Six"] more=Some("Moins")"#,
        ],
    )?;
    // A title: the popover, on that task's detail.
    let title = bed.card_control("project:Task(c)")?;
    let from = bed.mark();
    bed.click(title)?;
    bed.logged_after(from, &["the project's card closes"])?;
    bed.logged_after(
        from,
        &[
            "the tasks' popover shows it",
            "detail=c[",
            "scope=hocus-site/here",
        ],
    )?;
    Ok(())
}

/// #1016 (spec #1003 §4.2): on a project's card, a task an agent works
/// on wears its panda and "Claude · au travail"; a click on the panda
/// goes to the agent's window. With `HOCUS_SHOTS`,
/// `card-agent-task-card.png`.
#[test]
fn a_projects_card_task_wears_its_agents_panda_which_goes_to_it() -> anyhow::Result<()> {
    use crate::task_agents::{agent_with_window, working};
    let fixture = SEVEN
        .replace(
            "title = \"Relire la spec\"",
            "title = \"Relire la spec\"\nlabels = [\"hocus-site\"]",
        )
        .replace(
            "title = \"Mettre à jour le changelog et la documentation du paiement\"",
            "title = \"Mettre à jour le changelog et la documentation du paiement\"\n\
             labels = [\"hocus-site\"]",
        );
    let Some(mut bed) = Bed::start("card-agent-task", "1920x1080", WITH_TASKS, &fixture)? else {
        return Ok(());
    };
    bed.group_after(0, &["more=+ 4 autres"])?;
    let folder = bed._dir.path().join("hocus-site");
    common::make_project(&mut bed.hp, &folder, "hocus-site")?;
    let (_, _terminal) = common::open_showing(
        &mut bed.hp,
        "test.terminal",
        common::Shows::Listening {
            app_id: "test.terminal",
            size: (640, 320),
        },
    )?;
    working(&bed.hp)?;
    let agent = agent_with_window(&mut bed.hp)?;
    let from = bed.mark();
    bed.hp.give_task(agent, "t1", "Relire la spec task id: t1");
    bed.group_after(from, &["titles=[1 <Claude · au travail>,"])?;
    bed.project_card(
        0,
        &[
            r#"tasks="TÂCHES · 2" ["Relire la spec <Claude · au travail>", "Mettre à jour"#,
            "more=None",
        ],
    )?;
    let panda = bed.card_control("project:TaskAgent(t1)")?;
    bed.shot_card("card")?;
    anyhow::ensure!(bed.hp.pulse("test.terminal").is_none(), "a pulse already");
    let from = bed.mark();
    bed.click(panda)?;
    bed.logged_after(from, &["the card's task goes to its agent"])?;
    let gone = bed
        .hp
        .dispatch_until(WAIT, |hp| hp.pulse("test.terminal").is_some())?;
    anyhow::ensure!(gone, "the panda did not go to the agent's window");
    Ok(())
}
