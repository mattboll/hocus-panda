//! The session's `xdg-open` relay (docs/design/windows.md §4, #966):
//! `hocus` run as `xdg-open` runs the real one further on `PATH`, never
//! itself, with the same arguments and its exit status; with no desktop
//! to answer, at once and with no token; a token already given is left.

use std::{
    os::unix::fs::{PermissionsExt, symlink},
    path::Path,
    process::Command,
    time::{Duration, Instant},
};

/// The stand-in for the real `xdg-open`: writes its token and arguments
/// to `said`, and ends with status 3.
fn stand_in(dir: &Path, said: &Path) -> anyhow::Result<()> {
    std::fs::create_dir_all(dir)?;
    let script = format!(
        "#!/bin/sh\n{{ printf 'token=%s\\n' \"${{XDG_ACTIVATION_TOKEN:-}}\"; \
         for a in \"$@\"; do printf 'arg=%s\\n' \"$a\"; done; }} > '{}'\nexit 3\n",
        said.display()
    );
    let path = dir.join("xdg-open");
    std::fs::write(&path, script)?;
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755))?;
    Ok(())
}

/// Two links to `hocus` named `xdg-open` (its relay twice on `PATH`, one
/// through a link to a link), then the real one.
#[test]
fn the_relay_runs_the_real_one_never_itself() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let (first, second, real) = (
        dir.path().join("first"),
        dir.path().join("second"),
        dir.path().join("real"),
    );
    std::fs::create_dir_all(&first)?;
    std::fs::create_dir_all(&second)?;
    symlink(env!("CARGO_BIN_EXE_hocus"), first.join("xdg-open"))?;
    symlink(first.join("xdg-open"), second.join("xdg-open"))?;
    let said = dir.path().join("said");
    stand_in(&real, &said)?;
    let path = std::env::join_paths([
        &first,
        &second,
        &real,
        Path::new("/usr/bin"),
        Path::new("/bin"),
    ])?;
    let args = ["https://example.org/a page?q=1&r=2", "--two words", ""];
    let run = |token: Option<&str>| -> anyhow::Result<(String, Duration)> {
        let mut command = Command::new(first.join("xdg-open"));
        command
            .args(args)
            .env("PATH", &path)
            .env("HOCUS_SOCKET", dir.path().join("no-desktop"))
            .env_remove("XDG_ACTIVATION_TOKEN");
        if let Some(token) = token {
            command.env("XDG_ACTIVATION_TOKEN", token);
        }
        let started = Instant::now();
        let status = command.status()?;
        let took = started.elapsed();
        assert_eq!(status.code(), Some(3), "not the real one's status");
        Ok((std::fs::read_to_string(&said)?, took))
    };
    let (said_now, took) = run(None)?;
    let expected: String = std::iter::once("token=".to_owned())
        .chain(args.iter().map(|a| format!("arg={a}")))
        .map(|l| l + "\n")
        .collect();
    assert_eq!(said_now, expected);
    assert!(took < Duration::from_secs(1), "the relay took {took:?}");
    // A token given (kitty's own) is handed on as it came.
    let (said_now, _) = run(Some("kittys-own"))?;
    assert!(said_now.starts_with("token=kittys-own\n"), "{said_now}");
    Ok(())
}

/// With no other `xdg-open` on `PATH`, the relay says so and fails as a
/// shell does for a program not found.
#[test]
fn the_relay_alone_on_path_fails() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    symlink(env!("CARGO_BIN_EXE_hocus"), dir.path().join("xdg-open"))?;
    let out = Command::new(dir.path().join("xdg-open"))
        .arg("https://example.org")
        .env("PATH", dir.path())
        .env("HOCUS_SOCKET", dir.path().join("no-desktop"))
        .output()?;
    assert_eq!(out.status.code(), Some(127));
    assert!(String::from_utf8_lossy(&out.stderr).contains("no xdg-open"));
    Ok(())
}
