//! What an output shows, front first: the cursor, the ink drawn on the
//! screen (`crate::ink`), the layer surfaces above
//! the windows, a fullscreen window, the snap preview, windows leaving,
//! the windows with their grips, rims and shadows (opening, settling and
//! wobbling as they go), the bar's own surfaces and its glass unless the
//! bar is in front (`crate::front`), and the layers under them; and what
//! clients are told once a frame is out.

mod aurora;
mod creatures;
mod daylight;
mod depth;
mod fireflies;
mod garland;
mod koi;
mod layers;
mod leaving;
mod moments;
mod raindrops;
mod snow;
mod stack;

use std::{ops::ControlFlow, time::Duration};

use smithay::{
    backend::renderer::{
        ImportAll, ImportMem, Renderer, RendererSuper, Texture,
        element::{
            AsRenderElements, Element, Kind, RenderElementState, RenderElementStates,
            default_primary_scanout_output_compare,
            memory::MemoryRenderBufferRenderElement,
            render_elements,
            solid::SolidColorRenderElement,
            surface::{WaylandSurfaceRenderElement, render_elements_from_surface_tree},
            texture::TextureRenderElement,
            utils::{CropRenderElement, Relocate, RelocateRenderElement, RescaleRenderElement},
        },
    },
    desktop::{
        PopupManager, layer_map_for_output,
        utils::{
            OutputPresentationFeedback, send_frames_surface_tree, surface_primary_scanout_output,
            update_surface_primary_scanout_output,
        },
    },
    input::pointer::CursorImageStatus,
    output::Output,
    reexports::wayland_protocols::wp::presentation_time::server::wp_presentation_feedback,
    reexports::wayland_server::protocol::wl_surface::WlSurface,
    utils::{Logical, Monotonic, Physical, Point, Rectangle, Scale},
    wayland::{
        compositor::{
            SurfaceData, TraversalAction, send_surface_state, with_surface_tree_downward,
        },
        fractional_scale::with_fractional_scale,
        presentation::Refresh,
        shell::wlr_layer::Layer,
    },
};

use crate::{
    State,
    cursor::CursorElement,
    decoration::{
        self, FramePiece, Keyed, Outside, RimKind, Rounded, ShadowPiece, ShadowStyle, grip_element,
        rim_elements, shadow_elements,
    },
    front::Pick,
    going::{ShaderElement, Shaders},
    model::{Mode, WindowId},
    motion::lerp,
    wobble::{Bend, BentElement, Picture},
};

/// The background, until wallpapers: the dark theme's base colour.
pub const BACKGROUND: [f32; 4] = [0.055, 0.059, 0.071, 1.0];

/// A window's surface, stretched and moved to where it is drawn, its
/// corners rounded.
pub type WindowSurface<R> =
    Rounded<RelocateRenderElement<RescaleRenderElement<WaylandSurfaceRenderElement<R>>>>;

render_elements! {
    pub OutputElements<R> where R: ImportAll + ImportMem + Bend + Shaders;
    Cursor = CursorElement<R>,
    /// Layer surfaces.
    Surface = WaylandSurfaceRenderElement<R>,
    /// The bar's surface drawn on the CPU, cut to its rounded corners.
    Bar = Rounded<WaylandSurfaceRenderElement<R>>,
    Window = WindowSurface<R>,
    Frame = FramePiece<R>,
    Shadow = ShadowPiece<R>,
    /// The last picture of a window leaving.
    Picture = Rounded<TextureRenderElement<<R as RendererSuper>::TextureId>>,
    /// A window wobbling.
    Bent = BentElement,
    /// A window's live thumbnail in Alt+Tab's panel.
    Thumbnail = Keyed<WindowSurface<R>>,
    /// The desktop's background; the tint behind the launcher (5.1, #518).
    Backdrop = MemoryRenderBufferRenderElement<R>,
    /// The compositor's own shaders: going to an agent's streak (4.3),
    /// the halo (4.4).
    Shader = ShaderElement,
    /// The launcher's surface, its panel growing in or shrinking out.
    Scaled = RescaleRenderElement<WaylandSurfaceRenderElement<R>>,
    /// The capture's darkening and its flash (5.8); a password manager's
    /// window in a capture.
    Solid = SolidColorRenderElement,
    /// The strokes and the laser drawn on a screen (docs/design/ink.md).
    Ink = crate::ink::InkElement<R>,
    /// A half of the lock opening (7.1).
    Part = Keyed<RelocateRenderElement<CropRenderElement<WaylandSurfaceRenderElement<R>>>>,
    /// The screen's picture seen through the magnifier's view (#424).
    Zoom = crate::magnifier::draw::ZoomElement<<R as RendererSuper>::TextureId>,
    /// A window opening or closing in a rain (#432).
    Rain = crate::matrix::RainElement,
    /// A wallpaper that moves (#433).
    Wall = crate::matrix::WallElement,
    /// The desktop's effects (#793): a window burning, its sparks, its
    /// light (#794).
    Fire = crate::effects::FireElement,
}

/// What an output's elements are drawn for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Purpose {
    /// The screen; `cursor`: the compositor draws the cursor (nested, the
    /// host does).
    Screen { cursor: bool },
    /// A capture (5.8): without what the capture draws, its toolbar and
    /// the toasts, a password manager's windows black; `cursor`: the
    /// pointer asked in the image.
    Capture { cursor: bool },
    /// The desktop's last frame as the session locks (7.1): what the lock
    /// fades in over, drawn as a capture is, the lock not yet in it.
    Freeze,
}

impl Purpose {
    fn cursor(self) -> bool {
        match self {
            Self::Screen { cursor } | Self::Capture { cursor } => cursor,
            Self::Freeze => false,
        }
    }

    pub(crate) fn screen(self) -> bool {
        matches!(self, Self::Screen { .. })
    }
}

/// A password manager's window is black in a capture, as the clipboard's
/// history keeps none of its copies (5.6).
const PROTECTED: [f32; 4] = [0.0, 0.0, 0.0, 1.0];

/// What an output shows, element by element.
pub type OutputElement<R> = OutputElements<R>;

/// A window drawn alone for a capture, and where it is (global).
pub(crate) type Alone<R> = (Vec<OutputElement<R>>, Rectangle<f64, Logical>);

/// Tells a surface the scale and transform of `output`: fractional-scale's,
/// and wl_surface's preferred buffer scale, rounded up, for clients that
/// only draw at whole scales.
fn tell_scale(surface: &WlSurface, data: &SurfaceData, output: Option<&Output>) {
    let Some(output) = output else {
        return;
    };
    let scale = output.current_scale();
    with_fractional_scale(data, |fractional| {
        fractional.set_preferred_scale(scale.fractional_scale());
    });
    send_surface_state(
        surface,
        data,
        scale.integer_scale(),
        output.current_transform(),
    );
}

/// `compare`, as a choice between two outputs for a surface's primary
/// scan-out output: the closure's signature, made to hold for every
/// lifetime.
fn scanout_compare<F>(compare: F) -> F
where
    F: for<'a> Fn(
        &'a Output,
        &'a RenderElementState,
        &'a Output,
        &'a RenderElementState,
    ) -> &'a Output,
{
    compare
}

/// How a window looks at a moment.
#[derive(Clone)]
pub(crate) struct Look {
    /// Where it is drawn, global.
    pub visual: Rectangle<f64, Logical>,
    pub alpha: f32,
    focus: f32,
    /// Its rim's pulse: gone to from an agent's row (4.3), or opened
    /// without the keyboard.
    pulse: crate::going::Pulse,
    grip: f32,
    grip_tone: crate::grip_tone::Tone,
    decorated: bool,
    shadow: ShadowStyle,
    /// Its client draws a shadow around its geometry (a client-side
    /// decorated window): cropped, the desktop's drawn instead (#958).
    client_shadow: bool,
    /// Its corners' radius as drawn, when not the window's own scaled.
    corner: Option<f64>,
    /// Raining (#432): the fade it is drawn with where the rain is not
    /// (pixman), over the rain's time.
    rain: Option<f32>,
    /// Its edges a sun lights (the daylight, #805), and the daylight's
    /// hour; on the screen alone.
    sunlit: Option<(crate::effects::daylight::LitEdges, u64)>,
    /// Its edges the fireworks' flashes light (#810): top, right,
    /// bottom, left, and the effects' frame; on the screen alone.
    flash: Option<([[f32; 4]; 4], u64)>,
    /// Where its shadow stops, global: the bar's column of the output
    /// drawn. The window itself goes over the bar as before (#519).
    shadow_off: Option<Rectangle<f64, Logical>>,
}

impl Look {
    /// A window drawn small at `visual` (global), its corners `corner`
    /// round, without its frame.
    pub(crate) fn thumbnail(visual: Rectangle<f64, Logical>, alpha: f32, corner: f64) -> Self {
        Self {
            visual,
            alpha,
            focus: 0.0,
            pulse: crate::going::Pulse::default(),
            grip: 0.0,
            grip_tone: crate::grip_tone::Tone::Light,
            decorated: true,
            shadow: ShadowStyle::UNFOCUSED,
            client_shadow: false,
            corner: Some(corner),
            rain: None,
            sunlit: None,
            flash: None,
            shadow_off: None,
        }
    }
}

impl Look {
    /// As the overview draws it (8.5 A): at `visual`, `alpha` of it,
    /// without its grip; lifted, with the shadow of a window moving.
    pub(crate) fn placed(
        mut self,
        visual: Rectangle<f64, Logical>,
        alpha: f32,
        lifted: bool,
    ) -> Self {
        self.visual = visual;
        self.alpha *= alpha;
        self.grip = 0.0;
        if lifted {
            self.shadow = ShadowStyle::MOVING;
        }
        self
    }
}

/// Which of a window's surfaces are drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Parts {
    /// Its popups, then its own surfaces.
    All,
    Popups,
    /// Its own surfaces, its subsurfaces with them.
    Surfaces,
}

impl State {
    pub(crate) fn look(&self, id: WindowId, now: Duration) -> Option<Look> {
        let managed = self.windows.get(&id)?;
        let mut visual = self.visual_rect(id, now)?;
        let mut alpha = 1.0;
        if let Some(opening) = managed.opening {
            alpha = opening.linear(now) as f32;
            if !self.reduced_motion() {
                let p = opening.at(now);
                let k = lerp(crate::motion::OPEN_SCALE, 1.0, p);
                let size = visual.size.upscale(k);
                visual.loc += (visual.size.to_point() - size.to_point()).downscale(2.0);
                visual.size = size;
                alpha = p.clamp(0.0, 1.0) as f32;
            }
        }
        // Over a desktop's tile in the bar (8.5 B): small around the grab
        // point, under the pointer.
        if self.moving == Some(id) {
            let k = self.tile_drop.scale(now);
            if k < 1.0
                && let Some(pointer) = self.seat.get_pointer()
            {
                let at = pointer.current_location();
                visual.loc = at + (visual.loc - at).upscale(k);
                visual.size = visual.size.upscale(k);
            }
        }
        // Its own opacity (#735), the frame and the shadow with it.
        alpha *= f32::from(managed.opacity) / 100.0;
        // Raining: drawn through the rain where the renderer can, else
        // fading over the same time.
        // Its last frame of rain is the window whole: drawn as it is then.
        let rain = managed
            .rain
            .as_ref()
            .filter(|r| !r.done(now))
            .map(|r| r.fade(now));
        let focus = managed.focus_look(now);
        let decorated = self.model.mode(id) != Mode::Fullscreen;
        // A client drawing its own shadow (Chrome, a floating GTK window)
        // draws its corners as it likes, square ones included: over a pale
        // window, the round cut showed only what is behind, and its square
        // shadow made the corner look square (#958). Its shadow is cropped
        // and the desktop's drawn, as around every other window.
        let (bbox, geometry) = (managed.window.bbox(), managed.window.geometry());
        let client_shadow = bbox.loc.x < geometry.loc.x - 2 || bbox.size.w > geometry.size.w + 4;
        let shadow = if self.moving == Some(id) {
            ShadowStyle::MOVING
        } else {
            let (a, b) = (ShadowStyle::UNFOCUSED, ShadowStyle::FOCUSED);
            ShadowStyle {
                alpha: a.alpha + (b.alpha - a.alpha) * focus,
                ..a
            }
        };
        let grip = if decorated && !self.has_own_header(id) {
            managed.grip.alpha(now)
        } else {
            0.0
        };
        Some(Look {
            visual,
            alpha,
            focus,
            pulse: managed.pulse_look(now),
            grip,
            grip_tone: self.grip_tone(id),
            decorated,
            shadow,
            client_shadow,
            corner: None,
            rain,
            sunlit: None,
            flash: None,
            shadow_off: None,
        })
    }

    /// The window's surfaces drawn into `look.visual`, output-local from
    /// `origin` (global), front first: popups first. A window out of sight
    /// is drawn from where it comes back.
    pub(crate) fn window_parts<R>(
        &self,
        renderer: &mut R,
        id: WindowId,
        look: &Look,
        origin: Point<f64, Logical>,
        scale: f64,
        out: &mut Vec<OutputElement<R>>,
    ) where
        R: Renderer + ImportAll + ImportMem + Bend + Shaders,
        R::TextureId: Send + Clone + Texture + 'static,
    {
        self.parts_of(renderer, id, look, origin, scale, Parts::All, out);
    }

    /// `parts` of the window, as [`State::window_parts`] draws them.
    #[allow(clippy::too_many_arguments)]
    fn parts_of<R>(
        &self,
        renderer: &mut R,
        id: WindowId,
        look: &Look,
        origin: Point<f64, Logical>,
        scale: f64,
        parts: Parts,
        out: &mut Vec<OutputElement<R>>,
    ) where
        R: Renderer + ImportAll + ImportMem + Bend + Shaders,
        R::TextureId: Send + Clone + Texture + 'static,
    {
        let Some(managed) = self.windows.get(&id) else {
            return;
        };
        let window = &managed.window;
        let Some(home) = self.home_rect(id) else {
            return;
        };
        let loc = Point::<i32, Logical>::from((home.x, home.y));
        let geometry = window.geometry();
        let actual = Rectangle::new(loc, geometry.size).to_f64();
        let visual = look.visual;
        // From the window as it is to where it is drawn.
        let k = Scale::from((
            visual.size.w / actual.size.w.max(1.0),
            visual.size.h / actual.size.h.max(1.0),
        ));
        let at = |p: Point<f64, Logical>| -> Point<i32, Physical> {
            (p - origin).to_physical_precise_round(scale)
        };
        let actual_loc = at(actual.loc);
        let offset = at(visual.loc) - actual_loc;
        let surface_origin = at(loc.to_f64() - geometry.loc.to_f64());
        let clip: Rectangle<i32, Physical> = Rectangle::new(
            (visual.loc - origin).to_physical_precise_round(scale),
            visual.size.to_physical_precise_round(scale),
        );
        let radius = if let Some(corner) = look.corner {
            (corner * scale).round() as i32
        } else if look.decorated {
            (decoration::RADIUS * scale * k.x.min(k.y)).round() as i32
        } else {
            0
        };
        // A thumbnail shows its window's geometry and nothing around it,
        // its menus neither.
        let menus = if look.corner.is_some() {
            Outside::Cropped
        } else {
            Outside::Shown
        };
        // Nor does a snapped window, told it is tiled: its client draws
        // its edges square for windows side by side, GTK a dark 1 px line
        // around its geometry, whose square corners would show past the
        // rounded ones its frame draws (Firefox's black top corners). Nor
        // the shadow a client draws around its window (#958): the
        // desktop's is drawn instead.
        let tiled = matches!(self.model.mode(id), Mode::Snapped(_));
        let outside = if tiled || look.client_shadow {
            Outside::Cropped
        } else {
            menus
        };
        let wrap = |e: WaylandSurfaceRenderElement<R>, radius: i32, outside: Outside| {
            let scaled = RescaleRenderElement::from_element(e, actual_loc, k);
            let moved = RelocateRenderElement::from_element(scaled, offset, Relocate::Relative);
            OutputElements::Window(Rounded::new(moved, clip, radius, outside, scale))
        };
        let sc = Scale::from(scale);
        let (popups, surfaces) = (parts != Parts::Surfaces, parts != Parts::Popups);
        if let Some(toplevel) = window.toplevel() {
            let surface = toplevel.wl_surface();
            let popups = if popups {
                PopupManager::popups_for_surface(surface).collect()
            } else {
                Vec::new()
            };
            for (popup, popup_offset) in popups {
                let at_popup = (geometry.loc + popup_offset - popup.geometry().loc)
                    .to_f64()
                    .to_physical_precise_round(scale);
                let popups: Vec<WaylandSurfaceRenderElement<R>> = render_elements_from_surface_tree(
                    renderer,
                    popup.wl_surface(),
                    surface_origin + at_popup,
                    sc,
                    look.alpha,
                    Kind::Unspecified,
                );
                // Menus are not cut by the window's corners.
                out.extend(popups.into_iter().map(|e| wrap(e, 0, menus)));
            }
            if !surfaces {
                return;
            }
            let surfaces: Vec<WaylandSurfaceRenderElement<R>> = render_elements_from_surface_tree(
                renderer,
                surface,
                surface_origin,
                sc,
                look.alpha,
                Kind::Unspecified,
            );
            out.extend(surfaces.into_iter().map(|e| wrap(e, radius, outside)));
        } else if surfaces {
            let surfaces: Vec<WaylandSurfaceRenderElement<R>> =
                AsRenderElements::<R>::render_elements(
                    window,
                    renderer,
                    surface_origin,
                    sc,
                    look.alpha,
                );
            out.extend(surfaces.into_iter().map(|e| wrap(e, radius, outside)));
        }
    }

    /// A window with its frame, front first: its popups, its grip, its
    /// rims, its surfaces and its shadow. A menu opened from a window is
    /// over all of it: its frame does not cut across the menu where the
    /// menu reaches past the window's edge.
    pub(crate) fn framed_window<R>(
        &self,
        renderer: &mut R,
        id: WindowId,
        look: &Look,
        origin: Point<f64, Logical>,
        scale: f64,
        out: &mut Vec<OutputElement<R>>,
    ) where
        R: Renderer + ImportAll + ImportMem + Bend + Shaders,
        R::TextureId: Send + Clone + Texture + 'static,
    {
        self.window_popups(renderer, id, look, origin, scale, out);
        self.framed_body(renderer, id, look, origin, scale, out);
    }

    /// The window's popups alone, as [`State::window_parts`] draws them.
    pub(crate) fn window_popups<R>(
        &self,
        renderer: &mut R,
        id: WindowId,
        look: &Look,
        origin: Point<f64, Logical>,
        scale: f64,
        out: &mut Vec<OutputElement<R>>,
    ) where
        R: Renderer + ImportAll + ImportMem + Bend + Shaders,
        R::TextureId: Send + Clone + Texture + 'static,
    {
        self.parts_of(renderer, id, look, origin, scale, Parts::Popups, out);
    }

    /// [`State::framed_window`] without its popups, which the caller puts
    /// in front of whatever else it draws over the window.
    pub(crate) fn framed_body<R>(
        &self,
        renderer: &mut R,
        id: WindowId,
        look: &Look,
        origin: Point<f64, Logical>,
        scale: f64,
        out: &mut Vec<OutputElement<R>>,
    ) where
        R: Renderer + ImportAll + ImportMem + Bend + Shaders,
        R::TextureId: Send + Clone + Texture + 'static,
    {
        let Some(managed) = self.windows.get(&id) else {
            return;
        };
        let ids = &managed.ids;
        let rect = Rectangle::new(look.visual.loc - origin, look.visual.size);
        let textures = &self.textures;
        if look.decorated {
            if let Some(grip) = grip_element(
                renderer,
                textures,
                ids,
                rect,
                look.grip_tone,
                scale,
                look.grip * look.alpha,
            ) {
                out.push(OutputElements::Frame(grip));
            }
            // The edges its sun lights (#805), in front of its rims.
            if let Some((lit, hour)) = &look.sunlit {
                out.extend(
                    daylight::lit_edges(lit, rect, scale, look.alpha, &ids.sun, *hour)
                        .into_iter()
                        .map(OutputElements::Solid),
                );
            }
            // The fireworks' light on its edges (#810).
            if let Some((edges, frame)) = &look.flash {
                out.extend(
                    moments::flash_edges(edges, rect, scale, look.alpha, &ids.flash, *frame)
                        .into_iter()
                        .map(OutputElements::Solid),
                );
            }
            let focused_width = if self.config.appearance.high_contrast {
                2.0
            } else {
                1.0
            };
            // The ring in whole pixels: a texture for each of its widths,
            // not one for each frame.
            let ring = look.pulse.ring.map_or((1.0, 0.0), |(width, alpha)| {
                ((width * scale).round().max(1.0) / scale, alpha)
            });
            for (kind, width, alpha) in [
                (RimKind::Pulse, crate::going::RIM_WIDTH, look.pulse.rim),
                (RimKind::Ring, ring.0, ring.1),
                (RimKind::Accent, focused_width, look.focus),
                (RimKind::Plain, 1.0, 1.0 - look.focus),
            ] {
                out.extend(
                    rim_elements(
                        renderer,
                        textures,
                        ids,
                        kind,
                        width,
                        rect,
                        scale,
                        alpha * look.alpha,
                    )
                    .into_iter()
                    .map(OutputElements::Frame),
                );
            }
        }
        self.parts_of(renderer, id, look, origin, scale, Parts::Surfaces, out);
        if look.decorated {
            let off = look.shadow_off.map(|r| {
                Rectangle::new(r.loc - origin, r.size).to_physical_precise_up::<f64, i32>(scale)
            });
            out.extend(
                shadow_elements(
                    renderer,
                    textures,
                    ids,
                    look.shadow,
                    rect,
                    scale,
                    look.alpha,
                )
                .into_iter()
                .filter_map(|piece| piece.kept_off(off))
                .map(OutputElements::Shadow),
            );
        }
    }

    /// A window wobbling: drawn into its picture and bent. `None` when the
    /// renderer cannot, or it is still: it is then drawn as it is. The
    /// jelly of the effect (#797) bends on the screen alone, never in a
    /// capture, a share's or a recording's frames.
    fn bent_window<R>(
        &self,
        renderer: &mut R,
        id: WindowId,
        look: &Look,
        frame: &Frame,
    ) -> Option<BentElement>
    where
        R: Renderer + ImportAll + ImportMem + Bend + Shaders,
        R::TextureId: Send + Clone + Texture + 'static,
    {
        let (output_origin, scale) = (frame.origin, frame.scale);
        let (wid, jelly) = self.wobble.as_ref()?;
        if *wid != id || look.alpha < 1.0 || jelly.still() {
            return None;
        }
        if jelly.is_gel() && !frame.purpose.screen() {
            return None;
        }
        let (w, h) = jelly.size();
        if (w - look.visual.size.w).abs() > 0.5 || (h - look.visual.size.h).abs() > 0.5 {
            return None;
        }
        let style = look.shadow;
        let margin = (1.25 * style.blur + style.dy + 2.0).ceil();
        let extent = Rectangle::new(
            (-margin, -margin).into(),
            (w + 2.0 * margin, h + 2.0 * margin).into(),
        );
        // The picture's corner is the origin its parts are drawn from.
        let picture_origin = look.visual.loc + extent.loc;
        let mut parts = Vec::new();
        self.framed_window(renderer, id, look, picture_origin, scale, &mut parts);
        let picture = Picture {
            window: Rectangle::new(look.visual.loc - output_origin, look.visual.size),
            extent,
            scale,
        };
        renderer.bend(jelly, &picture, &parts, 1.0)
    }

    /// Window `id` raining (#432): its frame drawn into a picture, drawn
    /// through the rain at `now`. `None`: the renderer has no rain.
    fn rain_window<R>(
        &self,
        renderer: &mut R,
        id: WindowId,
        look: &Look,
        output_origin: Point<f64, Logical>,
        scale: f64,
        now: Duration,
    ) -> Option<crate::matrix::RainElement>
    where
        R: Renderer + ImportAll + ImportMem + Bend + Shaders,
        R::TextureId: Send + Clone + Texture + 'static,
    {
        let rain = self.windows.get(&id)?.rain.as_ref()?;
        let (w, h) = (look.visual.size.w, look.visual.size.h);
        let style = look.shadow;
        let margin = (1.25 * style.blur + style.dy + 2.0).ceil();
        let extent = Rectangle::new(
            (-margin, -margin).into(),
            (w + 2.0 * margin, h + 2.0 * margin).into(),
        );
        let picture_origin = look.visual.loc + extent.loc;
        let picture = Picture {
            window: Rectangle::new(look.visual.loc - output_origin, look.visual.size),
            extent,
            scale,
        };
        // Its picture drawn again only when the window or its frame
        // changed: most frames draw the rain alone.
        let size = picture.buffer_size();
        // Its rim drawn as it ends: its focus changing under the motion
        // does not draw the picture again.
        let focus = if self.windows.get(&id).is_some_and(|m| m.focused) {
            1.0
        } else {
            0.0
        };
        let redraw = rain.stale.get()
            || rain.drawn_focus.get() != focus
            || rain
                .picture
                .borrow()
                .as_ref()
                .is_none_or(|(s, _)| *s != size);
        let mut parts = Vec::new();
        if redraw {
            let mut solid = look.clone();
            solid.alpha = 1.0;
            solid.focus = focus;
            self.framed_window(renderer, id, &solid, picture_origin, scale, &mut parts);
            rain.stale.set(false);
            rain.drawn_focus.set(focus);
        }
        let shader = self.rain_look(rain, now, &picture, look.alpha);
        renderer.rain(rain, redraw, &picture, &parts, shader)
    }

    /// What the rain's shader is told for `rain` over `picture`.
    fn rain_look(
        &self,
        rain: &crate::rain::Rain,
        now: Duration,
        picture: &Picture,
        alpha: f32,
    ) -> crate::matrix::RainLook {
        let (time, closing) = rain.shader_time(now);
        let scale = picture.scale;
        let (cw, ch) = hocus_link::moving::WINDOW_CELL;
        crate::matrix::RainLook {
            time,
            closing,
            seed: rain.seed,
            cell: ((cw * scale) as f32, (ch * scale) as f32),
            colours: hocus_link::moving::rain_colours(self.config.appearance.theme),
            alpha,
            window: [
                (-picture.extent.loc.x * scale) as f32,
                (-picture.extent.loc.y * scale) as f32,
                (picture.window.size.w * scale) as f32,
                (picture.window.size.h * scale) as f32,
            ],
            style: rain.style,
            frost: hocus_link::moving::frost_colours(self.config.appearance.theme),
            scale: scale as f32,
        }
    }

    /// What `output` shows, front first. `cursor`: whether the compositor
    /// draws the cursor (nested, the host does).
    pub fn output_elements<R>(
        &self,
        renderer: &mut R,
        output: &Output,
        cursor: bool,
    ) -> Vec<OutputElement<R>>
    where
        R: Renderer + ImportAll + ImportMem + Bend + Shaders + crate::glass::Glass,
        R::TextureId: Send + Clone + Texture + 'static,
    {
        self.elements_for(renderer, output, Purpose::Screen { cursor })
    }

    /// What `output` shows for `purpose`, front first.
    pub fn elements_for<R>(
        &self,
        renderer: &mut R,
        output: &Output,
        purpose: Purpose,
    ) -> Vec<OutputElement<R>>
    where
        R: Renderer + ImportAll + ImportMem + Bend + Shaders + crate::glass::Glass,
        R::TextureId: Send + Clone + Texture + 'static,
    {
        self.departures.grabber.ready(renderer);
        // What the compositor draws itself, in high contrast if it is on.
        crate::contrast::set(
            self.config
                .appearance
                .high_contrast
                .then_some(self.config.appearance.theme.windows()),
        );
        // And in a themed theme's colours and accent (#431, #740).
        crate::contrast::set_theme(Some(self.theme_choice()));
        let now = self.now();
        self.frames.drawn_at.set(Some(now));
        // The snow's programs made before it is drawn (#795).
        if (self.fx.snow.is_some()
            || !self.fx.creatures.shown.is_empty()
            || self.fx.garland.is_some()
            || self.fx.raindrops.is_some()
            || self.fx.fireflies.is_some()
            || self.fx.koi.is_some()
            || self.fx.daylight.is_some()
            || self.fx.depth.is_some()
            || self.fx.aurora.is_some()
            || self.fx.fireworks.is_some()
            || self.fx.confetti.is_some()
            || !self.fx.tops.is_empty())
            && purpose.screen()
        {
            renderer.effects_ready();
        }
        if purpose.screen() {
            self.fx.creatures.frame_starts(now);
        }
        let mut elements: Vec<OutputElement<R>> = Vec::new();
        let Some(area) = self.space.output_geometry(output) else {
            return elements;
        };
        let origin = area.loc.to_f64();
        let scale = output.current_scale().fractional_scale();
        // A screen off (7.2) shows nothing, not even the cursor.
        if purpose.screen() && !self.output_powered(output) {
            return elements;
        }
        let frame = Frame {
            output,
            purpose,
            now,
            area,
            origin,
            scale,
            wall_seen: &crate::effects::kept::ALL_SEEN,
        };
        if self
            .covering_elements(renderer, &frame, &mut elements)
            .is_break()
        {
            return elements;
        }
        // The capture over everything but the cursor (5.8); its toolbar's
        // glass goes in once what is behind it is known.
        let capture_glass = if purpose.screen() {
            self.capture_elements(renderer, output, now, &mut elements)
        } else {
            None
        };
        // A capture's editor and its thumbnail (5.9), never in a capture.
        let editor_glass = if purpose.screen() {
            self.capture_after_elements(renderer, output, now, &mut elements)
        } else {
            None
        };
        // The strokes and the laser over the windows and the shell's
        // surfaces, under what the compositor shows to share, record or
        // capture: in a share's, a recording's or a capture's frames too.
        self.ink_elements(renderer, output, now, &mut elements);
        // The desktops' dots and Alt+Tab, over everything.
        self.overlay_elements(renderer, output, now, &mut elements);
        // The MCP agents' pointers, on the screen only.
        if purpose.screen() {
            self.mcp_pointer_elements(renderer, output, &mut elements);
        }
        // The screens' numbers, "Identifier" (#927).
        if purpose.screen() {
            self.identify_elements(renderer, output, &mut elements);
        }
        // A window's opacity changing: its percentage (#735).
        if purpose.screen() {
            self.opacity_elements(renderer, output, &mut elements);
        }
        // The launcher's toast over the launcher fading out; never in a
        // capture.
        if purpose.screen() {
            self.toast_elements(renderer, output, now, &mut elements);
        }
        // The launcher over the rest, the bar too; its glass goes right
        // under what darkens the desktop.
        let launcher = self
            .launcher_elements(renderer, output, now, &mut elements)
            .map(|alpha| (elements.len(), alpha));
        // The actions palette (#736) under it: the target window, its
        // ring and the dim go right after it, once the windows are drawn.
        let palette = if purpose.screen() {
            self.palette_elements(renderer, output, now, &mut elements)
                .map(|(window, alpha)| (elements.len(), window, alpha))
        } else {
            None
        };
        self.layer_elements(renderer, &frame, Layer::Overlay, Pick::All, &mut elements);
        // A project's closing's confirmation over its dim (projects.md §5).
        elements.extend(self.project_dim(output, now).map(OutputElements::Solid));
        // The bar's own surfaces go under the windows unless the pointer
        // brought it in front (#519); its popovers, its halo, the peek and
        // the bubbles stay above them.
        let front = self.bar_in_front(output);
        // The overview (8.5 A): the windows glide into its layout, which
        // draws them; with reduced motion they fade under it.
        let cover = self.overview_cover(now);
        // The windows on this output, front first, where their desktop is
        // on the strip; a fullscreen one on top goes over the bars.
        let looks = self.window_looks(&frame, cover);
        let fullscreen_on_top = cover.is_none()
            && looks
                .first()
                .is_some_and(|(id, _)| self.model.mode(*id) == Mode::Fullscreen);
        let (mut windows, target) = self.window_elements(renderer, &frame, &looks, palette);
        // The screen light's frame (#619) right over the windows, under
        // the bar, its popovers, the notifications and the compositor's
        // own surfaces: a wide light does not hide them. Around the call,
        // it is among the windows, behind the call's.
        let mut light = Vec::new();
        if purpose.screen() && !self.locked() {
            self.screen_light_frame(renderer, output, &mut light);
        }
        if let Some((at, _, alpha)) = palette {
            let dim = self.actions_dim(output, alpha).map(OutputElements::Solid);
            elements.splice(at..at, target.into_iter().chain(dim));
        }
        if fullscreen_on_top {
            elements.append(&mut light);
            elements.append(&mut windows);
        }
        // The snow on the bar (#795), right in front of it.
        if front {
            elements.extend(self.confetti_bar(&frame).map(OutputElements::Fire));
            let cap = self.snow_bar_cap(renderer, &frame);
            elements.extend(cap.into_iter().map(OutputElements::Fire));
        }
        let bar_at = self.layer_elements(
            renderer,
            &frame,
            Layer::Top,
            Pick::above(front),
            &mut elements,
        );
        // The halo over the bar's surfaces and around them, under the
        // popovers beside it (4.4), at the bar's depth: with the bar under
        // the windows, a window over the bar covers its halo too (#1010).
        if front {
            self.halo_over_bar(renderer, output, now, bar_at, &mut elements);
        }
        // The moments in the bar's column (#800), right in front of its
        // surfaces, under its popovers.
        let mut bar_moments = self.bar_moments(&frame);
        if front && let Some(at) = bar_at {
            let moments = std::mem::take(&mut bar_moments);
            elements.splice(at..at, moments.into_iter().map(OutputElements::Fire));
        }
        // The panda peeking out (4.5): over the windows, under the bar's
        // surfaces and its halo when they are in front, out of whose edge
        // it comes.
        self.peek_elements(renderer, output, now, &mut elements);
        // Going to an agent: the streak over the windows, under the bar.
        // Over its glass too, which it does not blur again at each of its
        // frames: it is transparent where it starts, on its row.
        if let Some(streak) = self.streak_at(now)
            && let Some(element) = renderer.streak_element(&streak, origin, scale)
        {
            elements.push(OutputElements::Shader(element));
        }
        // The popovers' glass goes right under the layers above the
        // windows, over everything after them; the bar's too when it is in
        // front.
        let glass_at = elements.len();
        elements.append(&mut light);
        self.snap_elements(renderer, &frame, &mut elements);
        self.leaving_elements(renderer, &frame, &mut elements);
        // The overview over the windows, under the bar.
        // Its words and marks sit on the dimmed wallpaper, dark in either
        // theme: under high contrast, the dark table's.
        let contrast = crate::contrast::now();
        crate::contrast::set(contrast.map(|_| hocus_link::theme::Scheme::Dark));
        let mut overview = self.overview_elements(renderer, output, now);
        crate::contrast::set(contrast);
        elements.append(&mut overview);
        elements.append(&mut windows);
        if !front {
            elements.extend(bar_moments.into_iter().map(OutputElements::Fire));
            elements.extend(self.confetti_bar(&frame).map(OutputElements::Fire));
            let cap = self.snow_bar_cap(renderer, &frame);
            elements.extend(cap.into_iter().map(OutputElements::Fire));
        }
        // Under the windows, the bar, its glass right under it showing
        // what is under the bar, and its halo: a window over it hides
        // them there.
        let bar_at = self.layer_elements(
            renderer,
            &frame,
            Layer::Top,
            Pick::below(front),
            &mut elements,
        );
        if !front {
            self.halo_over_bar(renderer, output, now, bar_at, &mut elements);
        }
        let bar_glass_at = if front { glass_at } else { elements.len() };
        // A burning window's warm light (#794): on the wallpaper, under
        // the windows and the bar.
        if purpose.screen() {
            self.burn_lights(&frame, &mut elements);
        }
        // What is in front of the wallpaper is known: where it shows, for
        // the snow to draw its flakes there alone.
        let wall_seen = if purpose.screen() && self.fx.snow.is_some() {
            wall_seen(&elements, area, scale)
        } else {
            crate::effects::kept::Seen::default()
        };
        let frame = Frame {
            wall_seen: &wall_seen,
            ..frame
        };
        // The garland's halos (#799), the garland across the top (#813),
        // then the snow's layer (#795), then the fireflies (#804): on the
        // wallpaper, under the windows and the bar; a blank in their place
        // while the glass is blurred.
        let garland = self
            .garland_layer(renderer, &frame, &looks)
            .map(|(blank, layer)| {
                elements.push(OutputElements::Fire(blank));
                layer
            });
        let top = self
            .garland_top_layer(renderer, &frame)
            .map(|(blank, layers)| {
                let id = blank.id().clone();
                elements.push(OutputElements::Fire(blank));
                (id, layers)
            });
        let snow = self.snow_layer(renderer, &frame).map(|(blank, layer)| {
            elements.push(OutputElements::Fire(blank));
            layer
        });
        let fireflies = self.fireflies_layer(&frame).map(|(blank, layer)| {
            elements.push(OutputElements::Fire(blank));
            layer
        });
        // The moments (#810, #811): the confetti in flight, the fireworks,
        // on the wallpaper too.
        let confetti = self.confetti_layer(&frame).map(|(blank, layer)| {
            elements.push(OutputElements::Fire(blank));
            layer
        });
        let fireworks = self.fireworks_layer(&frame).map(|(blank, layer)| {
            elements.push(OutputElements::Fire(blank));
            layer
        });
        self.layer_elements(renderer, &frame, Layer::Bottom, Pick::All, &mut elements);
        self.layer_elements(
            renderer,
            &frame,
            Layer::Background,
            Pick::All,
            &mut elements,
        );
        // The koi's pond (#803), in the wallpaper's place: its pads over
        // its water; still water and a blank in their place while the
        // glass is blurred.
        let koi = self.koi_layer(renderer, &frame).map(|k| {
            elements.push(OutputElements::Fire(k.pads_blank));
            elements.push(OutputElements::Fire(k.stand_in));
            (k.pads, k.water)
        });
        // The aurora (#801), in the wallpaper's place: as it last stood
        // still in its place while the glass is blurred.
        let aurora = self.aurora_layer(renderer, &frame).map(|a| {
            elements.push(OutputElements::Fire(a.stand_in));
            a.live
        });
        // Desktops in depth's landscape (#806), drawn as the camera
        // moves, else the daylight's sky (#805), drawn once a minute: in
        // the wallpaper's place.
        let mut sky = self
            .depth_layer(renderer, &frame)
            .or_else(|| self.daylight_layer(renderer, &frame))
            .map(OutputElements::Fire);
        // The rain on the glass (#802), right over the wallpaper (or the
        // sky, which it takes), which it covers; the fogged glass alone in
        // its place while the glass is blurred.
        let rain = self
            .raindrops_layer(renderer, &frame, &mut sky)
            .map(|(fog, layer)| {
                elements.push(OutputElements::Fire(fog));
                layer
            });
        elements.extend(sky);
        // A wallpaper that moves (#433): still behind the glass, which is
        // blurred from what is behind it below; moving on the screen, put
        // in its place once the glass is done.
        self.wall_and_glass(
            renderer,
            &frame,
            &mut elements,
            GlassAt {
                glass_at,
                bar_glass_at,
                launcher,
                editor_glass,
                capture_glass,
            },
        );
        let (koi_pads, koi_water) = koi.map_or((None, None), |(p, w)| (Some(p), Some(w)));
        let (koi_still, koi_blank) = self
            .koi_stand_ins(&frame)
            .map_or((None, None), |(w, p)| (Some(w), Some(p)));
        for (layer, blank) in [
            (garland, self.garland_blank()),
            (snow, self.snow_blank(&frame)),
            (fireflies, self.fireflies_blank(&frame)),
            (confetti, self.confetti_blank()),
            (fireworks, self.fireworks_blank()),
            (rain, self.raindrops_stand_in(&frame)),
            (koi_water, koi_still),
            (koi_pads, koi_blank),
            (aurora, self.aurora_stand_in(&frame)),
        ] {
            if let Some(layer) = layer
                && let Some(blank) = blank
                && let Some(at) = elements
                    .iter()
                    .rposition(|e| matches!(e, OutputElements::Fire(f) if f.id() == &blank))
                && let Some(slot) = elements.get_mut(at)
            {
                *slot = OutputElements::Fire(layer);
            }
        }
        if let Some((blank, layers)) = top
            && let Some(at) = elements
                .iter()
                .rposition(|e| matches!(e, OutputElements::Fire(f) if f.id() == &blank))
        {
            elements.splice(at..=at, layers.map(OutputElements::Fire));
        }
        if purpose.screen()
            && elements
                .iter()
                .any(|e| matches!(e, OutputElements::Fire(_)))
        {
            cover_effects(&mut elements, scale);
        }
        elements
    }

    /// Window `id` alone, for a capture of it (5.8): its surfaces and its
    /// popups at its place, at `scale`, without its frame or its shadow;
    /// black for a password manager. Where it is (global).
    pub(crate) fn window_alone<R>(
        &self,
        renderer: &mut R,
        id: WindowId,
        scale: f64,
    ) -> Option<Alone<R>>
    where
        R: Renderer + ImportAll + ImportMem + Bend + Shaders,
        R::TextureId: Send + Clone + Texture + 'static,
    {
        let now = self.now();
        // Where it is, shown or not: an MCP agent captures windows of
        // desktops no screen shows too.
        let rect = crate::windows::rectangle(self.home_rect(id)?).to_f64();
        let mut look = self.look(id, now)?;
        look.visual = rect;
        look.alpha = 1.0;
        let mut out = Vec::new();
        // Locked (7.1), a window shared or recorded shows black.
        if self.locked() || self.protected(id) {
            out.push(OutputElements::Solid(SolidColorRenderElement::new(
                smithay::backend::renderer::element::Id::new(),
                Rectangle::from_size(rect.size).to_physical_precise_round(scale),
                0,
                PROTECTED,
                Kind::Unspecified,
            )));
        } else {
            self.window_parts(renderer, id, &look, rect.loc, scale, &mut out);
        }
        Some((out, rect))
    }

    /// Whether window `id` is a password manager's: black in captures.
    fn protected(&self, id: WindowId) -> bool {
        self.windows
            .get(&id)
            .and_then(|m| crate::windows::app_id(&m.window))
            .is_some_and(|app| crate::clipboard::password_manager(&app))
    }

    /// The launcher on `output` at `now` (5.1), front first: its surface,
    /// its panel scaled about its middle, and the bar's tint over the
    /// desktop under it. How opaque it is, when it shows.
    fn launcher_elements<R>(
        &self,
        renderer: &mut R,
        output: &Output,
        now: Duration,
        out: &mut Vec<OutputElement<R>>,
    ) -> Option<f32>
    where
        R: Renderer + ImportAll + ImportMem + Bend + Shaders,
        R::TextureId: Send + Clone + Texture + 'static,
    {
        let layer = self.launcher_on(output)?;
        let look = self
            .panel
            .launchers
            .look(&layer, now, self.launcher_motion())
            .filter(|l| l.alpha > 0.0)?;
        let size = self.space.output_geometry(output)?.size;
        let geometry = layer_map_for_output(output).layer_geometry(&layer)?;
        let scale = output.current_scale().fractional_scale();
        let loc = geometry.loc.to_physical_precise_round(scale);
        let surfaces: Vec<WaylandSurfaceRenderElement<R>> = AsRenderElements::<R>::render_elements(
            &layer,
            renderer,
            loc,
            Scale::from(scale),
            look.alpha,
        );
        // The shell lays the launcher out at the text size (#928): its
        // middle on the screen as large as the shell sees it, then back.
        let k = self.text_scale().factor();
        let (mx, my) = hocus_link::launcher_middle(f64::from(size.w) / k, f64::from(size.h) / k);
        let middle = Point::<f64, Logical>::from((mx * k, my * k)).to_physical_precise_round(scale);
        out.extend(surfaces.into_iter().map(|e| {
            OutputElements::Scaled(RescaleRenderElement::from_element(e, middle, look.scale))
        }));
        // The bar's tint, its column stretched over the whole screen.
        let tint = self.panel.launchers.tint();
        // Its whole column, given: with none, the gradient only covered
        // the screen's first 64 rows (seen on the Intel GPU).
        let column =
            Rectangle::<f64, Logical>::from_size((1.0, crate::launcher::TINT_ROWS as f64).into());
        match MemoryRenderBufferRenderElement::from_buffer(
            renderer,
            (0.0, 0.0),
            &tint,
            Some(look.alpha),
            Some(column),
            Some(size),
            Kind::Unspecified,
        ) {
            Ok(element) => out.push(OutputElements::Backdrop(element)),
            Err(err) => {
                tracing::warn!(output = output.name(), %err, "could not tint behind the launcher");
            }
        }
        Some(look.alpha)
    }

    /// The actions palette on `output` at `now` (#736), front first: its
    /// surface where its motion has it, cut to its corners on the CPU, and
    /// its shadow. Its target window, when it is on this screen, and how
    /// opaque it is, when it shows.
    fn palette_elements<R>(
        &self,
        renderer: &mut R,
        output: &Output,
        now: Duration,
        out: &mut Vec<OutputElement<R>>,
    ) -> Option<(Option<WindowId>, f32)>
    where
        R: Renderer + ImportAll + ImportMem + Bend + Shaders,
        R::TextureId: Send + Clone + Texture + 'static,
    {
        let (window, alpha) = self.actions_backdrop(output, now)?;
        let layer = self.actions_on(output)?;
        let look = self
            .panel
            .popovers
            .look(&layer, now, self.popover_motion())?;
        let shown = self.panel.popovers.shown(&layer)?;
        let mut geometry = layer_map_for_output(output).layer_geometry(&layer)?;
        geometry.loc.y -= look.rise.round() as i32;
        let scale = output.current_scale().fractional_scale();
        let loc = geometry.loc.to_physical_precise_round(scale);
        let surfaces: Vec<WaylandSurfaceRenderElement<R>> = AsRenderElements::<R>::render_elements(
            &layer,
            renderer,
            loc,
            Scale::from(scale),
            alpha,
        );
        if self.shell.software {
            let own = Rectangle::new(loc, geometry.size.to_physical_precise_round(scale));
            let radius = (shown.radius() * scale).round() as i32;
            out.extend(surfaces.into_iter().map(|e| {
                OutputElements::Bar(Rounded::new(e, own, radius, Outside::Cropped, scale))
            }));
        } else {
            out.extend(surfaces.into_iter().map(OutputElements::Surface));
        }
        out.extend(
            shadow_elements(
                renderer,
                &self.textures,
                &shown.ids,
                shown.shadow(self.light_surfaces()),
                geometry.to_f64(),
                scale,
                alpha,
            )
            .into_iter()
            .map(OutputElements::Shadow),
        );
        Some((window, alpha))
    }

    /// The launcher's toasts on `output` at `now` (5.2), where their motion
    /// has them; on the CPU, whose buffers have no alpha, cut to their
    /// rounded corners.
    fn toast_elements<R>(
        &self,
        renderer: &mut R,
        output: &Output,
        now: Duration,
        out: &mut Vec<OutputElement<R>>,
    ) where
        R: Renderer + ImportAll + ImportMem + Bend + Shaders,
        R::TextureId: Send + Clone + Texture + 'static,
    {
        let scale = output.current_scale().fractional_scale();
        let motion = self.launcher_motion();
        for layer in self.launcher_toasts_on(output) {
            let geometry = layer_map_for_output(output).layer_geometry(&layer);
            let (Some(look), Some(geometry)) = (
                self.panel.launchers.toast_look(&layer, now, motion),
                geometry,
            ) else {
                continue;
            };
            if look.alpha <= 0.0 {
                continue;
            }
            let mut at = geometry.loc.to_f64();
            at.y += look.drop * self.text_scale().factor();
            let loc: Point<i32, Physical> = at.to_physical_precise_round(scale);
            let surfaces: Vec<WaylandSurfaceRenderElement<R>> =
                AsRenderElements::<R>::render_elements(
                    &layer,
                    renderer,
                    loc,
                    Scale::from(scale),
                    look.alpha,
                );
            if self.shell.software {
                let clip = Rectangle::new(loc, geometry.size.to_physical_precise_round(scale));
                let radius = self.text_scale().len(crate::launcher::TOAST_RADIUS);
                let radius = (radius * scale).round() as i32;
                out.extend(surfaces.into_iter().map(|e| {
                    OutputElements::Bar(Rounded::new(e, clip, radius, Outside::Cropped, scale))
                }));
            } else {
                out.extend(surfaces.into_iter().map(OutputElements::Surface));
            }
        }
    }

    /// The glass under the launcher on `output`, `alpha` opaque: what is
    /// `behind` it, the whole screen, blurred. None without glass.
    fn launcher_glass<R>(
        &self,
        renderer: &mut R,
        output: &Output,
        alpha: f32,
        behind: &[OutputElement<R>],
    ) -> Option<OutputElement<R>>
    where
        R: Renderer + ImportAll + ImportMem + Bend + Shaders + crate::glass::Glass,
        R::TextureId: Send + Clone + Texture + 'static,
    {
        if !self.glass_on() {
            return None;
        }
        let size = self.space.output_geometry(output)?.size;
        let scale = output.current_scale().fractional_scale();
        let region: Rectangle<i32, Physical> =
            Rectangle::<f64, Logical>::from_size(size.to_f64()).to_physical_precise_round(scale);
        let blurred = renderer.frost(
            &mut self.graphics.panes.borrow_mut(),
            &crate::glass::launcher_pane(&output.name()),
            region,
            scale,
            crate::glass::Frost::LAUNCHER,
            behind,
        )?;
        glass_piece(renderer, blurred, region, scale, alpha, 0.0)
    }

    /// The halo's elements (4.4) spliced at `bar_at`, right in front of
    /// the bar's first surface: at the bar's depth, over its surfaces and
    /// under whatever is in front of the bar. No bar drawn, no halo.
    fn halo_over_bar<R>(
        &self,
        renderer: &mut R,
        output: &Output,
        now: Duration,
        bar_at: Option<usize>,
        elements: &mut Vec<OutputElement<R>>,
    ) where
        R: Renderer + ImportAll + ImportMem + Bend + Shaders,
        R::TextureId: Send + Clone + Texture + 'static,
    {
        if let Some(at) = bar_at
            && let Some(bar) = self.bar_rect(output, now)
        {
            let halo = self.halo_elements(renderer, output, bar, now);
            elements.splice(at..at, halo.into_iter().map(OutputElements::Shader));
        }
    }

    /// The shell's peek surfaces on `output` at `now` (4.5), where their
    /// motion has them, cut at the bar's edge: under the bar, nothing of
    /// them shows. On the CPU, whose buffers have no alpha, cut to their
    /// card's rounded corners too.
    fn peek_elements<R>(
        &self,
        renderer: &mut R,
        output: &Output,
        now: Duration,
        out: &mut Vec<OutputElement<R>>,
    ) where
        R: Renderer + ImportAll + ImportMem + Bend + Shaders,
        R::TextureId: Send + Clone + Texture + 'static,
    {
        let scale = output.current_scale().fractional_scale();
        let left = self.bar_side() == hocus_link::Side::Left;
        // The panda shows only out of the bar, from its inner edge.
        let edge =
            self.bar_rect(output, now)
                .map_or(if left { i32::MIN } else { i32::MAX }, |bar| {
                    let x = if left {
                        bar.loc.x + bar.size.w
                    } else {
                        bar.loc.x
                    };
                    (x * scale).round() as i32
                });
        let map = layer_map_for_output(output);
        for layer in map
            .layers()
            .filter(|l| l.namespace() == hocus_link::PEEK_NAMESPACE)
        {
            let (Some(look), Some(geometry)) =
                (self.peek_look(layer, now), map.layer_geometry(layer))
            else {
                continue;
            };
            // The panda at the text size (#928), and its way out with it.
            let k = self.text_scale().factor();
            let mut at = geometry.loc.to_f64();
            at.x += look.shift * k * self.toward_bar();
            let loc: Point<i32, Physical> = at.to_physical_precise_round(scale);
            let size: smithay::utils::Size<i32, Physical> =
                geometry.size.to_physical_precise_round(scale);
            let (from, width) = if left {
                let from = edge.max(loc.x);
                (from, loc.x + size.w - from)
            } else {
                (loc.x, (edge - loc.x).min(size.w))
            };
            if width <= 0 {
                continue;
            }
            let clip = Rectangle::new((from, loc.y).into(), (width, size.h).into());
            let radius = if self.shell.software {
                (crate::peek::CARD_RADIUS * k * scale).round() as i32
            } else {
                0
            };
            let surfaces: Vec<WaylandSurfaceRenderElement<R>> =
                AsRenderElements::<R>::render_elements(
                    layer,
                    renderer,
                    loc,
                    Scale::from(scale),
                    look.alpha,
                );
            out.extend(surfaces.into_iter().map(|e| {
                OutputElements::Bar(Rounded::new(e, clip, radius, Outside::Cropped, scale))
            }));
        }
    }

    /// The desktop's background on `output`, stretched over it.
    fn backdrop_element<R>(&self, renderer: &mut R, output: &Output) -> Option<OutputElement<R>>
    where
        R: Renderer + ImportAll + ImportMem + Bend + Shaders,
        R::TextureId: Send + Clone + Texture + 'static,
    {
        self.backdrop_elements(renderer, output, false)
            .into_iter()
            .next()
    }

    /// The same, and with `fade` its previous one under it while it fades
    /// in (#894): the new one first.
    fn backdrop_elements<R>(
        &self,
        renderer: &mut R,
        output: &Output,
        fade: bool,
    ) -> Vec<OutputElement<R>>
    where
        R: Renderer + ImportAll + ImportMem + Bend + Shaders,
        R::TextureId: Send + Clone + Texture + 'static,
    {
        self.backdrop_layers(renderer, output, fade)
            .unwrap_or_default()
    }

    fn backdrop_layers<R>(
        &self,
        renderer: &mut R,
        output: &Output,
        fade: bool,
    ) -> Option<Vec<OutputElement<R>>>
    where
        R: Renderer + ImportAll + ImportMem + Bend + Shaders,
        R::TextureId: Send + Clone + Texture + 'static,
    {
        if self.config.plain_background {
            return None;
        }
        let mode = output.current_mode()?;
        let size = output.current_transform().transform_size(mode.size);
        let logical = self.space.output_geometry(output)?.size;
        let name = output.name();
        let key = crate::wallpaper::Key {
            look: self.wallpaper_look(&name),
            size: (size.w, size.h),
            scale: (output.current_scale().fractional_scale() * 1000.0).round() as u32,
        };
        let now = self.now();
        let (top, under) = {
            let mut backgrounds = self.graphics.backgrounds.borrow_mut();
            backgrounds.want(&name, &key, now);
            // Until the screen's new one is drawn, its previous stays.
            let shown = backgrounds.shown.get(&name)?;
            let top = (shown.buffer.clone(), shown.picture);
            let under = backgrounds
                .fading
                .get(&name)
                .filter(|_| fade)
                .map(|f| (f.from.buffer.clone(), f.from.picture, f.alpha(now)))
                .filter(|(_, _, alpha)| *alpha < 1.0);
            (top, under)
        };
        let mut out = Vec::with_capacity(2);
        let alpha = under.as_ref().map(|(_, _, alpha)| *alpha);
        for (buffer, (w, h), alpha) in
            std::iter::once((top.0, top.1, alpha)).chain(under.map(|(b, p, _)| (b, p, None)))
        {
            // Its whole picture, stretched over the screen.
            let picture = Rectangle::<f64, Logical>::from_size((f64::from(w), f64::from(h)).into());
            match MemoryRenderBufferRenderElement::from_buffer(
                renderer,
                (0.0, 0.0),
                &buffer,
                alpha,
                Some(picture),
                Some(logical),
                Kind::Unspecified,
            ) {
                Ok(element) => out.push(OutputElements::Backdrop(element)),
                Err(err) => {
                    tracing::warn!(output = output.name(), %err, "could not draw the background");
                }
            }
        }
        Some(out)
    }

    /// The glass under the bar on `output` at `now`: what is `behind` it,
    /// blurred, cut to the bar's rounded corners. None without a bar
    /// drawn there, or without glass.
    fn glass_element<R>(
        &self,
        renderer: &mut R,
        output: &Output,
        now: Duration,
        behind: &[OutputElement<R>],
    ) -> Option<OutputElement<R>>
    where
        R: Renderer + ImportAll + ImportMem + Bend + Shaders + crate::glass::Glass,
        R::TextureId: Send + Clone + Texture + 'static,
    {
        if !self.glass_on() {
            return None;
        }
        // Only under a bar the shell shows: no glass without its tint.
        let shown = layer_map_for_output(output)
            .layers()
            .any(|l| l.namespace() == hocus_link::NAMESPACE);
        if !shown {
            return None;
        }
        let bar = self.bar_rect(output, now)?;
        let size = self.space.output_geometry(output)?.size;
        let scale = output.current_scale().fractional_scale();
        // The full bar's place and the blur's reach around it, whatever the
        // form: a switch does not draw it again.
        let edge = f64::from(self.bar_edge());
        let full = self
            .text_scale()
            .len(f64::from(hocus_link::Form::Full.width()));
        let reach = crate::glass::REACH;
        let screen = Rectangle::<f64, Logical>::from_size(size.to_f64());
        let x = match self.bar_side() {
            hocus_link::Side::Right => f64::from(size.w) - edge - full - reach,
            hocus_link::Side::Left => edge - reach,
        };
        let around = Rectangle::<f64, Logical>::new(
            (x, edge - reach).into(),
            (
                full + 2.0 * reach,
                f64::from(size.h) - 2.0 * edge + 2.0 * reach,
            )
                .into(),
        )
        .intersection(screen)?;
        let region: Rectangle<i32, Physical> = around.to_physical_precise_round(scale);
        let blurred = renderer.frost(
            &mut self.graphics.panes.borrow_mut(),
            &output.name(),
            region,
            scale,
            crate::glass::Frost::BAR.themed(self.theme_choice().tokens()),
            behind,
        )?;
        let pane: Rectangle<i32, Physical> = bar.to_physical_precise_round(scale);
        let radius = self.text_scale().len(hocus_link::RADIUS);
        glass_piece(renderer, blurred, pane, scale, 1.0, radius)
    }

    /// The glass under the shell's popovers on `output` at `now`, as under
    /// the bar, in a pane of its own: over where a popover is and where it
    /// slides from, so that its motion does not blur it again.
    fn popover_glass<R>(
        &self,
        renderer: &mut R,
        output: &Output,
        now: Duration,
        behind: &[OutputElement<R>],
    ) -> Vec<OutputElement<R>>
    where
        R: Renderer + ImportAll + ImportMem + Bend + Shaders + crate::glass::Glass,
        R::TextureId: Send + Clone + Texture + 'static,
    {
        if !self.glass_on() {
            return Vec::new();
        }
        let Some(size) = self.space.output_geometry(output).map(|g| g.size) else {
            return Vec::new();
        };
        let scale = output.current_scale().fractional_scale();
        let motion = self.popover_motion();
        let map = layer_map_for_output(output);
        let mut panes = Vec::new();
        for layer in map.layers() {
            let (Some(look), Some(shown), Some(geometry)) = (
                self.panel.popovers.look(layer, now, motion),
                self.panel.popovers.shown(layer),
                map.layer_geometry(layer),
            ) else {
                continue;
            };
            let rise = shown.reach();
            // The palette and a project's confirmation are nearly opaque:
            // no glass under them.
            if look.alpha <= 0.0
                || shown.kind == crate::popover::Kind::Actions
                || layer.namespace() == hocus_link::PROJECT_CLOSE_NAMESPACE
            {
                continue;
            }
            let reach = crate::glass::REACH;
            let rect = geometry.to_f64();
            let screen = Rectangle::<f64, Logical>::from_size(size.to_f64());
            let Some(around) = Rectangle::<f64, Logical>::new(
                (rect.loc.x - reach, rect.loc.y - reach - rise).into(),
                (
                    rect.size.w + hocus_link::POPOVER_SHIFT * shown.zoom + 2.0 * reach,
                    rect.size.h + 2.0 * reach + rise,
                )
                    .into(),
            )
            .intersection(screen) else {
                continue;
            };
            let Some(blurred) = renderer.frost(
                &mut self.graphics.panes.borrow_mut(),
                &if layer.namespace() == hocus_link::EMOJI_NAMESPACE {
                    crate::glass::emoji_pane(&output.name())
                } else if hocus_link::is_project_surface(layer.namespace()) {
                    crate::glass::project_pane(&output.name())
                } else {
                    crate::glass::popover_pane(&output.name())
                },
                around.to_physical_precise_round(scale),
                scale,
                crate::glass::Frost::BAR.themed(self.theme_choice().tokens()),
                behind,
            ) else {
                continue;
            };
            let mut at = rect;
            at.loc.x += (look.shift * self.toward_bar()).round();
            at.loc.y -= look.rise.round();
            let pane: Rectangle<i32, Physical> = at.to_physical_precise_round(scale);
            panes.extend(glass_piece(
                renderer,
                blurred,
                pane,
                scale,
                look.alpha,
                shown.radius(),
            ));
        }
        panes
    }
}

/// The part of `blurred` over `pane` (physical, output-local), cut to
/// corners `radius` round (logical), `alpha` opaque.
pub(crate) fn glass_piece<R>(
    renderer: &mut R,
    blurred: crate::glass::Blurred<R::TextureId>,
    pane: Rectangle<i32, Physical>,
    scale: f64,
    alpha: f32,
    radius: f64,
) -> Option<OutputElement<R>>
where
    R: Renderer + ImportAll + ImportMem + Bend + Shaders,
    R::TextureId: Send + Clone + Texture + 'static,
{
    let inside = pane.intersection(blurred.region)?;
    // The bar's part of the region, in the blur's pixels.
    let (kx, ky) = (
        f64::from(blurred.size.w) / f64::from(blurred.region.size.w),
        f64::from(blurred.size.h) / f64::from(blurred.region.size.h),
    );
    let src = Rectangle::<f64, Logical>::new(
        (
            f64::from(inside.loc.x - blurred.region.loc.x) * kx,
            f64::from(inside.loc.y - blurred.region.loc.y) * ky,
        )
            .into(),
        (f64::from(inside.size.w) * kx, f64::from(inside.size.h) * ky).into(),
    );
    let element = TextureRenderElement::from_static_texture(
        blurred.id,
        renderer.context_id(),
        inside.loc.to_f64(),
        blurred.texture,
        1,
        smithay::utils::Transform::Normal,
        (alpha < 1.0).then_some(alpha),
        Some(src),
        Some(inside.size.to_f64().to_logical(scale).to_i32_round()),
        None,
        Kind::Unspecified,
    );
    let radius = (radius * scale).round() as i32;
    Some(OutputElements::Picture(Rounded::new(
        element,
        pane,
        radius,
        Outside::Cropped,
        scale,
    )))
}

/// What a screen's frame showed, as its clients are told it refreshed.
#[derive(Clone, Copy)]
enum Shown<'a> {
    /// A frame drawn: which surfaces it showed.
    Drawn(&'a RenderElementStates),
    /// A frame drawn by a backend that does not say what it showed.
    Unknown,
    /// No scene built: what the last frame showed.
    AsLast,
}

impl State {
    /// Tells the clients shown on `output` that a frame went out, so that
    /// they draw their next one. `states` says which surfaces it showed,
    /// when the backend knows: a surface is then told only by the output
    /// it shows most on.
    pub fn send_frames(&self, output: &Output, states: Option<&RenderElementStates>) {
        self.tell_frames(output, states.map_or(Shown::Unknown, Shown::Drawn));
    }

    /// Tells the clients shown on `output` at its last frame that it
    /// refreshed, though nothing changed there and no scene was built
    /// (#840): they draw their next frame, if they have one, as they
    /// would after a frame drawn.
    pub fn send_frames_unchanged(&self, output: &Output) {
        self.tell_frames(output, Shown::AsLast);
    }

    fn tell_frames(&self, output: &Output, shown: Shown<'_>) {
        let now: Duration = self.clock.now().into();
        // A frame drawn: when, for the motions' end (`judge_still`).
        if let (Shown::Drawn(_) | Shown::Unknown, Some(at)) = (shown, self.frames.drawn_at.get()) {
            let mut drawn_on = self.frames.drawn_on.borrow_mut();
            match drawn_on.iter_mut().find(|(o, _)| o == output) {
                Some((_, last)) => *last = at,
                None => drawn_on.push((output.clone(), at)),
            }
        }
        // Frames are paced by the backend, never throttled here.
        let throttle = Some(Duration::ZERO);
        // A screen unplugged lives on a moment, its global disabled
        // (`crate::screens`): it is no surface's screen any more.
        let primary = |surface: &_, data: &_| -> Option<Output> {
            match shown {
                Shown::Drawn(_) | Shown::AsLast => {
                    surface_primary_scanout_output(surface, data).filter(|o| self.is_plugged(o))
                }
                Shown::Unknown => Some(output.clone()),
            }
        };
        let compare = scanout_compare(|current, current_state, next, next_state| {
            if self.is_plugged(current) {
                default_primary_scanout_output_compare(current, current_state, next, next_state)
            } else {
                next
            }
        });
        // Locked (7.1), only the lock's surfaces draw: the others wait.
        let locked = self.locked();
        // Drawn elsewhere (the overview, thumbnails), every window goes at
        // the screens' pace.
        let elsewhere = self.drawn_elsewhere();
        for window in self.space.elements().filter(|_| !locked) {
            // The largest scale of the screens it overlaps (§12, #419);
            // on none, the screen it shows most on.
            let drawing = self.drawing_output(window);
            window.with_surfaces(|surface, data| {
                if let Shown::Drawn(states) = shown {
                    update_surface_primary_scanout_output(surface, output, data, states, compare);
                }
                let at = drawing.clone().or_else(|| primary(surface, data));
                tell_scale(surface, data, at.as_ref());
            });
            if let Shown::Drawn(states) = shown {
                self.judge_shown(window, output, states);
            }
            // Not seen by the last frames: once a second at most, whatever
            // the screens' refresh (#949).
            if !elsewhere && self.window_unseen(window) {
                window.send_frame(
                    output,
                    now,
                    Some(crate::slow_frames::UNSEEN_EVERY),
                    |_, _| None,
                );
                // Too soon: the timer answers it, should no screen draw.
                if crate::slow_frames::waits_for_frame(window) {
                    self.slow_frames_due(crate::slow_frames::UNSEEN_EVERY);
                }
            } else {
                window.send_frame(output, now, throttle, primary);
            }
        }
        for layer in layer_map_for_output(output).layers() {
            if !self.lock_frames_for(layer.wl_surface()) {
                continue;
            }
            layer.with_surfaces(|surface, data| tell_scale(surface, data, Some(output)));
            layer.send_frame(output, now, throttle, |_, _| Some(output.clone()));
        }
        if let Some(surface) = self.external_surface_on(output) {
            with_surface_tree_downward(
                &surface,
                (),
                |_, _, ()| TraversalAction::DoChildren(()),
                |surface, data, ()| tell_scale(surface, data, Some(output)),
                |_, _, ()| true,
            );
            send_frames_surface_tree(&surface, output, now, throttle, |_, _| Some(output.clone()));
        }
        if let CursorImageStatus::Surface(cursor) = &self.pointer.cursor {
            // A client's cursor draws at the scale of the screen under the
            // pointer.
            if self.output_under_pointer().as_ref() == Some(output) {
                with_surface_tree_downward(
                    cursor,
                    (),
                    |_, _, ()| TraversalAction::DoChildren(()),
                    |surface, data, ()| tell_scale(surface, data, Some(output)),
                    |_, _, ()| true,
                );
            }
            send_frames_surface_tree(cursor, output, now, throttle, |_, _| Some(output.clone()));
        }
        // A drag's icon, as the cursor (#1000).
        if let Some(icon) = self.drag_icon_surface() {
            if self.output_under_pointer().as_ref() == Some(output) {
                with_surface_tree_downward(
                    icon,
                    (),
                    |_, _, ()| TraversalAction::DoChildren(()),
                    |surface, data, ()| tell_scale(surface, data, Some(output)),
                    |_, _, ()| true,
                );
            }
            send_frames_surface_tree(icon, output, now, throttle, |_, _| Some(output.clone()));
        }
    }

    /// Tells the windows on `output` that the frame drawn at `time` is on
    /// screen (presentation-time), the `seq`th of the output.
    pub fn presented(&self, output: &Output, time: Duration, seq: u64) {
        use wp_presentation_feedback::Kind;
        let mut feedback = OutputPresentationFeedback::new(output);
        for window in self.space.elements() {
            if self.space.outputs_for_element(window).contains(output) {
                window.take_presentation_feedback(
                    &mut feedback,
                    |_, _| Some(output.clone()),
                    |_, _| Kind::Vsync,
                );
            }
        }
        for layer in layer_map_for_output(output).layers() {
            layer.take_presentation_feedback(
                &mut feedback,
                |_, _| Some(output.clone()),
                |_, _| Kind::Vsync,
            );
        }
        let refresh = output
            .current_mode()
            .filter(|m| m.refresh > 0)
            .map_or(Refresh::Unknown, |m| {
                Refresh::Fixed(Duration::from_secs_f64(1000.0 / f64::from(m.refresh)))
            });
        feedback.presented::<_, Monotonic>(time, refresh, seq, Kind::Vsync);
        // Counted for the day's performance (#655).
        self.perf_frame(output);
        // The lock on screen: what the machine waits for before it sleeps
        // (7.2).
        self.lock_presented_on(output);
    }
}

/// The frame `elements_for` draws: for which output and purpose, at what
/// time, where the output is and at what scale.
#[derive(Clone, Copy)]
pub(super) struct Frame<'a> {
    pub output: &'a Output,
    pub purpose: Purpose,
    pub now: Duration,
    pub area: Rectangle<i32, Logical>,
    pub origin: Point<f64, Logical>,
    pub scale: f64,
    /// Where the wallpaper shows through what is in front of it: what an
    /// effect on it draws elsewhere, nobody sees (#815).
    pub wall_seen: &'a crate::effects::kept::Seen,
}

/// What of the screen `elements` cover with their opaque parts
/// (output-local, physical).
fn opaque_parts<R>(elements: &[OutputElement<R>], scale: f64) -> Vec<Rectangle<i32, Physical>>
where
    R: Renderer + ImportAll + ImportMem + Bend + Shaders,
    R::TextureId: Send + Clone + Texture + 'static,
{
    let scale = Scale::from(scale);
    let mut parts = Vec::new();
    for e in elements {
        let at = e.geometry(scale).loc;
        parts.extend(e.opaque_regions(scale).iter().map(|r| {
            let mut r = *r;
            r.loc += at;
            r
        }));
    }
    parts
}

/// Where the wallpaper of the screen `area` at `scale` shows through
/// `elements` (those in front of it) (#815).
fn wall_seen<R>(
    elements: &[OutputElement<R>],
    area: Rectangle<i32, Logical>,
    scale: f64,
) -> crate::effects::kept::Seen
where
    R: Renderer + ImportAll + ImportMem + Bend + Shaders,
    R::TextureId: Send + Clone + Texture + 'static,
{
    let screen: Rectangle<i32, Physical> =
        Rectangle::from_size(area.size.to_f64().to_physical_precise_round(scale));
    let opaque = opaque_parts(elements, scale);
    if opaque.is_empty() {
        return crate::effects::kept::Seen::default();
    }
    let shown = Rectangle::subtract_rects_many([screen], opaque);
    crate::effects::kept::Seen::of((screen.size.w, screen.size.h), &shown)
}

/// Each effect's element told what opaque elements in front of it cover,
/// where what changes is not told: the damage tracker then draws nothing
/// again there, not the windows over it either (#815).
fn cover_effects<R>(elements: &mut [OutputElement<R>], scale: f64)
where
    R: Renderer + ImportAll + ImportMem + Bend + Shaders,
    R::TextureId: Send + Clone + Texture + 'static,
{
    let mut covered: Vec<Rectangle<i32, Physical>> = Vec::new();
    for i in 0..elements.len() {
        if let Some(OutputElements::Fire(fire)) = elements.get_mut(i)
            && !covered.is_empty()
        {
            fire.cover(&covered);
        }
        if let Some(e) = elements.get(i..=i) {
            covered.extend(opaque_parts(e, scale));
        }
    }
}

/// Where the panes of glass go among the elements, each blurred from what
/// is behind it.
struct GlassAt {
    /// The popovers' glass, and the bar's when it is in front.
    glass_at: usize,
    bar_glass_at: usize,
    launcher: Option<(usize, f32)>,
    editor_glass: Option<(usize, f32)>,
    capture_glass: Option<crate::capture::ToolbarGlass>,
}

impl State {
    /// What goes over everything: the cursor, the lock (`Break`: it shows
    /// alone), its halves opening, the curtain, the authentication dialog,
    /// the share's chooser and the recorded area's frame.
    fn covering_elements<R>(
        &self,
        renderer: &mut R,
        frame: &Frame,
        elements: &mut Vec<OutputElement<R>>,
    ) -> ControlFlow<()>
    where
        R: Renderer + ImportAll + ImportMem + Bend + Shaders + crate::glass::Glass,
        R::TextureId: Send + Clone + Texture + 'static,
    {
        let Frame {
            output,
            purpose,
            now,
            ..
        } = *frame;
        if purpose.cursor() {
            elements.extend(
                self.cursor_elements(renderer, output)
                    .into_iter()
                    .map(OutputElements::Cursor),
            );
        }
        // Locked, the screen light's frame over the lock (#619); else it
        // goes over the windows, under the shell's surfaces. On the screen
        // only, never in a capture, a share or a recording.
        if purpose.screen() && self.locked() {
            self.screen_light_frame(renderer, output, elements);
        }
        // Locked (7.1): the lock alone, whatever the purpose but its own
        // last look at the desktop.
        if purpose != Purpose::Freeze
            && let Some(mut lock) = self.lock_elements(renderer, output, purpose, now)
        {
            elements.append(&mut lock);
            return ControlFlow::Break(());
        }
        // Opening: its halves over everything (on the screen; a capture
        // sees the desktop it opens on).
        if purpose.screen() {
            let mut parting = self.lock_parting_elements(renderer, output, now);
            elements.append(&mut parting);
        }
        // The curtain before the lock over everything but the cursor
        // (7.2): on the screen, and in the lock's last look at the desktop.
        self.curtain_elements(renderer, output, purpose, now, elements);
        // The authentication dialog and its dim over everything but the
        // cursor (7.5): on the screen only.
        if purpose.screen() {
            self.auth_elements(renderer, output, now, elements);
        }
        // The share's chooser over everything else, and the
        // ring around a screen shared (5.11): on the screen only.
        if purpose.screen() {
            self.share_elements(renderer, output, now, elements);
            // The recorded area's frame (5.10).
            self.record_elements(output, elements);
        }
        ControlFlow::Continue(())
    }

    /// The wallpaper of `output` as the lock shows it (#807), front first:
    /// on the screen with the wallpaper's effects playing on it (the
    /// snow's flakes and ground, the fireflies, the koi's pond, the aurora,
    /// the rain on the glass, the daylight's sky, the landscape in depth), nothing
    /// bound to a window; the still wallpaper in a capture.
    pub(crate) fn live_wall<R>(
        &self,
        renderer: &mut R,
        output: &Output,
        purpose: Purpose,
        now: Duration,
    ) -> Vec<OutputElement<R>>
    where
        R: Renderer + ImportAll + ImportMem + Bend + Shaders + crate::glass::Glass,
        R::TextureId: Send + Clone + Texture + 'static,
    {
        let mut out = Vec::new();
        let Some(area) = self.space.output_geometry(output) else {
            return out;
        };
        let frame = Frame {
            output,
            purpose,
            now,
            area,
            origin: area.loc.to_f64(),
            scale: output.current_scale().fractional_scale(),
            wall_seen: &crate::effects::kept::ALL_SEEN,
        };
        if purpose.screen() {
            if let Some((_, snow)) = self.snow_layer(renderer, &frame) {
                out.push(OutputElements::Fire(snow));
            }
            if let Some((_, flies)) = self.fireflies_layer(&frame) {
                out.push(OutputElements::Fire(flies));
            }
            if let Some(koi) = self.koi_layer(renderer, &frame) {
                out.push(OutputElements::Fire(koi.pads));
                out.push(OutputElements::Fire(koi.water));
            }
            if let Some(aurora) = self.aurora_layer(renderer, &frame) {
                out.push(OutputElements::Fire(aurora.live));
            }
            let mut sky = self
                .depth_layer(renderer, &frame)
                .or_else(|| self.daylight_layer(renderer, &frame))
                .map(OutputElements::Fire);
            if let Some((_, rain)) = self.raindrops_layer(renderer, &frame, &mut sky) {
                out.push(OutputElements::Fire(rain));
            }
            out.extend(sky);
        }
        out.extend(self.backdrop_elements(renderer, output, true));
        out
    }

    /// The wallpaper behind everything, and the panes of glass put in
    /// where `at` says, each blurred from what is behind it.
    fn wall_and_glass<R>(
        &self,
        renderer: &mut R,
        frame: &Frame,
        elements: &mut Vec<OutputElement<R>>,
        at: GlassAt,
    ) where
        R: Renderer + ImportAll + ImportMem + Bend + Shaders + crate::glass::Glass,
        R::TextureId: Send + Clone + Texture + 'static,
    {
        let Frame { output, now, .. } = *frame;
        let GlassAt {
            glass_at,
            bar_glass_at,
            launcher,
            editor_glass,
            capture_glass,
        } = at;
        let wall = self.wall_elements(renderer, output);
        match &wall {
            Some((_, still)) => elements.push(OutputElements::Wall(still.clone())),
            None => elements.extend(self.backdrop_elements(renderer, output, true)),
        }
        // What is behind a pane: the elements from its place on.
        fn behind<T>(elements: &[T], at: usize) -> &[T] {
            elements.get(at..).unwrap_or_default()
        }
        let mut glass = self.glass_element(renderer, output, now, behind(elements, bar_glass_at));
        let popovers = self.popover_glass(renderer, output, now, behind(elements, glass_at));
        // From the back, so that the places before stay right.
        if bar_glass_at > glass_at
            && let Some(pane) = glass.take()
        {
            elements.insert(bar_glass_at, pane);
        }
        for pane in popovers.into_iter().chain(glass) {
            elements.insert(glass_at, pane);
        }
        if let Some((at, alpha)) = launcher
            && let Some(pane) = self.launcher_glass(renderer, output, alpha, behind(elements, at))
        {
            elements.insert(at, pane);
        }
        // In front of the launcher's: inserted after it.
        if let Some((at, alpha)) = editor_glass
            && let Some(pane) =
                self.capture_editor_glass(renderer, output, alpha, behind(elements, at))
        {
            elements.insert(at, pane);
        }
        if let Some(glass) = capture_glass
            && let Some(pane) =
                self.capture_glass(renderer, output, glass, behind(elements, glass.at))
        {
            elements.insert(glass.at, pane);
        }
        if let Some((moving, _)) = wall
            && let Some(still) = elements
                .iter_mut()
                .rfind(|e| matches!(e, OutputElements::Wall(_)))
        {
            *still = OutputElements::Wall(moving);
        }
    }
}
