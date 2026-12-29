//! An X11 application's menus and tooltips (override-redirect windows,
//! XWayland) are drawn in front of its window: they took the pointer
//! unseen, so VLC's menus never showed.

use std::{sync::mpsc, time::Duration};

use hocus_compositor::{Headless, HeadlessConfig, RendererChoice};

use crate::common::{self, WAIT};

const CLASS: &str = "test.x11-menu";
/// The window's colour, and the menu's, as X11 pixels (0xRRGGBB).
const WINDOW: u32 = 0x003a_7bd5;
const MENU: u32 = 0x00e0_8020;

/// An X11 window of class [`CLASS`], 400×300; then, at each position
/// sent, a menu (override-redirect, 160×90) there, as Qt maps one under
/// its menu bar. Its connection lives as long as XWayland does.
fn x11_window_and_menus(display: u32) -> anyhow::Result<mpsc::Sender<(i16, i16)>> {
    use x11rb::{
        COPY_DEPTH_FROM_PARENT,
        connection::Connection as _,
        protocol::xproto::{AtomEnum, ConnectionExt as _, CreateWindowAux, PropMode, WindowClass},
        wrapper::ConnectionExt as _,
    };
    let (said, heard) = mpsc::channel();
    let (open, opened) = mpsc::channel::<(i16, i16)>();
    std::thread::spawn(move || {
        let made = (|| -> anyhow::Result<_> {
            let (conn, screen) = x11rb::connect(Some(&format!(":{display}")))?;
            let root = conn.setup().roots[screen].root;
            let window = conn.generate_id()?;
            conn.create_window(
                COPY_DEPTH_FROM_PARENT,
                window,
                root,
                0,
                0,
                400,
                300,
                0,
                WindowClass::INPUT_OUTPUT,
                0,
                &CreateWindowAux::new().background_pixel(WINDOW),
            )?;
            let names = format!("{CLASS}\0{CLASS}\0");
            conn.change_property8(
                PropMode::REPLACE,
                window,
                AtomEnum::WM_CLASS,
                AtomEnum::STRING,
                names.as_bytes(),
            )?;
            conn.map_window(window)?;
            conn.flush()?;
            Ok((conn, root))
        })();
        let (conn, root) = match made {
            Ok(made) => {
                let _ = said.send(Ok(()));
                made
            }
            Err(err) => {
                let _ = said.send(Err(err));
                return;
            }
        };
        while let Ok((x, y)) = opened.recv() {
            let menu = (|| -> anyhow::Result<()> {
                let menu = conn.generate_id()?;
                conn.create_window(
                    COPY_DEPTH_FROM_PARENT,
                    menu,
                    root,
                    x,
                    y,
                    160,
                    90,
                    0,
                    WindowClass::INPUT_OUTPUT,
                    0,
                    &CreateWindowAux::new()
                        .background_pixel(MENU)
                        .override_redirect(1),
                )?;
                conn.map_window(menu)?;
                conn.flush()?;
                Ok(())
            })();
            if let Err(err) = menu {
                eprintln!("the menu could not be made: {err:#}");
            }
        }
        // Until XWayland goes.
        while conn.wait_for_event().is_ok() {}
    });
    heard.recv_timeout(WAIT)??;
    Ok(open)
}

/// The colour output 0 shows at (`x`, `y`), as an X11 pixel.
fn shown_at(hp: &mut Headless, x: i32, y: i32) -> anyhow::Result<u32> {
    let (width, _, pixels) = hp.screenshot(0)?;
    let at = usize::try_from((y * width + x) * 4)?;
    let [b, g, r, _] = pixels
        .get(at..at + 4)
        .and_then(|p| <[u8; 4]>::try_from(p).ok())
        .ok_or_else(|| anyhow::anyhow!("({x}, {y}) is off the screen"))?;
    Ok(u32::from_be_bytes([0, r, g, b]))
}

/// Whether output 0 shows `colour` at (`x`, `y`) within `timeout`.
fn shows(
    hp: &mut Headless,
    x: i32,
    y: i32,
    colour: u32,
    timeout: Duration,
) -> anyhow::Result<bool> {
    let until = std::time::Instant::now() + timeout;
    loop {
        hp.dispatch(Duration::from_millis(10))?;
        if shown_at(hp, x, y)? == colour {
            return Ok(true);
        }
        if std::time::Instant::now() >= until {
            return Ok(false);
        }
    }
}

/// A menu an X11 window maps over itself is drawn there, in front of it.
#[test]
fn an_x11_menu_is_drawn_over_its_window() -> anyhow::Result<()> {
    let has = std::process::Command::new("sh")
        .args(["-c", "command -v Xwayland"])
        .stdout(std::process::Stdio::null())
        .status()
        .is_ok_and(|s| s.success());
    if !has {
        common::missing("Xwayland");
    }
    let mut hp = Headless::start_with_xwayland(HeadlessConfig {
        outputs: vec!["1920x1080".parse()?],
        renderer: RendererChoice::Pixman,
        ..HeadlessConfig::default()
    })?;
    let ready = hp.dispatch_until(WAIT, |hp| hp.xdisplay().is_some())?;
    anyhow::ensure!(ready, "XWayland never got ready");
    let display = hp.xdisplay().ok_or_else(|| anyhow::anyhow!("no display"))?;
    let open = x11_window_and_menus(display)?;
    let shown = hp.dispatch_until(WAIT, |hp| common::rect_of(hp, CLASS).is_some())?;
    anyhow::ensure!(shown, "the X11 window never showed: {:?}", hp.windows());
    let window = common::rect_of(&hp, CLASS).ok_or_else(|| anyhow::anyhow!("no window"))?;
    // The menu's middle, over the window.
    let (x, y) = (window.x + 100 + 80, window.y + 60 + 45);
    anyhow::ensure!(
        shows(&mut hp, x, y, WINDOW, WAIT)?,
        "the window never showed its colour: {:06x}",
        shown_at(&mut hp, x, y)?
    );
    // XWayland's coordinates are the desktop's at scale 1.
    open.send((
        i16::try_from(window.x + 100)?,
        i16::try_from(window.y + 60)?,
    ))?;
    assert!(
        shows(&mut hp, x, y, MENU, Duration::from_secs(5))?,
        "the menu was not drawn: {:06x} there",
        shown_at(&mut hp, x, y)?
    );
    Ok(())
}
