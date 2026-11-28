//! The windows on their way in and out, and where a dragged one would go.

use std::{collections::HashMap, time::Duration};

use smithay::{
    backend::renderer::element::Id, desktop::Window,
    reexports::wayland_server::protocol::wl_surface::WlSurface,
};

use crate::{
    model::{self, Rect, WindowId},
    motion::Tween,
    snapshot::{Grabber, Snapshot},
    windows::{Leaving, Preview},
};

/// An activation token handed out.
#[derive(Debug, Clone)]
pub struct TokenMade {
    /// When.
    pub at: Duration,
    /// Whether it may focus a window: made from the user's input, or by
    /// the desktop.
    pub valid: bool,
    /// Who asked for it, and from which input.
    pub from: TokenFrom,
}

/// Where a token comes from, as the session's log says it when a window
/// asks for the focus with it: the request may come from another
/// application than the one the user clicked in (a link handed to the
/// browser), and the log is how a token lost on its way is found (#966).
#[derive(Debug, Clone, Default)]
pub struct TokenFrom {
    /// The application that asked (its surface's, the app id it named, or
    /// its process's name); empty: the desktop.
    pub app: String,
    pub pid: Option<u32>,
    /// The surface it named: a window, a layer, or none.
    pub surface: String,
    /// The serial it named, of which input of the user's (or none).
    pub serial: Option<u32>,
    pub input: String,
}

#[derive(Debug, Default)]
pub struct Arrivals {
    /// Toplevels whose first buffer has not come: mapped once it does.
    pub unmapped: Vec<Window>,
    /// Activation tokens handed out (#966).
    pub activation_tokens: HashMap<String, TokenMade>,
    /// The user started a program through the desktop then: its window
    /// takes the focus.
    pub spawned_at: Option<Duration>,
    /// Windows not mapped yet that asked for the focus with a valid token.
    pub activate_on_map: Vec<WlSurface>,
    /// Windows not mapped yet that asked to open maximised or fullscreen
    /// (§10): they show so from their first frame.
    pub opens_as: Vec<(WlSurface, model::Mode)>,
    /// The last click on a tray icon, while its application may still
    /// focus a window with it (5.14b).
    pub tray_click: Option<crate::tray::TrayClick>,
}

#[derive(Debug, Default)]
pub struct Departures {
    pub grabber: Grabber,
    /// Windows' pictures taken as their surfaces went.
    pub pictures: HashMap<WindowId, Snapshot>,
    pub leaving: Vec<Leaving>,
    /// The windows' rains so far, for their seeds (#432).
    pub rain_seeds: u32,
    /// The windows burnt so far, for their seeds (#794).
    pub burns: u32,
    /// The windows shattered so far, for their seeds (#798).
    pub shatters: u32,
    /// The windows closed while the flames and the glass are both on:
    /// they take turns.
    pub turns: u32,
}

#[derive(Debug)]
pub struct Snap {
    /// Where a dragged window would snap, and the one fading out.
    pub preview: Option<Preview>,
    pub preview_out: Option<(Rect, Tween)>,
    pub preview_ids: [Id; 9],
    /// The handle shown on the seam of a pair near the pointer,
    /// fading like a grip (§8).
    pub seam_handle: Option<(model::Seam, crate::windows::Grip)>,
    pub seam_handle_id: Id,
}

impl Default for Snap {
    fn default() -> Self {
        Self {
            preview: None,
            preview_out: None,
            preview_ids: std::array::from_fn(|_| Id::new()),
            seam_handle: None,
            seam_handle_id: Id::new(),
        }
    }
}
