//! A private `dbus-daemon` of a test's own, which cannot outlive the
//! test's process: one ran on, orphaned, for ten hours, holding a lock
//! the test's runner had left open to it (#1039).
//!
//! Shared by hocus-day's tests, the compositor's (through the fakes) and
//! hocus-a11y's (`#[path]`): std and libc only.

use std::{
    io::{self, BufRead, BufReader},
    path::Path,
    process::{Child, Command, Stdio},
    sync::{OnceLock, mpsc},
    time::Duration,
};

/// How long the daemon has to listen: generous, as it only fails when
/// the daemon never does.
const LISTEN_WAIT: Duration = Duration::from_secs(30);

/// Starts a `dbus-daemon` on the socket `bus` in `dir`, its configuration
/// beside it, and waits until it listens: the daemon, and its address.
/// Names in the folder `services` of `dir`, when there is one, are
/// activatable there (a name that a call would start: #957's KDE Connect).
///
/// Its socket's file comes as the daemon binds it, a moment before it
/// listens: a connection then is refused. It prints its address
/// (`--print-address`) once it listens, which this waits for.
pub fn start(dir: &Path) -> io::Result<(Child, String)> {
    let socket = dir.join("bus");
    let config = dir.join("bus.conf");
    let services = dir.join("services");
    let services = if services.is_dir() {
        format!("<servicedir>{}</servicedir>", services.display())
    } else {
        String::new()
    };
    std::fs::write(
        &config,
        format!(
            "<!DOCTYPE busconfig PUBLIC \"-//freedesktop//DTD D-Bus Bus Configuration 1.0//EN\" \
             \"http://www.freedesktop.org/standards/dbus/1.0/busconfig.dtd\">\n\
             <busconfig><type>session</type><listen>unix:path={}</listen>\
             <auth>EXTERNAL</auth>{services}\
             <policy context=\"default\"><allow send_destination=\"*\"/>\
             <allow receive_sender=\"*\"/><allow own=\"*\"/></policy></busconfig>\n",
            socket.display()
        ),
    )?;
    let mut command = Command::new("dbus-daemon");
    command
        .arg(format!("--config-file={}", config.display()))
        .args(["--nofork", "--print-address=1"])
        .env_clear()
        .env("PATH", "/usr/bin:/bin")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    end_with_test(&mut command);
    let mut daemon =
        spawn(command).map_err(|err| io::Error::new(err.kind(), format!("dbus-daemon: {err}")))?;
    let out = daemon
        .stdout
        .take()
        .ok_or_else(|| io::Error::other("no output from dbus-daemon"))?;
    // Read off the test's thread: a daemon that hangs fails the test
    // after a while rather than holding it.
    let (said, heard) = mpsc::channel();
    std::thread::spawn(move || {
        let mut line = String::new();
        let read = BufReader::new(out).read_line(&mut line);
        let _ = said.send(read.map(|_| line));
    });
    let failed = match heard.recv_timeout(LISTEN_WAIT) {
        Ok(Ok(line)) if line.contains(&socket.display().to_string()) => {
            return Ok((daemon, format!("unix:path={}", socket.display())));
        }
        Ok(read) => format!(
            "dbus-daemon did not listen at {}: {read:?}",
            socket.display()
        ),
        Err(_) => format!("dbus-daemon did not listen within {LISTEN_WAIT:?}"),
    };
    let _ = daemon.kill();
    let _ = daemon.wait();
    Err(io::Error::other(failed))
}

/// The daemon is killed as the test's process ends, however it ends (a
/// panic, nextest's timeout, SIGKILL), and it keeps none of the test's
/// descriptors but its standard ones: a lock the test inherited and left
/// open on exec stays the test's.
#[allow(unsafe_code)]
fn end_with_test(command: &mut Command) {
    use std::os::unix::process::CommandExt;
    let test = libc::pid_t::try_from(std::process::id()).unwrap_or(0);
    // SAFETY: the closure runs in the child between fork and exec, and
    // only makes system calls (prctl, getppid, close_range), which are
    // async-signal-safe; it allocates nothing, its errors included (an OS
    // error's number). The standard descriptors are in place by then, and
    // close_range only marks the others close-on-exec: std's own pipe,
    // which reports a failed exec, already is.
    unsafe {
        command.pre_exec(move || {
            if libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGKILL, 0, 0, 0) == -1 {
                return Err(io::Error::last_os_error());
            }
            // The test gone between the fork and the prctl: no signal
            // will come.
            if libc::getppid() != test {
                return Err(io::Error::from_raw_os_error(libc::ESRCH));
            }
            if libc::close_range(
                3,
                libc::c_uint::MAX,
                libc::CLOSE_RANGE_CLOEXEC as libc::c_int,
            ) == -1
            {
                return Err(io::Error::last_os_error());
            }
            Ok(())
        });
    }
}

/// A daemon's start, and where its child goes.
type Order = (Command, mpsc::Sender<io::Result<Child>>);

/// Spawns `command` from a thread that lasts as long as the process: the
/// kernel sends the death signal as the thread that forked the child
/// ends, and a test's helper may start a bus from a thread that ends
/// before the test does.
fn spawn(command: Command) -> io::Result<Child> {
    static SPAWNER: OnceLock<io::Result<mpsc::Sender<Order>>> = OnceLock::new();
    let spawner = SPAWNER.get_or_init(|| {
        let (order, orders) = mpsc::channel::<Order>();
        std::thread::Builder::new()
            .name("bus-spawner".into())
            .spawn(move || {
                // Never ends: the sender is kept in a static.
                for (mut command, answer) in orders {
                    let _ = answer.send(command.spawn());
                }
            })?;
        Ok(order)
    });
    let spawner = spawner
        .as_ref()
        .map_err(|err| io::Error::new(err.kind(), format!("the bus's spawner: {err}")))?;
    let (answer, child) = mpsc::channel();
    spawner
        .send((command, answer))
        .map_err(|_| io::Error::other("the bus's spawner is gone"))?;
    child
        .recv()
        .map_err(|_| io::Error::other("the bus's spawner is gone"))?
}
