//! The lock screen (7.1, issue #412, docs/design/lock.md): one test per
//! point of the approved spec, the session locked with
//! [`Headless::lock`] as `Super+L` and the idle will, the password
//! checked by the tests' own authenticator (`Authenticator::test`, built
//! for these tests only: never PAM, never anyone's password).
//!
//! Without the shell, a locked screen is black: what is checked there is
//! what the compositor guarantees alone (nothing drawn, no input to any
//! client, captures of the lock). With the real shell (from beside the
//! test, drawing on the CPU), what it draws, as it logs it: the form on
//! the primary screen, the clock alone on the others, Caps Lock, the
//! wrong password, the wait, its crash, the unlock, and nothing drawn at
//! rest but the minute.
//!
//! Pixman here, so the shell draws on the CPU: nothing draws on a GPU.

use crate::common;

use std::{
    path::{Path, PathBuf},
    sync::mpsc,
    time::{Duration, Instant},
};

use anyhow::Context;
use common::{
    BTN_LEFT, ClientHandle, Event, KEY_1, KEY_2, KEY_ESC, KEY_LEFTALT, KEY_LEFTMETA, KEY_LEFTSHIFT,
    KEY_TAB, Pointed, Shows, WAIT, WINDOW_COLOUR, chord, open_showing, open_with, shell_program,
    wait,
};
use hocus_compositor::{
    Authenticator, Config, Headless, HeadlessConfig, LockState, OutputSpec, RendererChoice,
};
use hocus_link::{LockFocus, LockPhase};

const KEY_ENTER: u32 = 28;
const KEY_CAPSLOCK: u32 = 58;
const KEY_PRINT: u32 = 99;
const KEY_SPACE: u32 = 57;
const KEY_RETURN: u32 = KEY_ENTER;
/// The tests' password, and a wrong one.
const RIGHT: &str = "panda";
const WRONG: &str = "koala";

/// A US keyboard's lower-case letters, by their evdev codes.
fn letter(c: char) -> u32 {
    match c {
        'a' => 30,
        'b' => 48,
        'd' => 32,
        'k' => 37,
        'l' => 38,
        'n' => 49,
        'o' => 24,
        'p' => 25,
        'x' => 45,
        other => panic!("no key for {other:?} here"),
    }
}

fn type_text(hp: &mut Headless, text: &str) {
    for c in text.chars() {
        chord(hp, &[letter(c)]);
    }
}

/// A compositor alone (no shell) with the tests' authenticator, its
/// pictures in `dir`.
fn alone(outputs: &[&str], dir: &Path) -> anyhow::Result<Headless> {
    let mut config = Config::default();
    config.keyboard.layouts = vec!["us".to_owned()];
    config.plain_background = true;
    config.lock_auth = Authenticator::test(RIGHT);
    config.pictures = Some(dir.join("Pictures"));
    let outputs = outputs
        .iter()
        .map(|o| o.parse())
        .collect::<Result<Vec<OutputSpec>, _>>()?;
    let mut hp = Headless::start_with(
        HeadlessConfig {
            outputs,
            renderer: RendererChoice::Pixman,
            ..HeadlessConfig::default()
        },
        config,
    )?;
    let drawn = hp.dispatch_until(WAIT, |hp| hp.frames() > 0)?;
    anyhow::ensure!(drawn, "nothing drawn");
    Ok(hp)
}

/// Whether output `index`'s screen shows a pixel of `rgb`.
fn shows(hp: &mut Headless, index: usize, rgb: [u8; 3]) -> anyhow::Result<bool> {
    let (_, _, px) = hp.screenshot(index)?;
    Ok(px
        .as_chunks::<4>()
        .0
        .iter()
        .any(|p| [p[2], p[1], p[0]] == rgb))
}

/// Whether output `index`'s screen is black throughout, but for the
/// cursor (the compositor draws it, 64 px around the pointer at most).
fn black(hp: &mut Headless, index: usize) -> anyhow::Result<bool> {
    let origin = hp
        .outputs()
        .get(index)
        .map(|(_, r)| (r.x, r.y))
        .unwrap_or((0, 0));
    let (px, py) = hp.pointer();
    let (cx, cy) = (px as i32 - origin.0, py as i32 - origin.1);
    let (width, _, pixels) = hp.screenshot(index)?;
    Ok(pixels.as_chunks::<4>().0.iter().enumerate().all(|(i, p)| {
        let (x, y) = (i as i32 % width, i as i32 / width);
        let cursor = (cx - 8..cx + 64).contains(&x) && (cy - 8..cy + 64).contains(&y);
        cursor || p[..3] == [0, 0, 0]
    }))
}

/// The lock's plain dark (`lock/draw.rs`), before its picture.
const PLAIN_RGB: [u8; 3] = [14, 15, 18];

/// Waits until output `index` shows the lock's background as `wanted`
/// has it: what it shows then, or at the end of the wait. Read on its
/// left, halfway down: clear of the clock, the form and the pandas, and
/// of the screen's rounded corners, black. An error once the screen is
/// off (7.2: 30 s after the lock): its scene is empty, the compositor's
/// clear colour, the very plain dark the lock shows before its picture
/// (#1035).
fn background_until(
    hp: &mut Headless,
    index: usize,
    wanted: impl Fn([u8; 3]) -> bool,
) -> anyhow::Result<[u8; 3]> {
    let name = hp.outputs().get(index).context("no such screen")?.0.clone();
    let since = Instant::now();
    loop {
        anyhow::ensure!(
            hp.screens_on().contains(&name),
            "{name} is off: what it shows is no longer the lock"
        );
        let (width, height, px) = hp.screenshot(index)?;
        let at = usize::try_from((height / 2) * width + width / 8)? * 4;
        let rgb = px
            .get(at..at + 3)
            .map(|p| [p[2], p[1], p[0]])
            .context("no pixel")?;
        if wanted(rgb) || since.elapsed() > WAIT {
            return Ok(rgb);
        }
        wait(hp, Duration::from_millis(50))?;
    }
}

const WINDOW_RGB: [u8; 3] = [
    (WINDOW_COLOUR >> 16) as u8,
    (WINDOW_COLOUR >> 8) as u8,
    WINDOW_COLOUR as u8,
];

/// The keys a typing client got until `code`'s press came.
fn keys_until(
    hp: &mut Headless,
    events: &mpsc::Receiver<Event>,
    code: u32,
) -> anyhow::Result<Vec<(u32, bool)>> {
    let mut seen = Vec::new();
    let came = hp.dispatch_until(WAIT, |_| {
        while let Ok(event) = events.try_recv() {
            if let Event::Key(k, pressed) = event {
                seen.push((k, pressed));
            }
        }
        seen.contains(&(code, true))
    })?;
    anyhow::ensure!(came, "key {code} never came: {seen:?}");
    Ok(seen)
}

/// What a pointing client's pointer got until `last` came.
fn pointed_until(
    hp: &mut Headless,
    client: &ClientHandle,
    last: Pointed,
) -> anyhow::Result<Vec<Pointed>> {
    let mut seen = Vec::new();
    let came = hp.dispatch_until(WAIT, |_| {
        while let Ok(event) = client.events.try_recv() {
            if let Event::Pointer(p) = event {
                seen.push(p);
            }
        }
        seen.last() == Some(&last)
    })?;
    anyhow::ensure!(came, "{last:?} never came: {seen:?}");
    Ok(seen)
}

/// Types the password and `Enter`, then waits for the lock to open.
fn unlock(hp: &mut Headless) -> anyhow::Result<()> {
    type_text(hp, RIGHT);
    chord(hp, &[KEY_ENTER]);
    let open = hp.dispatch_until(WAIT, |hp| hp.lock_state() == LockState::Unlocked)?;
    anyhow::ensure!(open, "the lock did not open: {:?}", hp.lock_shown());
    Ok(())
}

/// Waits until the lock says `phase`.
fn phase(hp: &mut Headless, phase: LockPhase) -> anyhow::Result<()> {
    let came = hp.dispatch_until(WAIT, |hp| hp.lock_shown().is_some_and(|s| s.phase == phase))?;
    anyhow::ensure!(came, "never {phase:?}: {:?}", hp.lock_shown());
    Ok(())
}

// --- With the real shell ---------------------------------------------------------

/// The real shell, away from the machine's services, its log in `log`.
struct Bed {
    hp: Headless,
    _dir: tempfile::TempDir,
    log: PathBuf,
}

impl Bed {
    fn start(outputs: &[&str], clock_at: Option<&str>) -> anyhow::Result<Option<Self>> {
        Self::start_with(outputs, clock_at, &["us"])
    }

    /// The same, with the keyboard's `layouts`.
    fn start_with(
        outputs: &[&str],
        clock_at: Option<&str>,
        layouts: &[&str],
    ) -> anyhow::Result<Option<Self>> {
        Self::start_configured(outputs, clock_at, layouts, |_| {})
    }

    /// The same, the compositor's configuration then changed by `more`.
    fn start_configured(
        outputs: &[&str],
        clock_at: Option<&str>,
        layouts: &[&str],
        more: impl FnOnce(&mut Config),
    ) -> anyhow::Result<Option<Self>> {
        let shell = shell_program();
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        for sub in ["home", "config", "cache", "state", "data"] {
            std::fs::create_dir_all(root.join(sub))?;
        }
        let log = root.join("shell.log");
        let at = |sub: &str| root.join(sub).display().to_string();
        let mut env = vec![
            ("LC_ALL", "fr_FR.UTF-8".to_owned()),
            ("LANG", "fr_FR.UTF-8".to_owned()),
            ("HOME", at("home")),
            ("XDG_CONFIG_HOME", at("config")),
            ("XDG_CACHE_HOME", at("cache")),
            ("XDG_STATE_HOME", at("state")),
            ("XDG_DATA_HOME", at("data")),
            ("HOCUS_USER_NAME", "Alex".to_owned()),
            ("RUST_LOG", "warn,hocuspanda_shell=debug".to_owned()),
        ];
        if let Some(at) = clock_at {
            env.push(("HOCUS_CLOCK_AT", at.to_owned()));
        }
        let script = common::shell_script(root, &shell, &env)?;
        // Its log beside it.
        let text = std::fs::read_to_string(&script)?;
        let text = text.replace("\"$@\"\n", &format!("\"$@\" 2>>'{}'\n", log.display()));
        std::fs::write(&script, text)?;
        let mut config = Config::default();
        config.keyboard.layouts = layouts.iter().map(|l| (*l).to_owned()).collect();
        config.lock_auth = Authenticator::test(RIGHT);
        more(&mut config);
        let outputs = outputs
            .iter()
            .map(|o| o.parse())
            .collect::<Result<Vec<OutputSpec>, _>>()?;
        let hp = Headless::start_with_shell(
            HeadlessConfig {
                outputs,
                renderer: RendererChoice::Pixman,
                ..HeadlessConfig::default()
            },
            config,
            Some(script),
        )?;
        let mut bed = Self { hp, _dir: dir, log };
        let up = bed
            .hp
            .dispatch_until(Duration::from_secs(20), |hp| hp.levels_commits() > 0)?;
        anyhow::ensure!(up, "no bar");
        Ok(Some(bed))
    }

    fn plain(&self) -> String {
        String::from_utf8_lossy(&std::fs::read(&self.log).unwrap_or_default())
            .chars()
            .filter(|c| *c != '\u{1b}')
            .collect()
    }

    fn mark(&self) -> usize {
        self.plain().len()
    }

    /// Waits for a line of the shell's log after `from` holding every one
    /// of `texts`.
    fn logged_after(&mut self, from: usize, texts: &[&str]) -> anyhow::Result<String> {
        let log = self.log.clone();
        let read = |log: &Path| {
            String::from_utf8_lossy(&std::fs::read(log).unwrap_or_default())
                .chars()
                .filter(|c| *c != '\u{1b}')
                .collect::<String>()
        };
        let found = |all: &str| {
            all.get(from..)
                .unwrap_or_default()
                .lines()
                .find(|l| texts.iter().all(|t| l.contains(t)))
                .map(str::to_owned)
        };
        let done = self
            .hp
            .dispatch_until(WAIT, |_| found(&read(&log)).is_some())?;
        anyhow::ensure!(
            done,
            "the shell never logged {texts:?}; it said:\n{}",
            read(&log).get(from..).unwrap_or_default()
        );
        found(&read(&log)).context("gone")
    }

    /// Locks, and waits until the shell's lock shows on every screen.
    fn lock(&mut self) -> anyhow::Result<()> {
        let screens = self.hp.outputs().len();
        let from = self.mark();
        self.hp.lock();
        let shown = self
            .hp
            .dispatch_until(WAIT, |hp| hp.lock_drawn_on().len() == screens)?;
        anyhow::ensure!(shown, "the shell's lock never showed");
        self.logged_after(from, &["the lock is drawn"])?;
        common::at_rest(&mut self.hp)
    }

    fn typing(&mut self) -> anyhow::Result<ClientHandle> {
        let app_id = "test.typing";
        let (_, client) = open_showing(
            &mut self.hp,
            app_id,
            Shows::Typing {
                app_id,
                size: (800, 600),
            },
        )?;
        Ok(client)
    }
}

// --- The tests ---------------------------------------------------------------------

/// Locked, no window is drawn, not even under the lock, nor a client's
/// surface claiming to be a lock; no key, click or motion reaches a
/// client; the desktop's shortcuts do nothing. Unlocked, they do again.
#[test]
fn locked_no_window_is_drawn_and_no_input_reaches_a_client() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let mut hp = alone(&["1920x1080"], dir.path())?;
    let pointing_id = "test.pointing";
    let (rect, pointing) = open_showing(
        &mut hp,
        pointing_id,
        Shows::Pointing {
            app_id: pointing_id,
            size: (600, 400),
        },
    )?;
    // Opened last, it has the keyboard.
    let typing_id = "test.typing";
    let (_, typing) = open_showing(
        &mut hp,
        typing_id,
        Shows::Typing {
            app_id: typing_id,
            size: (500, 300),
        },
    )?;
    // A client's own surface in the lock's namespace: never the lock.
    let fake = common::client(
        hp.socket(),
        Some(Shows::Layer {
            namespace: hocus_link::LOCK_NAMESPACE,
            size: (300, 300),
            margin: (0, 0),
            colour: 0xff00_ff00,
        }),
    )?;
    common::at_rest(&mut hp)?;
    assert!(shows(&mut hp, 0, WINDOW_RGB)?, "the windows show before");
    // Over the pointing window, clear of the typing one.
    let (x, y) = (f64::from(rect.x + 20), f64::from(rect.y + rect.height - 20));
    hp.pointer_move(x, y);
    pointed_until(&mut hp, &pointing, Pointed::Enter)?;

    hp.lock();
    assert!(hp.state().locked(), "locked at once");
    pointed_until(&mut hp, &pointing, Pointed::Leave)?;
    common::at_rest(&mut hp)?;
    assert!(black(&mut hp, 0)?, "only black: no window, no fake lock");
    assert!(
        hp.windows().iter().all(|w| !w.keyboard),
        "nobody has the keyboard"
    );
    // Keys, the pointer and its buttons reach nobody.
    chord(&mut hp, &[letter('x')]);
    hp.pointer_move(x + 5.0, y - 5.0);
    hp.button(BTN_LEFT, true);
    hp.button(BTN_LEFT, false);
    assert_eq!(hp.pointer_window(), None);
    // The desktop's shortcuts: Alt+Tab, Super+Space, Print, Super+Return.
    chord(&mut hp, &[KEY_LEFTALT, KEY_TAB]);
    assert!(hp.switcher().is_none(), "no Alt+Tab");
    chord(&mut hp, &[KEY_LEFTMETA, KEY_SPACE]);
    chord(&mut hp, &[KEY_PRINT]);
    assert_eq!(hp.capture(), hocus_compositor::CaptureShown::Closed);
    chord(&mut hp, &[KEY_LEFTMETA, KEY_RETURN]);
    assert!(hp.state().locked());
    // The x went into the lock's own field; locking again keeps it.
    hp.lock();
    assert_eq!(hp.lock_typed(), Some(1));
    chord(&mut hp, &[KEY_ESC]);
    assert_eq!(hp.lock_typed(), Some(0), "Esc empties the field");
    assert!(black(&mut hp, 0)?);

    unlock(&mut hp)?;
    common::at_rest(&mut hp)?;
    assert!(shows(&mut hp, 0, WINDOW_RGB)?, "the windows show again");
    // The typing window has the keyboard again: its next key is the first
    // it gets since the lock.
    chord(&mut hp, &[letter('b')]);
    let keys = keys_until(&mut hp, &typing.events, letter('b'))?;
    for c in "xpanda".chars() {
        assert!(
            !keys.contains(&(letter(c), true)),
            "{c} reached the window: {keys:?}"
        );
    }
    assert!(!keys.contains(&(KEY_ESC, true)) && !keys.contains(&(KEY_ENTER, true)));
    hp.pointer_move(x + 2.0, y);
    let seen = pointed_until(&mut hp, &pointing, Pointed::Motion)?;
    assert!(
        !seen.contains(&Pointed::Press),
        "no press while locked: {seen:?}"
    );
    drop(fake);
    Ok(())
}

/// A capture taken as the session locks, of the screen or of a window,
/// shows the lock (black without the shell), never the desktop; while
/// locked, `Print` takes none.
#[test]
fn a_capture_while_locked_shows_no_desktop() -> anyhow::Result<()> {
    for window in [false, true] {
        let dir = tempfile::tempdir()?;
        let mut hp = alone(&["1280x720"], dir.path())?;
        let app_id = "test.window";
        let (_, client) = open_showing(
            &mut hp,
            app_id,
            Shows::Window {
                app_id,
                size: (600, 400),
                popup: false,
            },
        )?;
        common::at_rest(&mut hp)?;
        hp.pointer_move(200.0, 200.0);
        // Asked, then locked before it is drawn.
        let modifier = if window { KEY_LEFTALT } else { KEY_LEFTSHIFT };
        chord(&mut hp, &[modifier, KEY_PRINT]);
        hp.lock();
        let taken = hp.dispatch_until(WAIT, |hp| hp.captures().0 >= 1)?;
        anyhow::ensure!(taken, "no capture made");
        let file = hp.captures().1.context("no file")?;
        let image = image::open(&file)?.to_rgba8();
        assert!(
            image.pixels().all(|p| p.0[..3] == [0, 0, 0]),
            "the capture shows something else than the black lock (window: {window})"
        );
        // Locked, `Print` and its siblings take nothing.
        chord(&mut hp, &[KEY_LEFTSHIFT, KEY_PRINT]);
        chord(&mut hp, &[KEY_PRINT]);
        wait(&mut hp, Duration::from_millis(300))?;
        assert_eq!(hp.captures().0, 1, "no capture while locked");
        drop(client);
    }
    Ok(())
}

/// A wrong password: checked off the loop, the field empty again, shaken
/// (on a GPU), its border and its line say so; typing again brings the
/// field back. The right one opens the lock. No key reaches the window.
#[test]
fn a_wrong_password_then_the_right_one() -> anyhow::Result<()> {
    let Some(mut bed) = Bed::start(&["1920x1080"], None)? else {
        return Ok(());
    };
    let typing = bed.typing()?;
    bed.lock()?;
    let from = bed.mark();
    type_text(&mut bed.hp, WRONG);
    assert_eq!(bed.hp.lock_typed(), Some(5));
    bed.logged_after(from, &["the lock is drawn", "Typing", "chars: 5"])?;
    let from = bed.mark();
    chord(&mut bed.hp, &[KEY_ENTER]);
    phase(&mut bed.hp, LockPhase::Wrong)?;
    let shown = bed.hp.lock_shown().context("no lock")?;
    assert_eq!((shown.chars, shown.shake), (0, 1), "emptied, shaken once");
    assert_eq!(bed.hp.lock_typed(), Some(0));
    bed.logged_after(from, &["the lock is drawn", "Wrong", "chars: 0"])?;
    assert_eq!(bed.hp.lock_checks(), 1);
    // Typing again: the field again.
    type_text(&mut bed.hp, "p");
    phase(&mut bed.hp, LockPhase::Typing)?;
    chord(&mut bed.hp, &[14]);
    phase(&mut bed.hp, LockPhase::Idle)?;
    unlock(&mut bed.hp)?;
    assert_eq!(bed.hp.lock_checks(), 2);
    // The window's first key since: the one after the unlock.
    chord(&mut bed.hp, &[letter('b')]);
    let keys = keys_until(&mut bed.hp, &typing.events, letter('b'))?;
    for c in "koalapnd".chars() {
        assert!(
            !keys.contains(&(letter(c), true)),
            "{c} reached the window: {keys:?}"
        );
    }
    Ok(())
}

/// Caps Lock: on as it locks, the lock says so at once; switched as the
/// user types, at once too.
#[test]
fn caps_lock_shows_as_it_locks_and_from_the_first_key() -> anyhow::Result<()> {
    let Some(mut bed) = Bed::start(&["1920x1080"], None)? else {
        return Ok(());
    };
    chord(&mut bed.hp, &[KEY_CAPSLOCK]);
    let from = bed.mark();
    bed.lock()?;
    assert!(
        bed.hp.lock_shown().is_some_and(|s| s.caps),
        "on as it locks"
    );
    bed.logged_after(from, &["the lock is drawn", "caps: true"])?;
    let from = bed.mark();
    chord(&mut bed.hp, &[KEY_CAPSLOCK]);
    assert!(bed.hp.lock_shown().is_some_and(|s| !s.caps), "off at once");
    bed.logged_after(from, &["the lock is drawn", "caps: false"])?;
    let from = bed.mark();
    chord(&mut bed.hp, &[KEY_CAPSLOCK]);
    type_text(&mut bed.hp, "p");
    assert!(bed.hp.lock_shown().is_some_and(|s| s.caps && s.chars == 1));
    bed.logged_after(from, &["the lock is drawn", "caps: true", "chars: 1"])?;
    // Caps Lock off, the password opens it.
    chord(&mut bed.hp, &[KEY_CAPSLOCK]);
    chord(&mut bed.hp, &[KEY_ESC]);
    unlock(&mut bed.hp)
}

/// PAM's refusal after three wrong passwords (the tests' faillock): the
/// field waits 30 s, counting down, taking nothing, then takes a password
/// again.
#[test]
fn too_many_attempts_wait_30_seconds_then_the_field_again() -> anyhow::Result<()> {
    let Some(mut bed) = Bed::start(&["1920x1080"], None)? else {
        return Ok(());
    };
    bed.lock()?;
    for n in 1..=3 {
        type_text(&mut bed.hp, WRONG);
        chord(&mut bed.hp, &[KEY_ENTER]);
        let wrong = bed
            .hp
            .dispatch_until(WAIT, |hp| hp.lock_shown().is_some_and(|s| s.shake == n))?;
        anyhow::ensure!(wrong, "attempt {n} never wrong");
    }
    let from = bed.mark();
    type_text(&mut bed.hp, RIGHT);
    chord(&mut bed.hp, &[KEY_ENTER]);
    phase(&mut bed.hp, LockPhase::Waiting(30))?;
    bed.logged_after(from, &["the lock is drawn", "Waiting(30)"])?;
    // Nothing is typed meanwhile.
    type_text(&mut bed.hp, RIGHT);
    assert_eq!(bed.hp.lock_typed(), Some(0));
    // The wait counts down on the compositor's clock, held here.
    bed.hp.step(Duration::from_secs(10))?;
    phase(&mut bed.hp, LockPhase::Waiting(20))?;
    bed.hp.step(Duration::from_secs(20))?;
    phase(&mut bed.hp, LockPhase::Idle)?;
    bed.hp.release_clock();
    unlock(&mut bed.hp)
}

/// Two screens: the form on the bar's, the clock alone on the other.
#[test]
fn a_second_screen_shows_the_clock_alone() -> anyhow::Result<()> {
    let Some(mut bed) = Bed::start(&["1920x1080", "2560x1440"], None)? else {
        return Ok(());
    };
    let outputs: Vec<String> = bed.hp.outputs().into_iter().map(|(n, _)| n).collect();
    let primary = bed
        .hp
        .bars()
        .first()
        .map(|(n, _, _)| n.clone())
        .context("no bar")?;
    let other = outputs
        .iter()
        .find(|n| **n != primary)
        .context("one screen")?
        .clone();
    let from = bed.mark();
    bed.lock()?;
    assert_eq!(bed.hp.lock_shown().map(|s| s.output), Some(primary.clone()));
    bed.logged_after(
        from,
        &[
            "the lock is drawn",
            &format!("output: \"{primary}\""),
            "form: true",
        ],
    )?;
    bed.logged_after(
        from,
        &[
            "the lock is drawn",
            &format!("output: \"{other}\""),
            "form: false",
        ],
    )?;
    // Both drawn, neither black.
    for index in 0..2 {
        assert!(!black(&mut bed.hp, index)?, "screen {index} shows the lock");
    }
    unlock(&mut bed.hp)
}

/// The shell ending while locked (a crash): the session stays locked,
/// the screens black, no key to a window; the shell comes back with the
/// lock, which opens with the password.
#[test]
fn a_shell_crash_keeps_the_session_locked() -> anyhow::Result<()> {
    let Some(mut bed) = Bed::start(&["1920x1080"], None)? else {
        return Ok(());
    };
    let typing = bed.typing()?;
    bed.lock()?;
    let first = bed.hp.shell_pid();
    bed.hp.kill_shell()?;
    let gone = bed
        .hp
        .dispatch_until(WAIT, |hp| hp.lock_surfaces().is_empty())?;
    assert!(gone, "its lock surfaces went with it");
    assert!(bed.hp.state().locked(), "still locked");
    common::at_rest(&mut bed.hp)?;
    assert!(black(&mut bed.hp, 0)?, "black, no window");
    chord(&mut bed.hp, &[letter('x')]);
    // Back, it draws the lock again.
    let back = bed.hp.dispatch_until(Duration::from_secs(20), |hp| {
        hp.shell_connected() && hp.shell_pid() != first && hp.lock_drawn_on().len() == 1
    })?;
    assert!(back, "the shell came back with the lock");
    assert!(bed.hp.state().locked());
    chord(&mut bed.hp, &[KEY_ESC]);
    unlock(&mut bed.hp)?;
    chord(&mut bed.hp, &[letter('b')]);
    let keys = keys_until(&mut bed.hp, &typing.events, letter('b'))?;
    assert!(
        !keys.contains(&(letter('x'), true)),
        "x reached the window: {keys:?}"
    );
    Ok(())
}

/// A screen plugged in while locked, the bar's screen by the
/// configuration (#954): the shell stays connected, its lock covers the
/// new screen, the form going there; unplugged again, the shell still
/// stays, the form back on the first screen, and the lock opens.
#[test]
fn a_screen_plugged_while_locked_keeps_the_shell() -> anyhow::Result<()> {
    const SECOND: &str = "HEADLESS-2";
    let Some(mut bed) = Bed::start_configured(&["2560x1600@1.25"], None, &["us"], |config| {
        config.panel.output = SECOND.into();
    })?
    else {
        return Ok(());
    };
    let first = bed
        .hp
        .outputs()
        .first()
        .map(|(n, _)| n.clone())
        .context("a screen")?;
    bed.lock()?;
    let shell = bed.hp.shell_pid();
    let from = bed.mark();
    bed.hp
        .plug_screen(SECOND, OutputSpec::new(3440, 1440), None)?;
    let covered = bed.hp.dispatch_until(WAIT, |hp| {
        hp.lock_drawn_on().len() == 2 && hp.lock_shown().is_some_and(|s| s.output == SECOND)
    })?;
    assert!(
        covered,
        "the lock never covered the new screen: {:?}, {:?}",
        bed.hp.lock_drawn_on(),
        bed.hp.lock_shown()
    );
    bed.logged_after(
        from,
        &[
            "the lock is drawn",
            &format!("output: \"{SECOND}\""),
            "form: true",
        ],
    )?;
    common::at_rest(&mut bed.hp)?;
    assert!(bed.hp.shell_connected(), "the shell was cut off");
    assert_eq!(bed.hp.shell_pid(), shell, "the shell started again");
    assert!(
        !bed.plain().contains("the shell stopped"),
        "{}",
        bed.plain()
    );
    // Unplugged: the form back on the first screen, the shell still there.
    bed.hp.unplug(SECOND)?;
    let back = bed.hp.dispatch_until(WAIT, |hp| {
        hp.lock_drawn_on() == [first.clone()] && hp.lock_shown().is_some_and(|s| s.output == first)
    })?;
    assert!(back, "the lock: {:?}", bed.hp.lock_drawn_on());
    common::at_rest(&mut bed.hp)?;
    assert!(bed.hp.shell_connected(), "the shell was cut off");
    assert_eq!(bed.hp.shell_pid(), shell, "the shell started again");
    unlock(&mut bed.hp)
}

/// A screen that comes back while locked shows the lock again (#989):
/// docked, the lid closed takes the laptop's panel away as if unplugged,
/// its global staying. The lid opened, the panel counts as showing the
/// lock only once it drew it again; closed again and the dock pulled, the
/// panel is turned on again, alone. Each time the shell's lock covers it,
/// never black, and only the screens there since count as drawn.
#[test]
fn a_screen_back_while_locked_shows_the_lock() -> anyhow::Result<()> {
    const PANEL: &str = "HEADLESS-1";
    const DOCK: &str = "HEADLESS-2";
    let Some(mut bed) = Bed::start(&["1920x1200", "2560x1440"], None)? else {
        return Ok(());
    };
    bed.hp.set_internal(PANEL);
    bed.lock()?;
    let covers = |hp: &Headless, names: &[&str]| {
        let mut surfaces: Vec<String> = hp.lock_surfaces().into_iter().map(|(n, _)| n).collect();
        surfaces.sort();
        hp.screens_on() == names
            && surfaces == names
            && hp.lock_drawn_on() == names
            && hp.lock_drawn()
    };
    bed.hp.lid(true);
    let off = bed.hp.dispatch_until(WAIT, |hp| covers(hp, &[DOCK]))?;
    assert!(off, "the panel's lock stayed: {:?}", bed.hp.lock_drawn_on());
    common::at_rest(&mut bed.hp)?;

    bed.hp.lid(false);
    assert_eq!(bed.hp.screens_on(), [PANEL, DOCK]);
    assert!(
        !bed.hp.lock_drawn(),
        "the panel back counts as showing the lock before it drew it"
    );
    let back = bed
        .hp
        .dispatch_until(WAIT, |hp| covers(hp, &[PANEL, DOCK]))?;
    assert!(
        back,
        "the panel back has no lock: surfaces {:?}, drawn on {:?}",
        bed.hp.lock_surfaces(),
        bed.hp.lock_drawn_on()
    );
    common::at_rest(&mut bed.hp)?;
    assert!(!black(&mut bed.hp, 0)?, "the panel is black");

    bed.hp.lid(true);
    let off = bed.hp.dispatch_until(WAIT, |hp| covers(hp, &[DOCK]))?;
    assert!(off, "the panel's lock stayed: {:?}", bed.hp.lock_drawn_on());
    common::at_rest(&mut bed.hp)?;
    bed.hp.unplug(DOCK)?;
    // On the desktop again, dark under the lid: its lock is there already.
    let alone = bed.hp.dispatch_until(WAIT, |hp| {
        let surfaces: Vec<String> = hp.lock_surfaces().into_iter().map(|(n, _)| n).collect();
        surfaces == [PANEL] && hp.lock_drawn_on() == [PANEL]
    })?;
    assert!(
        alone,
        "the panel turned on again has no lock: surfaces {:?}, drawn on {:?}",
        bed.hp.lock_surfaces(),
        bed.hp.lock_drawn_on()
    );
    // The machine woken, the lid open.
    bed.hp.lid(false);
    let lit = bed.hp.dispatch_until(WAIT, |hp| covers(hp, &[PANEL]))?;
    assert!(lit, "the panel lit: {:?}", bed.hp.screens_on());
    common::at_rest(&mut bed.hp)?;
    assert!(!black(&mut bed.hp, 0)?, "the panel is black");
    assert!(bed.hp.shell_connected(), "the shell was cut off");
    unlock(&mut bed.hp)
}

/// The shell busy for a moment, reading nothing, while the pointer moves
/// over the lock (the user waking the machine) and a screen is plugged in,
/// the bar moving to it (#954: the shell was cut off 40 ms after the
/// screen came, no protocol error in sight). What the compositor sends it
/// meanwhile, more than its socket holds, waits in its room (#965), and
/// it is not cut off; once it reads again, its lock covers the new screen.
#[test]
fn a_screen_plugged_while_the_shell_is_busy_keeps_it() -> anyhow::Result<()> {
    const SECOND: &str = "HEADLESS-2";
    let Some(mut bed) = Bed::start_configured(&["2560x1600@1.25"], None, &["us"], |config| {
        config.panel.output = SECOND.into();
    })?
    else {
        return Ok(());
    };
    let mut clients = Vec::new();
    for app in ["test.one", "test.two", "test.three"] {
        let shows = Shows::Window {
            app_id: app,
            size: (600, 400),
            popup: false,
        };
        clients.push(open_showing(&mut bed.hp, app, shows)?.1);
    }
    bed.lock()?;
    common::at_rest(&mut bed.hp)?;
    let shell = bed.hp.shell_pid();
    bed.hp.pause_shell(true)?;
    // A few seconds of the pointer over the lock, the loop turning between
    // moves as it does: each turn sends what it has.
    for turn in 0..600_u32 {
        for i in 0..10_u32 {
            bed.hp
                .pointer_move(f64::from(400 + (turn + i) % 300), f64::from(300 + i));
        }
        bed.hp.dispatch(Duration::from_millis(5))?;
    }
    bed.hp
        .plug_screen(SECOND, OutputSpec::new(3440, 1440), None)?;
    // A while for the compositor to send all it has to.
    bed.hp
        .dispatch_until(Duration::from_millis(500), |_| false)?;
    let kept = bed.hp.shell_connected() && bed.hp.shell_pid() == shell;
    bed.hp.pause_shell(false)?;
    assert!(kept, "the shell was cut off while it did not read");
    let covered = bed.hp.dispatch_until(WAIT, |hp| {
        hp.lock_drawn_on().len() == 2 && hp.lock_shown().is_some_and(|s| s.output == SECOND)
    })?;
    assert!(
        covered,
        "the lock never covered the new screen: {:?}, {:?}",
        bed.hp.lock_drawn_on(),
        bed.hp.lock_shown()
    );
    common::at_rest(&mut bed.hp)?;
    assert!(bed.hp.shell_connected(), "the shell was cut off");
    assert_eq!(bed.hp.shell_pid(), shell, "the shell started again");
    drop(clients);
    unlock(&mut bed.hp)
}

/// The lock's background is drawn at its screen's pixels (2048×1280
/// logical at 1.25), let go at unlock, and drawn again, and shown, at the
/// next lock (#1020).
#[test]
fn a_second_lock_draws_its_background_again() -> anyhow::Result<()> {
    let Some(mut bed) = Bed::start(&["2560x1600@1.25"], None)? else {
        return Ok(());
    };
    // The log's fields are coloured: the values alone.
    let drawn = [
        "the lock's wallpaper is drawn",
        "width",
        "2560",
        "height",
        "1600",
    ];
    for _ in 0..2 {
        let from = bed.mark();
        bed.lock()?;
        bed.logged_after(from, &drawn)?;
        // Drawn, it wakes the lock's surfaces: they show the wallpaper
        // (Nuit), no longer the plain dark.
        let seen = background_until(&mut bed.hp, 0, |rgb| rgb != PLAIN_RGB)?;
        assert_ne!(seen, PLAIN_RGB, "the lock never showed its picture");
        let from = bed.mark();
        unlock(&mut bed.hp)?;
        bed.logged_after(from, &["the lock's wallpapers are let go"])?;
    }
    Ok(())
}

/// A picture wallpaper (`[wallpaper] picture = "…"`) shows on the lock
/// under its veil, as the built-in does (lock.md "The background", #1035).
#[test]
fn a_picture_wallpaper_shows_under_the_veil() -> anyhow::Result<()> {
    let pictures = tempfile::tempdir()?;
    let red = pictures.path().join("red.png");
    image::RgbaImage::from_pixel(64, 40, image::Rgba([200, 40, 40, 255])).save(&red)?;
    let file = hocus_link::wallpaper::Picture::File(red.display().to_string());
    let Some(mut bed) = Bed::start_configured(&["1280x800"], None, &["us"], |config| {
        config.wallpaper.picture = file;
    })?
    else {
        return Ok(());
    };
    let from = bed.mark();
    bed.lock()?;
    bed.logged_after(from, &["the lock's wallpaper is drawn", "red.png"])?;
    // The red under the veil (5,7,12 at 45 %).
    let veiled = |c: u8, v: u8| (f32::from(c) * 0.55 + f32::from(v) * 0.45).round() as i32;
    let want = [veiled(200, 5), veiled(40, 7), veiled(40, 12)];
    let near = |rgb: [u8; 3]| {
        rgb.iter()
            .zip(want)
            .all(|(c, w)| (i32::from(*c) - w).abs() <= 4)
    };
    let seen = background_until(&mut bed.hp, 0, near)?;
    assert!(near(seen), "the lock shows {seen:?}, not {want:?}");
    Ok(())
}

/// Unlocked: the shell is told, its lock surfaces go, the desktop shows
/// as it was, the focused window has the keyboard, the bar's clock draws
/// again.
#[test]
fn unlocking_gives_the_desktop_back() -> anyhow::Result<()> {
    let Some(mut bed) = Bed::start(&["1920x1080"], None)? else {
        return Ok(());
    };
    let typing = bed.typing()?;
    common::at_rest(&mut bed.hp)?;
    assert!(shows(&mut bed.hp, 0, WINDOW_RGB)?);
    bed.lock()?;
    assert!(
        !shows(&mut bed.hp, 0, WINDOW_RGB)?,
        "the window does not show"
    );
    let clock = bed.hp.clock_commits();
    let from = bed.mark();
    unlock(&mut bed.hp)?;
    bed.logged_after(from, &["the session is unlocked"])?;
    let gone = bed
        .hp
        .dispatch_until(WAIT, |hp| hp.lock_surfaces().is_empty())?;
    assert!(gone, "the lock's surfaces went");
    common::at_rest(&mut bed.hp)?;
    assert!(shows(&mut bed.hp, 0, WINDOW_RGB)?, "the window shows again");
    assert!(
        bed.hp.windows().iter().any(|w| w.keyboard),
        "the window has the keyboard"
    );
    let ticks = bed
        .hp
        .dispatch_until(Duration::from_secs(3), |hp| hp.clock_commits() > clock)?;
    assert!(ticks, "the bar's clock draws again");
    chord(&mut bed.hp, &[letter('b')]);
    keys_until(&mut bed.hp, &typing.events, letter('b'))?;
    Ok(())
}

/// At rest while locked, nothing draws, neither the compositor nor the
/// shell (its bar's clock waits too), until the minute changes: the
/// lock's clock then draws once.
#[test]
fn at_rest_while_locked_nothing_wakes_but_the_minute() -> anyhow::Result<()> {
    // Eighteen seconds before a minute changes, as the shell starts.
    let Some(mut bed) = Bed::start(&["1920x1080"], Some("10:00:42"))? else {
        return Ok(());
    };
    bed.lock()?;
    let counts = |hp: &Headless| {
        (
            hp.frames(),
            hp.lock_commits(),
            hp.clock_commits(),
            hp.bar_commits(),
            hp.levels_commits(),
            hp.agents_commits(),
        )
    };
    let minute = |bed: &Bed, from: usize| {
        bed.plain()
            .get(from..)
            .unwrap_or_default()
            .contains("hm: \"10:01\"")
    };
    // Settled: the shell's last frames of the lock's start (on the CPU a
    // buffer comes a while after it is drawn) have come, nothing for a
    // second.
    let mut settled = false;
    for _ in 0..10 {
        let commits = counts(&bed.hp);
        wait(&mut bed.hp, Duration::from_secs(1))?;
        if counts(&bed.hp) == commits {
            settled = true;
            break;
        }
    }
    anyhow::ensure!(settled, "the lock never came to rest");
    let from = bed.mark();
    let before = counts(&bed.hp);
    wait(&mut bed.hp, Duration::from_secs(2))?;
    // Unless the minute came meanwhile (a slow machine), nothing drew.
    if !minute(&bed, from) {
        assert_eq!(
            counts(&bed.hp),
            before,
            "something drew at rest while locked"
        );
    }
    // The minute: the lock's clock draws, once.
    let came = {
        let log = bed.log.clone();
        bed.hp.dispatch_until(Duration::from_secs(70), |_| {
            String::from_utf8_lossy(&std::fs::read(&log).unwrap_or_default())
                .get(from..)
                .is_some_and(|l| l.contains("hm: \"10:01\""))
        })?
    };
    assert!(came, "the minute never drew");
    // The shell logs a draw before its buffer comes: waited for.
    let drew = bed
        .hp
        .dispatch_until(WAIT, |hp| hp.lock_commits() > before.1)?;
    assert!(drew, "the lock drew at the minute");
    common::at_rest(&mut bed.hp)?;
    let at_minute = counts(&bed.hp);
    wait(&mut bed.hp, Duration::from_secs(2))?;
    let after = counts(&bed.hp);
    assert_eq!(
        after.1, at_minute.1,
        "the lock drew again within the minute"
    );
    assert_eq!(after.2, before.2, "the bar's clock drew while locked");
    assert_eq!(after.0, at_minute.0, "a frame within the minute");
    unlock(&mut bed.hp)
}

/// `hocus msg lock` on the control socket locks, and says so once it has.
#[test]
fn hocus_msg_lock_locks() -> anyhow::Result<()> {
    use std::io::{Read, Write};
    let dir = tempfile::tempdir()?;
    let mut hp = alone(&["1280x720"], dir.path())?;
    let path = hp
        .control_socket()
        .context("no control socket")?
        .to_path_buf();
    let (said, heard) = mpsc::channel();
    std::thread::spawn(move || {
        let asked = (|| -> std::io::Result<String> {
            let mut stream = std::os::unix::net::UnixStream::connect(&path)?;
            stream.set_read_timeout(Some(WAIT))?;
            stream.write_all(b"msg lock\n")?;
            let mut answer = String::new();
            stream.read_to_string(&mut answer)?;
            Ok(answer)
        })();
        let _ = said.send(asked);
    });
    let mut answer = None;
    hp.dispatch_until(WAIT, |_| {
        if answer.is_none() {
            answer = heard.try_recv().ok();
        }
        answer.is_some()
    })?;
    assert_eq!(answer.context("no answer")??, "locked\n");
    assert_eq!(hp.lock_state(), LockState::Locked);
    unlock(&mut hp)
}

/// `Tab` goes from the field to the button, then to the layout's button
/// (with two layouts): `Enter` there changes the layout, not the field.
#[test]
fn tab_goes_round_and_the_layout_switches_while_locked() -> anyhow::Result<()> {
    let mut config = Config::default();
    config.keyboard.layouts = vec!["us".to_owned(), "fr".to_owned()];
    config.plain_background = true;
    config.lock_auth = Authenticator::test(RIGHT);
    let mut hp = Headless::start_with(
        HeadlessConfig {
            outputs: vec!["1280x720".parse()?],
            renderer: RendererChoice::Pixman,
            ..HeadlessConfig::default()
        },
        config,
    )?;
    hp.lock();
    let focus = |hp: &Headless| hp.lock_shown().map(|s| s.focus);
    assert_eq!(focus(&hp), Some(LockFocus::Field));
    chord(&mut hp, &[KEY_TAB]);
    assert_eq!(focus(&hp), Some(LockFocus::Button));
    chord(&mut hp, &[KEY_TAB]);
    assert_eq!(focus(&hp), Some(LockFocus::Layout));
    let layout = hp.layout();
    chord(&mut hp, &[KEY_ENTER]);
    assert_ne!(
        hp.layout(),
        layout,
        "Enter on the layout's button changes it"
    );
    assert_eq!(hp.lock_typed(), Some(0));
    chord(&mut hp, &[KEY_TAB]);
    assert_eq!(focus(&hp), Some(LockFocus::Field));
    chord(&mut hp, &[KEY_LEFTSHIFT, KEY_TAB]);
    assert_eq!(focus(&hp), Some(LockFocus::Layout));
    // A letter goes to the field, whatever has the keyboard.
    chord(&mut hp, &[letter('p')]);
    assert_eq!(focus(&hp), Some(LockFocus::Field));
    assert_eq!(hp.lock_typed(), Some(1));
    assert!(hp.state().locked());
    Ok(())
}

/// Locking tells every window it is suspended, so that one drawing on a
/// timer of its own when its frame callbacks stop coming may stop
/// (#1022); unlocking wakes them.
#[test]
fn locking_suspends_the_windows_and_unlocking_wakes_them() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let mut hp = alone(&["1920x1080"], dir.path())?;
    // The second smaller, over the first: neither covers the other whole.
    let (_, one) = open_with(&mut hp, "test.one", (600, 400), false)?;
    let (_, two) = open_with(&mut hp, "test.two", (500, 300), false)?;
    common::at_rest(&mut hp)?;
    anyhow::ensure!(
        !one.is_suspended() && !two.is_suspended(),
        "suspended before the lock: {:?} {:?}",
        one.configured(),
        two.configured()
    );

    hp.lock();
    let told = hp.dispatch_until(WAIT, |_| one.is_suspended() && two.is_suspended())?;
    anyhow::ensure!(
        told,
        "the lock suspended not every window: {:?} {:?}",
        one.configured(),
        two.configured()
    );

    unlock(&mut hp)?;
    let woke = hp.dispatch_until(WAIT, |_| !one.is_suspended() && !two.is_suspended())?;
    anyhow::ensure!(
        woke,
        "the unlock woke not every window: {:?} {:?}",
        one.configured(),
        two.configured()
    );
    Ok(())
}

/// A window whose state does not change gets no configure for it
/// (#1022): one when the lock suspends it, none while it stays locked,
/// one when the unlock wakes it; and none at all for a window on a
/// desktop not shown, suspended before and after.
#[test]
fn a_window_suspended_once_is_configured_once() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let mut hp = alone(&["1920x1080"], dir.path())?;
    chord(&mut hp, &[KEY_LEFTMETA, KEY_2]);
    let (_, away) = open_with(&mut hp, "test.away", (500, 300), false)?;
    chord(&mut hp, &[KEY_LEFTMETA, KEY_1]);
    let left = hp.dispatch_until(WAIT, |_| away.is_suspended())?;
    anyhow::ensure!(
        left,
        "the window left on desktop 2 was never suspended: {:?}",
        away.configured()
    );
    let (_, shown) = open_with(&mut hp, "test.shown", (600, 400), false)?;
    common::at_rest(&mut hp)?;
    anyhow::ensure!(!shown.is_suspended(), "{:?}", shown.configured());
    let (shown_before, away_before) = (shown.configured().len(), away.configured().len());

    hp.lock();
    let told = hp.dispatch_until(WAIT, |_| shown.is_suspended())?;
    anyhow::ensure!(told, "never suspended: {:?}", shown.configured());
    // Locked again, the pointer moving: the loop turns, nothing changes.
    hp.lock();
    hp.pointer_move(300.0, 300.0);
    hp.pointer_move(900.0, 700.0);
    common::at_rest(&mut hp)?;
    // A while for a configure too many to come, if one were sent.
    wait(&mut hp, Duration::from_millis(500))?;
    assert_eq!(
        shown.configured()[shown_before..],
        [true],
        "the lock's configures"
    );

    unlock(&mut hp)?;
    let woke = hp.dispatch_until(WAIT, |_| !shown.is_suspended())?;
    anyhow::ensure!(woke, "never woken: {:?}", shown.configured());
    common::at_rest(&mut hp)?;
    wait(&mut hp, Duration::from_millis(500))?;
    assert_eq!(
        shown.configured()[shown_before..],
        [true, false],
        "the lock's and the unlock's configures"
    );
    assert_eq!(
        away.configured()[away_before..],
        [] as [bool; 0],
        "the window on desktop 2 was configured again"
    );
    Ok(())
}

/// The lock in its main state (the empty field, the layout's button, the
/// clock held), for the widget kit's side-by-sides (#772).
#[test]
#[ignore = "writes screenshots under HOCUS_KIT_SHOTS"]
fn kit_shot() -> anyhow::Result<()> {
    let Some(mut bed) =
        Bed::start_with(&["1920x1080"], Some("2026-11-04T13:35:00"), &["us", "fr"])?
    else {
        return Ok(());
    };
    bed.lock()?;
    bed.hp.pointer_move(1900.0, 1070.0);
    common::layer_shot(&mut bed.hp, hocus_link::LOCK_NAMESPACE, "lock")
}
