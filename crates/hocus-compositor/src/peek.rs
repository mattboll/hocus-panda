//! The panda peeking out of the bar's edge (docs/design/bar.md §7 C, 4.5):
//! when an agent starts waiting, or finishes, its panda (200 px, #649)
//! comes out from under the bar's edge, at its row's height, with a bubble
//! saying who and why; it stays 8 s, playing its mood, then goes back in. It comes out
//! once more with a waiting agent's reminder (the halo's timer, 5 min by
//! default, [`crate::halo`]), never for a stuck agent. A click on it goes
//! to the agent (4.3), and it goes back at once. Peeks take turns (#946):
//! one coming while another is out waits until that one is back, then
//! comes out, unless its agent was dealt with meanwhile; none is skipped.
//!
//! The halo says what began ([`crate::halo::Halo::take_news`]); the
//! compositor tells the shell (`peek`), which draws the panda and its
//! bubble once on a layer surface of its own beside each bar
//! ([`PEEK_NAMESPACE`](hocus_link::PEEK_NAMESPACE)), taking the pointer only where it draws. The
//! compositor moves it, as it does the popovers: from that surface's first
//! frame it slides out in 320 ms and fades in over 260 ms, from under the
//! bar (cut at the bar's edge, under the bar's surfaces and its halo), and
//! back in 260 ms, fading out over 220 ms; with reduced motion, or a shell
//! on the CPU, it only fades in and out in place. Its two moments are a
//! timer of the loop each, never a poll; then the shell is told that it is
//! back (`no-peek`) and removes its surfaces: nothing is drawn at rest.
//!
//! When the pandas travel (#1038: neither reduced motion, the power saver,
//! the CPU, nor dots in the rows), an agent's own panda leaves its row and
//! jumps out, drawn by the shell on the bar's group and on the peek's
//! surface in turn: the compositor then neither slides nor fades that
//! surface, which starts at the bar's edge; its 8 s start once the panda
//! is out ([`hocus_link::PEEK_TRIP_OUT`]), and going back it tells the
//! shell (`peek-back`) and waits for the panda's trip home before
//! `no-peek`. The winking panda keeps its slide.
//!
//! When a screen goes or comes back and windows move with it
//! (docs/design/windows.md §12), the winking panda peeks out the same
//! way with a blue bubble that says so ([`State::screens_peek`]), for
//! 4 s: an agent's peek arriving meanwhile replaces it, it never
//! replaces an agent's, a click on it sends it back, and nothing is said
//! while the session is locked.
//!
//! `[agents] peek` (6.16) says for what a panda peeks out: an agent
//! waiting or finished, waiting only, or never; followed live from the
//! next one, a panda out staying its 8 s.
//!
//! While the secretary's briefing is open (the shell's `briefing open`,
//! 4.7b), no panda peeks out, and one out goes back at once: it would show
//! through the briefing. What would have peeked out meanwhile is not kept
//! for later, nor are the turns waiting; the halo still shows them.

use std::{collections::VecDeque, time::Duration};

use hocus_link::{PeekKind, ToShell};
use smithay::{
    backend::renderer::utils::with_renderer_surface_state,
    desktop::LayerSurface,
    reexports::calloop::{
        RegistrationToken,
        timer::{TimeoutAction, Timer},
    },
};

use crate::{
    State,
    halo::Concern,
    motion::{Bezier, Tween},
};

/// It comes out in this time along this curve (a slight overshoot),
/// fading in over [`FADE_IN`], CSS's `ease-out`.
pub const OUT: Duration = Duration::from_millis(320);
pub const OUT_CURVE: Bezier = Bezier(0.2, 0.9, 0.25, 1.15);
pub const FADE_IN: Duration = Duration::from_millis(260);
/// It stays out this long (its panda playing its mood, drawn by the
/// shell).
pub const STAYS: Duration = Duration::from_secs(8);
/// The winking panda saying screens moved stays out this long.
pub const SCREENS_STAY: Duration = Duration::from_secs(4);
/// It goes back in this time along this curve, fading out over
/// [`FADE_OUT`], CSS's `ease-in`.
pub const BACK: Duration = Duration::from_millis(260);
pub const BACK_CURVE: Bezier = Bezier(0.5, 0.0, 0.75, 0.3);
pub const FADE_OUT: Duration = Duration::from_millis(220);
/// Where it is when in: this far toward the bar, logical pixels: the
/// panda (200 px) and its 18 px from the bar, under the bar (#649: the
/// 190 px of a 170 px panda, grown alike).
pub const SLIDE: f64 = 190.0 * 200.0 / 170.0;
/// On the CPU, its surface is a card (no alpha): its corners' radius, the
/// bubble's.
pub const CARD_RADIUS: f64 = 12.0;

/// Why the panda is out.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum What {
    /// Agent `id`'s.
    Agent(u64, PeekKind),
    /// The winking panda: screens moved.
    Screens,
    /// The winking panda: a set of screens never seen lit, « Recopier »
    /// offered (#931); it stays as long as an agent's, having an action.
    ScreensNew,
}

impl What {
    fn stays(self) -> Duration {
        match self {
            Self::Agent(..) | Self::ScreensNew => STAYS,
            Self::Screens => SCREENS_STAY,
        }
    }
}

/// The panda out, or on its way.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Out {
    what: What,
    /// From its surface's first frame, on the compositor's clock.
    since: Option<Duration>,
    /// When it goes back.
    stays: Option<Duration>,
    /// Since when it goes back, and whether fast.
    back: Option<Duration>,
    fast: bool,
    /// An agent's own panda travelling from its row (#1038): the shell
    /// moves it, the surface stays in place and whole.
    travels: bool,
}

/// The peek's state, on the loop.
#[derive(Debug, Default)]
pub struct Peeks {
    out: Option<Out>,
    /// The agents' peeks waiting for their turn, oldest first.
    turns: VecDeque<(u64, PeekKind)>,
    /// The shell's peek surfaces drawn so far, and still there.
    layers: Vec<LayerSurface>,
    /// The next moment's timer, and when it fires.
    timer: Option<(Duration, RegistrationToken)>,
    /// The secretary's briefing is open: no panda peeks out.
    briefing: bool,
    /// The new screens' offer that came while the briefing was open: it
    /// shows as it closes (#931).
    waiting_new: Option<hocus_link::ScreensNew>,
    /// Peeks told the shell so far, for tests.
    pub told: u64,
}

/// How the peek is drawn at a moment: how opaque, and how far toward the
/// bar from where it is (logical pixels).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Look {
    pub alpha: f32,
    pub shift: f64,
}

/// How a peek out since `since` (and going back since `back`) is drawn at
/// `now`. Going back, it starts from where it is: clicked on its way out,
/// it does not jump.
pub fn look(since: Duration, back: Option<Duration>, now: Duration, motion: bool) -> Look {
    let out = |at: Duration| {
        let place = if motion {
            Tween::new(since, OUT, OUT_CURVE).at(at)
        } else {
            1.0
        };
        (place, Tween::new(since, FADE_IN, Bezier::EASE_OUT).at(at))
    };
    let (place, alpha) = match back {
        None => out(now),
        Some(back) => {
            let (place, alpha) = out(back);
            let place = if motion {
                place * (1.0 - Tween::new(back, BACK, BACK_CURVE).at(now))
            } else {
                place
            };
            let alpha = alpha * (1.0 - Tween::new(back, FADE_OUT, Bezier::EASE_IN).at(now));
            (place, alpha)
        }
    };
    Look {
        alpha: alpha.clamp(0.0, 1.0) as f32,
        shift: SLIDE * (1.0 - place),
    }
}

impl Out {
    fn moving(&self, now: Duration) -> bool {
        if self.travels {
            return false;
        }
        match (self.since, self.back) {
            (_, Some(back)) => now < back + BACK.max(FADE_OUT),
            (Some(since), None) => now < since + OUT.max(FADE_IN),
            (None, None) => false,
        }
    }

    fn look(&self, now: Duration, motion: bool) -> Option<Look> {
        if self.travels {
            self.since?;
            return Some(Look {
                alpha: 1.0,
                shift: 0.0,
            });
        }
        let look = look(self.since?, self.back, now, motion);
        (look.alpha > 0.0).then_some(look)
    }

    /// How long it stays from its first frame: a travelling panda's 8 s
    /// start once it is out.
    fn stays(&self) -> Duration {
        let trip = if self.travels {
            hocus_link::PEEK_TRIP_OUT
        } else {
            Duration::ZERO
        };
        trip + self.what.stays()
    }

    /// How long its way back lasts: the shell's trip home, or the slide.
    fn back_lasts(&self) -> Duration {
        match (self.travels, self.fast) {
            (true, false) => hocus_link::PEEK_TRIP_BACK,
            (true, true) => hocus_link::PEEK_TRIP_BACK_FAST,
            (false, _) => BACK.max(FADE_OUT),
        }
    }
}

impl Peeks {
    /// Which agent's panda is out, and why.
    pub fn out(&self) -> Option<(u64, PeekKind)> {
        match self.out?.what {
            What::Agent(id, kind) => Some((id, kind)),
            What::Screens | What::ScreensNew => None,
        }
    }

    /// Whether the winking panda saying screens moved, or offering to
    /// mirror them, is out.
    pub fn screens_out(&self) -> bool {
        self.out
            .is_some_and(|o| matches!(o.what, What::Screens | What::ScreensNew))
    }

    /// Whether the winking panda offering to mirror the screens is out
    /// (#931), not going back.
    pub fn screens_new_out(&self) -> bool {
        self.out
            .is_some_and(|o| o.what == What::ScreensNew && o.back.is_none())
    }

    /// Since when it is out: its surface's first frame.
    pub fn since(&self) -> Option<Duration> {
        self.out.and_then(|o| o.since)
    }

    /// Whether it is going back.
    pub fn going_back(&self) -> bool {
        self.out.is_some_and(|o| o.back.is_some())
    }
}

/// The halo's concern for why a panda peeks out.
fn concern(kind: PeekKind) -> Concern {
    match kind {
        PeekKind::Waiting => Concern::Waiting,
        PeekKind::Done => Concern::ToSee,
    }
}

impl State {
    /// Whether the peek slides (else it fades in place): neither reduced
    /// motion nor a shell on the CPU, as the popovers.
    pub fn peek_motion(&self) -> bool {
        self.popover_motion()
    }

    /// Whether an agent's own panda travels out of its row (#1038): the
    /// peek moves, the pandas play, and the rows show pandas.
    pub fn peek_travels(&self) -> bool {
        self.peek_motion() && self.pandas_lively() && self.config.agents.pandas
    }

    /// What the halo says began, of what `[agents] peek` lets out (6.16):
    /// each peeks out in turn.
    pub(crate) fn peek_news(&mut self) {
        let news = self.halo.take_news();
        let rule = self.config.agents.peek;
        let peeks = news
            .into_iter()
            .filter_map(|(id, concern)| match concern {
                Concern::Waiting => Some((id, PeekKind::Waiting)),
                Concern::ToSee => Some((id, PeekKind::Done)),
                _ => None,
            })
            .filter(|&(_, kind)| rule.peeks(kind));
        for (id, kind) in peeks {
            self.peek_turn(id, kind);
        }
    }

    /// Agent `id`'s panda peeks out for `kind`, or waits its turn while
    /// another agent's is out or on its way back (#946); a winking
    /// panda's it replaces.
    fn peek_turn(&mut self, id: u64, kind: PeekKind) {
        // Its own panda out (its reminder): it stays 8 s more, as it is.
        let busy = self.peek.out.is_some_and(|o| {
            o.back.is_some() || matches!(o.what, What::Agent(was, _) if was != id)
        });
        if !busy {
            self.peek_out(id, kind);
            return;
        }
        if self.peek.briefing || !self.shell_linked() {
            return;
        }
        // Once each: a newer reason for the same agent takes its turn's.
        self.peek.turns.retain(|&(was, _)| was != id);
        tracing::debug!(
            id,
            kind = kind.name(),
            waiting = self.peek.turns.len() + 1,
            "a peek waits its turn"
        );
        self.peek.turns.push_back((id, kind));
    }

    /// The next waiting peek whose agent still needs it comes out.
    fn peek_next_turn(&mut self) {
        while let Some((id, kind)) = self.peek.turns.pop_front() {
            if self.halo.counts(id, concern(kind)) && self.config.agents.peek.peeks(kind) {
                self.peek_out(id, kind);
                return;
            }
        }
    }

    /// Agent `id`'s panda peeks out for `kind`: the shell draws it, in
    /// place of the one out if one is.
    fn peek_out(&mut self, id: u64, kind: PeekKind) {
        if !self.shell_linked() {
            return;
        }
        if self.peek.briefing {
            tracing::debug!(id, kind = kind.name(), "the briefing is open: no peek");
            return;
        }
        let Some(agent) = self
            .agents
            .told
            .as_ref()
            .and_then(|told| told.iter().find(|a| a.id == id))
            .cloned()
        else {
            return;
        };
        let now = self.now();
        // One out and staying: the new one takes its place as it is, for
        // another 8 s; else it comes out from its surface's next frame.
        let showing = self
            .peek
            .out
            .and_then(|o| o.since.filter(|_| o.back.is_none()));
        tracing::debug!(id, kind = kind.name(), "the panda peeks out");
        let out = Out {
            what: What::Agent(id, kind),
            since: showing,
            stays: None,
            back: None,
            fast: false,
            travels: self.peek_travels(),
        };
        // Its own panda out (its reminder) stays as it is, 8 s more.
        let same = self.peek.out.is_some_and(|o| o.what == out.what);
        let stays = if same { STAYS } else { out.stays() };
        self.peek.out = Some(Out {
            stays: showing.map(|_| now + stays),
            ..out
        });
        self.peek.told += 1;
        self.tell_shell(ToShell::Peek(hocus_link::Peek {
            id,
            kind,
            since: agent.since,
            name: agent.name,
        }));
        self.arm_peek();
        self.redraw = true;
    }

    /// Windows moved with a screen gone or back (windows.md §12): the
    /// winking panda says so for 4 s, unless an agent's panda is out (it
    /// is never replaced), the briefing is open or the session locked.
    pub(crate) fn screens_peek(&mut self, moved: hocus_link::ScreensMoved) {
        tracing::debug!(
            gone = moved.gone,
            windows = moved.apps.len(),
            "the winking panda says the windows moved"
        );
        self.winking_peek(What::Screens, ToShell::ScreensMoved(moved));
    }

    /// A set of screens never seen lit (#931): the winking panda offers
    /// « Recopier » for 8 s, as [`State::screens_peek`] says what moved;
    /// the briefing open, it waits for it to close.
    pub(crate) fn screens_new_peek(&mut self, new: hocus_link::ScreensNew) {
        if self.peek.briefing && !self.locked() {
            tracing::debug!("the briefing is open: the new screens' offer waits");
            self.peek.waiting_new = Some(new);
            return;
        }
        tracing::debug!(inches = new.inches, "the winking panda offers to mirror");
        self.winking_peek(What::ScreensNew, ToShell::ScreensNew(new));
    }

    /// The new screens' offer was answered (« Recopier », or mirroring
    /// started otherwise): it goes back, and one waiting is dropped.
    pub(crate) fn peek_screens_new_answered(&mut self) {
        self.peek.waiting_new = None;
        if self.peek.screens_new_out() {
            self.peek_back();
        }
    }

    /// The winking panda comes out for `what`, the shell told `told`:
    /// unless an agent's panda is out (it is never replaced), the briefing
    /// is open or the session locked.
    fn winking_peek(&mut self, what: What, told: ToShell) {
        if !self.shell_linked() {
            return;
        }
        if self.locked() {
            tracing::debug!("locked: the screens changed, nothing is said");
            return;
        }
        if self.peek.briefing {
            tracing::debug!("the briefing is open: no peek for the screens");
            return;
        }
        if let Some(out) = self.peek.out
            && matches!(out.what, What::Agent(..))
            && out.back.is_none()
        {
            tracing::debug!("an agent's panda is out: the screens' peek is not shown");
            return;
        }
        let now = self.now();
        let showing = self
            .peek
            .out
            .and_then(|o| o.since.filter(|_| o.back.is_none()));
        self.peek.out = Some(Out {
            what,
            since: showing,
            stays: showing.map(|_| now + what.stays()),
            back: None,
            fast: false,
            travels: false,
        });
        self.peek.told += 1;
        self.tell_shell(told);
        self.arm_peek();
        self.redraw = true;
    }

    /// The user clicked the winking panda: it goes back.
    pub(crate) fn peek_closed(&mut self) {
        if self.peek.screens_out() {
            self.peek_back();
        }
    }

    /// A commit of the shell's peek surface `layer`: its first frame
    /// starts the peek's motion, and its 8 s.
    pub fn peek_committed(&mut self, layer: &LayerSurface) {
        let drawn = with_renderer_surface_state(layer.wl_surface(), |s| s.buffer().is_some())
            .unwrap_or(false);
        if !drawn {
            return;
        }
        if !self.peek.layers.contains(layer) {
            self.peek.layers.push(layer.clone());
        }
        let now = self.now();
        if let Some(out) = &mut self.peek.out
            && out.since.is_none()
            && out.back.is_none()
        {
            out.since = Some(now);
            out.stays = Some(now + out.stays());
            self.arm_peek();
        }
        // Its screen alone draws again, as for any layer surface's commit
        // (#826), and its motion asks for the bar's screens at each step
        // (`moved_by_the_bar`): asking every screen here had the others
        // build a scene for each of the shell's frames of the panda (#873).
    }

    /// A layer surface went: if it was a peek's, it is no longer drawn.
    pub fn peek_gone(&mut self, layer: &LayerSurface) {
        self.peek.layers.retain(|l| l != layer);
    }

    /// The user went to agent `id` (its row, the peek itself): its panda
    /// goes back at once (§8 step 5).
    pub(crate) fn peek_gone_to(&mut self, id: u64) {
        if self
            .peek
            .out
            .is_some_and(|o| matches!(o.what, What::Agent(out, _) if out == id))
        {
            self.peek_back_early();
        }
    }

    /// The secretary's briefing opened (`open`) or closed: open, the panda
    /// out goes back at once, with its usual motion, and none comes out
    /// until it closes.
    pub(crate) fn peek_briefing(&mut self, open: bool) {
        self.peek.briefing = open;
        if open {
            self.peek.turns.clear();
        }
        if open && self.peek.out.is_some_and(|o| o.back.is_none()) {
            tracing::debug!("the briefing opens: the panda goes back");
            self.peek_back_early();
        }
        // The new screens' offer that waited shows now, its 8 s (#931).
        if !open
            && let Some(new) = self.peek.waiting_new.take()
            && !self.mirroring()
        {
            self.screens_new_peek(new);
        }
    }

    /// After the agents changed: a panda whose agent no longer waits, or
    /// was seen, or that the user acted on, goes back.
    pub(crate) fn peek_follows(&mut self) {
        let halo = &self.halo;
        self.peek
            .turns
            .retain(|&(id, kind)| halo.counts(id, concern(kind)));
        if let Some(out) = self.peek.out
            && let What::Agent(id, kind) = out.what
            && out.back.is_none()
            && !self.halo.counts(id, concern(kind))
        {
            tracing::debug!(id, "the agent was dealt with: the panda goes back");
            self.peek_back_early();
        }
    }

    /// The panda goes back in now, its time up; not shown yet, it is gone
    /// at once.
    fn peek_back(&mut self) {
        self.send_back(false);
    }

    /// The same before its time (clicked, its agent dealt with, the
    /// briefing opening): a travelling panda's trip home is the fast one.
    fn peek_back_early(&mut self) {
        self.send_back(true);
    }

    /// The panda goes back, `fast` when early: a travelling panda is told
    /// to go home, the shell moving it.
    fn send_back(&mut self, fast: bool) {
        let now = self.now();
        let Some(out) = self.peek.out.filter(|o| o.back.is_none()) else {
            return;
        };
        match out.since {
            Some(since) => {
                if out.travels {
                    self.tell_shell(ToShell::PeekBack { fast });
                }
                self.peek.out = Some(Out {
                    back: Some(now.max(since)),
                    fast,
                    ..out
                });
                self.arm_peek();
                self.redraw = true;
            }
            None => self.peek_end(),
        }
    }

    /// The panda is back: the shell removes its surfaces.
    fn peek_end(&mut self) {
        if self.peek.out.take().is_some() {
            tracing::debug!("the panda is back in the bar");
            self.tell_shell(ToShell::NoPeek);
            self.redraw = true;
        }
        self.peek_next_turn();
        self.arm_peek();
    }

    /// The shell went: its surfaces with it.
    pub(crate) fn peek_shell_gone(&mut self) {
        self.peek.out = None;
        self.peek.turns.clear();
        self.peek.briefing = false;
        self.peek.waiting_new = None;
        self.peek.layers.clear();
        self.arm_peek();
    }

    /// When the peek's next moment is: going back, then back.
    fn peek_next(&self) -> Option<Duration> {
        let out = self.peek.out?;
        match out.back {
            Some(back) => Some(back + out.back_lasts()),
            None => out.stays,
        }
    }

    /// The timer for the peek's next moment, if it is not the one set.
    fn arm_peek(&mut self) {
        let next = self.peek_next();
        if self.peek.timer.as_ref().map(|(at, _)| *at) == next {
            return;
        }
        if let Some((_, token)) = self.peek.timer.take() {
            self.loop_handle.remove(token);
        }
        let Some(at) = next else {
            return;
        };
        let timer = Timer::from_duration(at.saturating_sub(self.now()));
        let inserted = self.loop_handle.insert_source(timer, |_, _, app| {
            app.state.peek.timer = None;
            app.state.peek_due();
            TimeoutAction::Drop
        });
        match inserted {
            Ok(token) => self.peek.timer = Some((at, token)),
            Err(err) => tracing::warn!(%err.error, "no timer for the peek"),
        }
    }

    /// The peek's moment came: it goes back, or it is back. Its timers run
    /// on the real clock; a test holding the motions' clock calls this as
    /// it steps it.
    pub(crate) fn peek_due(&mut self) {
        // A timer may fire a hair early.
        let by = self.now() + Duration::from_millis(1);
        match self.peek.out {
            Some(out) if out.back.is_none() && out.stays.is_some_and(|at| at <= by) => {
                self.peek_back();
            }
            Some(out) if out.back.is_some_and(|b| b + out.back_lasts() <= by) => {
                self.peek_end();
            }
            _ => self.arm_peek(),
        }
    }

    /// The peek moves on; whether it still does.
    pub fn tick_peek(&self, now: Duration) -> bool {
        self.peek.out.is_some_and(|o| o.moving(now))
    }

    /// How the peek surface `layer` is drawn at `now`; `None`: not.
    pub fn peek_look(&self, layer: &LayerSurface, now: Duration) -> Option<Look> {
        if !self.peek.layers.contains(layer) {
            return None;
        }
        self.peek.out?.look(now, self.peek_motion())
    }

    /// How the peek is drawn at `now`, wherever it is; `None`: not drawn.
    pub fn peek_at(&self, now: Duration) -> Option<Look> {
        if self.peek.layers.is_empty() {
            return None;
        }
        self.peek.out?.look(now, self.peek_motion())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const fn ms(n: u64) -> Duration {
        Duration::from_millis(n)
    }

    #[test]
    fn it_slides_out_from_under_the_bar_then_back_in() {
        let at = |now, back| look(ms(1000), back, ms(now), true);
        // In at its first frame: transparent, under the bar.
        assert_eq!(
            at(1000, None),
            Look {
                alpha: 0.0,
                shift: SLIDE
            }
        );
        // Quick out, overshooting a little before it lands at 320 ms.
        let early = at(1080, None);
        assert!(early.shift < SLIDE / 2.0, "{early:?}");
        let over = (1100..1320)
            .map(|t| at(t, None).shift)
            .fold(f64::INFINITY, f64::min);
        assert!(over < -1.0 && over > -15.0, "{over}");
        // Faded in by 260 ms, still from 320 ms.
        assert_eq!(at(1260, None).alpha, 1.0);
        assert_eq!(
            at(1320, None),
            Look {
                alpha: 1.0,
                shift: 0.0
            }
        );
        // Back: slow first, under the bar by 260 ms, gone by 220 ms.
        let back = Some(ms(9320));
        let leaving = at(9400, back);
        assert!(
            leaving.shift < SLIDE / 4.0 && leaving.alpha > 0.3,
            "{leaving:?}"
        );
        assert_eq!(at(9540, back).alpha, 0.0);
        assert!((at(9580, back).shift - SLIDE).abs() < 1e-9);
    }

    #[test]
    fn clicked_on_its_way_out_it_goes_back_from_where_it_is() {
        let back = Some(ms(1100));
        let then = look(ms(1000), None, ms(1100), true);
        let start = look(ms(1000), back, ms(1100), true);
        assert!((start.shift - then.shift).abs() < 1e-9);
        assert!((start.alpha - then.alpha).abs() < 1e-6);
        assert!((look(ms(1000), back, ms(1360), true).shift - SLIDE).abs() < 1e-9);
    }

    #[test]
    fn without_motion_it_fades_in_and_out_in_place() {
        let at = |now, back| look(ms(0), back, ms(now), false);
        for t in [0, 100, 260, 5000] {
            assert_eq!(at(t, None).shift, 0.0);
        }
        assert_eq!(at(0, None).alpha, 0.0);
        let half = at(130, None).alpha;
        assert!(half > 0.5 && half < 1.0, "{half}");
        assert_eq!(at(260, None).alpha, 1.0);
        let back = Some(ms(8000));
        assert_eq!(at(8100, back).shift, 0.0);
        assert!(at(8100, back).alpha > 0.5);
        assert_eq!(at(8220, back).alpha, 0.0);
    }

    #[test]
    fn it_moves_only_on_its_way_out_and_back() {
        let out = Out {
            what: What::Agent(1, PeekKind::Waiting),
            since: Some(ms(0)),
            stays: Some(STAYS),
            back: None,
            fast: false,
            travels: false,
        };
        assert!(out.moving(ms(319)));
        assert!(!out.moving(ms(320)));
        assert!(!out.moving(ms(7999)));
        let back = Out {
            back: Some(STAYS),
            ..out
        };
        assert!(back.moving(STAYS + ms(259)));
        assert!(!back.moving(STAYS + ms(260)));
        let waiting = Out { since: None, ..out };
        assert!(!waiting.moving(ms(10)));
        assert_eq!(waiting.look(ms(10), true), None);
    }

    /// An agent's own panda travelling (#1038): the shell moves it, so
    /// its surface neither slides nor fades, whole from its first frame
    /// until it is gone; its 8 s start once it is out, and going back
    /// lasts its trip home, shorter when it goes early.
    #[test]
    fn a_travelling_panda_neither_slides_nor_fades_and_waits_for_its_trip() {
        let out = Out {
            what: What::Agent(1, PeekKind::Waiting),
            since: Some(ms(0)),
            stays: None,
            back: None,
            fast: false,
            travels: true,
        };
        let whole = Some(Look {
            alpha: 1.0,
            shift: 0.0,
        });
        for t in [0, 16, 160, 320, 5000] {
            assert_eq!(out.look(ms(t), true), whole);
            assert!(!out.moving(ms(t)));
        }
        assert_eq!(out.stays(), hocus_link::PEEK_TRIP_OUT + STAYS);
        let back = Out {
            back: Some(ms(10_000)),
            ..out
        };
        assert_eq!(back.look(ms(10_500), true), whole);
        assert_eq!(back.back_lasts(), hocus_link::PEEK_TRIP_BACK);
        let fast = Out { fast: true, ..back };
        assert_eq!(fast.back_lasts(), hocus_link::PEEK_TRIP_BACK_FAST);
        assert!(fast.back_lasts() < back.back_lasts());
        // The winking panda keeps its slide and its 4 s.
        let wink = Out {
            what: What::Screens,
            travels: false,
            ..out
        };
        assert_eq!(wink.stays(), SCREENS_STAY);
        assert!(wink.moving(ms(100)));
        let waiting = Out { since: None, ..out };
        assert_eq!(waiting.look(ms(10), true), None);
    }
}
