//! The lock's background (6.3): each screen's wallpaper, or the lock's own
//! picture, as the compositor says them (`wallpaper` on the line), dimmed
//! by the veil, or blurred once (never a live blur of the screen: the lock
//! never shows windows).
//!
//! Drawn on a thread of its own with the compositor's function
//! ([`hocus_link::wallpaper::render`]), at the screen's pixel size, the
//! size the lock's surface is shown at; dropped at unlock ([`forget`]),
//! drawn again at the next lock (#1020): until a screen's is drawn at a
//! lock, the plain dark. Drawn, the lock's surfaces are woken.

use std::{
    collections::HashMap,
    sync::{
        Mutex, OnceLock, PoisonError,
        mpsc::{self, Sender},
    },
};

use hocus_link::wallpaper::{LockLook, Look, Wallpapers};
use iced::{Size, advanced::image::Handle};

/// A screen as the lock's picture is drawn for it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Screen {
    /// Its pixels: the lock surface's buffer, which the picture fills.
    pub pixels: (u32, u32),
    /// Its scale, in 120ths: a moving wallpaper's cells are drawn at
    /// their logical size.
    pub scale: u32,
}

impl Screen {
    /// Under a lock surface `size` large in its own pixels, drawn `zoom`
    /// times larger (the text size) on a screen at `scale` (120ths, 1 when
    /// the compositor does not say it).
    pub fn of(size: Size, zoom: f32, scale: Option<u32>) -> Self {
        let scale = scale.filter(|s| *s > 0).unwrap_or(120);
        let k = zoom * scale as f32 / 120.0;
        Self {
            pixels: (
                (size.width * k).round() as u32,
                (size.height * k).round() as u32,
            ),
            scale,
        }
    }
}

/// What a screen's lock shows, on that screen.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Key {
    look: Look,
    blurred: bool,
    screen: Screen,
}

#[derive(Debug, Default)]
struct Made {
    /// By screen: what it shows now.
    shown: HashMap<String, (Key, Handle)>,
    /// What each screen waits for.
    asked: HashMap<String, Key>,
}

static WALLPAPERS: Mutex<Option<Wallpapers>> = Mutex::new(None);
static MADE: Mutex<Option<Made>> = Mutex::new(None);
/// A screen's background asked of the thread.
type Job = (String, Key);

static JOBS: OnceLock<Option<Mutex<Sender<Job>>>> = OnceLock::new();

/// The compositor says the wallpapers now: whether they changed.
pub fn set(wallpapers: Wallpapers) -> bool {
    let mut now = WALLPAPERS.lock().unwrap_or_else(PoisonError::into_inner);
    let changed = now.as_ref() != Some(&wallpapers);
    *now = Some(wallpapers);
    changed
}

/// The lock's background on `output`, at its `screen`'s pixels: its
/// picture once drawn at this lock; `None` before.
pub fn background(output: &str, screen: Screen) -> Option<Handle> {
    let wallpapers = WALLPAPERS
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .clone()
        .unwrap_or_default();
    let key = Key {
        look: wallpapers.lock_look(output),
        blurred: wallpapers.lock == LockLook::Blurred,
        screen,
    };
    let mut made = MADE.lock().unwrap_or_else(PoisonError::into_inner);
    let made = made.get_or_insert_with(Made::default);
    let shown = made.shown.get(output);
    if shown.is_none_or(|(k, _)| *k != key)
        && made.asked.get(output) != Some(&key)
        && let Some(jobs) = jobs()
    {
        let sent = jobs
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .send((output.to_owned(), key.clone()))
            .is_ok();
        if sent {
            made.asked.insert(output.to_owned(), key);
        }
    }
    shown.map(|(_, handle)| handle.clone())
}

/// The session is unlocked: the pictures go, and a picture still being
/// drawn is dropped as it comes. The next lock draws them again.
pub fn forget() {
    let mut made = MADE.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(gone) = made.take()
        && !gone.shown.is_empty()
    {
        tracing::debug!(
            pictures = gone.shown.len(),
            "the lock's wallpapers are let go"
        );
    }
}

/// The thread, started with the first background asked.
fn jobs() -> Option<&'static Mutex<Sender<Job>>> {
    JOBS.get_or_init(|| {
        let (sender, taken) = mpsc::channel::<Job>();
        let started = std::thread::Builder::new()
            .name("lock: wallpaper".to_owned())
            .spawn(move || {
                while let Ok(first) = taken.recv() {
                    // Each screen's last ask only.
                    let mut jobs = vec![first];
                    jobs.extend(taken.try_iter());
                    let mut last: Vec<Job> = Vec::new();
                    for job in jobs {
                        last.retain(|(o, _)| *o != job.0);
                        last.push(job);
                    }
                    for (output, key) in last {
                        draw(output, key);
                    }
                }
            });
        match started {
            Ok(_) => Some(Mutex::new(sender)),
            Err(err) => {
                tracing::warn!(%err, "no thread for the lock's wallpaper: it stays plain");
                None
            }
        }
    })
    .as_ref()
}

fn draw(output: String, key: Key) {
    let Screen { pixels, scale } = key.screen;
    let mut rendered = hocus_link::wallpaper::render_at(
        &key.look,
        (pixels.0 as i32, pixels.1 as i32),
        f64::from(scale) / 120.0,
    );
    if key.blurred {
        rendered = hocus_link::wallpaper::soften(&rendered);
    }
    if let Some(why) = &rendered.failed {
        tracing::warn!(
            output,
            why,
            "the lock's wallpaper does not read: Nuit is drawn"
        );
    }
    tracing::info!(
        output,
        picture = %key.look.picture,
        blurred = key.blurred,
        width = pixels.0,
        height = pixels.1,
        "the lock's wallpaper is drawn"
    );
    let handle = Handle::from_rgba(
        rendered.width as u32,
        rendered.height as u32,
        rendered.pixels,
    );
    {
        let mut made = MADE.lock().unwrap_or_else(PoisonError::into_inner);
        let made = made.get_or_insert_with(Made::default);
        if made.asked.get(&output) != Some(&key) {
            return;
        }
        made.asked.remove(&output);
        made.shown.insert(output, (key, handle));
    }
    crate::popover::tell(hocus_link::ToCompositor::Wake(
        hocus_link::LOCK_NAMESPACE.to_owned(),
    ));
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use super::*;

    /// The pictures held, and those being drawn.
    fn held() -> usize {
        MADE.lock()
            .unwrap_or_else(PoisonError::into_inner)
            .as_ref()
            .map_or(0, |made| made.shown.len() + made.asked.len())
    }

    /// Asks for `output`'s background until it is drawn: the pixels it
    /// was drawn for (a built-in is drawn smaller, and stretched).
    fn drawn(output: &str, screen: Screen) -> (u32, u32) {
        let since = Instant::now();
        loop {
            if background(output, screen).is_some() {
                let made = MADE.lock().unwrap_or_else(PoisonError::into_inner);
                let shown = made.as_ref().and_then(|m| m.shown.get(output));
                return shown.map(|(key, _)| key.screen.pixels).expect("held");
            }
            assert!(since.elapsed() < Duration::from_secs(30), "never drawn");
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    /// Criterion 1 of #1020: a screen W×H logical pixels large at scale s
    /// gets a picture of W·s × H·s pixels, whatever the text size.
    #[test]
    fn the_lock_picture_is_the_screens_pixel_size() {
        // A 1920×1200 panel at 1.25: 1536×960 logical.
        let plain = Screen::of(Size::new(1536.0, 960.0), 1.0, Some(150));
        assert_eq!(plain.pixels, (1920, 1200));
        // At a text size of 125 %, the surface says itself 1.25 times
        // smaller and is drawn that much larger: the same screen.
        let text = Screen::of(Size::new(1228.8, 768.0), 1.25, Some(150));
        assert_eq!(text.pixels, (1920, 1200));
        // A scale the compositor does not say is 1.
        assert_eq!(
            Screen::of(Size::new(1536.0, 960.0), 1.0, None).pixels,
            (1536, 960)
        );

        let screen = Screen::of(Size::new(640.0, 400.0), 1.0, Some(180));
        assert_eq!(screen.pixels, (960, 600));
        assert_eq!(drawn("eDP-1", screen), (960, 600));
    }

    /// Criterion 2 of #1020: once unlocked, no lock picture is held, nor
    /// one being drawn kept as it comes.
    #[test]
    fn unlocking_forgets_the_pictures() {
        let screen = Screen::of(Size::new(320.0, 200.0), 1.0, None);
        drawn("eDP-1", screen);
        drawn("HDMI-A-1", screen);
        assert_eq!(held(), 2);
        // One more asked, still being drawn as the session unlocks.
        let other = Screen::of(Size::new(320.0, 200.0), 1.0, Some(240));
        assert!(
            background("eDP-1", other).is_some(),
            "the previous meanwhile"
        );
        forget();
        assert_eq!(held(), 0);
        // The next lock draws them again; the picture asked before is
        // dropped as it comes.
        assert_eq!(drawn("eDP-1", screen), (320, 200));
        assert_eq!(held(), 1);
    }
}
