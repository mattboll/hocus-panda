//! The peek carried by the agent's own panda (#1038; bar.md §7 C, the
//! approved spec of #946, "The peek"): no other panda comes out of the
//! bar. Its row takes its new place and the panda rides it there, then
//! crouches, hops to the bar's window-facing edge and stands across it,
//! leans out over it (beat 1), and jumps out growing to 200 px beside the
//! bar (beat 2), where it plays its state's burst by its bubble. Told to
//! go back (`peek-back`), it comes back the same way, shrinking, into its
//! seat wherever its row is then, and once it is still its row's own
//! drawing takes it over: the same drawing, at the same place.
//!
//! One timeline, from the moment a group hands over its row's panda,
//! shared by the bar's group ([`super::draw`]), which draws the panda
//! while it is inside the bar, its seat empty with a faint floor mark,
//! and by the peek's surface ([`super::peek`]), which draws it once it
//! crosses the edge: both draw it at the same place in the bar's frame,
//! each cut at the bar's edge, so it passes from one to the other with
//! nothing to see. The panda is one actor on the rig, stepped to the
//! latest frame either draws.
//!
//! In the mini form only the waiting square's panda goes out, once it has
//! landed in it (at most 1.6 s): from 44 px to 200. A bar whose group
//! has no seat for it (a done agent in the mini form, or one waiting after
//! another) shows no peek. Only while the pandas travel: neither reduced
//! motion, the power saver, the CPU, nor dots in the rows; else the peek
//! is as before, its surface faded in place by the compositor.
//!
//! Its frame: x from the bar's window-facing edge, outward (toward the
//! windows) positive; y from the bar's top; logical pixels. A panda's
//! place is its feet's: the middle of its drawing's bottom, and its width.

use std::{
    collections::HashMap,
    sync::{Mutex, PoisonError},
    time::{Duration, Instant},
};

use hocus_pandas::rig::Actor;
use iced::{Point, Rectangle, Size, advanced::svg, widget::canvas::Frame};

use crate::clock::motion::bezier;
use crate::pandas::{self, Mood};

/// How long a row takes its new place (the group's slide, 450 ms): the
/// panda rides it there first.
pub const RIDE: Duration = Duration::from_millis(450);
/// How long a group may wait for its row's panda to land (the mini
/// square's drop) before handing it over, and how long the peek waits for
/// a group to hand it over before it draws its panda beside the bar as
/// before.
const LANDS: Duration = Duration::from_millis(1600);
/// Sat again, it settles this long at least, at most, before its row
/// takes it over.
const SETTLES: (Duration, Duration) = (Duration::from_millis(300), Duration::from_millis(2500));
/// The bubble fades in over this once the panda is out, and out over
/// this as it goes back; it comes from this far toward the bar.
const BUBBLE_IN: f32 = 0.26;
const BUBBLE_OUT: f32 = 0.15;
pub const BUBBLE_SLIDE: f32 = 8.0;
/// The curves: its paths (`ease-in-out`) and its growth (`ease-out`,
/// most of it early: it is full size before it lands).
const PATH: (f32, f32, f32, f32) = (0.42, 0.0, 0.58, 1.0);
const GROWS: (f32, f32, f32, f32) = (0.0, 0.0, 0.58, 1.0);
/// The drawing's height for its width.
const TALL: f32 = pandas::BOX.1 / pandas::BOX.0;
/// Its floor mark: `radial-gradient(42% 14% at 50% 94%, rgba(255, 255,
/// 255, 0.13), transparent)` over its slot (as wide as the panda, 40/42
/// as tall).
const FLOOR: &str = "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 42 40\" \
    width=\"42\" height=\"40\"><defs><radialGradient id=\"f\"><stop offset=\"0\" \
    stop-color=\"#fff\" stop-opacity=\"0.13\"/><stop offset=\"1\" stop-color=\"#fff\" \
    stop-opacity=\"0\"/></radialGradient></defs><ellipse cx=\"21\" cy=\"37.6\" rx=\"17.64\" \
    ry=\"5.6\" fill=\"url(#f)\"/></svg>";

// --- The timeline, pure -------------------------------------------------------

/// A leg of its trip.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Leg {
    /// It rides its row to the row's new place.
    Ride,
    /// It crouches, looking toward the windows.
    Crouch,
    /// It hops to the bar's edge (a 14 px arc, leaning 7°).
    Hop,
    /// Beat 1: it leans 13° out over the edge, looking out.
    Lean,
    /// A short crouch.
    Ready,
    /// Beat 2: one jump beside the bar (a 46 px arc), growing to 200 px.
    Jump,
    /// Beside the bar, by its bubble, until it is told to go back.
    Out,
    /// Going back: it crouches, looking at the bar.
    Turn,
    /// It jumps back to the edge (a 40 px arc), shrinking to its seat's
    /// size.
    JumpBack,
    /// It stands on the edge a moment.
    Pause,
    /// It hops into its seat (a 12 px arc), wherever its row is now.
    HopHome,
    /// Sat, it settles.
    Settle,
}

impl Leg {
    /// Whether it is on its way back.
    pub fn back(self) -> bool {
        matches!(
            self,
            Self::Turn | Self::JumpBack | Self::Pause | Self::HopHome | Self::Settle
        )
    }

    /// The arc it jumps and how far it leans on it (degrees, toward the
    /// windows positive), if it is a jump.
    fn arc(self) -> Option<(f32, f32)> {
        match self {
            Self::Hop => Some((14.0, 7.0)),
            Self::Jump => Some((46.0, 8.0)),
            Self::JumpBack => Some((40.0, -6.0)),
            Self::HopHome => Some((12.0, -5.0)),
            _ => None,
        }
    }
}

const fn ms(n: u64) -> Duration {
    Duration::from_millis(n)
}

/// When it goes back: since its start, and whether fast (the crouch
/// 80 ms, the jump 360 ms).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Back {
    pub at: Duration,
    pub fast: bool,
}

/// Its trip's moments, from the start: its ride (none when its row does
/// not move), and when it goes back.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Timeline {
    pub ride: Duration,
    pub back: Option<Back>,
}

/// Where a panda is: its feet, in the bar's frame, and its width.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Feet {
    pub x: f32,
    pub y: f32,
    pub size: f32,
}

impl Feet {
    /// Its square in a surface where the bar's edge is at `edge` and
    /// outward is `out` (±1), the bar's top at `top`: as a row draws a
    /// panda, its drawing in the middle of the square.
    pub fn square(self, edge: f32, out: f32, top: f32) -> Rectangle {
        let x = edge + out * self.x;
        let y = self.y - top;
        Rectangle::new(
            Point::new(
                x - self.size / 2.0,
                y - (self.size + self.size * TALL) / 2.0,
            ),
            Size::new(self.size, self.size),
        )
    }

    /// The feet of a panda drawn in the square `place` of a surface laid
    /// as [`Feet::square`] says.
    pub fn of_square(place: Rectangle, edge: f32, out: f32, top: f32) -> Self {
        Self {
            x: (place.center_x() - edge) * out,
            y: place.y + (place.width + place.width * TALL) / 2.0 + top,
            size: place.width,
        }
    }
}

/// Where its trip goes: its seat (where its row is now), and beside the
/// bar.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Ends {
    pub seat: Feet,
    pub out: Feet,
}

impl Ends {
    /// For a panda sitting at `seat`: beside the bar at its row's height,
    /// 200 px, its box 18 px from the bar (the peek's, kept below the
    /// bar's top).
    pub fn of(seat: Feet) -> Self {
        let size = super::peek::PANDA;
        let middle = seat.y - seat.size * TALL / 2.0;
        let top = (middle - size / 2.0).max(0.0);
        Self {
            seat,
            out: Feet {
                x: super::peek::FROM_BAR + size / 2.0,
                y: top + (size + size * TALL) / 2.0,
                size,
            },
        }
    }

    /// On the edge, standing across it, at its seat's height and size.
    fn edge(&self) -> Feet {
        Feet {
            x: -(self.seat.size * 0.12).max(4.0),
            ..self.seat
        }
    }
}

impl Timeline {
    /// Its legs out, each with how long it lasts.
    fn out(&self) -> [(Leg, Duration); 6] {
        [
            (Leg::Ride, self.ride),
            (Leg::Crouch, ms(140)),
            (Leg::Hop, ms(300)),
            (Leg::Lean, ms(550)),
            (Leg::Ready, ms(100)),
            (Leg::Jump, ms(500)),
        ]
    }

    /// Its legs back.
    fn home(fast: bool) -> [(Leg, Duration); 4] {
        let (turn, jump) = if fast { (80, 360) } else { (160, 480) };
        [
            (Leg::Turn, ms(turn)),
            (Leg::JumpBack, ms(jump)),
            (Leg::Pause, ms(80)),
            (Leg::HopHome, ms(280)),
        ]
    }

    /// How long its way out lasts.
    pub fn out_lasts(&self) -> Duration {
        self.out().iter().map(|(_, d)| *d).sum()
    }

    /// Its leg at `t` from its start, since when in it, and how long it
    /// lasts (none: until told, or until still).
    pub fn at(&self, t: Duration) -> (Leg, Duration, Option<Duration>) {
        let (legs, mut from, open): (&[(Leg, Duration)], Duration, Leg) = match self.back {
            Some(back) if t >= back.at => (&Self::home(back.fast), back.at, Leg::Settle),
            _ => (&self.out(), Duration::ZERO, Leg::Out),
        };
        for &(leg, lasts) in legs {
            if t < from + lasts {
                return (leg, t - from, Some(lasts));
            }
            from += lasts;
        }
        (open, t - from, None)
    }

    /// Where it is at `t`, going between `ends`: on the way back, from
    /// where it was as it turned (clicked on its way out, it does not
    /// jump).
    pub fn feet(&self, t: Duration, ends: &Ends) -> Feet {
        let (leg, into, lasts) = self.at(t);
        let k = lasts.map_or(1.0, |l| {
            into.as_secs_f32() / l.as_secs_f32().max(f32::EPSILON)
        });
        let edge = ends.edge();
        let (from, to) = match leg {
            Leg::Ride | Leg::Crouch => return ends.seat,
            Leg::Hop => (ends.seat, edge),
            Leg::Lean | Leg::Ready => return edge,
            Leg::Jump => (edge, ends.out),
            Leg::Out => return ends.out,
            Leg::Turn => return self.turned(ends),
            Leg::JumpBack => (self.turned(ends), edge),
            Leg::Pause => return edge,
            Leg::HopHome => (edge, ends.seat),
            Leg::Settle => return ends.seat,
        };
        let apex = leg.arc().map_or(0.0, |(apex, _)| apex);
        arc(from, to, apex, k)
    }

    /// Where it was as it turned back.
    fn turned(&self, ends: &Ends) -> Feet {
        let Some(back) = self.back else {
            return ends.out;
        };
        let before = Self {
            back: None,
            ..*self
        };
        before.feet(back.at, ends)
    }

    /// Its bubble's opacity at `t`: in over 260 ms once it is out, out
    /// over 150 ms as it goes back.
    pub fn bubble(&self, t: Duration) -> f32 {
        let out = self.out_lasts();
        let shown = |t: Duration| (t.saturating_sub(out).as_secs_f32() / BUBBLE_IN).min(1.0);
        match self.back {
            Some(back) if t >= back.at => {
                let gone = (t - back.at).as_secs_f32() / BUBBLE_OUT;
                (shown(back.at) - gone).max(0.0)
            }
            _ if t >= out => shown(t),
            _ => 0.0,
        }
    }
}

/// `from` to `to` on a jump `apex` px over the higher of them, `k` of the
/// way (in time): on its eased arc, growing mostly early.
fn arc(from: Feet, to: Feet, apex: f32, k: f32) -> Feet {
    let k = k.clamp(0.0, 1.0);
    let p = bezier(PATH, k);
    let u = 1.0 - p;
    let (cx, cy) = ((from.x + to.x) / 2.0, from.y.min(to.y) - apex);
    Feet {
        x: u * u * from.x + 2.0 * u * p * cx + p * p * to.x,
        y: u * u * from.y + 2.0 * u * p * cy + p * p * to.y,
        size: from.size + (to.size - from.size) * bezier(GROWS, k),
    }
}

// --- The trip under way -----------------------------------------------------------

/// Where its trip is.
#[derive(Debug, Clone)]
enum Phase {
    /// Told to peek out: waiting for a group to hand it its row's panda.
    Waiting { since: Instant },
    /// On its way: its timeline from `start`, its panda on the rig stepped
    /// to `at`, the leg it was in then.
    Going {
        start: Instant,
        line: Timeline,
        actor: Box<Actor>,
        at: Instant,
        leg: Leg,
    },
    /// No group handed it over (a mini form without its square): no
    /// peek shows it, the halo does.
    Nowhere,
}

#[derive(Debug, Clone)]
struct Trip {
    id: u64,
    phase: Phase,
}

static TRIP: Mutex<Option<Trip>> = Mutex::new(None);
/// Its seat as each bar's group last drew it, by bar.
static SEATS: Mutex<Option<HashMap<String, Feet>>> = Mutex::new(None);

fn trip<T>(with: impl FnOnce(&mut Option<Trip>) -> T) -> T {
    with(&mut TRIP.lock().unwrap_or_else(PoisonError::into_inner))
}

fn seats<T>(with: impl FnOnce(&mut HashMap<String, Feet>) -> T) -> T {
    with(
        SEATS
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get_or_insert_with(HashMap::new),
    )
}

/// Whether an agent's panda travels now: the pandas play, the shell is
/// not on the CPU, the rows show pandas.
pub fn travels() -> bool {
    pandas::lively() && !super::peek::card() && super::pandas()
}

/// The windows' way for the rig (its x, left negative): away from the
/// bar's side.
fn toward() -> f32 {
    if crate::side::left() { 1.0 } else { -1.0 }
}

/// Agent `id`'s panda peeks out (`peek`): a group hands it over as it
/// next draws its row. Its own panda already out (its reminder) stays as
/// it is.
pub fn start(id: u64, now: Instant) {
    let changed = trip(|trip| {
        let stays = trip.as_ref().is_some_and(|t| {
            t.id == id
                && match &t.phase {
                    Phase::Going { line, .. } => line.back.is_none(),
                    Phase::Waiting { .. } | Phase::Nowhere => true,
                }
        });
        if stays {
            return false;
        }
        tracing::debug!(id, "the panda leaves its row");
        *trip = Some(Trip {
            id,
            phase: Phase::Waiting { since: now },
        });
        true
    });
    if changed {
        seats(HashMap::clear);
        rows_changed();
    }
}

/// The compositor says it goes back (`peek-back`), `fast` when early.
pub fn back(fast: bool, now: Instant) {
    let ended = trip(|trip| {
        let Some(t) = trip.as_mut() else {
            return false;
        };
        match &mut t.phase {
            Phase::Going {
                start, line, actor, ..
            } if line.back.is_none() => {
                let at = now.saturating_duration_since(*start);
                line.back = Some(Back { at, fast });
                // Its agent changed while it was out: it changes on the
                // way.
                if let Some(mood) = mood_of(t.id)
                    && mood != actor.mood()
                {
                    actor.change(mood);
                }
                tracing::debug!(id = t.id, fast, "the panda goes back to its row");
                false
            }
            Phase::Going { .. } => false,
            Phase::Waiting { .. } | Phase::Nowhere => {
                *trip = None;
                true
            }
        }
    });
    if ended {
        rows_changed();
    }
}

/// The compositor says the peek is over (`no-peek`): a panda on its way
/// home finishes it in the bar; one still out is back at once.
pub fn gone() {
    let ended = trip(|trip| {
        let home = matches!(
            trip.as_ref().map(|t| &t.phase),
            Some(Phase::Going { line, .. }) if line.back.is_some()
        );
        !home && trip.take().is_some()
    });
    if ended {
        rows_changed();
    }
}

/// Agent `id`'s panda's mood now, from its row's look.
fn mood_of(id: u64) -> Option<Mood> {
    let said = super::said();
    let agent = said.agents.iter().find(|a| a.id == id)?;
    Some(pandas::mood(super::Look::of(&agent.state)))
}

/// What the group shows changed: its rows (the kept one) are laid out
/// again.
fn rows_changed() {
    super::draw::stale();
    crate::popover::send(vec![crate::popover::Effect::Wake(
        hocus_link::AGENTS_NAMESPACE,
    )]);
}

/// The agent whose row shows even under "+ N": its panda is out and back.
pub fn kept() -> Option<u64> {
    trip(|trip| trip.as_ref().map(|t| t.id))
}

/// Whether agent `id`'s panda is carried by the trip now: its row draws
/// its seat empty, with its floor mark.
pub fn carries(id: u64) -> bool {
    trip(|trip| {
        trip.as_ref()
            .is_some_and(|t| t.id == id && matches!(t.phase, Phase::Going { .. }))
    })
}

/// Bar `bar`'s group draws agent `id`'s panda at `seat`: the trip keeps
/// its seat, and takes its panda (`actor`) once it is on the ground
/// (`airborne` not, or after 1.6 s), riding its row first if it moves.
pub fn seat(
    bar: &str,
    id: u64,
    seat: Feet,
    actor: impl FnOnce() -> Actor,
    airborne: bool,
    rides: bool,
    now: Instant,
) {
    let took = trip(|trip| {
        let t = trip.as_mut().filter(|t| t.id == id)?;
        seats(|seats| seats.insert(bar.to_owned(), seat));
        let since = match t.phase {
            Phase::Waiting { since } => since,
            // Once its row has taken its place, its peek follows its seat
            // (re-placed only when that moves it); not while it rides: the
            // surface shows nothing yet.
            Phase::Going { leg, .. } => return (leg != Leg::Ride).then_some(()),
            Phase::Nowhere => return None,
        };
        if airborne && now.saturating_duration_since(since) < LANDS {
            return None;
        }
        let line = Timeline {
            ride: if rides { RIDE } else { Duration::ZERO },
            back: None,
        };
        let mut actor = actor();
        cue(&mut actor, Leg::Ride, &line);
        tracing::debug!(id, ride = ?line.ride, "the panda leaves its seat");
        t.phase = Phase::Going {
            start: now,
            line,
            actor: Box::new(actor),
            at: now,
            leg: Leg::Ride,
        };
        Some(())
    });
    if took.is_some() {
        // Its peek beside the bar comes to its seat's height.
        super::peek::moved();
    }
}

/// What the rig does as leg `leg` starts.
fn cue(actor: &mut Actor, leg: Leg, line: &Timeline) {
    let w = toward();
    let fast = line.back.is_some_and(|b| b.fast);
    if let Some((_, lean)) = leg.arc() {
        let lasts = line_lasts(leg, line);
        actor.lean(lean * w, lasts, 0.1);
    }
    match leg {
        Leg::Ride => {
            let ride = line.ride.as_secs_f32();
            actor.look(0.6 * w, -0.1, (ride - 0.25).max(0.0), 0.7);
        }
        Leg::Crouch => {
            actor.crouch(0.14, 1.6);
            actor.look(0.9 * w, -0.1, 0.0, 0.5);
        }
        Leg::Lean => {
            actor.lean(13.0 * w, 0.5, 0.12);
            actor.look(w, -0.3, 0.05, 0.45);
        }
        Leg::Ready => actor.crouch(0.1, 0.0),
        Leg::Out => {
            actor.burst(0.02);
            actor.look(0.2 * w, -0.2, 0.1, 1.2);
        }
        Leg::Turn => {
            actor.look(-w, 0.2, 0.0, 0.6);
            actor.crouch(if fast { 0.08 } else { 0.16 }, 1.8);
        }
        Leg::Hop | Leg::Jump | Leg::JumpBack | Leg::Pause | Leg::HopHome | Leg::Settle => {}
    }
}

/// How long leg `leg` of `line` lasts, in seconds (0 when open).
fn line_lasts(leg: Leg, line: &Timeline) -> f32 {
    let legs = line
        .out()
        .into_iter()
        .chain(Timeline::home(line.back.is_some_and(|b| b.fast)));
    legs.filter(|(l, _)| *l == leg)
        .map(|(_, d)| d.as_secs_f32())
        .next()
        .unwrap_or(0.0)
}

/// How fast it comes down as a jump's leg ends (px a second), over its
/// last sixtieth of a second on the primary bar's path.
fn landing(line: &Timeline, t: Duration, ends: &Ends) -> f32 {
    let before = t.saturating_sub(Duration::from_micros(16_667));
    let (a, b) = (line.feet(before, ends), line.feet(t, ends));
    (b.y - a.y) * 60.0 * pandas::BOX.0 / b.size.max(1.0)
}

/// The trip moves on to `now`: its panda on the rig, its cues as each leg
/// starts, its landings; sat again and still, its row takes it over.
/// Whether it needs frames.
pub fn step(now: Instant) -> bool {
    let ends = seats(|s| s.values().next().copied()).map(Ends::of);
    let (busy, home) = trip(|trip| {
        let Some(t) = trip.as_mut() else {
            return (false, false);
        };
        match &mut t.phase {
            Phase::Waiting { since } => {
                if now.saturating_duration_since(*since) >= LANDS {
                    tracing::debug!(id = t.id, "no group has a seat for the panda: no peek");
                    t.phase = Phase::Nowhere;
                    return (false, false);
                }
                (true, false)
            }
            Phase::Nowhere => (false, false),
            Phase::Going {
                start,
                line,
                actor,
                at,
                leg,
            } => {
                let lively = pandas::lively();
                while *at < now {
                    let t_at = at.saturating_duration_since(*start);
                    let (_, into, lasts) = line.at(t_at);
                    // Up to the next leg's start, or to now.
                    let next = lasts
                        .map(|l| *start + (t_at - into) + l)
                        .filter(|end| *end <= now)
                        .unwrap_or(now);
                    let mut left = next.saturating_duration_since(*at);
                    while !left.is_zero() {
                        let dt = left.min(Duration::from_millis(100));
                        if lively {
                            actor.step(dt);
                        }
                        left -= dt;
                    }
                    *at = next;
                    let (now_leg, _, _) = line.at(at.saturating_duration_since(*start));
                    if now_leg != *leg {
                        // A jump's end lands; turned back in the air, not.
                        if leg.arc().is_some()
                            && (leg.back() || !now_leg.back())
                            && let Some(ends) = ends
                        {
                            let speed = landing(line, at.saturating_duration_since(*start), &ends);
                            actor.land(speed);
                        }
                        *leg = now_leg;
                        cue(actor, now_leg, line);
                    }
                }
                let (leg, into, _) = line.at(now.saturating_duration_since(*start));
                let home = leg == Leg::Settle
                    && (into >= SETTLES.1 || (into >= SETTLES.0 && !actor.moves()));
                (!home && (leg != Leg::Out || actor.moves()), home)
            }
        }
    });
    if home {
        let id = trip(|trip| trip.take().map(|t| t.id));
        tracing::debug!(?id, "the panda is back in its row");
        rows_changed();
        return false;
    }
    busy
}

/// What the trip draws on bar `bar` at `now`: its panda's feet, its
/// timeline's leg, and its bubble's opacity; none when no group carries
/// it there.
pub fn on(bar: &str, now: Instant) -> Option<(Feet, Leg, f32)> {
    let seat = seats(|s| s.get(bar).copied())?;
    trip(|trip| {
        let Some(Trip {
            phase: Phase::Going { start, line, .. },
            ..
        }) = trip.as_ref()
        else {
            return None;
        };
        let t = now.saturating_duration_since(*start);
        let (leg, ..) = line.at(t);
        Some((line.feet(t, &Ends::of(seat)), leg, line.bubble(t)))
    })
}

/// Agent `id`'s seat on bar `bar`, while its trip holds it.
pub fn seat_of(bar: &str, id: u64) -> Option<Feet> {
    if kept() != Some(id) {
        return None;
    }
    seats(|s| s.get(bar).copied())
}

/// The panda at `feet` on a surface whose bar's edge is at `edge`,
/// outward `out` (±1), the bar's top at `top`: a frame of its rig while
/// it moves, else its still drawing; with its drop shadow once it is
/// larger than 100 px, `shadow` wrapping the still drawing at 200 px.
pub fn draw(
    f: &mut Frame,
    feet: Feet,
    (edge, out, top): (f32, f32, f32),
    shadow: Option<fn(Mood) -> svg::Handle>,
) {
    let place = feet.square(edge, out, top);
    let frame = trip(|trip| match trip.as_ref().map(|t| &t.phase) {
        Some(Phase::Going { actor, .. }) => Some((
            actor.mood(),
            actor
                .frame(pandas::dress())
                .filter(|_| pandas::lively())
                .map(|d| (d, feet.size)),
        )),
        _ => None,
    });
    let Some((mood, frame)) = frame else {
        return;
    };
    let shadowed = feet.size > 100.0;
    match frame {
        Some((drawn, size)) => {
            let svg = if shadowed {
                frame_shadow(&drawn.svg, size)
            } else {
                drawn.svg
            };
            f.draw_svg(
                pandas::rig_box(place, drawn.lift),
                svg::Svg::new(svg::Handle::from_memory(svg.into_bytes())).opacity(drawn.alpha),
            );
        }
        None => match shadow.filter(|_| shadowed) {
            Some(shadow) => {
                // The still drawing with its shadow's reach round it, as
                // the peek draws it.
                let reach = super::peek::PANDA_REACH * feet.size / super::peek::PANDA;
                let tall = feet.size * TALL;
                let drawn = Rectangle::new(
                    Point::new(place.x - reach, place.y + (feet.size - tall) / 2.0 - reach),
                    Size::new(feet.size + 2.0 * reach, tall + 2.0 * reach),
                );
                f.draw_svg(drawn, svg::Svg::new(shadow(mood)));
            }
            None => {
                let tall = feet.size * TALL;
                let drawn = Rectangle::new(
                    Point::new(place.x, place.y + (feet.size - tall) / 2.0),
                    Size::new(feet.size, tall),
                );
                f.draw_svg(drawn, svg::Svg::new(pandas::still(mood)));
            }
        },
    }
}

/// Its empty seat's floor mark, in the square `place` where its row draws
/// its panda.
pub fn floor(f: &mut Frame, place: Rectangle, alpha: f32) {
    static FLOOR_SVG: std::sync::OnceLock<svg::Handle> = std::sync::OnceLock::new();
    let handle = FLOOR_SVG.get_or_init(|| svg::Handle::from_memory(FLOOR.as_bytes()));
    let tall = place.width * 40.0 / 42.0;
    let slot = Rectangle::new(
        Point::new(
            place.x,
            place.y + (place.height + place.width * TALL) / 2.0 - tall,
        ),
        Size::new(place.width, tall),
    );
    f.draw_svg(slot, svg::Svg::new(handle.clone()).opacity(alpha));
}

/// A rig's frame with the peek's drop shadow (`0 8px 16px rgba(0, 0, 0,
/// 0.4)`) for a panda `size` px wide; its view box has room for it.
fn frame_shadow(frame: &str, size: f32) -> String {
    let unit = pandas::BOX.0 / size.max(1.0);
    let Some(open) = frame.find('>').map(|at| at + 1) else {
        return frame.to_owned();
    };
    let Some(close) = frame.rfind("</svg>") else {
        return frame.to_owned();
    };
    format!(
        "{}<defs><filter id=\"trip-shadow\" x=\"-50%\" y=\"-50%\" width=\"200%\" \
         height=\"200%\"><feDropShadow dx=\"0\" dy=\"{}\" stdDeviation=\"{}\" \
         flood-color=\"#000\" flood-opacity=\"0.4\"/></filter></defs>\
         <g filter=\"url(#trip-shadow)\">{}</g></svg>",
        &frame[..open],
        8.0 * unit,
        8.0 * unit,
        &frame[open..close],
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sitting() -> Feet {
        Feet {
            x: -160.0,
            y: 300.0,
            size: 60.0,
        }
    }

    /// Its legs out take their times, the ride first when its row moves;
    /// it stays out until told, then comes back the same way, faster when
    /// early, and settles in its seat.
    #[test]
    fn its_legs_out_and_back_take_the_specs_times() {
        let line = Timeline {
            ride: RIDE,
            back: None,
        };
        let legs: Vec<Leg> = [
            0, 449, 450, 589, 590, 889, 890, 1439, 1440, 1539, 1540, 2039,
        ]
        .map(|t| line.at(ms(t)).0)
        .to_vec();
        use Leg::*;
        assert_eq!(
            legs,
            [
                Ride, Ride, Crouch, Crouch, Hop, Hop, Lean, Lean, Ready, Ready, Jump, Jump
            ]
        );
        assert_eq!(line.out_lasts(), ms(2040));
        assert!(line.out_lasts() <= hocus_link::PEEK_TRIP_OUT);
        assert_eq!(line.at(ms(2040)).0, Out);
        assert_eq!(line.at(ms(12_000)).0, Out);
        // Without a ride it goes at once.
        let still = Timeline::default();
        assert_eq!(still.at(ms(0)).0, Crouch);
        // Back after 8 s out.
        let at = ms(10_040);
        let back = Timeline {
            back: Some(Back { at, fast: false }),
            ..line
        };
        let legs: Vec<Leg> = [0, 159, 160, 639, 640, 719, 720, 999, 1000]
            .map(|t| back.at(at + ms(t)).0)
            .to_vec();
        assert_eq!(
            legs,
            [
                Turn, Turn, JumpBack, JumpBack, Pause, Pause, HopHome, HopHome, Settle
            ]
        );
        let fast = Timeline {
            back: Some(Back { at, fast: true }),
            ..line
        };
        let legs: Vec<Leg> = [79, 80, 439, 440, 519, 520, 799, 800]
            .map(|t| fast.at(at + ms(t)).0)
            .to_vec();
        assert_eq!(
            legs,
            [
                Turn, JumpBack, JumpBack, Pause, Pause, HopHome, HopHome, Settle
            ]
        );
        // Its trip home is over before the compositor's surfaces go.
        assert!(ms(1000) < hocus_link::PEEK_TRIP_BACK);
        assert!(ms(800) < hocus_link::PEEK_TRIP_BACK_FAST);
        assert!(Settle.back() && !Out.back());
    }

    /// It sits in its seat, stands across the bar's edge, leans there,
    /// then lands beside the bar at 200 px, 18 px from it at its row's
    /// height, full size before it lands; back, it shrinks to its seat's
    /// size on the edge, then sits wherever its row is now.
    #[test]
    fn its_path_goes_from_its_seat_over_the_edge_to_beside_the_bar_and_back() {
        let line = Timeline {
            ride: RIDE,
            back: None,
        };
        let ends = Ends::of(sitting());
        assert_eq!(line.feet(ms(100), &ends), sitting());
        assert_eq!(line.feet(ms(500), &ends), sitting());
        // On the edge: across it, at its seat's height and size.
        let edge = line.feet(ms(1000), &ends);
        assert_eq!((edge.x, edge.y, edge.size), (-7.2, 300.0, 60.0));
        // The hop arcs up, and goes toward the edge.
        let hop = line.feet(ms(740), &ends);
        assert!(
            hop.y < 300.0 - 5.0 && hop.x > -160.0 && hop.x < -7.2,
            "{hop:?}"
        );
        // Beside the bar: 200 px, its box 18 px out, at its row's height.
        let out = line.feet(ms(2040), &ends);
        assert_eq!(out.size, 200.0);
        assert_eq!(out.x, 18.0 + 100.0);
        let middle = 300.0 - 60.0 * TALL / 2.0;
        let box_middle = out.y - 200.0 * TALL / 2.0;
        assert!((box_middle - middle).abs() < 0.01, "{out:?}");
        // Most of its growth early: past half of it at 40 % of the jump.
        let jump = line.feet(ms(1540 + 200), &ends);
        assert!(jump.size > 130.0, "{jump:?}");
        assert!(line.feet(ms(1540 + 490), &ends).size > 199.0);
        // Back: from where it was, to the edge at its seat's size.
        let at = ms(10_040);
        let back = Timeline {
            back: Some(Back { at, fast: false }),
            ..line
        };
        assert_eq!(back.feet(at + ms(80), &ends), out);
        let on_edge = back.feet(at + ms(650), &ends);
        assert_eq!((on_edge.x, on_edge.size), (-7.2, 60.0));
        // Its row moved meanwhile: it hops into the seat where it is now.
        let moved = Ends::of(Feet {
            y: 368.0,
            ..sitting()
        });
        assert_eq!(back.feet(at + ms(1000), &moved).y, 368.0);
        assert_eq!(back.feet(at + ms(3000), &moved), moved.seat);
    }

    /// Clicked on its way out, it goes back from where it is: it does not
    /// jump.
    #[test]
    fn going_back_early_it_starts_from_where_it_is() {
        let ends = Ends::of(sitting());
        let line = Timeline::default();
        let at = ms(1200);
        let was = line.feet(at, &ends);
        let back = Timeline {
            back: Some(Back { at, fast: true }),
            ..line
        };
        assert_eq!(back.feet(at, &ends), was);
        assert_eq!(back.feet(at + ms(40), &ends), was);
        let jumping = back.feet(at + ms(80) + ms(1), &ends);
        assert!((jumping.x - was.x).abs() < 1.0, "{jumping:?} from {was:?}");
    }

    /// Its bubble fades in once it is out (260 ms), out as it goes back
    /// (150 ms), from however shown it was.
    #[test]
    fn its_bubble_fades_in_once_out_and_out_as_it_goes_back() {
        let line = Timeline::default();
        let out = line.out_lasts();
        assert_eq!(line.bubble(ms(0)), 0.0);
        assert_eq!(line.bubble(out - ms(1)), 0.0);
        assert!((line.bubble(out + ms(130)) - 0.5).abs() < 0.01);
        assert_eq!(line.bubble(out + ms(260)), 1.0);
        let at = out + ms(8000);
        let back = Timeline {
            back: Some(Back { at, fast: false }),
            ..line
        };
        assert_eq!(back.bubble(at), 1.0);
        assert!(back.bubble(at + ms(75)) < 0.51);
        assert_eq!(back.bubble(at + ms(150)), 0.0);
        // Sent back before it was out: no bubble at all.
        let early = Timeline {
            back: Some(Back {
                at: ms(500),
                fast: true,
            }),
            ..line
        };
        assert_eq!(early.bubble(ms(600)), 0.0);
    }

    /// A panda's square and its feet are one another's, on a bar either
    /// side.
    #[test]
    fn a_square_and_its_feet_agree_on_either_side() {
        for (edge, out) in [(-1.0, -1.0), (195.0, 1.0)] {
            let feet = Feet {
                x: -30.0,
                y: 240.0,
                size: 42.0,
            };
            let place = feet.square(edge, out, 100.0);
            assert_eq!(place.size(), Size::new(42.0, 42.0));
            let back = Feet::of_square(place, edge, out, 100.0);
            assert!((back.x - feet.x).abs() < 1e-3 && (back.y - feet.y).abs() < 1e-3);
        }
    }

    /// The trip under way: told to peek out, it waits for a group to hand
    /// it its row's panda (not while it is in the air, at most 1.6 s),
    /// rides and goes; its row shows meanwhile; told back, it comes home
    /// and its row takes it over once it is still.
    #[test]
    fn under_way_it_waits_for_its_panda_then_travels_and_comes_home() {
        let t0 = Instant::now();
        start(7, t0);
        assert_eq!(kept(), Some(7));
        assert!(!carries(7));
        // In the air: not yet.
        let bar = "test-bar";
        seat(
            bar,
            7,
            sitting(),
            || Actor::still(Mood::Waiting),
            true,
            false,
            t0 + ms(100),
        );
        assert!(!carries(7));
        seat(
            bar,
            7,
            sitting(),
            || Actor::still(Mood::Waiting),
            false,
            false,
            t0 + ms(200),
        );
        assert!(carries(7));
        let start_at = t0 + ms(200);
        let mut now = start_at;
        while now < start_at + ms(1600) {
            now += ms(16);
            assert!(step(now));
        }
        let (feet, leg, bubble) = on(bar, now).expect("drawn");
        assert_eq!(leg, Leg::Out);
        assert!(bubble < 0.1, "{bubble}");
        assert_eq!(feet.size, 200.0);
        back(true, now);
        let mut home = None;
        for _ in 0..400 {
            now += ms(16);
            if !step(now) && kept().is_none() {
                home = Some(now);
                break;
            }
        }
        let home = home.expect("home");
        let took = home.saturating_duration_since(start_at + ms(1600));
        assert!(took >= ms(800 + 300) && took <= ms(800 + 2600), "{took:?}");
        assert!(!carries(7));
        assert_eq!(kept(), None);
    }
}
