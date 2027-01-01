//! Windows on screen, headless (docs/design/windows.md §4–§10): snapping by
//! the keys and by dragging, resizing from the frame, a snapped pair's
//! shared edge resizing one and its handle both, fullscreen and back, minimising, menus that grab
//! the keyboard, a window opened in the background pulsing once, and no
//! frame drawn once nothing moves; the gap between windows changed in the
//! file placing the snapped ones again.

use crate::common;

use std::time::Duration;

use anyhow::Context;

use common::{
    BTN_LEFT, ClientHandle, Command, Event, KEY_DOWN, KEY_F4, KEY_LEFT, KEY_LEFTALT, KEY_LEFTMETA,
    KEY_LEFTSHIFT, KEY_Q, KEY_RIGHT, KEY_UP, Pointed, Shows, WAIT, chord, compositor, open,
    open_showing, open_with, rect_of, wait, wait_for_rect,
};
use hocus_compositor::{
    Config, Headless, HeadlessConfig, RendererChoice,
    model::{DEFAULT_GAP as GAP, Mode, Rect, WindowId, Zone},
};
use smithay::input::pointer::CursorIcon;

/// The work area of the headless 1920×1080 output: 8 px in, and the full
/// bar's place kept on the right.
const AREA: Rect = Rect::new(8, 8, 1700, 1064);

#[test]
fn the_keys_snap_to_halves_quarters_maximise_restore_and_minimise() -> anyhow::Result<()> {
    let mut hp = compositor()?;
    let floating = open(&mut hp, "test.keys", (400, 300))?;
    chord(&mut hp, &[KEY_LEFTMETA, KEY_LEFT]);
    wait_for_rect(&mut hp, "test.keys", Zone::Left.rect(AREA, GAP))?;
    // Again: the other side.
    chord(&mut hp, &[KEY_LEFTMETA, KEY_LEFT]);
    wait_for_rect(&mut hp, "test.keys", Zone::Right.rect(AREA, GAP))?;
    // A quarter keeps the side it is on.
    chord(&mut hp, &[KEY_LEFTMETA, KEY_LEFTSHIFT, KEY_UP]);
    wait_for_rect(&mut hp, "test.keys", Zone::TopRight.rect(AREA, GAP))?;
    chord(&mut hp, &[KEY_LEFTMETA, KEY_LEFTSHIFT, KEY_LEFT]);
    wait_for_rect(&mut hp, "test.keys", Zone::TopLeft.rect(AREA, GAP))?;
    chord(&mut hp, &[KEY_LEFTMETA, KEY_UP]);
    wait_for_rect(&mut hp, "test.keys", AREA)?;
    // Restored where it floated, then minimised.
    chord(&mut hp, &[KEY_LEFTMETA, KEY_DOWN]);
    wait_for_rect(&mut hp, "test.keys", floating)?;
    chord(&mut hp, &[KEY_LEFTMETA, KEY_DOWN]);
    assert_eq!(hp.minimized(), 1);
    assert!(rect_of(&hp, "test.keys").is_none(), "not shown");
    Ok(())
}

#[test]
fn dragging_to_an_edge_snaps_once_the_preview_shows() -> anyhow::Result<()> {
    let mut hp = compositor()?;
    let start = open(&mut hp, "test.drag", (400, 300))?;
    let (x, y) = (f64::from(start.x + 200), f64::from(start.y + 150));
    // Across the left edge and back, quickly: nothing.
    hp.pointer_move(x, y);
    hp.key(KEY_LEFTALT, true);
    hp.button(BTN_LEFT, true);
    hp.pointer_move(1.0, y);
    hp.pointer_move(x, y);
    hp.button(BTN_LEFT, false);
    wait(&mut hp, Duration::from_millis(250))?;
    assert_eq!(rect_of(&hp, "test.drag"), Some(start));
    // Held at the edge past 80 ms: the left half.
    hp.button(BTN_LEFT, true);
    hp.pointer_move(1.0, y);
    wait(&mut hp, Duration::from_millis(120))?;
    hp.button(BTN_LEFT, false);
    hp.key(KEY_LEFTALT, false);
    wait_for_rect(&mut hp, "test.drag", Zone::Left.rect(AREA, GAP))?;
    let id = hp.windows()[0].id;
    assert_eq!(hp.mode(id), Mode::Snapped(Zone::Left));
    // A top corner: a quarter.
    hp.key(KEY_LEFTALT, true);
    hp.pointer_move(400.0, 500.0);
    hp.button(BTN_LEFT, true);
    // Pulled away, it floats again at its size, under the pointer.
    hp.pointer_move(420.0, 520.0);
    // Held at 392 of its 846 px across and 492 of its 1064 px down.
    wait_for_rect(&mut hp, "test.drag", Rect::new(235, 381, 400, 300))?;
    hp.pointer_move(1700.0, 2.0);
    wait(&mut hp, Duration::from_millis(120))?;
    hp.button(BTN_LEFT, false);
    hp.key(KEY_LEFTALT, false);
    wait_for_rect(&mut hp, "test.drag", Zone::TopRight.rect(AREA, GAP))?;
    Ok(())
}

#[test]
fn the_frame_resizes_from_a_corner_and_an_edge() -> anyhow::Result<()> {
    let mut hp = compositor()?;
    let start = open(&mut hp, "test.resize", (400, 300))?;
    // The band outside the bottom-right corner.
    let (x, y) = (f64::from(start.right() + 3), f64::from(start.bottom() + 3));
    hp.pointer_move(x, y);
    hp.button(BTN_LEFT, true);
    hp.pointer_move(x + 50.0, y + 40.0);
    hp.button(BTN_LEFT, false);
    let grown = Rect::new(start.x, start.y, 450, 340);
    wait_for_rect(&mut hp, "test.resize", grown)?;
    // The left edge: the right one stays.
    let (x, y) = (f64::from(grown.x - 4), f64::from(grown.y + 100));
    hp.pointer_move(x, y);
    hp.button(BTN_LEFT, true);
    hp.pointer_move(x + 30.0, y);
    hp.button(BTN_LEFT, false);
    wait_for_rect(
        &mut hp,
        "test.resize",
        Rect::new(grown.x + 30, grown.y, 420, 340),
    )?;
    Ok(())
}

/// Two windows snapped left and right.
fn snapped_pair(hp: &mut hocus_compositor::Headless) -> anyhow::Result<(WindowId, WindowId)> {
    open(hp, "test.left", (400, 300))?;
    chord(hp, &[KEY_LEFTMETA, KEY_LEFT]);
    wait_for_rect(hp, "test.left", Zone::Left.rect(AREA, GAP))?;
    open(hp, "test.right", (400, 300))?;
    chord(hp, &[KEY_LEFTMETA, KEY_RIGHT]);
    wait_for_rect(hp, "test.right", Zone::Right.rect(AREA, GAP))?;
    let id = |app: &str| {
        hp.windows()
            .into_iter()
            .find(|w| w.app_id.as_deref() == Some(app))
            .map(|w| w.id)
    };
    Ok((
        id("test.left").expect("left"),
        id("test.right").expect("right"),
    ))
}

/// The middle of the gap between the left and right halves.
fn seam_centre() -> (f64, f64) {
    let left = Zone::Left.rect(AREA, GAP);
    (
        f64::from(left.right() + GAP / 2),
        f64::from(left.y) + f64::from(left.height) / 2.0,
    )
}

#[test]
fn the_shared_edge_resizes_only_the_window_grabbed_which_floats() -> anyhow::Result<()> {
    let mut hp = compositor()?;
    let (left_id, right_id) = snapped_pair(&mut hp)?;
    // In the gap, nearer the left window, away from the handle: its edge.
    let (cx, _) = seam_centre();
    let (x, y) = (cx - 3.0, 300.0);
    hp.pointer_move(x, y);
    assert_eq!(hp.state().pointer.frame_cursor, Some(CursorIcon::EwResize));
    hp.button(BTN_LEFT, true);
    hp.pointer_move(x + 100.0, y);
    hp.button(BTN_LEFT, false);
    let left = Zone::Left.rect(AREA, GAP);
    wait_for_rect(
        &mut hp,
        "test.left",
        Rect::new(left.x, left.y, left.width + 100, left.height),
    )?;
    assert_eq!(hp.mode(left_id), Mode::Floating, "it left its zone");
    assert_eq!(
        rect_of(&hp, "test.right"),
        Some(Zone::Right.rect(AREA, GAP))
    );
    assert_eq!(
        hp.mode(right_id),
        Mode::Snapped(Zone::Right),
        "the other stays"
    );
    Ok(())
}

#[test]
fn a_half_alone_resized_by_its_edge_floats() -> anyhow::Result<()> {
    let mut hp = compositor()?;
    // Its inner edge, with no window across it: no seam there.
    open(&mut hp, "test.half", (400, 300))?;
    chord(&mut hp, &[KEY_LEFTMETA, KEY_LEFT]);
    let left = Zone::Left.rect(AREA, GAP);
    wait_for_rect(&mut hp, "test.half", left)?;
    let id = hp.windows()[0].id;
    let (x, y) = (f64::from(left.right() + 3), 300.0);
    hp.pointer_move(x, y);
    hp.button(BTN_LEFT, true);
    hp.pointer_move(x - 100.0, y);
    hp.button(BTN_LEFT, false);
    wait_for_rect(
        &mut hp,
        "test.half",
        Rect::new(left.x, left.y, left.width - 100, left.height),
    )?;
    assert_eq!(hp.mode(id), Mode::Floating, "it left its zone");
    Ok(())
}

#[test]
fn a_snapped_window_resized_by_an_outer_edge_floats_and_its_pair_stays() -> anyhow::Result<()> {
    let mut hp = compositor()?;
    let (left_id, right_id) = snapped_pair(&mut hp)?;
    // The left half's bottom edge.
    let left = Zone::Left.rect(AREA, GAP);
    let (x, y) = (300.0, f64::from(left.bottom() + 3));
    hp.pointer_move(x, y);
    assert_eq!(hp.state().pointer.frame_cursor, Some(CursorIcon::NsResize));
    hp.button(BTN_LEFT, true);
    hp.pointer_move(x, y - 100.0);
    hp.button(BTN_LEFT, false);
    wait_for_rect(
        &mut hp,
        "test.left",
        Rect::new(left.x, left.y, left.width, left.height - 100),
    )?;
    assert_eq!(hp.mode(left_id), Mode::Floating, "it left its zone");
    assert_eq!(
        rect_of(&hp, "test.right"),
        Some(Zone::Right.rect(AREA, GAP))
    );
    assert_eq!(hp.mode(right_id), Mode::Snapped(Zone::Right));

    // A quarter, by its outer corner.
    hp.pointer_move(1300.0, 500.0);
    hp.button(BTN_LEFT, true);
    hp.button(BTN_LEFT, false);
    chord(&mut hp, &[KEY_LEFTMETA, KEY_LEFTSHIFT, KEY_UP]);
    let quarter = Zone::TopRight.rect(AREA, GAP);
    wait_for_rect(&mut hp, "test.right", quarter)?;
    let (x, y) = (f64::from(quarter.right() + 3), f64::from(quarter.y - 3));
    hp.pointer_move(x, y);
    hp.button(BTN_LEFT, true);
    hp.pointer_move(x - 50.0, y + 40.0);
    hp.button(BTN_LEFT, false);
    wait_for_rect(
        &mut hp,
        "test.right",
        Rect::new(
            quarter.x,
            quarter.y + 40,
            quarter.width - 50,
            quarter.height - 40,
        ),
    )?;
    assert_eq!(hp.mode(right_id), Mode::Floating, "it left its zone");
    Ok(())
}

#[test]
fn the_seams_handle_resizes_both_windows() -> anyhow::Result<()> {
    let mut hp = compositor()?;
    let (left_id, right_id) = snapped_pair(&mut hp)?;
    // A few pixels off the pill still take it.
    let (x, y) = seam_centre();
    let (x, y) = (x + 5.0, y + 20.0);
    hp.pointer_move(x, y);
    assert_eq!(hp.state().pointer.frame_cursor, Some(CursorIcon::EwResize));
    hp.button(BTN_LEFT, true);
    hp.pointer_move(x + 100.0, y);
    hp.button(BTN_LEFT, false);
    let left = Zone::Left.rect(AREA, GAP);
    let wider = Rect::new(left.x, left.y, left.width + 100, left.height);
    wait_for_rect(&mut hp, "test.left", wider)?;
    let right = Zone::Right.rect(AREA, GAP);
    wait_for_rect(
        &mut hp,
        "test.right",
        Rect::new(
            wider.right() + GAP,
            right.y,
            right.right() - wider.right() - GAP,
            right.height,
        ),
    )?;
    assert_eq!(hp.mode(left_id), Mode::Snapped(Zone::Left));
    assert_eq!(hp.mode(right_id), Mode::Snapped(Zone::Right));
    Ok(())
}

#[test]
fn the_handle_shows_near_a_snapped_pairs_seam_only_and_then_rests() -> anyhow::Result<()> {
    let mut hp = compositor()?;
    // One snapped window alone: no seam, no handle, its own edge.
    open(&mut hp, "test.left", (400, 300))?;
    chord(&mut hp, &[KEY_LEFTMETA, KEY_LEFT]);
    wait_for_rect(&mut hp, "test.left", Zone::Left.rect(AREA, GAP))?;
    let (x, y) = seam_centre();
    hp.pointer_move(x, y);
    assert!(hp.state().snap.seam_handle.is_none(), "no pair, no handle");
    // With its pair: near the seam, anywhere along it, the handle shows.
    open(&mut hp, "test.right", (400, 300))?;
    chord(&mut hp, &[KEY_LEFTMETA, KEY_RIGHT]);
    wait_for_rect(&mut hp, "test.right", Zone::Right.rect(AREA, GAP))?;
    hp.pointer_move(x + 10.0, 200.0);
    let (seam, _) = hp.state().snap.seam_handle.expect("the handle shows");
    assert!(seam.vertical);
    assert_eq!(
        hp.state().pointer.frame_cursor,
        None,
        "over the window: the client's"
    );
    // Away: it fades, and nothing more is drawn once it has.
    hp.pointer_move(300.0, 300.0);
    wait(&mut hp, Duration::from_millis(700))?;
    assert!(hp.state().snap.seam_handle.is_none(), "faded");
    // Faded by the clock; its last frame drawn once the loop came to it
    // (#1031).
    common::at_rest(&mut hp)?;
    let frames = hp.frames();
    wait(&mut hp, Duration::from_millis(300))?;
    assert_eq!(hp.frames(), frames, "no frame at rest");
    Ok(())
}

/// `[windows] gap` followed live (#895): a snapped pair at 8 px takes
/// 24 px at once, then 0, touching each other, the screen's edges and the
/// bar's place.
#[test]
fn a_new_gap_in_the_file_places_the_snapped_windows_again() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let file = dir.path().join("config.toml");
    std::fs::write(&file, "")?;
    let config = Config {
        file: Some(file.clone()),
        ..Config::default()
    };
    let mut hp = Headless::start_with(
        HeadlessConfig {
            renderer: RendererChoice::Pixman,
            ..HeadlessConfig::default()
        },
        config,
    )?;
    snapped_pair(&mut hp)?;
    // The bar's place: 8 px from the screen's right edge, as AREA keeps.
    let bar_left = AREA.right() + GAP;
    for gap in [24, 0] {
        // As the Settings write it: a new file renamed over the old.
        let new = file.with_extension("new");
        std::fs::write(&new, format!("[windows]\ngap = {gap}\n"))?;
        std::fs::rename(&new, &file)?;
        let area = Rect::new(gap, gap, bar_left - 2 * gap, 1080 - 2 * gap);
        wait_for_rect(&mut hp, "test.left", Zone::Left.rect(area, gap))?;
        wait_for_rect(&mut hp, "test.right", Zone::Right.rect(area, gap))?;
        assert_eq!(hp.work_area(), Some(area), "gap {gap}");
    }
    let left = rect_of(&hp, "test.left").context("the left half")?;
    let right = rect_of(&hp, "test.right").context("the right half")?;
    assert_eq!((left.x, left.y, right.x), (0, 0, left.right()));
    assert_eq!((right.right(), right.bottom()), (bar_left, 1080));
    Ok(())
}

/// The pull request's screenshots of the gap (#895), into `HOCUS_SHOTS`:
/// a snapped pair, with the bar, at 24 px and at 0.
#[test]
#[ignore = "screenshots for the pull request: HOCUS_SHOTS=DIR"]
fn gap_screenshots() -> anyhow::Result<()> {
    let Some(out) = std::env::var_os("HOCUS_SHOTS").map(std::path::PathBuf::from) else {
        return Ok(());
    };
    std::fs::create_dir_all(&out)?;
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    for sub in ["home", "config", "cache", "state", "data"] {
        std::fs::create_dir_all(root.join(sub))?;
    }
    let file = root.join("config.toml");
    std::fs::write(&file, "")?;
    let at = |sub: &str| root.join(sub).display().to_string();
    let script = common::shell_script(
        root,
        &common::shell_program(),
        &[
            ("HOME", at("home")),
            ("XDG_CONFIG_HOME", at("config")),
            ("XDG_CACHE_HOME", at("cache")),
            ("XDG_STATE_HOME", at("state")),
            ("XDG_DATA_HOME", at("data")),
            ("ICED_BACKEND", "tiny-skia".to_owned()),
        ],
    )?;
    let mut config = Config {
        file: Some(file.clone()),
        lang: hocus_words::Lang::French,
        ..Config::default()
    };
    config.keyboard.layouts = vec!["us".to_owned()];
    let mut hp = Headless::start_with_shell(
        HeadlessConfig {
            renderer: RendererChoice::Pixman,
            ..HeadlessConfig::default()
        },
        config,
        Some(script),
    )?;
    let up = hp.dispatch_until(Duration::from_secs(20), |hp| hp.bar_commits() > 0)?;
    anyhow::ensure!(up, "no bar");
    snapped_pair(&mut hp)?;
    let bar_left = AREA.right() + GAP;
    for gap in [24, 0] {
        let new = file.with_extension("new");
        std::fs::write(&new, format!("[windows]\ngap = {gap}\n"))?;
        std::fs::rename(&new, &file)?;
        let area = Rect::new(gap, gap, bar_left - 2 * gap, 1080 - 2 * gap);
        wait_for_rect(&mut hp, "test.left", Zone::Left.rect(area, gap))?;
        wait_for_rect(&mut hp, "test.right", Zone::Right.rect(area, gap))?;
        hp.pointer_move(960.0, 1079.0);
        wait(&mut hp, Duration::from_millis(800))?;
        let (w, h, bytes) = hp.screenshot(0)?;
        let rgba: Vec<u8> = bytes
            .as_chunks::<4>()
            .0
            .iter()
            .flat_map(|p| [p[2], p[1], p[0], 255])
            .collect();
        let image = image::RgbaImage::from_raw(u32::try_from(w)?, u32::try_from(h)?, rgba)
            .context("no image")?;
        let path = out.join(format!("gap-{gap}.png"));
        image.save(&path)?;
        eprintln!("{}", path.display());
    }
    Ok(())
}

#[test]
fn fullscreen_covers_the_output_and_comes_back() -> anyhow::Result<()> {
    let mut hp = compositor()?;
    let (start, client) = open_with(&mut hp, "test.full", (400, 300), false)?;
    client.commands.send(Command::Fullscreen(true))?;
    wait_for_rect(&mut hp, "test.full", Rect::new(0, 0, 1920, 1080))?;
    let id = hp.windows()[0].id;
    assert_eq!(hp.mode(id), Mode::Fullscreen);
    client.commands.send(Command::Fullscreen(false))?;
    wait_for_rect(&mut hp, "test.full", start)?;
    assert_eq!(hp.mode(id), Mode::Floating);
    Ok(())
}

/// Over a fullscreen window, where a window behind it has its resize band,
/// the hover and the press are the fullscreen window's: nothing behind is
/// resized (#1048, a game over a terminal).
#[test]
fn the_band_of_a_window_behind_a_fullscreen_one_takes_nothing() -> anyhow::Result<()> {
    let mut hp = compositor()?;
    let behind = open(&mut hp, "test.behind", (400, 300))?;
    let (_, full) = open_showing(
        &mut hp,
        "test.full",
        Shows::Pointing {
            app_id: "test.full",
            size: (600, 400),
        },
    )?;
    full.commands.send(Command::Fullscreen(true))?;
    wait_for_rect(&mut hp, "test.full", Rect::new(0, 0, 1920, 1080))?;
    // Outside the right edge, where its band would be.
    let (x, y) = (f64::from(behind.right() + 3), f64::from(behind.y + 100));
    hp.pointer_move(x - 1.0, y);
    hp.pointer_move(x, y);
    wait(&mut hp, Duration::from_millis(120))?;
    assert_eq!(hp.state().pointer.frame_cursor, None);
    hp.button(BTN_LEFT, true);
    hp.pointer_move(x + 50.0, y);
    hp.button(BTN_LEFT, false);
    let seen = pointed_until(&mut hp, &full, Pointed::Release)?;
    assert!(seen.contains(&Pointed::Press), "{seen:?}");
    wait(&mut hp, Duration::from_millis(120))?;
    assert_eq!(rect_of(&hp, "test.behind"), Some(behind));
    Ok(())
}

#[test]
fn a_window_asking_for_fullscreen_before_its_first_frame_opens_fullscreen() -> anyhow::Result<()> {
    let mut hp = compositor()?;
    let shows = Shows::Asking {
        app_id: "test.asks",
        size: (400, 300),
        fullscreen: true,
    };
    let (rect, client) = open_showing(&mut hp, "test.asks", shows)?;
    // Its first frame already covers the screen.
    assert_eq!(rect, Rect::new(0, 0, 1920, 1080));
    let id = hp.windows()[0].id;
    assert_eq!(hp.mode(id), Mode::Fullscreen);
    // Back, it floats in the middle of the work area.
    client.commands.send(Command::Fullscreen(false))?;
    let (w, h) = (AREA.width * 2 / 3, AREA.height * 2 / 3);
    let floating = Rect::new(
        AREA.x + (AREA.width - w) / 2,
        AREA.y + (AREA.height - h) / 2,
        w,
        h,
    );
    wait_for_rect(&mut hp, "test.asks", floating)?;
    assert_eq!(hp.mode(id), Mode::Floating);
    Ok(())
}

#[test]
fn a_window_asking_to_be_maximised_before_its_first_frame_opens_maximised() -> anyhow::Result<()> {
    let mut hp = compositor()?;
    let shows = Shows::Asking {
        app_id: "test.asks",
        size: (400, 300),
        fullscreen: false,
    };
    let (rect, _client) = open_showing(&mut hp, "test.asks", shows)?;
    assert_eq!(rect, AREA);
    let id = hp.windows()[0].id;
    assert_eq!(hp.mode(id), Mode::Snapped(Zone::Maximized));
    Ok(())
}

/// Presses `keys`, and tells whether `client`'s window was asked to close
/// within `time`.
fn close_asked(
    hp: &mut Headless,
    client: &ClientHandle,
    keys: &[u32],
    time: Duration,
) -> anyhow::Result<bool> {
    chord(hp, keys);
    let mut asked = false;
    hp.dispatch_until(time, |_| {
        asked |= client.events.try_recv().ok() == Some(Event::CloseRequested);
        asked
    })?;
    Ok(asked)
}

#[test]
fn super_q_and_alt_f4_ask_the_focused_window_to_close() -> anyhow::Result<()> {
    let mut hp = compositor()?;
    let (_, client) = open_with(&mut hp, "test.close", (400, 300), false)?;
    assert!(hp.windows()[0].focused);
    let quiet = Duration::from_millis(300);
    assert!(
        !close_asked(&mut hp, &client, &[KEY_F4], quiet)?,
        "F4 alone"
    );
    assert!(
        !close_asked(&mut hp, &client, &[KEY_LEFTMETA, KEY_F4], quiet)?,
        "Super+F4"
    );
    assert!(
        close_asked(&mut hp, &client, &[KEY_LEFTALT, KEY_F4], WAIT)?,
        "Alt+F4 did not ask"
    );
    // The application keeps its window, as one asking to save would.
    assert_eq!(hp.windows().len(), 1);
    assert!(
        close_asked(&mut hp, &client, &[KEY_LEFTMETA, KEY_Q], WAIT)?,
        "Super+Q did not ask"
    );
    Ok(())
}

#[test]
fn a_menu_takes_the_keyboard_and_a_press_elsewhere_closes_it() -> anyhow::Result<()> {
    let mut hp = compositor()?;
    let (rect, client) = open_with(&mut hp, "test.menu", (400, 300), true)?;
    hp.pointer_move(f64::from(rect.x + 20), f64::from(rect.y + 20));
    hp.button(BTN_LEFT, true);
    hp.button(BTN_LEFT, false);
    let mut shown = false;
    hp.dispatch_until(WAIT, |hp| {
        shown |= client.events.try_recv().ok() == Some(Event::PopupShown);
        shown && hp.keyboard_on_popup()
    })?;
    assert!(shown && hp.keyboard_on_popup(), "the menu has the keyboard");
    assert!(!hp.windows()[0].keyboard);
    // A press where nothing of its application is.
    hp.pointer_move(2.0, 2.0);
    hp.button(BTN_LEFT, true);
    hp.button(BTN_LEFT, false);
    let mut done = false;
    hp.dispatch_until(WAIT, |hp| {
        done |= client.events.try_recv().ok() == Some(Event::PopupDone);
        done && !hp.keyboard_on_popup()
    })?;
    assert!(done, "the menu was told to close");
    let window = &hp.windows()[0];
    assert!(window.keyboard && window.focused, "the keyboard is back");
    Ok(())
}

/// What `client`'s pointer got, until it got `last`.
fn pointed_until(
    hp: &mut Headless,
    client: &ClientHandle,
    last: Pointed,
) -> anyhow::Result<Vec<Pointed>> {
    let mut seen = Vec::new();
    let came = hp.dispatch_until(WAIT, |_| {
        while let Ok(event) = client.events.try_recv() {
            if let Event::Pointer(p) = event {
                seen.push(p);
            }
        }
        seen.last() == Some(&last)
    })?;
    anyhow::ensure!(came, "{last:?} never came: {seen:?}");
    Ok(seen)
}

/// A press goes to what is under the pointer when it comes, though the
/// pointer has not moved since something else was there (#692): here a
/// window that opened under it.
#[test]
fn a_press_goes_to_a_window_that_came_under_a_still_pointer() -> anyhow::Result<()> {
    let mut hp = compositor()?;
    let pointing = |app_id| Shows::Pointing {
        app_id,
        size: (600, 400),
    };
    let (first, under) = open_showing(&mut hp, "test.first", pointing("test.first"))?;
    let (x, y) = first.centre();
    hp.pointer_move(x - 1.0, y);
    hp.pointer_move(x, y);
    pointed_until(&mut hp, &under, Pointed::Motion)?;
    let (second, over) = open_showing(&mut hp, "test.second", pointing("test.second"))?;
    anyhow::ensure!(second.contains(x, y), "{second:?} is not under the pointer");
    hp.button(BTN_LEFT, true);
    hp.button(BTN_LEFT, false);
    let seen = pointed_until(&mut hp, &over, Pointed::Release)?;
    assert!(seen.contains(&Pointed::Press), "{seen:?}");
    let mut behind = Vec::new();
    while let Ok(event) = under.events.try_recv() {
        if let Event::Pointer(p) = event {
            behind.push(p);
        }
    }
    assert!(!behind.contains(&Pointed::Press), "{behind:?}");
    Ok(())
}

#[test]
fn nothing_is_drawn_once_the_motions_end() -> anyhow::Result<()> {
    let mut hp = compositor()?;
    open(&mut hp, "test.rest", (400, 300))?;
    // The opening (220 ms) and the focus rim (120 ms) run, then stop: as
    // many frames as the machine draws in that time, one at least.
    common::at_rest(&mut hp)?;
    let frames = hp.frames();
    assert!(frames > 0, "the opening was drawn: {frames} frames");
    wait(&mut hp, Duration::from_millis(300))?;
    assert_eq!(hp.frames(), frames, "no frame at rest");
    Ok(())
}

#[test]
fn super_and_right_drag_resizes_from_the_nearest_corner() -> anyhow::Result<()> {
    const BTN_RIGHT: u32 = 0x111;
    let mut hp = compositor()?;
    let start = open(&mut hp, "test.corner", (400, 300))?;
    // Nearer the top-left corner: it moves, the bottom-right one stays.
    let (x, y) = (f64::from(start.x + 50), f64::from(start.y + 40));
    hp.pointer_move(x, y);
    hp.key(KEY_LEFTMETA, true);
    hp.button(BTN_RIGHT, true);
    hp.pointer_move(x - 40.0, y - 30.0);
    hp.button(BTN_RIGHT, false);
    hp.key(KEY_LEFTMETA, false);
    wait_for_rect(
        &mut hp,
        "test.corner",
        Rect::new(start.x - 40, start.y - 30, 440, 330),
    )?;
    Ok(())
}

#[test]
fn a_terminal_resized_by_its_left_edge_keeps_its_cells_and_stays_where_it_is_moved()
-> anyhow::Result<()> {
    let mut hp = compositor()?;
    let shows = Shows::Cells {
        app_id: "test.cells",
        size: (400, 300),
        cell: 10,
    };
    let (start, _client) = open_showing(&mut hp, "test.cells", shows)?;
    // 33 px wider asked, 30 taken: its right edge stays.
    let (x, y) = (f64::from(start.x - 3), f64::from(start.y + 100));
    hp.pointer_move(x, y);
    hp.button(BTN_LEFT, true);
    hp.pointer_move(x - 33.0, y);
    hp.button(BTN_LEFT, false);
    let wider = Rect::new(start.x - 30, start.y, 430, 300);
    wait_for_rect(&mut hp, "test.cells", wider)?;
    // Moved, it stays there when it draws again (another window takes
    // the focus).
    let (cx, cy) = wider.centre();
    hp.pointer_move(cx, cy);
    hp.key(KEY_LEFTALT, true);
    hp.button(BTN_LEFT, true);
    hp.pointer_move(cx + 100.0, cy + 50.0);
    hp.button(BTN_LEFT, false);
    hp.key(KEY_LEFTALT, false);
    let moved = Rect::new(wider.x + 100, wider.y + 50, 430, 300);
    wait_for_rect(&mut hp, "test.cells", moved)?;
    open(&mut hp, "test.other", (200, 150))?;
    wait(&mut hp, Duration::from_millis(300))?;
    assert_eq!(rect_of(&hp, "test.cells"), Some(moved));
    Ok(())
}

// --- A window opening without the keyboard (§4; issue #495) -------------------

/// Run by the test below as a process of its own, given the compositor's
/// socket in `HOCUS_TEST_FOREIGN`: a window of another program, until the
/// compositor goes. Run alone, it does nothing.
#[test]
fn a_window_of_another_program() -> anyhow::Result<()> {
    let Some(socket) = std::env::var_os("HOCUS_TEST_FOREIGN") else {
        return Ok(());
    };
    let shows = Shows::Window {
        app_id: "test.foreign",
        size: (500, 400),
        popup: false,
    };
    let client = common::client(std::path::Path::new(&socket), Some(shows))?;
    // Its events end with its connection, as the compositor goes.
    while client.events.recv().is_ok() {}
    Ok(())
}

/// The other program, stopped by its own PID when the test ends.
struct Foreign(std::process::Child);

impl Drop for Foreign {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// Starts the other program's window, and waits until it has the keyboard.
fn foreign_window(hp: &mut Headless) -> anyhow::Result<Foreign> {
    let child = std::process::Command::new(std::env::current_exe()?)
        .args([
            "--exact",
            "windows::a_window_of_another_program",
            "--nocapture",
        ])
        .env("HOCUS_TEST_FOREIGN", hp.socket())
        .stdout(std::process::Stdio::null())
        .spawn()?;
    let foreign = Foreign(child);
    let shown = hp.dispatch_until(WAIT, |hp| {
        hp.windows()
            .iter()
            .any(|w| w.app_id.as_deref() == Some("test.foreign") && w.keyboard)
    })?;
    anyhow::ensure!(shown, "the other program's window: {:?}", hp.windows());
    Ok(foreign)
}

/// A window of this program opening while the user works in another's:
/// it opens behind without the keyboard, and its rim pulses once as a
/// window gone to from an agent's row does (bar.md §8): on GLES (the GPU
/// `HOCUS_TEST_GPU` names, else Mesa's software device), the 2 px rim and
/// the ring growing to 14 px in 600 ms; with reduced motion, or with
/// pixman, the rim lights and fades without its ring. Then nothing is
/// drawn.
#[test]
fn a_window_opened_in_the_background_pulses_once_then_nothing_draws() -> anyhow::Result<()> {
    let pixman = HeadlessConfig {
        renderer: RendererChoice::Pixman,
        ..HeadlessConfig::default()
    };
    let machines = [
        (common::gles(), false),
        (common::gles(), true),
        (pixman, false),
    ];
    for (drawing, reduced_motion) in machines {
        let mut config = hocus_compositor::Config::default();
        config.appearance.reduced_motion = reduced_motion;
        let mut hp = Headless::start_with(drawing, config)?;
        let ring = hp.renderer() == "gles" && !reduced_motion;
        let machine = format!("{}, reduced motion {reduced_motion}", hp.renderer());
        let _foreign = foreign_window(&mut hp)?;
        common::at_rest(&mut hp)?;
        // Seen a refresh at a time from its first frame, the motions'
        // clock held: on a loaded machine frames come late and few.
        hp.hold_clock();
        let (_, _client) = open_with(&mut hp, "test.behind", (400, 300), false)?;
        let samples = common::sample(&mut hp, Duration::from_millis(1200), |hp| {
            hp.pulse("test.behind")
        })?;
        hp.release_clock();
        // Behind, the keyboard where it was.
        let windows = hp.windows();
        let at = |app: &str| {
            windows
                .iter()
                .position(|w| w.app_id.as_deref() == Some(app))
        };
        assert!(
            at("test.behind") < at("test.foreign"),
            "{machine}: {windows:?}"
        );
        assert!(
            windows
                .iter()
                .any(|w| w.app_id.as_deref() == Some("test.foreign") && w.keyboard),
            "{machine}: {windows:?}"
        );
        // Its rim lights, once: up to its peak, then only down.
        let rims: Vec<f32> = samples
            .iter()
            .map(|(_, p)| p.map_or(0.0, |(rim, _)| rim))
            .collect();
        let peak = rims.iter().copied().fold(0.0, f32::max);
        assert!(peak > 0.8, "{machine}: {samples:?}");
        let top = rims.iter().position(|r| *r == peak).unwrap_or_default();
        assert!(
            rims[top..].windows(2).all(|w| w[1] <= w[0]),
            "{machine}, more than once: {samples:?}"
        );
        let widest = samples
            .iter()
            .filter_map(|(_, p)| p.and_then(|(_, ring)| ring))
            .fold(0.0, f64::max);
        if ring {
            assert!(widest > 8.0 && widest <= 14.0, "{machine}: {samples:?}");
        } else {
            assert_eq!(widest, 0.0, "{machine}: {samples:?}");
        }
        // Over by its 600 ms, and nothing drawn after.
        let end = samples
            .iter()
            .rfind(|(_, p)| p.is_some())
            .map_or(Duration::ZERO, |(at, _)| *at);
        assert!(end < Duration::from_millis(700), "{machine}: {samples:?}");
        let frames = hp.frames();
        wait(&mut hp, Duration::from_millis(500))?;
        assert_eq!(hp.frames(), frames, "{machine}: drawn at rest");
    }
    Ok(())
}
