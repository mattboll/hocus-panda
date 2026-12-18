//! Telling the windows nobody can see that they are suspended (#1022):
//! xdg_toplevel's `suspended` state (xdg-shell v6), which lets a browser
//! or GTK 4 stop drawing instead of falling back to a timer of its own
//! when frame callbacks stop coming.
//!
//! A window is suspended while nothing of it can be seen:
//!
//! - **Locked**: every window, from the moment the lock takes the
//!   screens until it opens, before the first frame after it.
//! - **On a desktop not shown**, or **minimised** (as before).
//! - **Covered whole**: unseen by the frames (`crate::slow_frames`) for
//!   [`COVERED_FOR`], told as soon as a frame draws any of its surfaces.
//!   A window drawn elsewhere (the overview, Alt+Tab's thumbnails, the
//!   actions palette) or shared or recorded is seen, covered or not.
//!
//! Each change goes in one configure, only when the state changes; one
//! staged before another change of the window (its focus) rides along in
//! that change's configure. Frame callbacks keep their own pacing.

use smithay::reexports::{
    calloop::{
        RegistrationToken,
        timer::{TimeoutAction, Timer},
    },
    wayland_protocols::xdg::shell::server::xdg_toplevel,
};
use std::{
    collections::{HashMap, HashSet},
    time::Duration,
};

use crate::{State, model::WindowId, record::Source};

/// How long a window is covered whole before it is told it is suspended:
/// a window covered a moment, as one passes over it, is left drawing.
pub const COVERED_FOR: Duration = Duration::from_secs(2);

#[derive(Debug, Default)]
pub struct Suspend {
    /// The windows told they are suspended (their pending state).
    told: HashSet<WindowId>,
    /// The windows whose pending state changed, not sent yet.
    unsent: Vec<WindowId>,
    /// Since when each window in sight has been covered whole.
    covered_since: HashMap<WindowId, Duration>,
    /// The timer waking the loop when a covered window is due, and when.
    timer: Option<(RegistrationToken, Duration)>,
}

impl State {
    /// Each window told whether it is suspended, if that changed: one
    /// configure each.
    pub(crate) fn tell_suspended(&mut self) {
        self.stage_suspended();
        for id in std::mem::take(&mut self.suspend.unsent) {
            let Some(toplevel) = self.windows.get(&id).and_then(|m| m.window.toplevel()) else {
                continue;
            };
            // Staged before a change that sent it already: nothing again.
            if toplevel.is_initial_configure_sent() {
                toplevel.send_pending_configure();
            }
        }
        self.suspend_timer();
    }

    /// Each window's `suspended` state set where it changed, not sent: a
    /// configure about to go carries it.
    pub(crate) fn stage_suspended(&mut self) {
        let now = self.now();
        let windows = &self.windows;
        self.suspend.told.retain(|id| windows.contains_key(id));
        self.suspend
            .covered_since
            .retain(|id, _| windows.contains_key(id));
        let locked = self.locked();
        let seen_elsewhere = self.windows_shown_elsewhere();
        let ids: Vec<WindowId> = self.windows.keys().copied().collect();
        for id in ids {
            let covered =
                !locked && !seen_elsewhere && self.model.is_shown(id) && self.covered_unshown(id);
            let since = if covered {
                Some(*self.suspend.covered_since.entry(id).or_insert(now))
            } else {
                self.suspend.covered_since.remove(&id);
                None
            };
            let hidden = !self.model.is_shown(id);
            let suspended =
                locked || hidden || since.is_some_and(|s| now.saturating_sub(s) >= COVERED_FOR);
            self.stage_one(id, suspended);
        }
    }

    /// Window `id` told it is suspended, or not, in one configure, if that
    /// changes (minimising, §10).
    pub(crate) fn set_suspended(&mut self, id: WindowId, suspended: bool) {
        self.stage_one(id, suspended);
        self.suspend.unsent.retain(|w| *w != id);
        if let Some(toplevel) = self.windows.get(&id).and_then(|m| m.window.toplevel())
            && toplevel.is_initial_configure_sent()
        {
            toplevel.send_pending_configure();
        }
    }

    fn stage_one(&mut self, id: WindowId, suspended: bool) {
        if self.suspend.told.contains(&id) == suspended {
            return;
        }
        let Some(toplevel) = self.windows.get(&id).and_then(|m| m.window.toplevel()) else {
            return;
        };
        toplevel.with_pending_state(|s| {
            if suspended {
                s.states.set(xdg_toplevel::State::Suspended);
            } else {
                s.states.unset(xdg_toplevel::State::Suspended);
            }
        });
        if suspended {
            self.suspend.told.insert(id);
        } else {
            self.suspend.told.remove(&id);
        }
        if !self.suspend.unsent.contains(&id) {
            self.suspend.unsent.push(id);
        }
    }

    /// Whether window `id`, in sight, is covered whole by the last frames
    /// and shown nowhere else: not shared, not recorded.
    pub(crate) fn covered_unshown(&self, id: WindowId) -> bool {
        let Some(managed) = self.windows.get(&id) else {
            return false;
        };
        self.window_unseen(&managed.window)
            && !self.share.window_shared(id)
            && !self
                .record
                .live()
                .is_some_and(|l| l.source == Source::Window(id.0))
    }

    /// The timer set for the first covered window not yet told, if none
    /// is set for then or sooner.
    fn suspend_timer(&mut self) {
        let due = self
            .suspend
            .covered_since
            .iter()
            .filter(|(id, _)| !self.suspend.told.contains(id))
            .map(|(_, since)| *since + COVERED_FOR)
            .min();
        match (due, self.suspend.timer) {
            (None, Some((token, _))) => {
                self.loop_handle.remove(token);
                self.suspend.timer = None;
                return;
            }
            (None, None) => return,
            (Some(due), Some((_, set))) if set <= due => return,
            (Some(_), Some((token, _))) => self.loop_handle.remove(token),
            (Some(_), None) => {}
        }
        self.suspend.timer = None;
        let Some(due) = due else {
            return;
        };
        let timer = Timer::from_duration(due.saturating_sub(self.now()));
        // The turn after it tells them (`App::after_dispatch`).
        let inserted = self.loop_handle.insert_source(timer, |_, _, app| {
            app.state.suspend.timer = None;
            TimeoutAction::Drop
        });
        match inserted {
            Ok(token) => self.suspend.timer = Some((token, due)),
            Err(err) => tracing::warn!(%err.error, "the covered windows have no timer"),
        }
    }
}
