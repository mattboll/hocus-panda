//! Which agent works on which task (#1016, spec #1003 §4.1 and §11 T3),
//! on the compositor, headless, without a shell: "Donner à ▸" types the
//! task's prompt into the agent's window without `Enter` and links the
//! task to its session; the link is read back after a restart.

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
fn hocus(hp: &Headless, args: &[&str], input: &str) -> anyhow::Result<()> {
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
fn working(hp: &Headless) -> anyhow::Result<()> {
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
fn agent_with_window(hp: &mut Headless) -> anyhow::Result<u64> {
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
