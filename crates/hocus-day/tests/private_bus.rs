//! A test's private `dbus-daemon` ends with the test's process, however
//! that ends (#1039): this test runs itself again as a program of its own,
//! which starts a bus with a descriptor left open on exec (as a runner's
//! lock is), and is killed (SIGKILL, by its PID). The daemon never had
//! that descriptor, and is gone a moment later, never left running,
//! orphaned.

use std::{
    io::{BufRead, BufReader, Read},
    path::Path,
    process::{Child, Command, Stdio},
    sync::mpsc,
    time::{Duration, Instant},
};

use crate::fakes::bus;

/// Set in the test run again: the folder it starts its bus in.
const AGAIN: &str = "HOCUS_TEST_BUS_DIR";

/// How long the test run again has to say its daemon, and the daemon to
/// end once that test is killed.
const WAIT: Duration = Duration::from_secs(30);

/// The test run again, stopped by its exact PID if this test ends first.
struct Again(Child);

impl Drop for Again {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// Whether `pid` still runs (a zombie has ended) as the daemon of the
/// configuration `config`.
fn runs_as(pid: u32, config: &Path) -> bool {
    let status = std::fs::read_to_string(format!("/proc/{pid}/status")).unwrap_or_default();
    let zombie = status
        .lines()
        .find_map(|l| l.strip_prefix("State:"))
        .is_none_or(|state| state.trim_start().starts_with('Z'));
    let cmdline = std::fs::read(format!("/proc/{pid}/cmdline")).unwrap_or_default();
    let ours = format!("--config-file={}", config.display());
    !zombie && cmdline.split(|b| *b == 0).any(|arg| arg == ours.as_bytes())
}

#[test]
fn a_killed_test_takes_its_bus_along() -> anyhow::Result<()> {
    if let Some(dir) = std::env::var_os(AGAIN) {
        return again(Path::new(&dir));
    }
    let dir = tempfile::tempdir()?;
    let mut test = Again(
        Command::new(std::env::current_exe()?)
            .args([
                "--exact",
                "private_bus::a_killed_test_takes_its_bus_along",
                "--nocapture",
            ])
            .env(AGAIN, dir.path())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()?,
    );
    let out = test.0.stdout.take().expect("its output");
    let (said, heard) = mpsc::channel();
    std::thread::spawn(move || {
        for line in BufReader::new(out).lines().map_while(Result::ok) {
            if let Some(pid) = line.strip_prefix("bus-daemon ") {
                let _ = said.send(pid.trim().parse::<u32>());
                return;
            }
        }
    });
    let daemon = heard.recv_timeout(WAIT)??;
    let config = dir.path().join("bus.conf");
    anyhow::ensure!(runs_as(daemon, &config), "no daemon {daemon} of this test");

    let lock = dir.path().join("lock");
    for fd in std::fs::read_dir(format!("/proc/{daemon}/fd"))? {
        let target = std::fs::read_link(fd?.path()).unwrap_or_default();
        anyhow::ensure!(
            target != lock,
            "the daemon kept the test's descriptor on {}",
            lock.display()
        );
    }

    // As nextest's timeout would: nothing of the test's runs after.
    test.0.kill()?;
    test.0.wait()?;
    let since = Instant::now();
    while runs_as(daemon, &config) {
        anyhow::ensure!(
            since.elapsed() < WAIT,
            "the daemon ({daemon}) still runs {WAIT:?} after its test was killed"
        );
        std::thread::sleep(Duration::from_millis(50));
    }
    Ok(())
}

/// The test run again: a descriptor left open on exec, a bus, its
/// daemon's PID said, then a wait for the end of its standard input,
/// which closes with the test that started it, if that one is not
/// quicker to kill it.
fn again(dir: &Path) -> anyhow::Result<()> {
    let lock = std::fs::File::create(dir.join("lock"))?;
    rustix::io::fcntl_setfd(&lock, rustix::io::FdFlags::empty())?;
    let (daemon, _address) = bus::start(dir)?;
    println!("bus-daemon {}", daemon.id());
    let _ = std::io::stdin().read(&mut [0]);
    Ok(())
}
