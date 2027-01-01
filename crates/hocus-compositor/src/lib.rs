//! The Hocuspanda compositor (docs/architecture.md): smithay's protocols,
//! the backends (nested in a window, the real screens on a virtual
//! terminal, offscreen for tests), rendering, input and XWayland, the
//! window model ([`model`]), the lock, captures and recordings, screen
//! sharing, idleness, and the shell it starts and supervises (`shell.rs`).
//!
//! The calloop event loop owns every piece of state ([`State`], grouped in
//! `state/`, and the backend, together in [`App`]); nothing else holds a
//! reference to it. What could block runs on threads of its own (starting
//! programs, the control socket, the configuration's file, D-Bus, PipeWire,
//! the tools' watcher) and hands the loop owned values through channels.
//! [`Headless`] runs it in-process for the tests.

mod actions;
mod agents;
mod appearance;
pub mod auth;
pub mod away;
mod backend;
mod bar_keys;
mod browsers;
mod bubbles;
mod busy;
mod camera;
mod capture;
mod clipboard;
mod config;
mod contrast;
mod cursor;
mod data_control;
mod decoration;
mod desktop_set;
pub mod desktops;
mod displays;
mod effects;
mod emoji;
mod events;
mod file_drag;
mod focus;
mod foreign;
mod front;
mod gestures;
mod given;
mod glass;
pub mod going;
mod grabs;
mod grip_tone;
pub mod halo;
mod handlers;
mod harness;
mod holidays;
pub mod hot_corner;
mod identify;
pub mod idle;
mod ink;
mod input;
pub mod input_devices;
mod launcher;
mod layouts;
mod leave;
mod levels;
pub mod lock;
mod magnet;
mod magnifier;
mod matrix;
mod mcp;
mod mirror;
pub mod model;
pub mod motion;
mod moving;
mod night_light;
mod opacity;
mod output_spec;
mod overlay;
mod overview;
mod overview_draw;
mod pandas;
mod panel;
pub mod peek;
mod perf;
mod pointer_hold;
mod popover;
mod popups;
mod presenter;
mod programs;
mod project_life;
mod projects;
pub mod radial;
mod radial_draw;
mod rain;
pub mod record;
mod redraw;
mod reload;
mod reminders;
mod render;
mod resume;
mod rules;
mod scales;
mod screen_light;
mod screen_reader;
mod screen_sets;
mod screens;
mod session;
mod share;
mod shell;
mod shortcuts;
mod slow_frames;
mod snapshot;
mod socket;
mod state;
mod suspend;
mod switcher;
mod task_agents;
mod terminals;
pub mod test_gpu;
mod text_input;
pub mod tile_drop;
pub mod transcribe;
mod tray;
mod voice;
mod wallpaper;
mod windows;
mod wobble;
mod xwayland;
mod xwayland_shell;

use std::path::{Path, PathBuf};

use anyhow::Context;
use smithay::reexports::calloop::EventLoop;
use wayland_server::Display;

pub use backend::headless::{FrameCost, HeadlessConfig, RendererChoice};
pub use capture::{Area as CaptureArea, Shown as CaptureShown, pictures_dir};
pub use clipboard::application_dirs;
pub use config::{
    Agents as AgentsSettings, AltTab, Animation as WindowAnimation, Appearance, Camera,
    Capture as CaptureSettings, CaptureFormat, Clipboard as ClipboardSettings, Config,
    Delay as PowerDelay, Desktops, Developer, DragKey, Every as WallpaperEvery, FollowPointer,
    FormChoice, HaloRule, Idle as IdleSettings, Ink, Lid, LightShape,
    Magnifier as MagnifierSettings, McpAccess, McpAgent, NightLight, NightSchedule,
    OldKeys as OldPowerKeys, OnBattery as WallpaperOnBattery, OpenSize, Order as WallpaperOrder,
    OutputSettings, Overview as OverviewSettings, PanelScreens, PeekRule, Perf as PerfSettings,
    Power as PowerSettings, PowerAc, PowerBattery, PowerButton, RainWhen, Recording, Remind,
    Removable as RemovableSettings, Rule as WindowRule, ScaleFrom, ScreenSet, SessionSettings,
    SetScreen, SoundPrograms, Strength as LightStrength, Switching as DesktopSwitching,
    SystemKeyboard, Wallpaper as WallpaperSettings, Warmth as LightWarmth,
    Weather as WeatherSettings, WeatherUnits, Windows,
};
pub use cursor::CursorEnv;
/// An Xcursor file, for tests' cursor themes.
#[doc(hidden)]
pub use cursor::theme::{TestImage, encode as encode_xcursor};
pub use data_control::Allowed as DataControlAllowed;
pub use events::MOST as EVENTS_KEPT;
pub use harness::{Headless, Placed, StripLook, WindowInfo};
/// The bar's forms.
pub use hocus_link::Form as BarForm;
pub use lock::{Authenticator, LockState};
pub use output_spec::{OutputSpec, ParseOutputSpecError};
/// What every desktop's labels say and its keyboard's selection (#944).
pub use overview::grid::{Label as GridLabel, Selection as GridSelection};
pub use programs::{JOURNAL_STREAMS, Output as ProgramOutput};
pub use record::{RecordInfo, Source as RecordSource};
pub use screen_sets::Identity as ScreenIdentity;
pub use share::ShareInfo;
pub use shortcuts::{Action, CaptureNow, Chord, Ending, Shortcuts};
pub use state::State;
pub use transcribe::{Step as TranscribeStep, TranscribeInfo};

use backend::Backend;

/// Where the compositor draws.
#[derive(Debug, Clone)]
pub enum BackendKind {
    /// In a window of the current session.
    Winit,
    /// The session itself, on a virtual terminal: DRM/KMS, libinput, a
    /// seat from logind or seatd; drawn with GLES, or pixman when GLES
    /// does not start (#333) or when asked.
    Tty(RendererChoice),
    /// Nowhere: outputs are offscreen buffers.
    Headless(HeadlessConfig),
}

/// How to start the compositor.
#[derive(Debug, Clone)]
pub struct Options {
    pub backend: BackendKind,
    /// Directory of the Wayland socket. When `None`, `$XDG_RUNTIME_DIR`,
    /// except headless: a fresh private directory, so that it never meets
    /// the session's clients.
    pub runtime_dir: Option<PathBuf>,
    /// Commands started through `sh -c` once the compositor is ready (and
    /// XWayland, when it runs), with `WAYLAND_DISPLAY` set to it.
    pub spawn: Vec<String>,
    /// Runs X11 applications through XWayland.
    pub xwayland: bool,
    /// The user's session, started by a display manager: once ready, the
    /// user's service manager and D-Bus are told where its displays are.
    pub session: bool,
    pub config: Config,
    /// The shell's program, started once the compositor is ready and again
    /// whenever it ends; `None`: no shell (the bar's space is still kept).
    pub shell: Option<PathBuf>,
    /// The session bus given (`--session-bus`), an address: the shell
    /// serves the notifications there, and the programs started use it.
    /// Without it, only the session on a virtual terminal serves them, on
    /// the session's own bus; nested or headless, none is served.
    pub session_bus: Option<String>,
    /// The system bus given (`--system-bus`), an address: logind there
    /// does the session menu's power actions (7.4) and says the sleeps
    /// (7.2), UPower the power source. Without it, only the session on a
    /// virtual terminal uses the system's; nested or headless, there are
    /// none, so that the developer's machine is never suspended or powered
    /// off, nor waits for a test.
    pub system_bus: Option<String>,
    /// Tests: the wall clock's date in place of the system's, for what
    /// looks at the date as it starts (the garlands' proposal, #813), so
    /// that no test depends on the day it runs; `None`: the system's.
    pub date: Option<jiff::civil::Date>,
}

/// What the event loop owns: the compositor's state and its backend.
#[derive(Debug)]
pub struct App {
    pub state: State,
    backend: Backend,
}

/// The directory holding the Wayland socket; a private one is removed on
/// drop.
#[derive(Debug)]
enum RuntimeDir {
    Shared(PathBuf),
    Private(tempfile::TempDir),
}

impl RuntimeDir {
    fn for_options(options: &Options) -> anyhow::Result<Self> {
        if let Some(dir) = &options.runtime_dir {
            return Ok(Self::Shared(dir.clone()));
        }
        match options.backend {
            BackendKind::Winit | BackendKind::Tty(_) => std::env::var_os("XDG_RUNTIME_DIR")
                .map(|dir| Self::Shared(PathBuf::from(dir)))
                .context("XDG_RUNTIME_DIR is not set; pass --runtime-dir"),
            BackendKind::Headless(_) => Self::private(),
        }
    }

    /// A fresh directory under the temporary directory: socket paths are
    /// limited to 108 bytes, so it stays short.
    fn private() -> anyhow::Result<Self> {
        tempfile::Builder::new()
            .prefix("hocus-")
            .tempdir()
            .map(Self::Private)
            .context("could not create a private runtime directory")
    }

    fn path(&self) -> &Path {
        match self {
            Self::Shared(path) => path,
            Self::Private(dir) => dir.path(),
        }
    }
}

/// The room a client's events wait in while it does not read them (#965),
/// past what its socket holds: an application busy for a moment (a
/// garbage collection, a slow write to its log) while the pointer moves
/// over it gets them all once it reads again. 4 KiB by default, as
/// libwayland's, which a few hundred moves fill: the client was cut off.
/// A buffer grows only as it fills. A client that fills even this one is
/// cut off, and the log says so (`ClientState`'s `disconnected`).
pub const CLIENT_ROOM: usize = 1 << 20;

/// A compositor ready to run.
struct Started {
    event_loop: EventLoop<'static, App>,
    app: App,
    runtime_dir: RuntimeDir,
}

fn start(options: Options) -> anyhow::Result<Started> {
    let runtime_dir = RuntimeDir::for_options(&options)?;
    let event_loop: EventLoop<App> = EventLoop::try_new().context("could not create the loop")?;
    let display: Display<State> = Display::new().context("could not create the display")?;
    // Before any client: each takes the room its events wait in as it
    // connects (#965).
    display.handle().set_default_max_buffer_size(CLIENT_ROOM);
    let socket = socket::bind(runtime_dir.path())?;
    let nested = matches!(options.backend, BackendKind::Winit);
    let mut state = State::new(
        &display.handle(),
        event_loop.handle(),
        event_loop.get_signal(),
        socket.path.clone(),
        runtime_dir.path().to_path_buf(),
        options.config,
        nested,
    )?;
    // The agents' seats before any application: GTK takes only those
    // there when it starts (#1047).
    state.mcp_seats_from_config();
    socket::insert(&event_loop.handle(), socket, display)?;
    state.shell.program = options.shell;
    let system_bus = match (options.system_bus.clone(), &options.backend) {
        (Some(address), _) => Some(away::system::Bus::Given(address)),
        (None, BackendKind::Tty(_)) => Some(away::system::Bus::System),
        (None, _) => None,
    };
    state.shell.bus = match (options.session_bus, &options.backend) {
        (Some(address), _) => Some(shell::Bus::Given(address)),
        (None, BackendKind::Tty(_)) => Some(shell::Bus::Session),
        (None, _) => None,
    };
    // On a virtual terminal the compositor is the session: its shell is
    // the session's polkit agent (7.5).
    state.shell.auth_agent = matches!(options.backend, BackendKind::Tty(_));
    shell::listen(&event_loop.handle(), &mut state)?;
    lock::listen(&event_loop.handle(), &mut state)?;
    // Orca only when the compositor is the session (#734).
    state.screen_reader.allowed = matches!(options.backend, BackendKind::Tty(_));
    screen_reader::listen(&event_loop.handle(), &mut state)?;
    state.leave_start(match (options.system_bus, &options.backend) {
        (Some(address), _) => Some(address),
        (None, BackendKind::Tty(_)) => Some("system".to_owned()),
        (None, _) => None,
    });
    state.start_sharing();
    // GTK applications' text size, the session's only (#942).
    state.gnome_text_scale();
    state.start_idle();
    state.start_away(system_bus);
    agents::start(&event_loop.handle(), &mut state)?;
    // The projects kept, and their thread (docs/design/projects.md).
    projects::start(&event_loop.handle(), &mut state);
    // The day recorded off the loop (#655), the shell's process known.
    state.perf_follow();
    effects::timing::follow(state.config.developer.effects_timing);
    wallpaper::start(&event_loop.handle(), &mut state);
    if let Some(file) = state.config.file.clone() {
        reload::start(&event_loop.handle(), &file, &state.config);
    }
    let backend = Backend::init(&options.backend, &event_loop.handle(), &mut state)?;
    // On from the start when `[magnifier]` says so (#424), its screens
    // known now.
    state.magnifier_start();
    // The night light at the clock's hour (#436).
    state.night_light_update();
    // In December, the garlands proposed once a year (#813).
    state.holidays.clock = options.date;
    state.holidays_check();
    state.programs.wait(options.spawn, options.session);
    if options.session {
        state.autostart = session::autostart::Autostart::Waiting(hocus_xdg::autostart::dirs());
        // Saved from now on; the last one put back once the bar shows.
        state.session_begin();
    }
    if options.xwayland {
        xwayland::start(&event_loop.handle(), &mut state);
    } else {
        state.programs_ready();
    }
    tracing::info!(
        socket = %state.socket_path.display(),
        backend = backend.name(),
        "compositor ready"
    );
    Ok(Started {
        event_loop,
        app: App { state, backend },
        runtime_dir,
    })
}

/// Runs the compositor until its window closes or it is asked to stop.
pub fn run(options: Options) -> anyhow::Result<()> {
    // Before any thread starts (GL drivers', programs'), so that they all
    // leave the signals to the loop.
    let signals = calloop::signals::Signals::new(&[
        calloop::signals::Signal::SIGTERM,
        calloop::signals::Signal::SIGINT,
    ])
    .context("could not watch signals")?;
    let Started {
        mut event_loop,
        mut app,
        runtime_dir,
    } = start(options)?;
    stop_on_signals(&event_loop, signals)?;
    // A panic on the loop ends the session (#778): nothing is recovered,
    // and the state it left half changed is not read again, beyond what
    // ending takes. The hook said where (hocus-panic); here the session
    // ends as it does otherwise, by what is safe of it: the last save
    // asked of the saving thread is written (the windows as they were
    // then come back at the next log in), the sockets go, and dropping
    // the backend gives the screens and the seat back.
    let ran = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        event_loop.run(None, &mut app, App::after_dispatch)
    }));
    let Ok(ran) = ran else {
        app.state.session_end_as_saved();
        remove_sockets(&app.state);
        drop(app);
        drop(event_loop);
        drop(runtime_dir);
        anyhow::bail!("the compositor panicked: the session ends");
    };
    ran.context("the event loop failed")?;
    // The session as it ends, for the next log in (windows.md §14).
    app.state.session_end();
    remove_sockets(&app.state);
    let ending = app.state.ending;
    drop(app);
    drop(event_loop);
    drop(runtime_dir);
    tracing::info!(?ending, "compositor stopped");
    Ok(())
}

/// Removes the Wayland socket and XWayland's display, which their owners
/// would on drop: smithay's X11 window manager keeps a handle to the loop
/// in one of the loop's own sources, so that the loop and what it holds
/// are never dropped once XWayland ran.
fn remove_sockets(state: &State) {
    let mut lock = state.socket_path.clone().into_os_string();
    lock.push(".lock");
    let mut files = vec![state.socket_path.clone(), PathBuf::from(lock)];
    files.extend(state.shell.socket.clone());
    files.extend(state.agents.socket.clone());
    if let Some(n) = state.xwayland.display {
        files.push(PathBuf::from(format!("/tmp/.X11-unix/X{n}")));
        files.push(PathBuf::from(format!("/tmp/.X{n}-lock")));
    }
    for file in files {
        if let Err(err) = std::fs::remove_file(&file)
            && err.kind() != std::io::ErrorKind::NotFound
        {
            tracing::warn!(file = %file.display(), %err, "could not remove");
        }
    }
}

/// SIGTERM and SIGINT end the compositor as its window closing does, so
/// that a private runtime directory is removed.
fn stop_on_signals(
    event_loop: &EventLoop<'static, App>,
    signals: calloop::signals::Signals,
) -> anyhow::Result<()> {
    event_loop
        .handle()
        .insert_source(signals, |event, _, app| {
            tracing::info!(signal = ?event.signal(), "stopping");
            app.state.end(shortcuts::Ending::Signalled);
        })
        .map_err(|err| err.error)
        .context("could not watch signals")?;
    Ok(())
}

impl App {
    /// After each turn of the loop: draws what changed, and sends what
    /// clients were told.
    fn after_dispatch(&mut self) {
        let started = std::time::Instant::now();
        let Self { state, backend } = self;
        // Motions under way ask for the next frame.
        state.tick();
        // The agents' changes of this turn, in one line.
        state.flush_agents();
        // What the control socket's subscribers are told (docs/api.md).
        state.flush_events();
        // What the MCP agents show (docs/design/mcp.md), when it changed.
        state.flush_mcp();
        // The screen the notifications' bubbles show on, when it changed.
        state.flush_bubbles_screen();
        // The screens a fullscreen window covers, when they changed.
        state.flush_fullscreen();
        // Whether something holds idleness off, when that changed.
        state.flush_idle();
        // The lock (7.1): an external locker's unlock judged, the screens
        // that drew it.
        state.lock_after_turn();
        // Before sleep (7.2): the machine sleeps once the lock shows.
        state.away_after_turn();
        // The session's end (7.4): the windows that closed, the lock drawn
        // before suspending.
        state.leave_after_turn();
        // The screens' settings (6.9): the layout applied when it was
        // asked, then the Settings told what changed.
        state.displays_after_turn(backend);
        // What is under the pointer, if this turn changed it without the
        // pointer moving (#737).
        state.pointer_after_turn();
        backend.after_dispatch(state);
        // The windows nobody sees told so, once its frame judged them
        // (#1022).
        state.tell_suspended();
        state.space.refresh();
        state.popups.cleanup();
        if let Err(err) = state.display_handle.flush_clients() {
            tracing::warn!(%err, "could not flush the clients");
        }
        // A wakeup, and what its turn's work took (#655).
        state.perf.counters.turn(started.elapsed());
    }
}
