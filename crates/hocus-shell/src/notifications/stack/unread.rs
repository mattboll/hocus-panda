//! Something unread lights the bar (bar.md §6, "Something unread", #1002):
//! the shell decides it, as it holds the notifications and their states,
//! the user's focus, do not disturb, the share's hold, the tray's statuses
//! and each application's switch (`[notifications.halo]`); the compositor's
//! halo shows it, told `unread new`, `on` or `off`.
//!
//! What lights it: a notification new in the bell (a bubble on screen
//! counts), of an application whose halo is on, but the desktop's own, a
//! low one, and one that came while its application held the focus; and a
//! tray item asking for attention, of an application whose halo is on.
//! Nothing while not to be disturbed, while the screen is shared; no
//! notification while the history shows.

use std::collections::BTreeSet;

use hocus_link::{AppFocus, Unread};

use super::{Effect, Kept, Sight, Stack, Urgency};

/// A tray item asking for attention: its `Id` (empty: none) and its
/// process (0: not known).
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Wants {
    pub id: String,
    pub pid: u32,
}

/// What the compositor was told, and what lit it then.
#[derive(Debug, Default)]
pub(super) struct Told {
    on: bool,
    /// Held: not to be disturbed, or the screen shared.
    held: bool,
    /// The notifications that would light it, switches and holds aside.
    notes: BTreeSet<u64>,
    /// The tray items that would, switches and holds aside.
    items: BTreeSet<Wants>,
}

impl Stack {
    /// Whether `kept` would light the bar, its switch and the holds aside.
    fn may_light(&self, kept: &Kept) -> bool {
        matches!(kept.seen, Sight::Showing | Sight::New)
            && !kept.own
            && kept.note.urgency != Urgency::Low
            && !self.quiet.contains(&kept.key)
    }

    /// Whether the tray item `item`'s application lights the bar: by its
    /// `Id`, and by its process's window's application id.
    fn item_lights(&self, item: &Wants) -> bool {
        let by_window = self.app_focus.as_ref().and_then(|focus| {
            focus
                .windows
                .iter()
                .find(|(_, pid)| item.pid != 0 && *pid == item.pid)
                .map(|(app, _)| app.as_str())
        });
        [
            Some(item.id.as_str()).filter(|id| !id.is_empty()),
            by_window,
        ]
        .into_iter()
        .flatten()
        .all(|id| self.levels.lights_the_bar(id))
    }

    /// Whether something unread lights the bar now.
    pub fn unread(&self) -> bool {
        !self.held()
            && (self.lit_notes().next().is_some()
                || self.attention.iter().any(|i| self.item_lights(i)))
    }

    fn held(&self) -> bool {
        self.dnd.is_on() || self.sharing.is_some()
    }

    /// The notifications that light it, the holds aside: none while the
    /// history shows (its badge says 0).
    fn lit_notes(&self) -> impl Iterator<Item = &Kept> {
        let open = self.history.is_open();
        self.history
            .items()
            .iter()
            .filter(move |k| !open && self.may_light(k) && self.levels.lights_the_bar(&k.app_id()))
    }

    /// The compositor is told what changed: `new` when it starts with
    /// something that just came, or as do not disturb or the share ends,
    /// and for each further notification; `on` when it comes back without
    /// (a switch turned back on, the history closed on a pinned one);
    /// `off` when it ends.
    pub(super) fn tell_unread(&mut self, effects: &mut Vec<Effect>) {
        self.quiet
            .retain(|key| self.history.items().iter().any(|k| k.key == *key));
        let notes: BTreeSet<u64> = self
            .history
            .items()
            .iter()
            .filter(|k| self.may_light(k))
            .map(|k| k.key)
            .collect();
        let items: BTreeSet<Wants> = self.attention.iter().cloned().collect();
        let held = self.held();
        let on = self.unread();
        let fresh_note = self.lit_notes().any(|k| !self.told.notes.contains(&k.key));
        let fresh_item = self
            .attention
            .iter()
            .any(|i| self.item_lights(i) && !self.told.items.contains(i));
        let released = self.told.held && !held;
        let said = match (self.told.on, on) {
            (false, true) if fresh_note || fresh_item || released => Some(Unread::New),
            (false, true) => Some(Unread::On),
            (true, true) if fresh_note => Some(Unread::New),
            (true, false) => Some(Unread::Off),
            _ => None,
        };
        if let Some(said) = said {
            tracing::debug!(?said, "something unread, for the halo");
            effects.push(Effect::Unread(said));
        }
        self.told = Told {
            on,
            held,
            notes,
            items,
        };
    }

    /// Whether `note`, coming now, is of the application holding the
    /// user's focus: it lights nothing, now or later.
    pub(super) fn came_focused(&mut self, key: u64, focus_of: impl Fn(&AppFocus) -> bool) {
        if self.app_focus.as_ref().is_some_and(focus_of) {
            self.quiet.insert(key);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use hocus_link::{NotifyLevels, Unread as U};

    use super::super::tests::{note, notify, restored_now, stack};
    use super::*;
    use crate::notifications::{dnd::Dnd, stack::Input};

    /// What the halo was told by `effects`.
    fn told(effects: &[Effect]) -> Vec<U> {
        effects
            .iter()
            .filter_map(|e| match e {
                Effect::Unread(u) => Some(*u),
                _ => None,
            })
            .collect()
    }

    fn from(id: u32, app: &str) -> Input {
        let mut n = note(id);
        app.clone_into(&mut n.app);
        notify(n)
    }

    fn focus(app: &str) -> Input {
        Input::AppFocus(AppFocus {
            app: app.to_owned(),
            pid: 100,
            windows: vec![(app.to_owned(), 100), ("hocus-owl".to_owned(), 700)],
        })
    }

    #[test]
    fn a_new_one_lights_it_with_a_wave_each_and_opening_its_application_ends_it() {
        let mut s = stack();
        let t0 = Instant::now();
        restored_now(&mut s, 0);
        assert_eq!(told(&s.handle(from(1, "Chat"), t0)), [U::New]);
        assert!(s.unread());
        // A further one, another application's: a wave again.
        assert_eq!(told(&s.handle(from(2, "Courriel"), t0)), [U::New]);
        // One from the application holding the focus: nothing, ever.
        s.handle(focus("org.example.Other"), t0);
        assert!(told(&s.handle(from(3, "org.example.Other"), t0)).is_empty());
        // Chat opened: still Courriel's; Courriel opened: off.
        assert!(told(&s.handle(focus("Chat"), t0)).is_empty());
        assert_eq!(told(&s.handle(focus("Courriel"), t0)), [U::Off]);
        assert!(!s.unread());
        // Away from it, the one that came while focused still lights nothing.
        s.handle(focus("Chat"), t0);
        assert!(!s.unread());
    }

    #[test]
    fn what_never_lights_it() {
        let mut s = stack();
        let t0 = Instant::now();
        restored_now(&mut s, 0);
        let mut low = note(1);
        low.urgency = Urgency::Low;
        s.handle(notify(low), t0);
        let mut agent = note(2);
        agent.agent = true;
        s.handle(notify(agent), t0);
        s.handle(Input::Keep(Box::new(note(9))), t0);
        assert!(!s.unread());
        assert!(s.told.notes.is_empty());
    }

    #[test]
    fn the_history_ends_it_and_a_tray_item_keeps_it() {
        let mut s = stack();
        let t0 = Instant::now();
        restored_now(&mut s, 0);
        s.handle(from(1, "Chat"), t0);
        // Its bubble goes, unseen: new in the bell, still lit.
        let later = t0 + std::time::Duration::from_secs(60);
        s.tick(later);
        s.tick(later + std::time::Duration::from_secs(1));
        assert_eq!(s.badge(), 1);
        assert!(s.unread());
        let wants = Wants {
            id: "hocus-owl".to_owned(),
            pid: 700,
        };
        // Already on: an item asking adds no wave.
        assert!(told(&s.handle(Input::Attention(vec![wants.clone()]), t0)).is_empty());
        let open = |open| Input::History { open, wall: 0 };
        assert!(told(&s.handle(open(true), t0)).is_empty());
        assert!(s.unread(), "the item still asks");
        assert_eq!(told(&s.handle(Input::Attention(Vec::new()), t0)), [U::Off]);
        s.handle(open(false), t0);
        // An item alone starts it, with a wave.
        assert_eq!(told(&s.handle(Input::Attention(vec![wants]), t0)), [U::New]);
    }

    #[test]
    fn holds_take_it_out_and_their_end_brings_it_back_with_a_wave() {
        let mut s = stack();
        let t0 = Instant::now();
        restored_now(&mut s, 0);
        let wall = jiff::Zoned::now();
        let dnd = Dnd::starting(crate::notifications::dnd::Choice::Hour, t0, &wall);
        s.handle(Input::Dnd(dnd), t0);
        assert!(told(&s.handle(from(1, "Chat"), t0)).is_empty());
        assert_eq!(s.badge(), 1);
        assert_eq!(told(&s.handle(Input::Dnd(Dnd::Off), t0)), [U::New]);
        assert_eq!(told(&s.handle(Input::Sharing(true), t0)), [U::Off]);
        assert_eq!(told(&s.handle(Input::Sharing(false), t0)), [U::New]);
    }

    #[test]
    fn an_application_switched_off_lights_nothing_and_back_on_without_a_wave() {
        let mut s = stack();
        let t0 = Instant::now();
        restored_now(&mut s, 0);
        let off = Input::Levels(NotifyLevels {
            halo: [("chat".to_owned(), false), ("hocus-owl".to_owned(), false)].into(),
            ..NotifyLevels::default()
        });
        s.handle(off, t0);
        s.handle(focus("org.example.Other"), t0);
        assert!(told(&s.handle(from(1, "Chat"), t0)).is_empty());
        // Its tray item, by its process's window's application id.
        let by_window = Wants {
            id: String::new(),
            pid: 700,
        };
        assert!(told(&s.handle(Input::Attention(vec![by_window]), t0)).is_empty());
        assert!(!s.unread());
        assert_eq!(told(&s.handle(from(2, "Courriel"), t0)), [U::New]);
        assert_eq!(told(&s.handle(focus("Courriel"), t0)), [U::Off]);
        // Turned back on: the glow, no wave.
        let on = Input::Halo {
            id: "Chat".to_owned(),
            on: true,
        };
        assert_eq!(told(&s.handle(on, t0)), [U::On]);
    }
}
