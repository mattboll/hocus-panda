//! A client's drag shows its icon under the pointer, at the surface's
//! offset, on every screen it reaches, until the drop (#1000).

use crate::common;

use std::time::{Duration, Instant};

use anyhow::Context;
use common::{DragImage, Shows, WAIT, wait};
use hocus_compositor::{Headless, HeadlessConfig, OutputSpec, RendererChoice};

const BTN_LEFT: u32 = 0x110;

/// The icon's colour, opaque, premultiplied ARGB: nothing else shows it.
const ICON: u32 = 0xff20_c0e0;

/// The pixel of output `index` at physical (`x`, `y`), as premultiplied
/// ARGB.
fn pixel(hp: &mut Headless, index: usize, x: i32, y: i32) -> anyhow::Result<u32> {
    let (width, _, pixels) = hp.screenshot(index)?;
    let i = ((y * width + x) * 4) as usize;
    let bgra: [u8; 4] = pixels
        .get(i..i + 4)
        .context("outside the screen")?
        .try_into()?;
    Ok(u32::from_le_bytes(bgra))
}

/// Whether the given pixels (output, physical x, y) come to be the icon's
/// (`shown`), or all come to be something else.
fn icon_shows(hp: &mut Headless, at: &[(usize, i32, i32)], shown: bool) -> anyhow::Result<()> {
    let until = Instant::now() + WAIT;
    loop {
        hp.dispatch(Duration::from_millis(5))?;
        let seen = at
            .iter()
            .map(|&(index, x, y)| pixel(hp, index, x, y))
            .collect::<anyhow::Result<Vec<_>>>()?;
        if seen.iter().all(|&p| (p == ICON) == shown) {
            return Ok(());
        }
        anyhow::ensure!(Instant::now() < until, "shown {shown}: saw {seen:x?}");
    }
}

#[test]
fn a_drags_icon_follows_the_pointer_across_screens_until_the_drop() -> anyhow::Result<()> {
    let mut hp = Headless::start(HeadlessConfig {
        outputs: vec![OutputSpec::new(1280, 800), OutputSpec::new(1280, 800)],
        renderer: RendererChoice::Pixman,
        ..HeadlessConfig::default()
    })?;
    let outputs = hp.outputs();
    let first = outputs.first().context("no screen")?.1;
    let second = outputs.get(1).context("no second screen")?.1;
    // A 40 px square centred on the pointer: its offset puts its top left
    // corner 20 px above and left of it.
    let (rect, _client) = common::open_showing(
        &mut hp,
        "test.drag",
        Shows::Dragging {
            app_id: "test.drag",
            size: (400, 300),
            uris: "file:///tmp/a\r\n".into(),
            icon: Some(DragImage {
                size: (40, 40),
                argb: ICON,
                offset: (-20, -20),
            }),
        },
    )?;
    let from = (f64::from(rect.x + 60), f64::from(rect.y + 60));
    common::point(&mut hp, from)?;
    wait(&mut hp, Duration::from_millis(100))?;
    hp.button(BTN_LEFT, true);
    wait(&mut hp, Duration::from_millis(100))?;
    // Its first move starts the drag.
    let (x, y) = (from.0 + 8.0, from.1 + 8.0);
    hp.pointer_move(x, y);
    let grabbed = hp.dispatch_until(WAIT, |hp| hp.pointer_grabbed())?;
    anyhow::ensure!(grabbed, "the drag never began");
    // Above and left of the pointer, clear of the cursor: the icon, as its
    // offset places it.
    let (px, py) = (x as i32 - first.x, y as i32 - first.y);
    icon_shows(&mut hp, &[(0, px - 15, py - 15)], true)?;
    // Astride the screens' edge: each shows its half.
    let edge = f64::from(second.x);
    let y = f64::from(second.y + 400);
    hp.pointer_move(edge + 5.0, y);
    let (ex, ey) = (second.x + 5, second.y + 400);
    let halves = [
        (0, ex - 15 - first.x, ey - 15 - first.y),
        (1, ex + 10 - second.x, ey - 15 - second.y),
    ];
    icon_shows(&mut hp, &halves, true)?;
    // Where it was is drawn again without it.
    icon_shows(&mut hp, &[(0, px - 15, py - 15)], false)?;
    // Let go over nothing that takes it: cancelled, the icon gone.
    hp.button(BTN_LEFT, false);
    icon_shows(&mut hp, &halves, false)?;
    anyhow::ensure!(
        hp.state().pointer.drag_icon.is_none(),
        "the icon is still kept"
    );
    Ok(())
}
