//! Test clients: real Wayland clients on threads of their own, connected
//! to an in-process headless compositor that the test drives.

pub mod atspi;
pub mod counting;
pub mod herdr;

use std::{os::unix::net::UnixStream, path::Path, sync::mpsc, time::Duration};

use anyhow::Context;
use hocus_compositor::{Headless, HeadlessConfig, OutputSpec, RendererChoice, model::Rect};
use smithay_client_toolkit::{
    activation::{ActivationHandler, ActivationState, RequestData},
    compositor::{CompositorHandler, CompositorState},
    data_device_manager::{
        DataDeviceManagerState, WritePipe,
        data_device::{DataDevice, DataDeviceHandler},
        data_offer::{DataOfferHandler, DragOffer},
        data_source::{CopyPasteSource, DataSourceHandler, DragSource},
    },
    delegate_activation, delegate_compositor, delegate_data_device, delegate_layer,
    delegate_output, delegate_pointer, delegate_registry, delegate_seat, delegate_shm,
    delegate_xdg_popup, delegate_xdg_shell, delegate_xdg_window,
    output::{OutputHandler, OutputState},
    registry::{ProvidesRegistryState, RegistryState},
    registry_handlers,
    seat::{
        Capability, SeatHandler, SeatState,
        pointer::{PointerEvent, PointerEventKind, PointerHandler},
    },
    shell::{
        WaylandSurface,
        wlr_layer::{
            Anchor, Layer, LayerShell, LayerShellHandler, LayerSurface, LayerSurfaceConfigure,
        },
        xdg::{
            XdgPositioner, XdgShell, XdgSurface,
            popup::{Popup, PopupConfigure, PopupHandler},
            window::{Window, WindowConfigure, WindowDecorations, WindowHandler},
        },
    },
    shm::{Shm, ShmHandler, slot::SlotPool},
};
use wayland_client::{
    Connection, Dispatch, Proxy, QueueHandle,
    globals::registry_queue_init,
    protocol::{
        wl_callback, wl_data_device, wl_data_device_manager, wl_data_source, wl_keyboard,
        wl_output, wl_pointer, wl_seat, wl_shm, wl_surface,
    },
};

use wayland_protocols::{
    ext::idle_notify::v1::client::{
        ext_idle_notification_v1::{self, ExtIdleNotificationV1},
        ext_idle_notifier_v1::ExtIdleNotifierV1,
    },
    wp::{
        cursor_shape::v1::client::{
            wp_cursor_shape_device_v1::WpCursorShapeDeviceV1,
            wp_cursor_shape_manager_v1::WpCursorShapeManagerV1,
        },
        idle_inhibit::zv1::client::{
            zwp_idle_inhibit_manager_v1::ZwpIdleInhibitManagerV1,
            zwp_idle_inhibitor_v1::ZwpIdleInhibitorV1,
        },
        pointer_constraints::zv1::client::{
            zwp_confined_pointer_v1::{self, ZwpConfinedPointerV1},
            zwp_locked_pointer_v1::{self, ZwpLockedPointerV1},
            zwp_pointer_constraints_v1::{self, ZwpPointerConstraintsV1},
        },
        text_input::zv3::client::{
            zwp_text_input_manager_v3::ZwpTextInputManagerV3,
            zwp_text_input_v3::{self, ZwpTextInputV3},
        },
    },
    xdg::foreign::zv2::client::{
        zxdg_exported_v2::{self, ZxdgExportedV2},
        zxdg_exporter_v2::ZxdgExporterV2,
        zxdg_imported_v2::{self, ZxdgImportedV2},
        zxdg_importer_v2::ZxdgImporterV2,
    },
};
use wayland_protocols_misc::server_decoration::client::{
    org_kde_kwin_server_decoration::{self, OrgKdeKwinServerDecoration},
    org_kde_kwin_server_decoration_manager::OrgKdeKwinServerDecorationManager,
};

/// How long a test waits for what it checks before it fails. Only a failing
/// test waits it out, so it costs nothing when things go right. 10 s was
/// too short on CI's four shared CPUs: tests failed right at it while the
/// shell or the Settings were merely slow (#677, #679, #686, the featured
/// calendars' test).
pub const WAIT: Duration = Duration::from_secs(30);
/// What test windows are filled with, ARGB.
pub const WINDOW_COLOUR: u32 = 0xff3a_7bd5;
/// How high a test window's header is ([`Shows::KdeDecorated`]).
pub const HEADER_HEIGHT: u32 = 40;
/// A client-side shadow: black at 25 %, premultiplied.
pub const SHADOW_COLOUR: u32 = 0x4000_0000;
pub const BTN_LEFT: u32 = 0x110;
pub const KEY_LEFTMETA: u32 = 125;
pub const KEY_LEFTSHIFT: u32 = 42;
pub const KEY_UP: u32 = 103;
pub const KEY_LEFT: u32 = 105;
pub const KEY_RIGHT: u32 = 106;
pub const KEY_DOWN: u32 = 108;
pub const KEY_H: u32 = 35;
pub const KEY_1: u32 = 2;
pub const KEY_2: u32 = 3;
pub const KEY_3: u32 = 4;
pub const KEY_ESC: u32 = 1;
pub const KEY_TAB: u32 = 15;
pub const KEY_LEFTCTRL: u32 = 29;
pub const KEY_LEFTALT: u32 = 56;
pub const KEY_Q: u32 = 16;
pub const KEY_F4: u32 = 62;

/// The shell's program, built next to the test's: `cargo programs` builds
/// the three the tests run, and a test that needs one that is missing fails
/// saying so, never passes without it (#765).
///
/// A test binary does not build it, so it may be older than its sources:
/// that fails the test too, rather than testing an old shell (#464).
pub fn shell_program() -> std::path::PathBuf {
    built("hocuspanda-shell", "hocus-shell")
}

/// The Settings' program (6.1), as [`shell_program`].
pub fn settings_program() -> std::path::PathBuf {
    built("hocus-settings", "hocus-settings")
}

/// `hocus`, the command line, as [`shell_program`].
pub fn hocus_program() -> std::path::PathBuf {
    built("hocus", "hocus-cli")
}

/// `hocus-transcribe`, which makes a meeting's text, as [`shell_program`].
pub fn transcribe_program() -> std::path::PathBuf {
    built("hocus-transcribe", "hocus-transcribe")
}

/// `hocus-camera`, the Hocuspanda camera's source (#619), as
/// [`shell_program`].
pub fn camera_program() -> std::path::PathBuf {
    built("hocus-camera", "hocus-camera")
}

/// `hocus-voice`, the Hocuspanda microphone's source (#619, lot 5), as
/// [`shell_program`].
pub fn voice_program() -> std::path::PathBuf {
    built("hocus-voice", "hocus-voice")
}

/// The workspace's program `name` (of the package `package`), built next
/// to the test's, and fresh; the test fails without it.
fn built(name: &str, package: &str) -> std::path::PathBuf {
    let exe = std::env::current_exe().expect("the test's own program");
    let program = exe
        .parent()
        .and_then(Path::parent)
        .expect("the test's program is in target/PROFILE/deps")
        .join(name);
    assert!(
        program.exists(),
        "{name} is not built ({} is not there): this test runs it, build the tests' programs \
         first (cargo programs, or cargo build -p {package})",
        program.display()
    );
    if let Err(why) = is_fresh(&program, name) {
        panic!("{why}: build it again (cargo programs, or cargo build -p {package})");
    }
    program
}

/// Whether `program` was built from this checkout's sources as they are:
/// cargo's list of its sources (`NAME.d`, beside it) names only files of
/// this workspace, none of them newer than it.
fn is_fresh(program: &Path, name: &str) -> anyhow::Result<()> {
    let built = std::fs::metadata(program)?.modified()?;
    let list = program.with_extension("d");
    let text = std::fs::read_to_string(&list)
        .with_context(|| format!("{} is not there", list.display()))?;
    let workspace = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .context("no workspace")?;
    // `target: source source…`, spaces in names escaped.
    let (_, sources) = text.split_once(": ").context("an unreadable list")?;
    let sources = sources.trim().replace("\\ ", "\0");
    // What a build script generated (hocus-words' catalogue) is in the
    // program's own target directory, beside its profile's.
    let target = program.parent().and_then(Path::parent);
    for source in sources.split_whitespace() {
        let source = std::path::PathBuf::from(source.replace('\0', " "));
        anyhow::ensure!(
            source.starts_with(workspace) || target.is_some_and(|t| source.starts_with(t)),
            "{name} was built from another checkout ({})",
            source.display()
        );
        let changed = std::fs::metadata(&source)
            .and_then(|m| m.modified())
            .with_context(|| format!("{name}'s source {} is gone", source.display()))?;
        anyhow::ensure!(
            changed <= built,
            "{name} is older than {}",
            source.display()
        );
    }
    Ok(())
}

/// A script in `dir` starting `shell` away from the machine's services:
/// no session bus, and a system bus, a PipeWire and backlights that are not
/// there, unless `env` (set after) names some.
pub fn shell_script(
    dir: &Path,
    shell: &Path,
    env: &[(&str, String)],
) -> anyhow::Result<std::path::PathBuf> {
    use std::os::unix::fs::PermissionsExt;
    let mut text = String::from(
        "#!/bin/sh\nunset DBUS_SESSION_BUS_ADDRESS\n\
         export DBUS_SYSTEM_BUS_ADDRESS='unix:path=/nonexistent' \
         PIPEWIRE_REMOTE=/nonexistent HOCUS_BACKLIGHT_DIR=/nonexistent\n",
    );
    for (name, value) in env {
        text.push_str(&format!("export {name}='{value}'\n"));
    }
    text.push_str(&format!("exec '{}' \"$@\"\n", shell.display()));
    let script = dir.join("shell");
    std::fs::write(&script, text)?;
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755))?;
    Ok(script)
}

/// How long a test waits for a private daemon (D-Bus, PipeWire) to take
/// connections: generous, as it only fails when the daemon never does.
pub const DAEMON_WAIT: Duration = Duration::from_secs(30);

/// A D-Bus daemon of the test's own, its socket `bus` in `dir` (its
/// configuration beside it), and its address, once it takes connections;
/// it ends with the test's process however that ends (#1039). The
/// services of a `services` folder in `dir`, if there is one, are
/// activatable there (hocus-day's `fakes/bus.rs`).
pub fn private_bus(dir: &Path) -> anyhow::Result<(std::process::Child, String)> {
    Ok(crate::day_fakes::bus::start(dir)?)
}

/// Waits until the Unix socket at `path` takes connections, as a daemon's
/// does once it listens: its file alone comes a moment before (bound, not
/// listening yet), and a connection then is refused.
pub fn wait_accepts(path: &Path) -> anyhow::Result<()> {
    let start = std::time::Instant::now();
    loop {
        match UnixStream::connect(path) {
            Ok(_) => return Ok(()),
            Err(err) => anyhow::ensure!(
                start.elapsed() < DAEMON_WAIT,
                "{} never took a connection: {err}",
                path.display()
            ),
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// The render node for the tests that need a GPU (the shell's motion on
/// wgpu, timings): the one `HOCUS_TEST_GPU` names, never one found by
/// itself, which may be the GPU of the session the tests run in (#534);
/// `None`, and the test is skipped or runs on the CPU alone.
pub fn render_node() -> Option<std::path::PathBuf> {
    let node = hocus_compositor::test_gpu::node();
    if node.is_none() {
        eprintln!(
            "no GPU: {} names no render node (HOCUS_TEST_GPU=/dev/dri/renderD128 to draw on one)",
            hocus_compositor::test_gpu::ENV
        );
    }
    node
}

/// A compositor drawing with GLES, for the tests of its shaders (the
/// streak, the halo, the glass, the rim's ring): on the GPU
/// `HOCUS_TEST_GPU` names, else on Mesa's software device. Without that
/// either, the test fails: on pixman none of them would draw.
pub fn gles() -> HeadlessConfig {
    let config = hocus_compositor::test_gpu::gles();
    match (config.renderer, &config.render_node) {
        (_, Some(node)) => eprintln!("GLES on the GPU {}", node.display()),
        (RendererChoice::GlesSoftware, _) => eprintln!("GLES on Mesa's software device"),
        _ => missing("GLES on Mesa's software device (libegl-mesa0, libgles2)"),
    }
    config
}

/// Fails the test: it needs `what` (system programs, a driver), which this
/// machine lacks. A test never passes without what it tests with: it said
/// "skipped" where nobody reads, and passed (#765, #769). CI installs them
/// (`.github/workflows/ci.yml`); the tests of what it does not install are
/// left out there by name (`[profile.ci]` in `.config/nextest.toml`).
#[track_caller]
pub fn missing(what: &str) -> ! {
    panic!("this test needs {what}, which this machine lacks: install it")
}

pub fn compositor() -> anyhow::Result<Headless> {
    Headless::start(HeadlessConfig {
        // The same pixels on every machine, and no GPU needed.
        renderer: RendererChoice::Pixman,
        ..HeadlessConfig::default()
    })
}

/// Two screens side by side: 1920×1080, then 2560×1440 on its right.
pub fn two_screens() -> anyhow::Result<Headless> {
    Headless::start(HeadlessConfig {
        outputs: vec![OutputSpec::new(1920, 1080), OutputSpec::new(2560, 1440)],
        renderer: RendererChoice::Pixman,
        ..HeadlessConfig::default()
    })
}

/// A drag's icon ([`Shows::Dragging`]): a solid colour (ARGB) `size`
/// large, its top left corner `offset` from the pointer.
#[derive(Debug, Clone, Copy)]
pub struct DragImage {
    pub size: (u32, u32),
    pub argb: u32,
    pub offset: (i32, i32),
}

/// What a test client shows.
#[derive(Debug, Clone)]
pub enum Shows {
    /// An xdg toplevel of this size, with this app id; with `popup`, a
    /// press on it opens a menu that grabs the keyboard.
    Window {
        app_id: &'static str,
        size: (u32, u32),
        popup: bool,
    },
    /// An xdg toplevel of this size that asks to be fullscreen, or
    /// maximised, before its first commit, as `foot --fullscreen` does.
    Asking {
        app_id: &'static str,
        size: (u32, u32),
        fullscreen: bool,
    },
    /// A layer surface along the output's top edge, `height` high, which
    /// reserves its height.
    Bar { height: u32 },
    /// A clear layer surface in the bar's namespace, where the shell puts
    /// its full bar: what shows there is the compositor's glass alone.
    ClearBar,
    /// A layer surface of the top layer in `namespace`, filled with
    /// `colour` (ARGB), `size` large, anchored to the screen's top right
    /// corner `margin` (top, right) from it; a height of 0 spans the
    /// screen's height less the top margin at both ends, as the bar does.
    /// It reserves nothing.
    Layer {
        namespace: &'static str,
        size: (u32, u32),
        margin: (i32, i32),
        colour: u32,
    },
    /// A layer surface of the top layer in `namespace`, anchored to the
    /// screen's top right corner, that never draws: no buffer ever comes,
    /// as a client that failed to draw its first frame.
    Undrawn { namespace: &'static str },
    /// An xdg toplevel of this size drawn with a translucent shadow
    /// `margin` wide around it, outside its window geometry, as
    /// client-side decorated applications draw theirs.
    Shadowed {
        app_id: &'static str,
        size: (u32, u32),
        margin: u32,
    },
    /// An xdg toplevel of this size that, floating, takes the sizes asked
    /// rounded down to whole `cell`s, as a terminal does (foot's
    /// `resize-by-cells`); tiled, maximised or fullscreen, the sizes asked.
    Cells {
        app_id: &'static str,
        size: (u32, u32),
        cell: u32,
    },
    /// An xdg toplevel of this size drawn in black and white squares of
    /// 3 pixels, as fine as small text: what a blur makes unreadable.
    Checkered {
        app_id: &'static str,
        size: (u32, u32),
    },
    /// An xdg toplevel of this size that looks like a document: a dark
    /// header with a title, then paragraphs of text on a pale page (drawn
    /// with the system's sans font when there is one, else grey lines).
    Document {
        app_id: &'static str,
        size: (u32, u32),
    },
    /// An xdg toplevel of this size that takes the keyboard and says the
    /// layout (XKB's group) each modifiers event gives it.
    Typing {
        app_id: &'static str,
        size: (u32, u32),
    },
    /// A typing window with a text field: with `caret`, through
    /// text-input-v3, enabled as it takes the keyboard (and disabled as
    /// it loses it), its caret there (surface-local); it says what is
    /// committed to it ([`Event::Committed`]). With or without, `Ctrl+V`
    /// reads the clipboard's text ([`Event::Pasted`]).
    Writing {
        app_id: &'static str,
        size: (u32, u32),
        caret: Option<(i32, i32, i32, i32)>,
    },
    /// An xdg toplevel of this size that hides the pointer over it at each
    /// enter (`wl_pointer.set_cursor` without a surface), as a video
    /// player does: a shape of its own, which the next surface's client
    /// must replace.
    Hiding {
        app_id: &'static str,
        size: (u32, u32),
    },
    /// An xdg toplevel of this size that takes every seat's pointer and
    /// keyboard, and a text input on each (enabled as it takes that seat's
    /// keyboard, for a password when `secret`), and says what each seat
    /// gives it, by the seat's name ([`Event::OnSeat`]), as an MCP agent's
    /// seat reaches an application (docs/design/mcp.md). With
    /// `first_seats`, only the seats there when it starts, as GTK 3 and
    /// 4 do (#1047); else every seat, as it comes.
    Acted {
        app_id: &'static str,
        size: (u32, u32),
        secret: bool,
        first_seats: bool,
    },
    /// An xdg toplevel of this size that says what its pointer gets:
    /// [`Event::Pointer`].
    Pointing {
        app_id: &'static str,
        size: (u32, u32),
    },
    /// An xdg toplevel of this size where a link opens on a click: at
    /// each left press, it asks for an activation token with the press's
    /// serial, for the program that opens the link
    /// ([`Event::Token`]), as a chat application or a terminal does.
    Linking {
        app_id: &'static str,
        size: (u32, u32),
    },
    /// An xdg toplevel of this size where a link opens on a click's
    /// release: it asks for its token then, with the serial of its last
    /// input (the release), as kitty does (#966).
    Terminal {
        app_id: &'static str,
        size: (u32, u32),
    },
    /// An xdg toplevel of this size that takes the pointer and the
    /// keyboard and says what they get ([`Event::Pointer`],
    /// [`Event::Key`]), as any application does.
    Listening {
        app_id: &'static str,
        size: (u32, u32),
    },
    /// An xdg toplevel of this size that moves itself as an application
    /// dragged by its own header does: pressed with the left button, at
    /// the first motion after, it asks the compositor to move it
    /// (`xdg_toplevel.move` with the press's serial), as GTK and Electron
    /// do past their drag threshold.
    Moving {
        app_id: &'static str,
        size: (u32, u32),
    },
    /// An xdg toplevel of this size that drags files as a file manager
    /// does: pressed with the left button, at the first motion after, it
    /// starts a drag offering `text/uri-list` (copied), and writes `uris`
    /// when asked; [`Event::DragEnded`] says how it ended. With an
    /// `icon`, its drag shows it.
    Dragging {
        app_id: &'static str,
        size: (u32, u32),
        uris: String,
        icon: Option<DragImage>,
    },
    /// An xdg toplevel of this size without xdg-decoration that asks for
    /// the server's decorations (`server`) or draws its own through KDE's
    /// server decoration protocol, as GTK 3 clients do; it says
    /// the modes the compositor gives it ([`Event::KdeMode`]). With a
    /// `header` (ARGB), its first [`HEADER_HEIGHT`] pixels are that
    /// colour, as an application's own header under the grip.
    KdeDecorated {
        app_id: &'static str,
        size: (u32, u32),
        server: bool,
        header: Option<u32>,
    },
    /// An xdg toplevel of this size that asks for nothing through either
    /// decoration protocol, as GTK 4 applications, which draw their own
    /// header.
    Undecorated {
        app_id: &'static str,
        size: (u32, u32),
    },
}

/// What the test asks of a client.
#[derive(Debug, Clone)]
pub enum Command {
    /// An acted client asks a cursor shape device for each pointer its
    /// seats gave it, as toolkits do when the pointer comes in.
    CursorShapes,
    Fullscreen(bool),
    /// Takes the clipboard (it must hold the keyboard), then says
    /// [`Event::Copied`] once the compositor has it.
    Copy(Clip),
    /// Takes the clipboard with a PNG image (`image/png`), as [`Command::Copy`].
    CopyPng(&'static [u8]),
    /// Opens a popup that takes no grab, as a browser's tab preview:
    /// `size` large, below `anchor` (x, y, width, height from its window's
    /// corner), slid or flipped to stay on the screen; [`Event::PopupAt`]
    /// says where it went.
    Popup {
        anchor: (i32, i32, i32, i32),
        size: (i32, i32),
    },
    /// Closes its window, as an application quitting.
    Close,
    /// Ends the client: its thread returns and its connection closes, as
    /// an application's process ending.
    Quit,
    /// Stops reading its connection while the flag holds, as an
    /// application busy for a moment (a garbage collection, a slow
    /// write): [`Event::Stalled`] once it stopped.
    Stall(std::sync::Arc<std::sync::atomic::AtomicBool>),
    /// Destroys its layer surface.
    CloseLayer,
    /// Titles its window, without drawing (a terminal's prompt does so).
    Title(&'static str),
    /// Draws its window again with its header this colour (ARGB), as an
    /// application turning to a dark theme.
    Header(u32),
    /// Draws its window again as it was, its buffer damaged in this
    /// rectangle alone (x, y, width, height; buffer pixels), as an
    /// application redrawing part of its page.
    Redraw(i32, i32, i32, i32),
    /// Says its window opaque, all of it (`set_opaque_region`), and draws
    /// it again, as an application sends its opaque region with a frame:
    /// what is under it is hidden.
    Opaque,
    /// Reads the clipboard's text, as `Ctrl+V` does: [`Event::Pasted`].
    ReadClipboard,
    /// Asks for its window to be activated (`xdg_activation_v1`) with this
    /// token; without one, with a token it asks for itself, without the
    /// user's input, as an application does that was activated over D-Bus.
    Activate(Option<String>),
    /// Opens a window, as an application hidden in the tray shows one.
    Open {
        app_id: &'static str,
        size: (u32, u32),
    },
    /// Exports its window through xdg-foreign: [`Event::Exported`].
    Export,
    /// An acted client asks to hold seat `seat`'s pointer over its window
    /// (pointer-constraints, #1050): locked, or confined; `persistent` or
    /// oneshot; within `region` (x, y, width, height from its surface's
    /// corner), or the whole surface; a locked one hinting `hint` as
    /// where the pointer goes once let go. [`Seated::Held`] says when it
    /// holds and when it lets go.
    Hold {
        seat: &'static str,
        lock: bool,
        persistent: bool,
        region: Option<(i32, i32, i32, i32)>,
        hint: Option<(f64, f64)>,
    },
    /// Makes this many surfaces, each asking for a frame callback, and
    /// destroys each at once, as a menu or a bubble gone before its next
    /// frame.
    Fleeting(u32),
    /// Opens a window made, before its first frame, the child of the one
    /// xdg-foreign's `handle` names, as the desktop portal's backend opens
    /// its dialogs; [`Event::ImportGone`] if the handle names nothing.
    OpenDialog {
        app_id: &'static str,
        size: (u32, u32),
        handle: String,
    },
    /// Holds idleness off with an idle inhibitor on its window's (or
    /// layer's) surface, as a video player does; `false` destroys it.
    Inhibit(bool),
    /// Asks to be told when the seat is idle this long
    /// (`ext_idle_notifier_v1`); with `input`, input alone counts
    /// (`get_input_idle_notification`): [`Event::Idled`], [`Event::Resumed`].
    IdleNotification {
        timeout_ms: u32,
        input: bool,
    },
    /// Commits again at each frame callback with nothing new, as an
    /// application idling (#840): its frame callback alone, or with
    /// `again` its last buffer attached again without damage; `done`
    /// counts the frame callbacks it was answered.
    Idle {
        again: bool,
        done: std::sync::Arc<std::sync::atomic::AtomicU64>,
    },
    /// Draws its window again, its header another colour, at each frame
    /// callback, as a page playing an animation; `done` counts the frame
    /// callbacks it was answered.
    Drawing(std::sync::Arc<std::sync::atomic::AtomicU64>),
}

/// What a client puts on the clipboard: its types, and the text it writes
/// for any of them (`secret` for `x-kde-passwordManagerHint`, as a password
/// manager marks a password); or, `hang`ing, the pipe kept open and nothing
/// written, as a client that stopped answering.
#[derive(Debug, Clone, Copy)]
pub struct Clip {
    pub types: &'static [&'static str],
    pub text: &'static str,
    pub hang: bool,
}

/// What a client tells the test.
#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    Globals(Vec<String>),
    PopupShown,
    /// Where its popup was put, from its window's corner.
    PopupAt(i32, i32),
    PopupDone,
    /// The compositor asked its window to close; it stays.
    CloseRequested,
    /// It stopped reading its connection ([`Command::Stall`]).
    Stalled,
    /// The compositor has its clipboard.
    Copied,
    /// The keyboard's modifiers came, with this layout (XKB's group).
    Group(u32),
    /// A typing client's key (its evdev code), pressed or released.
    Key(u32, bool),
    /// A writing client's text input got this text (`commit_string`, then
    /// `done`).
    Committed(String),
    /// A writing client read this text from the clipboard (empty: none).
    Pasted(String),
    /// A pointing client's pointer got this.
    Pointer(Pointed),
    /// An acted client got this from seat `0` ([`Shows::Acted`]).
    OnSeat(String, Seated),
    /// Its idle notification (made with `input` or not) became idle.
    Idled {
        input: bool,
    },
    /// It is no longer idle.
    Resumed {
        input: bool,
    },
    /// Its drag ended: its target finished with it (`true`), or it was
    /// cancelled ([`Shows::Dragging`]).
    DragEnded(bool),
    /// Its window's xdg-foreign handle.
    Exported(String),
    /// The handle it imported names nothing (any more).
    ImportGone,
    /// Its KDE server decoration's mode came: the server's, or not.
    KdeMode {
        server: bool,
    },
    /// The activation token a linking client got for its click
    /// ([`Shows::Linking`]).
    Token(String),
}

/// What a pointing client's pointer got ([`Shows::Pointing`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pointed {
    Enter,
    Leave,
    Motion,
    Press,
    Release,
    /// The wheel (or a touchpad's scroll).
    Axis,
}

/// What an acted client gets from a seat.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Seated {
    /// Its pointer came in.
    Enter,
    /// A button (its evdev code) pressed.
    Press(u32),
    Release,
    Axis,
    /// Its pointer moved there (the surface's logical pixels).
    Motion(f64, f64),
    /// Its keyboard came in (`true`) or left.
    Focus(bool),
    /// A key (its evdev code), pressed or released.
    Key(u32, bool),
    /// Its pointer is held ([`Command::Hold`]: locked or confined), or
    /// let go.
    Held(bool),
}

/// An acted client's objects of a seat: its name, and whether its text
/// input says it takes a password.
#[derive(Debug, Clone)]
pub struct OfSeat {
    name: String,
    secret: bool,
}

/// A client running on its thread.
#[derive(Debug)]
pub struct ClientHandle {
    pub events: mpsc::Receiver<Event>,
    pub commands: mpsc::Sender<Command>,
    /// The configures of its window it has answered so far, each drawn,
    /// committed and its commit sent: what the compositor will read the
    /// next time it reads this client.
    pub answered: std::sync::Arc<std::sync::atomic::AtomicU64>,
    /// Whether each configure of its window said `suspended` (#1022), in
    /// the order they came.
    pub suspended: std::sync::Arc<std::sync::Mutex<Vec<bool>>>,
}

impl ClientHandle {
    /// The configures of its window so far, each `true` when it said
    /// `suspended`.
    pub fn configured(&self) -> Vec<bool> {
        self.suspended
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    }

    /// Whether its window's last configure said `suspended`.
    pub fn is_suspended(&self) -> bool {
        self.configured().last().copied().unwrap_or(false)
    }
}

/// Starts a client on a thread of its own. It runs until the compositor
/// goes.
pub fn client(socket: &Path, shows: Option<Shows>) -> anyhow::Result<ClientHandle> {
    let stream = UnixStream::connect(socket)
        .with_context(|| format!("could not connect to {}", socket.display()))?;
    stream.set_nonblocking(true)?;
    let conn = Connection::from_socket(stream)?;
    let (events, events_rx) = mpsc::channel();
    let (commands_tx, commands) = mpsc::channel();
    let answered = std::sync::Arc::new(std::sync::atomic::AtomicU64::new(0));
    let sent = answered.clone();
    let suspended = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let told = suspended.clone();
    std::thread::Builder::new()
        .name("test client".into())
        .spawn(move || {
            if let Err(err) = run_client(&conn, shows, &events, &commands, &sent, told) {
                // The compositor going ends every client.
                eprintln!("test client: {err:#}");
            }
        })?;
    Ok(ClientHandle {
        events: events_rx,
        commands: commands_tx,
        answered,
        suspended,
    })
}

fn run_client(
    conn: &Connection,
    shows: Option<Shows>,
    events: &mpsc::Sender<Event>,
    commands: &mpsc::Receiver<Command>,
    answered: &std::sync::atomic::AtomicU64,
    suspended: std::sync::Arc<std::sync::Mutex<Vec<bool>>>,
) -> anyhow::Result<()> {
    let (globals, mut queue) = registry_queue_init(conn)?;
    let qh = queue.handle();
    let names = globals.contents().with_list(|list| {
        list.iter()
            .map(|g| format!("{} v{}", g.interface, g.version))
            .collect()
    });
    events.send(Event::Globals(names))?;
    let compositor = CompositorState::bind(&globals, &qh).context("no wl_compositor")?;
    let shm = Shm::bind(&globals, &qh).context("no wl_shm")?;
    let xdg = XdgShell::bind(&globals, &qh).ok();
    let data = DataDeviceManagerState::bind(&globals, &qh).ok();
    let mut client = Client {
        registry: RegistryState::new(&globals),
        outputs: OutputState::new(&globals, &qh),
        seats: SeatState::new(&globals, &qh),
        pool: SlotPool::new(512 * 512 * 4, &shm)?,
        shm,
        size: (1, 1),
        window: None,
        layer: None,
        popup: None,
        popup_on_press: false,
        hiding: false,
        pointing: false,
        linking: None,
        acted: None,
        first_seats: None,
        moving: None,
        dragging: None,
        drag: None,
        drag_image: None,
        drag_icon: None,
        margin: 0,
        cell: 0,
        seat: None,
        events: events.clone(),
        compositor,
        xdg,
        data,
        device: None,
        clip: None,
        png: None,
        hung: Vec::new(),
        typing: false,
        clear: false,
        checkered: false,
        document: None,
        fill: None,
        header: None,
        undrawn: false,
        caret: None,
        text_inputs: None,
        text_input: None,
        cursor_shapes: None,
        pointers: Vec::new(),
        constraints: None,
        committing: None,
        ctrl: false,
        writing: false,
        activation: ActivationState::bind(&globals, &qh).ok(),
        inhibitor: None,
        notifications: Vec::new(),
        exported: None,
        imported: None,
        kde_decoration: None,
        kept: None,
        idle: None,
        drawing: None,
        configures: 0,
        suspended,
    };
    match shows {
        Some(Shows::Window {
            app_id,
            size,
            popup,
        }) => {
            let xdg = client.xdg.as_ref().context("no xdg_wm_base")?;
            let surface = client.compositor.create_surface(&qh);
            let window = xdg.create_window(surface, WindowDecorations::RequestServer, &qh);
            window.set_app_id(app_id);
            window.commit();
            client.size = size;
            client.window = Some(window);
            client.popup_on_press = popup;
        }
        Some(Shows::Shadowed {
            app_id,
            size,
            margin,
        }) => {
            let xdg = client.xdg.as_ref().context("no xdg_wm_base")?;
            let surface = client.compositor.create_surface(&qh);
            let window = xdg.create_window(surface, WindowDecorations::RequestClient, &qh);
            window.set_app_id(app_id);
            window.commit();
            client.size = size;
            client.margin = margin;
            client.window = Some(window);
        }
        Some(Shows::Hiding { app_id, size }) => {
            let xdg = client.xdg.as_ref().context("no xdg_wm_base")?;
            let surface = client.compositor.create_surface(&qh);
            let window = xdg.create_window(surface, WindowDecorations::RequestServer, &qh);
            window.set_app_id(app_id);
            window.commit();
            client.size = size;
            client.window = Some(window);
            client.hiding = true;
        }
        Some(Shows::Acted {
            app_id,
            size,
            secret,
            first_seats,
        }) => {
            let xdg = client.xdg.as_ref().context("no xdg_wm_base")?;
            let surface = client.compositor.create_surface(&qh);
            let window = xdg.create_window(surface, WindowDecorations::RequestServer, &qh);
            window.set_app_id(app_id);
            window.commit();
            client.size = size;
            client.window = Some(window);
            client.acted = Some(secret);
            if first_seats {
                client.first_seats = Some(client.seats.seats().collect());
            }
            client.text_inputs = globals
                .bind::<ZwpTextInputManagerV3, _, _>(&qh, 1..=1, ())
                .ok();
            client.cursor_shapes = globals
                .bind::<WpCursorShapeManagerV1, _, _>(&qh, 1..=1, ())
                .ok();
            client.constraints = globals
                .bind::<ZwpPointerConstraintsV1, _, _>(&qh, 1..=1, ())
                .ok();
        }
        Some(Shows::Pointing { app_id, size }) => {
            let xdg = client.xdg.as_ref().context("no xdg_wm_base")?;
            let surface = client.compositor.create_surface(&qh);
            let window = xdg.create_window(surface, WindowDecorations::RequestServer, &qh);
            window.set_app_id(app_id);
            window.commit();
            client.size = size;
            client.window = Some(window);
            client.pointing = true;
        }
        Some(linking @ (Shows::Linking { app_id, size } | Shows::Terminal { app_id, size })) => {
            let on = match linking {
                Shows::Terminal { .. } => LinkOn::Release,
                _ => LinkOn::Press,
            };
            let xdg = client.xdg.as_ref().context("no xdg_wm_base")?;
            let surface = client.compositor.create_surface(&qh);
            let window = xdg.create_window(surface, WindowDecorations::RequestServer, &qh);
            window.set_app_id(app_id);
            window.commit();
            client.size = size;
            client.window = Some(window);
            client.linking = Some(on);
        }
        Some(Shows::Listening { app_id, size }) => {
            let xdg = client.xdg.as_ref().context("no xdg_wm_base")?;
            let surface = client.compositor.create_surface(&qh);
            let window = xdg.create_window(surface, WindowDecorations::RequestServer, &qh);
            window.set_app_id(app_id);
            window.commit();
            client.size = size;
            client.window = Some(window);
            client.pointing = true;
            client.typing = true;
        }
        Some(Shows::Moving { app_id, size }) => {
            let xdg = client.xdg.as_ref().context("no xdg_wm_base")?;
            let surface = client.compositor.create_surface(&qh);
            let window = xdg.create_window(surface, WindowDecorations::RequestServer, &qh);
            window.set_app_id(app_id);
            window.commit();
            client.size = size;
            client.window = Some(window);
            client.moving = Some(None);
        }
        Some(Shows::Dragging {
            app_id,
            size,
            uris,
            icon,
        }) => {
            let xdg = client.xdg.as_ref().context("no xdg_wm_base")?;
            let surface = client.compositor.create_surface(&qh);
            let window = xdg.create_window(surface, WindowDecorations::RequestServer, &qh);
            window.set_app_id(app_id);
            window.commit();
            client.size = size;
            client.window = Some(window);
            client.dragging = Some((uris, None));
            client.drag_image = icon;
        }
        Some(Shows::Checkered { app_id, size }) => {
            let xdg = client.xdg.as_ref().context("no xdg_wm_base")?;
            let surface = client.compositor.create_surface(&qh);
            let window = xdg.create_window(surface, WindowDecorations::RequestServer, &qh);
            window.set_app_id(app_id);
            window.commit();
            client.size = size;
            client.window = Some(window);
            client.checkered = true;
        }
        Some(Shows::Document { app_id, size }) => {
            let xdg = client.xdg.as_ref().context("no xdg_wm_base")?;
            let surface = client.compositor.create_surface(&qh);
            let window = xdg.create_window(surface, WindowDecorations::RequestServer, &qh);
            window.set_app_id(app_id);
            window.commit();
            client.size = size;
            client.window = Some(window);
            client.document = Some(((0, 0), Vec::new()));
        }
        Some(Shows::Typing { app_id, size }) => {
            let xdg = client.xdg.as_ref().context("no xdg_wm_base")?;
            let surface = client.compositor.create_surface(&qh);
            let window = xdg.create_window(surface, WindowDecorations::RequestServer, &qh);
            window.set_app_id(app_id);
            window.commit();
            client.size = size;
            client.window = Some(window);
            client.typing = true;
        }
        Some(Shows::Writing {
            app_id,
            size,
            caret,
        }) => {
            let xdg = client.xdg.as_ref().context("no xdg_wm_base")?;
            let surface = client.compositor.create_surface(&qh);
            let window = xdg.create_window(surface, WindowDecorations::RequestServer, &qh);
            window.set_app_id(app_id);
            window.commit();
            client.size = size;
            client.window = Some(window);
            client.typing = true;
            client.writing = true;
            client.caret = caret;
            if caret.is_some() {
                client.text_inputs = Some(
                    globals
                        .bind::<ZwpTextInputManagerV3, _, _>(&qh, 1..=1, ())
                        .context("no text input")?,
                );
            }
        }
        Some(Shows::KdeDecorated {
            app_id,
            size,
            server,
            header,
        }) => {
            use org_kde_kwin_server_decoration::Mode;
            let xdg = client.xdg.as_ref().context("no xdg_wm_base")?;
            let manager = globals
                .bind::<OrgKdeKwinServerDecorationManager, _, _>(&qh, 1..=1, ())
                .context("no KDE server decoration")?;
            let surface = client.compositor.create_surface(&qh);
            let decoration = manager.create(&surface, &qh, ());
            decoration.request_mode(if server { Mode::Server } else { Mode::Client });
            let window = xdg.create_window(surface, WindowDecorations::None, &qh);
            window.set_app_id(app_id);
            window.commit();
            client.size = size;
            client.window = Some(window);
            client.kde_decoration = Some(decoration);
            client.header = header;
        }
        Some(Shows::Undecorated { app_id, size }) => {
            let xdg = client.xdg.as_ref().context("no xdg_wm_base")?;
            let surface = client.compositor.create_surface(&qh);
            let window = xdg.create_window(surface, WindowDecorations::None, &qh);
            window.set_app_id(app_id);
            window.commit();
            client.size = size;
            client.window = Some(window);
        }
        Some(Shows::Cells { app_id, size, cell }) => {
            let xdg = client.xdg.as_ref().context("no xdg_wm_base")?;
            let surface = client.compositor.create_surface(&qh);
            let window = xdg.create_window(surface, WindowDecorations::RequestServer, &qh);
            window.set_app_id(app_id);
            window.commit();
            client.size = size;
            client.cell = cell;
            client.window = Some(window);
        }
        Some(Shows::Asking {
            app_id,
            size,
            fullscreen,
        }) => {
            let xdg = client.xdg.as_ref().context("no xdg_wm_base")?;
            let surface = client.compositor.create_surface(&qh);
            let window = xdg.create_window(surface, WindowDecorations::RequestServer, &qh);
            window.set_app_id(app_id);
            if fullscreen {
                window.set_fullscreen(None);
            } else {
                window.set_maximized();
            }
            window.commit();
            client.size = size;
            client.window = Some(window);
        }
        Some(Shows::ClearBar) => {
            let shell = LayerShell::bind(&globals, &qh).context("no layer shell")?;
            let surface = client.compositor.create_surface(&qh);
            let layer = shell.create_layer_surface(
                &qh,
                surface,
                Layer::Top,
                Some(hocus_link::NAMESPACE),
                None,
            );
            let edge = hocus_link::EDGE;
            layer.set_anchor(Anchor::RIGHT | Anchor::TOP | Anchor::BOTTOM);
            layer.set_size(hocus_link::Form::Full.width() as u32, 0);
            layer.set_margin(edge, edge, edge, 0);
            layer.commit();
            client.clear = true;
            client.layer = Some(layer);
        }
        Some(Shows::Layer {
            namespace,
            size,
            margin: (top, right),
            colour,
        }) => {
            let shell = LayerShell::bind(&globals, &qh).context("no layer shell")?;
            let surface = client.compositor.create_surface(&qh);
            let layer = shell.create_layer_surface(&qh, surface, Layer::Top, Some(namespace), None);
            let mut anchor = Anchor::RIGHT | Anchor::TOP;
            if size.1 == 0 {
                anchor |= Anchor::BOTTOM;
            }
            layer.set_anchor(anchor);
            layer.set_size(size.0, size.1);
            layer.set_margin(top, right, top, 0);
            layer.commit();
            client.fill = Some(colour);
            client.layer = Some(layer);
        }
        Some(Shows::Undrawn { namespace }) => {
            let shell = LayerShell::bind(&globals, &qh).context("no layer shell")?;
            let surface = client.compositor.create_surface(&qh);
            let layer = shell.create_layer_surface(&qh, surface, Layer::Top, Some(namespace), None);
            layer.set_anchor(Anchor::RIGHT | Anchor::TOP);
            layer.set_size(340, 80);
            layer.commit();
            client.undrawn = true;
            client.layer = Some(layer);
        }
        Some(Shows::Bar { height }) => {
            let shell = LayerShell::bind(&globals, &qh).context("no layer shell")?;
            let surface = client.compositor.create_surface(&qh);
            let layer = shell.create_layer_surface(&qh, surface, Layer::Top, Some("bar"), None);
            layer.set_anchor(Anchor::TOP | Anchor::LEFT | Anchor::RIGHT);
            layer.set_size(0, height);
            layer.set_exclusive_zone(height as i32);
            layer.commit();
            client.size = (1, height);
            client.layer = Some(layer);
        }
        None => {}
    }
    loop {
        queue.dispatch_pending(&mut client)?;
        while let Ok(command) = commands.try_recv() {
            match (command, &client.window) {
                (Command::Fullscreen(true), Some(window)) => window.set_fullscreen(None),
                (Command::Fullscreen(false), Some(window)) => window.unset_fullscreen(),
                (Command::Fullscreen(_), None) => {}
                (Command::Copy(clip), _) => {
                    client.png = None;
                    client.copy(conn, &qh, clip);
                }
                (Command::CopyPng(png), _) => {
                    client.png = Some(png);
                    let clip = Clip {
                        types: &["image/png"],
                        text: "",
                        hang: false,
                    };
                    client.copy(conn, &qh, clip);
                }
                (Command::CursorShapes, _) => {
                    if let Some(manager) = &client.cursor_shapes {
                        for pointer in &client.pointers {
                            manager.get_pointer(pointer, &qh, ());
                        }
                    }
                }
                (Command::Popup { anchor, size }, _) => client.open_tip(&qh, anchor, size),
                (
                    Command::Hold {
                        seat,
                        lock,
                        persistent,
                        region,
                        hint,
                    },
                    Some(window),
                ) => client.hold(
                    &qh,
                    window.wl_surface(),
                    seat,
                    lock,
                    persistent,
                    region,
                    hint,
                )?,
                (Command::Hold { .. }, None) => {}
                (Command::Close, _) => client.window = None,
                (Command::Quit, _) => return Ok(()),
                (Command::Stall(stalled), _) => {
                    events.send(Event::Stalled)?;
                    while stalled.load(std::sync::atomic::Ordering::SeqCst) {
                        std::thread::sleep(Duration::from_millis(5));
                    }
                }
                (Command::CloseLayer, _) => client.layer = None,
                (Command::Title(title), Some(window)) => window.set_title(title),
                (Command::Title(_), None) => {}
                (Command::Header(colour), Some(window)) => {
                    client.header = Some(colour);
                    let surface = window.wl_surface().clone();
                    let (size, margin) = (client.size, client.margin);
                    client.draw_framed(&surface, size, margin);
                }
                (Command::Header(_), None) => {}
                (Command::Opaque, Some(window)) => {
                    let surface = window.wl_surface().clone();
                    let (size, margin) = (client.size, client.margin);
                    if let Ok(region) =
                        smithay_client_toolkit::compositor::Region::new(&client.compositor)
                    {
                        let m = margin as i32;
                        region.add(m, m, size.0 as i32, size.1 as i32);
                        surface.set_opaque_region(Some(region.wl_region()));
                        // With a buffer: smithay takes a surface's opaque
                        // region at a new buffer only, and a commit without
                        // one leaves it out of the scene until the window
                        // happens to draw again.
                        client.draw_framed(&surface, size, margin);
                    }
                }
                (Command::Opaque, None) => {}
                (Command::Redraw(x, y, w, h), Some(window)) => {
                    let surface = window.wl_surface().clone();
                    let (size, margin) = (client.size, client.margin);
                    client.draw_framed_damaged(&surface, size, margin, Some((x, y, w, h)));
                }
                (Command::Redraw(..), None) => {}
                (Command::ReadClipboard, _) => client.read_clipboard(),
                (Command::Activate(token), Some(window)) => {
                    let surface = window.wl_surface().clone();
                    match (&client.activation, token) {
                        (Some(activation), Some(token)) => {
                            activation.activate::<Client>(&surface, token);
                        }
                        (Some(activation), None) => activation.request_token(
                            &qh,
                            RequestData {
                                app_id: None,
                                seat_and_serial: None,
                                surface: Some(surface),
                            },
                        ),
                        (None, _) => {}
                    }
                }
                (Command::Activate(_), None) => {}
                (Command::Inhibit(true), _) => {
                    let surface = match (&client.window, &client.layer) {
                        (Some(window), _) => Some(window.wl_surface().clone()),
                        (None, Some(layer)) => Some(layer.wl_surface().clone()),
                        (None, None) => None,
                    };
                    let manager = globals.bind::<ZwpIdleInhibitManagerV1, _, _>(&qh, 1..=1, ());
                    if let (Some(surface), Ok(manager)) = (surface, manager) {
                        client.inhibitor = Some(manager.create_inhibitor(&surface, &qh, ()));
                    }
                }
                (Command::Inhibit(false), _) => {
                    if let Some(inhibitor) = client.inhibitor.take() {
                        inhibitor.destroy();
                    }
                }
                (Command::IdleNotification { timeout_ms, input }, _) => {
                    let notifier = globals.bind::<ExtIdleNotifierV1, _, _>(&qh, 2..=2, ());
                    if let (Ok(notifier), Some(seat)) = (notifier, client.seats.seats().next()) {
                        let notification = if input {
                            notifier.get_input_idle_notification(timeout_ms, &seat, &qh, input)
                        } else {
                            notifier.get_idle_notification(timeout_ms, &seat, &qh, input)
                        };
                        client.notifications.push(notification);
                    }
                }
                (Command::Export, Some(window)) => {
                    if let Ok(exporter) = globals.bind::<ZxdgExporterV2, _, _>(&qh, 1..=1, ()) {
                        client.exported =
                            Some(exporter.export_toplevel(window.wl_surface(), &qh, ()));
                    }
                }
                (Command::Export, None) => {}
                (Command::Fleeting(count), _) => {
                    for _ in 0..count {
                        let surface = client.compositor.create_surface(&qh);
                        surface.frame(&qh, surface.clone());
                        surface.commit();
                        surface.destroy();
                    }
                }
                (Command::Idle { again, done }, Some(window)) => {
                    let surface = window.wl_surface().clone();
                    client.idle = Some((again, done));
                    client.commit_nothing(&qh, &surface, again);
                }
                (Command::Idle { .. }, None) => {}
                (Command::Drawing(done), Some(window)) => {
                    let surface = window.wl_surface().clone();
                    client.drawing = Some(done);
                    client.draw_next(&qh, &surface);
                }
                (Command::Drawing(_), None) => {}
                (
                    Command::OpenDialog {
                        app_id,
                        size,
                        handle,
                    },
                    _,
                ) => {
                    let importer = globals.bind::<ZxdgImporterV2, _, _>(&qh, 1..=1, ());
                    if let (Some(xdg), Ok(importer)) = (&client.xdg, importer) {
                        let surface = client.compositor.create_surface(&qh);
                        let window =
                            xdg.create_window(surface, WindowDecorations::RequestServer, &qh);
                        window.set_app_id(app_id);
                        let imported = importer.import_toplevel(handle, &qh, ());
                        imported.set_parent_of(window.wl_surface());
                        window.commit();
                        client.size = size;
                        client.window = Some(window);
                        client.imported = Some(imported);
                    }
                }
                (Command::Open { app_id, size }, _) => {
                    if let Some(xdg) = &client.xdg {
                        let surface = client.compositor.create_surface(&qh);
                        let window =
                            xdg.create_window(surface, WindowDecorations::RequestServer, &qh);
                        window.set_app_id(app_id);
                        window.commit();
                        client.size = size;
                        client.window = Some(window);
                    }
                }
            }
        }
        queue.flush()?;
        answered.store(client.configures, std::sync::atomic::Ordering::Release);
        if let Some(guard) = queue.prepare_read() {
            match guard.read() {
                Ok(_) => {}
                Err(wayland_client::backend::WaylandError::Io(err))
                    if err.kind() == std::io::ErrorKind::WouldBlock =>
                {
                    std::thread::sleep(Duration::from_millis(2));
                }
                Err(err) => return Err(err.into()),
            }
        }
    }
}

struct Client {
    registry: RegistryState,
    outputs: OutputState,
    seats: SeatState,
    shm: Shm,
    pool: SlotPool,
    size: (u32, u32),
    window: Option<Window>,
    layer: Option<LayerSurface>,
    popup: Option<Popup>,
    popup_on_press: bool,
    /// Hides the pointer over its window ([`Shows::Hiding`]).
    hiding: bool,
    /// Says what its pointer gets ([`Shows::Pointing`]).
    pointing: bool,
    /// Asks for a token at each left press ([`Shows::Linking`]) or
    /// release ([`Shows::Terminal`]).
    linking: Option<LinkOn>,
    /// An acted client's, and whether its text inputs take a password
    /// ([`Shows::Acted`]).
    acted: Option<bool>,
    /// The only seats an acted client takes: those there when it started
    /// ([`Shows::Acted`]'s `first_seats`).
    first_seats: Option<Vec<wl_seat::WlSeat>>,
    /// Moves itself ([`Shows::Moving`]): the left press's serial, until
    /// the motion after it asks for the move.
    moving: Option<Option<u32>>,
    /// Drags files ([`Shows::Dragging`]): what it writes, and the left
    /// press's serial until the motion after it starts the drag.
    dragging: Option<(String, Option<u32>)>,
    /// Its drag's source, while it drags.
    drag: Option<DragSource>,
    /// The icon its drags show, and its surface once one began.
    drag_image: Option<DragImage>,
    drag_icon: Option<wl_surface::WlSurface>,
    /// The shadow around the window, outside its geometry.
    margin: u32,
    /// Floating, its sizes are whole multiples of this.
    cell: u32,
    seat: Option<wl_seat::WlSeat>,
    events: mpsc::Sender<Event>,
    compositor: CompositorState,
    xdg: Option<XdgShell>,
    data: Option<DataDeviceManagerState>,
    device: Option<DataDevice>,
    /// What it offers on the clipboard, and its source; an image instead
    /// of its text.
    clip: Option<(Clip, CopyPasteSource)>,
    png: Option<&'static [u8]>,
    /// The pipes it was asked to write to and never will.
    hung: Vec<WritePipe>,
    /// It takes the keyboard and says its group.
    typing: bool,
    /// Its layer surface is clear.
    clear: bool,
    /// Drawn in black and white squares.
    checkered: bool,
    /// Drawn as a document: its text's coverage, by its size.
    document: Option<((i32, i32), Vec<u8>)>,
    /// Its surface's colour, when not a window's.
    fill: Option<u32>,
    /// Its header's colour ([`Shows::KdeDecorated`]).
    header: Option<u32>,
    /// Its layer surface never draws ([`Shows::Undrawn`]).
    undrawn: bool,
    /// A writing client's caret, its text input, and what is committed
    /// to it until `done`; whether Ctrl is held.
    caret: Option<(i32, i32, i32, i32)>,
    text_inputs: Option<ZwpTextInputManagerV3>,
    text_input: Option<ZwpTextInputV3>,
    /// An acted client's cursor shape manager, and the pointers its seats
    /// gave it.
    cursor_shapes: Option<WpCursorShapeManagerV1>,
    pointers: Vec<wl_pointer::WlPointer>,
    /// An acted client's pointer constraints (#1050).
    constraints: Option<ZwpPointerConstraintsV1>,
    committing: Option<String>,
    ctrl: bool,
    writing: bool,
    activation: Option<ActivationState>,
    inhibitor: Option<ZwpIdleInhibitorV1>,
    notifications: Vec<ExtIdleNotificationV1>,
    exported: Option<ZxdgExportedV2>,
    imported: Option<ZxdgImportedV2>,
    kde_decoration: Option<OrgKdeKwinServerDecoration>,
    /// The last buffer it drew, for [`Command::Idle`].
    kept: Option<smithay_client_toolkit::shm::slot::Buffer>,
    /// Committing nothing new at each frame callback ([`Command::Idle`]).
    idle: Option<(bool, std::sync::Arc<std::sync::atomic::AtomicU64>)>,
    /// Drawing something new at each frame callback ([`Command::Drawing`]).
    drawing: Option<std::sync::Arc<std::sync::atomic::AtomicU64>>,
    /// Its window's configures so far, each answered with a commit.
    configures: u64,
    /// Whether each configure of its window said `suspended`.
    suspended: std::sync::Arc<std::sync::Mutex<Vec<bool>>>,
}

impl Client {
    fn copy(&mut self, conn: &Connection, qh: &QueueHandle<Self>, clip: Clip) {
        let (Some(data), Some(seat)) = (&self.data, self.seats.seats().next()) else {
            return;
        };
        let device = self
            .device
            .get_or_insert_with(|| data.get_data_device(qh, &seat));
        let source = data.create_copy_paste_source(qh, clip.types.iter().copied());
        // The compositor checks the keyboard, not the serial.
        source.set_selection(device, 0);
        self.clip = Some((clip, source));
        conn.display().sync(qh, ());
    }

    /// Starts dragging its files from its window, from the press `serial`
    /// ([`Shows::Dragging`]).
    fn start_drag(&mut self, qh: &QueueHandle<Self>, serial: u32) {
        let (Some(data), Some(seat), Some(window)) = (&self.data, &self.seat, &self.window) else {
            return;
        };
        let device = self
            .device
            .get_or_insert_with(|| data.get_data_device(qh, seat));
        let source = data.create_drag_and_drop_source(
            qh,
            ["text/uri-list"],
            wl_data_device_manager::DndAction::Copy,
        );
        let icon = self
            .drag_image
            .map(|image| (image, self.compositor.create_surface(qh)));
        source.start_drag(
            device,
            window.wl_surface(),
            icon.as_ref().map(|(_, surface)| surface),
            serial,
        );
        self.drag = Some(source);
        if let Some((image, surface)) = icon {
            self.draw_drag_icon(&surface, image);
            self.drag_icon = Some(surface);
        }
    }

    /// Draws `image` on its drag's icon `surface`, at its offset:
    /// `wl_surface.offset` where the compositor has it, else `attach`'s.
    fn draw_drag_icon(&mut self, surface: &wl_surface::WlSurface, image: DragImage) {
        let (w, h) = (image.size.0 as i32, image.size.1 as i32);
        let Ok((buffer, canvas)) = self
            .pool
            .create_buffer(w, h, w * 4, wl_shm::Format::Argb8888)
        else {
            return;
        };
        for pixel in canvas.as_chunks_mut::<4>().0 {
            pixel.copy_from_slice(&image.argb.to_le_bytes());
        }
        let (x, y) = image.offset;
        surface.damage_buffer(0, 0, w, h);
        if surface.version() >= 5 {
            surface.offset(x, y);
            if buffer.attach_to(surface).is_err() {
                return;
            }
        } else {
            surface.attach(Some(buffer.wl_buffer()), x, y);
        }
        surface.commit();
    }

    /// Its drag from `source` ended, `finished` or cancelled.
    fn drag_ended(&mut self, source: &wl_data_source::WlDataSource, finished: bool) {
        if self.drag.as_ref().is_some_and(|d| d.inner() == source) {
            self.drag = None;
            let _ = self.events.send(Event::DragEnded(finished));
        }
    }

    /// Reads the clipboard's text off its thread: [`Event::Pasted`].
    fn read_clipboard(&mut self) {
        let offer = self
            .device
            .as_ref()
            .and_then(|d| d.data().selection_offer());
        let events = self.events.clone();
        let Some(pipe) = offer.and_then(|o| o.receive("text/plain;charset=utf-8".to_owned()).ok())
        else {
            let _ = events.send(Event::Pasted(String::new()));
            return;
        };
        std::thread::spawn(move || {
            use std::io::Read;
            let mut file = std::fs::File::from(std::os::fd::OwnedFd::from(pipe));
            let mut text = String::new();
            let _ = file.read_to_string(&mut text);
            let _ = events.send(Event::Pasted(text));
        });
    }

    /// Fills `surface` with a solid colour, `size` large.
    fn draw(&mut self, surface: &wl_surface::WlSurface, size: (u32, u32)) {
        self.draw_framed(surface, size, 0);
    }

    /// A solid colour `size` large, within a translucent shadow `margin`
    /// wide.
    fn draw_framed(&mut self, surface: &wl_surface::WlSurface, size: (u32, u32), margin: u32) {
        self.draw_framed_damaged(surface, size, margin, None);
    }

    /// [`Self::draw_framed`], its buffer damaged in `damage` alone (x, y,
    /// width, height; buffer pixels), or all of it.
    fn draw_framed_damaged(
        &mut self,
        surface: &wl_surface::WlSurface,
        size: (u32, u32),
        margin: u32,
        damage: Option<(i32, i32, i32, i32)>,
    ) {
        let m = margin as i32;
        let (iw, ih) = (size.0.max(1) as i32, size.1.max(1) as i32);
        let (w, h) = (iw + 2 * m, ih + 2 * m);
        let Ok((buffer, canvas)) = self
            .pool
            .create_buffer(w, h, w * 4, wl_shm::Format::Argb8888)
        else {
            return;
        };
        if let Some((at, _)) = &self.document
            && *at != (iw, ih)
        {
            self.document = Some(((iw, ih), document_text(iw, ih)));
        }
        let text = self.document.as_ref().map(|(_, t)| t.as_slice());
        for (i, pixel) in canvas.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let (x, y) = (i as i32 % w, i as i32 / w);
            let inside = x >= m && y >= m && x < m + iw && y < m + ih;
            let colour: u32 = match (self.clear, inside) {
                (true, _) => 0,
                (false, true) if text.is_some() => {
                    let (dx, dy) = (x - m, y - m);
                    let cover = text.map_or(0, |t| t[(dy * iw + dx) as usize]);
                    let (page, ink): ([u8; 3], [u8; 3]) = if dy < HEADER_HEIGHT as i32 {
                        ([0x1E, 0x25, 0x36], [0xE8, 0xEE, 0xF6])
                    } else {
                        ([0xF5, 0xF7, 0xFA], [0x22, 0x2A, 0x38])
                    };
                    let mixed: Vec<u32> = (0..3)
                        .map(|c| {
                            let (a, b) = (u32::from(page[c]), u32::from(ink[c]));
                            (a * (255 - u32::from(cover)) + b * u32::from(cover)) / 255
                        })
                        .collect();
                    0xff00_0000 | (mixed[0] << 16) | (mixed[1] << 8) | mixed[2]
                }
                (false, true) if self.checkered => {
                    if ((x - m) / 3 + (y - m) / 3) % 2 == 0 {
                        0xffff_ffff
                    } else {
                        0xff00_0000
                    }
                }
                (false, true) => match self.header {
                    Some(header) if y - m < HEADER_HEIGHT as i32 => header,
                    _ => self.fill.unwrap_or(WINDOW_COLOUR),
                },
                (false, false) => SHADOW_COLOUR,
            };
            pixel.copy_from_slice(&colour.to_le_bytes());
        }
        let (dx, dy, dw, dh) = damage.unwrap_or((0, 0, w, h));
        surface.damage_buffer(dx, dy, dw, dh);
        if buffer.attach_to(surface).is_ok() {
            surface.commit();
        }
        self.kept = Some(buffer);
    }

    /// A commit with nothing new but a frame callback, and its last
    /// buffer attached again without damage if `again`.
    fn commit_nothing(&self, qh: &QueueHandle<Self>, surface: &wl_surface::WlSurface, again: bool) {
        surface.frame(qh, surface.clone());
        if again && let Some(buffer) = &self.kept {
            // Still the compositor's: attached as it is, not activated
            // again as a fresh one.
            surface.attach(Some(buffer.wl_buffer()), 0, 0);
        }
        surface.commit();
    }

    /// Its window drawn again, its header the next colour, with a frame
    /// callback ([`Command::Drawing`]).
    fn draw_next(&mut self, qh: &QueueHandle<Self>, surface: &wl_surface::WlSurface) {
        let next = self.header.unwrap_or(0xff00_0000).wrapping_add(0x0001_0203) | 0xff00_0000;
        self.header = Some(next);
        surface.frame(qh, surface.clone());
        let (size, margin) = (self.size, self.margin);
        self.draw_framed(surface, size, margin);
    }

    /// A menu under the press, grabbing the keyboard.
    fn open_popup(&mut self, qh: &QueueHandle<Self>, serial: u32) {
        let (Some(window), Some(xdg), Some(seat)) = (&self.window, &self.xdg, &self.seat) else {
            return;
        };
        let Ok(positioner) = XdgPositioner::new(xdg) else {
            return;
        };
        positioner.set_size(100, 80);
        positioner.set_anchor_rect(10, 10, 1, 1);
        let Ok(popup) = Popup::new(window.xdg_surface(), &positioner, qh, &self.compositor, xdg)
        else {
            return;
        };
        popup.xdg_popup().grab(seat, serial);
        popup.wl_surface().commit();
        self.popup = Some(popup);
    }
}

impl Client {
    /// A popup under `anchor` that takes no grab ([`Command::Popup`]).
    fn open_tip(&mut self, qh: &QueueHandle<Self>, anchor: (i32, i32, i32, i32), size: (i32, i32)) {
        use wayland_protocols::xdg::shell::client::xdg_positioner::{
            Anchor as Edge, ConstraintAdjustment, Gravity,
        };
        let (Some(window), Some(xdg)) = (&self.window, &self.xdg) else {
            return;
        };
        let Ok(positioner) = XdgPositioner::new(xdg) else {
            return;
        };
        positioner.set_size(size.0, size.1);
        positioner.set_anchor_rect(anchor.0, anchor.1, anchor.2, anchor.3);
        positioner.set_anchor(Edge::BottomLeft);
        positioner.set_gravity(Gravity::BottomRight);
        positioner.set_constraint_adjustment(
            ConstraintAdjustment::SlideX
                | ConstraintAdjustment::SlideY
                | ConstraintAdjustment::FlipY,
        );
        let Ok(popup) = Popup::new(window.xdg_surface(), &positioner, qh, &self.compositor, xdg)
        else {
            return;
        };
        popup.wl_surface().commit();
        self.popup = Some(popup);
    }
}

impl WindowHandler for Client {
    fn request_close(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &Window) {
        let _ = self.events.send(Event::CloseRequested);
    }

    fn configure(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        window: &Window,
        configure: WindowConfigure,
        _: u32,
    ) {
        if let (Some(w), Some(h)) = configure.new_size {
            self.size = (w.get(), h.get());
            let floating = !(configure.is_maximized()
                || configure.is_fullscreen()
                || configure.is_tiled_left()
                || configure.is_tiled_right()
                || configure.is_tiled_top()
                || configure.is_tiled_bottom());
            if self.cell > 0 && floating {
                let c = self.cell;
                self.size = ((self.size.0 / c).max(1) * c, (self.size.1 / c).max(1) * c);
            }
        }
        let surface = window.wl_surface().clone();
        let m = self.margin as i32;
        if m > 0 {
            window
                .xdg_surface()
                .set_window_geometry(m, m, self.size.0 as i32, self.size.1 as i32);
        }
        self.draw_framed(&surface, self.size, self.margin);
        self.configures += 1;
        self.suspended
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .push(
                configure
                    .state
                    .contains(smithay_client_toolkit::reexports::csd_frame::WindowState::SUSPENDED),
            );
    }
}

impl PopupHandler for Client {
    fn configure(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        popup: &Popup,
        config: PopupConfigure,
    ) {
        let surface = popup.wl_surface().clone();
        let size = (config.width.max(1) as u32, config.height.max(1) as u32);
        self.draw(&surface, size);
        let _ = self.events.send(Event::PopupShown);
        let _ = self
            .events
            .send(Event::PopupAt(config.position.0, config.position.1));
    }

    fn done(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &Popup) {
        self.popup = None;
        let _ = self.events.send(Event::PopupDone);
    }
}

impl LayerShellHandler for Client {
    fn closed(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &LayerSurface) {}

    fn configure(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        layer: &LayerSurface,
        configure: LayerSurfaceConfigure,
        _: u32,
    ) {
        self.size = (configure.new_size.0.max(1), configure.new_size.1.max(1));
        if self.undrawn {
            return;
        }
        let surface = layer.wl_surface().clone();
        self.draw(&surface, self.size);
    }
}

impl SeatHandler for Client {
    fn seat_state(&mut self) -> &mut SeatState {
        &mut self.seats
    }

    fn new_seat(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_seat::WlSeat) {}

    fn new_capability(
        &mut self,
        _: &Connection,
        qh: &QueueHandle<Self>,
        seat: wl_seat::WlSeat,
        capability: Capability,
    ) {
        if let Some(secret) = self.acted {
            if self
                .first_seats
                .as_ref()
                .is_some_and(|first| !first.contains(&seat))
            {
                return;
            }
            let name = self
                .seats
                .info(&seat)
                .and_then(|i| i.name)
                .unwrap_or_default();
            let of = OfSeat { name, secret };
            match capability {
                Capability::Pointer => {
                    self.pointers.push(seat.get_pointer(qh, of));
                }
                Capability::Keyboard => {
                    seat.get_keyboard(qh, of.clone());
                    if let Some(manager) = &self.text_inputs {
                        manager.get_text_input(&seat, qh, of);
                    }
                }
                _ => {}
            }
            return;
        }
        if capability == Capability::Pointer
            && (self.popup_on_press
                || self.hiding
                || self.pointing
                || self.linking.is_some()
                || self.moving.is_some()
                || self.dragging.is_some())
        {
            let _ = self.seats.get_pointer(qh, &seat);
            self.seat = Some(seat);
        } else if capability == Capability::Keyboard && self.typing {
            seat.get_keyboard(qh, ());
            // To read the clipboard on Ctrl+V.
            if self.writing
                && let Some(data) = &self.data
                && self.device.is_none()
            {
                self.device = Some(data.get_data_device(qh, &seat));
            }
            if let Some(manager) = &self.text_inputs {
                self.text_input = Some(manager.get_text_input(&seat, qh, ()));
            }
        }
    }

    fn remove_capability(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: wl_seat::WlSeat,
        _: Capability,
    ) {
    }

    fn remove_seat(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_seat::WlSeat) {}
}

impl PointerHandler for Client {
    fn pointer_frame(
        &mut self,
        _: &Connection,
        qh: &QueueHandle<Self>,
        pointer: &wl_pointer::WlPointer,
        events: &[PointerEvent],
    ) {
        for event in events {
            if self.pointing {
                let pointed = match event.kind {
                    PointerEventKind::Enter { .. } => Some(Pointed::Enter),
                    PointerEventKind::Leave { .. } => Some(Pointed::Leave),
                    PointerEventKind::Motion { .. } => Some(Pointed::Motion),
                    PointerEventKind::Press { .. } => Some(Pointed::Press),
                    PointerEventKind::Release { .. } => Some(Pointed::Release),
                    PointerEventKind::Axis { .. } => Some(Pointed::Axis),
                };
                if let Some(pointed) = pointed {
                    let _ = self.events.send(Event::Pointer(pointed));
                }
            }
            if let Some(pressed) = &mut self.moving {
                match event.kind {
                    PointerEventKind::Press {
                        button: BTN_LEFT,
                        serial,
                        ..
                    } => *pressed = Some(serial),
                    PointerEventKind::Motion { .. } => {
                        if let (Some(serial), Some(window), Some(seat)) =
                            (pressed.take(), &self.window, &self.seat)
                        {
                            window.move_(seat, serial);
                        }
                    }
                    PointerEventKind::Release { .. } => *pressed = None,
                    _ => {}
                }
            }
            if let Some((_, pressed)) = &mut self.dragging {
                match event.kind {
                    PointerEventKind::Press {
                        button: BTN_LEFT,
                        serial,
                        ..
                    } => *pressed = Some(serial),
                    PointerEventKind::Motion { .. } => {
                        if let Some(serial) = pressed.take() {
                            self.start_drag(qh, serial);
                        }
                    }
                    PointerEventKind::Release { .. } => *pressed = None,
                    _ => {}
                }
            }
            let link = match (self.linking, &event.kind) {
                (
                    Some(LinkOn::Press),
                    PointerEventKind::Press {
                        button: BTN_LEFT,
                        serial,
                        ..
                    },
                )
                | (
                    Some(LinkOn::Release),
                    PointerEventKind::Release {
                        button: BTN_LEFT,
                        serial,
                        ..
                    },
                ) => Some(serial),
                _ => None,
            };
            if let (Some(serial), Some(activation), Some(seat)) =
                (link, &self.activation, &self.seat)
            {
                activation.request_token(
                    qh,
                    RequestData {
                        app_id: None,
                        seat_and_serial: Some((seat.clone(), *serial)),
                        surface: self.window.as_ref().map(|w| w.wl_surface().clone()),
                    },
                );
            }
            match event.kind {
                PointerEventKind::Enter { serial } if self.hiding => {
                    pointer.set_cursor(serial, None, 0, 0);
                }
                PointerEventKind::Press { serial, .. }
                    if self.popup_on_press && self.popup.is_none() =>
                {
                    self.open_popup(qh, serial);
                }
                _ => {}
            }
        }
    }
}

impl CompositorHandler for Client {
    fn scale_factor_changed(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_surface::WlSurface,
        _: i32,
    ) {
    }

    fn transform_changed(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_surface::WlSurface,
        _: wl_output::Transform,
    ) {
    }

    fn frame(
        &mut self,
        _: &Connection,
        qh: &QueueHandle<Self>,
        surface: &wl_surface::WlSurface,
        _: u32,
    ) {
        if let Some(done) = &self.drawing {
            done.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            self.draw_next(qh, surface);
            return;
        }
        let Some((again, done)) = &self.idle else {
            return;
        };
        done.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let again = *again;
        self.commit_nothing(qh, surface, again);
    }

    fn surface_enter(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_surface::WlSurface,
        _: &wl_output::WlOutput,
    ) {
    }

    fn surface_leave(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_surface::WlSurface,
        _: &wl_output::WlOutput,
    ) {
    }
}

impl OutputHandler for Client {
    fn output_state(&mut self) -> &mut OutputState {
        &mut self.outputs
    }

    fn new_output(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_output::WlOutput) {}

    fn update_output(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_output::WlOutput) {}

    fn output_destroyed(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_output::WlOutput) {}
}

impl ShmHandler for Client {
    fn shm_state(&mut self) -> &mut Shm {
        &mut self.shm
    }
}

impl ProvidesRegistryState for Client {
    fn registry(&mut self) -> &mut RegistryState {
        &mut self.registry
    }

    registry_handlers![OutputState, SeatState];
}

delegate_compositor!(Client);
delegate_output!(Client);
delegate_shm!(Client);
delegate_seat!(Client);
delegate_pointer!(Client);
delegate_xdg_shell!(Client);
delegate_xdg_window!(Client);
delegate_xdg_popup!(Client);
delegate_layer!(Client);
delegate_registry!(Client);
delegate_data_device!(Client);
delegate_activation!(Client);

impl ActivationHandler for Client {
    type RequestData = RequestData;

    /// The token it asked for: a linking client's is for another program
    /// ([`Event::Token`]); otherwise its window asks for the focus with it.
    fn new_token(&mut self, token: String, data: &RequestData) {
        if self.linking.is_some() {
            let _ = self.events.send(Event::Token(token));
        } else if let (Some(activation), Some(surface)) = (&self.activation, &data.surface) {
            activation.activate::<Client>(surface, token);
        }
    }
}

/// When a linking client asks for its token: at a click's press, or at
/// its release.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum LinkOn {
    Press,
    Release,
}

/// A typing client's keyboard: its modifiers' group.
impl Dispatch<wl_keyboard::WlKeyboard, ()> for Client {
    fn event(
        client: &mut Self,
        _: &wl_keyboard::WlKeyboard,
        event: wl_keyboard::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            wl_keyboard::Event::Modifiers {
                group,
                mods_depressed,
                ..
            } => {
                // XKB's Control.
                client.ctrl = mods_depressed & 0x4 != 0;
                let _ = client.events.send(Event::Group(group));
            }
            wl_keyboard::Event::Key { key, state, .. } => {
                let pressed = state == wayland_client::WEnum::Value(wl_keyboard::KeyState::Pressed);
                let _ = client.events.send(Event::Key(key, pressed));
                // Ctrl+V pastes in a writing window.
                if pressed && client.ctrl && key == 47 && client.device.is_some() {
                    client.read_clipboard();
                }
            }
            _ => {}
        }
    }
}

/// The answer to the sync after a copy.
impl Dispatch<wl_callback::WlCallback, ()> for Client {
    fn event(
        client: &mut Self,
        _: &wl_callback::WlCallback,
        _: wl_callback::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let _ = client.events.send(Event::Copied);
    }
}

impl DataSourceHandler for Client {
    fn accept_mime(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_data_source::WlDataSource,
        _: Option<String>,
    ) {
    }

    fn send_request(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        source: &wl_data_source::WlDataSource,
        mime: String,
        mut pipe: WritePipe,
    ) {
        use std::io::Write;
        if let (Some(drag), Some((uris, _))) = (&self.drag, &self.dragging)
            && drag.inner() == source
        {
            let _ = pipe.write_all(uris.as_bytes());
            return;
        }
        let Some((clip, _)) = &self.clip else {
            return;
        };
        if clip.hang {
            self.hung.push(pipe);
        } else if mime == "x-kde-passwordManagerHint" {
            let _ = pipe.write_all(b"secret");
        } else if let Some(png) = self.png {
            let _ = pipe.write_all(png);
        } else {
            let _ = pipe.write_all(clip.text.as_bytes());
        }
    }

    fn cancelled(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        source: &wl_data_source::WlDataSource,
    ) {
        self.drag_ended(source, false);
    }

    fn dnd_dropped(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_data_source::WlDataSource,
    ) {
    }

    fn dnd_finished(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        source: &wl_data_source::WlDataSource,
    ) {
        self.drag_ended(source, true);
    }

    fn action(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_data_source::WlDataSource,
        _: wl_data_device_manager::DndAction,
    ) {
    }
}

impl DataDeviceHandler for Client {
    fn enter(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_data_device::WlDataDevice,
        _: f64,
        _: f64,
        _: &wl_surface::WlSurface,
    ) {
    }

    fn leave(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &wl_data_device::WlDataDevice) {}

    fn motion(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_data_device::WlDataDevice,
        _: f64,
        _: f64,
    ) {
    }

    fn selection(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_data_device::WlDataDevice,
    ) {
    }

    fn drop_performed(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_data_device::WlDataDevice,
    ) {
    }
}

impl DataOfferHandler for Client {
    fn source_actions(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &mut DragOffer,
        _: wl_data_device_manager::DndAction,
    ) {
    }

    fn selected_action(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &mut DragOffer,
        _: wl_data_device_manager::DndAction,
    ) {
    }
}

/// Opens a window and waits until the compositor has mapped it.
pub fn open_with(
    hp: &mut Headless,
    app_id: &'static str,
    size: (u32, u32),
    popup: bool,
) -> anyhow::Result<(Rect, ClientHandle)> {
    open_showing(
        hp,
        app_id,
        Shows::Window {
            app_id,
            size,
            popup,
        },
    )
}

/// Starts a client showing `shows`, a window with `app_id`, and waits until
/// the compositor has mapped it.
pub fn open_showing(
    hp: &mut Headless,
    app_id: &'static str,
    shows: Shows,
) -> anyhow::Result<(Rect, ClientHandle)> {
    let before = hp.windows().len();
    let handle = client(hp.socket(), Some(shows))?;
    let mapped = hp.dispatch_until(WAIT, |hp| hp.windows().len() > before)?;
    anyhow::ensure!(mapped, "{app_id} was never mapped");
    let rect = rect_of(hp, app_id).context("no such window")?;
    Ok((rect, handle))
}

pub fn open(hp: &mut Headless, app_id: &'static str, size: (u32, u32)) -> anyhow::Result<Rect> {
    let (rect, handle) = open_with(hp, app_id, size, false)?;
    // The client runs as long as the compositor does.
    std::mem::forget(handle);
    Ok(rect)
}

/// A mapped window's geometry.
pub fn rect_of(hp: &Headless, app_id: &str) -> Option<Rect> {
    hp.windows()
        .into_iter()
        .find(|w| w.app_id.as_deref() == Some(app_id))
        .map(|w| w.rect)
}

/// Runs the compositor until `app_id`'s geometry is `rect`.
pub fn wait_for_rect(hp: &mut Headless, app_id: &str, rect: Rect) -> anyhow::Result<()> {
    let reached = hp.dispatch_until(WAIT, |hp| rect_of(hp, app_id) == Some(rect))?;
    anyhow::ensure!(
        reached,
        "{app_id} at {:?}, not {rect:?}",
        rect_of(hp, app_id)
    );
    Ok(())
}

/// Presses the keys in order, then releases them in reverse.
pub fn chord(hp: &mut Headless, keys: &[u32]) {
    for key in keys {
        hp.key(*key, true);
    }
    for key in keys.iter().rev() {
        hp.key(*key, false);
    }
}

/// Runs the compositor for `time` of real time.
pub fn wait(hp: &mut Headless, time: Duration) -> anyhow::Result<()> {
    hp.dispatch_until(time, |_| false)?;
    Ok(())
}

/// Waits, if need be, until the machine's clock is clear of a minute's
/// change for the `look` to come: from 2 s past a minute to 2 s before the
/// next. For the tests that count what a program showing the real time
/// draws at rest: it draws at the minute, whenever the test happens to
/// run, and a look that crosses it counts that draw.
pub fn clear_of_the_minute(hp: &mut Headless, look: Duration) -> anyhow::Result<()> {
    let second = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)?
        .as_secs_f64()
        % 60.0;
    if !(2.0..58.0 - look.as_secs_f64()).contains(&second) {
        wait(hp, Duration::from_secs_f64((62.0 - second) % 60.0))?;
    }
    Ok(())
}

/// The pointer at `at`, once the shell's surface of `namespace` takes it
/// there. A layer surface maps (and has its place) before the shell has
/// drawn it, and until it has a buffer it takes no pointer: a press then
/// goes to what is under it and is lost. On a loaded machine, with the
/// shell drawing on the CPU, that is long enough for a test's click.
pub fn over(hp: &mut Headless, at: (f64, f64), namespace: &str) -> anyhow::Result<()> {
    let start = std::time::Instant::now();
    loop {
        hp.pointer_move(at.0 - 1.0, at.1);
        hp.pointer_move(at.0, at.1);
        wait(hp, Duration::from_millis(30))?;
        // Drawn at its size too: a surface resized takes the pointer with
        // its old buffer, its parts not where they will be.
        if hp.pointer_layer().as_deref() == Some(namespace) && hp.undrawn_at(at.0, at.1).is_empty()
        {
            return Ok(());
        }
        anyhow::ensure!(
            start.elapsed() < Duration::from_secs(15),
            "{namespace} never took the pointer at {at:?}: {:?}; placed: {namespace} {:?}, \
             levels {:?}, connections {:?}, desktops {:?}",
            hp.pointer_layer(),
            hp.layer_rects(namespace),
            hp.levels_surfaces(),
            hp.connections_surfaces(),
            hp.desktops_surfaces(),
        );
    }
}

/// The pointer moved to `at` (twice: the first move may only enter a
/// surface), once every shell surface placed there shows what was asked of
/// it ([`Headless::undrawn_at`]): a layer surface has its place before its
/// buffer, and on a loaded machine the shell draws it long after.
pub fn point(hp: &mut Headless, (x, y): (f64, f64)) -> anyhow::Result<()> {
    let drawn = hp.dispatch_until(WAIT, |hp| hp.undrawn_at(x, y).is_empty())?;
    anyhow::ensure!(
        drawn,
        "at {:?}, never drawn: {:?}",
        (x, y),
        hp.undrawn_at(x, y)
    );
    hp.pointer_move(x - 1.0, y);
    hp.pointer_move(x, y);
    Ok(())
}

/// A click at `at` ([`point`]).
pub fn click(hp: &mut Headless, at: (f64, f64)) -> anyhow::Result<()> {
    point(hp, at)?;
    hp.button(BTN_LEFT, true);
    hp.button(BTN_LEFT, false);
    Ok(())
}

/// A click at `at` on the shell's surface of `namespace`, once it takes
/// the pointer there ([`over`]).
pub fn click_on(hp: &mut Headless, at: (f64, f64), namespace: &str) -> anyhow::Result<()> {
    over(hp, at, namespace)?;
    hp.button(BTN_LEFT, true);
    hp.button(BTN_LEFT, false);
    Ok(())
}

/// A click at `at` from the top left of the shell's surface of
/// `namespace`, wherever that surface is when it takes the pointer there:
/// for one that moves after it shows. A bubble opened while the one
/// above leaves goes under it, and moves up once it is gone: a click
/// where it showed first missed it (#996).
pub fn click_in(hp: &mut Headless, namespace: &str, at: (f64, f64)) -> anyhow::Result<()> {
    let start = std::time::Instant::now();
    loop {
        let place = hp.layer_rects(namespace).first().map(|(_, r)| *r);
        if let Some(r) = place {
            let point = (f64::from(r.x) + at.0, f64::from(r.y) + at.1);
            hp.pointer_move(point.0 - 1.0, point.1);
            hp.pointer_move(point.0, point.1);
            wait(hp, Duration::from_millis(30))?;
            // Still there, drawn there, and taking the pointer ([`over`]).
            let still = hp.layer_rects(namespace).first().map(|(_, r)| *r) == place;
            if still
                && hp.pointer_layer().as_deref() == Some(namespace)
                && hp.undrawn_at(point.0, point.1).is_empty()
            {
                hp.button(BTN_LEFT, true);
                hp.button(BTN_LEFT, false);
                return Ok(());
            }
        } else {
            wait(hp, Duration::from_millis(30))?;
        }
        anyhow::ensure!(
            start.elapsed() < Duration::from_secs(15),
            "{namespace} never took the pointer at {at:?} in it: {:?}; placed: {place:?}",
            hp.pointer_layer(),
        );
    }
}

/// The bubble that shows saying `summary`: its namespace, and the kit's
/// dump of it once it is drawn. The stack says its title and number, the
/// kit its controls after it; by its number, its own surface's, another
/// may show beside it.
pub fn bubble_dump(log: &Path, summary: &str) -> Option<(String, serde_json::Value)> {
    let text = logged(log);
    let title = format!("title=\"{summary}\"");
    let lines: Vec<&str> = text.lines().collect();
    let shows = lines
        .iter()
        .rposition(|l| l.contains("a bubble shows") && l.contains(&title))?;
    let line = lines[shows..]
        .iter()
        .rev()
        .find(|l| l.contains(" shows {") && l.contains("bubble:Close"))?;
    let at = line.find(" shows {")? + " shows ".len();
    let dump = serde_json::from_str(&line[at..]).ok()?;
    let serial = lines[shows].split(" serial=").nth(1)?;
    let serial = serial
        .split(|c: char| !c.is_ascii_digit())
        .next()?
        .parse()
        .ok()?;
    Some((hocus_link::bubble_namespace(serial), dump))
}

/// A click on the control `id` (`bubble:Action(open)`) of `bubble`
/// ([`bubble_dump`]), where the bubble is as it is clicked: it moves up as
/// one above it goes (#996).
pub fn press_in_bubble(
    hp: &mut Headless,
    (namespace, dump): &(String, serde_json::Value),
    id: &str,
) -> anyhow::Result<()> {
    let at = dump[id]["at"]
        .as_array()
        .ok_or_else(|| anyhow::anyhow!("no {id} in {dump}"))?;
    let n = |i: usize| at.get(i).and_then(serde_json::Value::as_f64).unwrap_or(0.0);
    click_in(hp, namespace, (n(0) + n(2) / 2.0, n(1) + n(3) / 2.0))
}

/// The shell's surfaces of `namespace`, once one at least shows what was
/// asked of it ([`Headless::drawn_layers`]): where they are.
pub fn drawn(hp: &mut Headless, namespace: &str) -> anyhow::Result<Vec<(String, Rect)>> {
    let done = hp.dispatch_until(WAIT, |hp| !hp.drawn_layers(namespace).is_empty())?;
    anyhow::ensure!(
        done,
        "{namespace} never drawn: placed {:?}",
        hp.layer_rects(namespace)
    );
    Ok(hp.drawn_layers(namespace))
}

/// Where the shell's popovers are, those drawn there only
/// ([`Headless::drawn_layers`]): one not drawn yet takes no click.
pub fn drawn_popovers(hp: &Headless) -> Vec<Rect> {
    hp.drawn_layers(hocus_link::POPOVER_NAMESPACE)
        .into_iter()
        .map(|(_, r)| r)
        .collect()
}

/// The shell's popover as the first screen shows it, saved as a PNG under
/// `HOCUS_KIT_SHOTS` as `name.png` (the kit's side-by-sides, #770); nothing
/// without the variable.
pub fn popover_shot(hp: &mut Headless, name: &str) -> anyhow::Result<()> {
    layer_shot(hp, hocus_link::POPOVER_NAMESPACE, name)
}

/// The keyboard's ring onto the bar's item `item`, as the shell logs it
/// (`Clipboard`, `Desktop { row: 0, index: 1 }`; ending in `(`, the first
/// of its kind, `Tray(`): `Super+B`, then `Tab` until the shell's log at
/// `log` says the keyboard is on it.
pub fn ring_on(hp: &mut Headless, log: &Path, item: &str) -> anyhow::Result<()> {
    const KEY_B: u32 = 48;
    let on = |text: &str| -> Option<bool> {
        let line = text.lines().rev().find(|l| {
            l.contains("the keyboard on an item") || l.contains("the keyboard into the bar")
        })?;
        let value = line.rsplit("item=").next()?.trim_end();
        Some(value == item || (item.ends_with('(') && value.starts_with(item)))
    };
    let mark = logged(log).len();
    chord(hp, &[KEY_LEFTMETA, KEY_B]);
    for _ in 0..80 {
        wait(hp, Duration::from_millis(150))?;
        let text = logged(log);
        match on(text.get(mark..).unwrap_or_default()) {
            Some(true) => return Ok(()),
            Some(false) => {
                hp.key(KEY_TAB, true);
                hp.key(KEY_TAB, false);
            }
            None => {}
        }
    }
    anyhow::bail!("the keyboard never reached {item}")
}

/// A bar's surface `namespace` shot as [`layer_shot`] does, at rest
/// (`name-rest`), the pointer on `at` (`name-hover`), and the keyboard's
/// ring on `item` ([`ring_on`], `name-ring`): the side-by-sides of its
/// items on the widget kit (#785).
pub fn bar_shots(
    hp: &mut Headless,
    log: &Path,
    (namespace, name): (&str, &str),
    at: (f64, f64),
    item: &str,
) -> anyhow::Result<()> {
    let away = (400.0, 300.0);
    hp.pointer_move(away.0, away.1);
    layer_shot(hp, namespace, &format!("{name}-rest"))?;
    over(hp, at, namespace)?;
    layer_shot(hp, namespace, &format!("{name}-hover"))?;
    hp.pointer_move(away.0, away.1);
    wait(hp, Duration::from_millis(500))?;
    ring_on(hp, log, item)?;
    layer_shot(hp, namespace, &format!("{name}-ring"))?;
    for _ in 0..2 {
        hp.key(KEY_ESC, true);
        hp.key(KEY_ESC, false);
    }
    Ok(())
}

/// The shell's surface `namespace` as the first screen shows it, saved as
/// [`popover_shot`] saves a popover.
pub fn layer_shot(hp: &mut Headless, namespace: &str, name: &str) -> anyhow::Result<()> {
    let Ok(dir) = std::env::var("HOCUS_KIT_SHOTS") else {
        eprintln!("HOCUS_KIT_SHOTS is not set: no shot");
        return Ok(());
    };
    // Its hover, its spinners and its fades at rest.
    wait(hp, Duration::from_millis(800))?;
    let rect = hp
        .drawn_layers(namespace)
        .first()
        .map(|(_, r)| *r)
        .ok_or_else(|| anyhow::anyhow!("{name}: no {namespace}"))?;
    let (width, height, bytes) = hp.screenshot(0)?;
    let w = rect.width.min(width - rect.x);
    let h = rect.height.min(height - rect.y);
    let mut out = image::RgbaImage::new(u32::try_from(w)?, u32::try_from(h)?);
    for y in 0..h {
        for x in 0..w {
            let at = usize::try_from((rect.y + y) * width + rect.x + x)? * 4;
            if let Some([b, g, r, _]) = bytes
                .get(at..at + 4)
                .and_then(|p| <[u8; 4]>::try_from(p).ok())
            {
                out.put_pixel(
                    u32::try_from(x)?,
                    u32::try_from(y)?,
                    image::Rgba([r, g, b, 255]),
                );
            }
        }
    }
    std::fs::create_dir_all(&dir)?;
    out.save(Path::new(&dir).join(format!("{name}.png")))?;
    Ok(())
}

/// A screen's refresh, as the tests step the held clock: 60 Hz.
pub const STEP: Duration = Duration::from_millis(16);

/// What `look` reads at each frame for `time`, the motions' clock held
/// and stepped a refresh at a time ([`Headless::step`]), with the time of
/// each since the first step's start. The frames come at the same moments
/// of the motions however slowly a loaded machine draws them. Once nothing
/// moves as of a frame, the frames after would show the same: it stops
/// there. The clock stays held: the caller lets it go.
pub fn sample<T>(
    hp: &mut Headless,
    time: Duration,
    mut look: impl FnMut(&Headless) -> T,
) -> anyhow::Result<Vec<(Duration, T)>> {
    hp.hold_clock();
    let start = hp.now();
    let mut out = Vec::new();
    while hp.now() - start < time {
        hp.step(STEP)?;
        out.push((hp.now() - start, look(hp)));
        if hp.still() {
            break;
        }
    }
    Ok(out)
}

/// Runs the compositor until the last frame drawn shows everything at rest
/// ([`Headless::at_rest`]): what the screen shows is then where the
/// motions end, however late a loaded machine draws it.
pub fn at_rest(hp: &mut Headless) -> anyhow::Result<()> {
    let still = hp.dispatch_until(WAIT, Headless::at_rest)?;
    anyhow::ensure!(still, "the compositor never came to rest");
    Ok(())
}

/// Whether the shell has nothing under way: each of its threads asleep
/// (`S`), twice, `look` apart, none having run in between. A shell that
/// has decided what to draw but not drawn it yet, starved of the
/// processor on a loaded machine or stopped, commits nothing for as long:
/// a pause in its commits alone does not tell rest from that (#977). It
/// does not say whether the compositor sent it something not yet read:
/// ask it once the compositor is at rest ([`at_rest`]), its messages out.
pub fn shell_idle(hp: &mut Headless, look: Duration) -> anyhow::Result<bool> {
    let pid = hp.shell_pid().context("no shell")?;
    // Each thread's id, whether it sleeps, and how long it has run (ns).
    let threads = || -> anyhow::Result<Vec<(String, bool, u64)>> {
        let mut out = Vec::new();
        for entry in std::fs::read_dir(format!("/proc/{pid}/task"))? {
            let dir = entry?.path();
            // A thread that ended meanwhile counts as awake: not idle.
            let (Ok(stat), Ok(ran)) = (
                std::fs::read_to_string(dir.join("stat")),
                std::fs::read_to_string(dir.join("schedstat")),
            ) else {
                out.push((dir.display().to_string(), false, 0));
                continue;
            };
            // The state follows the command's name, which may hold spaces
            // and parentheses: after the last `)`.
            let asleep = stat
                .rsplit_once(')')
                .is_some_and(|(_, rest)| rest.trim_start().starts_with('S'));
            let ran = ran
                .split_whitespace()
                .next()
                .and_then(|ns| ns.parse().ok())
                .context("a thread's schedstat")?;
            out.push((dir.display().to_string(), asleep, ran));
        }
        out.sort();
        Ok(out)
    };
    let first = threads()?;
    wait(hp, look)?;
    let then = threads()?;
    Ok(first == then && then.iter().all(|t| t.1))
}

/// What a program logged to the file at `path`, its whole lines alone
/// and without its colours' escape sequences. A line is written while the
/// test reads: its start, read alone, would be a line that never was (a
/// JSON value cut short), so it counts once it ends.
pub fn logged(path: &Path) -> String {
    let mut bytes = std::fs::read(path).unwrap_or_default();
    let whole = bytes
        .iter()
        .rposition(|b| *b == b'\n')
        .map_or(0, |at| at + 1);
    bytes.truncate(whole);
    let text = String::from_utf8_lossy(&bytes);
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

/// The JSON value of the last line [`logged`] to `path` that holds
/// `marker` (` shows {`), the value from the marker's last character.
pub fn last_json(path: &Path, marker: &str) -> Option<serde_json::Value> {
    let text = logged(path);
    let line = text.lines().rev().find(|l| l.contains(marker))?;
    let at = line.find(marker)? + marker.len() - 1;
    serde_json::from_str(&line[at..]).ok()
}

impl Client {
    /// [`Command::Hold`].
    #[allow(clippy::too_many_arguments)]
    fn hold(
        &self,
        qh: &QueueHandle<Self>,
        surface: &wl_surface::WlSurface,
        seat: &str,
        lock: bool,
        persistent: bool,
        region: Option<(i32, i32, i32, i32)>,
        hint: Option<(f64, f64)>,
    ) -> anyhow::Result<()> {
        let constraints = self
            .constraints
            .as_ref()
            .context("no zwp_pointer_constraints_v1")?;
        let pointer = self
            .pointers
            .iter()
            .find(|p| p.data::<OfSeat>().is_some_and(|of| of.name == seat))
            .with_context(|| format!("no pointer of {seat}"))?;
        let of = pointer.data::<OfSeat>().cloned().context("no seat")?;
        let region = region
            .map(|(x, y, w, h)| -> anyhow::Result<_> {
                let region = smithay_client_toolkit::compositor::Region::new(&self.compositor)?;
                region.add(x, y, w, h);
                Ok(region)
            })
            .transpose()?;
        let lifetime = if persistent {
            zwp_pointer_constraints_v1::Lifetime::Persistent
        } else {
            zwp_pointer_constraints_v1::Lifetime::Oneshot
        };
        let wl_region = region.as_ref().map(|r| r.wl_region());
        if lock {
            let locked = constraints.lock_pointer(surface, pointer, wl_region, lifetime, qh, of);
            if let Some((x, y)) = hint {
                locked.set_cursor_position_hint(x, y);
            }
        } else {
            constraints.confine_pointer(surface, pointer, wl_region, lifetime, qh, of);
        }
        // The hint is the surface's state, applied at its commit.
        surface.commit();
        Ok(())
    }
}

impl Dispatch<ZwpPointerConstraintsV1, ()> for Client {
    fn event(
        _: &mut Self,
        _: &ZwpPointerConstraintsV1,
        _: <ZwpPointerConstraintsV1 as Proxy>::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<ZwpLockedPointerV1, OfSeat> for Client {
    fn event(
        client: &mut Self,
        _: &ZwpLockedPointerV1,
        event: zwp_locked_pointer_v1::Event,
        of: &OfSeat,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let held = match event {
            zwp_locked_pointer_v1::Event::Locked => true,
            zwp_locked_pointer_v1::Event::Unlocked => false,
            _ => return,
        };
        let _ = client
            .events
            .send(Event::OnSeat(of.name.clone(), Seated::Held(held)));
    }
}

impl Dispatch<ZwpConfinedPointerV1, OfSeat> for Client {
    fn event(
        client: &mut Self,
        _: &ZwpConfinedPointerV1,
        event: zwp_confined_pointer_v1::Event,
        of: &OfSeat,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let held = match event {
            zwp_confined_pointer_v1::Event::Confined => true,
            zwp_confined_pointer_v1::Event::Unconfined => false,
            _ => return,
        };
        let _ = client
            .events
            .send(Event::OnSeat(of.name.clone(), Seated::Held(held)));
    }
}

impl Dispatch<WpCursorShapeManagerV1, ()> for Client {
    fn event(
        _: &mut Self,
        _: &WpCursorShapeManagerV1,
        _: <WpCursorShapeManagerV1 as Proxy>::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<WpCursorShapeDeviceV1, ()> for Client {
    fn event(
        _: &mut Self,
        _: &WpCursorShapeDeviceV1,
        _: <WpCursorShapeDeviceV1 as Proxy>::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<ZwpTextInputManagerV3, ()> for Client {
    fn event(
        _: &mut Self,
        _: &ZwpTextInputManagerV3,
        _: <ZwpTextInputManagerV3 as Proxy>::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

/// A writing client's text input: enabled with its caret as its window
/// takes the keyboard, disabled as it loses it, as toolkits do.
impl Dispatch<ZwpTextInputV3, ()> for Client {
    fn event(
        client: &mut Self,
        input: &ZwpTextInputV3,
        event: zwp_text_input_v3::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            zwp_text_input_v3::Event::Enter { .. } => {
                input.enable();
                if let Some((x, y, w, h)) = client.caret {
                    input.set_cursor_rectangle(x, y, w, h);
                }
                input.commit();
            }
            zwp_text_input_v3::Event::Leave { .. } => {
                input.disable();
                input.commit();
            }
            zwp_text_input_v3::Event::CommitString { text } => {
                client.committing = text;
            }
            zwp_text_input_v3::Event::Done { .. } => {
                if let Some(text) = client.committing.take() {
                    let _ = client.events.send(Event::Committed(text));
                }
            }
            _ => {}
        }
    }
}

/// An acted client's pointer, of seat `of`.
impl Dispatch<wl_pointer::WlPointer, OfSeat> for Client {
    fn event(
        client: &mut Self,
        _: &wl_pointer::WlPointer,
        event: wl_pointer::Event,
        of: &OfSeat,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let seated = match event {
            wl_pointer::Event::Enter { .. } => Seated::Enter,
            wl_pointer::Event::Button { button, state, .. } => {
                if state == wayland_client::WEnum::Value(wl_pointer::ButtonState::Pressed) {
                    Seated::Press(button)
                } else {
                    Seated::Release
                }
            }
            wl_pointer::Event::Axis { .. } => Seated::Axis,
            wl_pointer::Event::Motion {
                surface_x,
                surface_y,
                ..
            } => Seated::Motion(surface_x, surface_y),
            _ => return,
        };
        let _ = client.events.send(Event::OnSeat(of.name.clone(), seated));
    }
}

/// An acted client's keyboard, of seat `of`.
impl Dispatch<wl_keyboard::WlKeyboard, OfSeat> for Client {
    fn event(
        client: &mut Self,
        _: &wl_keyboard::WlKeyboard,
        event: wl_keyboard::Event,
        of: &OfSeat,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let seated = match event {
            wl_keyboard::Event::Enter { .. } => Seated::Focus(true),
            wl_keyboard::Event::Leave { .. } => Seated::Focus(false),
            wl_keyboard::Event::Key { key, state, .. } => Seated::Key(
                key,
                state == wayland_client::WEnum::Value(wl_keyboard::KeyState::Pressed),
            ),
            _ => return,
        };
        let _ = client.events.send(Event::OnSeat(of.name.clone(), seated));
    }
}

/// An acted client's text input of seat `of`: enabled as its keyboard
/// comes, for a password when it is one.
impl Dispatch<ZwpTextInputV3, OfSeat> for Client {
    fn event(
        _: &mut Self,
        input: &ZwpTextInputV3,
        event: zwp_text_input_v3::Event,
        of: &OfSeat,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        use zwp_text_input_v3::{ContentHint, ContentPurpose};
        match event {
            zwp_text_input_v3::Event::Enter { .. } => {
                input.enable();
                if of.secret {
                    input.set_content_type(ContentHint::SensitiveData, ContentPurpose::Password);
                }
                input.commit();
            }
            zwp_text_input_v3::Event::Leave { .. } => {
                input.disable();
                input.commit();
            }
            _ => {}
        }
    }
}

impl Dispatch<ZwpIdleInhibitManagerV1, ()> for Client {
    fn event(
        _: &mut Self,
        _: &ZwpIdleInhibitManagerV1,
        _: <ZwpIdleInhibitManagerV1 as Proxy>::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<ZwpIdleInhibitorV1, ()> for Client {
    fn event(
        _: &mut Self,
        _: &ZwpIdleInhibitorV1,
        _: <ZwpIdleInhibitorV1 as Proxy>::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<OrgKdeKwinServerDecorationManager, ()> for Client {
    fn event(
        _: &mut Self,
        _: &OrgKdeKwinServerDecorationManager,
        _: <OrgKdeKwinServerDecorationManager as Proxy>::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<OrgKdeKwinServerDecoration, ()> for Client {
    fn event(
        client: &mut Self,
        _: &OrgKdeKwinServerDecoration,
        event: org_kde_kwin_server_decoration::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let org_kde_kwin_server_decoration::Event::Mode { mode } = event {
            let server =
                mode == wayland_client::WEnum::Value(org_kde_kwin_server_decoration::Mode::Server);
            let _ = client.events.send(Event::KdeMode { server });
        }
    }
}

impl Dispatch<ZxdgExporterV2, ()> for Client {
    fn event(
        _: &mut Self,
        _: &ZxdgExporterV2,
        _: <ZxdgExporterV2 as Proxy>::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<ZxdgExportedV2, ()> for Client {
    fn event(
        client: &mut Self,
        _: &ZxdgExportedV2,
        event: zxdg_exported_v2::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let zxdg_exported_v2::Event::Handle { handle } = event {
            let _ = client.events.send(Event::Exported(handle));
        }
    }
}

impl Dispatch<ZxdgImporterV2, ()> for Client {
    fn event(
        _: &mut Self,
        _: &ZxdgImporterV2,
        _: <ZxdgImporterV2 as Proxy>::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<ZxdgImportedV2, ()> for Client {
    fn event(
        client: &mut Self,
        _: &ZxdgImportedV2,
        event: zxdg_imported_v2::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let zxdg_imported_v2::Event::Destroyed = event {
            let _ = client.events.send(Event::ImportGone);
        }
    }
}

impl Dispatch<ExtIdleNotifierV1, ()> for Client {
    fn event(
        _: &mut Self,
        _: &ExtIdleNotifierV1,
        _: <ExtIdleNotifierV1 as Proxy>::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<ExtIdleNotificationV1, bool> for Client {
    fn event(
        client: &mut Self,
        _: &ExtIdleNotificationV1,
        event: ext_idle_notification_v1::Event,
        input: &bool,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let input = *input;
        let said = match event {
            ext_idle_notification_v1::Event::Idled => Event::Idled { input },
            ext_idle_notification_v1::Event::Resumed => Event::Resumed { input },
            _ => return,
        };
        let _ = client.events.send(said);
    }
}

// --- Another program's windows (#595) -------------------------------------------------

/// What [`as_other_program`] reads: the compositor's socket, its window's
/// app id, whether it exports it, the handle it opens it as the child of.
const OTHER_SOCKET: &str = "HOCUS_TEST_OTHER_SOCKET";
const OTHER_APP: &str = "HOCUS_TEST_OTHER_APP";
const OTHER_EXPORT: &str = "HOCUS_TEST_OTHER_EXPORT";
const OTHER_PARENT: &str = "HOCUS_TEST_OTHER_PARENT";

/// The body of `foreign::another_program` (and of `annotate`'s): run by
/// [`other_program`] as a process of its own, a window of another program
/// until the compositor goes (the desktop tells programs apart by their
/// process: a window of the test's own would take the focus as the
/// user's). With [`OTHER_PARENT`], its window is the child of that
/// xdg-foreign handle and asks for the focus with a token of its own, as
/// the desktop portal's backend shows its dialogs; with [`OTHER_EXPORT`],
/// it prints its window's handle (`exported HANDLE`). Run alone, it does
/// nothing.
pub fn as_other_program() -> anyhow::Result<()> {
    let Some(socket) = std::env::var_os(OTHER_SOCKET) else {
        return Ok(());
    };
    let app_id: &'static str = std::env::var(OTHER_APP)
        .unwrap_or_else(|_| "test.other".to_owned())
        .leak();
    let size = (500, 400);
    let client = match std::env::var(OTHER_PARENT) {
        Ok(handle) => {
            let client = client(Path::new(&socket), None)?;
            client.commands.send(Command::OpenDialog {
                app_id,
                size,
                handle,
            })?;
            client.commands.send(Command::Activate(None))?;
            client
        }
        Err(_) => {
            let shows = Shows::Window {
                app_id,
                size,
                popup: false,
            };
            client(Path::new(&socket), Some(shows))?
        }
    };
    if std::env::var_os(OTHER_EXPORT).is_some() {
        client.commands.send(Command::Export)?;
    }
    // Its events end with its connection, as the compositor goes.
    while let Ok(event) = client.events.recv() {
        if let Event::Exported(handle) = event {
            println!("exported {handle}");
        }
    }
    Ok(())
}

/// Another program's window ([`as_other_program`]), stopped by its own PID
/// when dropped; what it prints, line by line.
pub struct OtherProgram {
    child: std::process::Child,
    pub lines: mpsc::Receiver<String>,
}

impl Drop for OtherProgram {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl OtherProgram {
    /// Its window's xdg-foreign handle, once it has printed it.
    pub fn handle(&self, hp: &mut Headless) -> anyhow::Result<String> {
        let mut handle = None;
        let got = hp.dispatch_until(WAIT, |_| {
            if let Ok(line) = self.lines.try_recv()
                && let Some(h) = line.strip_prefix("exported ")
            {
                handle = Some(h.to_owned());
            }
            handle.is_some()
        })?;
        anyhow::ensure!(got, "no handle exported");
        handle.context("no handle")
    }
}

/// Starts another program's window, `app_id`, through the test program's
/// `foreign::another_program` test, and waits until it is mapped: exported or not,
/// the child of `parent` (a handle) or not.
pub fn other_program(
    hp: &mut Headless,
    app_id: &str,
    export: bool,
    parent: Option<&str>,
) -> anyhow::Result<OtherProgram> {
    use std::io::BufRead;
    let mut command = std::process::Command::new(std::env::current_exe()?);
    command
        .args(["--exact", "foreign::another_program", "--nocapture"])
        .env(OTHER_SOCKET, hp.socket())
        .env(OTHER_APP, app_id)
        .stdout(std::process::Stdio::piped());
    if export {
        command.env(OTHER_EXPORT, "1");
    }
    if let Some(parent) = parent {
        command.env(OTHER_PARENT, parent);
    }
    let mut child = command.spawn()?;
    let stdout = child.stdout.take().context("no output")?;
    let (sender, lines) = mpsc::channel();
    std::thread::spawn(move || {
        for line in std::io::BufReader::new(stdout)
            .lines()
            .map_while(Result::ok)
        {
            if sender.send(line).is_err() {
                break;
            }
        }
    });
    let other = OtherProgram { child, lines };
    let app = app_id.to_owned();
    let mapped = hp.dispatch_until(WAIT, |hp| {
        hp.windows()
            .iter()
            .any(|w| w.app_id.as_deref() == Some(app.as_str()))
    })?;
    anyhow::ensure!(mapped, "{app_id} never mapped: {:?}", hp.windows());
    Ok(other)
}

/// A document's text for a window `w` × `h`: its coverage, a byte a pixel,
/// a title in the header then paragraphs, with the system's sans font
/// (fontdue), else grey lines where the words would be.
fn document_text(w: i32, h: i32) -> Vec<u8> {
    let mut cover = vec![0u8; (w.max(1) * h.max(1)) as usize];
    let font = ["/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf"]
        .iter()
        .find_map(|path| std::fs::read(path).ok())
        .and_then(|bytes| fontdue::Font::from_bytes(bytes, fontdue::FontSettings::default()).ok());
    let lines = [
        (17.0, 26, "Notes — réunion du jeudi"),
        (15.0, 72, "Ordre du jour"),
        (
            13.0,
            100,
            "Le compositeur dessine les fenêtres qui s’ouvrent à travers",
        ),
        (
            13.0,
            120,
            "une vitre de glace qui dégèle : l’image se réfracte, puis",
        ),
        (
            13.0,
            140,
            "la glace fond en verre clair, et un reflet la traverse.",
        ),
        (
            13.0,
            172,
            "1. Les budgets : 23 images à l’ouverture, 19 à la fermeture.",
        ),
        (13.0, 192, "2. Le texte ne doit plus onduler après 200 ms."),
        (
            13.0,
            212,
            "3. Les bords de la fenêtre restent droits du début à la fin.",
        ),
        (
            13.0,
            244,
            "Prochaine étape : l’essayer sur le portable, en vrai.",
        ),
        (
            13.0,
            264,
            "Puis comparer avec la buée qui s’efface et la pluie.",
        ),
    ];
    for (size, baseline, text) in lines {
        if baseline + 4 >= h {
            break;
        }
        let mut x = 18.0f32;
        for ch in text.chars() {
            let Some(font) = &font else {
                // Grey lines, a word's worth at a time.
                let x0 = x as i32;
                x += size * 0.55;
                if ch == ' ' || x0 >= w - 18 {
                    continue;
                }
                for yy in baseline - (size * 0.6) as i32..baseline {
                    for xx in x0..(x as i32).min(w - 18) {
                        cover[(yy * w + xx) as usize] = 150;
                    }
                }
                continue;
            };
            let (metrics, bitmap) = font.rasterize(ch, size);
            let (gx, gy) = (
                x as i32 + metrics.xmin,
                baseline - metrics.height as i32 - metrics.ymin,
            );
            for row in 0..metrics.height as i32 {
                for col in 0..metrics.width as i32 {
                    let (px, py) = (gx + col, gy + row);
                    if px < 0 || py < 0 || px >= w - 8 || py >= h {
                        continue;
                    }
                    let c = bitmap[(row * metrics.width as i32 + col) as usize];
                    let at = (py * w + px) as usize;
                    cover[at] = cover[at].max(c);
                }
            }
            x += metrics.advance_width;
        }
    }
    cover
}

/// A compositor for an effect's screenshots, its configuration, its
/// windows' clients and the shell's home (dropped last).
pub type Desk = (
    Headless,
    hocus_compositor::Config,
    Vec<ClientHandle>,
    tempfile::TempDir,
);

/// What the screenshots of an effect on the wallpaper show (#802, #804),
/// on GLES at 1440 × 900 over "Nuit": the shell's bar (in French) and two
/// windows of text, at rest; the clock held.
pub fn effects_desk() -> anyhow::Result<Desk> {
    let home = tempfile::tempdir()?;
    let at = |sub: &str| home.path().join(sub).display().to_string();
    for sub in ["home", "config", "cache", "state", "data"] {
        std::fs::create_dir_all(home.path().join(sub))?;
    }
    let script = shell_script(
        home.path(),
        &shell_program(),
        &[
            ("LC_ALL", "fr_FR.UTF-8".to_owned()),
            ("LANG", "fr_FR.UTF-8".to_owned()),
            ("HOME", at("home")),
            ("XDG_CONFIG_HOME", at("config")),
            ("XDG_CACHE_HOME", at("cache")),
            ("XDG_STATE_HOME", at("state")),
            ("XDG_DATA_HOME", at("data")),
        ],
    )?;
    let mut config = hocus_compositor::Config::default();
    config.wallpaper.picture = hocus_link::wallpaper::Picture::of("night").unwrap_or_default();
    let mut hp = Headless::start_with_shell(
        hocus_compositor::HeadlessConfig {
            outputs: vec![hocus_compositor::OutputSpec::new(1440, 900)],
            ..gles()
        },
        config.clone(),
        Some(script),
    )?;
    anyhow::ensure!(hp.renderer() == "gles", "no GLES here");
    let up = hp.dispatch_until(Duration::from_secs(20), |hp| hp.levels_commits() > 0)?;
    anyhow::ensure!(up, "no bar");
    let mut clients = Vec::new();
    for (app_id, rect) in [
        ("test.notes", Rect::new(110, 150, 430, 300)),
        ("test.page", Rect::new(620, 300, 520, 380)),
    ] {
        let (_, client) = open_showing(
            &mut hp,
            app_id,
            Shows::Document {
                app_id,
                size: (rect.width as u32, rect.height as u32),
            },
        )?;
        clients.push(client);
        let id = hp
            .windows()
            .into_iter()
            .find(|w| w.app_id.as_deref() == Some(app_id))
            .map(|w| w.id)
            .context("no such window")?;
        hp.place_window(id, rect);
    }
    wait(&mut hp, Duration::from_secs(2))?;
    hp.hold_clock();
    Ok((hp, config, clients, home))
}

/// A notifications server of the test's own, on a session bus of its
/// own; none without `dbus-daemon`.
pub struct Notifications {
    pub address: String,
    said: std::sync::Arc<std::sync::Mutex<Vec<Note>>>,
    daemon: std::process::Child,
    _connection: zbus::Connection,
    _runtime: tokio::runtime::Runtime,
}

/// A notification as the server heard it: its summary, its body, and
/// whether it came with an image (`image-data`); its id (the one it
/// replaced, else a new one), its actions' keys and its progress
/// (`value`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Note {
    pub summary: String,
    pub body: String,
    pub image: bool,
    pub id: u32,
    pub actions: Vec<String>,
    pub value: Option<i32>,
}

impl Drop for Notifications {
    fn drop(&mut self) {
        let _ = self.daemon.kill();
        let _ = self.daemon.wait();
    }
}

struct Server(std::sync::Arc<std::sync::Mutex<Vec<Note>>>);

#[zbus::interface(name = "org.freedesktop.Notifications")]
impl Server {
    #[allow(clippy::too_many_arguments)]
    fn notify(
        &self,
        _app: String,
        replaces: u32,
        _icon: String,
        summary: String,
        body: String,
        actions: Vec<String>,
        hints: std::collections::HashMap<String, zbus::OwnedVariant>,
        _timeout: i32,
    ) -> u32 {
        let mut said = self
            .0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let id = if replaces > 0 {
            replaces
        } else {
            said.len() as u32 + 1
        };
        said.push(Note {
            summary,
            body,
            image: hints.contains_key("image-data"),
            id,
            // Key, label, key, label…: the keys.
            actions: actions.iter().step_by(2).cloned().collect(),
            value: hints
                .get("value")
                .and_then(|v| i32::try_from(v.clone()).ok()),
        });
        id
    }
}

impl Notifications {
    pub fn start(dir: &std::path::Path) -> anyhow::Result<Option<Self>> {
        if std::process::Command::new("dbus-daemon")
            .arg("--version")
            .output()
            .is_err()
        {
            missing("dbus-daemon");
        }
        std::fs::create_dir_all(dir)?;
        let (daemon, address) = private_bus(dir)?;
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(1)
            .enable_all()
            .build()?;
        let said = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let connection = runtime.block_on(
            zbus::connection::Builder::address(address.as_str())
                .name("org.freedesktop.Notifications")
                .serve_at("/org/freedesktop/Notifications", Server(said.clone()))
                .build(),
        )?;
        Ok(Some(Self {
            address,
            said,
            daemon,
            _connection: connection,
            _runtime: runtime,
        }))
    }

    /// The user chose action `key` of notification `id`, as the server
    /// says it (`ActionInvoked`).
    pub fn invoke(&self, id: u32, key: &str) -> anyhow::Result<()> {
        let connection = self._connection.clone();
        let key = key.to_owned();
        self._runtime.block_on(async move {
            connection
                .emit_signal(
                    None::<&str>,
                    "/org/freedesktop/Notifications",
                    "org.freedesktop.Notifications",
                    "ActionInvoked",
                    &(id, key),
                )
                .await
        })?;
        Ok(())
    }

    /// The summaries said, in order.
    pub fn said(&self) -> Vec<String> {
        self.notes().into_iter().map(|n| n.summary).collect()
    }

    /// The notifications said, in order.
    pub fn notes(&self) -> Vec<Note> {
        self.said
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    }
}

/// Sends a notification on the bus at `address` as `app` (its hints:
/// `transient`, `urgency`…), from a client of its own; its id.
pub fn notify(
    address: &str,
    app: &str,
    summary: &str,
    body: &str,
    hints: Vec<(&'static str, zbus::OwnedVariant)>,
) -> anyhow::Result<u32> {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    let hints: std::collections::HashMap<&str, zbus::OwnedVariant> = hints.into_iter().collect();
    let body = (
        app,
        0u32,
        "",
        summary,
        body,
        Vec::<&str>::new(),
        hints,
        -1i32,
    );
    runtime.block_on(async move {
        let client = zbus::connection::Builder::address(address).build().await?;
        let reply = client
            .call_method(
                Some("org.freedesktop.Notifications"),
                "/org/freedesktop/Notifications",
                Some("org.freedesktop.Notifications"),
                "Notify",
                &body,
            )
            .await?;
        anyhow::Ok(reply.body().deserialize::<u32>()?)
    })
}

/// The id of the window of `app_id`, on any desktop.
pub fn id_of(hp: &Headless, app_id: &str) -> anyhow::Result<hocus_compositor::model::WindowId> {
    hp.all_windows()
        .into_iter()
        .find(|w| w.1.as_deref() == Some(app_id))
        .map(|w| w.0)
        .ok_or_else(|| anyhow::anyhow!("no window {app_id}"))
}

/// The first screen's first desktop made project `name`, `folder` (made
/// here) its folder, as the Settings' line makes one (`project-make`).
pub fn make_project(hp: &mut Headless, folder: &Path, name: &str) -> anyhow::Result<()> {
    use std::io::{BufRead, Write};
    std::fs::create_dir_all(folder)?;
    let path = hp.control_socket().context("no control socket")?.to_owned();
    let mut stream = UnixStream::connect(path)?;
    stream.write_all(b"msg screens\n")?;
    let reader = stream.try_clone()?;
    let (said, heard) = mpsc::channel();
    std::thread::spawn(move || {
        for line in std::io::BufReader::new(reader)
            .lines()
            .map_while(Result::ok)
        {
            if said.send(line).is_err() {
                return;
            }
        }
    });
    let mut lines = 0;
    hp.dispatch_until(WAIT, |_| {
        lines += heard.try_iter().count();
        lines > 0
    })?;
    stream.write_all(
        format!(
            "project-make\tHEADLESS-1\t1\t{name}\t{}\n",
            folder.display()
        )
        .as_bytes(),
    )?;
    let mut made = false;
    hp.dispatch_until(WAIT, |_| {
        made |= heard.try_iter().any(|l| l.contains("project-made"));
        made
    })?;
    anyhow::ensure!(made, "project {name} not made");
    Ok(())
}

/// `hocus msg a11y`'s answer once, from a thread while the loop runs:
/// for what holds at once (no shell); else [`a11y_holding`].
pub fn a11y_once(hp: &mut Headless) -> anyhow::Result<String> {
    use std::io::{Read, Write};
    let path = hp.control_socket().context("no control socket")?.to_owned();
    let (said, heard) = mpsc::channel();
    std::thread::spawn(move || {
        let asked = (|| -> std::io::Result<String> {
            let mut stream = UnixStream::connect(&path)?;
            stream.set_read_timeout(Some(WAIT))?;
            stream.write_all(b"msg a11y\n")?;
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
    Ok(answer.context("no answer")??)
}

/// What screen readers read (`hocus msg a11y`), asked again until it
/// holds every line of `want`; else the error says what it held. Never
/// read once: the shell tells a surface's rows as it draws them, which
/// on a loaded machine comes a while after the test saw it open (#1032).
pub fn a11y_holding(hp: &mut Headless, want: &[&str]) -> anyhow::Result<String> {
    let start = std::time::Instant::now();
    loop {
        let said = a11y_once(hp)?;
        if want.iter().all(|w| said.contains(w)) {
            return Ok(said);
        }
        if start.elapsed() > WAIT {
            let missing: Vec<&&str> = want.iter().filter(|w| !said.contains(**w)).collect();
            anyhow::bail!("screen readers never read {missing:?}; they read:\n{said}");
        }
        wait(hp, Duration::from_millis(100))?;
    }
}
