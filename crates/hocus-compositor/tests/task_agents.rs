//! Which agent works on which task (#1016, spec #1003 §4.1 and §11 T3),
//! on the compositor, headless, without a shell: "Donner à ▸" types the
//! task's prompt into the agent's window without `Enter` and links the
//! task to its session; the link is read back after a restart and holds
//! across its project's close and reopen.

use crate::common;

use std::{
    io::Write,
    path::Path,
    process::{Command, Stdio},
    time::Duration,
};

use common::{Event, WAIT, open_with};
use hocus_compositor::{Config, Headless, HeadlessConfig, OutputSpec};
use serde_json::json;

const KEY_ENTER: u32 = 28;

/// `hocus ARGS` on `hp`'s control socket, `input` on its standard input.
pub(crate) fn hocus(hp: &Headless, args: &[&str], input: &str) -> anyhow::Result<()> {
    let socket = hp
        .control_socket()
        .ok_or_else(|| anyhow::anyhow!("no control socket"))?;
    let mut child = Command::new(common::hocus_program())
        .arg("--socket")
        .arg(socket)
        .args(args)
        .stdin(Stdio::piped())
        .spawn()?;
    if let Some(mut stdin) = child.stdin.take() {
        stdin.write_all(input.as_bytes())?;
    }
    let status = child.wait()?;
    anyhow::ensure!(status.success(), "hocus {args:?}: {status}");
    Ok(())
}

/// Claude Code's session `s1` says the user sent a prompt: it works, in
/// the test's process, whose window is the agent's.
pub(crate) fn working(hp: &Headless) -> anyhow::Result<()> {
    let payload = json!({ "session_id": "s1", "cwd": "/home/alex/site",
        "hook_event_name": "UserPromptSubmit", "prompt": "go" });
    hocus(hp, &["agent-hook", "claude-code"], &payload.to_string())
}

fn start(state: &Path) -> anyhow::Result<Headless> {
    let config = Config {
        state_dir: Some(state.to_owned()),
        ..Config::default()
    };
    let headless = HeadlessConfig {
        outputs: vec![OutputSpec::new(1280, 800)],
        ..HeadlessConfig::default()
    };
    let mut hp = Headless::start_with(headless, config)?;
    common::at_rest(&mut hp)?;
    Ok(hp)
}

/// The agent's id once it is known with a window.
pub(crate) fn agent_with_window(hp: &mut Headless) -> anyhow::Result<u64> {
    let step = Duration::from_millis(20);
    let mut waited = Duration::ZERO;
    while waited < WAIT {
        if let Some(agent) = hp.agents().into_iter().find(|a| a.window != 0) {
            return Ok(agent.id);
        }
        hp.dispatch_until(step, |_| false)?;
        waited += step;
    }
    anyhow::bail!("no agent with a window: {:?}", hp.agents())
}

/// Spec #1003 §11 T3: "Donner à" types the prompt into the chosen agent's
/// terminal, no `Enter`; the link is made, and survives a restart.
#[test]
fn giving_a_task_types_its_prompt_without_enter_and_links_it() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let state = dir.path().join("state");
    std::fs::create_dir_all(&state)?;
    let mut hp = start(&state)?;
    let (_, client) = common::open_showing(
        &mut hp,
        "test.terminal",
        common::Shows::Listening {
            app_id: "test.terminal",
            size: (640, 320),
        },
    )?;
    working(&hp)?;
    let agent = agent_with_window(&mut hp)?;
    while client.events.try_recv().is_ok() {}

    // A line break in the prompt is a space: never `Enter`.
    hp.give_task(agent, "a", "Relire la spec\ntask id: a");
    let mut pressed = Vec::new();
    hp.dispatch_until(WAIT, |_| {
        while let Ok(event) = client.events.try_recv() {
            if let Event::Key(key, true) = event {
                pressed.push(key);
            }
        }
        pressed.len() >= "Relire la spec task id: a".len()
    })?;
    // Its last keys may still come: they would be `Enter`.
    hp.dispatch_until(Duration::from_millis(200), |_| false)?;
    while let Ok(event) = client.events.try_recv() {
        if let Event::Key(key, true) = event {
            pressed.push(key);
        }
    }
    assert!(
        pressed.len() >= "Relire la spec task id: a".len(),
        "typed {pressed:?}, links {:?}, agents {:?}",
        hp.task_agents(),
        hp.agents()
    );
    assert!(!pressed.contains(&KEY_ENTER), "Enter typed: {pressed:?}");
    let links = hp.task_agents();
    assert_eq!(links.len(), 1, "{links:?}");
    assert_eq!(links[0].0, "a");
    assert!(links[0].1.starts_with("Claude Code"), "{links:?}");

    // Written, then read back by the next compositor: the same session
    // holds it.
    let file = state.join("task-agents.json");
    let kept = hp.dispatch_until(WAIT, |_| {
        std::fs::read_to_string(&file).is_ok_and(|t| t.contains("\"s1\""))
    })?;
    anyhow::ensure!(kept, "the link is not kept");
    drop(client);
    drop(hp);
    let mut hp = start(&state)?;
    assert_eq!(hp.task_agents().len(), 1, "not read back");
    let (_, _client) = open_with(&mut hp, "test.terminal", (640, 320), false)?;
    working(&hp)?;
    let again = agent_with_window(&mut hp)?;
    let on = hp.dispatch_until(WAIT, |hp| hp.agents_on_tasks() == [(again, "a".to_owned())])?;
    anyhow::ensure!(on, "the agent's task: {:?}", hp.agents_on_tasks());
    Ok(())
}

/// Project `name` made on desktop 1 of `hp`'s screen, in `folder`, over
/// the control socket, as the Settings' and the launcher's line make it.
fn make_project(hp: &mut Headless, name: &str, folder: &Path) -> anyhow::Result<()> {
    use std::io::{BufRead, BufReader};
    let path = hp
        .control_socket()
        .ok_or_else(|| anyhow::anyhow!("no control socket"))?;
    let mut stream = std::os::unix::net::UnixStream::connect(path)?;
    let reader = stream.try_clone()?;
    let (said, heard) = std::sync::mpsc::channel::<String>();
    std::thread::spawn(move || {
        for line in BufReader::new(reader).lines().map_while(Result::ok) {
            if said.send(line).is_err() {
                return;
            }
        }
    });
    stream.write_all(b"msg screens\n")?;
    let opened = hp.dispatch_until(WAIT, |_| heard.try_recv().is_ok())?;
    anyhow::ensure!(opened, "the line never opened");
    let screen = hp
        .outputs()
        .first()
        .map(|o| o.0.clone())
        .unwrap_or_default();
    let line = format!("project-make\t{screen}\t1\t{name}\t{}\n", folder.display());
    stream.write_all(line.as_bytes())?;
    let mut answer = String::new();
    hp.dispatch_until(WAIT, |_| {
        while let Ok(line) = heard.try_recv() {
            if line.contains("project-made") || line.contains("refused") {
                answer = line;
            }
        }
        !answer.is_empty()
    })?;
    anyhow::ensure!(answer.contains("project-made"), "not made: {answer:?}");
    Ok(())
}

/// A compositor whose terminal is a stand-in, with project "hocus-site"
/// made in `dir`'s `home/github/hocus-site`, then closed. The stand-in
/// writes down where and what it runs in `terminal.log`, then says an
/// agent (Claude Code's session `s9`) works from under it, and lives until
/// `stop` is there: an agent whose process ended is gone before it could
/// take its task. It writes `ended` as it ends.
struct Launching {
    hp: Headless,
    folder: std::path::PathBuf,
    log: std::path::PathBuf,
    stop: std::path::PathBuf,
    ended: std::path::PathBuf,
}

fn launching(dir: &Path) -> anyhow::Result<Launching> {
    let state = dir.join("state");
    let folder = dir.join("home/github/hocus-site");
    std::fs::create_dir_all(&state)?;
    std::fs::create_dir_all(&folder)?;
    let script = dir.join("terminal");
    let log = dir.join("terminal.log");
    let stop = dir.join("stop");
    let ended = dir.join("ended");
    let mut config = Config {
        state_dir: Some(state.clone()),
        ..Config::default()
    };
    config.programs.terminal = script.display().to_string();
    let headless = HeadlessConfig {
        outputs: vec![OutputSpec::new(1280, 800)],
        ..HeadlessConfig::default()
    };
    let mut hp = Headless::start_with(headless, config)?;
    common::at_rest(&mut hp)?;
    let socket = hp
        .control_socket()
        .ok_or_else(|| anyhow::anyhow!("no control socket"))?;
    let payload = json!({ "session_id": "s9", "cwd": folder,
        "hook_event_name": "UserPromptSubmit", "prompt": "go" });
    let text = format!(
        "#!/bin/sh\n{{ pwd; for a in \"$@\"; do printf '%s\\n' \"$a\"; done; }} > '{}'\n\
         printf '%s' '{}' | '{}' --socket '{}' agent-hook claude-code\n\
         n=0; while [ ! -e '{}' ] && [ $n -lt 300 ]; do sleep 0.1; n=$((n+1)); done\n: > '{}'\n",
        log.display(),
        payload,
        common::hocus_program().display(),
        socket.display(),
        stop.display(),
        ended.display(),
    );
    std::fs::write(&script, text)?;
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755))?;
    }
    make_project(&mut hp, "hocus-site", &folder)?;
    close(&mut hp)?;
    Ok(Launching {
        hp,
        folder,
        log,
        stop,
        ended,
    })
}

/// "hocus-site" closed, once it is.
fn close(hp: &mut Headless) -> anyhow::Result<()> {
    hp.project_close("hocus-site")
        .map_err(|why| anyhow::anyhow!("{why}"))?;
    let closed = hp.dispatch_until(WAIT, |hp| {
        !hp.project_closing()
            && hp
                .projects()
                .iter()
                .any(|p| p.0 == "hocus-site" && p.2.is_none())
    })?;
    anyhow::ensure!(closed, "never closed: {:?}", hp.projects());
    Ok(())
}

/// The stand-in terminal ended, as it should before the test does.
fn stopped(bed: &mut Launching) -> anyhow::Result<()> {
    std::fs::write(&bed.stop, "")?;
    let ended = bed.ended.clone();
    let gone = bed.hp.dispatch_until(WAIT, |_| ended.exists())?;
    anyhow::ensure!(gone, "the stand-in terminal never ended");
    bed.hp
        .dispatch_until(Duration::from_millis(100), |_| false)?;
    Ok(())
}

/// Spec #1003 §11 T3: "Lancer un agent" on a task of a closed project
/// opens it and a terminal in its folder whose command holds the task's
/// title and id; the agent it starts, once it shows up, holds the task.
/// The terminal is a stand-in: no real agent starts.
#[test]
fn launching_an_agent_opens_the_project_and_a_terminal_and_links_the_task() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let mut bed = launching(dir.path())?;
    let (hp, folder, log) = (&mut bed.hp, &bed.folder, &bed.log);
    hp.launch_task("t1", "hocus-site", "Relire la spec — task id: t1");
    let open = hp
        .projects()
        .iter()
        .any(|p| p.0 == "hocus-site" && p.2.is_some());
    assert!(open, "the project does not open: {:?}", hp.projects());
    let linked = hp.dispatch_until(WAIT, |hp| !hp.task_agents().is_empty())?;
    let written = std::fs::read_to_string(log).unwrap_or_default();
    anyhow::ensure!(
        linked,
        "no link: {:?}, the terminal ran {written:?}",
        hp.agents()
    );
    let mut lines = written.lines();
    assert_eq!(
        lines.next(),
        Some(folder.to_str().unwrap_or_default()),
        "{written}"
    );
    let command: Vec<&str> = lines.collect();
    assert!(
        command
            .iter()
            .any(|a| a.contains("claude 'Relire la spec — task id: t1'; exec ")),
        "{command:?}"
    );
    let links = hp.task_agents();
    assert_eq!(links[0].0, "t1", "{links:?}");
    assert!(links[0].1.starts_with("Claude Code"), "{links:?}");
    let on = hp.dispatch_until(WAIT, |hp| {
        hp.agents_on_tasks().iter().any(|(_, t)| t == "t1")
    })?;
    anyhow::ensure!(on, "the agent's task: {:?}", hp.agents_on_tasks());
    stopped(&mut bed)
}

/// Spec #1003 §4.1 and §11 T3: the link survives a project's close and
/// reopen. The agent ends with its project; its session, resumed once the
/// project opens again, holds its task still.
#[test]
fn a_link_survives_its_projects_close_and_reopen() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let mut bed = launching(dir.path())?;
    bed.hp
        .launch_task("t1", "hocus-site", "Relire la spec — task id: t1");
    let on = bed.hp.dispatch_until(WAIT, |hp| {
        hp.agents_on_tasks().iter().any(|(_, t)| t == "t1")
    })?;
    anyhow::ensure!(on, "never linked: {:?}", bed.hp.agents_on_tasks());
    stopped(&mut bed)?;
    let hp = &mut bed.hp;
    close(hp)?;
    let links = hp.task_agents();
    assert_eq!(links.len(), 1, "{links:?}");
    assert_eq!(links[0].0, "t1", "{links:?}");
    let file = dir.path().join("state/task-agents.json");
    let kept = std::fs::read_to_string(&file).is_ok_and(|t| t.contains("\"s9\""));
    assert!(kept, "the link is not kept on close");

    let screen = hp
        .outputs()
        .first()
        .map(|o| o.0.clone())
        .unwrap_or_default();
    hp.project_open("hocus-site", &screen)
        .map_err(|why| anyhow::anyhow!("{why}"))?;
    // Its agent resumed: the same session says it works again.
    let payload = json!({ "session_id": "s9", "cwd": bed.folder,
        "hook_event_name": "SessionStart", "source": "resume" });
    hocus(hp, &["agent-hook", "claude-code"], &payload.to_string())?;
    let on = hp.dispatch_until(WAIT, |hp| {
        hp.agents_on_tasks().iter().any(|(_, t)| t == "t1")
    })?;
    anyhow::ensure!(
        on,
        "the resumed agent's task: {:?}, links {:?}",
        hp.agents_on_tasks(),
        hp.task_agents()
    );
    Ok(())
}
