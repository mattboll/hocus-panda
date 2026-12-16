//! Screen sharing (5.11, issue #443): the desktop's screen cast portal
//! (`org.freedesktop.impl.portal.ScreenCast`), called by the test as
//! xdg-desktop-portal calls it, on a D-Bus daemon of the test's own; the
//! streams on a PipeWire of the test's own, in a fresh short runtime
//! directory, its consumer linked to them by the test itself; the real
//! shell showing the chooser and the bar's sign. Each daemon is stopped by
//! its own process id; never the session's.
//!
//! One test per point of the approved spec: a request shows the chooser
//! and returns the screen chosen, or the window; cancelling returns the
//! cancel response; the shared screen gets its ring, never in its
//! stream's frames; the bar shows the sign, whose popover stops the share
//! and ends the session; notifications are held while sharing and summed
//! up at its end; a shared window closing ends its share; the strokes
//! drawn on the screen are in its frames (docs/design/ink.md). And the hard
//! rule's budget, counted: frames of 2560 × 1600 reach the stream with
//! none of their bytes copied on the loop (their pixels are lent). How
//! long a hand-over took the loop is only printed, as timings are. The
//! loop's turns while a share streams are counted too (#1017): at rest, a
//! window drawing, a consumer that takes nothing.
//!
//! Pixman here (and GLES on Mesa's software device for the GPU's way of
//! handing frames over), the shell on the CPU (tiny-skia): nothing here
//! draws on a GPU, which may be the live session's. Without the
//! shell built, dbus-daemon or pipewire, the tests fail.
//!
//! No session manager: the consumer asks for no linking and the test
//! links it to the stream's node itself (PipeWire's link factory), as
//! `pw-link` does. WirePlumber's policy is not what is tested, and it
//! differs between versions: 0.4 (Ubuntu 24.04's) reads `target.object` as
//! an object's serial, 0.5 as a serial or a node's id.

use crate::common;

use std::{
    cell::RefCell,
    collections::HashMap,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    rc::Rc,
    sync::{Arc, Mutex, PoisonError, mpsc},
    time::{Duration, Instant},
};

use anyhow::Context;
use common::{KEY_ESC, WINDOW_COLOUR};
use hocus_compositor::{Config, Headless, HeadlessConfig, RendererChoice, ShareInfo};
use hocus_link::ShareSource;
use zbus::{MatchRule, MessageStream, OwnedObjectPath, OwnedVariant, Variant};

const KEY_ENTER: u32 = 28;
const PORTAL: &str = "org.freedesktop.impl.portal.desktop.hocuspanda";
const PATH: &str = "/org/freedesktop/portal/desktop";
const CAST: &str = "org.freedesktop.impl.portal.ScreenCast";
const SCREEN: (u32, u32) = (1920, 1080);

fn has(program: &str) -> bool {
    Command::new("sh")
        .args(["-c", &format!("command -v {program}")])
        .stdout(Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}

pub(super) fn ready() -> Option<PathBuf> {
    let shell = common::shell_program();
    if !has("dbus-daemon") || !has("pipewire") {
        common::missing("dbus-daemon and pipewire");
    }
    Some(shell)
}

/// A PipeWire of the test's own, in a short runtime directory of its own
/// (a socket's path is short). The camera's tests start one too.
pub(crate) struct Pipewire {
    daemon: Child,
    pub(crate) socket: PathBuf,
    _dir: tempfile::TempDir,
}

impl Pipewire {
    pub(crate) fn start(bus: &str) -> anyhow::Result<Self> {
        let dir = tempfile::Builder::new().prefix("hpw-").tempdir_in("/tmp")?;
        let run = dir.path().join("run");
        let home = dir.path().join("home");
        std::fs::create_dir_all(&run)?;
        std::fs::create_dir_all(&home)?;
        std::fs::set_permissions(&run, std::fs::Permissions::from_mode(0o700))?;
        let spawn = |program: &str| {
            Command::new(program)
                .env_clear()
                .env("PATH", "/usr/bin:/bin")
                .env("HOME", &home)
                .env("XDG_RUNTIME_DIR", &run)
                .env("XDG_CONFIG_HOME", home.join(".config"))
                .env("DBUS_SESSION_BUS_ADDRESS", bus)
                .env("DBUS_SYSTEM_BUS_ADDRESS", "unix:path=/nonexistent")
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
        };
        let daemon = spawn("pipewire")?;
        let socket = run.join("pipewire-0");
        common::wait_accepts(&socket)?;
        Ok(Self {
            daemon,
            socket,
            _dir: dir,
        })
    }
}

impl Drop for Pipewire {
    fn drop(&mut self) {
        let _ = self.daemon.kill();
        let _ = self.daemon.wait();
    }
}

/// What the test heard on the bus: the sessions closed.
type Heard = Arc<Mutex<Vec<String>>>;

pub(super) struct Bed {
    pub(super) hp: Headless,
    log: PathBuf,
    pub(super) runtime: tokio::runtime::Runtime,
    pub(super) client: zbus::Connection,
    heard: Heard,
    pipewire: Pipewire,
    sessions: u32,
    /// Last, so stopped once the compositor and its connections are.
    bus: Child,
    _dir: tempfile::TempDir,
}

impl Drop for Bed {
    fn drop(&mut self) {
        let _ = self.bus.kill();
        let _ = self.bus.wait();
    }
}

pub(super) fn start(shell: &Path) -> anyhow::Result<Bed> {
    start_on(shell, SCREEN, RendererChoice::Pixman)
}

/// The bed on a screen `size` pixels large, at scale 1, drawn by
/// `renderer`: pixman, or GLES on Mesa's software device. Never a GPU:
/// this machine's may be the live session's.
fn start_on(shell: &Path, size: (u32, u32), renderer: RendererChoice) -> anyhow::Result<Bed> {
    start_with(shell, size, renderer, |_| {})
}

/// The same, the configuration as `change` makes it.
fn start_with(
    shell: &Path,
    size: (u32, u32),
    renderer: RendererChoice,
    change: impl FnOnce(&mut Config),
) -> anyhow::Result<Bed> {
    let dir = tempfile::tempdir()?;
    let home = dir.path().join("home");
    let state = dir.path().join("state");
    for sub in [&home, &state.join("hocuspanda")] {
        std::fs::create_dir_all(sub)?;
    }
    let (bus, address) = common::private_bus(dir.path())?;
    let pipewire = Pipewire::start(&address)?;
    let log = dir.path().join("shell.log");
    let script = dir.path().join("shell");
    std::fs::write(
        &script,
        format!(
            "#!/bin/sh\nunset DBUS_SESSION_BUS_ADDRESS\n\
             export DBUS_SYSTEM_BUS_ADDRESS='unix:path=/nonexistent' \
             PIPEWIRE_REMOTE=/nonexistent HOCUS_BACKLIGHT_DIR=/nonexistent \
             LC_ALL=fr_FR.UTF-8 LANG=fr_FR.UTF-8 HOME='{home}' \
             XDG_CONFIG_HOME='{home}/.config' XDG_CACHE_HOME='{home}/.cache' \
             XDG_DATA_HOME='{home}/.local/share' XDG_DATA_DIRS='{home}/none' \
             XDG_STATE_HOME='{state}' TZ=UTC ICED_BACKEND=tiny-skia \
             RUST_LOG=warn,hocuspanda_shell=debug\n\
             exec '{shell}' \"$@\" 2>>'{log}'\n",
            home = home.display(),
            state = state.display(),
            shell = shell.display(),
            log = log.display()
        ),
    )?;
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755))?;
    let mut config = Config {
        pipewire_remote: Some(pipewire.socket.clone()),
        plain_background: true,
        ..Config::default()
    };
    change(&mut config);
    let mut hp = Headless::start_on_bus(
        HeadlessConfig {
            outputs: vec![format!("{}x{}", size.0, size.1).parse()?],
            renderer,
            render_node: None,
        },
        config,
        Some(script),
        Some(address.clone()),
    )?;
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(1)
        .enable_all()
        .build()?;
    let client = runtime.block_on(zbus::connection::Builder::address(address.as_str()).build())?;
    let heard = Heard::default();
    runtime.block_on(listen(&client, heard.clone()))?;
    let drawn = hp.dispatch_until(Duration::from_secs(20), |hp| hp.bar_commits() > 0)?;
    anyhow::ensure!(drawn, "no bar");
    let mut bed = Bed {
        hp,
        log,
        runtime,
        client,
        heard,
        pipewire,
        sessions: 0,
        bus,
        _dir: dir,
    };
    bed.served()?;
    bed.hp.pointer_move(400.0, 600.0);
    bed.idle(Duration::from_millis(300))?;
    Ok(bed)
}

/// The sessions' `Closed`, as `closed PATH`.
async fn listen(client: &zbus::Connection, heard: Heard) -> anyhow::Result<()> {
    let rule = MatchRule::builder()
        .msg_type(zbus::message::Type::Signal)
        .interface("org.freedesktop.impl.portal.Session")
        .build()?;
    let stream = MessageStream::for_match_rule(rule, client, None).await?;
    tokio::spawn(async move {
        use zbus::export::futures_core::Stream;
        let mut stream = Box::pin(stream);
        while let Some(Ok(message)) = std::future::poll_fn(|cx| stream.as_mut().poll_next(cx)).await
        {
            let header = message.header();
            if header.member().map(|m| m.as_str()) == Some("Closed")
                && let Some(path) = header.path()
            {
                heard
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .push(format!("closed {path}"));
            }
        }
    });
    Ok(())
}

type Results = HashMap<String, OwnedVariant>;

/// A stream as `Start` returned it: its node, its source type, its size
/// and its place.
type Stream = (u32, u32, Option<(i32, i32)>, Option<(i32, i32)>);

/// What `Start` answered: the response and its streams.
#[derive(Debug)]
pub(super) struct Started {
    response: u32,
    streams: Vec<Stream>,
}

impl Bed {
    pub(super) fn idle(&mut self, time: Duration) -> anyhow::Result<()> {
        self.hp.dispatch_until(time, |_| false)?;
        Ok(())
    }

    /// Waits until the portal is on the bus.
    fn served(&mut self) -> anyhow::Result<()> {
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(10) {
            let client = self.client.clone();
            let owned = self.runtime.block_on(async move {
                let dbus = zbus::fdo::DBusProxy::new(&client).await?;
                anyhow::Ok(dbus.name_has_owner(PORTAL.try_into()?).await?)
            })?;
            if owned {
                return Ok(());
            }
            self.idle(Duration::from_millis(50))?;
        }
        anyhow::bail!("the portal is not served")
    }

    fn call(
        &mut self,
        method: &str,
        body: impl serde::Serialize + zbus::zvariant::DynamicType + Send + Sync + 'static,
    ) -> anyhow::Result<(u32, Results)> {
        let client = self.client.clone();
        let method = method.to_owned();
        self.runtime.block_on(async move {
            let reply = client
                .call_method(Some(PORTAL), PATH, Some(CAST), method.as_str(), &body)
                .await?;
            anyhow::Ok(reply.body().deserialize::<(u32, Results)>()?)
        })
    }

    /// A session asking for `types` with `cursor` (none: not said); its
    /// path.
    fn session(&mut self, types: u32, cursor: Option<u32>) -> anyhow::Result<String> {
        self.sessions += 1;
        let n = self.sessions;
        let session = format!("{PATH}/session/1_1/s{n}");
        let created = self.call(
            "CreateSession",
            (
                OwnedObjectPath::try_from(format!("{PATH}/request/1_1/c{n}"))?,
                OwnedObjectPath::try_from(session.as_str())?,
                "org.mozilla.firefox".to_owned(),
                HashMap::<String, OwnedVariant>::new(),
            ),
        )?;
        anyhow::ensure!(created.0 == 0, "CreateSession: {created:?}");
        let mut options: HashMap<String, OwnedVariant> = HashMap::new();
        options.insert("types".into(), OwnedVariant::try_from(Variant::U32(types))?);
        if let Some(cursor) = cursor {
            options.insert(
                "cursor_mode".into(),
                OwnedVariant::try_from(Variant::U32(cursor))?,
            );
        }
        let selected = self.call(
            "SelectSources",
            (
                OwnedObjectPath::try_from(format!("{PATH}/request/1_1/l{n}"))?,
                OwnedObjectPath::try_from(session.as_str())?,
                "org.mozilla.firefox".to_owned(),
                options,
            ),
        )?;
        anyhow::ensure!(selected.0 == 0, "SelectSources: {selected:?}");
        Ok(session)
    }

    /// `Start` on `session`, the chooser answered by `answer` once it shows
    /// and holds the keyboard.
    fn start(&mut self, session: &str, answer: impl FnOnce(&mut Self)) -> anyhow::Result<Started> {
        let n = self.sessions;
        let client = self.client.clone();
        let body = (
            OwnedObjectPath::try_from(format!("{PATH}/request/1_1/t{n}"))?,
            OwnedObjectPath::try_from(session)?,
            "org.mozilla.firefox".to_owned(),
            String::new(),
            HashMap::<String, OwnedVariant>::new(),
        );
        let task = self.runtime.spawn(async move {
            let reply = client
                .call_method(Some(PORTAL), PATH, Some(CAST), "Start", &body)
                .await?;
            anyhow::Ok(reply.body().deserialize::<(u32, Results)>()?)
        });
        let shown = self.hp.dispatch_until(Duration::from_secs(15), |hp| {
            hp.share_choosing().is_some()
                && hp.keyboard_layer().as_deref() == Some(hocus_link::SHARE_CHOOSER_NAMESPACE)
        })?;
        anyhow::ensure!(shown, "no chooser:\n{}", self.log());
        self.logged("the share's chooser shows it")?;
        answer(self);
        let done = self
            .hp
            .dispatch_until(Duration::from_secs(15), |_| task.is_finished())?;
        anyhow::ensure!(done, "Start never answered:\n{}", self.log());
        let (response, results) = self.runtime.block_on(task)??;
        let streams = match results.get("streams") {
            Some(v) => {
                let list = <Vec<(u32, HashMap<String, OwnedVariant>)>>::try_from(v.try_clone()?)?;
                list.into_iter()
                    .map(|(node, props)| {
                        let kind = props
                            .get("source_type")
                            .and_then(|v| u32::try_from(&**v).ok())
                            .unwrap_or(0);
                        let pair = |key: &str| {
                            props
                                .get(key)
                                .and_then(|v| <(i32, i32)>::try_from(v.try_clone().ok()?).ok())
                        };
                        (node, kind, pair("size"), pair("position"))
                    })
                    .collect()
            }
            None => Vec::new(),
        };
        Ok(Started { response, streams })
    }

    fn key(&mut self, code: u32) {
        self.hp.key(code, true);
        self.hp.key(code, false);
    }

    fn shares(&self) -> Vec<ShareInfo> {
        self.hp.shares()
    }

    /// Waits until the test heard session `session` closed.
    fn closed(&mut self, session: &str) -> anyhow::Result<()> {
        let said = format!("closed {session}");
        let heard = self.heard.clone();
        let done = self.hp.dispatch_until(Duration::from_secs(10), |_| {
            heard
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .contains(&said)
        })?;
        anyhow::ensure!(done, "not {said:?}: {:?}", self.heard);
        Ok(())
    }

    fn log(&self) -> String {
        let text =
            String::from_utf8_lossy(&std::fs::read(&self.log).unwrap_or_default()).into_owned();
        let mut out = String::with_capacity(text.len());
        let mut chars = text.chars();
        while let Some(c) = chars.next() {
            if c == '\u{1b}' {
                for c in chars.by_ref() {
                    if c.is_ascii_alphabetic() {
                        break;
                    }
                }
            } else {
                out.push(c);
            }
        }
        out
    }

    pub(super) fn logged(&mut self, what: &str) -> anyhow::Result<()> {
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(15) {
            if self.log().contains(what) {
                return Ok(());
            }
            self.idle(Duration::from_millis(50))?;
        }
        anyhow::bail!("the shell did not log {what:?}:\n{}", self.log())
    }

    /// A click there, once the shell's surfaces there are drawn
    /// ([`common::click`]).
    fn click(&mut self, at: (f64, f64)) -> anyhow::Result<()> {
        common::click(&mut self.hp, at)
    }

    /// The application ends `session`.
    pub(super) fn end(&self, session: &str) -> anyhow::Result<()> {
        self.runtime.block_on(self.client.call_method(
            Some(PORTAL),
            session,
            Some("org.freedesktop.impl.portal.Session"),
            "Close",
            &(),
        ))?;
        Ok(())
    }

    /// A screen shared (Enter on the chooser of a monitors' request).
    pub(super) fn share_screen(&mut self) -> anyhow::Result<(String, Started)> {
        let session = self.session(hocus_link::SHARE_MONITOR, None)?;
        let started = self.start(&session, |bed| bed.key(KEY_ENTER))?;
        anyhow::ensure!(started.response == 0, "{started:?}");
        Ok((session, started))
    }

    /// The pixel at (`x`, `y`) of the screen, as `0xAARRGGBB`.
    fn pixel(&mut self, x: usize, y: usize) -> anyhow::Result<u32> {
        let (w, _, pixels) = self.hp.screenshot(0)?;
        let at = (y * w as usize + x) * 4;
        let [b, g, r, a] = [pixels[at], pixels[at + 1], pixels[at + 2], pixels[at + 3]];
        Ok(u32::from_be_bytes([a, r, g, b]))
    }
}

/// Whether `pixel` (`0xAARRGGBB`) is the ring's blue, or near it.
fn blue(pixel: u32) -> bool {
    let [_, r, g, b] = pixel.to_be_bytes();
    b > 150 && b > r + 60 && g > r
}

#[test]
fn a_request_shows_the_chooser_and_returns_the_screen_chosen() -> anyhow::Result<()> {
    let Some(shell) = ready() else {
        return Ok(());
    };
    let mut bed = start(&shell)?;
    let (_, started) = bed.share_screen()?;
    // The chooser said who asks, on its screens' tab, the screen chosen.
    let log = bed.log();
    assert!(log.contains("Firefox veut voir ton écran"), "{log}");
    assert!(log.contains("[Écrans]"), "{log}");
    assert!(log.contains("(Écran externe · 1920 × 1080)"), "{log}");
    assert!(log.contains("[x] Montrer le pointeur"), "{log}");
    let [(node, kind, size, position)] = started.streams.as_slice() else {
        anyhow::bail!("{started:?}");
    };
    assert!(*node > 0);
    assert_eq!(*kind, hocus_link::SHARE_MONITOR);
    assert_eq!(*size, Some((1920, 1080)));
    assert_eq!(*position, Some((0, 0)));
    let shares = bed.shares();
    assert_eq!(shares.len(), 1);
    assert_eq!(shares[0].source, ShareSource::Screen("HEADLESS-1".into()));
    assert!(shares[0].pointer);
    assert_eq!(bed.hp.share_choosing(), None);
    assert!(
        bed.hp
            .layer_rects(hocus_link::SHARE_CHOOSER_NAMESPACE)
            .is_empty()
            || {
                bed.idle(Duration::from_millis(300))?;
                bed.hp
                    .layer_rects(hocus_link::SHARE_CHOOSER_NAMESPACE)
                    .is_empty()
            }
    );
    Ok(())
}

#[test]
fn a_request_for_windows_returns_the_window_chosen_with_its_ring() -> anyhow::Result<()> {
    let Some(shell) = ready() else {
        return Ok(());
    };
    let mut bed = start(&shell)?;
    let rect = common::open(&mut bed.hp, "test.shared", (600, 400))?;
    bed.idle(Duration::from_millis(200))?;
    let session = bed.session(hocus_link::SHARE_WINDOW, Some(1))?;
    let started = bed.start(&session, |bed| bed.key(KEY_ENTER))?;
    assert_eq!(started.response, 0, "{started:?}");
    let log = bed.log();
    assert!(log.contains("[Fenêtres]"), "{log}");
    assert!(log.contains("· ce bureau)"), "{log}");
    // The application asked for the pointer hidden: off by default.
    assert!(log.contains("[ ] Montrer le pointeur"), "{log}");
    let [(_, kind, size, position)] = started.streams.as_slice() else {
        anyhow::bail!("{started:?}");
    };
    assert_eq!(*kind, hocus_link::SHARE_WINDOW);
    assert_eq!(*size, Some((rect.width, rect.height)));
    assert_eq!(*position, None);
    let shares = bed.shares();
    assert!(matches!(shares[0].source, ShareSource::Window(_)));
    assert!(!shares[0].pointer);
    // Its ring, 2 px outside its edge, on the screen.
    bed.idle(Duration::from_millis(300))?;
    let mid = (rect.y + rect.height / 2) as usize;
    let outside = bed.pixel(rect.x as usize - 1, mid)?;
    assert!(blue(outside), "{outside:08x}");
    let inside = bed.pixel(rect.x as usize + 20, mid)?;
    assert_eq!(inside, WINDOW_COLOUR);
    Ok(())
}

#[test]
fn cancelling_the_chooser_returns_the_cancel_response() -> anyhow::Result<()> {
    let Some(shell) = ready() else {
        return Ok(());
    };
    let mut bed = start(&shell)?;
    let session = bed.session(hocus_link::SHARE_MONITOR | hocus_link::SHARE_WINDOW, None)?;
    let started = bed.start(&session, |bed| bed.key(KEY_ESC))?;
    assert_eq!(started.response, 1, "{started:?}");
    assert!(started.streams.is_empty());
    assert!(bed.shares().is_empty());
    assert_eq!(bed.hp.share_choosing(), None);
    Ok(())
}

/// A consumer of a PipeWire node, on a thread of its own: its frames'
/// size and pixels (B, G, R, x).
struct Consumer {
    frames: mpsc::Receiver<((u32, u32), Vec<u8>)>,
    quit: pipewire::channel::Sender<()>,
}

impl Drop for Consumer {
    fn drop(&mut self) {
        let _ = self.quit.send(());
    }
}

/// The consumer's node's name, to find it in the registry.
const CONSUMER: &str = "hocus-test-consumer";

/// The ports the consumer's registry announced, by node, and its link once
/// made.
#[derive(Default)]
struct Ports {
    consumer: Option<u32>,
    /// (node, port), output then input.
    outputs: Vec<(u32, u32)>,
    inputs: Vec<(u32, u32)>,
    link: Option<pipewire::link::Link>,
}

impl Ports {
    fn heard(
        &mut self,
        global: &pipewire::registry::GlobalObject<&pipewire::spa::utils::dict::DictRef>,
    ) {
        use pipewire::types::ObjectType;
        let Some(props) = global.props else { return };
        match global.type_ {
            ObjectType::Node if props.get("node.name") == Some(CONSUMER) => {
                self.consumer = Some(global.id);
            }
            ObjectType::Port => {
                let Some(node) = props.get("node.id").and_then(|n| n.parse().ok()) else {
                    return;
                };
                match props.get("port.direction") {
                    Some("out") => self.outputs.push((node, global.id)),
                    Some("in") => self.inputs.push((node, global.id)),
                    _ => {}
                }
            }
            _ => {}
        }
    }

    /// The consumer's input port (its node, the port) and node `from`'s
    /// output port, once both are known.
    fn pair(&self, from: u32) -> Option<((u32, u32), u32)> {
        let consumer = self.consumer?;
        let input = *self.inputs.iter().find(|(n, _)| *n == consumer)?;
        let output = self.outputs.iter().find(|(n, _)| *n == from)?.1;
        Some((input, output))
    }
}

fn consume(remote: &Path, node: u32) -> anyhow::Result<Consumer> {
    consume_with(remote, node, true)
}

/// The same; `take`: whether it takes the buffers it is given (one that
/// does not leaves the stream none free, as a consumer far behind).
fn consume_with(remote: &Path, node: u32, take: bool) -> anyhow::Result<Consumer> {
    use pipewire as pw;
    use pw::spa::{
        self,
        pod::{ChoiceValue, Object, Pod, Property, PropertyFlags, Value},
        utils::{Choice, ChoiceEnum, ChoiceFlags, Fraction, Rectangle},
    };
    let (tx, frames) = mpsc::channel();
    let (quit, quitting) = pw::channel::channel::<()>();
    let remote = remote.to_string_lossy().into_owned();
    std::thread::spawn(move || -> Result<(), pw::Error> {
        pw::init();
        let mainloop = pw::main_loop::MainLoopRc::new(None)?;
        let context = pw::context::ContextRc::new(&mainloop, None)?;
        let core = context.connect_rc(Some(pw::properties::properties! {
            *pw::keys::REMOTE_NAME => remote,
        }))?;
        let stream = pw::stream::StreamRc::new(
            core.clone(),
            "test-consumer",
            pw::properties::properties! {
                *pw::keys::NODE_NAME => CONSUMER,
                *pw::keys::MEDIA_TYPE => "Video",
                *pw::keys::MEDIA_CATEGORY => "Capture",
                *pw::keys::MEDIA_ROLE => "Screen",
            },
        )?;
        // The share's node's output port linked to the consumer's input
        // port once the registry has announced both, as `pw-link` does.
        let ports = Rc::new(RefCell::new(Ports::default()));
        let registry = core.get_registry_rc()?;
        let _registry = registry
            .add_listener_local()
            .global(move |global| {
                let mut ports = ports.borrow_mut();
                ports.heard(global);
                if ports.link.is_some() {
                    return;
                }
                let Some((input, output)) = ports.pair(node) else {
                    return;
                };
                match core.create_object::<pw::link::Link>(
                    "link-factory",
                    &pw::properties::properties! {
                        *pw::keys::LINK_OUTPUT_NODE => node.to_string(),
                        *pw::keys::LINK_OUTPUT_PORT => output.to_string(),
                        *pw::keys::LINK_INPUT_NODE => input.0.to_string(),
                        *pw::keys::LINK_INPUT_PORT => input.1.to_string(),
                    },
                ) {
                    Ok(link) => ports.link = Some(link),
                    Err(e) => eprintln!("the consumer could not be linked to node {node}: {e}"),
                }
            })
            .register();
        let size = Arc::new(Mutex::new((0u32, 0u32)));
        let seen = size.clone();
        let _listener = stream
            .add_local_listener::<()>()
            .param_changed(move |_, _, id, param| {
                let Some(param) = param else { return };
                if id != spa::param::ParamType::Format.as_raw() {
                    return;
                }
                let mut info = spa::param::video::VideoInfoRaw::default();
                if info.parse(param).is_ok() {
                    *seen.lock().unwrap_or_else(PoisonError::into_inner) =
                        (info.size().width, info.size().height);
                }
            })
            .process(move |stream, _| {
                if !take {
                    return;
                }
                let Some(mut buffer) = stream.dequeue_buffer() else {
                    return;
                };
                let (w, h) = *size.lock().unwrap_or_else(PoisonError::into_inner);
                if let Some(data) = buffer.datas_mut().first_mut() {
                    let len = data.chunk().size() as usize;
                    if let Some(bytes) = data.data()
                        && len > 0
                    {
                        let _ = tx.send(((w, h), bytes[..len.min(bytes.len())].to_vec()));
                    }
                }
            })
            .register()?;
        let id = |v: u32| Value::Id(spa::utils::Id(v));
        let prop = |key: spa::param::format::FormatProperties, value: Value| Property {
            key: key.as_raw(),
            flags: PropertyFlags::empty(),
            value,
        };
        use spa::param::format::{FormatProperties as F, MediaSubtype, MediaType};
        use spa::param::video::VideoFormat;
        let object = Object {
            type_: spa::utils::SpaTypes::ObjectParamFormat.as_raw(),
            id: spa::param::ParamType::EnumFormat.as_raw(),
            properties: vec![
                prop(F::MediaType, id(MediaType::Video.as_raw())),
                prop(F::MediaSubtype, id(MediaSubtype::Raw.as_raw())),
                prop(
                    F::VideoFormat,
                    Value::Choice(ChoiceValue::Id(Choice(
                        ChoiceFlags::empty(),
                        ChoiceEnum::Enum {
                            default: spa::utils::Id(VideoFormat::BGRx.as_raw()),
                            alternatives: vec![
                                spa::utils::Id(VideoFormat::BGRx.as_raw()),
                                spa::utils::Id(VideoFormat::BGRA.as_raw()),
                            ],
                        },
                    ))),
                ),
                prop(
                    F::VideoSize,
                    Value::Choice(ChoiceValue::Rectangle(Choice(
                        ChoiceFlags::empty(),
                        ChoiceEnum::Range {
                            default: Rectangle {
                                width: 1920,
                                height: 1080,
                            },
                            min: Rectangle {
                                width: 1,
                                height: 1,
                            },
                            max: Rectangle {
                                width: 8192,
                                height: 8192,
                            },
                        },
                    ))),
                ),
                prop(
                    F::VideoFramerate,
                    Value::Choice(ChoiceValue::Fraction(Choice(
                        ChoiceFlags::empty(),
                        ChoiceEnum::Range {
                            default: Fraction { num: 30, denom: 1 },
                            min: Fraction { num: 0, denom: 1 },
                            max: Fraction { num: 120, denom: 1 },
                        },
                    ))),
                ),
            ],
        };
        let bytes = spa::pod::serialize::PodSerializer::serialize(
            std::io::Cursor::new(Vec::new()),
            &Value::Object(object),
        )
        .map(|(c, _)| c.into_inner())
        .unwrap_or_default();
        let Some(pod) = Pod::from_bytes(&bytes) else {
            return Err(pw::Error::CreationFailed);
        };
        stream.connect(
            spa::utils::Direction::Input,
            None,
            pw::stream::StreamFlags::MAP_BUFFERS,
            &mut [pod],
        )?;
        let weak = mainloop.downgrade();
        let _quit = quitting.attach(mainloop.loop_(), move |()| {
            if let Some(mainloop) = weak.upgrade() {
                mainloop.quit();
            }
        });
        mainloop.run();
        Ok(())
    });
    Ok(Consumer { frames, quit })
}

#[test]
fn the_shared_screen_has_its_ring_never_in_its_stream() -> anyhow::Result<()> {
    let Some(shell) = ready() else {
        return Ok(());
    };
    let mut bed = start(&shell)?;
    let (_, started) = bed.share_screen()?;
    bed.idle(Duration::from_millis(300))?;
    // The ring, 2 px around the screen's edge, on the screen.
    let edge = bed.pixel(1, 540)?;
    assert!(blue(edge), "{edge:08x}");
    let node = started.streams[0].0;
    let consumer = consume(&bed.pipewire.socket, node)?;
    let start = Instant::now();
    let frame = loop {
        anyhow::ensure!(
            start.elapsed() < Duration::from_secs(15),
            "no frame came (frames sent: {}, {:?})",
            bed.hp.share_frames(),
            bed.shares()
        );
        bed.idle(Duration::from_millis(50))?;
        if let Ok(frame) = consumer.frames.try_recv() {
            break frame;
        }
    };
    let ((w, h), pixels) = frame;
    assert_eq!((w, h), SCREEN);
    // No ring in it: the edge is the desktop's.
    let at = (540 * w as usize + 1) * 4;
    let px = u32::from_be_bytes([0xff, pixels[at + 2], pixels[at + 1], pixels[at]]);
    assert!(!blue(px), "{px:08x}");
    // And the rest is the screen's.
    let screen = bed.pixel(300, 540)?;
    let at = (540 * w as usize + 300) * 4;
    let same = u32::from_be_bytes([0xff, pixels[at + 2], pixels[at + 1], pixels[at]]);
    assert_eq!(same & 0xffffff, screen & 0xffffff);
    Ok(())
}

/// The screen light while the camera is in use (#619) lights the shared
/// screen's edges, never its stream's frames.
#[test]
fn the_screen_light_is_never_in_a_share() -> anyhow::Result<()> {
    let Some(shell) = ready() else {
        return Ok(());
    };
    let mut bed = start(&shell)?;
    // As the shell says it: an application uses the camera, no window of
    // its own here, the focused screen lights.
    bed.hp.camera_users(vec![hocus_link::CameraUser {
        app: "Visio".to_owned(),
        ids: vec!["visio".to_owned()],
    }]);
    let lit = bed.hp.dispatch_until(common::WAIT, |hp| {
        hp.screen_light()
            .first()
            .is_some_and(|(_, level)| *level >= 1.0)
    })?;
    anyhow::ensure!(lit, "no light: {:?}", bed.hp.screen_light());
    let (_, started) = bed.share_screen()?;
    bed.idle(Duration::from_millis(300))?;
    // 10 px in from the left edge, past the share's ring (the light
    // leaves the bar's column, on the right, as it is).
    let (x, y) = (10, 540);
    let [_, r, ..] = bed.pixel(x, y)?.to_be_bytes();
    let node = started.streams[0].0;
    let consumer = consume(&bed.pipewire.socket, node)?;
    let start = Instant::now();
    let ((w, _), pixels) = loop {
        anyhow::ensure!(
            start.elapsed() < Duration::from_secs(15),
            "no frame came (frames sent: {})",
            bed.hp.share_frames()
        );
        bed.idle(Duration::from_millis(50))?;
        if let Ok(frame) = consumer.frames.try_recv() {
            break frame;
        }
    };
    let at = (y * w as usize + x) * 4;
    let shared = pixels[at + 2];
    // The screen lit there, the frame the desktop's dark background.
    assert!(r > 60 && shared < 40, "the screen {r}, the frame {shared}");
    Ok(())
}

/// A share's frame: its size and its BGRx pixels.
type Frame = ((u32, u32), Vec<u8>);

/// A share's frame once a stroke drawn across the shared screen shows in
/// it (docs/design/ink.md), and where the stroke runs.
fn shared_stroke(bed: &mut Bed) -> anyhow::Result<(Frame, [(usize, usize); 3])> {
    use common::{BTN_LEFT, KEY_LEFTMETA};
    let (_, started) = bed.share_screen()?;
    bed.idle(Duration::from_millis(300))?;
    let consumer = consume(&bed.pipewire.socket, started.streams[0].0)?;
    // `Super`+drag across the screen, and the pointer out of the way.
    bed.hp.key(KEY_LEFTMETA, true);
    bed.hp.pointer_move(300.0, 700.0);
    bed.hp.button(BTN_LEFT, true);
    for i in 1..=150 {
        let t = f64::from(i) / 150.0;
        bed.hp.pointer_move(300.0 + 1000.0 * t, 700.0 - 400.0 * t);
    }
    bed.hp.button(BTN_LEFT, false);
    bed.hp.key(KEY_LEFTMETA, false);
    bed.hp.pointer_move(100.0, 1000.0);
    let on = [(400, 660), (800, 500), (1200, 340)];
    let is_red = |pixels: &[u8], w: u32, (x, y): (usize, usize)| {
        let at = (y * w as usize + x) * 4;
        let (b, g, r) = (pixels[at], pixels[at + 1], pixels[at + 2]);
        r > 200 && g < 140 && b < 150
    };
    let start = Instant::now();
    loop {
        anyhow::ensure!(
            start.elapsed() < Duration::from_secs(15),
            "no frame with the stroke came (frames sent: {})",
            bed.hp.share_frames()
        );
        bed.idle(Duration::from_millis(50))?;
        while let Ok(((w, h), pixels)) = consumer.frames.try_recv() {
            if pixels.len() >= (w * h * 4) as usize && on.iter().all(|p| is_red(&pixels, w, *p)) {
                return Ok((((w, h), pixels), on));
            }
        }
    }
}

#[test]
fn the_strokes_are_in_the_shared_screens_frames() -> anyhow::Result<()> {
    let Some(shell) = ready() else {
        return Ok(());
    };
    let mut bed = start(&shell)?;
    let (((w, h), _), on) = shared_stroke(&mut bed)?;
    assert_eq!((w, h), SCREEN);
    // As on the screen.
    for (x, y) in on {
        let [_, r, g, b] = bed.pixel(x, y)?.to_be_bytes();
        assert!(r > 200 && g < 140 && b < 150, "{:?}", (r, g, b));
    }
    Ok(())
}

/// The pull request's screenshot of a share's frame showing a stroke,
/// written to `$HOCUS_SHOTS` when it names a folder. Run by hand
/// (`--run-ignored only`).
#[test]
#[ignore = "writes the pull request's screenshot"]
fn screenshot_of_a_shared_stroke_for_the_pull_request() -> anyhow::Result<()> {
    let Some(out) = std::env::var_os("HOCUS_SHOTS").map(PathBuf::from) else {
        return Ok(());
    };
    let Some(shell) = ready() else {
        return Ok(());
    };
    let mut bed = start(&shell)?;
    let (((w, h), pixels), _) = shared_stroke(&mut bed)?;
    let rgba: Vec<u8> = pixels
        .as_chunks::<4>()
        .0
        .iter()
        .take((w * h) as usize)
        .flat_map(|p| [p[2], p[1], p[0], 255])
        .collect();
    let image = image::RgbaImage::from_raw(w, h, rgba)
        .ok_or_else(|| anyhow::anyhow!("a frame of the wrong size"))?;
    std::fs::create_dir_all(&out)?;
    image.save(out.join("share-frame.png"))?;
    Ok(())
}

#[test]
fn a_frame_handed_over_has_none_of_its_bytes_copied_on_the_loop() -> anyhow::Result<()> {
    let Some(shell) = ready() else {
        return Ok(());
    };
    // The maintainer's screen: a frame is 16 MB.
    let mut bed = start_on(&shell, (2560, 1600), RendererChoice::Pixman)?;
    let (_, started) = bed.share_screen()?;
    let consumer = consume(&bed.pipewire.socket, started.streams[0].0)?;
    let start = Instant::now();
    let mut got = 0;
    let mut x = 300.0;
    while got < 5 {
        anyhow::ensure!(
            start.elapsed() < Duration::from_secs(20),
            "{got} frames came (sent: {})",
            bed.hp.share_frames()
        );
        // The pointer moves: each frame is new.
        x += 40.0;
        bed.hp.pointer_move(x, 800.0);
        bed.idle(Duration::from_millis(60))?;
        while let Ok(((w, h), pixels)) = consumer.frames.try_recv() {
            assert_eq!((w, h), (2560, 1600));
            assert!(pixels.len() >= 2560 * 1600 * 4);
            got += 1;
        }
    }
    // Handing a frame over is lending its pixels, never copying them:
    // the streams' thread copies them into PipeWire's buffers.
    assert_eq!(bed.hp.share_copied_on_loop(), 0);
    // A timing, reported only: wall-clock time on a loaded machine is no
    // budget.
    eprintln!(
        "the longest hand-over took the loop {:?} ({} frames)",
        bed.hp.share_lend_most(),
        bed.hp.share_frames()
    );
    Ok(())
}

/// The GPU's way (GLES): the frame read back into a pixel buffer, which a
/// thread of its own maps and lends; on Mesa's software device, never a
/// GPU. Its frames come whole and upright, in the screen's colours.
#[test]
fn on_gles_the_read_back_thread_hands_the_frames_over() -> anyhow::Result<()> {
    let Some(shell) = ready() else {
        return Ok(());
    };
    let mut bed = start_on(&shell, SCREEN, RendererChoice::GlesSoftware)
        .context("this test needs GLES on Mesa's software device (libegl-mesa0, libgles2)")?;
    let (_, started) = bed.share_screen()?;
    let consumer = consume(&bed.pipewire.socket, started.streams[0].0)?;
    let start = Instant::now();
    let mut x = 300.0;
    let frame = loop {
        anyhow::ensure!(
            start.elapsed() < Duration::from_secs(20),
            "no frame came (sent: {})",
            bed.hp.share_frames()
        );
        x += 20.0;
        bed.hp.pointer_move(x, 800.0);
        bed.idle(Duration::from_millis(80))?;
        if let Ok(frame) = consumer.frames.try_recv() {
            break frame;
        }
    };
    let ((w, h), pixels) = frame;
    assert_eq!((w, h), SCREEN);
    // Upright and in its colours: a pixel of the screen's top and one of
    // its bottom, as the screen shows them.
    bed.hp.pointer_move(1500.0, 300.0);
    bed.idle(Duration::from_millis(200))?;
    for (px, py) in [(300usize, 40usize), (300, 1040)] {
        let screen = bed.pixel(px, py)? & 0x00ff_ffff;
        let at = (py * w as usize + px) * 4;
        let streamed = u32::from_be_bytes([0, pixels[at + 2], pixels[at + 1], pixels[at]]);
        let close = screen
            .to_be_bytes()
            .iter()
            .zip(streamed.to_be_bytes())
            .all(|(a, b)| a.abs_diff(b) <= 8);
        assert!(
            close,
            "({px}, {py}): screen {screen:06x}, stream {streamed:06x}"
        );
    }
    // Mapped and lent on the read-back thread: nothing copied on the loop.
    assert_eq!(bed.hp.share_copied_on_loop(), 0);
    Ok(())
}

#[test]
fn the_bars_sign_shows_and_stopping_ends_the_session() -> anyhow::Result<()> {
    let Some(shell) = ready() else {
        return Ok(());
    };
    let mut bed = start(&shell)?;
    let (session, _) = bed.share_screen()?;
    let shown = bed.hp.dispatch_until(Duration::from_secs(10), |hp| {
        !hp.layer_rects(hocus_link::IN_USE_NAMESPACE).is_empty()
    })?;
    anyhow::ensure!(shown, "no sign");
    bed.idle(Duration::from_millis(300))?;
    let (_, sign) = bed.hp.layer_rects(hocus_link::IN_USE_NAMESPACE)[0].clone();
    // Under the clock, in the full bar.
    assert!(sign.y < 200, "{sign:?}");
    // A click on it opens its popover.
    bed.click((
        f64::from(sign.x + sign.width / 2),
        f64::from(sign.y + sign.height / 2),
    ))?;
    let open = bed.hp.dispatch_until(Duration::from_secs(10), |hp| {
        !hp.popover_surfaces().is_empty()
    })?;
    anyhow::ensure!(open, "no popover:\n{}", bed.log());
    // Its line in the sign's popover (5.12): who, what, since when.
    bed.logged("the in-use popover shows it")?;
    let log = bed.log();
    assert!(log.contains("\"Firefox\""), "{log}");
    assert!(
        log.contains("Écran · partage l'écran « HEADLESS-1 » · depuis "),
        "{log}"
    );
    assert!(log.contains("Les notifications attendent la fin"), "{log}");
    bed.idle(Duration::from_millis(300))?;
    let (_, popover) = bed.hp.popover_surfaces()[0].clone();
    // Its button, the last of it.
    bed.click((
        f64::from(popover.x + popover.width / 2),
        f64::from(popover.y + popover.height - 13 - 15),
    ))?;
    bed.closed(&session)?;
    let gone = bed.hp.dispatch_until(Duration::from_secs(10), |hp| {
        hp.shares().is_empty() && hp.layer_rects(hocus_link::IN_USE_NAMESPACE).is_empty()
    })?;
    anyhow::ensure!(gone, "still {:?}", bed.shares());
    Ok(())
}

#[test]
fn notifications_are_held_while_sharing_and_summed_up_at_its_end() -> anyhow::Result<()> {
    let Some(shell) = ready() else {
        return Ok(());
    };
    let mut bed = start(&shell)?;
    bed.logged("the notifications are served")?;
    let (session, _) = bed.share_screen()?;
    bed.logged("the screen is shared: bubbles are held")?;
    for app in ["Slack", "Slack", "Signal"] {
        let client = bed.client.clone();
        bed.runtime.block_on(async move {
            client
                .call_method(
                    Some("org.freedesktop.Notifications"),
                    "/org/freedesktop/Notifications",
                    Some("org.freedesktop.Notifications"),
                    "Notify",
                    &(
                        app,
                        0u32,
                        "",
                        "Camille",
                        "Un message",
                        Vec::<String>::new(),
                        HashMap::<&str, OwnedVariant>::new(),
                        -1i32,
                    ),
                )
                .await
        })?;
    }
    bed.idle(Duration::from_millis(500))?;
    assert!(bed.hp.bubble_surfaces().is_empty(), "held: no bubble");
    bed.end(&session)?;
    let summed = bed.hp.dispatch_until(Duration::from_secs(10), |hp| {
        hp.bubble_surfaces().len() == 1
    })?;
    anyhow::ensure!(summed, "no summary:\n{}", bed.log());
    bed.logged("the summary of what was held")?;
    let log = bed.log();
    assert!(
        log.contains("title=\"3 notifications pendant le partage\""),
        "{log}"
    );
    assert!(
        log.contains("body=\"Slack (2), Signal · dans l'historique\""),
        "{log}"
    );
    // The journal says why each made no bubble, and what showed instead,
    // never what they said (#710).
    let held = log
        .lines()
        .filter(|l| l.contains("a notification's bubble held: the screen is shared"))
        .collect::<Vec<_>>();
    assert_eq!(held.len(), 3, "{log}");
    assert!(held.iter().all(|l| !l.contains("Camille")), "{held:?}");
    assert!(log.contains("a notification's bubble shows id=0 "), "{log}");
    assert!(bed.shares().is_empty());
    Ok(())
}

#[test]
fn a_shared_window_closing_ends_its_share() -> anyhow::Result<()> {
    let Some(shell) = ready() else {
        return Ok(());
    };
    let mut bed = start(&shell)?;
    let (_, handle) = common::open_with(&mut bed.hp, "test.closing", (500, 300), false)?;
    bed.idle(Duration::from_millis(200))?;
    let session = bed.session(hocus_link::SHARE_WINDOW, None)?;
    let started = bed.start(&session, |bed| bed.key(KEY_ENTER))?;
    assert_eq!(started.response, 0, "{started:?}");
    assert_eq!(bed.shares().len(), 1);
    handle.commands.send(common::Command::Close)?;
    bed.closed(&session)?;
    assert!(bed.shares().is_empty());
    Ok(())
}

/// A window covered whole, but shared, is seen by those it is shared
/// with: never suspended (#1022). Its share ended, it is, 2 s on; the
/// overview showing it, it is woken.
#[test]
fn a_covered_window_shared_is_not_suspended() -> anyhow::Result<()> {
    const KEY_W: u32 = 17;
    let Some(shell) = ready() else {
        return Ok(());
    };
    let mut bed = start(&shell)?;
    let (_, under) = common::open_with(&mut bed.hp, "test.under", (500, 300), false)?;
    bed.idle(Duration::from_millis(200))?;
    let session = bed.session(hocus_link::SHARE_WINDOW, None)?;
    let started = bed.start(&session, |bed| bed.key(KEY_ENTER))?;
    assert_eq!(started.response, 0, "{started:?}");
    let id = |hp: &Headless, app_id: &str| {
        hp.all_windows()
            .into_iter()
            .find(|w| w.1.as_deref() == Some(app_id))
            .map(|w| w.0)
            .with_context(|| format!("no window {app_id}"))
    };
    let under_id = id(&bed.hp, "test.under")?;
    let rect = hocus_compositor::model::Rect::new(400, 300, 500, 300);
    bed.hp.place_window(under_id, rect);
    common::wait_for_rect(&mut bed.hp, "test.under", rect)?;
    let (_, over) = common::open_with(&mut bed.hp, "test.over", (1200, 800), false)?;
    let cover = hocus_compositor::model::Rect::new(200, 150, 1200, 800);
    bed.hp.place_window(id(&bed.hp, "test.over")?, cover);
    common::wait_for_rect(&mut bed.hp, "test.over", cover)?;
    over.commands.send(common::Command::Opaque)?;
    let covered = bed
        .hp
        .dispatch_until(common::WAIT, |hp| hp.window_unseen(under_id))?;
    anyhow::ensure!(covered, "the window under was never judged covered");
    // Twice as long as a window not shared waits.
    let told = bed
        .hp
        .dispatch_until(Duration::from_secs(4), |_| under.is_suspended())?;
    anyhow::ensure!(!told, "suspended while shared: {:?}", under.configured());

    bed.end(&session)?;
    let ended = bed
        .hp
        .dispatch_until(common::WAIT, |hp| hp.shares().is_empty())?;
    anyhow::ensure!(ended, "the share never ended");
    let told = bed
        .hp
        .dispatch_until(common::WAIT, |_| under.is_suspended())?;
    anyhow::ensure!(
        told,
        "never suspended once no longer shared: {:?}",
        under.configured()
    );
    common::chord(&mut bed.hp, &[common::KEY_LEFTMETA, KEY_W]);
    anyhow::ensure!(bed.hp.overview() == Some(true), "no overview");
    let woke = bed
        .hp
        .dispatch_until(common::WAIT, |_| !under.is_suspended())?;
    anyhow::ensure!(woke, "suspended in the overview: {:?}", under.configured());
    Ok(())
}

/// The chooser in its main state (screens and windows asked, a window
/// open), for the widget kit's side-by-sides (#772).
#[test]
#[ignore = "writes screenshots under HOCUS_KIT_SHOTS"]
fn kit_shot() -> anyhow::Result<()> {
    let Some(shell) = ready() else {
        return Ok(());
    };
    let mut bed = start(&shell)?;
    common::open(&mut bed.hp, "test.shared", (600, 400))?;
    bed.idle(Duration::from_millis(200))?;
    let session = bed.session(hocus_link::SHARE_MONITOR | hocus_link::SHARE_WINDOW, None)?;
    let mut shot = Ok(());
    bed.start(&session, |bed| {
        bed.hp.pointer_move(1900.0, 1070.0);
        shot = common::layer_shot(&mut bed.hp, hocus_link::SHARE_CHOOSER_NAMESPACE, "share");
        bed.key(KEY_ESC);
    })?;
    shot
}

/// The pull request's screenshot of the presenter on a shared screen (a
/// window in it): the share's frame, written to `$HOCUS_SHOTS` when it
/// names a folder. Run by hand (`--run-ignored only`).
#[test]
#[ignore = "writes the pull request's screenshot"]
fn screenshot_of_the_presenter_on_a_shared_screen() -> anyhow::Result<()> {
    let Some(out) = std::env::var_os("HOCUS_SHOTS").map(PathBuf::from) else {
        return Ok(());
    };
    let Some(shell) = ready() else {
        return Ok(());
    };
    std::fs::create_dir_all(&out)?;
    let program = common::camera_program();
    let mut bed = start_with(&shell, SCREEN, RendererChoice::Pixman, |c| {
        c.camera_program = Some(program);
        c.camera_device = "cpu".to_owned();
        c.camera_video4linux = Some(PathBuf::from("/nonexistent"));
        c.camera.presenter = true;
        c.plain_background = false;
    })?;
    let camera = crate::camera::fake_camera(&bed.pipewire.socket, [0, 0, 0]);
    camera.show(crate::camera::person());
    bed.hp.pointer_move(100.0, 100.0);
    let (_, started) = bed.share_screen()?;
    let consumer = consume(&bed.pipewire.socket, started.streams[0].0)?;
    let start = Instant::now();
    while bed.hp.camera_lot3().1 < 30 {
        anyhow::ensure!(start.elapsed() < Duration::from_secs(30), "no cut-outs");
        bed.idle(Duration::from_millis(50))?;
    }
    bed.idle(Duration::from_millis(500))?;
    while consumer.frames.try_recv().is_ok() {}
    let ((w, h), pixels) = loop {
        anyhow::ensure!(start.elapsed() < Duration::from_secs(45), "no frame");
        bed.idle(Duration::from_millis(50))?;
        if let Ok(frame) = consumer.frames.try_recv() {
            break frame;
        }
    };
    let rgba: Vec<u8> = pixels
        .as_chunks::<4>()
        .0
        .iter()
        .flat_map(|&[b, g, r, _]| [r, g, b, 255])
        .collect();
    image::save_buffer(
        out.join("presenter-in-the-share.png"),
        &rgba,
        w,
        h,
        image::ColorType::Rgba8,
    )?;
    Ok(())
}

/// Présentateur (#619, lot 3): sharing the screen, the person cut out
/// stands in the stream's lower right corner, never on the screen; the
/// pointer under it, it moves to the other corner.
#[test]
fn the_presenter_stands_in_the_shared_stream_never_on_the_screen() -> anyhow::Result<()> {
    let Some(shell) = ready() else {
        return Ok(());
    };
    let program = common::camera_program();
    let mut bed = start_with(&shell, SCREEN, RendererChoice::Pixman, |c| {
        c.camera_program = Some(program);
        c.camera_device = "cpu".to_owned();
        c.camera_video4linux = Some(PathBuf::from("/nonexistent"));
        c.camera.presenter = true;
    })?;
    let camera = crate::camera::fake_camera(&bed.pipewire.socket, [0, 0, 0]);
    camera.show(crate::camera::person());
    bed.hp.pointer_move(100.0, 100.0);
    let (_, started) = bed.share_screen()?;
    let consumer = consume(&bed.pipewire.socket, started.streams[0].0)?;
    // The person's suit, blue, at the foot of the presenter: the board's
    // medium one, in the lower right beside the bar.
    let (w, h) = (f64::from(SCREEN.0), f64::from(SCREEN.1));
    let suit = |pixels: &[u8], fw: u32, x: f64| {
        let at = (((h - 12.0) as usize) * fw as usize + x.max(0.0) as usize) * 4;
        match (pixels.get(at), pixels.get(at + 2)) {
            (Some(&b), Some(&r)) => b > 110 && u16::from(b) > u16::from(r) + 50,
            _ => false,
        }
    };
    let start = Instant::now();
    let (frame, right) = loop {
        anyhow::ensure!(
            start.elapsed() < Duration::from_secs(30),
            "no presenter in the stream (cut-outs: {})",
            bed.hp.camera_lot3().1
        );
        bed.idle(Duration::from_millis(50))?;
        let Some(((fw, _), pixels)) = std::iter::from_fn(|| consumer.frames.try_recv().ok()).last()
        else {
            continue;
        };
        // Its width follows the cut-out's: it is looked for along the
        // foot of the right half.
        let found = (0..40)
            .map(|i| w - 250.0 - f64::from(i) * 20.0)
            .find(|&x| suit(&pixels, fw, x));
        if let Some(x) = found {
            break ((fw, pixels), x);
        }
    };
    // Not on the screen there.
    let [_, r, _, b] = bed
        .pixel(right as usize, (h - 12.0) as usize)?
        .to_be_bytes();
    assert!(
        !(b > 110 && u16::from(b) > u16::from(r) + 50),
        "on the screen: {r} {b}"
    );
    let _ = frame;
    // The pointer under it: it stands at the left now.
    bed.hp.pointer_move(right, h - 40.0);
    let start = Instant::now();
    loop {
        anyhow::ensure!(
            start.elapsed() < Duration::from_secs(15),
            "the presenter did not move aside"
        );
        bed.idle(Duration::from_millis(50))?;
        let Some(((fw, _), pixels)) = std::iter::from_fn(|| consumer.frames.try_recv().ok()).last()
        else {
            continue;
        };
        let left = (0..40).any(|i| suit(&pixels, fw, 40.0 + f64::from(i) * 20.0));
        if left && !suit(&pixels, fw, right) {
            break;
        }
    }
    Ok(())
}

/// Mirroring (#931): the bed's screen (a TV, 1920 × 1080) shared, then
/// the laptop's panel plugged beside it.
fn plug_laptop(bed: &mut Bed) -> anyhow::Result<()> {
    bed.hp.plug_screen(
        "HEADLESS-2",
        hocus_compositor::OutputSpec::new(2560, 1600)
            .physical_size(302, 189)
            .scale(1.25),
        None,
    )?;
    bed.idle(Duration::from_millis(100))?;
    bed.hp.set_internal("HEADLESS-2");
    Ok(())
}

/// Mirroring's acceptance 22: a share of the screen that becomes a mirror
/// ends as mirroring starts, as for a screen unplugged.
#[test]
fn a_share_of_the_mirror_ends_as_mirroring_starts() -> anyhow::Result<()> {
    let Some(shell) = ready() else {
        return Ok(());
    };
    let mut bed = start(&shell)?;
    let (session, _) = bed.share_screen()?;
    assert_eq!(bed.shares().len(), 1);
    plug_laptop(&mut bed)?;
    assert_eq!(bed.shares().len(), 1, "extended, the share goes on");
    bed.hp.mirror(true);
    assert_eq!(
        bed.hp.mirroring(),
        Some(("HEADLESS-2".to_owned(), vec!["HEADLESS-1".to_owned()]))
    );
    bed.closed(&session)?;
    assert!(bed.shares().is_empty());
    Ok(())
}

/// Mirroring's acceptance 21: mirrored, the chooser lists the screen
/// shown alone, and sharing it shares its picture.
#[test]
fn mirrored_the_chooser_lists_the_screen_shown_alone() -> anyhow::Result<()> {
    let Some(shell) = ready() else {
        return Ok(());
    };
    let mut bed = start(&shell)?;
    plug_laptop(&mut bed)?;
    bed.hp.mirror(true);
    bed.idle(Duration::from_millis(100))?;
    let (_, started) = bed.share_screen()?;
    let log = bed.log();
    let chooser = log
        .lines()
        .rev()
        .find(|l| l.contains("the share's chooser shows it"))
        .unwrap_or_default();
    // The laptop's screen alone, not the TV mirroring it.
    assert!(chooser.contains("2560 × 1600"), "{chooser}");
    assert!(!chooser.contains("1920 × 1080"), "{chooser}");
    let [(_, _, size, _)] = started.streams.as_slice() else {
        anyhow::bail!("{started:?}");
    };
    assert_eq!(*size, Some((2048, 1280)));
    assert_eq!(
        bed.shares()[0].source,
        ShareSource::Screen("HEADLESS-2".into())
    );
    Ok(())
}

/// Mirroring's acceptance 24: mirrored, two notifications are held and a
/// critical one shows; extended again, one bubble sums them up "while
/// mirroring".
#[test]
fn notifications_are_held_while_mirrored() -> anyhow::Result<()> {
    let Some(shell) = ready() else {
        return Ok(());
    };
    let mut bed = start(&shell)?;
    bed.logged("the notifications are served")?;
    plug_laptop(&mut bed)?;
    bed.hp.mirror(true);
    bed.logged("the screen is shared: bubbles are held")?;
    // The laptop's bar, where the bubbles go now.
    bed.logged("a bar output=\"HEADLESS-2\"")?;
    for (app, urgency) in [("Slack", 1u8), ("Signal", 1), ("Batterie", 2)] {
        let client = bed.client.clone();
        bed.runtime.block_on(async move {
            let mut hints = HashMap::<&str, OwnedVariant>::new();
            hints.insert("urgency", OwnedVariant::from(urgency));
            client
                .call_method(
                    Some("org.freedesktop.Notifications"),
                    "/org/freedesktop/Notifications",
                    Some("org.freedesktop.Notifications"),
                    "Notify",
                    &(
                        app,
                        0u32,
                        "",
                        "Un titre",
                        "Un message",
                        Vec::<String>::new(),
                        hints,
                        -1i32,
                    ),
                )
                .await
        })?;
    }
    let one = bed.hp.dispatch_until(Duration::from_secs(10), |hp| {
        hp.bubble_surfaces().len() == 1
    })?;
    anyhow::ensure!(one, "the critical one never showed:\n{}", bed.log());
    bed.idle(Duration::from_millis(500))?;
    assert_eq!(bed.hp.bubble_surfaces().len(), 1, "the critical one alone");
    bed.hp.mirror(false);
    bed.logged("the summary of what was held")?;
    let log = bed.log();
    assert!(
        log.contains("title=\"2 notifications pendant la recopie\""),
        "{log}"
    );
    Ok(())
}

/// The loop's turns over `time`, each waiting for whatever comes, and
/// the frames handed to the stream meanwhile (#1017).
fn turns(bed: &mut Bed, time: Duration) -> anyhow::Result<(u32, u64)> {
    let sent = bed.hp.share_frames();
    let until = Instant::now() + time;
    let mut turns = 0;
    while let Some(left) = until
        .checked_duration_since(Instant::now())
        .filter(|left| !left.is_zero())
    {
        bed.hp.dispatch(left)?;
        turns += 1;
    }
    Ok((turns, bed.hp.share_frames() - sent))
}

/// The most the loop may turn in 2 s while a share streams at rest: the
/// most frames a second a consumer may agree on, the rings' steps, two
/// more a second (#1017).
const AT_REST: u32 = 2 * (60 + 20 + 2);

/// `window` drawn again every 16 ms on a thread of its own, as a video or
/// an animation draws, until the result is dropped; how many times, once
/// joined.
struct Drawing {
    stop: Arc<std::sync::atomic::AtomicBool>,
    thread: Option<std::thread::JoinHandle<u32>>,
}

impl Drawing {
    fn start(window: &common::ClientHandle) -> Self {
        let commands = window.commands.clone();
        let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let stopped = stop.clone();
        let thread = std::thread::spawn(move || {
            let mut drawn = 0;
            while !stopped.load(std::sync::atomic::Ordering::Relaxed) {
                if commands
                    .send(common::Command::Redraw(0, 0, 200, 200))
                    .is_err()
                {
                    break;
                }
                drawn += 1;
                std::thread::sleep(Duration::from_millis(16));
            }
            drawn
        });
        Self {
            stop,
            thread: Some(thread),
        }
    }

    fn drawn(mut self) -> u32 {
        self.stop.store(true, std::sync::atomic::Ordering::Relaxed);
        self.thread.take().and_then(|t| t.join().ok()).unwrap_or(0)
    }
}

impl Drop for Drawing {
    fn drop(&mut self) {
        self.stop.store(true, std::sync::atomic::Ordering::Relaxed);
    }
}

/// The first frame a consumer of `node` receives.
fn first_frame(bed: &mut Bed, node: u32) -> anyhow::Result<Consumer> {
    let consumer = consume(&bed.pipewire.socket, node)?;
    let start = Instant::now();
    loop {
        anyhow::ensure!(
            start.elapsed() < Duration::from_secs(15),
            "no frame came (frames sent: {})",
            bed.hp.share_frames()
        );
        bed.idle(Duration::from_millis(50))?;
        if consumer.frames.try_recv().is_ok() {
            return Ok(consumer);
        }
    }
}

/// A whole screen shared, nothing changing on it (#1017): the loop turns
/// at the stream's pace at most, plus the rings' steps. Every handle on
/// the stream's way back to the loop that was dropped woke it, and one
/// was made and dropped at each turn: it turned 100,000 times a second.
#[test]
fn a_screen_shared_at_rest_wakes_the_loop_at_its_pace() -> anyhow::Result<()> {
    let Some(shell) = ready() else {
        return Ok(());
    };
    let mut bed = start(&shell)?;
    let (_, started) = bed.share_screen()?;
    let _consumer = first_frame(&mut bed, started.streams[0].0)?;
    bed.idle(Duration::from_millis(500))?;
    let (turned, sent) = turns(&mut bed, Duration::from_secs(2))?;
    eprintln!("a screen shared at rest: {turned} turns, {sent} frames in 2 s");
    assert!(turned <= AT_REST, "{turned} turns in 2 s, {sent} frames");
    Ok(())
}

/// A window drawing continuously, shared (#1017): the loop turns a few
/// times a frame (the window's commit, the frame handed over, its buffer
/// back), never more.
#[test]
fn a_drawing_window_shared_wakes_the_loop_once_a_frame() -> anyhow::Result<()> {
    let Some(shell) = ready() else {
        return Ok(());
    };
    let mut bed = start(&shell)?;
    let (_, window) = common::open_with(&mut bed.hp, "test.drawing", (500, 300), false)?;
    bed.idle(Duration::from_millis(200))?;
    let session = bed.session(hocus_link::SHARE_WINDOW, None)?;
    let started = bed.start(&session, |bed| bed.key(KEY_ENTER))?;
    anyhow::ensure!(started.response == 0, "{started:?}");
    let _consumer = first_frame(&mut bed, started.streams[0].0)?;
    let drawing = Drawing::start(&window);
    let (turned, sent) = turns(&mut bed, Duration::from_secs(2))?;
    let drawn = drawing.drawn();
    eprintln!("a drawing window shared: {turned} turns, {drawn} drawn, {sent} frames in 2 s");
    assert!(sent > 0, "no frame handed over while it drew");
    assert!(
        turned <= 4 * drawn + AT_REST,
        "{turned} turns in 2 s for {drawn} drawn, {sent} frames"
    );
    Ok(())
}

/// A consumer that takes no buffer (#1017): every frame is dropped, and the
/// loop waits for the stream's pace, never spins.
#[test]
fn a_consumer_that_takes_nothing_leaves_the_loop_still() -> anyhow::Result<()> {
    let Some(shell) = ready() else {
        return Ok(());
    };
    let mut bed = start(&shell)?;
    let (_, window) = common::open_with(&mut bed.hp, "test.drawing", (500, 300), false)?;
    bed.idle(Duration::from_millis(200))?;
    let (_, started) = bed.share_screen()?;
    let _consumer = consume_with(&bed.pipewire.socket, started.streams[0].0, false)?;
    let streaming = bed
        .hp
        .dispatch_until(Duration::from_secs(15), |hp| hp.share_frames() > 0)?;
    anyhow::ensure!(streaming, "no frame handed over");
    let drawing = Drawing::start(&window);
    let (turned, sent) = turns(&mut bed, Duration::from_secs(2))?;
    let drawn = drawing.drawn();
    eprintln!("a consumer taking nothing: {turned} turns, {drawn} drawn, {sent} frames in 2 s");
    assert!(
        turned <= 4 * drawn + AT_REST,
        "{turned} turns in 2 s for {drawn} drawn, {sent} frames"
    );
    Ok(())
}
