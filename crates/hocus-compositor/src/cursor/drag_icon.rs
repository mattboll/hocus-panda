//! A client's drag icon (`wl_data_device.start_drag`'s `icon`, #1000):
//! drawn with the cursor, under it, at the pointer plus the surface's
//! offset, on every screen it reaches, from the drag's start to its drop
//! or cancel. It moves with the cursor's redraws: nothing runs for it
//! between two. The compositor's own drag (a capture's thumbnail, 5.9)
//! has none.

use smithay::{
    backend::renderer::{
        ImportAll, Renderer,
        element::{
            Kind,
            surface::{WaylandSurfaceRenderElement, render_elements_from_surface_tree},
        },
    },
    desktop::utils::bbox_from_surface_tree,
    reexports::wayland_server::protocol::wl_surface::WlSurface,
    utils::{IsAlive, Logical, Physical, Point, Rectangle},
    wayland::compositor::{SurfaceAttributes, with_states},
};

use crate::State;

/// The surface a client's drag shows under the pointer.
#[derive(Debug)]
pub struct DragIcon {
    surface: WlSurface,
    /// Where its top left corner is from the pointer: the sum of the
    /// offsets its commits gave (`wl_surface.offset`, or `attach`'s for
    /// older clients).
    offset: Point<i32, Logical>,
}

/// The offset `surface`'s last commit gave, taken: each counts once.
fn take_offset(surface: &WlSurface) -> Point<i32, Logical> {
    with_states(surface, |states| {
        states
            .cached_state
            .get::<SurfaceAttributes>()
            .current()
            .buffer_delta
            .take()
            .unwrap_or_default()
    })
}

impl State {
    /// A client's drag began, showing `icon` when it gave one.
    pub fn drag_icon_started(&mut self, icon: Option<WlSurface>) {
        self.pointer.drag_icon = icon.map(|surface| {
            // An offset committed before the drag began counts too.
            let offset = take_offset(&surface);
            DragIcon { surface, offset }
        });
        if self.pointer.drag_icon.is_some() {
            self.redraw = true;
        }
    }

    /// The client's drag ended, dropped or cancelled: its icon goes.
    pub fn drag_icon_ended(&mut self) {
        if self.pointer.drag_icon.take().is_some() {
            self.redraw = true;
        }
    }

    /// `surface` committed: when it is the drag's icon, it moves by the
    /// offset it gave.
    pub(crate) fn drag_icon_committed(&mut self, surface: &WlSurface) {
        if let Some(icon) = &mut self.pointer.drag_icon
            && icon.surface == *surface
        {
            let offset = take_offset(surface);
            if offset != Point::default() {
                icon.offset += offset;
                // Where it was may be on another screen than where it is.
                self.redraw = true;
            }
        }
    }

    /// `surface` is gone: when it was the drag's icon, nothing is drawn
    /// for it any more.
    pub(crate) fn drag_icon_destroyed(&mut self, surface: &WlSurface) {
        if self
            .pointer
            .drag_icon
            .as_ref()
            .is_some_and(|icon| icon.surface == *surface)
        {
            self.drag_icon_ended();
        }
    }

    /// The drag's icon surface, while one shows.
    pub(crate) fn drag_icon_surface(&self) -> Option<&WlSurface> {
        self.pointer
            .drag_icon
            .as_ref()
            .map(|icon| &icon.surface)
            .filter(|surface| surface.alive())
    }

    /// Where the drag's icon is (global, logical pixels), its surfaces'
    /// bounds.
    pub(crate) fn drag_icon_area(&self) -> Option<Rectangle<i32, Logical>> {
        let icon = self.pointer.drag_icon.as_ref()?;
        let surface = self.drag_icon_surface()?;
        let pointer = self.seat.get_pointer()?.current_location();
        Some(bbox_from_surface_tree(
            surface,
            pointer.to_i32_round() + icon.offset,
        ))
    }

    /// The drag icon's elements in a picture of `area` (of the desktop,
    /// logical pixels) drawn at `scale`, front first; none when it does
    /// not reach it.
    pub(crate) fn drag_icon_elements_in<R>(
        &self,
        renderer: &mut R,
        area: Rectangle<f64, Logical>,
        scale: f64,
    ) -> Vec<WaylandSurfaceRenderElement<R>>
    where
        R: Renderer + ImportAll,
        R::TextureId: Clone + 'static,
    {
        let (Some(icon), Some(surface), Some(reach)) = (
            self.pointer.drag_icon.as_ref(),
            self.drag_icon_surface(),
            self.drag_icon_area(),
        ) else {
            return Vec::new();
        };
        if !reach.to_f64().overlaps(area) {
            return Vec::new();
        }
        let Some(pointer) = self.seat.get_pointer().map(|p| p.current_location()) else {
            return Vec::new();
        };
        let at: Point<i32, Physical> = (pointer + icon.offset.to_f64() - area.loc)
            .to_physical(scale)
            .to_i32_round();
        render_elements_from_surface_tree(renderer, surface, at, scale, 1.0, Kind::Unspecified)
    }
}
