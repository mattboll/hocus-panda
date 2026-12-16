//! The shell ends with the compositor that started it, however that one
//! ends (#1033): `hocuspanda` runs headless as a program of its own, is
//! killed (SIGKILL, by its PID), and its shell is gone a moment later,
//! never left running, orphaned. The real shell, and a stand-in that
//! never reads its connections, as a shell whose end hung: only the
//! signal the compositor's end sends it ends that one.

use std::{
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    time::{Duration, Instant},
};

use crate::common;

use common::WAIT;

/// How long the shell may take to end once its compositor is gone: what
/// it keeps is written first, 5 s at most (hocus-shell's `ending`).
const ENDS_WITHIN: Duration = Duration::from_secs(10);

/// `pid`'s line `name:` in `/proc/PID/status`.
fn status_line(pid: i32, name: &str) -> Option<String> {
    let status = std::fs::read_to_string(format!("/proc/{pid}/status")).ok()?;
    status
        .lines()
        .find_map(|l| l.strip_prefix(name)?.strip_prefix(':'))
        .map(|v| v.trim().to_owned())
}

/// Whether `pid` is this test's shell: its program `comm`, with this
/// test's home.
fn is_ours(pid: i32, home: &Path, comm: &str) -> bool {
    let named = std::fs::read_to_string(format!("/proc/{pid}/comm")).unwrap_or_default();
    let environ = std::fs::read(format!("/proc/{pid}/environ")).unwrap_or_default();
    let home = format!("HOME={}", home.display());
    named.trim() == comm && environ.split(|b| *b == 0).any(|var| var == home.as_bytes())
}

/// Whether `pid` still runs (a zombie has ended).
fn runs(pid: i32) -> bool {
    status_line(pid, "State").is_some_and(|state| !state.starts_with('Z'))
}

/// Whether one of `pid`'s threads is named `name`.
fn has_thread(pid: i32, name: &str) -> bool {
    std::fs::read_dir(format!("/proc/{pid}/task"))
        .into_iter()
        .flatten()
        .flatten()
        .any(|task| {
            std::fs::read_to_string(task.path().join("comm")).is_ok_and(|c| c.trim() == name)
        })
}

/// The shell `compositor` started, its program `comm` (once its thread
/// `thread` runs, when one is named).
fn the_shell(compositor: u32, home: &Path, comm: &str, thread: Option<&str>) -> Option<i32> {
    let parent = compositor.to_string();
    std::fs::read_dir("/proc")
        .ok()?
        .flatten()
        .filter_map(|entry| entry.file_name().to_str()?.parse::<i32>().ok())
        .find(|&pid| {
            status_line(pid, "PPid").as_deref() == Some(parent.as_str())
                && is_ours(pid, home, comm)
                && thread.is_none_or(|thread| has_thread(pid, thread))
        })
}

/// The compositor, and its shell once found: both stopped by their exact
/// PIDs if the test ends before they did, never left behind.
struct Started {
    compositor: Child,
    shell: Option<i32>,
    home: PathBuf,
    comm: &'static str,
}

impl Drop for Started {
    #[allow(unsafe_code)]
    fn drop(&mut self) {
        let _ = self.compositor.kill();
        let _ = self.compositor.wait();
        if let Some(pid) = self.shell
            && runs(pid)
            && is_ours(pid, &self.home, self.comm)
        {
            // SAFETY: kill on the exact pid of the shell this test's
            // compositor started, checked to be it.
            unsafe {
                libc::kill(pid, libc::SIGKILL);
            }
        }
    }
}

/// Starts `hocuspanda` with the shell `shell` (whose program, as it runs,
/// is `comm`, its thread `thread` up once it started), kills it, and
/// checks its shell is gone shortly after.
fn killed_takes_along(
    shell: impl FnOnce(&Path) -> anyhow::Result<PathBuf>,
    comm: &'static str,
    thread: Option<&str>,
) -> anyhow::Result<()> {
    let root = tempfile::tempdir()?;
    let dir = |name: &str| -> anyhow::Result<PathBuf> {
        let path = root.path().join(name);
        std::fs::create_dir_all(&path)?;
        Ok(path)
    };
    let home = dir("home")?;
    let runtime = dir("run")?;
    std::fs::set_permissions(
        &runtime,
        std::os::unix::fs::PermissionsExt::from_mode(0o700),
    )?;
    let shell = shell(root.path())?;
    let log_path = root.path().join("compositor.log");
    let log = std::fs::File::create(&log_path)?;
    let compositor = Command::new(env!("CARGO_BIN_EXE_hocuspanda"))
        .args([
            "--backend",
            "headless",
            "--renderer",
            "pixman",
            "--no-xwayland",
        ])
        .arg("--shell")
        .arg(shell)
        .env("HOME", &home)
        .env("XDG_RUNTIME_DIR", &runtime)
        .env("XDG_CONFIG_HOME", dir("config")?)
        .env("XDG_CACHE_HOME", dir("cache")?)
        .env("XDG_STATE_HOME", dir("state")?)
        .env("XDG_DATA_HOME", dir("data")?)
        .env_remove("WAYLAND_DISPLAY")
        .env_remove("WAYLAND_SOCKET")
        .env_remove("DISPLAY")
        .env_remove("DBUS_SESSION_BUS_ADDRESS")
        .env_remove(hocus_compositor::test_gpu::ENV)
        .stdin(Stdio::null())
        .stdout(log.try_clone()?)
        .stderr(log)
        .spawn()?;
    let mut started = Started {
        compositor,
        shell: None,
        home: home.clone(),
        comm,
    };
    let since = Instant::now();
    let shell = loop {
        if let Some(pid) = the_shell(started.compositor.id(), &home, comm, thread) {
            break pid;
        }
        let log = std::fs::read_to_string(&log_path)?;
        anyhow::ensure!(
            since.elapsed() < WAIT,
            "the compositor started no shell:\n{log}"
        );
        anyhow::ensure!(
            started.compositor.try_wait()?.is_none(),
            "the compositor ended:\n{log}"
        );
        std::thread::sleep(Duration::from_millis(50));
    };
    started.shell = Some(shell);

    // As a crash would: nothing of the compositor's runs after.
    started.compositor.kill()?;
    started.compositor.wait()?;
    let since = Instant::now();
    while runs(shell) && is_ours(shell, &home, comm) {
        anyhow::ensure!(
            since.elapsed() < ENDS_WITHIN,
            "the shell ({shell}) still runs {ENDS_WITHIN:?} after its compositor was killed"
        );
        std::thread::sleep(Duration::from_millis(50));
    }
    Ok(())
}

#[test]
fn a_killed_compositor_takes_its_shell_along() -> anyhow::Result<()> {
    killed_takes_along(
        |dir| common::shell_script(dir, &common::shell_program(), &[]),
        "hocuspanda-shel",
        Some("SIGTERM"),
    )
}

/// A shell that never reads its connections (`sleep`), as one whose end
/// hung: their closing does not end it.
#[test]
fn a_killed_compositor_takes_a_hung_shell_along() -> anyhow::Result<()> {
    killed_takes_along(
        |dir| {
            use std::os::unix::fs::PermissionsExt;
            let script = dir.join("hung");
            std::fs::write(&script, "#!/bin/sh\nexec sleep 600\n")?;
            std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755))?;
            Ok(script)
        },
        "sleep",
        None,
    )
}
