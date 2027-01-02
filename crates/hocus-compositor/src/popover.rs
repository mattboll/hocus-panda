//! The shell's popovers beside the bar (docs/design/bar.md §9): layer
//! surfaces of the shell's, namespace [`POPOVER_NAMESPACE`], one at a time.
//!
//! The shell draws what is in them; the compositor draws what goes around
//! and under them, as it does for the bar: the glass (the blur of what is
//! behind, in a pane of its own), the shadow, and their motion. A popover
//! fades in and slides 8 px away from the bar over 160 ms from its first
//! frame, and back out over 120 ms once the shell says it closes
//! (`closing`), the shell removing it after that; with reduced motion, or a
//! shell on the CPU, it shows and goes at once. The shell commits it once
//! for that motion: the compositor moves it.
//!
//! A press on none of the shell's surfaces while one shows, or while a
//! surface of the shell's holds the keyboard (the item a popover came from,
//! after `Esc`), is told to the shell (`outside`), which closes it or lets
//! the keyboard go. A popover that holds the keyboard is a menu, opened by
//! a click: that press goes no further, as a press outside a window's menu
//! does not. One opened by hovering does not hold the keyboard: the press
//! goes on to what is under it. The shell sees the presses on its own
//! surfaces itself, which keeps a second click on the item a toggle.
//!
//! The emoji picker (5.7, [`EMOJI_NAMESPACE`]) is drawn and moved as a
//! popover, with its own corners and shadow, the mockup's: it fades in
//! coming down [`EMOJI_RISE`] rather than sliding from the bar. So is the
//! actions palette (#736, [`ACTIONS_NAMESPACE`]): in over 140 ms coming
//! down [`ACTIONS_DROP`](hocus_link::ACTIONS_DROP), out over 100 ms; with reduced motion or a shell
//! on the CPU it still fades, without moving.

use std::time::Duration;

use hocus_link::{
    ACTIONS_NAMESPACE, ACTIONS_RADIUS, EMOJI_NAMESPACE, EMOJI_RADIUS, EMOJI_RISE, EMOJI_ZOOM,
    POPOVER_CLOSE, POPOVER_NAMESPACE, POPOVER_OPEN, POPOVER_SHIFT, ToShell,
};
use smithay::{
    backend::renderer::utils::with_renderer_surface_state,
    desktop::{LayerSurface, layer_map_for_output},
    reexports::wayland_server::Resource,
    utils::{Logical, Point},
    wayland::shell::wlr_layer::KeyboardInteractivity,
};

use crate::{
    State,
    decoration::{FrameIds, ShadowStyle},
    focus::KeyboardFocus,
    motion::{Bezier, Tween},
};

/// The mockup's `box-shadow: 0 14px 40px rgba(0, 0, 0, 0.38)`.
pub const SHADOW: ShadowStyle = ShadowStyle {
    dx: 0.0,
    dy: 14.0,
    blur: 40.0,
    alpha: 0.38,
    radius: hocus_link::RADIUS,
};

/// On light (#1046 §4): `0 16px 40px` at 0.20, what separates a light
/// popover from a light desktop without greying it.
pub const LIGHT_SHADOW: ShadowStyle = ShadowStyle {
    dx: 0.0,
    dy: 16.0,
    blur: 40.0,
    alpha: 0.20,
    radius: hocus_link::RADIUS,
};

/// The other popovers' shadows on light: as much lighter as the popover's.
const LIGHT_WEIGHT: f32 = LIGHT_SHADOW.alpha / SHADOW.alpha;

/// The emoji picker's: the mockup's `0 18px 50px rgba(0, 0, 0, 0.5)`,
/// zoomed.
pub const EMOJI_SHADOW: ShadowStyle = ShadowStyle {
    dx: 0.0,
    dy: 18.0 * EMOJI_ZOOM,
    blur: 50.0 * EMOJI_ZOOM,
    alpha: 0.5,
    radius: EMOJI_RADIUS,
};

/// The actions palette's: the popovers', round its corners.
pub const ACTIONS_SHADOW: ShadowStyle = ShadowStyle {
    radius: ACTIONS_RADIUS,
    ..SHADOW
};

/// The projects' form and card (docs/design/projects.md): the mockup's
/// `0 18px 50px rgba(0, 0, 0, 0.55)`.
pub const PROJECT_SHADOW: ShadowStyle = ShadowStyle {
    dx: 0.0,
    dy: 18.0,
    blur: 50.0,
    alpha: 0.55,
    radius: hocus_link::PROJECT_FORM_RADIUS,
};

/// What a surface moved as a popover is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// A popover of the bar's.
    Popover,
    /// The emoji picker.
    Emoji,
    /// The actions palette.
    Actions,
    /// A project's form or card, under its thumbnail in the overview.
    Project,
}

impl Kind {
    fn of(namespace: &str) -> Self {
        match namespace {
            EMOJI_NAMESPACE => Self::Emoji,
            ACTIONS_NAMESPACE => Self::Actions,
            ns if hocus_link::is_project_surface(ns) => Self::Project,
            _ => Self::Popover,
        }
    }
}

/// The popovers shown, with their motion.
#[derive(Debug, Default)]
pub struct Popovers {
    shown: Vec<Shown>,
}

#[derive(Debug)]
pub struct Shown {
    pub layer: LayerSurface,
    /// Its first frame, on the compositor's clock.
    opened: Duration,
    /// Since when it closes.
    closing: Option<Duration>,
    /// Its shadow's pieces.
    pub ids: FrameIds,
    /// A popover of the bar's, the emoji picker or the palette.
    pub kind: Kind,
    /// How many times its mockup's size the shell draws it: the text size
    /// (#928, #942).
    pub zoom: f64,
}

/// How a popover is drawn at a moment: how opaque, how far toward the
/// bar from where it is, and how far above it (logical pixels).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Look {
    pub alpha: f32,
    pub shift: f64,
    pub rise: f64,
}

/// How the actions palette opened at `opened` (and closing since
/// `closing`) is drawn at `now`: it fades in over 140 ms coming down 8 px
/// (`ease-out`), and out over 100 ms (`ease-in`); without `motion`, it
/// only fades.
fn actions_look(opened: Duration, closing: Option<Duration>, now: Duration, motion: bool) -> Look {
    let shown = match closing {
        None => Tween::new(opened, hocus_link::ACTIONS_OPEN, Bezier::EASE_OUT).at(now),
        Some(since) => 1.0 - Tween::new(since, hocus_link::ACTIONS_CLOSE, Bezier::EASE_IN).at(now),
    }
    .clamp(0.0, 1.0);
    Look {
        alpha: shown as f32,
        shift: 0.0,
        rise: if motion {
            hocus_link::ACTIONS_DROP * (1.0 - shown)
        } else {
            0.0
        },
    }
}

/// How a popover opened at `opened` (and closing since `closing`) is drawn
/// at `now`.
fn look(opened: Duration, closing: Option<Duration>, now: Duration, motion: bool) -> Look {
    // Shown: 0 to 1 as it opens, back to 0 as it closes.
    let shown = match (closing, motion) {
        (Some(_), false) => 0.0,
        (None, false) => 1.0,
        (None, true) => Tween::new(opened, POPOVER_OPEN, Bezier::EASE_OUT).at(now),
        (Some(since), true) => 1.0 - Tween::new(since, POPOVER_CLOSE, Bezier::EASE_IN).at(now),
    };
    let shown = shown.clamp(0.0, 1.0);
    Look {
        alpha: shown as f32,
        shift: POPOVER_SHIFT * (1.0 - shown),
        rise: 0.0,
    }
}

impl Shown {
    /// Its shadow, at the text size, on a light surface or a dark one.
    pub fn shadow(&self, light: bool) -> ShadowStyle {
        let style = match (self.kind, light) {
            (Kind::Popover, false) => SHADOW,
            (Kind::Popover, true) => LIGHT_SHADOW,
            (Kind::Emoji, _) => EMOJI_SHADOW,
            (Kind::Actions, false) => ACTIONS_SHADOW,
            (Kind::Actions, true) => ShadowStyle {
                radius: ACTIONS_RADIUS,
                ..LIGHT_SHADOW
            },
            (Kind::Project, _) => ShadowStyle {
                radius: self.mockup_radius(),
                ..PROJECT_SHADOW
            },
        };
        let style = match (self.kind, light) {
            (Kind::Emoji | Kind::Project, true) => ShadowStyle {
                alpha: style.alpha * LIGHT_WEIGHT,
                ..style
            },
            _ => style,
        };
        style.zoomed(self.zoom)
    }

    /// Its corners' radius, at the text size.
    pub fn radius(&self) -> f64 {
        self.mockup_radius() * self.zoom
    }

    fn mockup_radius(&self) -> f64 {
        match self.kind {
            Kind::Popover => hocus_link::RADIUS,
            Kind::Emoji => EMOJI_RADIUS,
            Kind::Actions => ACTIONS_RADIUS,
            Kind::Project if self.layer.namespace() == hocus_link::PROJECT_CARD_NAMESPACE => {
                hocus_link::PROJECT_CARD_RADIUS
            }
            Kind::Project if self.layer.namespace() == hocus_link::PROJECT_CLOSE_NAMESPACE => {
                hocus_link::PROJECT_CLOSE_RADIUS
            }
            Kind::Project => hocus_link::PROJECT_FORM_RADIUS,
        }
    }

    /// How far it comes down from as it opens (and goes back up to), at
    /// the text size.
    pub fn reach(&self) -> f64 {
        let reach = match self.kind {
            Kind::Popover => 0.0,
            Kind::Emoji => EMOJI_RISE,
            Kind::Actions => hocus_link::ACTIONS_DROP,
            Kind::Project => hocus_link::PROJECT_RISE,
        };
        reach * self.zoom
    }

    fn moving(&self, now: Duration) -> bool {
        let (open, close) = if self.kind == Kind::Actions {
            (hocus_link::ACTIONS_OPEN, hocus_link::ACTIONS_CLOSE)
        } else {
            (POPOVER_OPEN, POPOVER_CLOSE)
        };
        match self.closing {
            Some(since) => now < since + close,
            None => now < self.opened + open,
        }
    }
}

impl Popovers {
    /// The text size changed (#928): the popovers showing are drawn `zoom`
    /// times their mockup's size from now on.
    pub fn zoom(&mut self, zoom: f64) {
        for shown in &mut self.shown {
            if hocus_link::follow_text_scale(shown.layer.namespace()) {
                shown.zoom = zoom;
            }
        }
    }

    /// The popover `layer`, if it shows, and how.
    pub fn look(&self, layer: &LayerSurface, now: Duration, motion: bool) -> Option<Look> {
        let shown = self.shown(layer)?;
        Some(match shown.kind {
            Kind::Popover => {
                let look = look(shown.opened, shown.closing, now, motion);
                Look {
                    shift: look.shift * shown.zoom,
                    ..look
                }
            }
            Kind::Emoji | Kind::Project => {
                let look = look(shown.opened, shown.closing, now, motion);
                let reach = shown.reach();
                Look {
                    alpha: look.alpha,
                    shift: 0.0,
                    rise: if motion {
                        reach * f64::from(1.0 - look.alpha)
                    } else {
                        0.0
                    },
                }
            }
            Kind::Actions => {
                let look = actions_look(shown.opened, shown.closing, now, motion);
                Look {
                    rise: look.rise * shown.zoom,
                    ..look
                }
            }
        })
    }

    pub fn shown(&self, layer: &LayerSurface) -> Option<&Shown> {
        self.shown.iter().find(|s| &s.layer == layer)
    }

    /// Whether one is still moving at `now`.
    pub fn tick(&self, now: Duration, motion: bool) -> bool {
        // The palette fades in and out even without motion.
        self.shown
            .iter()
            .any(|s| s.moving(now) && (motion || s.kind == Kind::Actions))
    }

    /// The popovers showing and not closing.
    fn open(&self) -> impl Iterator<Item = &Shown> {
        self.shown.iter().filter(|s| s.closing.is_none())
    }

    /// Whether a project's form or card shows, not closing.
    pub fn project_open(&self) -> bool {
        self.open().any(|s| s.kind == Kind::Project)
    }
}

impl State {
    /// Whether popovers move in and out.
    pub fn popover_motion(&self) -> bool {
        !self.reduced_motion() && !self.shell.software
    }

    /// A commit of the shell's popover `layer`: its first frame starts its
    /// motion.
    pub fn popover_committed(&mut self, layer: &LayerSurface) {
        if self.panel.popovers.shown(layer).is_some() {
            return;
        }
        let drawn = with_renderer_surface_state(layer.wl_surface(), |s| s.buffer().is_some())
            .unwrap_or(false);
        if !drawn {
            return;
        }
        let opened = self.now();
        let zoom = self.zoom_of(layer.namespace());
        self.panel.popovers.shown.push(Shown {
            layer: layer.clone(),
            opened,
            closing: None,
            ids: FrameIds::default(),
            kind: Kind::of(layer.namespace()),
            zoom,
        });
        self.redraw = true;
    }

    /// The shell says its popovers of `namespace` close.
    pub fn popovers_closing(&mut self, namespace: &str) {
        if Kind::of(namespace) == Kind::Popover && namespace != POPOVER_NAMESPACE {
            return;
        }
        let now = self.now();
        for shown in &mut self.panel.popovers.shown {
            if shown.layer.namespace() == namespace {
                shown.closing.get_or_insert(now);
            }
        }
        self.redraw = true;
    }

    /// A layer surface went: if it was a popover, its motion goes too.
    pub fn popover_gone(&mut self, layer: &LayerSurface) {
        self.panel.popovers.shown.retain(|s| &s.layer != layer);
    }

    /// A press at `at`: told to the shell when it lands on none of its
    /// surfaces while a popover shows or one of its surfaces holds the
    /// keyboard. Whether the press stops there: a menu's.
    pub fn press_outside_shell(&mut self, at: Point<f64, Logical>) -> bool {
        let open: Vec<LayerSurface> = self
            .panel
            .popovers
            .open()
            .map(|s| s.layer.clone())
            .collect();
        let keyboard = self.shell_keyboard();
        let launcher = self
            .space
            .outputs()
            .find_map(|o| self.launcher_on(o))
            .filter(|_| self.panel.launchers.open());
        let Some(shell) = open
            .first()
            .cloned()
            .or_else(|| launcher.clone())
            .or_else(|| keyboard.clone())
        else {
            return false;
        };
        let on_shell = self
            .surface_under(at)
            .is_some_and(|(surface, _)| surface.id().same_client_as(&shell.wl_surface().id()));
        if on_shell {
            return false;
        }
        self.tell_shell(ToShell::Outside);
        // The launcher open on another screen closes, as a menu does.
        launcher.is_some()
            || open.iter().any(|layer| {
                layer.cached_state().keyboard_interactivity == KeyboardInteractivity::Exclusive
            })
    }

    /// The shell's layer surface holding the keyboard, if one does.
    fn shell_keyboard(&self) -> Option<LayerSurface> {
        let focus = self.seat.get_keyboard()?.current_focus()?;
        let KeyboardFocus::Wayland(surface) = focus else {
            return None;
        };
        self.space.outputs().find_map(|output| {
            let map = layer_map_for_output(output);
            map.layers()
                .find(|l| {
                    l.wl_surface() == &surface
                        && (l.namespace().starts_with("hocus-bar")
                            || l.namespace() == EMOJI_NAMESPACE
                            || l.namespace() == ACTIONS_NAMESPACE
                            || hocus_link::is_project_surface(l.namespace()))
                })
                .cloned()
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(opened: u64, closing: Option<u64>, now: u64, motion: bool) -> Look {
        let ms = Duration::from_millis;
        look(ms(opened), closing.map(ms), ms(now), motion)
    }

    #[test]
    fn a_popover_fades_and_slides_in_then_out() {
        // At its first frame: transparent, 8 px toward the bar.
        let start = at(1000, None, 1000, true);
        assert_eq!(start.alpha, 0.0);
        assert_eq!(start.shift, POPOVER_SHIFT);
        // Ease-out: most of the way at half the time; home at 160 ms.
        let mid = at(1000, None, 1080, true);
        assert!(mid.alpha > 0.6 && mid.alpha < 1.0, "{mid:?}");
        assert_eq!(
            at(1000, None, 1160, true),
            Look {
                alpha: 1.0,
                shift: 0.0,
                rise: 0.0
            }
        );
        // Closing, ease-in: little gone at first, gone at 120 ms.
        let early = at(1000, Some(2000), 2030, true);
        assert!(early.alpha > 0.8, "{early:?}");
        assert_eq!(at(1000, Some(2000), 2120, true).alpha, 0.0);
        // Without motion: at once, both ways.
        assert_eq!(at(1000, None, 1000, false).alpha, 1.0);
        assert_eq!(at(1000, Some(2000), 2000, false).alpha, 0.0);
    }

    #[test]
    fn the_palette_comes_down_fading_and_without_motion_only_fades() {
        let ms = Duration::from_millis;
        let start = actions_look(ms(1000), None, ms(1000), true);
        assert_eq!((start.alpha, start.rise), (0.0, hocus_link::ACTIONS_DROP));
        let mid = actions_look(ms(1000), None, ms(1070), true);
        assert!(
            mid.alpha > 0.5 && mid.alpha < 1.0 && mid.rise > 0.0,
            "{mid:?}"
        );
        assert_eq!(
            actions_look(ms(1000), None, ms(1140), true),
            Look {
                alpha: 1.0,
                shift: 0.0,
                rise: 0.0
            }
        );
        assert_eq!(
            actions_look(ms(1000), Some(ms(2000)), ms(2100), true).alpha,
            0.0
        );
        // Reduced motion: a fade, in place.
        let still = actions_look(ms(1000), None, ms(1070), false);
        assert!(still.alpha > 0.5 && still.alpha < 1.0, "{still:?}");
        assert_eq!(still.rise, 0.0);
        let out = actions_look(ms(1000), Some(ms(2000)), ms(2050), false);
        assert!(out.alpha > 0.0 && out.alpha < 1.0, "{out:?}");
    }
}
