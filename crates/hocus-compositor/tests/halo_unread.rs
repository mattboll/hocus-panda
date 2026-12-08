//! Something unread lights the bar (bar.md §6, "Something unread", #1002):
//! the real shell on the CPU, serving the notifications on the test's own
//! bus (the notifications' bed). Pixman draws no halo: the model's
//! `halo_concern()` says what it would show, and `halo_unread_news()` how
//! many times the shell said `unread new` (a wave, where one is drawn).
//!
//! The notifications are sent by the test's process, which draws the test
//! windows too: one sent while one of them holds the focus would be that
//! window's (#923's process rule), so each scenario sends before it opens
//! a window, or opens one for each application first (a notification of
//! an application with a window is that window's), but where it means to
//! send from the focused application.
//!
//! The tray item's `NeedsAttention`, the waiting and stuck agents' order
//! and the screen share's hold are the shell's and the halo's unit tests
//! (`notifications::stack::unread`, `halo`).

use crate::common;

use std::time::Duration;

use hocus_compositor::halo::Concern;

use super::notifications::{Bed, Notice, ready, start};

const WAIT: Duration = Duration::from_secs(10);

impl Bed {
    /// Waits until the halo shows `concern`.
    fn halo_is(&mut self, concern: Option<Concern>) -> anyhow::Result<()> {
        let shown = self
            .hp
            .dispatch_until(WAIT, |hp| hp.halo_concern() == concern)?;
        anyhow::ensure!(
            shown,
            "the halo shows {:?}, not {concern:?}",
            self.hp.halo_concern()
        );
        Ok(())
    }

    /// Waits until the shell said `unread new` `n` times in all.
    fn news(&mut self, n: u64) -> anyhow::Result<()> {
        let said = self
            .hp
            .dispatch_until(WAIT, |hp| hp.halo_unread_news() == n)?;
        anyhow::ensure!(
            said,
            "`unread new` said {} times, not {n}",
            self.hp.halo_unread_news()
        );
        Ok(())
    }

    /// A window for each application, then another one's, focused.
    fn windows(&mut self) -> anyhow::Result<()> {
        for app in [
            "org.example.Chat",
            "org.example.Courriel",
            "org.example.Other",
        ] {
            common::open(&mut self.hp, app, (500, 300))?;
            self.logged(&format!("its notifications seen app=\"{app}\""))?;
        }
        Ok(())
    }

    fn from(&mut self, app: &str, summary: &str) -> anyhow::Result<u32> {
        self.notify(Notice {
            app,
            summary,
            ..Notice::default()
        })
    }
}

const UNREAD: Option<Concern> = Some(Concern::Unread);

#[test]
fn a_notification_lights_the_halo_until_its_application_is_opened() -> anyhow::Result<()> {
    let Some(shell) = ready() else {
        return Ok(());
    };
    let mut bed = start(&shell, |_, _| {})?;
    bed.from("Chat", "Hugo dans #dev")?;
    bed.halo_is(UNREAD)?;
    bed.news(1)?;
    common::open(&mut bed.hp, "org.example.Chat", (600, 400))?;
    bed.halo_is(None)?;
    Ok(())
}

#[test]
fn opening_the_history_ends_it() -> anyhow::Result<()> {
    let Some(shell) = ready() else {
        return Ok(());
    };
    let mut bed = start(&shell, |_, _| {})?;
    bed.from("Chat", "Hugo dans #dev")?;
    bed.halo_is(UNREAD)?;
    bed.open_history()?;
    bed.halo_is(None)?;
    Ok(())
}

#[test]
fn clicking_its_line_ends_it() -> anyhow::Result<()> {
    let Some(shell) = ready() else {
        return Ok(());
    };
    let mut bed = start(&shell, |_, _| {})?;
    bed.from("Chat", "Hugo dans #dev")?;
    bed.from("Courriel", "Facture")?;
    bed.halo_is(UNREAD)?;
    for (app, after) in [("Courriel", UNREAD), ("Chat", None)] {
        // What still needs the user is at the top, the newest first.
        let shows = bed.open_history()?;
        anyhow::ensure!(shows.contains(&format!("history={app} ")), "{shows}");
        let items = bed.history_items();
        let item = bed.history_item(&items[0])?;
        common::point(&mut bed.hp, item)?;
        bed.idle(Duration::from_millis(100))?;
        bed.click(item)?;
        // The history closes on the click: what it listed is noticed but
        // the bubbles still on screen; the line clicked is seen.
        bed.halo_is(after)?;
    }
    Ok(())
}

#[test]
fn nothing_while_not_to_be_disturbed_then_it_comes_back_with_a_wave() -> anyhow::Result<()> {
    let Some(shell) = ready() else {
        return Ok(());
    };
    let mut bed = start(&shell, |_, _| {})?;
    bed.hp.set_dnd(true);
    bed.logged("do not disturb on=true")?;
    let mark = bed.mark();
    bed.from("Chat", "Hugo dans #dev")?;
    bed.logged_since(mark, "the bell unread=1")?;
    bed.idle(Duration::from_millis(300))?;
    assert_eq!(bed.hp.halo_concern(), None);
    assert_eq!(bed.hp.halo_unread_news(), 0);
    bed.hp.set_dnd(false);
    bed.halo_is(UNREAD)?;
    bed.news(1)?;
    Ok(())
}

#[test]
fn each_new_notification_runs_a_wave() -> anyhow::Result<()> {
    let Some(shell) = ready() else {
        return Ok(());
    };
    let mut bed = start(&shell, |_, _| {})?;
    bed.windows()?;
    bed.from("Chat", "Hugo dans #dev")?;
    bed.news(1)?;
    bed.from("Courriel", "Facture")?;
    bed.news(2)?;
    // Chat opened, then one of Chat's while it holds the focus: nothing.
    let mark = bed.mark();
    common::open(&mut bed.hp, "org.example.Chat", (600, 400))?;
    bed.logged_since(mark, "its notifications seen app=\"org.example.Chat\"")?;
    bed.from("Chat", "Inès dans #général")?;
    bed.idle(Duration::from_millis(1000))?;
    assert_eq!(bed.hp.halo_unread_news(), 2);
    assert_eq!(bed.hp.halo_concern(), UNREAD, "Courriel's still");
    Ok(())
}

#[test]
fn what_never_lights_it() -> anyhow::Result<()> {
    let Some(shell) = ready() else {
        return Ok(());
    };
    let mut bed = start(&shell, |_, _| {})?;
    let mark = bed.mark();
    bed.notify(Notice {
        app: "Chat",
        summary: "Hugo dans #dev",
        urgency: Some(0),
        ..Notice::default()
    })?;
    bed.logged_since(mark, "the bell unread=1")?;
    common::open(&mut bed.hp, "org.example.Chat", (600, 400))?;
    bed.logged("its notifications seen app=\"org.example.Chat\"")?;
    bed.from("Chat", "Inès dans #général")?;
    bed.idle(Duration::from_millis(1000))?;
    assert_eq!(bed.hp.halo_concern(), None);
    assert_eq!(bed.hp.halo_unread_news(), 0);
    Ok(())
}

#[test]
fn an_application_switched_off_lights_nothing() -> anyhow::Result<()> {
    let Some(shell) = ready() else {
        return Ok(());
    };
    let mut config = hocus_compositor::Config::default();
    let mut bed = start(&shell, |_, c| {
        c.notifications.halo.insert("chat".to_owned(), false);
        config = c.clone();
    })?;
    bed.windows()?;
    bed.from("Chat", "Hugo dans #dev")?;
    bed.idle(Duration::from_millis(1000))?;
    assert_eq!(bed.hp.halo_concern(), None);
    bed.from("Courriel", "Facture")?;
    bed.halo_is(UNREAD)?;
    common::open(&mut bed.hp, "org.example.Courriel", (600, 400))?;
    bed.halo_is(None)?;
    // The key taken out, followed live: Chat's lights it, without a wave.
    config.notifications.halo.clear();
    bed.hp.reconfigure(config);
    bed.halo_is(UNREAD)?;
    assert_eq!(bed.hp.halo_unread_news(), 1);
    Ok(())
}
