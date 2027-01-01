//! A window that holds the pointer (pointer-constraints, #1050;
//! docs/design/windows.md §4): locked or confined while it has the
//! keyboard and the pointer is over its region; let go as the keyboard
//! goes elsewhere or the desktop takes the pointer; a `persistent` hold
//! comes back, a `oneshot` one is gone; a lock let go puts the pointer
//! where the application hinted. An agent's pointer is never held: in
//! `mcp.rs`, beside its seat's other tests.

use std::time::Duration;

use crate::common;

use common::{
    ClientHandle, Command, Event, KEY_LEFTMETA, Seated, Shows, WAIT, chord, compositor,
    open_showing,
};
use hocus_compositor::{Headless, model::Rect};

const SEAT: &str = "seat0";
const KEY_W: u32 = 17;

/// A game's window, 400 × 300, taking the user's seat, focused, the
/// pointer over it at (`x`, `y`) from its corner.
fn game(hp: &mut Headless, at: (f64, f64)) -> anyhow::Result<(Rect, ClientHandle)> {
    let (rect, handle) = open_showing(
        hp,
        "test.game",
        Shows::Acted {
            app_id: "test.game",
            size: (400, 300),
            secret: false,
            first_seats: false,
        },
    )?;
    hp.pointer_move(f64::from(rect.x) + at.0, f64::from(rect.y) + at.1);
    Ok((rect, handle))
}

fn hold(handle: &ClientHandle, lock: bool, persistent: bool) -> anyhow::Result<()> {
    hold_with(handle, lock, persistent, None, None)
}

fn hold_with(
    handle: &ClientHandle,
    lock: bool,
    persistent: bool,
    region: Option<(i32, i32, i32, i32)>,
    hint: Option<(f64, f64)>,
) -> anyhow::Result<()> {
    handle.commands.send(Command::Hold {
        seat: SEAT,
        lock,
        persistent,
        region,
        hint,
    })?;
    Ok(())
}

/// Runs the compositor until the client says its pointer is `held`, or
/// for `within`; whether it said so.
fn until_held(
    hp: &mut Headless,
    handle: &ClientHandle,
    held: bool,
    within: Duration,
) -> anyhow::Result<bool> {
    hp.dispatch_until(within, |_| {
        handle
            .events
            .try_iter()
            .any(|e| e == Event::OnSeat(SEAT.into(), Seated::Held(held)))
    })
}

fn held(hp: &mut Headless, handle: &ClientHandle) -> anyhow::Result<()> {
    anyhow::ensure!(until_held(hp, handle, true, WAIT)?, "never held");
    Ok(())
}

fn let_go(hp: &mut Headless, handle: &ClientHandle) -> anyhow::Result<()> {
    anyhow::ensure!(until_held(hp, handle, false, WAIT)?, "never let go");
    Ok(())
}

/// Another window, beside the game, that takes the keyboard; the
/// pointer still over the game.
fn other(hp: &mut Headless) -> anyhow::Result<hocus_compositor::model::WindowId> {
    let (x, y) = hp.pointer();
    common::open(hp, "test.other", (200, 150))?;
    let id = hp
        .windows()
        .into_iter()
        .find(|w| w.app_id.as_deref() == Some("test.other"))
        .map(|w| w.id)
        .ok_or_else(|| anyhow::anyhow!("no other window"))?;
    let rect = Rect::new(0, 900, 200, 150);
    hp.place_window(id, rect);
    common::wait_for_rect(hp, "test.other", rect)?;
    hp.pointer_move(x, y);
    Ok(id)
}

fn id_of(hp: &Headless, app_id: &str) -> anyhow::Result<hocus_compositor::model::WindowId> {
    hp.windows()
        .into_iter()
        .find(|w| w.app_id.as_deref() == Some(app_id))
        .map(|w| w.id)
        .ok_or_else(|| anyhow::anyhow!("no {app_id}"))
}

#[test]
fn a_locked_pointer_stays_and_a_confined_one_reaches_its_edges() -> anyhow::Result<()> {
    let mut hp = compositor()?;
    let (_, handle) = game(&mut hp, (100.0, 100.0))?;
    hold(&handle, true, true)?;
    held(&mut hp, &handle)?;
    let at = hp.pointer();
    hp.pointer_by(80.0, -40.0);
    assert_eq!(hp.pointer(), at, "a locked pointer moved");

    // A window confining the pointer to its surface: pushed past its
    // bottom right, the pointer stops on its last row and column, where a
    // game scrolls its map.
    let mut hp = compositor()?;
    let (rect2, handle) = game(&mut hp, (100.0, 100.0))?;
    hold(&handle, false, true)?;
    held(&mut hp, &handle)?;
    hp.pointer_by(5000.0, 5000.0);
    let corner = (
        f64::from(rect2.x + rect2.width - 1),
        f64::from(rect2.y + rect2.height - 1),
    );
    assert_eq!(hp.pointer(), corner, "{rect2:?}");
    // Along the edge, it slides.
    hp.pointer_by(-50.0, 30.0);
    assert_eq!(hp.pointer(), (corner.0 - 50.0, corner.1));

    // Within a region of it, the region's rectangle.
    let mut hp = compositor()?;
    let (rect3, handle) = game(&mut hp, (50.0, 50.0))?;
    hold_with(&handle, false, true, Some((20, 20, 200, 100)), None)?;
    held(&mut hp, &handle)?;
    hp.pointer_by(-500.0, 500.0);
    assert_eq!(
        hp.pointer(),
        (f64::from(rect3.x + 20), f64::from(rect3.y + 119))
    );
    Ok(())
}

#[test]
fn no_hold_without_the_keyboard_nor_outside_its_region() -> anyhow::Result<()> {
    let mut hp = compositor()?;
    let (rect, handle) = game(&mut hp, (300.0, 250.0))?;
    // Its region is elsewhere: no hold while the pointer is outside it.
    hold_with(&handle, true, true, Some((0, 0, 100, 100)), None)?;
    assert!(!until_held(
        &mut hp,
        &handle,
        true,
        Duration::from_millis(300)
    )?);
    hp.pointer_by(-30.0, -30.0);
    assert!(!until_held(
        &mut hp,
        &handle,
        true,
        Duration::from_millis(300)
    )?);
    // Over it, held.
    hp.pointer_move(f64::from(rect.x) + 50.0, f64::from(rect.y) + 50.0);
    held(&mut hp, &handle)?;

    // Without the keyboard, never held, even over it.
    let mut hp = compositor()?;
    let (_, handle) = game(&mut hp, (100.0, 100.0))?;
    other(&mut hp)?;
    anyhow::ensure!(hp.focused_window() != Some(id_of(&hp, "test.game")?));
    hold(&handle, true, true)?;
    assert!(!until_held(
        &mut hp,
        &handle,
        true,
        Duration::from_millis(300)
    )?);
    let at = hp.pointer();
    hp.pointer_by(10.0, 10.0);
    assert_eq!(hp.pointer(), (at.0 + 10.0, at.1 + 10.0));
    Ok(())
}

#[test]
fn a_persistent_hold_ends_as_the_keyboard_goes_and_comes_back_with_it() -> anyhow::Result<()> {
    let mut hp = compositor()?;
    let (_, handle) = game(&mut hp, (100.0, 100.0))?;
    let game_id = id_of(&hp, "test.game")?;
    let other = other(&mut hp)?;
    hp.focus_window(game_id);
    hold(&handle, true, true)?;
    held(&mut hp, &handle)?;
    // The keyboard elsewhere: let go at once, the pointer free.
    hp.focus_window(other);
    let_go(&mut hp, &handle)?;
    let at = hp.pointer();
    hp.pointer_by(10.0, 0.0);
    assert_eq!(hp.pointer(), (at.0 + 10.0, at.1));
    // Back to the game, the pointer over it: held again.
    hp.focus_window(game_id);
    held(&mut hp, &handle)?;
    Ok(())
}

#[test]
fn a_oneshot_hold_is_gone_once_let_go() -> anyhow::Result<()> {
    let mut hp = compositor()?;
    let (_, handle) = game(&mut hp, (100.0, 100.0))?;
    let game_id = id_of(&hp, "test.game")?;
    let other = other(&mut hp)?;
    hp.focus_window(game_id);
    hold(&handle, true, false)?;
    held(&mut hp, &handle)?;
    hp.focus_window(other);
    let_go(&mut hp, &handle)?;
    hp.focus_window(game_id);
    hp.pointer_by(5.0, 5.0);
    assert!(!until_held(
        &mut hp,
        &handle,
        true,
        Duration::from_millis(300)
    )?);
    let at = hp.pointer();
    hp.pointer_by(10.0, 0.0);
    assert_eq!(hp.pointer(), (at.0 + 10.0, at.1));
    Ok(())
}

#[test]
fn the_overview_takes_the_pointer_from_a_hold() -> anyhow::Result<()> {
    let mut hp = compositor()?;
    let (_, handle) = game(&mut hp, (100.0, 100.0))?;
    hold(&handle, false, true)?;
    held(&mut hp, &handle)?;
    chord(&mut hp, &[KEY_LEFTMETA, KEY_W]);
    anyhow::ensure!(hp.overview() == Some(true), "the overview is not open");
    let_go(&mut hp, &handle)?;
    let at = hp.pointer();
    hp.pointer_by(1000.0, 0.0);
    assert!(hp.pointer().0 > at.0 + 500.0, "{at:?} {:?}", hp.pointer());
    Ok(())
}

#[test]
fn a_lock_let_go_puts_the_pointer_where_its_application_hinted() -> anyhow::Result<()> {
    let mut hp = compositor()?;
    let (rect, handle) = game(&mut hp, (100.0, 100.0))?;
    let game_id = id_of(&hp, "test.game")?;
    let other = other(&mut hp)?;
    hp.focus_window(game_id);
    hold_with(&handle, true, true, None, Some((250.0, 180.0)))?;
    held(&mut hp, &handle)?;
    // While it holds, the pointer stays where it was.
    assert_eq!(
        hp.pointer(),
        (f64::from(rect.x) + 100.0, f64::from(rect.y) + 100.0)
    );
    hp.focus_window(other);
    let_go(&mut hp, &handle)?;
    assert_eq!(
        hp.pointer(),
        (f64::from(rect.x) + 250.0, f64::from(rect.y) + 180.0)
    );
    Ok(())
}
