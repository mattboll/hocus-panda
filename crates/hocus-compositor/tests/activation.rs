//! A window asked to come forward (xdg-activation), headless
//! (docs/design/windows.md §4, issue #966): with a token made from the
//! user's click in another application (a link opened in the browser),
//! it comes forward even on another desktop or another screen, its
//! desktop switched to; without one, its rim pulses and the focus stays.
//! While what the click opened has not shown, the pointer is busy: until
//! a window appears or comes forward, 5 s at most. A link opened through
//! the session's `xdg-open` relay with no token of its own gets one within
//! 2 s of the user's click or key, and none later.

use crate::common;

use std::{
    sync::mpsc::Receiver,
    time::{Duration, Instant},
};

use common::{
    BTN_LEFT, ClientHandle, Command, Event, KEY_1, KEY_2, KEY_LEFTMETA, Shows, WAIT, chord,
    open_showing, open_with,
};
use hocus_compositor::{
    Config, DesktopSwitching, Headless, HeadlessConfig, OutputSpec, RendererChoice,
};

const CHAT: &str = "test.chat";
const BROWSER: &str = "test.browser";
const TERMINAL: &str = "test.terminal";
const SECOND: &str = "HEADLESS-2";

/// A window's desktop (from 0) and whether it shows.
fn where_is(hp: &Headless, app_id: &str) -> Option<(usize, bool)> {
    hp.all_windows()
        .into_iter()
        .find(|w| w.1.as_deref() == Some(app_id))
        .map(|w| (w.2, w.3))
}

fn has_keyboard(hp: &Headless, app_id: &str) -> bool {
    hp.windows()
        .iter()
        .any(|w| w.app_id.as_deref() == Some(app_id) && w.focused && w.keyboard)
}

/// The chat's window, where a click on a link asks for a token.
fn chat(hp: &mut Headless) -> anyhow::Result<ClientHandle> {
    let (_, handle) = open_showing(
        hp,
        CHAT,
        Shows::Linking {
            app_id: CHAT,
            size: (600, 400),
        },
    )?;
    Ok(handle)
}

/// The terminal's window, where a link opens at the click's release.
fn terminal(hp: &mut Headless) -> anyhow::Result<ClientHandle> {
    let (_, handle) = open_showing(
        hp,
        TERMINAL,
        Shows::Terminal {
            app_id: TERMINAL,
            size: (600, 400),
        },
    )?;
    Ok(handle)
}

/// A click on a link in `app`'s window, where no other window covers
/// it: the token it got for it.
fn click_a_link_in(
    hp: &mut Headless,
    app: &str,
    events: &Receiver<Event>,
) -> anyhow::Result<String> {
    let windows = hp.windows();
    let rect = windows
        .iter()
        .find(|w| w.app_id.as_deref() == Some(app))
        .map(|w| w.rect)
        .ok_or_else(|| anyhow::anyhow!("no chat: {windows:?}"))?;
    let covered = |(x, y): (i32, i32)| {
        windows.iter().any(|w| {
            let r = w.rect;
            w.app_id.as_deref() != Some(app)
                && x >= r.x
                && x < r.x + r.width
                && y >= r.y
                && y < r.y + r.height
        })
    };
    let at = [
        (rect.x + rect.width / 2, rect.y + rect.height / 2),
        (rect.x + 20, rect.y + 20),
        (rect.x + rect.width - 20, rect.y + rect.height - 20),
        (rect.x + 20, rect.y + rect.height - 20),
        (rect.x + rect.width - 20, rect.y + 20),
    ]
    .into_iter()
    .find(|p| !covered(*p))
    .ok_or_else(|| anyhow::anyhow!("the chat is covered: {windows:?}"))?;
    hp.pointer_move(f64::from(at.0), f64::from(at.1));
    hp.button(BTN_LEFT, true);
    hp.button(BTN_LEFT, false);
    let deadline = Instant::now() + WAIT;
    while Instant::now() < deadline {
        hp.dispatch_until(Duration::from_millis(20), |_| false)?;
        if let Some(token) = events.try_iter().find_map(|e| match e {
            Event::Token(token) => Some(token),
            _ => None,
        }) {
            return Ok(token);
        }
    }
    anyhow::bail!("no token for the click")
}

/// A click on the chat's link.
fn click_a_link(hp: &mut Headless, events: &Receiver<Event>) -> anyhow::Result<String> {
    click_a_link_in(hp, CHAT, events)
}

/// The browser, already open on the first screen's second desktop; the
/// chat on its first, which shows.
fn browser_on_another_desktop(hp: &mut Headless) -> anyhow::Result<(ClientHandle, ClientHandle)> {
    hp.pointer_move(960.0, 540.0);
    chord(hp, &[KEY_LEFTMETA, KEY_2]);
    let (_, browser) = open_with(hp, BROWSER, (800, 600), false)?;
    chord(hp, &[KEY_LEFTMETA, KEY_1]);
    let chat = chat(hp)?;
    anyhow::ensure!(
        where_is(hp, BROWSER) == Some((1, false)),
        "{:?}",
        hp.all_windows()
    );
    Ok((browser, chat))
}

/// Two screens switching their desktops alone (#420).
fn per_screen() -> anyhow::Result<Headless> {
    let mut config = Config::default();
    config.desktops.switching = DesktopSwitching::PerScreen;
    Headless::start_with(
        HeadlessConfig {
            outputs: vec![OutputSpec::new(1920, 1080), OutputSpec::new(2560, 1440)],
            renderer: RendererChoice::Pixman,
            ..HeadlessConfig::default()
        },
        config,
    )
}

#[test]
fn a_click_brings_the_browser_from_another_desktop() -> anyhow::Result<()> {
    let mut hp = Headless::start(HeadlessConfig::default())?;
    let (browser, chat) = browser_on_another_desktop(&mut hp)?;
    // Another window has the focus: the click on the link gives the chat
    // the keyboard, and its token is the user's still.
    let _other = open_with(&mut hp, "test.other", (200, 150), false)?;
    anyhow::ensure!(!has_keyboard(&hp, CHAT), "{:?}", hp.windows());
    let token = click_a_link(&mut hp, &chat.events)?;
    let _ = browser.commands.send(Command::Activate(Some(token)));
    let came = hp.dispatch_until(WAIT, |hp| has_keyboard(hp, BROWSER))?;
    anyhow::ensure!(came, "{:?} {:?}", hp.all_windows(), hp.windows());
    assert_eq!(where_is(&hp, BROWSER), Some((1, true)));
    assert_eq!(hp.desktop().0, 1);
    Ok(())
}

#[test]
fn a_click_brings_the_browser_from_another_screen() -> anyhow::Result<()> {
    let mut hp = per_screen()?;
    // The browser on the second screen's second desktop, which shows its
    // first; the chat on the first screen.
    hp.pointer_move(1920.0 + 1280.0, 720.0);
    chord(&mut hp, &[KEY_LEFTMETA, KEY_2]);
    let (_, browser) = open_with(&mut hp, BROWSER, (800, 600), false)?;
    chord(&mut hp, &[KEY_LEFTMETA, KEY_1]);
    hp.pointer_move(960.0, 540.0);
    let chat = chat(&mut hp)?;
    anyhow::ensure!(
        where_is(&hp, BROWSER) == Some((1, false)),
        "{:?}",
        hp.all_windows()
    );
    let token = click_a_link(&mut hp, &chat.events)?;
    let _ = browser.commands.send(Command::Activate(Some(token)));
    let came = hp.dispatch_until(WAIT, |hp| has_keyboard(hp, BROWSER))?;
    anyhow::ensure!(came, "{:?} {:?}", hp.all_windows(), hp.windows());
    assert_eq!(where_is(&hp, BROWSER), Some((1, true)));
    let second = hp
        .strips()
        .into_iter()
        .find(|(name, ..)| name == SECOND)
        .map(|(_, _, current)| current);
    assert_eq!(second, Some(1), "{:?}", hp.strips());
    Ok(())
}

/// The path a link clicked in kitty takes (#966): kitty asks for a token
/// at the click's release, with the serial of its last input, and hands
/// it to `xdg-open` (`XDG_ACTIVATION_TOKEN`), which starts the browser;
/// the new Firefox hands it to the running one in its remote command
/// line. That one first asks with a token of its own, made from no input
/// of the user's (GTK's `gtk_window_present`), then with the one it was
/// handed: the first pulses, the second brings it.
#[test]
fn a_link_in_a_terminal_brings_the_browser_as_firefox_asks() -> anyhow::Result<()> {
    let mut hp = Headless::start(HeadlessConfig::default())?;
    hp.pointer_move(960.0, 540.0);
    chord(&mut hp, &[KEY_LEFTMETA, KEY_2]);
    let (_, browser) = open_with(&mut hp, BROWSER, (800, 600), false)?;
    chord(&mut hp, &[KEY_LEFTMETA, KEY_1]);
    let terminal = terminal(&mut hp)?;
    anyhow::ensure!(
        where_is(&hp, BROWSER) == Some((1, false)),
        "{:?}",
        hp.all_windows()
    );
    let token = click_a_link_in(&mut hp, TERMINAL, &terminal.events)?;
    let _ = browser.commands.send(Command::Activate(None));
    let pulsed = hp.dispatch_until(WAIT, |hp| hp.pulse(BROWSER).is_some())?;
    anyhow::ensure!(pulsed, "no pulse: {:?}", hp.all_windows());
    anyhow::ensure!(has_keyboard(&hp, TERMINAL), "{:?}", hp.windows());
    let _ = browser.commands.send(Command::Activate(Some(token)));
    let came = hp.dispatch_until(WAIT, |hp| has_keyboard(hp, BROWSER))?;
    anyhow::ensure!(came, "{:?} {:?}", hp.all_windows(), hp.windows());
    assert_eq!(where_is(&hp, BROWSER), Some((1, true)));
    assert_eq!(hp.desktop().0, 1);
    Ok(())
}

#[test]
fn without_a_click_the_window_pulses_and_the_focus_stays() -> anyhow::Result<()> {
    let mut hp = Headless::start(HeadlessConfig::default())?;
    hp.pointer_move(960.0, 540.0);
    let (_, browser) = open_with(&mut hp, BROWSER, (800, 600), false)?;
    let _chat = chat(&mut hp)?;
    anyhow::ensure!(has_keyboard(&hp, CHAT), "{:?}", hp.windows());
    // A token of its own, made from no input.
    let _ = browser.commands.send(Command::Activate(None));
    let pulsed = hp.dispatch_until(WAIT, |hp| hp.pulse(BROWSER).is_some())?;
    anyhow::ensure!(pulsed, "no pulse: {:?}", hp.windows());
    assert!(has_keyboard(&hp, CHAT), "{:?}", hp.windows());
    Ok(())
}

#[test]
fn the_pointer_is_busy_until_the_browser_comes() -> anyhow::Result<()> {
    let mut hp = Headless::start(HeadlessConfig::default())?;
    let (browser, chat) = browser_on_another_desktop(&mut hp)?;
    assert!(!hp.busy_cursor());
    let token = click_a_link(&mut hp, &chat.events)?;
    assert!(hp.busy_cursor(), "not busy after the click");
    // A moment later, still nothing: still busy.
    hp.dispatch_until(Duration::from_millis(500), |_| false)?;
    assert!(hp.busy_cursor(), "no longer busy before the browser came");
    let _ = browser.commands.send(Command::Activate(Some(token)));
    let came = hp.dispatch_until(WAIT, |hp| has_keyboard(hp, BROWSER))?;
    anyhow::ensure!(came, "{:?}", hp.windows());
    assert!(!hp.busy_cursor(), "still busy with the browser come");
    Ok(())
}

#[test]
fn the_pointer_is_busy_5_s_at_most() -> anyhow::Result<()> {
    let mut hp = Headless::start(HeadlessConfig::default())?;
    hp.pointer_move(960.0, 540.0);
    let chat = chat(&mut hp)?;
    let clicked = Instant::now();
    click_a_link(&mut hp, &chat.events)?;
    assert!(hp.busy_cursor(), "not busy after the click");
    let cleared = hp.dispatch_until(Duration::from_secs(8), |hp| !hp.busy_cursor())?;
    anyhow::ensure!(cleared, "still busy after 8 s");
    let after = clicked.elapsed();
    assert!(
        (Duration::from_millis(4500)..Duration::from_secs(7)).contains(&after),
        "cleared after {after:?}"
    );
    Ok(())
}

/// The session's `xdg-open` relay (#966): `hocus` under that name, first
/// on `PATH`, and a stand-in for the real `xdg-open` further on, which
/// writes what it was given (its token, its arguments) to `said`.
struct Relay {
    _dir: tempfile::TempDir,
    relay: std::path::PathBuf,
    path: std::ffi::OsString,
    said: std::path::PathBuf,
}

impl Relay {
    fn new() -> anyhow::Result<Self> {
        let hocus = common::hocus_program();
        if !hocus.exists() {
            common::missing("hocus, built beside the tests (cargo programs)");
        }
        let dir = tempfile::tempdir()?;
        let relays = dir.path().join("relay");
        let real = dir.path().join("real");
        std::fs::create_dir_all(&relays)?;
        std::fs::create_dir_all(&real)?;
        let relay = relays.join("xdg-open");
        std::os::unix::fs::symlink(&hocus, &relay)?;
        let said = dir.path().join("said");
        let script = format!(
            "#!/bin/sh\n{{ printf 'token=%s\\n' \"${{XDG_ACTIVATION_TOKEN:-}}\"; \
             for a in \"$@\"; do printf 'arg=%s\\n' \"$a\"; done; }} > '{0}.part' \
             && mv '{0}.part' '{0}'\n",
            said.display()
        );
        let stand_in = real.join("xdg-open");
        std::fs::write(&stand_in, script)?;
        std::fs::set_permissions(
            &stand_in,
            std::os::unix::fs::PermissionsExt::from_mode(0o755),
        )?;
        let path = std::env::join_paths([relays, real, "/usr/bin".into(), "/bin".into()])?;
        Ok(Self {
            _dir: dir,
            relay,
            path,
            said,
        })
    }

    /// Opens `link` through the relay as a program with no token would,
    /// the desktop running meanwhile: the token the real `xdg-open` got
    /// (empty: none), and how long the relay took.
    fn open(&self, hp: &mut Headless, link: &str) -> anyhow::Result<(String, Duration)> {
        let socket = hp
            .control_socket()
            .ok_or_else(|| anyhow::anyhow!("no control socket"))?
            .to_path_buf();
        let started = Instant::now();
        let mut child = std::process::Command::new(&self.relay)
            .arg(link)
            .env("PATH", &self.path)
            .env("HOCUS_SOCKET", socket)
            .env_remove("XDG_ACTIVATION_TOKEN")
            .spawn()?;
        let status = loop {
            hp.dispatch(Duration::from_millis(5))?;
            if let Some(status) = child.try_wait()? {
                break status;
            }
            anyhow::ensure!(started.elapsed() < WAIT, "the relay did not end");
        };
        let took = started.elapsed();
        anyhow::ensure!(status.success(), "the relay: {status}");
        let said = std::fs::read_to_string(&self.said)?;
        assert_eq!(
            said.lines()
                .filter(|l| l.starts_with("arg="))
                .collect::<Vec<_>>(),
            [format!("arg={link}")],
            "not the same arguments"
        );
        let token = said
            .lines()
            .find_map(|l| l.strip_prefix("token="))
            .unwrap_or_default()
            .to_owned();
        Ok((token, took))
    }
}

/// A click in a window that hands no token on (a terminal running herdr).
fn click_in(hp: &mut Headless, app: &str) -> anyhow::Result<()> {
    let rect = hp
        .windows()
        .iter()
        .find(|w| w.app_id.as_deref() == Some(app))
        .map(|w| w.rect)
        .ok_or_else(|| anyhow::anyhow!("no {app}: {:?}", hp.windows()))?;
    hp.pointer_move(
        f64::from(rect.x + rect.width / 2),
        f64::from(rect.y + rect.height / 2),
    );
    hp.button(BTN_LEFT, true);
    hp.button(BTN_LEFT, false);
    hp.dispatch(Duration::from_millis(20))?;
    Ok(())
}

/// A link clicked in herdr, which starts `xdg-open` itself with no token
/// (#966): the relay gets one, and the browser comes forward from another
/// desktop; the pointer is busy until it does.
#[test]
fn xdg_open_within_2_s_of_a_click_brings_the_browser() -> anyhow::Result<()> {
    let relay = Relay::new()?;
    let mut hp = Headless::start(HeadlessConfig::default())?;
    hp.pointer_move(960.0, 540.0);
    chord(&mut hp, &[KEY_LEFTMETA, KEY_2]);
    let (_, browser) = open_with(&mut hp, BROWSER, (800, 600), false)?;
    chord(&mut hp, &[KEY_LEFTMETA, KEY_1]);
    let _herdr = open_with(&mut hp, "test.herdr", (600, 400), false)?;
    anyhow::ensure!(
        where_is(&hp, BROWSER) == Some((1, false)),
        "{:?}",
        hp.all_windows()
    );
    click_in(&mut hp, "test.herdr")?;
    let (token, _) = relay.open(&mut hp, "https://example.org/a page?q=1&r=2")?;
    anyhow::ensure!(!token.is_empty(), "no token through the relay");
    assert!(hp.busy_cursor(), "not busy after xdg-open");
    let _ = browser.commands.send(Command::Activate(Some(token)));
    let came = hp.dispatch_until(WAIT, |hp| has_keyboard(hp, BROWSER))?;
    anyhow::ensure!(came, "{:?} {:?}", hp.all_windows(), hp.windows());
    assert_eq!(where_is(&hp, BROWSER), Some((1, true)));
    assert_eq!(hp.desktop().0, 1);
    assert!(!hp.busy_cursor(), "still busy with the browser come");
    Ok(())
}

/// Later than 2 s after the user's last click or key, the relay runs the
/// real `xdg-open` at once, with no token: the browser pulses.
#[test]
fn xdg_open_2_s_after_a_click_gives_no_token() -> anyhow::Result<()> {
    let relay = Relay::new()?;
    let mut hp = Headless::start(HeadlessConfig::default())?;
    hp.pointer_move(960.0, 540.0);
    let (_, browser) = open_with(&mut hp, BROWSER, (800, 600), false)?;
    let _herdr = open_with(&mut hp, "test.herdr", (600, 400), false)?;
    click_in(&mut hp, "test.herdr")?;
    hp.dispatch_until(Duration::from_millis(2100), |_| false)?;
    let (token, took) = relay.open(&mut hp, "https://example.org")?;
    assert_eq!(token, "", "a token 2 s after the click");
    assert!(took < Duration::from_secs(1), "the relay took {took:?}");
    assert!(!hp.busy_cursor(), "busy with no token given");
    let _ = browser.commands.send(Command::Activate(None));
    let pulsed = hp.dispatch_until(WAIT, |hp| hp.pulse(BROWSER).is_some())?;
    anyhow::ensure!(pulsed, "no pulse: {:?}", hp.windows());
    assert!(has_keyboard(&hp, "test.herdr"), "{:?}", hp.windows());
    Ok(())
}
