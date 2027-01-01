//! A window that holds the pointer (pointer-constraints; #1050,
//! docs/design/windows.md §4): a game, gamescope, or XWayland for a
//! Windows game that grabs or clips the cursor, locks the user's pointer
//! where it is or confines it to a region of its surface.
//!
//! A hold works only while its window has the keyboard, nothing of the
//! desktop takes the pointer, and the pointer is over the region given;
//! it is checked again after each key, button and motion of the user, and
//! as the keyboard's focus moves, so that the pointer is free at once.
//! smithay keeps the constraints and drops a `oneshot` one once
//! deactivated; a `persistent` one is activated again here when the
//! conditions hold. Only the user's seat is held: an agent's pointer
//! (docs/design/mcp.md, "A seat of its own") never is.

use smithay::{
    backend::renderer::utils::with_renderer_surface_state,
    input::pointer::PointerHandle,
    reexports::wayland_server::protocol::wl_surface::WlSurface,
    utils::{Logical, Point, Rectangle},
    wayland::{
        compositor::{RectangleKind, RegionAttributes},
        pointer_constraints::{PointerConstraint, with_pointer_constraint},
        seat::WaylandFocus,
    },
};

use crate::State;

/// The hold on the user's pointer in effect, read before a motion.
pub(crate) enum Hold {
    /// The pointer stays where it is; the application reads only its
    /// relative motion.
    Locked,
    /// The pointer stays on `surface`, whose origin is `origin`, within
    /// `region` (the whole surface when none).
    Confined {
        surface: WlSurface,
        origin: Point<f64, Logical>,
        region: Option<RegionAttributes>,
    },
}

impl State {
    /// The keyboard's focus moved, or a key, a button or a motion of the
    /// user's may have changed what holds: the hold on the user's pointer
    /// is let go when it no longer may, and taken when it may. Never from
    /// within smithay's handlers of a seat, which hold its locks.
    pub(crate) fn pointer_hold_follow(&mut self) {
        let Some(pointer) = self.seat.get_pointer() else {
            return;
        };
        let Some(surface) = pointer.current_focus() else {
            return;
        };
        // At each motion: nothing more to find where no window asks.
        if !with_pointer_constraint(&surface, &pointer, |c| c.is_some()) {
            return;
        }
        let keyboard = self
            .seat
            .get_keyboard()
            .and_then(|k| k.current_focus())
            .and_then(|f| f.wl_surface().map(|s| s.into_owned()));
        let location = pointer.current_location();
        let origin = self.surface_origin(&surface, location);
        let may = !self.desktop_takes_pointer()
            && keyboard.is_some_and(|k| self.root_surface(&k) == self.root_surface(&surface));
        let mut hint = None;
        with_pointer_constraint(&surface, &pointer, |constraint| {
            let Some(constraint) = constraint else {
                return;
            };
            let inside = origin.is_some_and(|o| {
                constraint
                    .region()
                    .is_none_or(|r| r.contains((location - o).to_i32_round()))
            });
            match (constraint.is_active(), may && inside) {
                (false, true) => {
                    tracing::debug!("a window holds the pointer");
                    constraint.activate();
                }
                (true, false) => {
                    tracing::debug!("the pointer is free");
                    if let PointerConstraint::Locked(locked) = &*constraint {
                        hint = locked.cursor_position_hint();
                    }
                    constraint.deactivate();
                }
                _ => {}
            }
        });
        if let Some(hint) = hint {
            self.pointer_to_hint(&pointer, &surface, hint);
        }
    }

    /// The hold on the user's pointer now, for its next motion; let go
    /// first if it no longer may hold (a dialog of the desktop that came
    /// without a key or a click).
    pub(crate) fn pointer_hold(&mut self) -> Option<Hold> {
        self.pointer_hold_follow();
        let pointer = self.seat.get_pointer()?;
        let surface = pointer.current_focus()?;
        if !with_pointer_constraint(&surface, &pointer, |c| c.is_some_and(|c| c.is_active())) {
            return None;
        }
        let origin = self.surface_origin(&surface, pointer.current_location())?;
        with_pointer_constraint(&surface, &pointer, |constraint| {
            let constraint = constraint.filter(|c| c.is_active())?;
            Some(match &*constraint {
                PointerConstraint::Locked(_) => Hold::Locked,
                PointerConstraint::Confined(confined) => Hold::Confined {
                    surface: surface.clone(),
                    origin,
                    region: confined.region().cloned(),
                },
            })
        })
    }

    /// Where a confined pointer moved toward `to` from `from` goes: as
    /// far as it can toward `to` within its surface and the rectangle of
    /// the region it is in, so that a game's edges are reached; where it
    /// is when that is not over the surface (another surface above).
    pub(crate) fn confined_motion(
        &self,
        surface: &WlSurface,
        origin: Point<f64, Logical>,
        region: Option<&RegionAttributes>,
        from: Point<f64, Logical>,
        to: Point<f64, Logical>,
    ) -> Point<f64, Logical> {
        let Some(size) = with_renderer_surface_state(surface, |s| s.surface_size()).flatten()
        else {
            return from;
        };
        let mut area = Rectangle::from_size(size);
        let at = (from - origin).to_i32_round();
        if let Some(region) = region {
            let Some(rect) = region
                .rects
                .iter()
                .filter(|(kind, rect)| matches!(kind, RectangleKind::Add) && rect.contains(at))
                .map(|(_, rect)| *rect)
                .next_back()
            else {
                return from;
            };
            let Some(within) = area.intersection(rect) else {
                return from;
            };
            area = within;
        }
        // The last pixel's centre rounds inside, never onto the edge.
        let local = to - origin;
        let x = local.x.clamp(
            f64::from(area.loc.x),
            f64::from(area.loc.x + area.size.w - 1),
        );
        let y = local.y.clamp(
            f64::from(area.loc.y),
            f64::from(area.loc.y + area.size.h - 1),
        );
        let local = Point::<f64, Logical>::from((x, y));
        let inside = region.is_none_or(|r| r.contains(local.to_i32_round()));
        let to = origin + local;
        let over = self
            .surface_under(to)
            .is_some_and(|(under, _)| under == *surface);
        if inside && over { to } else { from }
    }

    /// Whether something of the desktop takes the pointer from the
    /// windows (§4): the lock screen, the overview, a radial menu, the
    /// authentication dialog, the share's chooser or the capture.
    fn desktop_takes_pointer(&self) -> bool {
        self.locked()
            || self.overview.as_ref().is_some_and(|o| o.open())
            || self.radial_menu.open.is_some()
            || self.auth_holds()
            || self.share.choosing().is_some()
            || self.capture.choosing()
    }

    /// Where `surface`'s origin is: found under the pointer, or its
    /// window's when another surface is above it there.
    fn surface_origin(
        &self,
        surface: &WlSurface,
        location: Point<f64, Logical>,
    ) -> Option<Point<f64, Logical>> {
        if let Some((under, origin)) = self.surface_under(location)
            && under == *surface
        {
            return Some(origin);
        }
        let window = self.window_for(surface)?;
        let at = self.space.element_location(&window)?;
        Some((at - window.geometry().loc).to_f64())
    }

    /// A locked pointer let go goes where its application hinted, from
    /// its surface's origin, when that is inside its window.
    fn pointer_to_hint(
        &mut self,
        pointer: &PointerHandle<State>,
        surface: &WlSurface,
        hint: Point<f64, Logical>,
    ) {
        let Some(window) = self.window_for(&self.root_surface(surface)) else {
            return;
        };
        let Some(origin) = self.surface_origin(surface, pointer.current_location()) else {
            return;
        };
        let to = origin + hint;
        let inside = self
            .space
            .element_geometry(&window)
            .is_some_and(|g| g.to_f64().contains(to));
        if !inside {
            return;
        }
        let was = self.cursor_screens();
        pointer.set_location(to);
        self.redraw_cursor(was);
    }
}
