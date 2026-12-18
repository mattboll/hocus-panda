//! The pandas as the shell draws them (#649): the validated drawings
//! (`hocus_pandas`), still, or a frame of the burst a panda plays when
//! something changes: its agent's state, the opening of the surface that
//! shows it, the pointer coming over it. A burst lasts a few seconds
//! ([`hocus_pandas::lasts`]); a surface asks to be drawn again only while
//! one of its pandas plays one, so nothing is drawn at rest.
//!
//! Pandas play only when the shell moves things (not with reduced motion,
//! nor on the CPU) and the compositor says they may (not in power saver):
//! [`lively`]. Otherwise they are the still drawings, at their sizes.
//!
//! In Givre they wear its ice visor, in Matrix Neo's glasses
//! ([`hocus_pandas::Dress`], #740, #431), still or moving alike.

use std::{
    sync::{
        Arc, Mutex, OnceLock, PoisonError,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

use iced::{Point, Rectangle, Size, advanced::svg, widget::canvas};

pub use hocus_pandas::{BREATH, Dress, Mood, VIEW_BOX};

use crate::agents::Look;

static LIVELY: AtomicBool = AtomicBool::new(true);

/// Whether the pandas play their moods now.
pub fn lively() -> bool {
    LIVELY.load(Ordering::Relaxed)
}

/// The compositor said whether the pandas play (and the shell moves).
pub fn set_lively(lively: bool) {
    if LIVELY.swap(lively, Ordering::Relaxed) != lively {
        tracing::debug!(lively, "the pandas play their moods");
    }
}

/// An agent's row's look as its panda's mood.
pub fn mood(look: Look) -> Mood {
    match look {
        Look::Waiting => Mood::Waiting,
        Look::Stuck => Mood::Stuck,
        // Good news: its arms up among its confetti.
        Look::ToSee | Look::News => Mood::Done,
        // Awake, its turn over, something it started still running
        // (#831): the finished one's pose, which it never plays.
        Look::Background => Mood::Done,
        Look::Working => Mood::Working,
        Look::Resting => Mood::Resting,
    }
}

/// A panda playing its mood: since when, for how long its parts move.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Burst {
    pub since: Instant,
    pub window: Duration,
}

impl Burst {
    /// `mood`'s burst from `now`: about 2.5 s, one breath for a resting
    /// panda.
    pub fn of(mood: Mood, now: Instant) -> Self {
        Self::lasting(now, mood.burst())
    }

    /// A burst from `now` whose parts move for `window`.
    pub fn lasting(now: Instant, window: Duration) -> Self {
        Self { since: now, window }
    }

    /// Whether it still draws frames at `now`.
    pub fn plays(&self, now: Instant) -> bool {
        now.saturating_duration_since(self.since) < hocus_pandas::lasts(self.window)
    }
}

/// How the theme of the moment dresses the pandas.
pub fn dress() -> Dress {
    if crate::theme::frost() {
        Dress::Visor
    } else if crate::theme::matrix() {
        Dress::Glasses
    } else {
        Dress::Plain
    }
}

/// `mood`'s still drawing, in the theme's dress.
pub fn still(mood: Mood) -> svg::Handle {
    const DRESSES: [Dress; 3] = [Dress::Plain, Dress::Visor, Dress::Glasses];
    static STILL: OnceLock<[[svg::Handle; 6]; 3]> = OnceLock::new();
    let dresses = STILL.get_or_init(|| {
        DRESSES.map(|dress| {
            Mood::ALL.map(|m| svg::Handle::from_memory(dress.wear(m.still(), m).into_bytes()))
        })
    });
    let dress = DRESSES.iter().position(|d| *d == dress()).unwrap_or(0);
    dresses[dress][Mood::ALL.iter().position(|m| *m == mood).unwrap_or(0)].clone()
}

/// `mood` at `now`: a frame of `burst` while it plays (and the pandas are
/// lively), else the still drawing.
pub fn drawing(mood: Mood, burst: Option<Burst>, now: Instant) -> svg::Handle {
    drawn(mood, burst, now, None)
}

/// The same, each drawing through `wrap` (the peek's shadow); still
/// drawings wrapped once.
pub fn drawn(
    mood: Mood,
    burst: Option<Burst>,
    now: Instant,
    wrap: Option<fn(&str) -> String>,
) -> svg::Handle {
    played(mood, burst.filter(|_| lively()), now, wrap)
}

/// `mood` at `now`, a frame of `burst` while it plays.
fn played(
    mood: Mood,
    burst: Option<Burst>,
    now: Instant,
    wrap: Option<fn(&str) -> String>,
) -> svg::Handle {
    let dress = dress();
    let frame = burst.and_then(|b| {
        let t = now.saturating_duration_since(b.since);
        // On whole steps: the same moment, the same drawing (and iced's
        // cache of it).
        let t = hocus_pandas::STEP * hocus_pandas::step(t);
        Some((b.window, hocus_pandas::step(t))).zip(hocus_pandas::frame(mood, b.window, t))
    });
    match (frame, wrap) {
        (Some((key, svg)), wrap) => cached(mood, key, dress, wrap, || {
            let svg = dress.wear(&svg, mood);
            match wrap {
                Some(wrap) => wrap(&svg),
                None => svg,
            }
        }),
        (None, None) => still(mood),
        (None, Some(wrap)) => cached(mood, (Duration::MAX, 0), dress, Some(wrap), || {
            wrap(&dress.wear(mood.still(), mood))
        }),
    }
}

/// A frame of `actor` on its rig (#946) while it moves and the pandas are
/// lively, in the theme's dress, how opaque to draw it and how high off
/// its place (drawing units, up negative); none at rest (its still
/// drawing is drawn).
pub fn rigged(actor: &hocus_pandas::rig::Actor) -> Option<(svg::Handle, f32, f32)> {
    let frame = actor.frame(dress()).filter(|_| lively())?;
    Some((
        svg::Handle::from_memory(frame.svg.into_bytes()),
        frame.alpha,
        frame.lift,
    ))
}

/// A drawing's box (its view box, 126 × 120.5 units).
pub const BOX: (f32, f32) = (126.0, 120.5);

/// Where a rig's frame is drawn for a panda as wide as `place`, centred
/// in it: the drawing's box grown by the rig's margin round the same
/// place, `lift` units higher or lower.
pub fn rig_box(place: Rectangle, lift: f32) -> Rectangle {
    let scale = place.width / BOX.0;
    let margin = hocus_pandas::rig::MARGIN * scale;
    let tall = place.width * BOX.1 / BOX.0;
    Rectangle::new(
        Point::new(
            place.x - margin,
            place.y + (place.height - tall) / 2.0 - margin + lift * scale,
        ),
        Size::new(place.width + 2.0 * margin, tall + 2.0 * margin),
    )
}

/// A panda on its rig played from a moment and stepped on to the moment
/// it is drawn at, shared by the widget drawing it: an empty state's,
/// which plays once as its surface opens, then holds still.
#[derive(Debug, Clone)]
pub struct Played(Arc<Mutex<(hocus_pandas::rig::Actor, Instant)>>);

/// The same panda, not one alike.
impl PartialEq for Played {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

impl Played {
    /// `actor` as it is at `since`.
    pub fn new(actor: hocus_pandas::rig::Actor, since: Instant) -> Self {
        Self(Arc::new(Mutex::new((actor, since))))
    }

    /// Whether it moves at `at`, stepped on to it (never back).
    pub fn moves(&self, at: Instant) -> bool {
        let mut played = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let (actor, last) = &mut *played;
        let mut left = at.saturating_duration_since(*last);
        // A late frame catches up rather than slows: steps are of 0.1 s
        // at most.
        while !left.is_zero() && actor.moves() {
            let dt = left.min(Duration::from_millis(100));
            actor.step(dt);
            left -= dt;
        }
        *last = (*last).max(at);
        actor.moves() && lively()
    }

    /// Drawn in the square `place` at `at`, `alpha` over it: a frame of
    /// its rig while it moves, else its still drawing.
    pub fn draw(&self, f: &mut canvas::Frame, place: Rectangle, at: Instant, alpha: f32) {
        self.moves(at);
        let played = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let actor = &played.0;
        match rigged(actor) {
            Some((drawing, dim, lift)) => f.draw_svg(
                rig_box(place, lift),
                svg::Svg::new(drawing).opacity(dim * alpha),
            ),
            None => {
                let tall = place.width * BOX.1 / BOX.0;
                let dim = if actor.mood() == Mood::Resting {
                    hocus_pandas::rig::ASLEEP
                } else {
                    1.0
                };
                f.draw_svg(
                    Rectangle::new(
                        Point::new(place.x, place.y + (place.height - tall) / 2.0),
                        Size::new(place.width, tall),
                    ),
                    svg::Svg::new(still(actor.mood())).opacity(dim * alpha),
                );
            }
        }
    }
}

type Key = (Mood, (Duration, u32), Dress, Option<usize>);

/// The last frames made, so that several bars drawing the same panda at
/// the same moment make it once.
fn cached(
    mood: Mood,
    at: (Duration, u32),
    dress: Dress,
    wrap: Option<fn(&str) -> String>,
    make: impl FnOnce() -> String,
) -> svg::Handle {
    const KEPT: usize = 24;
    static FRAMES: Mutex<Vec<(Key, svg::Handle)>> = Mutex::new(Vec::new());
    let key = (mood, at, dress, wrap.map(|w| w as usize));
    let mut frames = FRAMES.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some((_, handle)) = frames.iter().find(|(k, _)| *k == key) {
        return handle.clone();
    }
    let handle = svg::Handle::from_memory(make().into_bytes());
    if frames.len() >= KEPT {
        frames.remove(0);
    }
    frames.push((key, handle.clone()));
    handle
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_burst_plays_about_2_5_s_then_the_still_drawing_is_drawn() {
        let now = Instant::now();
        let burst = Burst::of(Mood::Waiting, now);
        assert!(burst.plays(now + Duration::from_millis(2899)));
        assert!(!burst.plays(now + Duration::from_millis(2900)));
        let resting = Burst::of(Mood::Resting, now);
        assert!(resting.plays(now + Duration::from_millis(4299)));
        assert!(!resting.plays(now + Duration::from_millis(4300)));
        let at = |ms| now + Duration::from_millis(ms);
        let mid = played(Mood::Waiting, Some(burst), at(700), None);
        assert_ne!(mid.id(), still(Mood::Waiting).id());
        // The same moment, the same drawing.
        assert_eq!(
            played(Mood::Waiting, Some(burst), at(700), None).id(),
            mid.id()
        );
        let after = played(Mood::Waiting, Some(burst), at(3000), None);
        assert_eq!(after.id(), still(Mood::Waiting).id());
        // Without a burst (no motion), the still drawing.
        assert_eq!(
            played(Mood::Waiting, None, at(700), None).id(),
            still(Mood::Waiting).id()
        );
    }
}
