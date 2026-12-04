//! The Hocuspanda desktop's compositor.

use std::{
    io::IsTerminal,
    path::{Path, PathBuf},
    process::ExitCode,
};

use clap::{Parser, ValueEnum};
use hocus_compositor::{
    BackendKind, Config, CursorEnv, HeadlessConfig, Options, OutputSpec, RendererChoice,
    SystemKeyboard,
};
use tracing_subscriber::EnvFilter;

/// The Hocuspanda desktop's compositor.
#[derive(Debug, Parser)]
#[command(name = "hocuspanda", version)]
struct Args {
    /// Where to draw. Default: in a window when started from a graphical
    /// session, as the session itself on a virtual terminal otherwise.
    #[arg(long, value_enum)]
    backend: Option<BackendArg>,

    /// Directory of the Wayland socket. Default: $XDG_RUNTIME_DIR, or a
    /// fresh private directory for the headless backend.
    #[arg(long, value_name = "DIR")]
    runtime_dir: Option<PathBuf>,

    /// Command to start once the compositor is ready (repeatable).
    #[arg(long, value_name = "COMMAND")]
    spawn: Vec<String>,

    /// Headless output, WIDTHxHEIGHT[@SCALE][+X+Y][:WIDTHxHEIGHTmm]
    /// (repeatable). Without a position, it goes to the right of the
    /// previous one; with a size in millimetres and no scale, it takes 1
    /// or 2 by its density, as a screen does.
    #[arg(long = "output", value_name = "SPEC")]
    outputs: Vec<OutputSpec>,

    /// Renderer, headless and on a virtual terminal. Auto: GLES, else
    /// pixman (on a virtual terminal, when GLES does not start on the GPU).
    #[arg(long, value_enum, default_value_t = RendererArg::Auto)]
    renderer: RendererArg,

    /// The GPU the headless renderer draws on, by its render node
    /// (/dev/dri/renderD*). Default: the first GPU that has one.
    #[arg(long, value_name = "PATH")]
    render_node: Option<PathBuf>,

    /// Do not start XWayland: X11 applications will not run.
    #[arg(long)]
    no_xwayland: bool,

    /// Configuration file. Default: $XDG_CONFIG_HOME/hocuspanda/config.toml.
    #[arg(long, value_name = "FILE")]
    config: Option<PathBuf>,

    /// Do not start the shell (the bar); its space is kept all the same.
    #[arg(long)]
    no_shell: bool,

    /// The shell's program. Default: hocuspanda-shell next to this
    /// program, else in PATH.
    #[arg(long, value_name = "PATH")]
    shell: Option<PathBuf>,

    /// Start the Hocuspanda camera (hocus-camera next to this program)
    /// nested or headless too: its "Hocuspanda" source appears on the
    /// PipeWire it is given (PIPEWIRE_REMOTE). On a virtual terminal it
    /// always starts.
    #[arg(long)]
    camera: bool,

    /// Start the Hocuspanda microphone (hocus-voice next to this program)
    /// nested or headless too: its "Hocuspanda" source appears on the
    /// PipeWire it is given (PIPEWIRE_REMOTE), and reads that PipeWire's
    /// default microphone while it is read. On a virtual terminal it
    /// always starts.
    #[arg(long)]
    voice: bool,

    /// Run as the user's session, as a display manager starts it
    /// (hocuspanda-session): on the virtual terminal unless --backend says
    /// otherwise, and once ready, the user's systemd and D-Bus are told
    /// WAYLAND_DISPLAY and DISPLAY, for the programs they start.
    #[arg(long)]
    session: bool,

    /// The session bus the desktop serves the notifications on, and the
    /// programs it starts use: an address, as `dbus-daemon --session
    /// --print-address` prints it. Without it, only the session on a
    /// virtual terminal serves them, on its own session bus; nested or
    /// headless, none is served, so that the live session's is never
    /// taken.
    #[arg(long, value_name = "ADDRESS")]
    session_bus: Option<String>,

    /// The system bus whose logind the session menu asks to suspend,
    /// restart or power off, and whose logind's sleeps and UPower's power
    /// source the session follows (locking before sleep, the idle delay on
    /// battery): an address. Without it, only the session on a virtual
    /// terminal uses the system's; nested or headless, there are none, so
    /// that the machine it runs on is never powered off nor waits for it.
    #[arg(long, value_name = "ADDRESS")]
    system_bus: Option<String>,
}

/// The shell's program.
const SHELL: &str = "hocuspanda-shell";

#[derive(Debug, Clone, Copy, ValueEnum)]
enum BackendArg {
    /// The session itself, on a virtual terminal: the screens, keyboards
    /// and mice of the seat.
    Tty,
    /// In a window of the current session.
    Winit,
    /// Without a screen, into offscreen buffers.
    Headless,
}

#[derive(Debug, Clone, Copy, ValueEnum)]
enum RendererArg {
    /// GLES on a render node when there is one, pixman otherwise.
    Auto,
    Gles,
    /// Software rendering.
    Pixman,
    /// GLES on Mesa's software device (llvmpipe), headless only, never a
    /// GPU: to measure what the compositor's own code costs on a machine
    /// whose GPU must not be touched (docs/performance.md).
    GlesSoftware,
}

fn main() -> ExitCode {
    let args = Args::parse();
    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into());
    let filter = match hocus_panic::LOG.parse() {
        Ok(panics) => filter.add_directive(panics),
        Err(_) => filter,
    };
    // Written by a thread of its own: a session's stderr is a pipe to the
    // journal, which may be slow to take it, and the loop never waits for
    // it (#965). Past the lines it holds, a line is dropped rather than
    // waited for. Kept until `main` ends, which writes what is left.
    let (writer, _written) = tracing_appender::non_blocking::NonBlockingBuilder::default()
        .lossy(true)
        .thread_name("log")
        .finish(std::io::stderr());
    tracing_subscriber::fmt()
        .with_writer(writer)
        // A session's stderr goes to the journal, which shows no colours.
        .with_ansi(std::io::stderr().is_terminal())
        .with_env_filter(filter)
        .init();
    // A panic, of the loop or of a thread, is in the journal (#778).
    hocus_panic::install();
    let backend = args.backend.unwrap_or_else(|| {
        let graphical = ["WAYLAND_DISPLAY", "DISPLAY"]
            .iter()
            .any(|v| std::env::var_os(v).is_some_and(|v| !v.is_empty()));
        if graphical && !args.session {
            BackendArg::Winit
        } else {
            BackendArg::Tty
        }
    });
    let file = args.config.or_else(Config::default_path);
    // Once, before the loop: what the themes' earlier model remembered,
    // taken over by the layer over one's own look (#998).
    if let (Some(file), Some(state)) = (file.as_deref(), Config::default_state_dir()) {
        match hocus_config::theme::take_over_file(file, &state) {
            Ok(true) => tracing::info!("the themes' earlier memory taken over (#998)"),
            Ok(false) => {}
            Err(err) => tracing::warn!(%err, "the themes' earlier memory not taken over"),
        }
    }
    let mut config = file.as_deref().map(Config::load).unwrap_or_default();
    config.file = file;
    // Once, before the loop: the keyboard the system was set up with, for
    // when the configuration names none (now, or once it changes).
    config.system_keyboard = SystemKeyboard::read(Path::new(SystemKeyboard::PATH));
    config.cursor_env = CursorEnv::from_process();
    // PAM; a test's password only in a build for tests (docs/design/lock.md).
    config.lock_auth = hocus_compositor::Authenticator::from_env();
    config.state_dir = Config::default_state_dir();
    // The hooks run the `hocus` beside this program, else the one in PATH.
    let hocus = std::env::current_exe()
        .ok()
        .and_then(|exe| Some(exe.parent()?.join("hocus")))
        .filter(|path| path.exists())
        .unwrap_or_else(|| PathBuf::from("hocus"));
    config.agent_places = hocus_agents::tools::Places::from_env(hocus, config.state_dir.clone());
    config.applications = hocus_compositor::application_dirs();
    config.data_control = vec![hocus_compositor::DataControlAllowed::kde_connect()];
    config.pictures = hocus_compositor::pictures_dir();
    config.home = std::env::var_os("HOME").map(std::path::PathBuf::from);
    config.videos = hocus_compositor::record::save::videos_dir();
    config.meeting_places = hocus_meetings::Places::from_env();
    config.documents = hocus_meetings::documents_dir();
    // The session's programs write into the journal, a stream each (#965);
    // nested or headless, where the compositor writes.
    if matches!(backend, BackendArg::Tty) {
        config.program_output =
            hocus_compositor::ProgramOutput::Journal(hocus_compositor::JOURNAL_STREAMS.into());
    }
    // The shutter is heard in a session, not from a headless compositor
    // next to one (6.17).
    if !matches!(backend, BackendArg::Headless) {
        config.sound_programs = hocus_compositor::SoundPrograms::Path;
    }
    config.lang = hocus_words::Lang::of_messages();
    let beside = |name: &str| {
        std::env::current_exe()
            .ok()
            .and_then(|exe| Some(exe.parent()?.join(name)))
            .filter(|path| path.exists())
            .unwrap_or_else(|| PathBuf::from(name))
    };
    let shell = (!args.no_shell).then(|| args.shell.unwrap_or_else(|| beside(SHELL)));
    // A meeting's text is made by the program beside this one.
    config.transcriber = beside("hocus-transcribe");
    // The Hocuspanda camera (#619): the session's; nested, only when asked,
    // as its source would appear on the PipeWire of the session around.
    if args.camera || matches!(backend, BackendArg::Tty) {
        config.camera_program = Some(beside("hocus-camera"));
    }
    // The battery's charge limit (#896): the session's battery is the
    // machine's, through pkexec and the package's helper; a helper given
    // runs as itself, from any backend (a test's fake sysfs).
    let supplies = std::env::var_os("HOCUS_POWER_SUPPLY_DIR")
        .map_or_else(|| PathBuf::from(hocus_charge::SUPPLIES), PathBuf::from);
    config.charge = match std::env::var_os("HOCUS_CHARGE_HELPER").filter(|p| !p.is_empty()) {
        Some(program) => Some(hocus_compositor::away::charge::Helper {
            program: program.into(),
            pkexec: false,
            supplies,
        }),
        None if matches!(backend, BackendArg::Tty) => std::env::current_exe()
            .ok()
            .and_then(|exe| hocus_compositor::away::charge::Helper::packaged(&exe, supplies)),
        None => None,
    };
    // GTK applications' text size (#942): GNOME's setting, in the
    // session's own dconf, only when this is the session.
    if matches!(backend, BackendArg::Tty) {
        config.gnome_settings = Some(PathBuf::from("gsettings"));
    }
    // The Hocuspanda microphone (#619, lot 5): the same.
    if args.voice || matches!(backend, BackendArg::Tty) {
        config.voice_program = Some(beside("hocus-voice"));
    }
    let renderer = match args.renderer {
        RendererArg::Auto => RendererChoice::Auto,
        RendererArg::Gles => RendererChoice::Gles,
        RendererArg::Pixman => RendererChoice::Pixman,
        RendererArg::GlesSoftware => RendererChoice::GlesSoftware,
    };
    let options = Options {
        backend: match backend {
            BackendArg::Tty => BackendKind::Tty(renderer),
            BackendArg::Winit => BackendKind::Winit,
            BackendArg::Headless => BackendKind::Headless(HeadlessConfig {
                outputs: args.outputs,
                renderer,
                render_node: args.render_node,
            }),
        },
        runtime_dir: args.runtime_dir,
        spawn: args.spawn,
        xwayland: !args.no_xwayland,
        session: args.session,
        config,
        shell,
        session_bus: args.session_bus,
        system_bus: args.system_bus,
        date: None,
    };
    match hocus_compositor::run(options) {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            tracing::error!("{err:#}");
            ExitCode::FAILURE
        }
    }
}
