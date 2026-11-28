//! The session's `xdg-open` relay (docs/design/windows.md §4, #966):
//! `hocus` run as `xdg-open`, through a link of that name the session puts
//! first on `PATH`. A program that opens a link with no activation token
//! to give (a terminal multiplexer that takes the mouse starts `xdg-open`
//! itself) would leave the browser to pulse; started within 2 s of the
//! user's last click or key, the relay asks the desktop for a token and
//! hands it on, as `XDG_ACTIVATION_TOKEN`, to the real `xdg-open`, found
//! further on `PATH`, never itself. Without a recent input, with a token
//! already given, or with no desktop to answer, the real one runs as it
//! would have, at once, with the same arguments: the relay never stands
//! in the way of a link.

use std::{
    ffi::{OsStr, OsString},
    io::{Read, Write},
    os::unix::{fs::PermissionsExt, net::UnixStream, process::CommandExt},
    path::{Path, PathBuf},
    process::ExitCode,
    time::Duration,
};

/// The name it answers to.
pub const NAME: &str = "xdg-open";

/// The token's variable, as Wayland applications read it.
const TOKEN_ENV: &str = "XDG_ACTIVATION_TOKEN";

/// How long the desktop has to answer: it answers on its next turn, and a
/// desktop that does not is not waited for.
const WAIT: Duration = Duration::from_millis(500);

/// Whether this program was started as `xdg-open`.
pub fn called_as(arg0: Option<&OsStr>) -> bool {
    arg0.map(Path::new).and_then(Path::file_name) == Some(OsStr::new(NAME))
}

/// Runs the real `xdg-open` with `args`, a token in its environment when
/// the desktop gives one. Returns only when it cannot be run.
pub fn relay(args: Vec<OsString>) -> ExitCode {
    let Some(real) = real_xdg_open(std::env::var_os("PATH").as_deref()) else {
        eprintln!("xdg-open: no xdg-open on PATH besides Hocuspanda's relay");
        return ExitCode::from(127);
    };
    let mut command = std::process::Command::new(&real);
    command.args(args);
    let given = std::env::var_os(TOKEN_ENV).is_some_and(|t| !t.is_empty());
    if !given && let Some(token) = ask_token() {
        command.env(TOKEN_ENV, token);
    }
    let err = command.exec();
    eprintln!("xdg-open: could not run {}: {err}", real.display());
    ExitCode::from(126)
}

/// The first `xdg-open` on `path` that is not this program, whatever
/// links lead to it.
fn real_xdg_open(path: Option<&OsStr>) -> Option<PathBuf> {
    let me = std::env::current_exe().and_then(std::fs::canonicalize).ok();
    std::env::split_paths(path?)
        // An empty entry is the working directory: never a place to take
        // a program from on someone's behalf.
        .filter(|dir| dir.is_absolute())
        .map(|dir| dir.join(NAME))
        .find(|candidate| {
            let Ok(found) = std::fs::canonicalize(candidate) else {
                return false;
            };
            let runs = std::fs::metadata(&found)
                .is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0);
            let itself = match &me {
                Some(me) => &found == me,
                // Not knowing itself, it knows its name.
                None => found.file_name() == Some(OsStr::new("hocus")),
            };
            runs && !itself
        })
}

/// The desktop's token for what is opened now, if it gives one.
fn ask_token() -> Option<String> {
    let path = crate::socket_path(None)?;
    let mut stream = UnixStream::connect(path).ok()?;
    stream.set_write_timeout(Some(WAIT)).ok()?;
    stream.set_read_timeout(Some(WAIT)).ok()?;
    stream
        .write_all(format!("{}\n", hocus_agents::ACTIVATION_TOKEN).as_bytes())
        .ok()?;
    let mut answer = String::new();
    stream.read_to_string(&mut answer).ok()?;
    let token = answer.trim_end();
    let one = !token.is_empty()
        && !token.starts_with(hocus_agents::REFUSED.trim_end())
        && !token.contains(char::is_whitespace);
    one.then(|| token.to_owned())
}
