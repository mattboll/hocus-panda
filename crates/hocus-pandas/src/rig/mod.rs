//! The pandas animated with a cut-out rig (#946 pass 2, bar.md §7 A):
//! each still drawing cut into parts on pivots ([`cut`]), the parts moved
//! with springs and eased arcs as 2D cut-out animation does. Nothing
//! drawn changes; at rest the rig draws the still drawing exactly, and
//! nothing more is drawn: [`Actor::frame`] gives none.
//!
//! A change of mood is one choreography for every change, tuned per
//! target (the anticipation, the eyes shut while the expression swaps,
//! the arms on arcs from the shoulders, the hat on its arc, the props
//! leaving and coming, the burst of the props' own motion), then the
//! parts settle on their springs. An [`Actor`] is stepped by the time
//! that passed (at 240 Hz inside a step, the same motion at 60 or 30
//! frames a second) and written as an SVG frame while it moves.
//!
//! Units are the drawing's (126 wide); a panda's size in pixels only
//! scales it.

mod cut;

use std::{f32::consts::TAU, sync::OnceLock, time::Duration};

use crate::{Anim, Dress, Ease, Mood, Part, SETTLE, Secretary};
use cut::{Cut, Layer};

/// Around a frame, the room the rig moves in (drawing units, each side):
/// a frame's view box is the drawing's grown by it, so a hop, a stretch or
/// a tossed hat is not cut off. Drawn as large, around the same place.
pub const MARGIN: f32 = 48.0;

/// The springs' step inside a frame.
const SUB: f32 = 1.0 / 240.0;

const FEET: (f32, f32) = (60.0, 115.0);
const HIP: (f32, f32) = (60.0, 108.0);
const NECK: (f32, f32) = (60.0, 80.0);
const EAR_L: (f32, f32) = (44.0, 38.0);
const EAR_R: (f32, f32) = (77.0, 40.0);
/// The eyes' line, the blink squashes them onto it.
const EYES: f32 = 52.0;
/// The shoulders: the left arm's (0), the right's (1).
fn shoulder(side: usize) -> (f32, f32) {
    if side == 0 {
        (46.0, 80.0)
    } else {
        (74.0, 80.0)
    }
}
/// The hop of §7 A (4 px up at a 42 px row, then 2 px) as physics:
/// gravity and a bounce, in drawing units (3 a pixel at 42 px).
const GRAVITY: f32 = 900.0;
const HOP: f32 = 12.0;
const BOUNCE: f32 = std::f32::consts::FRAC_1_SQRT_2;
/// A resting panda, dimmed in its row.
pub const ASLEEP: f32 = 0.55;

/// The moods' drawings cut, in [`Mood::ALL`]'s order.
fn cuts() -> &'static [Cut; 6] {
    static CUTS: OnceLock<[Cut; 6]> = OnceLock::new();
    CUTS.get_or_init(|| Mood::ALL.map(|m| cut::cut(m.still())))
}

/// The secretary's drawings cut: calm, waiting, stuck.
fn secretary_cuts() -> &'static [Cut; 3] {
    static CUTS: OnceLock<[Cut; 3]> = OnceLock::new();
    CUTS.get_or_init(|| {
        [Secretary::Calm, Secretary::Waiting, Secretary::Stuck].map(|s| cut::cut(s.still()))
    })
}

/// The secretary's three rings (4.6): the waiting panda's two rings, in
/// her ear's amber, sent out while she radiates.
fn secretary_rings() -> &'static str {
    static RINGS: OnceLock<String> = OnceLock::new();
    RINGS.get_or_init(|| {
        cut_of(Mood::Waiting)
            .with_head
            .iter()
            .filter(|raw| raw.contains("id=\"ring1\""))
            .map(|raw| raw.replace("stroke=\"#7BC47F\"", "stroke=\"#F5B44A\""))
            .collect()
    })
}

/// Her rings going out, 0.8 s each, over 2.4 s.
const SECRETARY_RINGS: [Part; 2] = [
    crate::part("ring1", Anim::Ring, 0.8, Ease::Out, 0.0, (85.0, 33.0)),
    crate::part("ring2", Anim::Ring, 0.8, Ease::Out, 0.4, (85.0, 33.0)),
];

/// Her mood as the rig keeps it: the agents' moods stand for hers
/// (calm as done: awake, not dimmed).
fn secretary_mood(s: Secretary) -> Mood {
    match s {
        Secretary::Calm => Mood::Done,
        Secretary::Waiting => Mood::Waiting,
        Secretary::Stuck => Mood::Stuck,
    }
}

/// Who the rig draws: an agent's panda, or the secretary (4.6).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Who {
    Agent,
    Secretary,
}

fn cut_of(mood: Mood) -> &'static Cut {
    let [waiting, stuck, done, working, resting, wink] = cuts();
    match mood {
        Mood::Waiting => waiting,
        Mood::Stuck => stuck,
        Mood::Done => done,
        Mood::Working => working,
        Mood::Resting => resting,
        Mood::Wink => wink,
    }
}

/// Where a mood's hat goes with the body: on the head, in the left hand,
/// or held out before it.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Attach {
    Head,
    LeftHand,
    Torso,
}

fn attach(mood: Mood) -> Attach {
    match mood {
        Mood::Working | Mood::Stuck | Mood::Resting => Attach::Head,
        Mood::Wink | Mood::Done => Attach::LeftHand,
        Mood::Waiting => Attach::Torso,
    }
}

// --- Curves and springs ------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Curve {
    /// `cubic-bezier(.45,.05,.3,1)`: the arms' and the hat's arcs.
    Soft,
    InOut,
    In,
    Out,
}

impl Curve {
    fn at(self, x: f32) -> f32 {
        let c = match self {
            Self::Soft => (0.45, 0.05, 0.3, 1.0),
            Self::InOut => (0.42, 0.0, 0.58, 1.0),
            Self::In => (0.42, 0.0, 1.0, 1.0),
            Self::Out => (0.0, 0.0, 0.58, 1.0),
        };
        crate::bezier(c, x.clamp(0.0, 1.0))
    }
}

fn smooth(x: f32) -> f32 {
    let x = x.clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

fn out_back(x: f32, s: f32) -> f32 {
    let x = x.clamp(0.0, 1.0) - 1.0;
    1.0 + (s + 1.0) * x.powi(3) + s * x * x
}

fn lerp(a: f32, b: f32, k: f32) -> f32 {
    a + (b - a) * k
}

/// A damped spring: where it is, how fast it goes, its stiffness and its
/// damping.
#[derive(Debug, Clone, Copy, Default)]
struct Spring {
    x: f32,
    v: f32,
    k: f32,
    c: f32,
}

impl Spring {
    /// Its frequency (Hz) and damping ratio.
    fn new(hz: f32, ratio: f32) -> Self {
        Self {
            x: 0.0,
            v: 0.0,
            k: (TAU * hz).powi(2),
            c: 2.0 * ratio * TAU * hz,
        }
    }

    fn at(hz: f32, ratio: f32, x: f32) -> Self {
        Self {
            x,
            ..Self::new(hz, ratio)
        }
    }

    fn step(&mut self, h: f32, target: f32) {
        let a = -self.k * (self.x - target) - self.c * self.v;
        self.v += a * h;
        self.x += self.v * h;
    }

    fn calm(&self, target: f32, e: f32) -> bool {
        (self.x - target).abs() < e && self.v.abs() < e * 8.0
    }
}

/// The body's springs (frequency, damping ratio as the spec's).
#[derive(Debug, Clone, Copy)]
struct Body {
    squash: Spring,
    neck: Spring,
    tilt: Spring,
    ear_l: Spring,
    ear_r: Spring,
    lean: Spring,
    /// The look: the head's (x, y), the eyes' (x, y).
    head_x: Spring,
    head_y: Spring,
    eyes_x: Spring,
    eyes_y: Spring,
    arm_l: Spring,
    arm_r: Spring,
    hat: Spring,
}

impl Body {
    fn new() -> Self {
        Self {
            squash: Spring::new(3.1, 0.3),
            neck: Spring::new(4.0, 0.42),
            tilt: Spring::new(2.6, 0.45),
            ear_l: Spring::new(3.3, 0.16),
            ear_r: Spring::new(3.3, 0.16),
            lean: Spring::new(2.1, 0.38),
            head_x: Spring::new(2.2, 0.8),
            head_y: Spring::new(2.2, 0.8),
            eyes_x: Spring::new(7.0, 0.9),
            eyes_y: Spring::new(7.0, 0.9),
            arm_l: Spring::new(2.8, 0.32),
            arm_r: Spring::new(2.8, 0.32),
            hat: Spring::new(2.4, 0.25),
        }
    }

    fn calm(&self) -> bool {
        let (big, small) = (0.02, 0.004);
        [
            (self.squash, big),
            (self.neck, big),
            (self.tilt, big),
            (self.ear_l, big),
            (self.ear_r, big),
            (self.lean, small),
            (self.head_x, small),
            (self.head_y, small),
            (self.eyes_x, small),
            (self.eyes_y, small),
            (self.arm_l, big),
            (self.arm_r, big),
            (self.hat, big),
        ]
        .iter()
        .all(|(s, e)| s.calm(0.0, *e))
    }
}

// --- Poses ---------------------------------------------------------------------

/// An arm from its shoulder: its angle (degrees) and reach, its radii and
/// its turn.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Arm {
    a: f32,
    d: f32,
    rx: f32,
    ry: f32,
    rot: f32,
}

fn polar(side: usize, [x, y, rx, ry, rot]: [f32; 5]) -> Arm {
    let (sx, sy) = shoulder(side);
    let (dx, dy) = (x - sx, y - sy);
    let mut a = dy.atan2(dx).to_degrees();
    if side == 0 {
        a = (a + 360.0).rem_euclid(360.0);
    }
    Arm {
        a,
        d: dx.hypot(dy),
        rx,
        ry,
        rot,
    }
}

fn unpolar(side: usize, a: f32, d: f32) -> (f32, f32) {
    let (sx, sy) = shoulder(side);
    let r = a.to_radians();
    (sx + r.cos() * d, sy + r.sin() * d)
}

fn rotated((x, y): (f32, f32), (cx, cy): (f32, f32), deg: f32) -> (f32, f32) {
    let (sin, cos) = deg.to_radians().sin_cos();
    let (x, y) = (x - cx, y - cy);
    (cx + x * cos - y * sin, cy + x * sin + y * cos)
}

// --- A change's timing -----------------------------------------------------------

/// A part of a change: its delay, its duration (s), its curve.
#[derive(Debug, Clone, Copy)]
struct Span(f32, f32, Curve);

impl Span {
    fn end(self) -> f32 {
        self.0 + self.1
    }

    fn at(self, t: f32) -> f32 {
        self.2.at((t - self.0) / self.1)
    }
}

/// How a change unfolds: the body leads, the head follows, the arms and
/// the hat trail. The blink: shut from, shut for, swap at, open over.
#[derive(Debug, Clone, Copy)]
struct Timing {
    antic: f32,
    blink: [f32; 4],
    arms: Span,
    hat: Span,
    ear: Span,
    bow: Span,
    dim: Span,
    props_out: Span,
    props_in: Span,
    fx_out: Span,
    fx_in: Span,
    burst: f32,
}

impl Timing {
    fn end(&self) -> f32 {
        [
            self.hat.end(),
            self.arms.end(),
            self.dim.end(),
            self.props_in.end(),
            self.blink[2] + self.blink[3],
            self.fx_in.end(),
        ]
        .into_iter()
        .fold(0.0, f32::max)
    }
}

const BASE: Timing = Timing {
    antic: 0.1,
    blink: [0.02, 0.08, 0.1, 0.1],
    arms: Span(0.1, 0.36, Curve::Soft),
    hat: Span(0.13, 0.44, Curve::Soft),
    ear: Span(0.1, 0.3, Curve::InOut),
    bow: Span(0.1, 0.25, Curve::InOut),
    dim: Span(0.25, 0.7, Curve::InOut),
    props_out: Span(0.0, 0.22, Curve::In),
    props_in: Span(0.14, 0.42, Curve::Out),
    fx_out: Span(0.0, 0.14, Curve::In),
    fx_in: Span(0.2, 0.2, Curve::Out),
    burst: 0.3,
};
const TO_REST: Timing = Timing {
    antic: 0.0,
    blink: [0.05, 0.4, 1.05, 0.15],
    arms: Span(0.3, 0.7, Curve::Soft),
    hat: Span(0.42, 0.85, Curve::Soft),
    ear: Span(0.3, 0.8, Curve::InOut),
    bow: Span(0.0, 0.01, Curve::InOut),
    dim: Span(0.9, 0.9, Curve::InOut),
    props_out: Span(0.0, 0.3, Curve::In),
    props_in: Span(0.2, 0.5, Curve::Out),
    fx_out: Span(0.0, 0.2, Curve::In),
    fx_in: Span(0.9, 0.3, Curve::Out),
    burst: 0.9,
};
const FROM_REST: Timing = Timing {
    antic: 0.08,
    blink: [0.0, 0.03, 0.04, 0.4],
    arms: Span(0.14, 0.38, Curve::Soft),
    hat: Span(0.04, 0.42, Curve::Soft),
    ear: Span(0.05, 0.3, Curve::InOut),
    bow: Span(0.0, 0.2, Curve::InOut),
    dim: Span(0.0, 0.3, Curve::Out),
    props_out: Span(0.0, 0.2, Curve::In),
    props_in: Span(0.16, 0.42, Curve::Out),
    fx_out: Span(0.0, 0.2, Curve::In),
    fx_in: Span(0.25, 0.2, Curve::Out),
    burst: 0.34,
};

/// A change under way: from, to, since when.
#[derive(Debug, Clone, Copy)]
struct Change {
    from: Mood,
    t0: f32,
    timing: &'static Timing,
}

/// What a body part holds for a while: the squash, the neck, the tilt,
/// the lean, the look.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Key {
    Squash,
    Neck,
    Tilt,
    /// The body's lean from the hips (degrees; the peek's trip, #1038).
    Lean,
    LookX,
    LookY,
}

#[derive(Debug, Clone, Copy)]
struct Hold {
    key: Key,
    v: f32,
    a: f32,
    b: f32,
    ramp: f32,
}

impl Hold {
    /// How much of it holds at `t`: eased in over its ramp, out after.
    fn at(&self, t: f32) -> f32 {
        if t < self.a || t > self.b + self.ramp {
            return 0.0;
        }
        let i = smooth((t - self.a) / self.ramp);
        let o = if t > self.b {
            1.0 - smooth((t - self.b) / self.ramp)
        } else {
            1.0
        };
        i * o
    }
}

/// What happens later in a change.
#[derive(Debug, Clone, Copy)]
enum Act {
    TakeOff(f32),
    Jump(f32, f32),
    KickEars(f32),
    /// Done's arms pumping on its second jump.
    Pump,
    /// Its burst, after an arrival has looked round.
    Burst,
    /// Leaving: it bows, then hops out of its row and falls, then is gone.
    Bow,
    FallOut,
    Gone,
}

/// Whether it is in its row, falling out of it (leaving), or gone.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Exit {
    Here,
    Falling,
    Gone,
}

/// How far below its place a panda falling out of its row is gone
/// (drawing units): it fades over that.
const FALL_FADE: f32 = 30.0;

/// The props' own motion (the pass 1 burst's, kept for the drawing's
/// props only): since when, for how long.
#[derive(Debug, Clone, Copy)]
struct Burst {
    mood: Mood,
    t0: f32,
    window: f32,
    lasts: f32,
}

/// The parts of the burst the rig keeps: the props. The body's own motion
/// (typing, the hat's sway and toss, breathing, the wave) is the rig's;
/// a sleeper's hat is over its eyes, its star does not twinkle.
fn props(mood: Mood) -> impl Iterator<Item = &'static Part> {
    mood.parts().iter().filter(move |p| {
        !matches!(p.id, "paw-l" | "paw-r" | "swing" | "toss" | "body")
            && !(mood == Mood::Resting && p.id == "spark")
    })
}

fn window(mood: Mood) -> f32 {
    match mood {
        Mood::Resting => 4.0,
        Mood::Wink => 2.2,
        _ => 2.6,
    }
}

/// When a part's cycles in `window` end.
fn ends(p: &Part, window: f32) -> f32 {
    let cycles = ((window - p.phase) / p.period).floor();
    if cycles >= 1.0 {
        p.phase + cycles * p.period
    } else {
        window.max(p.phase)
    }
}

// --- The actor -------------------------------------------------------------------------

/// A panda on the rig: its mood, and how each part moves now.
#[derive(Debug, Clone)]
pub struct Actor {
    mood: Mood,
    /// Seconds since it was made.
    t: f32,
    change: Option<Change>,
    burst: Option<Burst>,
    holds: Vec<Hold>,
    later: Vec<(f32, Act)>,
    /// The root's height (up negative) and speed, in the air or not.
    y: f32,
    vy: f32,
    air: bool,
    vy_before: f32,
    body: Body,
    /// The arms' followers (angle, reach) and the hat's (x, y, turn).
    arms: [(Spring, Spring); 2],
    hat: [Spring; 3],
    sway: f32,
    tap: [f32; 2],
    toss: Option<(f32, f32)>,
    wave: f32,
    moving: bool,
    /// The acceleration its row gave it since the last step (a slide).
    push: f32,
    /// Landings since it dropped in (an arrival), and how much stronger
    /// its gravity is then.
    landed: Option<u32>,
    gravity: f32,
    exit: Exit,
    who: Who,
}

/// What [`Actor::base`] gives: the arms' targets, their layers, the hat's
/// share of its way, the moods it goes between, the face shown, the blink.
struct Base {
    arms: [Arm; 2],
    layers: [Layer; 2],
    hat: f32,
    from: Mood,
    to: Mood,
    face: Mood,
    blink: f32,
}

/// The head's place and turn.
#[derive(Clone, Copy)]
struct Head {
    x: f32,
    y: f32,
    r: f32,
}

impl Actor {
    /// A panda at rest in `mood`: its still drawing.
    pub fn still(mood: Mood) -> Self {
        let mut actor = Self {
            mood,
            t: 0.0,
            change: None,
            burst: None,
            holds: Vec::new(),
            later: Vec::new(),
            y: 0.0,
            vy: 0.0,
            air: false,
            vy_before: 0.0,
            body: Body::new(),
            arms: [(Spring::new(4.2, 0.48), Spring::new(4.2, 0.6)); 2],
            hat: [
                Spring::new(4.6, 0.5),
                Spring::new(4.6, 0.5),
                Spring::new(4.0, 0.42),
            ],
            sway: 0.0,
            tap: [0.0; 2],
            toss: None,
            wave: 0.0,
            moving: false,
            push: 0.0,
            landed: None,
            gravity: 1.0,
            exit: Exit::Here,
            who: Who::Agent,
        };
        actor.rest();
        actor
    }

    /// The secretary at rest in `mood`: her still drawing.
    pub fn secretary(mood: Secretary) -> Self {
        let mut actor = Self::still(secretary_mood(mood));
        actor.who = Who::Secretary;
        actor.rest();
        actor
    }

    /// The secretary's mood becomes `to`: her ear's colour turns over
    /// 300 ms as she blinks; waiting, her ear twitches and her head
    /// dips. No hop: her rings and hops come with the halo's wave
    /// ([`Actor::radiate`]).
    pub fn becomes(&mut self, to: Secretary) {
        let to = secretary_mood(to);
        if self.mood == to {
            return;
        }
        self.change = Some(Change {
            from: self.mood,
            t0: self.t,
            timing: &BASE,
        });
        self.mood = to;
        if to == Mood::Waiting {
            self.hold(Key::Neck, -1.2, 0.0, 0.5, 0.15);
            self.kick_ears(-260.0);
        }
        self.burst = None;
        self.moving = true;
    }

    /// The secretary radiates (someone waits, as the halo's wave passes
    /// her): her three rings go out of her ear and she hops twice, 0.62 s
    /// apart, `apex` units then a little less.
    pub fn radiate(&mut self, apex: f32) {
        self.burst = Some(Burst {
            mood: Mood::Waiting,
            t0: self.t,
            window: 2.4,
            lasts: 2.4 + SETTLE.as_secs_f32(),
        });
        self.jump(apex, 0.08);
        self.after(0.62, Act::Jump(apex * 0.77, 0.07));
        self.moving = true;
    }

    fn cut(&self, mood: Mood) -> &'static Cut {
        match self.who {
            Who::Agent => cut_of(mood),
            Who::Secretary => {
                let [calm, waiting, stuck] = secretary_cuts();
                match mood {
                    Mood::Waiting => waiting,
                    Mood::Stuck => stuck,
                    _ => calm,
                }
            }
        }
    }

    /// The parts its burst in `mood` moves: the props', or her rings.
    fn parts(&self, mood: Mood) -> Vec<&'static Part> {
        match self.who {
            Who::Agent => props(mood).collect(),
            Who::Secretary if mood == Mood::Waiting => SECRETARY_RINGS.iter().collect(),
            Who::Secretary => Vec::new(),
        }
    }

    pub fn mood(&self) -> Mood {
        self.mood
    }

    /// Whether it moves: a frame is drawn for it.
    pub fn moves(&self) -> bool {
        self.moving
    }

    /// Its mood becomes `to`: the change's choreography, tuned for it;
    /// the same mood replays it ([`Actor::replay`]).
    pub fn change(&mut self, to: Mood) {
        if self.mood == to {
            self.replay();
            return;
        }
        self.become_(to, true);
    }

    /// Its mood becomes `to` (another), hopping if `hop` and the mood
    /// hops.
    fn become_(&mut self, to: Mood, hop: bool) {
        let from = self.mood;
        let timing = if to == Mood::Resting {
            &TO_REST
        } else if from == Mood::Resting {
            &FROM_REST
        } else {
            &BASE
        };
        self.change = Some(Change {
            from,
            t0: self.t,
            timing,
        });
        self.mood = to;
        match to {
            Mood::Stuck => {
                // A flinch, then the shoulders sag and the head shakes
                // no, slowly.
                self.body.squash.v -= 0.9;
                self.body.neck.v += 30.0;
                self.kick_ears(200.0);
                self.hold(Key::Squash, -0.045, 0.15, 1.9, 0.35);
                self.hold(Key::Neck, 2.2, 0.15, 1.9, 0.35);
                self.hold(Key::Tilt, -5.0, 0.3, 1.8, 0.4);
                for i in 0..4 {
                    let side = if i % 2 == 1 { 0.45 } else { -0.45 };
                    let at = 0.55 + i as f32 * 0.22;
                    self.hold(Key::LookX, side, at, at + 0.05, 0.1);
                }
            }
            Mood::Resting => {
                // A breath in, a long breath out, the head nods off.
                self.hold(Key::Squash, 0.05, 0.0, 0.55, 0.35);
                self.hold(Key::Squash, -0.035, 0.75, 2.2, 0.6);
                self.hold(Key::Neck, 1.6, 0.6, 3.6, 0.7);
                self.hold(Key::Tilt, 6.0, 0.8, 3.6, 0.8);
            }
            _ => {
                let apex = if to == Mood::Done { HOP * 1.6 } else { HOP };
                if hop {
                    self.jump(apex, timing.antic);
                }
                match to {
                    Mood::Waiting => {
                        self.hold(Key::LookY, -0.55, 0.2, 2.4, 0.25);
                        self.hold(Key::Tilt, 7.0, 0.35, 1.7, 0.3);
                        self.after(0.12, Act::KickEars(-320.0));
                    }
                    Mood::Working => {
                        self.hold(Key::LookY, 0.6, 0.25, 3.1, 0.3);
                        self.hold(Key::Neck, 0.8, 0.3, 3.1, 0.3);
                    }
                    Mood::Done => {
                        self.hold(Key::LookY, -0.4, 0.2, 2.6, 0.3);
                        self.after(1.25, Act::Jump(HOP * 0.9, 0.09));
                        self.after(1.3, Act::Pump);
                    }
                    Mood::Wink => self.hold(Key::Tilt, -5.0, 0.1, 1.6, 0.3),
                    _ => {}
                }
            }
        }
        self.start_burst(timing.burst);
        self.moving = true;
    }

    /// Its mood played again (the pointer coming over it): a smaller hop,
    /// its burst.
    pub fn replay(&mut self) {
        self.jump(HOP * 0.7, 0.07);
        self.start_burst(0.15);
        self.moving = true;
    }

    /// Its burst played in place, without a hop: the empty state's panda
    /// as its surface opens (the wink's wave of its hat).
    pub fn greet(&mut self) {
        self.burst(0.12);
    }

    /// It looks toward `(x, y)` (-1 to 1 each, the screen's way: y down)
    /// from `delay` s for `hold` s: its eyes first, then its head.
    pub fn look(&mut self, x: f32, y: f32, delay: f32, hold: f32) {
        self.hold(Key::LookX, x, delay, delay + hold, 0.12);
        self.hold(Key::LookY, y, delay, delay + hold, 0.12);
        self.moving = true;
    }

    /// Its row moves it with `acc` (drawing units a second squared): its
    /// ears and its head lag and settle.
    pub fn push(&mut self, acc: f32) {
        self.push += acc;
        if acc.abs() > 60.0 {
            self.moving = true;
        }
    }

    /// Its agent left: it takes the wink pose and waves its hat (1.35 s),
    /// bows (0.25 s), hops and falls out of its place, fading over its
    /// height, gone by 2.4 s; it does not come back ([`Actor::gone`]).
    pub fn leave(&mut self) {
        if self.mood == Mood::Wink {
            self.start_burst(0.1);
        } else {
            self.become_(Mood::Wink, false);
        }
        self.hold(Key::LookX, -0.3, 0.3, 1.3, 0.2);
        self.after(1.35, Act::Bow);
        self.after(1.65, Act::FallOut);
        self.after(2.4, Act::Gone);
        self.moving = true;
    }

    /// It crouches for `secs` (squash -0.1, its neck dipping `neck`): the
    /// anticipation of a hop it does not make itself, the peek's trip
    /// carrying it (#1038).
    pub fn crouch(&mut self, secs: f32, neck: f32) {
        let ramp = (secs * 0.35).min(0.05);
        self.hold(Key::Squash, -0.1, 0.0, secs, ramp);
        if neck != 0.0 {
            self.hold(Key::Neck, neck, 0.0, secs, ramp);
        }
        self.moving = true;
    }

    /// It leans `degrees` from its hips (negative: toward its left) for
    /// `secs`, eased in and out over `ramp`.
    pub fn lean(&mut self, degrees: f32, secs: f32, ramp: f32) {
        self.hold(Key::Lean, degrees, 0.0, secs, ramp);
        self.moving = true;
    }

    /// It lands from a jump it did not make itself (the peek's path),
    /// coming down at `speed` drawing units a second: it squashes, its
    /// neck dips, its ears and hat follow through.
    pub fn land(&mut self, speed: f32) {
        let v = speed.abs().min(400.0);
        self.body.squash.v -= v * 0.012 + 0.6;
        self.body.neck.v += v * 0.04 + 2.0;
        self.kick_ears(-v * 0.6 - 30.0);
        self.body.hat.v += v * 0.2 + 20.0;
        self.moving = true;
    }

    /// Its mood's burst played in place, from `delay` s, without a hop.
    pub fn burst(&mut self, delay: f32) {
        self.start_burst(delay);
        self.moving = true;
    }

    /// Whether it is in the air (dropping into its place, a hop).
    pub fn airborne(&self) -> bool {
        self.moving && self.air
    }

    /// How high it is off its place now (drawing units, up negative).
    pub fn rise(&self) -> f32 {
        if self.moving { self.y } else { 0.0 }
    }

    /// Whether it left (fell out of its place): nothing of it is drawn.
    pub fn gone(&self) -> bool {
        self.exit == Exit::Gone
    }

    /// The halo's wave lifts it `height` drawing units (§6): it hops
    /// that high, its ears flapping.
    pub fn lift(&mut self, height: f32) {
        if self.exit != Exit::Here {
            return;
        }
        self.vy = -(2.0 * GRAVITY * self.gravity * height).sqrt();
        self.air = true;
        self.kick_ears(-140.0);
        self.moving = true;
    }

    /// It arrives: it drops into its place from `height` units above
    /// (gravity three times as strong), bounces, looks left then right,
    /// then plays its burst.
    pub fn arrive(&mut self, height: f32) {
        self.y = -height;
        self.vy = 0.0;
        self.air = true;
        self.landed = Some(0);
        self.gravity = 3.0;
        self.moving = true;
    }

    /// `dt` passes: each part moves on, stepped at 240 Hz. Whether it
    /// still moves; once it does not, it is its still drawing again.
    pub fn step(&mut self, dt: Duration) -> bool {
        if !self.moving {
            return false;
        }
        let dt = dt.as_secs_f32().min(0.1);
        let push = std::mem::take(&mut self.push);
        // Whole steps: a frame of 1/60 s is four, not five by a rounding.
        let n = (dt / SUB - 1e-3).ceil().max(1.0) as u32;
        let h = dt / n as f32;
        for _ in 0..n {
            self.sub(h, push);
        }
        if !self.busy() {
            self.rest();
        }
        self.moving
    }

    fn hold(&mut self, key: Key, v: f32, from: f32, to: f32, ramp: f32) {
        self.holds.push(Hold {
            key,
            v,
            a: self.t + from,
            b: self.t + to,
            ramp,
        });
    }

    fn after(&mut self, dt: f32, act: Act) {
        self.later.push((self.t + dt, act));
    }

    fn jump(&mut self, apex: f32, antic: f32) {
        if antic > 0.0 {
            self.hold(Key::Squash, -0.09, 0.0, antic, antic * 0.6);
            self.hold(Key::Neck, 1.6, 0.0, antic, antic * 0.6);
        }
        self.after(antic, Act::TakeOff(apex));
    }

    fn kick_ears(&mut self, v: f32) {
        self.body.ear_l.v += v;
        self.body.ear_r.v -= v;
    }

    fn start_burst(&mut self, delay: f32) {
        let mood = self.mood;
        let window = window(mood);
        let lasts = self
            .parts(mood)
            .into_iter()
            .map(|p| ends(p, window))
            .fold(window, f32::max)
            + SETTLE.as_secs_f32();
        self.burst = Some(Burst {
            mood,
            t0: self.t + delay,
            window,
            lasts,
        });
    }

    fn act(&mut self, act: Act) {
        match act {
            Act::TakeOff(apex) => {
                self.vy = -(2.0 * GRAVITY * apex).sqrt();
                self.air = true;
            }
            Act::Jump(apex, antic) => self.jump(apex, antic),
            Act::KickEars(v) => self.kick_ears(v),
            Act::Burst => self.start_burst(0.0),
            Act::Pump => {
                self.body.arm_l.v += 120.0;
                self.body.arm_r.v -= 120.0;
            }
            Act::Bow => {
                self.hold(Key::Neck, 3.0, 0.0, 0.25, 0.12);
                self.hold(Key::Squash, -0.06, 0.0, 0.25, 0.12);
            }
            Act::FallOut => {
                self.vy = -(2.0 * GRAVITY * HOP * 1.4).sqrt();
                self.air = true;
                self.exit = Exit::Falling;
            }
            // Nothing of it is seen any more: nothing moves.
            Act::Gone => {
                self.exit = Exit::Gone;
                self.rest();
            }
        }
    }

    fn base(&self) -> Base {
        let to = self.cut(self.mood);
        let arms_to = [polar(0, to.arms[0]), polar(1, to.arms[1])];
        let Some(change) = self.change else {
            return Base {
                arms: arms_to,
                layers: to.layers,
                hat: 1.0,
                from: self.mood,
                to: self.mood,
                face: self.mood,
                blink: 0.0,
            };
        };
        let t = self.t - change.t0;
        let timing = change.timing;
        let from = self.cut(change.from);
        let k = timing.arms.at(t);
        let mix = |a: Arm, b: Arm| Arm {
            a: lerp(a.a, b.a, k),
            d: lerp(a.d, b.d, k),
            rx: lerp(a.rx, b.rx, k),
            ry: lerp(a.ry, b.ry, k),
            rot: lerp(a.rot, b.rot, k),
        };
        let ([fl, fr], [tl, tr]) = (from.arms, arms_to);
        let arms = [mix(polar(0, fl), tl), mix(polar(1, fr), tr)];
        // Eyes shut, held shut, the expression swapped, open again.
        let [b0, shut, swap, open] = timing.blink;
        let blink = if t < b0 {
            0.0
        } else if t < b0 + shut {
            smooth((t - b0) / shut)
        } else if t < swap {
            1.0
        } else {
            1.0 - smooth((t - swap) / open)
        };
        Base {
            arms,
            layers: if k < 0.5 { from.layers } else { to.layers },
            hat: timing.hat.at(t),
            from: change.from,
            to: self.mood,
            face: if t < swap { change.from } else { self.mood },
            blink,
        }
    }

    /// A change's part's share of its way: done when no change runs.
    fn share(&self, span: impl Fn(&Timing) -> Span) -> f32 {
        self.change
            .map_or(1.0, |c| span(c.timing).at(self.t - c.t0))
    }

    fn head(&self) -> Head {
        let b = &self.body;
        Head {
            x: b.head_x.x * 0.9,
            y: b.neck.x,
            r: b.tilt.x + b.head_x.x * 4.0,
        }
    }

    /// Where `mood`'s hat is with the body as it is now.
    fn hat_at(&self, mood: Mood, head: Head) -> Option<[f32; 3]> {
        let c = self.cut(mood);
        let [mut x, mut y, mut r] = c.hat?;
        match attach(mood) {
            Attach::Head => {
                let p = rotated((x, y), NECK, head.r);
                (x, y, r) = (p.0 + head.x, p.1 + head.y, r + head.r);
            }
            Attach::LeftHand => {
                let rest = polar(0, c.arms[0]);
                let a = self.arms[0].0.x + self.body.arm_l.x + self.wave;
                let d = self.arms[0].1.x;
                let p0 = unpolar(0, rest.a, rest.d);
                let p1 = unpolar(0, a, d);
                let p = rotated((x, y), p1, a - rest.a);
                x = p.0 + p1.0 - p0.0;
                y = p.1 + p1.1 - p0.1;
                r += (a - rest.a) * 0.6;
            }
            Attach::Torso => {
                x += self.sway * 0.3;
                r += self.sway;
            }
        }
        Some([x, y, r])
    }

    /// Where the hat is going: on its arc between two moods' places, over
    /// the head when it crosses, round the side it is on when it goes up
    /// or down, never through the face.
    fn hat_target(&self, base: &Base) -> Option<[f32; 3]> {
        let head = self.head();
        let to = self.hat_at(self.mood, head)?;
        if self.change.is_none() || base.hat >= 1.0 {
            return Some(to);
        }
        let from = self.hat_at(base.from, head).unwrap_or(to);
        let k = base.hat;
        let mut dr = to[2] - from[2];
        if dr > 180.0 {
            dr -= 360.0;
        }
        if dr < -180.0 {
            dr += 360.0;
        }
        let dist = (to[0] - from[0]).hypot(to[1] - from[1]);
        let across = (to[0] - from[0]).abs() > (to[1] - from[1]).abs();
        let left = (from[0] + to[0]) / 2.0 < 60.0;
        let cx = if across {
            (from[0] + to[0]) / 2.0
        } else if left {
            from[0].min(to[0]) - 8.0 - dist * 0.15
        } else {
            from[0].max(to[0]) + 8.0 + dist * 0.15
        };
        let cy = if across {
            from[1].min(to[1]) - 12.0 - dist * 0.2
        } else {
            from[1].min(to[1]) + (from[1] - to[1]).abs() * 0.3 - 10.0
        };
        let u = 1.0 - k;
        Some([
            u * u * from[0] + 2.0 * u * k * cx + k * k * to[0],
            u * u * from[1] + 2.0 * u * k * cy + k * k * to[1],
            from[2] + dr * k,
        ])
    }

    fn busy(&self) -> bool {
        if self.change.is_some()
            || self.burst.is_some()
            || self.air
            || !self.later.is_empty()
            || !self.holds.is_empty()
            || !self.body.calm()
        {
            return true;
        }
        let base = self.base();
        let arms = self
            .arms
            .iter()
            .zip(base.arms)
            .all(|(f, to)| f.0.calm(to.a, 0.05) && f.1.calm(to.d, 0.02));
        let hat = self.hat_target(&base).is_none_or(|h| {
            self.hat[0].calm(h[0], 0.03)
                && self.hat[1].calm(h[1], 0.03)
                && self.hat[2].calm(h[2], 0.1)
        });
        !(arms && hat)
    }

    /// One step of `h` s.
    fn sub(&mut self, h: f32, push: f32) {
        self.t += h;
        let t = self.t;
        let mut due = Vec::new();
        self.later.retain(|&(at, act)| {
            if at <= t {
                due.push(act);
            }
            at > t
        });
        for act in due {
            self.act(act);
        }
        let (mut squash, mut neck, mut tilt, mut lean, mut look_x, mut look_y) =
            (0.0, 0.0, 0.0, 0.0, 0.0, 0.0);
        self.holds.retain(|hold| t <= hold.b + hold.ramp);
        for hold in &self.holds {
            let held = match hold.key {
                Key::Squash => &mut squash,
                Key::Neck => &mut neck,
                Key::Tilt => &mut tilt,
                Key::Lean => &mut lean,
                Key::LookX => &mut look_x,
                Key::LookY => &mut look_y,
            };
            *held += hold.v * hold.at(t);
        }
        if let Some(change) = self.change
            && t - change.t0 > change.timing.end() + 0.05
        {
            // The hat's turn may end a whole turn away from the drawing's:
            // the follower unwinds.
            let before = self.hat_target(&self.base());
            self.change = None;
            if let (Some(before), Some(after)) = (before, self.hat_target(&self.base())) {
                self.hat[2].x += ((after[2] - before[2]) / 360.0).round() * 360.0;
            }
        }
        if self.burst.is_some_and(|b| t - b.t0 > b.lasts) {
            self.burst = None;
        }
        // The body's own burst: typing, the hat's sway, the toss, the wave.
        (self.sway, self.tap, self.toss, self.wave) = (0.0, [0.0; 2], None, 0.0);
        if let Some(b) = self.burst
            && t >= b.t0
        {
            let bt = t - b.t0;
            let env = smooth(bt / 0.25) * (1.0 - smooth((bt - (b.window - 0.5)) / 0.5));
            match b.mood {
                Mood::Waiting => self.sway = 4.5 * (TAU * bt / 1.3).sin() * env,
                Mood::Working => {
                    for (i, tap) in self.tap.iter_mut().enumerate() {
                        let s = (TAU * (bt / 0.46 - i as f32 * 0.5)).sin();
                        *tap = s.max(0.0).powi(2) * env;
                    }
                    tilt += 0.8 * (TAU * bt / 0.92).sin() * env;
                    neck += 0.5 * (self.tap[0] + self.tap[1]);
                }
                Mood::Resting => squash += 0.025 * (TAU * bt / 4.0).sin() * env,
                Mood::Wink => {
                    self.wave = 11.0 * (TAU * bt / 0.55).sin() * env;
                    tilt += 2.0 * (TAU * bt / 1.1).sin() * env;
                }
                Mood::Done if bt > 0.35 && bt < 1.05 => {
                    let u = (bt - 0.35) / 0.7;
                    self.toss = Some((-4.0 * 30.0 * u * (1.0 - u), 360.0 * Curve::InOut.at(u)));
                }
                _ => {}
            }
        }
        // The root: gravity, a bounce, squash on landing, stretch in the
        // air.
        if self.air {
            self.vy += GRAVITY * self.gravity * h;
            self.y += self.vy * h;
            if self.y >= 0.0 && self.vy > 0.0 && self.exit == Exit::Here {
                self.y = 0.0;
                self.body.squash.v -= self.vy * 0.016;
                self.body.neck.v += self.vy * 0.05;
                // Dropped in, it bounces less.
                let bounce = if self.landed.is_some() { 0.38 } else { BOUNCE };
                self.vy = if self.vy * bounce > 40.0 {
                    -self.vy * bounce
                } else {
                    0.0
                };
                self.air = self.vy != 0.0;
                if let Some(landed) = self.landed {
                    if landed == 0 {
                        // Landed: it looks left, then right, then plays.
                        self.look(-0.7, 0.0, 0.18, 0.3);
                        self.look(0.7, -0.2, 0.55, 0.3);
                        self.after(0.95, Act::Burst);
                    }
                    self.landed = (self.air).then_some(landed + 1);
                    if !self.air {
                        self.gravity = 1.0;
                    }
                }
            }
        }
        if self.air {
            squash += (self.vy.abs() * 0.0006).clamp(0.0, 0.13);
        }
        let b = &mut self.body;
        b.squash.step(h, squash);
        // Follow-through: what the body's speed changes by, the ears, the
        // head, the arms and the hat feel a moment later.
        let dv = (self.vy - self.vy_before + push * h * 0.2).clamp(-400.0, 400.0);
        self.vy_before = self.vy;
        if dv != 0.0 {
            b.ear_l.v += dv * 1.1;
            b.ear_r.v -= dv * 1.1;
            b.neck.v -= dv * 0.22;
            b.arm_l.v += dv * 0.55;
            b.arm_r.v -= dv * 0.55;
            b.hat.v += dv * 0.3;
        }
        let sq = b.squash.x;
        b.neck.step(h, neck - sq * 14.0);
        for s in [
            &mut b.ear_l,
            &mut b.ear_r,
            &mut b.arm_l,
            &mut b.arm_r,
            &mut b.hat,
        ] {
            s.step(h, 0.0);
        }
        b.tilt.step(h, tilt);
        b.lean.step(h, lean);
        b.eyes_x.step(h, look_x);
        b.eyes_y.step(h, look_y);
        b.head_x.step(h, look_x * 0.8);
        b.head_y.step(h, look_y * 0.8);
        // Followers: the arms swing on arcs, the hat flies on its arc, a
        // little behind their targets.
        let base = self.base();
        for (arm, to) in self.arms.iter_mut().zip(base.arms) {
            arm.0.step(h, to.a);
            arm.1.step(h, to.d);
        }
        if let Some(to) = self.hat_target(&base) {
            for (s, to) in self.hat.iter_mut().zip(to) {
                s.step(h, to);
            }
        }
    }

    /// At rest: every part where the still drawing has it.
    fn rest(&mut self) {
        let c = self.cut(self.mood);
        (self.change, self.burst) = (None, None);
        self.holds.clear();
        self.later.clear();
        (self.y, self.vy, self.air, self.vy_before) = (0.0, 0.0, false, 0.0);
        (self.push, self.landed, self.gravity) = (0.0, None, 1.0);
        if self.exit == Exit::Falling {
            self.exit = Exit::Gone;
        }
        self.body = Body::new();
        for (i, (arm, raw)) in self.arms.iter_mut().zip(c.arms).enumerate() {
            let p = polar(i, raw);
            *arm = (Spring::at(4.2, 0.48, p.a), Spring::at(4.2, 0.6, p.d));
        }
        (self.sway, self.tap, self.toss, self.wave) = (0.0, [0.0; 2], None, 0.0);
        if let Some([x, y, r]) = c.hat {
            self.hat = [
                Spring::at(4.6, 0.5, x),
                Spring::at(4.6, 0.5, y),
                Spring::at(4.0, 0.42, r),
            ];
        }
        self.moving = false;
    }

    /// Its frame while it moves, in `dress`; none at rest (its still
    /// drawing, [`Mood::still`], is drawn).
    pub fn frame(&self, dress: Dress) -> Option<Drawn> {
        (self.moving && self.exit != Exit::Gone).then(|| self.draw(dress))
    }

    /// Its drawing now, at rest or not.
    fn draw(&self, dress: Dress) -> Drawn {
        let mut w = Writer::default();
        let b = &self.body;
        let base = self.base();
        let base_cut = self.cut(Mood::Waiting);
        let [vx, vy, vw, vh] = base_cut.view;
        w.push(&format!(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"{} {} {} {}\" width=\"{}\" height=\"{}\">",
            vx - MARGIN,
            vy - MARGIN,
            vw + 2.0 * MARGIN,
            vh + 2.0 * MARGIN,
            vw + 2.0 * MARGIN,
            vh + 2.0 * MARGIN,
        ));
        let sq = b.squash.x;
        let (sx, sy) = (1.0 - sq * 0.55, 1.0 + sq);
        w.open(&format!(
            "translate({} {}) scale({:.4} {:.4}) translate({} {})",
            FEET.0, FEET.1, sx, sy, -FEET.0, -FEET.1
        ));
        w.group(&format!("translate({} 0)", n(sq * 7.0)), &base_cut.foot_l);
        w.group(&format!("translate({} 0)", n(-sq * 7.0)), &base_cut.foot_r);
        w.open(&format!("rotate({} {} {})", n(b.lean.x), HIP.0, HIP.1));
        w.push(&base_cut.body);
        // Props behind: leaving (dropping off the lap, fading at the end),
        // coming (rising, overshooting).
        for mood in Mood::ALL {
            let c = self.cut(mood);
            if c.torso_back.is_empty() {
                continue;
            }
            let (o, dy) = if mood == base.to {
                let k = self.share(|t| t.props_in);
                if base.from == base.to {
                    (1.0, 0.0)
                } else {
                    let dy = if mood == Mood::Wink {
                        0.0
                    } else {
                        (1.0 - out_back(k, 1.4)) * 16.0
                    };
                    (smooth(k * 2.2), dy)
                }
            } else if mood == base.from {
                let k = self.share(|t| t.props_out);
                let dy = if mood == Mood::Wink {
                    0.0
                } else {
                    k * k * 20.0
                };
                (1.0 - smooth((k - 0.55) / 0.45), dy)
            } else {
                continue;
            };
            if o <= 0.01 {
                continue;
            }
            let mut inner = self.burst_on(mood, &c.torso_back.concat());
            // The secretary's clipboard's dot turns with her ear.
            if let (Some(dot), Some(a), Some(b)) =
                (&c.dot, &self.cut(base.from).dot, &self.cut(base.to).dot)
            {
                let mixed = mix_hex(a, b, self.share(|t| t.ear));
                inner = inner.replace(&format!("fill=\"{dot}\""), &format!("fill=\"{mixed}\""));
            }
            w.faded(&format!("translate(0 {})", n(dy)), o, &inner);
        }
        // The arms: from the shoulders, on arcs; typing taps; the wave.
        let arms: Vec<(Layer, String, (f32, f32), f32)> = self
            .arms
            .iter()
            .zip(base.arms)
            .zip(base.layers)
            .zip(self.tap)
            .enumerate()
            .map(|(i, (((f, to), layer), tap))| {
                let (swing, side, wave) = if i == 0 {
                    (b.arm_l.x, 1.0, self.wave)
                } else {
                    (b.arm_r.x, -1.0, 0.0)
                };
                let a = f.0.x + swing + side * self.sway * 0.5 + wave;
                let rot = to.rot + wave * 0.8;
                let (cx, mut cy) = unpolar(i, a, f.1.x);
                cy -= tap * 2.6;
                let (rx, ry) = (to.rx * (1.0 + tap * 0.06), to.ry * (1.0 - tap * 0.12));
                let svg = format!(
                    "<ellipse cx=\"{}\" cy=\"{}\" rx=\"{}\" ry=\"{}\" transform=\"rotate({} {} {})\"{} />",
                    n(cx),
                    n(cy),
                    n(rx),
                    n(ry),
                    n(rot),
                    n(cx),
                    n(cy),
                    base_cut.arm_style
                );
                (layer, svg, (cx, cy), rot)
            })
            .collect();
        let right = arms.last().map_or(((0.0, 0.0), 0.0), |a| (a.2, a.3));
        let arms_in = |w: &mut Writer, layer: Layer| {
            for (l, arm, ..) in &arms {
                if *l == layer {
                    w.push(arm);
                }
            }
        };
        arms_in(&mut w, Layer::Back);
        // The head: the neck's spring, the tilt, the look.
        let head = self.head();
        let head_t = format!(
            "translate({} {}) rotate({} {} {})",
            n(head.x),
            n(head.y),
            n(head.r),
            NECK.0,
            NECK.1
        );
        w.open(&head_t);
        // The secretary's pencil, behind her ear.
        for raw in &base_cut.head_back {
            w.push(raw);
        }
        let (lx, ly) = (b.head_x.x, b.head_y.x);
        let ears = format!("translate({} {})", n(-lx * 1.4), n(-ly * 0.8));
        w.group(
            &format!("{ears} rotate({} {} {})", n(b.ear_l.x), EAR_L.0, EAR_L.1),
            &base_cut.ear_l,
        );
        // The magic ear: its colour and its droop turn with the change.
        let ke = self.share(|t| t.ear);
        let (ea, eb) = (&self.cut(base.from).ear, &self.cut(base.to).ear);
        let (stroke, width) = if ke < 0.5 {
            (&ea.stroke, &ea.width)
        } else {
            (&eb.stroke, &eb.width)
        };
        w.group(
            &format!("{ears} rotate({} {} {})", n(b.ear_r.x), EAR_R.0, EAR_R.1),
            &format!(
                "<ellipse cx=\"85\" cy=\"33\" rx=\"11.5\" ry=\"7.5\" \
                 transform=\"translate({} {}) rotate({} 85 33)\" fill=\"{}\" stroke=\"{stroke}\" \
                 stroke-width=\"{width}\" paint-order=\"stroke\" />",
                n(lerp(ea.t[0], eb.t[0], ke)),
                n(lerp(ea.t[1], eb.t[1], ke)),
                n(lerp(ea.t[2], eb.t[2], ke)),
                mix_hex(&ea.fill, &eb.fill, ke),
            ),
        );
        w.push(&base_cut.head);
        w.open(&format!("translate({} {})", n(lx * 2.6), n(ly * 1.9)));
        w.push(&base_cut.patch_l);
        w.push(&base_cut.patch_r);
        // The face: the expression swaps behind a blink, the mouths
        // cross-fade round the swap, the pupils lead the head.
        let mk = self.change.map_or(1.0, |c| {
            smooth((self.t - c.t0 - c.timing.blink[2] + 0.07) / 0.14)
        });
        let (ex, ey) = ((b.eyes_x.x - lx * 0.5) * 1.3, (b.eyes_y.x - ly * 0.5) * 1.1);
        for mood in Mood::ALL {
            let eyes = mood == base.face;
            let mouth = if base.from == base.to {
                f32::from(u8::from(mood == base.to))
            } else if mood == base.to {
                mk
            } else if mood == base.from {
                1.0 - mk
            } else {
                0.0
            };
            let c = self.cut(mood);
            if eyes {
                let blink = if base.blink > 0.001 {
                    format!(
                        "translate(0 {EYES}) scale(1 {:.3}) translate(0 {})",
                        1.0 - 0.92 * base.blink,
                        -EYES
                    )
                } else {
                    String::new()
                };
                let looked = |raw: &str| {
                    let to = format!("transform=\"translate({} {})\" ", n(ex), n(ey));
                    raw.replace("r=\"2.1\" ", &format!("r=\"2.1\" {to}"))
                        .replace("r=\"0.8\" ", &format!("r=\"0.8\" {to}"))
                };
                let inner = self.burst_on(mood, &looked(&c.eyes.concat()));
                w.group(&blink, &inner);
            }
            if mouth > 0.01 {
                w.faded("", mouth, &c.mouth.concat());
            }
        }
        w.push(&base_cut.nose);
        w.close();
        w.close();
        // The bow, when the mood wears it.
        let bow = lerp(
            f32::from(u8::from(self.cut(base.from).bow.is_some())),
            f32::from(u8::from(self.cut(base.to).bow.is_some())),
            self.share(|t| t.bow),
        );
        if bow > 0.01
            && let Some(raw) = &base_cut.bow
        {
            w.faded(
                &format!("translate({} {})", n(head.x * 0.4), n(head.y * 0.35)),
                bow,
                raw,
            );
        }
        arms_in(&mut w, Layer::Mid);
        // The hat.
        if self.cut(self.mood).hat.is_some() {
            w.open(&format!(
                "translate({} {}) rotate({})",
                n(self.hat[0].x),
                n(self.hat[1].x),
                n(self.hat[2].x + b.hat.x)
            ));
            let toss = self.toss.map_or(String::new(), |(y, r)| {
                format!("translate(0 {}) rotate({} 0 -11.8)", n(y), n(r))
            });
            let inner = self.burst_on(
                self.burst.map_or(self.mood, |b| b.mood),
                &base_cut.hat_inner,
            );
            w.group(&toss, &inner);
            w.close();
        }
        arms_in(&mut w, Layer::Front);
        // Props in front: with the head, with the right arm.
        let fx = |w: &mut Writer, mood: Mood, raws: &[String], at: &str| {
            let o = if base.from == base.to {
                1.0
            } else if mood == base.to {
                self.change.map_or(1.0, |c| {
                    Curve::Out.at((self.t - c.t0 - c.timing.fx_in.0) / c.timing.fx_in.1)
                })
            } else {
                self.change.map_or(0.0, |c| {
                    1.0 - Curve::In.at((self.t - c.t0) / c.timing.fx_out.1)
                })
            };
            if o > 0.01 && !raws.is_empty() {
                let inner = self.burst_on(mood, &raws.concat());
                w.faded(at, o, &inner);
            }
        };
        let moods = [base.from, base.to];
        let moods = if base.from == base.to {
            &moods[..1]
        } else {
            &moods[..]
        };
        for &mood in moods {
            fx(&mut w, mood, &self.cut(mood).with_head, &head_t);
        }
        if self.who == Who::Secretary
            && self
                .burst
                .is_some_and(|b| b.mood == Mood::Waiting && self.t >= b.t0)
        {
            w.group(&head_t, &self.burst_on(Mood::Waiting, secretary_rings()));
        }
        for &mood in moods {
            let rest = self.cut(mood).arms[1];
            let ((cx, cy), rot) = right;
            let at = format!(
                "translate({} {}) rotate({} {} {})",
                n(cx - rest[0]),
                n(cy - rest[1]),
                n(rot - rest[4]),
                n(cx),
                n(cy)
            );
            fx(&mut w, mood, &self.cut(mood).with_arm, &at);
        }
        w.close();
        w.close();
        for &mood in moods {
            fx(&mut w, mood, &self.cut(mood).world, "");
        }
        // The theme's dress, over the face, moving with the head.
        if let Some(layer) = dress.layer(self.mood).filter(|_| self.who == Who::Agent) {
            w.group(&head_t, &layer);
        }
        w.push("</svg>");
        let dim = |m: Mood| if m == Mood::Resting { ASLEEP } else { 1.0 };
        // Falling out of its row, it fades over its height.
        let out = match self.exit {
            Exit::Here => 1.0,
            Exit::Falling => (1.0 - self.y.max(0.0) / FALL_FADE).clamp(0.0, 1.0),
            Exit::Gone => 0.0,
        };
        Drawn {
            svg: dress.tint(&w.0),
            alpha: lerp(dim(base.from), dim(base.to), self.share(|t| t.dim)) * out,
            lift: self.y,
        }
    }

    /// `raw` (some of `mood`'s drawing) with its props where the burst has
    /// them now, when it is `mood`'s burst.
    fn burst_on(&self, mood: Mood, raw: &str) -> String {
        let Some(b) = self.burst.filter(|b| b.mood == mood && self.t >= b.t0) else {
            return raw.to_owned();
        };
        let mut raw = raw.to_owned();
        for part in self.parts(mood) {
            let group = format!("<g id=\"{}\">", part.id);
            if !raw.contains(&group) {
                continue;
            }
            let pose = part.at(b.window, self.t - b.t0);
            if pose.is_rest() {
                continue;
            }
            let moved = format!(
                "<g id=\"{}\" transform=\"{}\" opacity=\"{:.3}\">",
                part.id,
                pose.matrix(part.origin),
                pose.opacity.clamp(0.0, 1.0)
            );
            raw = raw.replacen(&group, &moved, 1);
        }
        raw
    }
}

/// A frame of a moving panda: its drawing (the drawing's view box grown by
/// [`MARGIN`] each side), how opaque to draw it (a panda falling asleep
/// dims), and how high it is off its place (drawing units, up negative:
/// a hop, a drop), drawn that much higher.
#[derive(Debug, Clone, PartialEq)]
pub struct Drawn {
    pub svg: String,
    pub alpha: f32,
    pub lift: f32,
}

/// A number written with two decimals: at rest the springs' numbers are
/// the drawing's own.
fn n(x: f32) -> String {
    let x = if x.abs() < 0.005 { 0.0 } else { x };
    format!("{x:.2}")
}

fn mix_hex(a: &str, b: &str, k: f32) -> String {
    if k <= 0.0 || a == b {
        return a.to_owned();
    }
    if k >= 1.0 {
        return b.to_owned();
    }
    let rgb = |h: &str| {
        [1, 3, 5].map(|i| {
            h.get(i..i + 2)
                .and_then(|c| u8::from_str_radix(c, 16).ok())
                .unwrap_or(0)
        })
    };
    let (a, b) = (rgb(a), rgb(b));
    let c: Vec<String> = a
        .iter()
        .zip(b)
        .map(|(a, b)| format!("{:02X}", lerp(f32::from(*a), f32::from(b), k).round() as u8))
        .collect();
    format!("#{}", c.concat())
}

/// A frame as it is written.
#[derive(Default)]
struct Writer(String);

impl Writer {
    fn push(&mut self, s: &str) {
        self.0.push_str(s);
    }

    fn open(&mut self, transform: &str) {
        if transform.is_empty() {
            self.0.push_str("<g>");
        } else {
            self.0.push_str(&format!("<g transform=\"{transform}\">"));
        }
    }

    fn close(&mut self) {
        self.0.push_str("</g>");
    }

    fn group(&mut self, transform: &str, inner: &str) {
        self.open(transform);
        self.push(inner);
        self.close();
    }

    fn faded(&mut self, transform: &str, opacity: f32, inner: &str) {
        if opacity >= 0.999 {
            self.group(transform, inner);
            return;
        }
        let t = if transform.is_empty() {
            String::new()
        } else {
            format!(" transform=\"{transform}\"")
        };
        self.0.push_str(&format!(
            "<g{t} opacity=\"{:.3}\">",
            opacity.clamp(0.0, 1.0)
        ));
        self.push(inner);
        self.close();
    }
}

#[cfg(test)]
mod tests;
