//! gamescope sees the user's seat alone (#1053): it handles one seat, the
//! last shown, and an agent's seat took the user's place. Any other client
//! still sees every seat (GTK takes an agent's seat as it starts, #1047).
//!
//! gamescope is stood in for by this test program, run again as a process
//! of its own ([`stand_in`]) through a hard link named `gamescope` in a
//! folder of the test's: the compositor knows a client by its executable
//! (`/proc/PID/exe`). Run as itself, the same program is any other client.

use std::{
    io::BufRead,
    os::unix::net::UnixStream,
    path::{Path, PathBuf},
    sync::mpsc,
};

use anyhow::Context;
use hocus_compositor::{Config, Headless, HeadlessConfig, RendererChoice};
use wayland_client::{
    Connection, Dispatch, QueueHandle,
    globals::{GlobalListContents, registry_queue_init},
    protocol::{wl_registry, wl_seat},
};

use crate::common::WAIT;

/// Claude may act, so its seat is there from the start (#1047).
const CONFIG: &str = "[keyboard]\nlayouts = [\"us\"]\n\n\
                      [[agents.mcp]]\nname = \"Claude\"\naccess = \"act\"\n";

/// What the stand-in is told, in its environment: the socket.
const SOCKET: &str = "HOCUS_TEST_GAMESCOPE_SOCKET";
/// Its line, on its standard output: the seats' names it was shown.
const SAYS: &str = "stand-in seats:";

/// A client listing its seats, run by [`seats_of`] as a process of its
/// own; nothing without its socket.
#[test]
fn stand_in() -> anyhow::Result<()> {
    let Some(socket) = std::env::var_os(SOCKET) else {
        return Ok(());
    };
    let conn = Connection::from_socket(UnixStream::connect(Path::new(&socket))?)?;
    let (globals, mut queue) = registry_queue_init::<Names>(&conn)?;
    let qh = queue.handle();
    let seats: Vec<wl_seat::WlSeat> = globals.contents().with_list(|list| {
        list.iter()
            .filter(|g| g.interface == "wl_seat")
            .map(|g| globals.registry().bind(g.name, g.version.min(2), &qh, ()))
            .collect()
    });
    let mut names = Names(Vec::new());
    while names.0.len() < seats.len() {
        queue.blocking_dispatch(&mut names)?;
    }
    names.0.sort();
    println!("{SAYS} {}", names.0.join(" "));
    Ok(())
}

struct Names(Vec<String>);

impl Dispatch<wl_registry::WlRegistry, GlobalListContents> for Names {
    fn event(
        _: &mut Self,
        _: &wl_registry::WlRegistry,
        _: wl_registry::Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<wl_seat::WlSeat, ()> for Names {
    fn event(
        names: &mut Self,
        _: &wl_seat::WlSeat,
        event: wl_seat::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let wl_seat::Event::Name { name } = event {
            names.0.push(name);
        }
    }
}

/// The test program, hard linked as `gamescope` in a folder of its own
/// beside it (the same file system).
struct Linked {
    _dir: tempfile::TempDir,
    program: PathBuf,
}

impl Linked {
    fn new() -> anyhow::Result<Self> {
        let exe = std::env::current_exe()?;
        let beside = exe.parent().context("the test's program has no folder")?;
        let dir = tempfile::Builder::new()
            .prefix("gamescope-")
            .tempdir_in(beside)?;
        let program = dir.path().join("gamescope");
        std::fs::hard_link(&exe, &program)
            .with_context(|| format!("could not link {} as gamescope", exe.display()))?;
        Ok(Self { _dir: dir, program })
    }
}

/// The child, stopped as the test ends however it ends.
struct Child(std::process::Child);

impl Drop for Child {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// The seats `program`, run as the stand-in on `hp`'s socket, is shown.
fn seats_of(hp: &mut Headless, program: &Path) -> anyhow::Result<Vec<String>> {
    let mut child = Child(
        std::process::Command::new(program)
            .args(["--exact", "gamescope::stand_in", "--nocapture"])
            .env(SOCKET, hp.socket())
            .stdout(std::process::Stdio::piped())
            .spawn()?,
    );
    let stdout = child.0.stdout.take().context("no output")?;
    let (sender, lines) = mpsc::channel();
    std::thread::spawn(move || {
        for line in std::io::BufReader::new(stdout)
            .lines()
            .map_while(Result::ok)
        {
            if let Some(said) = line.strip_prefix(SAYS)
                && sender.send(said.trim().to_owned()).is_err()
            {
                break;
            }
        }
    });
    let mut said = None;
    hp.dispatch_until(WAIT, |_| {
        said = said.take().or_else(|| lines.try_recv().ok());
        said.is_some()
    })?;
    let said = said.context("the stand-in never listed its seats")?;
    Ok(said.split(' ').map(str::to_owned).collect())
}

/// The compositor alone, Claude's seat made as it starts.
fn compositor() -> anyhow::Result<Headless> {
    let read = toml::from_str::<Config>(CONFIG)?;
    let config = Config {
        agents: read.agents,
        keyboard: read.keyboard,
        ..Config::default()
    };
    Headless::start_with(
        HeadlessConfig {
            outputs: vec!["1920x1080".parse()?],
            renderer: RendererChoice::Pixman,
            ..HeadlessConfig::default()
        },
        config,
    )
}

/// Given Claude's seat beside the user's, gamescope is shown `seat0`
/// alone, and another program both.
#[test]
fn gamescope_sees_the_users_seat_alone() -> anyhow::Result<()> {
    let linked = Linked::new()?;
    let mut hp = compositor()?;
    assert_eq!(hp.agent_seats(), vec!["agent-Claude".to_owned()]);
    let other = seats_of(&mut hp, &std::env::current_exe()?)?;
    assert_eq!(other, vec!["agent-Claude", "seat0"], "another client");
    let gamescope = seats_of(&mut hp, &linked.program)?;
    assert_eq!(gamescope, vec!["seat0"], "gamescope");
    Ok(())
}
