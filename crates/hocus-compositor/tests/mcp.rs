//! Agents on the desktop through `hocus mcp` (docs/design/mcp.md, #440
//! lot A): each test talks MCP to a real `hocus mcp` process on its
//! standard input and output, against a headless compositor whose
//! configuration names two agents: `Claude`, who acts and changes
//! settings, and `Looker`, who only reads. The toast's test runs the real
//! shell on the CPU, in French, in a home of the test's own; the bell's
//! (#923) runs it serving the notifications on a D-Bus daemon of the
//! test's own. Each test waits for what it checks, never for a time.

use crate::common;

use std::{
    io::{BufRead, BufReader, Write},
    path::{Path, PathBuf},
    process::{Child, ChildStdin, Command, Stdio},
    sync::mpsc,
};

use common::{KEY_ESC, KEY_LEFTMETA, KEY_LEFTSHIFT, WAIT};
use hocus_compositor::{Config, Headless, HeadlessConfig, RendererChoice};
use serde_json::{Value, json};

const CONFIG: &str = "[[agents.mcp]]\nname = \"Claude\"\naccess = \"act\"\nsettings = true\n\n\
                      [[agents.mcp]]\nname = \"Looker\"\n";

struct Bed {
    _dir: tempfile::TempDir,
    hp: Headless,
    file: PathBuf,
    log: PathBuf,
    /// The bus the shell serves the notifications on, its daemon stopped
    /// by its own handle (#923).
    bus: Option<(std::process::Child, String)>,
}

impl Drop for Bed {
    fn drop(&mut self) {
        if let Some((daemon, _)) = &mut self.bus {
            let _ = daemon.kill();
            let _ = daemon.wait();
        }
    }
}

/// The compositor on a 1920 × 1080 screen, its configuration [`CONFIG`];
/// with the real shell when `shell`.
fn bed(shell: bool) -> anyhow::Result<Bed> {
    bed_with(shell, CONFIG)
}

/// The same, its configuration `text`.
fn bed_with(shell: bool, text: &str) -> anyhow::Result<Bed> {
    bed_on(shell, text, None)
}

/// The same, applications' trees read on the accessibility bus `a11y`.
fn bed_on(shell: bool, text: &str, a11y: Option<String>) -> anyhow::Result<Bed> {
    bed_of(shell, text, a11y, false)
}

/// The same, the shell serving the notifications on a bus of the test's
/// own when `bell` (#923).
fn bed_of(shell: bool, text: &str, a11y: Option<String>, bell: bool) -> anyhow::Result<Bed> {
    bed_in(shell, text, a11y, bell, &["1920x1080"])
}

/// The same, on these screens.
fn bed_in(
    shell: bool,
    text: &str,
    a11y: Option<String>,
    bell: bool,
    screens: &[&str],
) -> anyhow::Result<Bed> {
    bed_listing(shell, text, a11y, bell, screens, None)
}

/// The same, the local tasks' list holding `local` (#1015).
fn bed_listing(
    shell: bool,
    text: &str,
    a11y: Option<String>,
    bell: bool,
    screens: &[&str],
    local: Option<&str>,
) -> anyhow::Result<Bed> {
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    let bus = if bell {
        Some(common::private_bus(root)?)
    } else {
        None
    };
    for sub in ["home", "config", "state/hocuspanda", "cache"] {
        std::fs::create_dir_all(root.join(sub))?;
    }
    std::fs::write(root.join("state/hocuspanda/day-sources"), "later\n")?;
    if let Some(local) = local {
        std::fs::write(root.join("state/hocuspanda/tasks.json"), local)?;
    }
    let file = root.join("config/config.toml");
    std::fs::write(&file, text)?;
    let log = root.join("shell.log");
    let read = toml::from_str::<Config>(text)?;
    let config = Config {
        file: Some(file.clone()),
        agents: read.agents,
        keyboard: read.keyboard,
        a11y_bus: a11y,
        pictures: Some(root.join("Pictures")),
        // The tasks' agents are kept there (#1016).
        state_dir: Some(root.join("state/hocuspanda")),
        plain_background: true,
        lang: hocus_words::Lang::French,
        ..Config::default()
    };
    let headless = HeadlessConfig {
        outputs: screens
            .iter()
            .map(|s| s.parse())
            .collect::<Result<_, _>>()?,
        renderer: RendererChoice::Pixman,
        render_node: None,
    };
    let hp = if shell {
        let program = common::shell_program();
        let at = |p: &str| root.join(p).display().to_string();
        let script = common::shell_script(
            root,
            &program,
            &[
                ("HOME", at("home")),
                ("XDG_CONFIG_HOME", at("config")),
                ("XDG_STATE_HOME", at("state")),
                ("XDG_CACHE_HOME", at("cache")),
                ("LC_ALL", "fr_FR.UTF-8".to_owned()),
                ("LANG", "fr_FR.UTF-8".to_owned()),
                ("ICED_BACKEND", "tiny-skia".to_owned()),
                (
                    "RUST_LOG",
                    "warn,hocuspanda_shell=debug,hocuspanda_shell::shows=debug".to_owned(),
                ),
            ],
        )?;
        // Its log beside it.
        let wrapped = root.join("shell-logged");
        std::fs::write(
            &wrapped,
            format!(
                "#!/bin/sh\nexec '{}' \"$@\" 2>>'{}'\n",
                script.display(),
                log.display()
            ),
        )?;
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&wrapped, std::fs::Permissions::from_mode(0o755))?;
        }
        let mut hp = match &bus {
            Some((_, address)) => {
                Headless::start_on_bus(headless, config, Some(wrapped), Some(address.clone()))?
            }
            None => Headless::start_with_shell(headless, config, Some(wrapped))?,
        };
        let up = hp.dispatch_until(WAIT, |hp| hp.bar_commits() > 0)?;
        anyhow::ensure!(up, "no bar");
        hp
    } else {
        Headless::start_with(headless, config)?
    };
    Ok(Bed {
        _dir: dir,
        hp,
        file,
        log,
        bus,
    })
}

/// A `hocus mcp --agent NAME` process, and what it says, line by line.
struct Mcp {
    child: Child,
    input: ChildStdin,
    said: mpsc::Receiver<Value>,
    next: u64,
}

impl Drop for Mcp {
    fn drop(&mut self) {
        // Ours, by its own handle.
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn mcp(hp: &Headless, agent: &str) -> anyhow::Result<Mcp> {
    mcp_with(hp, agent, &[])
}

/// The same, with these variables (the desktop entries it finds).
fn mcp_with(hp: &Headless, agent: &str, env: &[(&str, &Path)]) -> anyhow::Result<Mcp> {
    let socket = hp
        .control_socket()
        .ok_or_else(|| anyhow::anyhow!("no control socket"))?;
    let mut child = Command::new(common::hocus_program())
        .envs(env.iter().copied())
        .arg("--socket")
        .arg(socket)
        .args(["mcp", "--agent", agent])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()?;
    let input = child
        .stdin
        .take()
        .ok_or_else(|| anyhow::anyhow!("no stdin"))?;
    let output = child
        .stdout
        .take()
        .ok_or_else(|| anyhow::anyhow!("no stdout"))?;
    let (to, said) = mpsc::channel();
    std::thread::spawn(move || {
        for line in BufReader::new(output).lines() {
            let Ok(line) = line else { return };
            if let Ok(value) = serde_json::from_str::<Value>(&line)
                && to.send(value).is_err()
            {
                return;
            }
        }
    });
    Ok(Mcp {
        child,
        input,
        said,
        next: 0,
    })
}

impl Mcp {
    /// Sends request `method`; its id.
    fn send(&mut self, method: &str, params: Value) -> anyhow::Result<u64> {
        self.next += 1;
        let line = json!({ "jsonrpc": "2.0", "id": self.next, "method": method, "params": params });
        writeln!(self.input, "{line}")?;
        self.input.flush()?;
        Ok(self.next)
    }

    /// The answer to request `id`, the compositor running meanwhile.
    fn answer(&mut self, hp: &mut Headless, id: u64) -> anyhow::Result<Value> {
        let mut found = None;
        let said = &self.said;
        let done = hp.dispatch_until(WAIT, |_| {
            while let Ok(value) = said.try_recv() {
                if value["id"] == id {
                    found = Some(value);
                }
            }
            found.is_some()
        })?;
        anyhow::ensure!(done, "no answer to request {id}");
        found.ok_or_else(|| anyhow::anyhow!("no answer"))
    }

    fn ask(&mut self, hp: &mut Headless, method: &str, params: Value) -> anyhow::Result<Value> {
        let id = self.send(method, params)?;
        self.answer(hp, id)
    }

    /// Tool `name`'s result.
    fn tool(&mut self, hp: &mut Headless, name: &str, args: Value) -> anyhow::Result<Value> {
        let answer = self.ask(hp, "tools/call", json!({ "name": name, "arguments": args }))?;
        Ok(answer["result"].clone())
    }
}

/// A result's text.
fn text(result: &Value) -> String {
    result["content"][0]["text"]
        .as_str()
        .unwrap_or_default()
        .to_owned()
}

#[test]
fn initialize_then_the_tools() -> anyhow::Result<()> {
    let mut bed = bed(false)?;
    let mut agent = mcp(&bed.hp, "Claude")?;
    let init = agent.ask(
        &mut bed.hp,
        "initialize",
        json!({ "protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": { "name": "t", "version": "1" } }),
    )?;
    assert_eq!(init["result"]["protocolVersion"], "2025-06-18", "{init}");
    assert_eq!(init["result"]["serverInfo"]["name"], "hocuspanda");
    let tools = agent.ask(&mut bed.hp, "tools/list", json!({}))?;
    let names: Vec<&str> = tools["result"]["tools"]
        .as_array()
        .map(|t| t.iter().filter_map(|t| t["name"].as_str()).collect())
        .unwrap_or_default();
    for name in [
        "list_windows",
        "list_desktops",
        "list_outputs",
        "get_settings",
        "focus_window",
        "move_window",
        "switch_desktop",
        "launch",
        "set_setting",
        "click",
        "scroll",
        "type",
        "press_keys",
        "close_window",
        "wait_for",
        "capture",
        "accessibility_tree",
        "celebrate",
    ] {
        assert!(names.contains(&name), "{name} not in {names:?}");
    }
    Ok(())
}

#[test]
fn list_windows_says_each_window() -> anyhow::Result<()> {
    let mut bed = bed(false)?;
    let rect = common::open(&mut bed.hp, "foot", (640, 400))?;
    let mut agent = mcp(&bed.hp, "Looker")?;
    let result = agent.tool(&mut bed.hp, "list_windows", json!({}))?;
    assert_eq!(result["isError"], false, "{result}");
    let windows = result["structuredContent"]["windows"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    let foot = windows
        .iter()
        .find(|w| w["app_id"] == "foot")
        .ok_or_else(|| anyhow::anyhow!("no foot in {windows:?}"))?;
    assert_eq!(foot["desktop"], 1);
    assert_eq!(foot["focused"], true);
    assert_eq!(foot["state"], "floating");
    assert_eq!(foot["output"], "HEADLESS-1");
    assert_eq!(
        foot["geometry"],
        json!({ "x": rect.x, "y": rect.y, "width": rect.width, "height": rect.height })
    );
    Ok(())
}

/// `celebrate` (#809): any agent the configuration names, a reading one
/// too, has good news; its row says why. Without a why, or from an
/// agent it does not name, refused.
#[test]
fn an_agent_celebrates_and_its_row_says_why() -> anyhow::Result<()> {
    let mut bed = bed(false)?;
    let mut looker = mcp(&bed.hp, "Looker")?;
    let result = looker.tool(
        &mut bed.hp,
        "celebrate",
        json!({ "why": "#791 merged\non main" }),
    )?;
    assert_eq!(result["isError"], false, "{result}");
    assert_eq!(result["structuredContent"]["celebrated"], true, "{result}");
    // The confetti are off by default: the row says it alone.
    assert_eq!(result["structuredContent"]["confetti"], false, "{result}");
    let rows = bed.hp.mcp_shown().agents;
    assert!(
        rows.iter().any(|r| r.name == "Looker"
            && r.doing
                == hocus_link::McpDoing::Good {
                    why: "#791 merged on main".into()
                }),
        "{rows:?}"
    );
    let result = looker.tool(&mut bed.hp, "celebrate", json!({ "why": "  " }))?;
    assert_eq!(result["isError"], true, "{result}");
    let mut nobody = mcp(&bed.hp, "Nobody")?;
    let result = nobody.tool(&mut bed.hp, "celebrate", json!({ "why": "yes" }))?;
    assert_eq!(result["isError"], true, "{result}");
    Ok(())
}

#[test]
fn a_read_agent_and_an_unknown_one_are_refused() -> anyhow::Result<()> {
    let mut bed = bed(false)?;
    let rect = common::open(&mut bed.hp, "foot", (640, 400))?;
    let id = bed.hp.windows()[0].id.0;
    let mut looker = mcp(&bed.hp, "Looker")?;
    let result = looker.tool(
        &mut bed.hp,
        "move_window",
        json!({ "window": id, "x": 0, "y": 0, "intent": "À gauche" }),
    )?;
    assert_eq!(result["isError"], true, "{result}");
    assert!(text(&result).contains("may only read"), "{result}");
    assert_eq!(common::rect_of(&bed.hp, "foot"), Some(rect));
    let refused = bed.hp.mcp_shown().journal;
    assert!(
        matches!(
            refused.first().map(|l| &l.said),
            Some(hocus_link::McpSaid::Refused {
                why: hocus_link::McpRefusal::ReadOnly,
                ..
            })
        ),
        "{refused:?}"
    );
    let mut nobody = mcp(&bed.hp, "Nobody")?;
    let result = nobody.tool(&mut bed.hp, "list_windows", json!({}))?;
    assert_eq!(result["isError"], true, "{result}");
    assert!(text(&result).contains("[[agents.mcp]]"), "{result}");
    Ok(())
}

#[test]
fn a_move_shows_its_intent_first_then_the_window_moves() -> anyhow::Result<()> {
    let mut bed = bed(false)?;
    let rect = common::open(&mut bed.hp, "foot", (640, 400))?;
    let id = bed.hp.windows()[0].id.0;
    let mut agent = mcp(&bed.hp, "Claude")?;
    let asked = agent.send(
        "tools/call",
        json!({ "name": "move_window", "arguments": {
            "window": id, "x": 40, "y": 60, "intent": "Range le terminal à gauche"
        } }),
    )?;
    // Shown, not done yet.
    let shown = bed
        .hp
        .dispatch_until(WAIT, |hp| hp.mcp_shown().show.is_some())?;
    anyhow::ensure!(shown, "the intent never showed");
    let show = bed
        .hp
        .mcp_shown()
        .show
        .ok_or_else(|| anyhow::anyhow!("gone"))?;
    assert_eq!(show.agent, "Claude");
    assert_eq!(show.intent, "Range le terminal à gauche");
    // The agent's pointer on the window's top, its middle, the tag
    // beside it.
    assert!(
        matches!(show.at, hocus_link::McpAt::Pointer { y, .. } if y == rect.y + 12),
        "{show:?}"
    );
    assert_eq!(
        common::rect_of(&bed.hp, "foot"),
        Some(rect),
        "moved before shown"
    );
    // Then done, and the tool answers.
    let answer = agent.answer(&mut bed.hp, asked)?;
    assert_eq!(answer["result"]["isError"], false, "{answer}");
    assert!(bed.hp.mcp_shown().show.is_none());
    let moved = hocus_compositor::model::Rect::new(40, 60, rect.width, rect.height);
    common::wait_for_rect(&mut bed.hp, "foot", moved)?;
    // The request settles: its toast.
    let toast = bed
        .hp
        .dispatch_until(WAIT, |hp| hp.mcp_shown().toast.is_some())?;
    anyhow::ensure!(toast, "no toast");
    let toast = bed
        .hp
        .mcp_shown()
        .toast
        .ok_or_else(|| anyhow::anyhow!("gone"))?;
    assert_eq!(toast.summary.moved, 1);
    assert!(toast.undo);
    Ok(())
}

/// Where the kit's control `id` of surface `namespace` is on the screen,
/// as the shell's log last said it.
fn control_at(bed: &mut Bed, namespace: &str, id: &str) -> anyhow::Result<(f64, f64)> {
    let log = bed.log.clone();
    let place = |log: &Path| -> Option<(f64, f64)> {
        let at = common::last_json(log, " shows {")?
            .get(id)?
            .get("at")?
            .clone();
        let n = |i: usize| at.get(i).and_then(Value::as_f64);
        Some((n(0)? + n(2)? / 2.0, n(1)? + n(3)? / 2.0))
    };
    let found = bed.hp.dispatch_until(WAIT, |hp| {
        place(&log).is_some() && !hp.drawn_layers(namespace).is_empty()
    })?;
    anyhow::ensure!(found, "no {id} drawn");
    let (x, y) = place(&log).unwrap_or_default();
    let surface = bed.hp.drawn_layers(namespace)[0].1;
    Ok((f64::from(surface.x) + x, f64::from(surface.y) + y))
}

#[test]
fn a_setting_changed_goes_back_with_the_toasts_annuler() -> anyhow::Result<()> {
    let mut bed = bed(true)?;
    let mut agent = mcp(&bed.hp, "Claude")?;
    let result = agent.tool(
        &mut bed.hp,
        "set_setting",
        json!({ "key": "idle.delay", "value": 600, "intent": "Écran allumé plus longtemps" }),
    )?;
    assert_eq!(result["isError"], false, "{result}");
    assert_eq!(result["structuredContent"]["before"], Value::Null);
    assert_eq!(result["structuredContent"]["after"], 600);
    let written = std::fs::read_to_string(&bed.file)?;
    assert!(written.contains("[idle]\ndelay = 600"), "{written}");
    assert!(written.starts_with(CONFIG), "the rest kept: {written}");
    // A key of the wrong type, one that is not there, one kept from
    // agents: refused, the file as it was.
    for (key, value) in [
        ("idle.delay", json!("long")),
        ("idle.nope", json!(1)),
        ("agents.halo", json!("off")),
    ] {
        let refused = agent.tool(
            &mut bed.hp,
            "set_setting",
            json!({ "key": key, "value": value, "intent": "x" }),
        )?;
        assert_eq!(refused["isError"], true, "{key}: {refused}");
    }
    assert_eq!(std::fs::read_to_string(&bed.file)?, written);
    // The toast, then its Annuler.
    let at = control_at(&mut bed, hocus_link::MCP_TOAST_NAMESPACE, "mcp-toast:Undo")?;
    common::click_on(&mut bed.hp, at, hocus_link::MCP_TOAST_NAMESPACE)?;
    let file = bed.file.clone();
    let back = bed.hp.dispatch_until(WAIT, |_| {
        std::fs::read_to_string(&file).is_ok_and(|t| !t.contains("delay"))
    })?;
    anyhow::ensure!(
        back,
        "not put back: {}",
        std::fs::read_to_string(&bed.file)?
    );
    let gone = bed
        .hp
        .dispatch_until(WAIT, |hp| hp.mcp_shown().toast.is_none())?;
    anyhow::ensure!(gone, "the toast stayed");
    Ok(())
}

#[test]
fn the_stop_key_refuses_every_call_until_pressed_again() -> anyhow::Result<()> {
    let mut bed = bed(false)?;
    let mut agent = mcp(&bed.hp, "Claude")?;
    let chord = |hp: &mut Headless| common::chord(hp, &[KEY_LEFTMETA, KEY_LEFTSHIFT, KEY_ESC]);
    chord(&mut bed.hp);
    let stopped = bed.hp.dispatch_until(WAIT, |hp| hp.mcp_shown().stopped)?;
    anyhow::ensure!(stopped, "not stopped");
    let result = agent.tool(&mut bed.hp, "list_windows", json!({}))?;
    assert_eq!(result["isError"], true, "{result}");
    assert!(text(&result).contains("stopped every agent"), "{result}");
    chord(&mut bed.hp);
    let going = bed.hp.dispatch_until(WAIT, |hp| !hp.mcp_shown().stopped)?;
    anyhow::ensure!(going, "still stopped");
    let result = agent.tool(&mut bed.hp, "list_windows", json!({}))?;
    assert_eq!(result["isError"], false, "{result}");
    Ok(())
}

/// The screen as it shows now, saved as `name.png` in `out`.
fn shoot(hp: &mut Headless, out: &Path, name: &str) -> anyhow::Result<()> {
    common::at_rest(hp)?;
    shoot_now(hp, out, name)
}

/// The same, while something moves.
fn shoot_now(hp: &mut Headless, out: &Path, name: &str) -> anyhow::Result<()> {
    let (w, h, px) = hp.screenshot(0)?;
    let rgba: Vec<u8> = px
        .as_chunks::<4>()
        .0
        .iter()
        .flat_map(|p| [p[2], p[1], p[0], 255])
        .collect();
    let image = image::RgbaImage::from_raw(u32::try_from(w)?, u32::try_from(h)?, rgba)
        .ok_or_else(|| anyhow::anyhow!("no image"))?;
    std::fs::create_dir_all(out)?;
    let file = out.join(format!("{name}.png"));
    image.save(&file)?;
    eprintln!("{}", file.display());
    Ok(())
}

/// The mockup's scenes 1, 2 and 4 (tools' `mockups/s14-mcp`), dark, ×1,
/// for the maintainer's eyes: `HOCUS_SHOTS=DIR cargo nextest run -p
/// hocus-compositor mcp::shots --run-ignored only`.
#[test]
#[ignore = "screenshots, on demand"]
fn shots() -> anyhow::Result<()> {
    let Some(out) = std::env::var_os("HOCUS_SHOTS").map(PathBuf::from) else {
        eprintln!("HOCUS_SHOTS is not set: no shots");
        return Ok(());
    };
    // Long enough to be caught on screen.
    let config = format!("[agents]\nshow-before-ms = 3000\n{CONFIG}");
    let mut bed = bed_with(true, &config)?;
    common::open(&mut bed.hp, "kitty", (520, 320))?;
    common::open(&mut bed.hp, "firefox", (700, 560))?;
    common::open(&mut bed.hp, "kitty-2", (520, 320))?;
    let id_of = |hp: &Headless, app: &str| {
        hp.windows()
            .iter()
            .find(|w| w.app_id.as_deref() == Some(app))
            .map(|w| w.id.0)
            .unwrap_or_default()
    };
    let (first, second) = (id_of(&bed.hp, "kitty"), id_of(&bed.hp, "kitty-2"));
    let browser = id_of(&bed.hp, "firefox");
    use hocus_compositor::model::{Rect, WindowId};
    for (id, rect) in [
        (first, Rect::new(380, 120, 620, 420)),
        (second, Rect::new(380, 600, 620, 400)),
        (browser, Rect::new(1040, 200, 600, 640)),
    ] {
        bed.hp.place_window(WindowId(id), rect);
    }
    common::at_rest(&mut bed.hp)?;
    let mut claude = mcp(&bed.hp, "Claude")?;
    // 1: shown before it acts.
    let asked = claude.send(
        "tools/call",
        json!({ "name": "move_window", "arguments": {
            "window": first, "x": 24, "y": 24, "width": 620, "height": 480,
            "intent": "Range les deux terminaux à gauche, l'un sous l'autre"
        } }),
    )?;
    let tagged = bed.hp.dispatch_until(WAIT, |hp| {
        !hp.drawn_layers(hocus_link::MCP_TAG_NAMESPACE).is_empty()
    })?;
    anyhow::ensure!(tagged, "no tag");
    common::wait(&mut bed.hp, std::time::Duration::from_millis(600))?;
    shoot(&mut bed.hp, &out, "scene-1-shown-before")?;
    claude.answer(&mut bed.hp, asked)?;
    let asked = claude.send(
        "tools/call",
        json!({ "name": "move_window", "arguments": {
            "window": second, "x": 24, "y": 528, "width": 620, "height": 500,
            "intent": "Range les deux terminaux à gauche, l'un sous l'autre"
        } }),
    )?;
    claude.answer(&mut bed.hp, asked)?;
    let asked = claude.send(
        "tools/call",
        json!({ "name": "set_setting", "arguments": {
            "key": "appearance.theme", "value": "dark", "intent": "Passe le thème en sombre"
        } }),
    )?;
    claude.answer(&mut bed.hp, asked)?;
    // A read agent's refusal, for the journal.
    let mut looker = mcp(&bed.hp, "Looker")?;
    looker.tool(
        &mut bed.hp,
        "launch",
        json!({ "app": "nope", "intent": "Ouvre Firefox" }),
    )?;
    looker.tool(
        &mut bed.hp,
        "switch_desktop",
        json!({ "desktop": 2, "intent": "Va sur le bureau 2" }),
    )?;
    // 2: the toast.
    let toasted = bed.hp.dispatch_until(WAIT, |hp| {
        !hp.drawn_layers(hocus_link::MCP_TOAST_NAMESPACE).is_empty()
    })?;
    anyhow::ensure!(toasted, "no toast");
    common::wait(&mut bed.hp, std::time::Duration::from_millis(600))?;
    shoot(&mut bed.hp, &out, "scene-2-toast")?;
    // 4: the journal, from the toast's Voir.
    let at = control_at(&mut bed, hocus_link::MCP_TOAST_NAMESPACE, "mcp-toast:See")?;
    common::click_on(&mut bed.hp, at, hocus_link::MCP_TOAST_NAMESPACE)?;
    let open = bed
        .hp
        .dispatch_until(WAIT, |hp| !common::drawn_popovers(hp).is_empty())?;
    anyhow::ensure!(open, "no journal");
    common::wait(&mut bed.hp, std::time::Duration::from_millis(600))?;
    shoot(&mut bed.hp, &out, "scene-4-journal")?;
    Ok(())
}

// --- In applications (lot B) ------------------------------------------------

/// Claude acts in the windows of `acted` and `mail`, Typist on a US
/// keyboard, so that the keys' codes are known.
const IN_APPS: &str = "[keyboard]\nlayouts = [\"us\"]\n\n[agents]\nshow-before-ms = 0\n\n\
                       [[agents.mcp]]\nname = \"Claude\"\naccess = \"act\"\n\
                       apps = [\"acted*\", \"mail\"]\n";

const AGENT_SEAT: &str = "agent-Claude";

/// An acted window (`app_id`, 400 × 300), taking every seat.
fn acted(
    hp: &mut Headless,
    app_id: &'static str,
    secret: bool,
) -> anyhow::Result<(u64, common::ClientHandle)> {
    acted_as(hp, app_id, secret, false)
}

/// The same, taking only the seats there when it starts when
/// `first_seats`, as GTK does (#1047).
fn acted_as(
    hp: &mut Headless,
    app_id: &'static str,
    secret: bool,
    first_seats: bool,
) -> anyhow::Result<(u64, common::ClientHandle)> {
    let (_, handle) = common::open_showing(
        hp,
        app_id,
        common::Shows::Acted {
            app_id,
            size: (400, 300),
            secret,
            first_seats,
        },
    )?;
    let id = hp
        .windows()
        .iter()
        .find(|w| w.app_id.as_deref() == Some(app_id))
        .map(|w| w.id.0)
        .ok_or_else(|| anyhow::anyhow!("no {app_id}"))?;
    Ok((id, handle))
}

/// What seat `seat` gave the client so far.
fn seated(handle: &common::ClientHandle, seat: &str, got: &mut Vec<common::Seated>) {
    while let Ok(event) = handle.events.try_recv() {
        if let common::Event::OnSeat(name, what) = event
            && name == seat
        {
            got.push(what);
        }
    }
}

/// The focused window's app id.
fn focused(hp: &Headless) -> Option<String> {
    hp.windows()
        .into_iter()
        .find(|w| w.focused)
        .and_then(|w| w.app_id)
}

#[test]
fn a_click_lands_through_the_agents_seat_and_the_users_focus_stays() -> anyhow::Result<()> {
    let mut bed = bed_with(false, IN_APPS)?;
    let (id, handle) = acted(&mut bed.hp, "acted", false)?;
    // The user's window over it, with the keyboard.
    common::open(&mut bed.hp, "foot", (640, 400))?;
    assert_eq!(focused(&bed.hp).as_deref(), Some("foot"));
    let mut agent = mcp(&bed.hp, "Claude")?;
    let result = agent.tool(
        &mut bed.hp,
        "click",
        json!({ "window": id, "x": 40, "y": 30, "intent": "Clique dans la fenêtre" }),
    )?;
    assert_eq!(result["isError"], false, "{result}");
    assert_eq!(result["structuredContent"]["x"], 40.0, "{result}");
    let mut got = Vec::new();
    let pressed = bed.hp.dispatch_until(WAIT, |_| {
        seated(&handle, AGENT_SEAT, &mut got);
        got.contains(&common::Seated::Press(0x110))
    })?;
    anyhow::ensure!(pressed, "no press on the agent's seat: {got:?}");
    assert!(got.contains(&common::Seated::Enter), "{got:?}");
    // Its keyboard followed its click; the user's stayed.
    assert!(got.contains(&common::Seated::Focus(true)), "{got:?}");
    assert_eq!(focused(&bed.hp).as_deref(), Some("foot"));
    // The pointer shows, its name beside it.
    let pointers = bed.hp.mcp_shown().pointers;
    assert!(pointers.iter().any(|p| p.agent == "Claude"), "{pointers:?}");
    // Not an application of its: refused.
    let rect = common::rect_of(&bed.hp, "foot").ok_or_else(|| anyhow::anyhow!("no foot"))?;
    let other = bed
        .hp
        .windows()
        .iter()
        .find(|w| w.app_id.as_deref() == Some("foot"))
        .map(|w| w.id.0);
    let result = agent.tool(
        &mut bed.hp,
        "click",
        json!({ "window": other, "intent": "Clique" }),
    )?;
    assert_eq!(result["isError"], true, "{result}");
    assert!(text(&result).contains("apps"), "{result}");
    assert_eq!(common::rect_of(&bed.hp, "foot"), Some(rect));
    Ok(())
}

/// A window that holds the pointer holds only the user's (#1050,
/// docs/design/windows.md §4): asked of the agent's seat, its pointer
/// still goes where the agent points.
#[test]
fn an_agents_pointer_is_never_held() -> anyhow::Result<()> {
    let mut bed = bed_with(false, IN_APPS)?;
    let (id, handle) = acted(&mut bed.hp, "acted", false)?;
    handle.commands.send(common::Command::Hold {
        seat: AGENT_SEAT,
        lock: true,
        persistent: true,
        region: None,
        hint: None,
    })?;
    let mut agent = mcp(&bed.hp, "Claude")?;
    let mut got = Vec::new();
    for (x, y) in [(40, 30), (120, 90)] {
        let result = agent.tool(
            &mut bed.hp,
            "click",
            json!({ "window": id, "x": x, "y": y, "intent": "Clique dans la fenêtre" }),
        )?;
        assert_eq!(result["isError"], false, "{result}");
    }
    let moved = bed.hp.dispatch_until(WAIT, |_| {
        seated(&handle, AGENT_SEAT, &mut got);
        got.contains(&common::Seated::Motion(120.0, 90.0))
    })?;
    anyhow::ensure!(moved, "the agent's pointer did not move: {got:?}");
    assert!(!got.contains(&common::Seated::Held(true)), "{got:?}");
    Ok(())
}

/// GTK, 3 and 4, takes only the seats there when it starts: the agent's
/// seat is made as the compositor starts, before any application, so one
/// started before the agent connects takes it (#1047).
#[test]
fn an_application_started_before_the_agent_takes_its_seat() -> anyhow::Result<()> {
    let mut bed = bed_with(false, IN_APPS)?;
    // There before any connection.
    assert_eq!(bed.hp.agent_seats(), vec![AGENT_SEAT.to_owned()]);
    let (id, handle) = acted_as(&mut bed.hp, "acted", false, true)?;
    let mut agent = mcp(&bed.hp, "Claude")?;
    let result = agent.tool(
        &mut bed.hp,
        "click",
        json!({ "window": id, "x": 40, "y": 30, "intent": "Clique dans la fenêtre" }),
    )?;
    assert_eq!(result["isError"], false, "{result}");
    let mut got = Vec::new();
    let pressed = bed.hp.dispatch_until(WAIT, |_| {
        seated(&handle, AGENT_SEAT, &mut got);
        got.contains(&common::Seated::Press(0x110))
    })?;
    anyhow::ensure!(pressed, "no press on the agent's seat: {got:?}");
    // The same seat, not a second one.
    assert_eq!(bed.hp.agent_seats(), vec![AGENT_SEAT.to_owned()]);
    Ok(())
}

/// An agent added to the file gets its seat as the file is read again:
/// an application started after takes it, one started before is refused,
/// told to restart once (#1047).
#[test]
fn an_agent_added_gets_its_seat_and_an_older_application_is_told_to_restart() -> anyhow::Result<()>
{
    let mut bed = bed_with(
        false,
        "[keyboard]\nlayouts = [\"us\"]\n\n[agents]\nshow-before-ms = 0\n",
    )?;
    assert!(bed.hp.agent_seats().is_empty());
    let (early, _early) = acted_as(&mut bed.hp, "acted-early", false, true)?;
    std::fs::write(&bed.file, IN_APPS)?;
    let made = bed
        .hp
        .dispatch_until(WAIT, |hp| hp.agent_seats() == [AGENT_SEAT])?;
    anyhow::ensure!(
        made,
        "no seat for the agent added: {:?}",
        bed.hp.agent_seats()
    );
    let (late, handle) = acted_as(&mut bed.hp, "acted-late", false, true)?;
    let mut agent = mcp(&bed.hp, "Claude")?;
    let result = agent.tool(
        &mut bed.hp,
        "click",
        json!({ "window": late, "x": 40, "y": 30, "intent": "Clique dans la fenêtre" }),
    )?;
    assert_eq!(result["isError"], false, "{result}");
    let mut got = Vec::new();
    let pressed = bed.hp.dispatch_until(WAIT, |_| {
        seated(&handle, AGENT_SEAT, &mut got);
        got.contains(&common::Seated::Press(0x110))
    })?;
    anyhow::ensure!(pressed, "no press on the agent's seat: {got:?}");
    let result = agent.tool(
        &mut bed.hp,
        "click",
        json!({ "window": early, "x": 40, "y": 30, "intent": "Clique dans la fenêtre" }),
    )?;
    assert_eq!(result["isError"], true, "{result}");
    assert!(text(&result).contains("restart it once"), "{result}");
    Ok(())
}

/// The desktops (from 1) of the `acted` windows, as list_windows says.
fn acted_desktops(agent: &mut Mcp, hp: &mut Headless) -> anyhow::Result<Vec<u64>> {
    let result = agent.tool(hp, "list_windows", json!({}))?;
    Ok(result["structuredContent"]["windows"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|w| w["app_id"] == "acted")
        .filter_map(|w| w["desktop"].as_u64())
        .collect())
}

/// #790: an application an agent launches onto another desktop opens
/// there, and the desktop the user sees stays.
#[test]
fn a_launch_onto_another_desktop_opens_there_out_of_sight() -> anyhow::Result<()> {
    let mut bed = bed_with(false, IN_APPS)?;
    let data = bed._dir.path().join("data");
    std::fs::create_dir_all(data.join("applications"))?;
    std::fs::write(
        data.join("applications/acted.desktop"),
        "[Desktop Entry]\nType=Application\nName=Acted\nExec=true\n",
    )?;
    let env = [
        ("XDG_DATA_HOME", data.as_path()),
        ("XDG_DATA_DIRS", data.as_path()),
    ];
    let mut agent = mcp_with(&bed.hp, "Claude", &env)?;
    let result = agent.tool(
        &mut bed.hp,
        "launch",
        json!({ "app": "Acted", "desktop": 2, "intent": "Ouvre Acted sur le bureau 2" }),
    )?;
    assert_eq!(result["isError"], false, "{result}");
    assert_eq!(result["structuredContent"]["desktop"], 2, "{result}");
    // Out of sight, the harness lists it not: as the agent sees it.
    let shows = common::Shows::Window {
        app_id: "acted",
        size: (400, 300),
        popup: false,
    };
    let _client = common::client(bed.hp.socket(), Some(shows))?;
    let mut desktops = Vec::new();
    for _ in 0..200 {
        bed.hp.dispatch(std::time::Duration::from_millis(10))?;
        desktops = acted_desktops(&mut agent, &mut bed.hp)?;
        if !desktops.is_empty() {
            break;
        }
    }
    assert_eq!(desktops, [2]);
    assert_eq!(bed.hp.desktop().0, 0, "the user's desktop changed");
    // Its next window opens where the user is, as any.
    common::open(&mut bed.hp, "acted", (400, 300))?;
    let mut desktops = acted_desktops(&mut agent, &mut bed.hp)?;
    desktops.sort_unstable();
    assert_eq!(desktops, [1, 2]);
    // A desktop the screen has not: refused, nothing started.
    let result = agent.tool(
        &mut bed.hp,
        "launch",
        json!({ "app": "Acted", "desktop": 9, "intent": "Ouvre Acted" }),
    )?;
    assert_eq!(result["isError"], true, "{result}");
    Ok(())
}

/// Where the agents' group's item `item` (`Journal`) is on the screen, as
/// the shell's log last said it.
fn agents_item_at(bed: &mut Bed, item: &str) -> anyhow::Result<(f64, f64)> {
    let log = bed.log.clone();
    let marker = format!(" {item}@");
    let place = |log: &Path| -> Option<(f64, f64)> {
        let text = common::logged(log);
        let line = text
            .lines()
            .rev()
            .find(|l| l.contains("the agents group's items"))?;
        let at = line
            .split(marker.as_str())
            .nth(1)?
            .split_whitespace()
            .next()?;
        let (x, y) = at.split_once(',')?;
        Some((x.parse().ok()?, y.parse().ok()?))
    };
    let found = bed.hp.dispatch_until(WAIT, |_| place(&log).is_some())?;
    anyhow::ensure!(found, "no {item} in the agents' group");
    let (x, y) = place(&log).unwrap_or_default();
    // The bar's frame: from its right edge, inside its 8 px rim.
    let right = f64::from(bed.hp.outputs()[0].1.width) - 8.0;
    Ok((right + x, 8.0 + y))
}

/// The toast of an agent's launch goes after its 8 s, its surface with
/// it: the compositor ended it without telling the shell, and on the
/// maintainer's screen it stayed. The agent's row then opens its journal,
/// the launch in it.
#[test]
fn a_launchs_toast_goes_after_its_time_and_the_agents_row_opens_its_journal() -> anyhow::Result<()>
{
    let mut bed = bed_with(true, IN_APPS)?;
    let data = bed._dir.path().join("data");
    std::fs::create_dir_all(data.join("applications"))?;
    std::fs::write(
        data.join("applications/acted.desktop"),
        "[Desktop Entry]\nType=Application\nName=Acted\nExec=true\n",
    )?;
    let env = [
        ("XDG_DATA_HOME", data.as_path()),
        ("XDG_DATA_DIRS", data.as_path()),
    ];
    let mut agent = mcp_with(&bed.hp, "Claude", &env)?;
    let result = agent.tool(
        &mut bed.hp,
        "launch",
        json!({ "app": "Acted", "desktop": 2, "intent": "Ouvre Acted sur le bureau 2" }),
    )?;
    assert_eq!(result["isError"], false, "{result}");
    let toasted = bed.hp.dispatch_until(WAIT, |hp| {
        !hp.drawn_layers(hocus_link::MCP_TOAST_NAMESPACE).is_empty()
    })?;
    anyhow::ensure!(toasted, "no toast");
    let shown = std::time::Instant::now();
    let gone = bed.hp.dispatch_until(hocus_link::MCP_TOAST + WAIT, |hp| {
        hp.drawn_layers(hocus_link::MCP_TOAST_NAMESPACE).is_empty()
            && hp.layer_rects(hocus_link::MCP_TOAST_NAMESPACE).is_empty()
    })?;
    anyhow::ensure!(gone, "the toast's surface stayed");
    let lasted = shown.elapsed();
    assert!(
        lasted + std::time::Duration::from_secs(1) >= hocus_link::MCP_TOAST,
        "gone after {lasted:?}"
    );
    // The agent's row: its journal, the launch in it.
    let at = agents_item_at(&mut bed, "Journal")?;
    common::click_on(&mut bed.hp, at, hocus_link::AGENTS_NAMESPACE)?;
    let open = bed
        .hp
        .dispatch_until(WAIT, |hp| !common::drawn_popovers(hp).is_empty())?;
    anyhow::ensure!(open, "no journal");
    let log = bed.log.clone();
    let listed = bed.hp.dispatch_until(WAIT, |_| {
        let text = common::logged(&log);
        text.contains("the agents' journal shows it lines=1")
            && text
                .lines()
                .any(|l| l.contains("\"journal:line:") && l.contains("Acted"))
    })?;
    anyhow::ensure!(
        listed,
        "the journal lists it not:\n{}",
        common::logged(&log)
            .lines()
            .filter(|l| l.contains("journal"))
            .collect::<Vec<_>>()
            .join("\n")
    );
    Ok(())
}

/// The session ended each time an agent went: an application asking its
/// seat's pointer's cursor shape after that panicked the compositor. The
/// seat stays; the agent's next connection takes it again.
#[test]
fn an_agent_going_leaves_its_seat_for_the_next_time() -> anyhow::Result<()> {
    let mut bed = bed_with(false, IN_APPS)?;
    let (id, handle) = acted(&mut bed.hp, "acted", false)?;
    let click = json!({ "window": id, "x": 40, "y": 30, "intent": "Clique dans la fenêtre" });
    let mut agent = mcp(&bed.hp, "Claude")?;
    let result = agent.tool(&mut bed.hp, "click", click.clone())?;
    assert_eq!(result["isError"], false, "{result}");
    let mut got = Vec::new();
    let pressed = bed.hp.dispatch_until(WAIT, |_| {
        seated(&handle, AGENT_SEAT, &mut got);
        got.contains(&common::Seated::Press(0x110))
    })?;
    anyhow::ensure!(pressed, "no press on the agent's seat: {got:?}");
    drop(agent);
    let went = bed
        .hp
        .dispatch_until(WAIT, |hp| hp.mcp_shown().pointers.is_empty())?;
    anyhow::ensure!(went, "the agent's pointer still shows");
    handle.commands.send(common::Command::CursorShapes)?;
    bed.hp
        .dispatch_until(std::time::Duration::from_millis(300), |_| false)?;
    // Again, on the same seat.
    let mut agent = mcp(&bed.hp, "Claude")?;
    let result = agent.tool(&mut bed.hp, "click", click)?;
    assert_eq!(result["isError"], false, "{result}");
    got.clear();
    let pressed = bed.hp.dispatch_until(WAIT, |_| {
        seated(&handle, AGENT_SEAT, &mut got);
        got.contains(&common::Seated::Press(0x110))
    })?;
    anyhow::ensure!(pressed, "no press on the seat taken again: {got:?}");
    Ok(())
}

#[test]
fn typing_reaches_the_window_alone_and_never_the_shortcuts() -> anyhow::Result<()> {
    let mut bed = bed_with(false, IN_APPS)?;
    let (id, handle) = acted(&mut bed.hp, "acted", false)?;
    common::open(&mut bed.hp, "foot", (640, 400))?;
    let mut agent = mcp(&bed.hp, "Claude")?;
    let result = agent.tool(
        &mut bed.hp,
        "type",
        json!({ "window": id, "text": "aB", "intent": "Tape un mot" }),
    )?;
    assert_eq!(result["isError"], false, "{result}");
    assert_eq!(result["structuredContent"]["typed"], 2);
    // The stop key, typed by the agent: the window's, never the desktop's.
    let result = agent.tool(
        &mut bed.hp,
        "press_keys",
        json!({ "window": id, "keys": "Super+Shift+Escape", "intent": "Essaie" }),
    )?;
    assert_eq!(result["isError"], false, "{result}");
    let mut got = Vec::new();
    let typed = bed.hp.dispatch_until(WAIT, |_| {
        seated(&handle, AGENT_SEAT, &mut got);
        got.contains(&common::Seated::Key(KEY_ESC, true))
    })?;
    anyhow::ensure!(typed, "the keys did not come: {got:?}");
    let pressed: Vec<u32> = got
        .iter()
        .filter_map(|g| match g {
            common::Seated::Key(code, true) => Some(*code),
            _ => None,
        })
        .collect();
    // a, then Shift and b, then Super, Shift, Escape.
    assert_eq!(
        pressed,
        [30, KEY_LEFTSHIFT, 48, KEY_LEFTMETA, KEY_LEFTSHIFT, KEY_ESC]
    );
    assert!(!bed.hp.mcp_shown().stopped, "the agent stopped itself");
    assert_eq!(focused(&bed.hp).as_deref(), Some("foot"));
    // Its journal counts what it typed, never keeps it.
    let journal = agent.tool(&mut bed.hp, "journal", json!({}))?;
    let said = journal.to_string();
    assert!(said.contains("type 2 characters"), "{said}");
    assert!(!said.contains("aB"), "{said}");
    Ok(())
}

#[test]
fn a_click_by_label_through_the_applications_tree() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let (mut bus, address) = common::private_bus(dir.path())?;
    let tree = common::atspi::FakeTree::start(
        &address,
        "mail",
        vec![common::atspi::Element::compose("Nouveau message")],
    )?;
    let run = || -> anyhow::Result<()> {
        let mut bed = bed_on(false, IN_APPS, Some(address.clone()))?;
        let (id, handle) = acted(&mut bed.hp, "mail", false)?;
        let mut agent = mcp(&bed.hp, "Claude")?;
        let read = agent.tool(&mut bed.hp, "accessibility_tree", json!({ "window": id }))?;
        assert_eq!(read["isError"], false, "{read}");
        let elements = read["structuredContent"]["elements"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        let labelled = |label: &str| {
            elements
                .iter()
                .find(|e| e["label"] == label)
                .cloned()
                .unwrap_or_default()
        };
        assert_eq!(labelled("Envoyer")["role"], "push button", "{read}");
        assert_eq!(labelled("Sujet")["value"], "Déjeuner vendredi", "{read}");
        // A password's content is never read.
        assert!(labelled("Mot de passe").get("value").is_none(), "{read}");
        assert!(!tree.read().iter().any(|l| l == "Mot de passe"));
        let result = agent.tool(
            &mut bed.hp,
            "click",
            json!({ "window": id, "label": "envoyer", "intent": "Envoie le message" }),
        )?;
        assert_eq!(result["isError"], false, "{result}");
        assert_eq!(result["structuredContent"]["x"], 334.0, "{result}");
        assert_eq!(result["structuredContent"]["y"], 264.0, "{result}");
        let mut got = Vec::new();
        let pressed = bed.hp.dispatch_until(WAIT, |_| {
            seated(&handle, AGENT_SEAT, &mut got);
            got.contains(&common::Seated::Press(0x110))
        })?;
        anyhow::ensure!(pressed, "no press: {got:?}");
        // Several labels hold it: refused, listed.
        let result = agent.tool(
            &mut bed.hp,
            "click",
            json!({ "window": id, "label": "r", "role": "push button", "intent": "x" }),
        )?;
        assert_eq!(result["isError"], true, "{result}");
        assert!(text(&result).contains("2 elements"), "{result}");
        Ok(())
    };
    let ran = run();
    drop(tree);
    // Ours, by its own handle.
    let _ = bus.kill();
    let _ = bus.wait();
    ran
}

/// The card of the action shown now, once it shows.
fn card(bed: &mut Bed) -> anyhow::Result<hocus_link::McpCard> {
    let shown = bed
        .hp
        .dispatch_until(WAIT, |hp| hp.mcp_shown().card.is_some())?;
    anyhow::ensure!(shown, "no card");
    bed.hp
        .mcp_shown()
        .card
        .ok_or_else(|| anyhow::anyhow!("gone"))
}

#[test]
fn a_password_field_asks_the_user_first_and_refuse_refuses() -> anyhow::Result<()> {
    let mut bed = bed_with(false, IN_APPS)?;
    let (id, handle) = acted(&mut bed.hp, "acted-bank", true)?;
    let mut agent = mcp(&bed.hp, "Claude")?;
    let asked = agent.send(
        "tools/call",
        json!({ "name": "type", "arguments": {
            "window": id, "text": "1234", "intent": "Tape le code"
        } }),
    )?;
    let card = card(&mut bed)?;
    assert_eq!(card.why, hocus_link::McpWhy::Password, "{card:?}");
    assert_eq!(card.intent, "Tape le code");
    assert!(
        matches!(card.ask, hocus_link::McpAsk::Type { .. }),
        "{card:?}"
    );
    let row = bed.hp.mcp_shown().agents;
    assert!(
        row.iter().any(|r| r.doing == hocus_link::McpDoing::Asking),
        "{row:?}"
    );
    bed.hp.mcp_reply(card.id, hocus_link::McpReply::Refuse);
    let answer = agent.answer(&mut bed.hp, asked)?;
    assert_eq!(answer["result"]["isError"], true, "{answer}");
    assert!(text(&answer["result"]).contains("refused it"), "{answer}");
    assert!(bed.hp.mcp_shown().card.is_none());
    let mut got = Vec::new();
    common::wait(&mut bed.hp, std::time::Duration::from_millis(200))?;
    seated(&handle, AGENT_SEAT, &mut got);
    assert!(
        !got.iter().any(|g| matches!(g, common::Seated::Key(..))),
        "typed anyway: {got:?}"
    );
    Ok(())
}

#[test]
fn taking_over_refuses_the_agent_until_handed_back() -> anyhow::Result<()> {
    let config = IN_APPS.replace(
        "show-before-ms = 0\n",
        "show-before-ms = 0\nconfirm-apps = [\"acted\"]\n",
    );
    let mut bed = bed_with(false, &config)?;
    let (id, _handle) = acted(&mut bed.hp, "acted", false)?;
    common::open(&mut bed.hp, "foot", (640, 400))?;
    let mut agent = mcp(&bed.hp, "Claude")?;
    let asked = agent.send(
        "tools/call",
        json!({ "name": "click", "arguments": { "window": id, "intent": "Valide" } }),
    )?;
    let card = card(&mut bed)?;
    assert!(
        matches!(&card.why, hocus_link::McpWhy::App { name } if name == "acted"),
        "{card:?}"
    );
    bed.hp.mcp_reply(card.id, hocus_link::McpReply::TakeOver);
    let answer = agent.answer(&mut bed.hp, asked)?;
    assert_eq!(answer["result"]["isError"], true, "{answer}");
    // The window comes forward with the user's keyboard.
    let forward = bed
        .hp
        .dispatch_until(WAIT, |hp| focused(hp).as_deref() == Some("acted"))?;
    anyhow::ensure!(forward, "the window did not come forward");
    assert_eq!(bed.hp.mcp_shown().taken, ["Claude"]);
    let result = agent.tool(
        &mut bed.hp,
        "move_window",
        json!({ "window": id, "x": 0, "intent": "À gauche" }),
    )?;
    assert_eq!(result["isError"], true, "{result}");
    assert!(text(&result).contains("took over"), "{result}");
    bed.hp.mcp_hand_back("Claude");
    let result = agent.tool(
        &mut bed.hp,
        "move_window",
        json!({ "window": id, "x": 0, "intent": "À gauche" }),
    )?;
    assert_eq!(result["isError"], false, "{result}");
    Ok(())
}

#[test]
fn a_window_on_a_desktop_no_screen_shows_is_captured() -> anyhow::Result<()> {
    let mut bed = bed_with(false, IN_APPS)?;
    let (id, _handle) = acted(&mut bed.hp, "acted", false)?;
    let mut agent = mcp(&bed.hp, "Claude")?;
    let sent = agent.tool(
        &mut bed.hp,
        "move_window",
        json!({ "window": id, "desktop": 2, "intent": "Sur le bureau 2" }),
    )?;
    assert_eq!(sent["isError"], false, "{sent}");
    let window = hocus_compositor::model::WindowId(id);
    let unseen = bed
        .hp
        .dispatch_until(WAIT, |hp| !hp.state().model.is_shown(window))?;
    anyhow::ensure!(unseen, "still shown");
    let shot = agent.tool(&mut bed.hp, "capture", json!({ "window": id }))?;
    assert_eq!(shot["isError"], false, "{shot}");
    assert_eq!(shot["content"][0]["type"], "image", "{shot}");
    assert_eq!(shot["structuredContent"]["width"], 400, "{shot}");
    use base64::Engine;
    let png = base64::engine::general_purpose::STANDARD
        .decode(shot["content"][0]["data"].as_str().unwrap_or_default())?;
    let image = image::load_from_memory(&png)?.to_rgba8();
    assert_eq!((image.width(), image.height()), (400, 300));
    // Its application's drawing, not nothing.
    assert!(image.pixels().any(|p| p.0[3] > 0), "an empty capture");
    Ok(())
}

/// The mockup's scenes 1 (the agent's pointer, its ring and its intent on
/// what it will touch) and 3 (the card), dark, ×1, for the maintainer's
/// eyes: `HOCUS_SHOTS=DIR cargo nextest run -p hocus-compositor
/// mcp::shots_in_apps --run-ignored only`.
#[test]
#[ignore = "screenshots, on demand"]
fn shots_in_apps() -> anyhow::Result<()> {
    let Some(out) = std::env::var_os("HOCUS_SHOTS").map(PathBuf::from) else {
        eprintln!("HOCUS_SHOTS is not set: no shots");
        return Ok(());
    };
    let config = "[keyboard]\nlayouts = [\"us\"]\n\n[agents]\nshow-before-ms = 4000\n\
                  confirm-apps = [\"notes\"]\n\n[[agents.mcp]]\nname = \"Claude\"\n\
                  access = \"act\"\napps = [\"kitty*\", \"notes\"]\n";
    let mut bed = bed_with(true, config)?;
    let (first, kitty) = acted(&mut bed.hp, "kitty", false)?;
    let (second, kitty_2) = acted(&mut bed.hp, "kitty-2", false)?;
    let _ = kitty
        .commands
        .send(common::Command::Title("kitty — ~/github/hocus-panda"));
    let _ = kitty_2.commands.send(common::Command::Title("kitty"));
    let browser = common::open(&mut bed.hp, "firefox", (700, 560)).map(|_| {
        bed.hp
            .windows()
            .iter()
            .find(|w| w.app_id.as_deref() == Some("firefox"))
            .map(|w| w.id.0)
            .unwrap_or_default()
    })?;
    use hocus_compositor::model::{Rect, WindowId};
    for (id, rect) in [
        (first, Rect::new(380, 120, 620, 420)),
        (second, Rect::new(380, 600, 620, 400)),
        (browser, Rect::new(1040, 200, 600, 640)),
    ] {
        bed.hp.place_window(WindowId(id), rect);
    }
    common::at_rest(&mut bed.hp)?;
    let mut claude = mcp(&bed.hp, "Claude")?;
    // 1: its pointer, its ring and its intent, before it moves the window.
    let asked = claude.send(
        "tools/call",
        json!({ "name": "move_window", "arguments": {
            "window": first, "x": 24, "y": 24, "width": 620, "height": 480,
            "intent": "Range les deux terminaux à gauche, l'un sous l'autre"
        } }),
    )?;
    let tagged = bed.hp.dispatch_until(WAIT, |hp| {
        !hp.drawn_layers(hocus_link::MCP_TAG_NAMESPACE).is_empty()
    })?;
    anyhow::ensure!(tagged, "no tag");
    common::wait(&mut bed.hp, std::time::Duration::from_millis(800))?;
    shoot(&mut bed.hp, &out, "scene-1-pointer")?;
    claude.answer(&mut bed.hp, asked)?;
    // 1 again: a click in the browser's window, its point ringed.
    let asked = claude.send(
        "tools/call",
        json!({ "name": "click", "arguments": {
            "window": second, "x": 300, "y": 200, "intent": "Clique dans le terminal du bas"
        } }),
    )?;
    common::wait(&mut bed.hp, std::time::Duration::from_millis(800))?;
    shoot(&mut bed.hp, &out, "scene-1-click")?;
    claude.answer(&mut bed.hp, asked)?;
    // 3: closing a window of an application to confirm.
    let (notes, notes_client) = acted(&mut bed.hp, "notes", false)?;
    let _ = notes_client
        .commands
        .send(common::Command::Title("Notes — Courses (modifié)"));
    bed.hp
        .place_window(WindowId(notes), Rect::new(120, 160, 540, 400));
    common::at_rest(&mut bed.hp)?;
    let asked = claude.send(
        "tools/call",
        json!({ "name": "close_window", "arguments": {
            "window": notes, "intent": "Ferme les fenêtres dont je n'ai plus besoin"
        } }),
    )?;
    let carded = bed
        .hp
        .dispatch_until(std::time::Duration::from_secs(15), |hp| {
            !hp.drawn_layers(hocus_link::MCP_CARD_NAMESPACE).is_empty()
        })?;
    anyhow::ensure!(carded, "no card");
    common::wait(&mut bed.hp, std::time::Duration::from_millis(800))?;
    shoot(&mut bed.hp, &out, "scene-3-card")?;
    // Its Refuser, clicked.
    let at = control_at(&mut bed, hocus_link::MCP_CARD_NAMESPACE, "mcp-card:Refuse")?;
    common::click_on(&mut bed.hp, at, hocus_link::MCP_CARD_NAMESPACE)?;
    let answer = claude.answer(&mut bed.hp, asked)?;
    anyhow::ensure!(answer["result"]["isError"] == true, "{answer}");
    Ok(())
}

// --- Dragging and drawing (#825) --------------------------------------------

/// Claude drags in `acted` windows and draws; Plain may do neither.
const BY_HAND: &str = "[keyboard]\nlayouts = [\"us\"]\n\n[agents]\nshow-before-ms = 0\n\n\
                       [[agents.mcp]]\nname = \"Claude\"\naccess = \"act\"\ndraw = true\n\
                       apps = [\"acted*\"]\n\n\
                       [[agents.mcp]]\nname = \"Plain\"\naccess = \"act\"\ninput = false\n\
                       apps = [\"acted*\"]\n";

const KEY_PRINT: u32 = 99;

#[test]
fn a_drag_moves_a_slider_from_one_end_to_the_other() -> anyhow::Result<()> {
    let mut bed = bed_with(false, BY_HAND)?;
    let (id, handle) = acted(&mut bed.hp, "acted", false)?;
    let mut agent = mcp(&bed.hp, "Claude")?;
    // A slider across the window, its knob at its left end (40, 150), its
    // track running to 360: the knob is where the pointer is while its
    // button is held.
    let result = agent.tool(
        &mut bed.hp,
        "drag",
        json!({ "window": id, "x": 40, "y": 150, "to_x": 360, "to_y": 150,
                "intent": "Pousse le curseur au bout" }),
    )?;
    assert_eq!(result["isError"], false, "{result}");
    assert_eq!(result["structuredContent"]["to"]["x"], 360.0, "{result}");
    let mut got = Vec::new();
    let released = bed.hp.dispatch_until(WAIT, |_| {
        seated(&handle, AGENT_SEAT, &mut got);
        got.contains(&common::Seated::Release)
    })?;
    anyhow::ensure!(released, "never released: {got:?}");
    let press = got
        .iter()
        .position(|e| *e == common::Seated::Press(0x110))
        .ok_or_else(|| anyhow::anyhow!("no press: {got:?}"))?;
    let release = got
        .iter()
        .position(|e| *e == common::Seated::Release)
        .unwrap_or_default();
    let x_of = |e: &common::Seated| match e {
        common::Seated::Motion(x, _) => Some(*x),
        _ => None,
    };
    // Pressed where it came in, at the knob: it moves from there.
    assert!(got[..press].contains(&common::Seated::Enter), "{got:?}");
    let knob: Vec<f64> = got[press..release].iter().filter_map(x_of).collect();
    let start = knob.first().copied().unwrap_or_default();
    assert!((start - 40.0).abs() < 2.0, "it went from {start}");
    // Moved in steps, never back, to the other end, then let go.
    assert!(knob.len() >= 5, "{knob:?}");
    assert!(knob.windows(2).all(|w| w[1] >= w[0]), "{knob:?}");
    let end = knob.last().copied().unwrap_or_default();
    assert!((end - 360.0).abs() < 1.0, "let go at {end}: {knob:?}");
    // The toast sums it up: it cannot be undone.
    let toast = bed
        .hp
        .dispatch_until(WAIT, |hp| hp.mcp_shown().toast.is_some())?;
    anyhow::ensure!(toast, "no toast");
    let toast = bed
        .hp
        .mcp_shown()
        .toast
        .ok_or_else(|| anyhow::anyhow!("gone"))?;
    assert_eq!(toast.summary.dragged, 1);
    assert!(!toast.undo);
    Ok(())
}

/// Whether a pixel is the agents' violet ink.
fn violet([r, g, b]: [u8; 3]) -> bool {
    b > 150 && b > g.saturating_add(25) && r > g.saturating_add(10)
}

/// The screen's pixels, as red, green, blue, by point.
struct Screen {
    width: i32,
    height: i32,
    bytes: Vec<u8>,
}

impl Screen {
    fn of(hp: &mut Headless) -> anyhow::Result<Self> {
        common::at_rest(hp)?;
        let (width, height, bytes) = hp.screenshot(0)?;
        Ok(Self {
            width,
            height,
            bytes,
        })
    }

    fn at(&self, x: i32, y: i32) -> [u8; 3] {
        let at = ((y * self.width + x) * 4) as usize;
        self.bytes
            .get(at..at + 4)
            .map_or([0; 3], |p| [p[2], p[1], p[0]])
    }

    /// Whether some pixel within `r` of (`x`, `y`) along `(dx, dy)` is
    /// violet.
    fn violet_near(&self, (x, y): (i32, i32), (dx, dy): (i32, i32), r: i32) -> bool {
        (-r..=r).any(|d| violet(self.at(x + d * dx, y + d * dy)))
    }

    fn violet_anywhere(&self) -> usize {
        (0..self.height)
            .flat_map(|y| (0..self.width).map(move |x| (x, y)))
            .filter(|&(x, y)| violet(self.at(x, y)))
            .count()
    }

    /// The violet pixels farther than `room` from `rect`'s edges.
    fn violet_away(&self, rect: hocus_compositor::model::Rect, room: i32) -> usize {
        let mut n = 0;
        for y in 0..self.height {
            for x in 0..self.width {
                let dx = (rect.x - x).max(x - (rect.x + rect.width)).max(0);
                let dy = (rect.y - y).max(y - (rect.y + rect.height)).max(0);
                let outside = dx.max(dy);
                let inside = (x - rect.x)
                    .min(rect.x + rect.width - x)
                    .min(y - rect.y)
                    .min(rect.y + rect.height - y);
                let far = if outside > 0 { outside } else { inside };
                if far > room && violet(self.at(x, y)) {
                    n += 1;
                }
            }
        }
        n
    }
}

/// Waits for the screen to have no violet pixel near (`x`, `y`).
fn violet_gone(hp: &mut Headless, at: (i32, i32)) -> anyhow::Result<()> {
    let until = std::time::Instant::now() + WAIT;
    while std::time::Instant::now() < until {
        if !Screen::of(hp)?.violet_near(at, (0, 1), 10) {
            return Ok(());
        }
        common::wait(hp, std::time::Duration::from_millis(100))?;
    }
    anyhow::bail!("the agent's ink stayed at {at:?}")
}

#[test]
fn a_rectangle_drawn_around_a_window_shows_there_and_in_a_capture() -> anyhow::Result<()> {
    use hocus_compositor::model::{Rect, WindowId};
    let mut bed = bed_with(false, BY_HAND)?;
    common::open(&mut bed.hp, "foot", (640, 400))?;
    let id = bed.hp.windows()[0].id.0;
    let rect = Rect::new(500, 300, 640, 400);
    bed.hp.place_window(WindowId(id), rect);
    let mut agent = mcp(&bed.hp, "Claude")?;
    let draw = |agent: &mut Mcp, hp: &mut Headless| -> anyhow::Result<()> {
        let result = agent.tool(
            hp,
            "draw",
            json!({ "shape": "rectangle", "window": id, "intent": "Encadre le terminal" }),
        )?;
        assert_eq!(result["isError"], false, "{result}");
        assert_eq!(
            result["structuredContent"]["drawn"], "rectangle",
            "{result}"
        );
        Ok(())
    };
    draw(&mut agent, &mut bed.hp)?;
    // Its sides run 8 px left and right of the window, 6 px over and
    // under it: the violet there, and nowhere far from them.
    let screen = Screen::of(&mut bed.hp)?;
    let (cx, cy) = (rect.x + rect.width / 2, rect.y + rect.height / 2);
    let top = (cx, rect.y - 6);
    for (at, along) in [
        (top, (0, 1)),
        ((cx, rect.y + rect.height + 6), (0, 1)),
        ((rect.x - 8, cy), (1, 0)),
        ((rect.x + rect.width + 8, cy), (1, 0)),
    ] {
        assert!(
            screen.violet_near(at, along, 6),
            "no ink at {at:?}: {:?}",
            screen.at(at.0, at.1)
        );
    }
    assert_eq!(screen.violet_away(rect, 40), 0, "ink away from the window");
    assert_eq!(bed.hp.mcp_shown().inked, ["Claude"]);
    // In the screen's capture, as on the screen (5.8).
    common::chord(&mut bed.hp, &[common::KEY_LEFTSHIFT, KEY_PRINT]);
    let taken = bed.hp.dispatch_until(WAIT, |hp| hp.captures().0 >= 1)?;
    anyhow::ensure!(taken, "no capture");
    let file = bed
        .hp
        .captures()
        .1
        .ok_or_else(|| anyhow::anyhow!("no file"))?;
    let image = image::open(&file)?.to_rgba8();
    let captured = (-6..=6).any(|d| {
        let [r, g, b, _] = image.get_pixel(top.0 as u32, (top.1 + d) as u32).0;
        violet([r, g, b])
    });
    assert!(captured, "not in the capture");
    // Its next action: it fades, and goes.
    let focused = agent.tool(
        &mut bed.hp,
        "focus_window",
        json!({ "window": id, "intent": "Au premier plan" }),
    )?;
    assert_eq!(focused["isError"], false, "{focused}");
    violet_gone(&mut bed.hp, top)?;
    assert!(bed.hp.mcp_shown().inked.is_empty());
    // Drawn again, then `Esc`.
    draw(&mut agent, &mut bed.hp)?;
    assert!(Screen::of(&mut bed.hp)?.violet_near(top, (0, 1), 6));
    common::chord(&mut bed.hp, &[KEY_ESC]);
    violet_gone(&mut bed.hp, top)?;
    // Locking takes it at once, and nothing is drawn while locked.
    draw(&mut agent, &mut bed.hp)?;
    bed.hp.lock();
    assert!(bed.hp.mcp_shown().inked.is_empty());
    let locked = agent.tool(
        &mut bed.hp,
        "draw",
        json!({ "shape": "rectangle", "window": id, "intent": "Encadre le terminal" }),
    )?;
    assert_eq!(locked["isError"], true, "{locked}");
    assert!(text(&locked).contains("locked"), "{locked}");
    Ok(())
}

#[test]
fn drawing_and_dragging_are_refused_without_their_rights() -> anyhow::Result<()> {
    let mut bed = bed_with(false, BY_HAND)?;
    let (id, handle) = acted(&mut bed.hp, "acted", false)?;
    let mut agent = mcp(&bed.hp, "Plain")?;
    let drawn = agent.tool(
        &mut bed.hp,
        "draw",
        json!({ "shape": "ellipse", "window": id, "intent": "Entoure la fenêtre" }),
    )?;
    assert_eq!(drawn["isError"], true, "{drawn}");
    assert!(text(&drawn).contains("may not draw"), "{drawn}");
    // Nothing drawn; its row, its journal and one toast say so.
    let screen = Screen::of(&mut bed.hp)?;
    assert_eq!(screen.violet_anywhere(), 0, "drawn all the same");
    let shown = bed.hp.mcp_shown();
    let refused = shown
        .refused
        .ok_or_else(|| anyhow::anyhow!("no refusal toast"))?;
    assert_eq!(
        (refused.agent.as_str(), refused.tool.as_str()),
        ("Plain", "draw")
    );
    assert!(shown.agents.iter().any(|r| r.name == "Plain"
        && r.doing
            == hocus_link::McpDoing::Refused {
                tool: "draw".into()
            }));
    assert!(shown.journal.iter().any(|l| matches!(
        &l.said,
        hocus_link::McpSaid::Refused { tool, why: hocus_link::McpRefusal::NoDraw } if tool == "draw"
    )));
    // A drag without the click right: refused, nothing pressed.
    let dragged = agent.tool(
        &mut bed.hp,
        "drag",
        json!({ "window": id, "x": 40, "y": 150, "to_x": 360, "to_y": 150, "intent": "Glisse" }),
    )?;
    assert_eq!(dragged["isError"], true, "{dragged}");
    assert!(text(&dragged).contains("drag"), "{dragged}");
    let mut got = Vec::new();
    common::wait(&mut bed.hp, std::time::Duration::from_millis(300))?;
    seated(&handle, "agent-Plain", &mut got);
    assert!(
        !got.iter().any(|e| matches!(e, common::Seated::Press(_))),
        "{got:?}"
    );
    Ok(())
}

/// The drawing, its toast, the refusal's and a drag under way (#825),
/// dark, ×1, French, for the maintainer's eyes: `HOCUS_SHOTS=DIR cargo
/// nextest run -p hocus-compositor mcp::shots_drawn --run-ignored only`.
#[test]
#[ignore = "screenshots, on demand"]
fn shots_drawn() -> anyhow::Result<()> {
    use hocus_compositor::model::{Rect, WindowId};
    let Some(out) = std::env::var_os("HOCUS_SHOTS").map(PathBuf::from) else {
        eprintln!("HOCUS_SHOTS is not set: no shots");
        return Ok(());
    };
    let config = "[keyboard]\nlayouts = [\"us\"]\n\n[agents]\nshow-before-ms = 900\n\n\
                  [[agents.mcp]]\nname = \"Claude\"\naccess = \"act\"\ndraw = true\n\
                  apps = [\"acted*\"]\n\n[[agents.mcp]]\nname = \"Codex\"\naccess = \"act\"\n";
    let mut bed = bed_with(true, config)?;
    let browser = common::open(&mut bed.hp, "firefox", (760, 520)).map(|_| {
        bed.hp
            .windows()
            .iter()
            .find(|w| w.app_id.as_deref() == Some("firefox"))
            .map(|w| w.id.0)
            .unwrap_or_default()
    })?;
    let (files, _files_client) = acted(&mut bed.hp, "acted", false)?;
    bed.hp
        .place_window(WindowId(browser), Rect::new(120, 90, 760, 520));
    bed.hp
        .place_window(WindowId(files), Rect::new(1080, 420, 400, 300));
    common::at_rest(&mut bed.hp)?;
    let mut claude = mcp(&bed.hp, "Claude")?;
    // An ellipse round a part of the browser, then an arrow with « ici » to
    // the other window.
    let drawn = claude.tool(
        &mut bed.hp,
        "draw",
        json!({ "shape": "ellipse", "points": [[200, 240], [520, 290]],
                "intent": "Entoure le job qui échoue" }),
    )?;
    anyhow::ensure!(drawn["isError"] == false, "{drawn}");
    let asked = claude.send(
        "tools/call",
        json!({ "name": "draw", "arguments": {
            "shape": "arrow", "window": files, "label": "ici",
            "intent": "Montre où relancer"
        } }),
    )?;
    // Its hand half way.
    let shown = bed
        .hp
        .dispatch_until(WAIT, |hp| hp.mcp_shown().show.is_some())?;
    anyhow::ensure!(shown, "the arrow never showed first");
    common::wait(&mut bed.hp, std::time::Duration::from_millis(600))?;
    shoot_now(&mut bed.hp, &out, "draw-shown-before")?;
    let gone = bed
        .hp
        .dispatch_until(WAIT, |hp| hp.mcp_shown().show.is_none())?;
    anyhow::ensure!(gone, "never drawn");
    common::wait(&mut bed.hp, std::time::Duration::from_millis(250))?;
    shoot_now(&mut bed.hp, &out, "draw-half-way")?;
    claude.answer(&mut bed.hp, asked)?;
    common::wait(&mut bed.hp, std::time::Duration::from_millis(700))?;
    shoot(&mut bed.hp, &out, "draw-ellipse-arrow-ici")?;
    // The toast once the request settled.
    let toasted = bed.hp.dispatch_until(WAIT, |hp| {
        !hp.drawn_layers(hocus_link::MCP_TOAST_NAMESPACE).is_empty()
    })?;
    anyhow::ensure!(toasted, "no toast");
    common::wait(&mut bed.hp, std::time::Duration::from_millis(600))?;
    shoot(&mut bed.hp, &out, "draw-toast")?;
    // Codex may not draw: refused, its toast.
    let mut codex = mcp(&bed.hp, "Codex")?;
    codex.tool(
        &mut bed.hp,
        "draw",
        json!({ "shape": "ellipse", "window": browser, "intent": "Entoure le navigateur" }),
    )?;
    let refused = bed
        .hp
        .dispatch_until(WAIT, |hp| hp.mcp_shown().refused.is_some())?;
    anyhow::ensure!(refused, "no refusal toast");
    common::wait(&mut bed.hp, std::time::Duration::from_millis(900))?;
    shoot(&mut bed.hp, &out, "draw-refused-toast")?;
    // A drag under way, its button held.
    let asked = claude.send(
        "tools/call",
        json!({ "name": "drag", "arguments": {
            "window": files, "x": 30, "y": 40, "to_x": 370, "to_y": 260,
            "intent": "Range le log dans bugs"
        } }),
    )?;
    let shown = bed
        .hp
        .dispatch_until(WAIT, |hp| hp.mcp_shown().show.is_some())?;
    anyhow::ensure!(shown, "the drag never showed first");
    let pressed = bed
        .hp
        .dispatch_until(WAIT, |hp| hp.mcp_shown().show.is_none())?;
    anyhow::ensure!(pressed, "never pressed");
    common::wait(&mut bed.hp, std::time::Duration::from_millis(220))?;
    shoot_now(&mut bed.hp, &out, "drag-midway")?;
    claude.answer(&mut bed.hp, asked)?;
    Ok(())
}

// --- The bell (#923) ------------------------------------------------------------------

const BELL: &str = "[[agents.mcp]]\nname = \"Claude\"\naccess = \"act\"\nnotifications = true\n\n\
                    [[agents.mcp]]\nname = \"Looker\"\nnotifications = true\n\n\
                    [[agents.mcp]]\nname = \"Other\"\naccess = \"act\"\n";

impl Bed {
    /// Sends a notification of `app` that makes no bubble (low): new.
    fn notify(&mut self, app: &str, summary: &str) -> anyhow::Result<u32> {
        let address = self
            .bus
            .as_ref()
            .map(|(_, a)| a.clone())
            .unwrap_or_default();
        let low = zbus::OwnedVariant::try_from(zbus::Variant::U8(0))?;
        common::notify(&address, app, summary, "", vec![("urgency", low)])
    }

    /// Waits until the shell logged `what` after `mark` (the log's length).
    fn logged_since(&mut self, mark: usize, what: &str) -> anyhow::Result<()> {
        let log = self.log.clone();
        let done = self.hp.dispatch_until(WAIT, |_| {
            common::logged(&log)
                .get(mark..)
                .is_some_and(|new| new.contains(what))
        })?;
        anyhow::ensure!(
            done,
            "the shell did not log {what:?}:\n{}",
            common::logged(&log)
        );
        Ok(())
    }

    fn mark(&self) -> usize {
        common::logged(&self.log).len()
    }
}

/// The bell's notifications as `list_notifications` says them.
fn listed(result: &Value) -> Vec<Value> {
    result["structuredContent"]["notifications"]
        .as_array()
        .cloned()
        .unwrap_or_default()
}

#[test]
fn a_looking_agent_reads_and_searches_the_bell_but_may_not_pin() -> anyhow::Result<()> {
    let mut bed = bed_of(true, BELL, None, true)?;
    bed.logged_since(0, "the notifications are served")?;
    bed.notify("Courriel", "Facture d’octobre")?;
    bed.notify("Chat", "Camille dans #design")?;
    bed.logged_since(0, "the bell unread=2")?;
    let mut looker = mcp(&bed.hp, "Looker")?;
    let result = looker.tool(&mut bed.hp, "list_notifications", json!({}))?;
    assert_eq!(result["isError"], false, "{result}");
    let all = listed(&result);
    let said: Vec<(&str, &str)> = all
        .iter()
        .map(|n| {
            (
                n["app"].as_str().unwrap_or_default(),
                n["state"].as_str().unwrap_or_default(),
            )
        })
        .collect();
    assert_eq!(said, [("Chat", "new"), ("Courriel", "new")], "{result}");
    let mail = listed(&looker.tool(
        &mut bed.hp,
        "list_notifications",
        json!({ "app": "courriel" }),
    )?);
    assert_eq!(mail.len(), 1);
    // The journal, ignoring case and accents.
    let found = looker.tool(
        &mut bed.hp,
        "search_notifications",
        json!({ "text": "FACTURE d'octobre" }),
    )?;
    let found = listed(&found);
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0]["title"], "Facture d’octobre");
    assert_eq!(found[0]["state"], "new");
    // It only looks: no pin.
    let id = mail[0]["id"].clone();
    let refused = looker.tool(
        &mut bed.hp,
        "pin_notification",
        json!({ "id": id, "intent": "À payer" }),
    )?;
    assert_eq!(refused["isError"], true, "{refused}");
    assert!(text(&refused).contains("may only read"), "{refused}");
    // Its journal says how many it read, never what.
    let lines = bed.hp.mcp_shown().journal;
    assert!(
        lines
            .iter()
            .any(|l| l.said == hocus_link::McpSaid::ReadNotes { count: 2 }),
        "{lines:?}"
    );
    Ok(())
}

#[test]
fn an_acting_agent_pins_and_tidies_and_annuler_puts_them_back() -> anyhow::Result<()> {
    let mut bed = bed_of(true, BELL, None, true)?;
    bed.logged_since(0, "the notifications are served")?;
    bed.notify("Courriel", "Facture d’octobre")?;
    let hugo = bed.notify("Chat", "Hugo dans #dev")?;
    bed.notify("Chat", "Inès dans #général")?;
    bed.logged_since(0, "the bell unread=3")?;
    let mut claude = mcp(&bed.hp, "Claude")?;
    let chat = listed(&claude.tool(&mut bed.hp, "list_notifications", json!({ "app": "Chat" }))?);
    let id = chat
        .iter()
        .find(|n| n["title"] == "Hugo dans #dev")
        .map(|n| n["id"].clone())
        .ok_or_else(|| anyhow::anyhow!("no notification {hugo} listed: {chat:?}"))?;
    // Chat's tidied, then one of them pinned, one request: the badge drops
    // to Courriel's, then counts the pin.
    let mark = bed.mark();
    let tidy = claude.send(
        "tools/call",
        json!({ "name": "tidy_notifications", "arguments": { "app": "Chat", "intent": "#général : rien qui t'attende" } }),
    )?;
    let pin = claude.send(
        "tools/call",
        json!({ "name": "pin_notification", "arguments": { "id": id, "reason": "Il attend ta réponse", "intent": "Hugo attend" } }),
    )?;
    let tidied = claude.answer(&mut bed.hp, tidy)?["result"].clone();
    assert_eq!(tidied["isError"], false, "{tidied}");
    assert_eq!(tidied["structuredContent"]["tidied"], 2);
    let pinned = claude.answer(&mut bed.hp, pin)?["result"].clone();
    assert_eq!(pinned["isError"], false, "{pinned}");
    bed.logged_since(mark, "the bell unread=1")?;
    bed.logged_since(mark, "the bell unread=2")?;
    let now = listed(&claude.tool(&mut bed.hp, "list_notifications", json!({ "app": "Chat" }))?);
    let shown = now
        .iter()
        .find(|n| n["id"] == id)
        .cloned()
        .unwrap_or_default();
    assert_eq!(shown["state"], "new", "{now:?}");
    assert_eq!(shown["pinned"]["agent"], "Claude");
    assert_eq!(shown["pinned"]["reason"], "Il attend ta réponse");
    // The toast sums the request up; « Annuler » puts all back.
    let toasted = bed
        .hp
        .dispatch_until(WAIT, |hp| hp.mcp_shown().toast.is_some())?;
    anyhow::ensure!(toasted, "no toast");
    let toast = bed
        .hp
        .mcp_shown()
        .toast
        .ok_or_else(|| anyhow::anyhow!("no toast"))?;
    assert_eq!(
        (toast.summary.tidied, toast.summary.pinned),
        (2, 1),
        "{toast:?}"
    );
    assert_eq!(toast.summary.notes_app.as_deref(), Some("Chat"));
    assert!(toast.undo);
    let mark = bed.mark();
    let at = control_at(&mut bed, hocus_link::MCP_TOAST_NAMESPACE, "mcp-toast:Undo")?;
    common::click_on(&mut bed.hp, at, hocus_link::MCP_TOAST_NAMESPACE)?;
    bed.logged_since(mark, "an agent's pins or tidying undone asked=3 back=3")?;
    bed.logged_since(mark, "the bell unread=3")?;
    let back = listed(&claude.tool(&mut bed.hp, "list_notifications", json!({}))?);
    assert!(
        back.iter()
            .all(|n| n["state"] == "new" && n.get("pinned").is_none()),
        "{back:?}"
    );
    Ok(())
}

#[test]
fn without_the_right_every_tool_of_the_bell_is_refused() -> anyhow::Result<()> {
    let mut bed = bed_of(true, BELL, None, true)?;
    bed.logged_since(0, "the notifications are served")?;
    let mut other = mcp(&bed.hp, "Other")?;
    for (tool, args) in [
        ("list_notifications", json!({})),
        ("search_notifications", json!({ "text": "facture" })),
        (
            "tidy_notifications",
            json!({ "app": "Chat", "intent": "x" }),
        ),
    ] {
        let refused = other.tool(&mut bed.hp, tool, args)?;
        assert_eq!(refused["isError"], true, "{tool}: {refused}");
        assert!(
            text(&refused).contains("may not read nor sort the notifications"),
            "{tool}: {refused}"
        );
    }
    Ok(())
}

/// The pull request's screenshots of an agent sorting the bell (#923): its
/// tag and the bell ringed before it pins, then the toast with
/// « Annuler »: `HOCUS_SHOTS=DIR cargo nextest run -p hocus-compositor
/// mcp::shots_bell --run-ignored only`.
#[test]
#[ignore = "screenshots, on demand"]
fn shots_bell() -> anyhow::Result<()> {
    let Some(out) = std::env::var_os("HOCUS_SHOTS").map(PathBuf::from) else {
        eprintln!("HOCUS_SHOTS is not set: no shots");
        return Ok(());
    };
    let config = format!("[agents]\nshow-before-ms = 3000\n{BELL}");
    let mut bed = bed_of(true, &config, None, true)?;
    bed.logged_since(0, "the notifications are served")?;
    bed.notify("Courriel", "Relance : contrat à signer")?;
    bed.notify("Chat", "Inès dans #général")?;
    bed.notify("Chat", "Noah dans #général")?;
    bed.logged_since(0, "the bell unread=3")?;
    let mut claude = mcp(&bed.hp, "Claude")?;
    let mail = listed(&claude.tool(
        &mut bed.hp,
        "list_notifications",
        json!({ "app": "Courriel" }),
    )?);
    let asked = claude.send(
        "tools/call",
        json!({ "name": "pin_notification", "arguments": {
            "id": mail[0]["id"], "reason": "Signature attendue avant lundi",
            "intent": "épingle la relance du contrat"
        } }),
    )?;
    let tagged = bed.hp.dispatch_until(WAIT, |hp| {
        !hp.drawn_layers(hocus_link::MCP_TAG_NAMESPACE).is_empty()
    })?;
    anyhow::ensure!(tagged, "no tag");
    common::wait(&mut bed.hp, std::time::Duration::from_millis(600))?;
    shoot(&mut bed.hp, &out, "bell-agent-tag")?;
    claude.answer(&mut bed.hp, asked)?;
    // Each request its toast: the pin's, then the tidying's.
    for (name, tidy) in [
        ("bell-agent-toast-pin", false),
        ("bell-agent-toast-tidy", true),
    ] {
        if tidy {
            let asked = claude.send(
                "tools/call",
                json!({ "name": "tidy_notifications", "arguments": {
                    "app": "Chat", "intent": "#général : rien qui t’attende"
                } }),
            )?;
            claude.answer(&mut bed.hp, asked)?;
        }
        let toasted = bed.hp.dispatch_until(WAIT, |hp| {
            hp.mcp_shown()
                .toast
                .is_some_and(|t| (t.summary.tidied > 0) == tidy)
                && !hp.drawn_layers(hocus_link::MCP_TOAST_NAMESPACE).is_empty()
        })?;
        anyhow::ensure!(toasted, "no toast");
        common::wait(&mut bed.hp, std::time::Duration::from_millis(600))?;
        shoot(&mut bed.hp, &out, name)?;
    }
    Ok(())
}

/// #947, scenario 25: the screens linked (the default), `switch_desktop`
/// naming the first screen puts both on desktop 3, its answer listing
/// both; `list_desktops` says they are linked.
#[test]
fn linked_switch_desktop_switches_every_screen_and_says_so() -> anyhow::Result<()> {
    let mut bed = bed_in(false, CONFIG, None, false, &["1920x1080", "2560x1440"])?;
    let mut agent = mcp(&bed.hp, "Claude")?;
    let listed = agent.tool(&mut bed.hp, "list_desktops", json!({}))?;
    assert_eq!(listed["structuredContent"]["linked"], true, "{listed}");
    let result = agent.tool(
        &mut bed.hp,
        "switch_desktop",
        json!({ "desktop": 3, "output": "HEADLESS-1", "intent": "Montre le bureau 3" }),
    )?;
    assert_eq!(result["isError"], false, "{result}");
    let shown: Vec<usize> = bed.hp.strips().into_iter().map(|(_, _, c)| c).collect();
    assert_eq!(shown, [2, 2]);
    assert_eq!(
        result["structuredContent"]["screens"],
        json!([
            { "output": "HEADLESS-1", "desktop": 3 },
            { "output": "HEADLESS-2", "desktop": 3 },
        ]),
        "{result}"
    );
    Ok(())
}

// --- The user's tasks (#1015) ---------------------------------------------------------

const TASKS: &str = "[agents]\nshow-before-ms = 0\n\n\
                     [[agents.mcp]]\nname = \"Claude\"\naccess = \"act\"\ntasks = true\n\n\
                     [[agents.mcp]]\nname = \"Looker\"\ntasks = true\n\n\
                     [[agents.mcp]]\nname = \"Other\"\naccess = \"act\"\n\n\
                     [[agents.mcp]]\nname = \"Codex\"\naccess = \"act\"\ntasks = true\n";

const LOCAL: &str = r#"{"todo": [
    {"id": "a", "title": "Relire la spec", "due": null, "position": 0.0},
    {"id": "b", "title": "Payer le loyer", "due": null, "position": 1.0}
], "done": []}"#;

impl Bed {
    /// The local list's file, read.
    fn local(&self) -> anyhow::Result<Value> {
        let file = self._dir.path().join("state/hocuspanda/tasks.json");
        Ok(serde_json::from_str(&std::fs::read_to_string(file)?)?)
    }

    /// The titles of the local list's tasks to do, in its order.
    fn todo(&self) -> Vec<String> {
        todo_in(&self._dir.path().join("state/hocuspanda/tasks.json"))
    }
}

/// The titles of the tasks to do of the local list's `file`, in its order.
fn todo_in(file: &Path) -> Vec<String> {
    std::fs::read_to_string(file)
        .ok()
        .and_then(|t| serde_json::from_str::<Value>(&t).ok())
        .and_then(|l| l["todo"].as_array().cloned())
        .unwrap_or_default()
        .iter()
        .map(|t| t["title"].as_str().unwrap_or_default().to_owned())
        .collect()
}

/// Spec #1003 §11 T2: an agent without `tasks` gets `no-tasks` on every
/// tool; a `read` agent lists but cannot add; the 21st addition in an
/// hour is refused; the journal says counts, never a title.
#[test]
fn the_tasks_right_a_looking_agent_and_the_hours_additions() -> anyhow::Result<()> {
    let mut bed = bed_listing(true, TASKS, None, false, &["1920x1080"], Some(LOCAL))?;
    let mut other = mcp(&bed.hp, "Other")?;
    for (tool, args) in [
        ("list_tasks", json!({})),
        ("get_task", json!({ "id": "a" })),
        ("add_task", json!({ "title": "x", "intent": "x" })),
        ("tick_task", json!({ "id": "a", "intent": "x" })),
        ("untick_task", json!({ "id": "a", "intent": "x" })),
        (
            "move_task",
            json!({ "id": "a", "at": "bottom", "intent": "x" }),
        ),
        (
            "edit_task",
            json!({ "id": "a", "title": "y", "intent": "x" }),
        ),
        (
            "note_task",
            json!({ "id": "a", "text": "y", "intent": "x" }),
        ),
    ] {
        let refused = other.tool(&mut bed.hp, tool, args)?;
        assert_eq!(refused["isError"], true, "{tool}: {refused}");
        assert!(
            text(&refused).contains("may not read nor change the user's tasks"),
            "{tool}: {refused}"
        );
    }
    let mut looker = mcp(&bed.hp, "Looker")?;
    let listed = looker.tool(&mut bed.hp, "list_tasks", json!({}))?;
    assert_eq!(listed["isError"], false, "{listed}");
    let titles: Vec<&str> = listed["structuredContent"]["tasks"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|t| t["title"].as_str().unwrap_or_default())
        .collect();
    assert_eq!(titles, ["Relire la spec", "Payer le loyer"]);
    assert_eq!(listed["structuredContent"]["tasks"][1]["position"], 2);
    let refused = looker.tool(
        &mut bed.hp,
        "add_task",
        json!({ "title": "x", "intent": "x" }),
    )?;
    assert_eq!(refused["isError"], true, "{refused}");
    assert_eq!(bed.todo().len(), 2, "nothing added");
    // Twenty additions an hour, then refused.
    let mut claude = mcp(&bed.hp, "Claude")?;
    for n in 1..=20 {
        let added = claude.tool(
            &mut bed.hp,
            "add_task",
            json!({ "title": format!("Secret {n}"), "project": "", "intent": "Noter" }),
        )?;
        assert_eq!(added["isError"], false, "{n}: {added}");
    }
    let todo = bed.todo();
    assert_eq!(todo.len(), 22);
    assert_eq!(
        todo[..2],
        ["Relire la spec", "Payer le loyer"],
        "added at the bottom"
    );
    let refused = claude.tool(
        &mut bed.hp,
        "add_task",
        json!({ "title": "Secret 21", "intent": "Noter" }),
    )?;
    assert_eq!(refused["isError"], true, "{refused}");
    assert!(text(&refused).contains("20 tasks"), "{refused}");
    assert_eq!(bed.todo().len(), 22);
    // The journal: how many, never what.
    let journal = claude.tool(&mut bed.hp, "journal", json!({}))?;
    let said = journal.to_string();
    assert!(said.contains("1 tasks"), "{said}");
    assert!(!said.contains("Secret"), "a title in the journal: {said}");
    let lines = bed.hp.mcp_shown().journal;
    assert!(
        lines
            .iter()
            .any(|l| l.said == hocus_link::McpSaid::ReadTasks { count: 2 }),
        "{lines:?}"
    );
    Ok(())
}

/// Spec #1003 §11 T2: `add_task` from an agent on hocus-site's desktop
/// adds at the bottom with the label; the group and the line are ringed
/// first; the toast says it; « Annuler » removes the card.
#[test]
fn an_agents_task_lands_at_the_bottom_with_its_desktops_project_and_goes_with_annuler()
-> anyhow::Result<()> {
    let config = TASKS.replace("show-before-ms = 0", "show-before-ms = 600");
    let mut bed = bed_listing(true, &config, None, false, &["1920x1080"], Some(LOCAL))?;
    // The window the agent runs in: this test's own, on hocus-site's
    // desktop.
    common::open(&mut bed.hp, "foot", (640, 400))?;
    let folder = bed._dir.path().join("hocus-site");
    common::make_project(&mut bed.hp, &folder, "hocus-site")?;
    let mut claude = mcp(&bed.hp, "Claude")?;
    let id = claude.send(
        "tools/call",
        json!({ "name": "add_task", "arguments": {
            "title": "Test givre flaky sur la CI", "intent": "Noter le test qui flanche"
        } }),
    )?;
    // Ringed first: the bar's tasks, the tag over the screen.
    let ringed = bed.hp.dispatch_until(WAIT, |hp| {
        hp.mcp_shown()
            .show
            .is_some_and(|s| matches!(s.at, hocus_link::McpAt::Tasks { .. }))
    })?;
    anyhow::ensure!(ringed, "the tasks were not ringed first");
    assert_eq!(bed.todo().len(), 2, "shown before it is done");
    let added = claude.answer(&mut bed.hp, id)?["result"].clone();
    assert_eq!(added["isError"], false, "{added}");
    let task = &added["structuredContent"]["task"];
    assert_eq!(task["position"], 3, "{added}");
    assert_eq!(task["project"], "hocus-site", "{added}");
    let local = bed.local()?;
    let last = &local["todo"][2];
    assert_eq!(last["title"], "Test givre flaky sur la CI", "{local}");
    assert!(
        last.to_string().contains("hocus-site"),
        "its label: {local}"
    );
    // The toast says it, then « Annuler » takes the card away.
    let toasted = bed.hp.dispatch_until(WAIT, |hp| {
        hp.mcp_shown().toast.is_some_and(|t| {
            t.summary.tasks_added == 1 && t.summary.tasks_project.as_deref() == Some("hocus-site")
        })
    })?;
    anyhow::ensure!(toasted, "no toast: {:?}", bed.hp.mcp_shown().toast);
    let at = control_at(&mut bed, hocus_link::MCP_TOAST_NAMESPACE, "mcp-toast:Undo")?;
    common::click_on(&mut bed.hp, at, hocus_link::MCP_TOAST_NAMESPACE)?;
    let dir = bed._dir.path().join("state/hocuspanda/tasks.json");
    let gone = bed.hp.dispatch_until(WAIT, |_| {
        std::fs::read_to_string(&dir).is_ok_and(|t| !t.contains("Test givre"))
    })?;
    anyhow::ensure!(gone, "not taken away: {}", bed.local()?);
    assert_eq!(bed.todo(), ["Relire la spec", "Payer le loyer"]);
    Ok(())
}

/// Spec #1003 §6.3: an agent's change waits while the user holds the
/// tasks, a task's menu open or a title being renamed, as during a drag
/// (the user wins); it is done once they let go.
#[test]
fn an_agents_change_waits_while_a_tasks_menu_or_its_rename_is_open() -> anyhow::Result<()> {
    const BTN_RIGHT: u32 = 0x111;
    const KEY_ENTER: u32 = 28;
    let mut bed = bed_listing(true, TASKS, None, false, &["1920x1080"], Some(LOCAL))?;
    let log = bed.log.clone();
    let logged = |hp: &mut Headless, from: usize, what: &str| -> anyhow::Result<()> {
        let seen = hp.dispatch_until(WAIT, |_| {
            crate::tasks::plain(&log)
                .get(from..)
                .is_some_and(|l| l.contains(what))
        })?;
        anyhow::ensure!(seen, "never logged: {what}");
        Ok(())
    };
    // A right click on the bar's first task: its menu, in the popover.
    let found = bed.hp.dispatch_until(WAIT, |_| {
        crate::tasks::logged_item(&crate::tasks::plain(&log), "Task(0)").is_some()
    })?;
    anyhow::ensure!(found, "no task in the bar");
    let (x, y) =
        crate::tasks::logged_item(&crate::tasks::plain(&log), "Task(0)").unwrap_or_default();
    let right = f64::from(bed.hp.outputs()[0].1.width) - 8.0;
    let from = crate::tasks::plain(&log).len();
    common::over(
        &mut bed.hp,
        (right + x, 8.0 + y),
        hocus_link::TASKS_NAMESPACE,
    )?;
    bed.hp.button(BTN_RIGHT, true);
    bed.hp.button(BTN_RIGHT, false);
    logged(&mut bed.hp, from, "a task's menu opens")?;
    // The agent ticks a task meanwhile: it waits.
    let mut claude = mcp(&bed.hp, "Claude")?;
    let id = claude.send(
        "tools/call",
        json!({ "name": "tick_task", "arguments": { "id": "b", "intent": "Cocher le loyer" } }),
    )?;
    common::wait(&mut bed.hp, std::time::Duration::from_millis(1500))?;
    assert_eq!(bed.todo().len(), 2, "done under the open menu");
    // "Renommer": the title in its field; it still waits.
    let from = crate::tasks::plain(&log).len();
    for key in [common::KEY_DOWN, KEY_ENTER] {
        bed.hp.key(key, true);
        bed.hp.key(key, false);
    }
    logged(&mut bed.hp, from, "a task is renamed in its line")?;
    common::wait(&mut bed.hp, std::time::Duration::from_millis(1500))?;
    assert_eq!(bed.todo().len(), 2, "done under the rename");
    // Let go (`Esc` puts the title back): done.
    bed.hp.key(KEY_ESC, true);
    bed.hp.key(KEY_ESC, false);
    let ticked = claude.answer(&mut bed.hp, id)?["result"].clone();
    assert_eq!(ticked["isError"], false, "{ticked}");
    // Answered once ticked as the user ticks; the list's file follows on
    // the day's thread, not before the answer (#1027).
    let file = bed._dir.path().join("state/hocuspanda/tasks.json");
    let written = bed
        .hp
        .dispatch_until(WAIT, |_| todo_in(&file) == ["Relire la spec"])?;
    anyhow::ensure!(written, "not ticked: {:?}", bed.todo());
    Ok(())
}

/// Spec #1003 §11 T3: `claim_task` by a second agent on a held task is
/// refused, naming the first; the first lets it go, the second takes it;
/// the link is kept in the state's `task-agents.json`.
#[test]
fn a_second_claim_on_a_held_task_is_refused_naming_the_first() -> anyhow::Result<()> {
    let mut bed = bed_listing(true, TASKS, None, false, &["1920x1080"], Some(LOCAL))?;
    let mut claude = mcp(&bed.hp, "Claude")?;
    let mut codex = mcp(&bed.hp, "Codex")?;
    let claimed = claude.tool(
        &mut bed.hp,
        "claim_task",
        json!({ "id": "a", "intent": "Je relis la spec" }),
    )?;
    assert_eq!(claimed["isError"], false, "{claimed}");
    assert_eq!(
        bed.hp.task_agents(),
        [("a".to_owned(), "Claude".to_owned())]
    );
    let refused = codex.tool(
        &mut bed.hp,
        "claim_task",
        json!({ "id": "a", "intent": "Je la prends" }),
    )?;
    assert_eq!(refused["isError"], true, "{refused}");
    assert!(
        text(&refused).contains("held by another agent: Claude"),
        "{refused}"
    );
    let not_its = codex.tool(
        &mut bed.hp,
        "release_task",
        json!({ "id": "a", "intent": "Je la laisse" }),
    )?;
    assert_eq!(not_its["isError"], true, "{not_its}");
    let file = bed._dir.path().join("state/hocuspanda/task-agents.json");
    let kept = bed.hp.dispatch_until(WAIT, |_| {
        std::fs::read_to_string(&file).is_ok_and(|t| t.contains("\"Claude\""))
    })?;
    anyhow::ensure!(kept, "the link is not kept");
    let released = claude.tool(
        &mut bed.hp,
        "release_task",
        json!({ "id": "a", "intent": "Je la laisse" }),
    )?;
    assert_eq!(released["isError"], false, "{released}");
    let taken = codex.tool(
        &mut bed.hp,
        "claim_task",
        json!({ "id": "a", "intent": "Je la prends" }),
    )?;
    assert_eq!(taken["isError"], false, "{taken}");
    assert_eq!(bed.hp.task_agents(), [("a".to_owned(), "Codex".to_owned())]);
    // An unknown task is refused, nothing linked.
    let none = claude.tool(
        &mut bed.hp,
        "claim_task",
        json!({ "id": "zz", "intent": "x" }),
    )?;
    assert_eq!(none["isError"], true, "{none}");
    assert_eq!(bed.hp.task_agents().len(), 1);
    Ok(())
}

/// The titles of the tasks `list_tasks` answered.
fn listed_titles(listed: &Value) -> Vec<String> {
    listed["structuredContent"]["tasks"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|t| t["title"].as_str().unwrap_or_default().to_owned())
        .collect()
}

/// #1016: a claim moves the task to "En cours" (the local list's
/// "doing"), where `list_tasks column=doing` finds it; released, it is
/// back where it was.
#[test]
fn a_claim_moves_the_task_to_en_cours_and_a_release_puts_it_back() -> anyhow::Result<()> {
    let mut bed = bed_listing(true, TASKS, None, false, &["1920x1080"], Some(LOCAL))?;
    let mut claude = mcp(&bed.hp, "Claude")?;
    let file = bed._dir.path().join("state/hocuspanda/tasks.json");
    let doing = |file: &Path| -> Vec<String> {
        std::fs::read_to_string(file)
            .ok()
            .and_then(|t| serde_json::from_str::<Value>(&t).ok())
            .and_then(|l| l["doing"].as_array().cloned())
            .unwrap_or_default()
            .iter()
            .map(|t| t["title"].as_str().unwrap_or_default().to_owned())
            .collect()
    };
    let claimed = claude.tool(
        &mut bed.hp,
        "claim_task",
        json!({ "id": "b", "intent": "Je paie" }),
    )?;
    assert_eq!(claimed["isError"], false, "{claimed}");
    let moved = bed
        .hp
        .dispatch_until(WAIT, |_| doing(&file) == ["Payer le loyer"])?;
    anyhow::ensure!(moved, "not in \"doing\": {:?}", bed.local()?);
    assert_eq!(bed.todo(), ["Relire la spec"]);
    // Read as the bar shows them: "En cours" first, then the rest.
    let until = std::time::Instant::now() + WAIT;
    let listed = loop {
        let listed = claude.tool(&mut bed.hp, "list_tasks", json!({ "column": "doing" }))?;
        if listed_titles(&listed) == ["Payer le loyer"] || std::time::Instant::now() > until {
            break listed;
        }
        bed.hp
            .dispatch_until(std::time::Duration::from_millis(100), |_| false)?;
    };
    assert_eq!(listed_titles(&listed), ["Payer le loyer"], "{listed}");
    let todo = claude.tool(&mut bed.hp, "list_tasks", json!({}))?;
    assert_eq!(listed_titles(&todo), ["Relire la spec"], "{todo}");
    let released = claude.tool(
        &mut bed.hp,
        "release_task",
        json!({ "id": "b", "intent": "Je la laisse" }),
    )?;
    assert_eq!(released["isError"], false, "{released}");
    let back = bed.hp.dispatch_until(WAIT, |_| {
        doing(&file).is_empty() && todo_in(&file).len() == 2
    })?;
    anyhow::ensure!(back, "not back: {:?}", bed.local()?);
    assert_eq!(bed.todo(), ["Relire la spec", "Payer le loyer"]);
    Ok(())
}

/// Spec #1003 §6 7: « Annuler » on a claim's toast releases the task.
#[test]
fn undoing_a_claim_releases_the_task() -> anyhow::Result<()> {
    let mut bed = bed_listing(true, TASKS, None, false, &["1920x1080"], Some(LOCAL))?;
    let mut claude = mcp(&bed.hp, "Claude")?;
    let claimed = claude.tool(
        &mut bed.hp,
        "claim_task",
        json!({ "id": "a", "intent": "Je relis la spec" }),
    )?;
    assert_eq!(claimed["isError"], false, "{claimed}");
    assert_eq!(
        bed.hp.task_agents(),
        [("a".to_owned(), "Claude".to_owned())]
    );
    let toasted = bed
        .hp
        .dispatch_until(WAIT, |hp| hp.mcp_shown().toast.is_some())?;
    anyhow::ensure!(toasted, "no toast");
    let toast = bed
        .hp
        .mcp_shown()
        .toast
        .ok_or_else(|| anyhow::anyhow!("no toast"))?;
    assert!(toast.undo, "{toast:?}");
    let at = control_at(&mut bed, hocus_link::MCP_TOAST_NAMESPACE, "mcp-toast:Undo")?;
    common::click_on(&mut bed.hp, at, hocus_link::MCP_TOAST_NAMESPACE)?;
    let released = bed
        .hp
        .dispatch_until(WAIT, |hp| hp.task_agents().is_empty())?;
    anyhow::ensure!(released, "still held: {:?}", bed.hp.task_agents());
    let file = bed._dir.path().join("state/hocuspanda/task-agents.json");
    let kept = bed.hp.dispatch_until(WAIT, |_| {
        std::fs::read_to_string(&file).is_ok_and(|t| !t.contains("\"Claude\""))
    })?;
    anyhow::ensure!(kept, "the release is not kept");
    Ok(())
}

/// Spec #1003 §11 T3: `note_task` writes a line under the agent's name,
/// kept with the task (the local list's file), read back by `get_task`
/// and `list_tasks`; its toast says it cannot be undone. A `read` agent
/// cannot note; an unknown task or an empty note is refused.
#[test]
fn a_note_is_kept_under_the_agents_name_and_read_back() -> anyhow::Result<()> {
    let mut bed = bed_listing(true, TASKS, None, false, &["1920x1080"], Some(LOCAL))?;
    let mut claude = mcp(&bed.hp, "Claude")?;
    let noted = claude.tool(
        &mut bed.hp,
        "note_task",
        json!({ "id": "a", "text": "PR #1022 ouverte,\n tests verts", "intent": "Je note où j'en suis" }),
    )?;
    assert_eq!(noted["isError"], false, "{noted}");
    let said = "Claude · PR #1022 ouverte, tests verts";
    assert_eq!(noted["structuredContent"]["note"]["text"], said, "{noted}");
    assert!(
        noted["structuredContent"]["note"]["at"].is_string(),
        "{noted}"
    );
    let file = bed._dir.path().join("state/hocuspanda/tasks.json");
    let note_of = |file: &Path| {
        std::fs::read_to_string(file)
            .ok()
            .and_then(|t| serde_json::from_str::<Value>(&t).ok())
            .map(|l| l["todo"][0]["notes"][0]["text"].clone())
            .unwrap_or_default()
    };
    let kept = bed.hp.dispatch_until(WAIT, |_| note_of(&file) == said)?;
    anyhow::ensure!(kept, "not kept: {:?}", bed.local()?);
    // The toast: one task noted, nothing to undo.
    let toasted = bed
        .hp
        .dispatch_until(WAIT, |hp| hp.mcp_shown().toast.is_some())?;
    anyhow::ensure!(toasted, "no toast");
    let toast = bed
        .hp
        .mcp_shown()
        .toast
        .ok_or_else(|| anyhow::anyhow!("gone"))?;
    assert_eq!(toast.summary.tasks_noted, 1);
    assert_eq!(toast.summary.task_title.as_deref(), Some("Relire la spec"));
    assert!(!toast.undo);
    // Read back, once the day's snapshot has it.
    let until = std::time::Instant::now() + WAIT;
    let read = loop {
        let read = claude.tool(&mut bed.hp, "get_task", json!({ "id": "a" }))?;
        if read["structuredContent"]["task"]["notes"][0]["text"] == said
            || std::time::Instant::now() > until
        {
            break read;
        }
        bed.hp.dispatch(std::time::Duration::from_millis(50))?;
    };
    assert_eq!(
        read["structuredContent"]["task"]["notes"][0]["text"], said,
        "{read}"
    );
    let listed = claude.tool(&mut bed.hp, "list_tasks", json!({}))?;
    assert_eq!(
        listed["structuredContent"]["tasks"][0]["note"]["text"], said,
        "{listed}"
    );
    assert!(
        listed["structuredContent"]["tasks"][1]["note"].is_null(),
        "{listed}"
    );
    // A looking agent reads but does not note; nor is a task that is not.
    let mut looker = mcp(&bed.hp, "Looker")?;
    let refused = looker.tool(
        &mut bed.hp,
        "note_task",
        json!({ "id": "a", "text": "x", "intent": "x" }),
    )?;
    assert_eq!(refused["isError"], true, "{refused}");
    for args in [
        json!({ "id": "zz", "text": "x", "intent": "x" }),
        json!({ "id": "a", "text": "  ", "intent": "x" }),
    ] {
        let refused = claude.tool(&mut bed.hp, "note_task", args)?;
        assert_eq!(refused["isError"], true, "{refused}");
    }
    let notes = bed.local()?["todo"][0]["notes"].clone();
    assert_eq!(notes.as_array().map(Vec::len), Some(1), "{notes}");
    Ok(())
}
