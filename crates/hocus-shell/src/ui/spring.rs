//! One spring family (#1003, spec §1), tuned once on the mockup's canvas:
//! *settle* for what makes room, *land* for what the hand let go, *lift*
//! for a line's scale as it is taken.
//!
//! A spring is solved, not stepped: its value is a function of the moment
//! asked (`Fn(Instant)`, as [`super::moved`] draws), so a frame late or
//! skipped changes nothing, and nothing is queued per frame. It rests
//! within its `eps` of its target, moving less than `eps` a second: what
//! draws it stops asking for frames then.

use std::time::{Duration, Instant};

/// A spring's stiffness (`omega`, rad/s) and damping ratio (`zeta`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Kind {
    omega: f32,
    zeta: f32,
}

/// What makes room: critically damped, ~190 ms to 0.5 px.
pub const SETTLE: Kind = Kind {
    omega: 24.0,
    zeta: 1.0,
};
/// What the hand let go: one overshoot under 2 px, fed its velocity.
pub const LAND: Kind = Kind {
    omega: 26.0,
    zeta: 0.82,
};
/// A line's scale as it is taken.
pub const LIFT: Kind = Kind {
    omega: 30.0,
    zeta: 0.7,
};

/// A position's rest: within 0.5 px, moving less than 0.5 px a second.
pub const PX: f32 = 0.5;
/// A scale's rest.
pub const SCALE: f32 = 0.001;

/// A value springing to its target from `since`, where it was `d0` from
/// it, moving `v0` a second.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Spring {
    kind: Kind,
    target: f32,
    d0: f32,
    v0: f32,
    since: Instant,
    eps: f32,
}

impl Spring {
    /// At rest at `x`.
    pub fn at(x: f32, eps: f32, now: Instant) -> Self {
        Self {
            kind: SETTLE,
            target: x,
            d0: 0.0,
            v0: 0.0,
            since: now,
            eps,
        }
    }

    /// From `x`, moving `v` a second, to `target`.
    pub fn from(x: f32, v: f32, target: f32, kind: Kind, eps: f32, now: Instant) -> Self {
        Self {
            kind,
            target,
            d0: x - target,
            v0: v,
            since: now,
            eps,
        }
    }

    /// Its value at `now`.
    pub fn value(&self, now: Instant) -> f32 {
        self.target + self.solve(now).0
    }

    /// How fast it moves at `now`, a second.
    pub fn velocity(&self, now: Instant) -> f32 {
        self.solve(now).1
    }

    /// Whether it rests at `now`.
    pub fn rests(&self, now: Instant) -> bool {
        let (d, v) = self.solve(now);
        d.abs() < self.eps && v.abs() < self.eps
    }

    /// The first moment it rests, found once (8 ms steps, 3 s at most):
    /// what waits for it to land is timed from there.
    pub fn rested(&self) -> Instant {
        let step = Duration::from_millis(8);
        let mut at = self.since;
        while !self.rests(at) && at < self.since + Duration::from_secs(3) {
            at += step;
        }
        at
    }

    /// Its distance from its target and its velocity at `now`, solved.
    fn solve(&self, now: Instant) -> (f32, f32) {
        let t = now.saturating_duration_since(self.since).as_secs_f32();
        let Kind { omega: w, zeta: z } = self.kind;
        let (d0, v0) = (self.d0, self.v0);
        if d0 == 0.0 && v0 == 0.0 {
            return (0.0, 0.0);
        }
        if z < 1.0 {
            let wd = w * (1.0 - z * z).sqrt();
            let b = (v0 + z * w * d0) / wd;
            let e = (-z * w * t).exp();
            let (sin, cos) = (wd * t).sin_cos();
            let d = e * (d0 * cos + b * sin);
            let v = e * (-z * w * (d0 * cos + b * sin) + wd * (b * cos - d0 * sin));
            (d, v)
        } else {
            let e = (-w * t).exp();
            let c = v0 + w * d0;
            (e * (d0 + c * t), e * (v0 - w * t * c))
        }
    }
}

/// A line's lift around a landing (spec §2.3), timed, not sprung: let
/// go, its lift and shadow go in 120 ms; refused, it lifts again in
/// 90 ms, travels lifted, and lets them go once landed.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Raise {
    /// When it starts lifting; `None`: it is lifted already.
    up: Option<Instant>,
    /// When its lift starts to go.
    down: Instant,
}

/// How long a line lifts again, refused.
pub const RAISE_UP: Duration = Duration::from_millis(90);
/// How long its lift and shadow take to go once it lands.
pub const RAISE_DOWN: Duration = Duration::from_millis(120);

impl Raise {
    /// Let go at `now`: lifted, its lift going at once.
    pub fn dropped(now: Instant) -> Self {
        Self {
            up: None,
            down: now,
        }
    }

    /// Refused at `now`, travelling back to land at `landed`.
    pub fn back(now: Instant, landed: Instant) -> Self {
        Self {
            up: Some(now),
            down: landed.max(now + RAISE_UP),
        }
    }

    /// How far up it is at `now`, 0 to 1.
    pub fn value(&self, now: Instant) -> f32 {
        let part = |from: Instant, long: Duration| {
            (now.saturating_duration_since(from).as_secs_f32() / long.as_secs_f32()).min(1.0)
        };
        let rising = self.up.map_or(1.0, |up| part(up, RAISE_UP));
        let going = 1.0 - part(self.down, RAISE_DOWN);
        // Eased both ways: it leaves and comes to rest softly.
        let x = rising.min(going);
        x * x * (3.0 - 2.0 * x)
    }

    /// Whether it is down for good at `now`: nothing to draw for it.
    pub fn rests(&self, now: Instant) -> bool {
        now >= self.down + RAISE_DOWN
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn after(start: Instant, ms: u64) -> Instant {
        start + Duration::from_millis(ms)
    }

    #[test]
    fn settle_makes_room_without_overshoot_and_rests_within_450_ms() {
        let now = Instant::now();
        let s = Spring::from(30.0, 0.0, 0.0, SETTLE, PX, now);
        let mut least = f32::MAX;
        for ms in 0..400 {
            least = least.min(s.value(after(now, ms)));
        }
        assert!(least > -0.01, "no overshoot: {least}");
        assert!(!s.rests(after(now, 100)));
        assert!(s.rests(after(now, 450)), "{}", s.velocity(after(now, 450)));
    }

    #[test]
    fn land_overshoots_once_under_2_px_even_flicked() {
        let now = Instant::now();
        // A flick: 30 px away, thrown at 800 px/s towards its slot.
        let s = Spring::from(30.0, -800.0, 0.0, LAND, PX, now);
        let least = (0..600)
            .map(|ms| s.value(after(now, ms)))
            .fold(f32::MAX, f32::min);
        assert!(least < 0.0 && least > -2.0, "{least}");
        assert!(s.rests(after(now, 500)));
    }

    #[test]
    fn a_line_let_go_comes_down_in_120_ms_and_one_refused_goes_up_in_90_first() {
        let now = Instant::now();
        let dropped = Raise::dropped(now);
        assert_eq!(dropped.value(now), 1.0);
        assert!(dropped.value(after(now, 60)) < 1.0);
        assert!(dropped.rests(after(now, 120)) && dropped.value(after(now, 120)) == 0.0);
        let s = Spring::from(40.0, 0.0, 0.0, LAND, PX, now + RAISE_UP);
        let landed = s.rested();
        assert!(s.rests(landed) && !s.rests(landed - Duration::from_millis(8)));
        let back = Raise::back(now, landed);
        assert_eq!(back.value(now), 0.0);
        assert_eq!(back.value(after(now, 90)), 1.0);
        assert_eq!(back.value(landed), 1.0);
        assert!(!back.rests(landed) && back.rests(landed + RAISE_DOWN));
    }
}
