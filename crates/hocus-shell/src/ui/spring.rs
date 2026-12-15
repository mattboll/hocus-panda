//! One spring family (#1003, spec §1), tuned once on the mockup's canvas:
//! *settle* for what makes room, *land* for what the hand let go, *lift*
//! for a line's scale as it is taken.
//!
//! A spring is solved, not stepped: its value is a function of the moment
//! asked (`Fn(Instant)`, as [`super::moved`] draws), so a frame late or
//! skipped changes nothing, and nothing is queued per frame. It rests
//! within its `eps` of its target, moving less than `eps` a second: what
//! draws it stops asking for frames then.

use std::time::Instant;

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

    /// Its target.
    pub fn target(&self) -> f32 {
        self.target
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

    /// Sent to `target` from where it is at `now`, as fast as it goes:
    /// a key held retargets it, nothing queued.
    pub fn to(&mut self, target: f32, kind: Kind, now: Instant) {
        let (x, v) = (self.value(now), self.velocity(now));
        *self = Self::from(x, v, target, kind, self.eps, now);
    }

    /// At `x` at once, at rest: a cut (reduced motion, a shell on the
    /// CPU).
    pub fn cut(&mut self, x: f32, now: Instant) {
        *self = Self::at(x, self.eps, now);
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    fn after(start: Instant, ms: u64) -> Instant {
        start + Duration::from_millis(ms)
    }

    #[test]
    fn settle_makes_room_without_overshoot_and_rests_within_300_ms() {
        let now = Instant::now();
        let s = Spring::from(30.0, 0.0, 0.0, SETTLE, PX, now);
        let mut least = f32::MAX;
        for ms in 0..400 {
            least = least.min(s.value(after(now, ms)));
        }
        assert!(least > -0.01, "no overshoot: {least}");
        assert!(!s.rests(after(now, 100)));
        assert!(s.rests(after(now, 300)), "{}", s.value(after(now, 300)));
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
    fn a_retarget_keeps_where_it_is_and_how_fast() {
        let now = Instant::now();
        let mut s = Spring::from(0.0, 0.0, 30.0, LAND, PX, now);
        let mid = after(now, 50);
        let (x, v) = (s.value(mid), s.velocity(mid));
        s.to(60.0, LAND, mid);
        assert!((s.value(mid) - x).abs() < 1e-3);
        assert!((s.velocity(mid) - v).abs() < 1e-2);
        assert_eq!(s.target(), 60.0);
        s.cut(10.0, mid);
        assert!(s.rests(mid) && s.value(mid) == 10.0);
    }
}
