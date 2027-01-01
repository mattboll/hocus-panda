//! The smaller protocols applications expect: activation, fractional
//! scale, presentation time, viewports, cursor shapes, touchpad gestures,
//! relative pointer motion, locked and confined pointers, and keyboard
//! shortcuts inhibited.

use smithay::{
    delegate_cursor_shape, delegate_fractional_scale, delegate_keyboard_shortcuts_inhibit,
    delegate_pointer_constraints, delegate_pointer_gestures, delegate_presentation,
    delegate_relative_pointer, delegate_viewporter, delegate_xdg_activation,
    input::{Seat, pointer::PointerHandle},
    reexports::wayland_server::protocol::{wl_seat::WlSeat, wl_surface::WlSurface},
    utils::{Logical, Point, Serial},
    wayland::{
        compositor::with_states,
        fractional_scale::{FractionalScaleHandler, with_fractional_scale},
        keyboard_shortcuts_inhibit::{
            KeyboardShortcutsInhibitHandler, KeyboardShortcutsInhibitState,
            KeyboardShortcutsInhibitor, KeyboardShortcutsInhibitorSeat,
        },
        pointer_constraints::PointerConstraintsHandler,
        seat::WaylandFocus,
        tablet_manager::TabletSeatHandler,
        xdg_activation::{
            XdgActivationHandler, XdgActivationState, XdgActivationToken, XdgActivationTokenData,
        },
    },
};

use hocus_agents::LinkHere;

use crate::{
    State,
    model::WindowId,
    state::{TokenFrom, TokenMade, UserInput},
    windows::Activated,
};

/// How long a token is kept when no window uses it, and how long it lets
/// a window take the focus.
const TOKEN_KEPT: std::time::Duration = std::time::Duration::from_secs(60);
const TOKEN_FOCUSES: std::time::Duration = std::time::Duration::from_secs(10);

impl XdgActivationHandler for State {
    fn activation_state(&mut self) -> &mut XdgActivationState {
        &mut self.protocols.activation_state
    }

    /// A client asks for a token: it may focus a window if the client had
    /// the keyboard when the user pressed what asked for it. Made from the
    /// user's click or key, it is for something the user opens (a link, a
    /// file): the pointer is busy until that shows (#966).
    fn token_created(&mut self, token: XdgActivationToken, data: XdgActivationTokenData) -> bool {
        let (valid, input) = match &data.serial {
            Some((serial, seat)) => self.input_of(*serial, seat),
            None => (false, "none: no serial".to_owned()),
        };
        let from = self.token_from(&data, input);
        // One made from the user's input is said even when no window uses
        // it: a token lost on its way shows so (#966).
        if valid {
            tracing::info!(
                app = from.app,
                pid = ?from.pid,
                surface = from.surface,
                serial = from.serial,
                input = from.input,
                "an activation token made from the user's input"
            );
        } else {
            tracing::debug!(
                app = from.app,
                surface = from.surface,
                serial = from.serial,
                input = from.input,
                "an activation token made from no input of the user's"
            );
        }
        self.keep_token(token.to_string(), valid, from);
        if valid {
            self.opening("an application's token");
        }
        true
    }

    /// A window asks for the focus: with a token from the user's input (or
    /// one the desktop gave a program it started, or a tray click's), just
    /// after a click on its application's tray icon (5.14b), or as the
    /// dialog of the window with the focus or of the shell (the desktop
    /// portal's, whose token comes from no input of its own: #595), it
    /// comes forward, from another desktop or screen too (#966);
    /// otherwise its rim pulses (§4). Each ask is said in the session's
    /// log: who, which window, the token, what was done.
    fn request_activation(
        &mut self,
        token: XdgActivationToken,
        _token_data: XdgActivationTokenData,
        surface: WlSurface,
    ) {
        let now: std::time::Duration = self.clock.now().into();
        let made = self.arrivals.activation_tokens.remove(token.as_str());
        let said = match &made {
            Some(m) if !m.valid => TokenSaid::NotFromInput,
            Some(m) if now.saturating_sub(m.at) >= TOKEN_FOCUSES => TokenSaid::Stale,
            Some(_) => TokenSaid::Valid,
            None => TokenSaid::Unknown,
        };
        self.protocols.activation_state.remove_token(&token);
        let pid = self.client_pid(&surface);
        let allowed = if said == TokenSaid::Valid {
            self.tray_token_used(token.as_str());
            Some("token")
        } else if self.dialog_focuses(&surface) {
            Some("dialog")
        } else if self.tray_click_focuses(pid) {
            Some("tray click")
        } else {
            None
        };
        let mapped = self.window_for(&surface);
        let window = mapped.as_ref().and_then(|w| self.id_of(w));
        let app = mapped.as_ref().and_then(crate::windows::app_id);
        let done = match window {
            Some(id) => match self.activate(id, allowed.is_some()) {
                Activated::Forward { elsewhere: true } => "came forward, its desktop shown",
                Activated::Forward { elsewhere: false } => "came forward",
                Activated::Pulsed => "pulsed",
                Activated::HadTheFocus => "had the focus",
            },
            // Asked before its first frame: it opens focused.
            None if allowed.is_some() && mapped.is_some() => {
                self.arrivals.activate_on_map.push(surface);
                "focused when it maps"
            }
            None if mapped.is_some() => "opens behind",
            None => "refused: no window",
        };
        // Where the token comes from: the application, surface and input
        // it was asked with, and how long before (#966).
        let from = made.as_ref().map(|m| &m.from);
        tracing::info!(
            app = app.as_deref().unwrap_or_default(),
            ?pid,
            window = window.map(|w| w.0),
            token = said.says(),
            by = allowed.unwrap_or("nothing"),
            done,
            made_by = from.map_or("", |f| f.app.as_str()),
            made_pid = ?from.and_then(|f| f.pid),
            made_on = from.map_or("", |f| f.surface.as_str()),
            serial = ?from.and_then(|f| f.serial),
            input = from.map_or("", |f| f.input.as_str()),
            made_ms_ago = ?made.as_ref().map(|m| now.saturating_sub(m.at).as_millis()),
            "activation asked"
        );
    }
}

/// What a token asking for the focus was.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TokenSaid {
    /// Made from the user's input, or by the desktop, in the last 10 s.
    Valid,
    /// Made from the user's input or by the desktop, but too long ago.
    Stale,
    /// Made from no input of the user's.
    NotFromInput,
    /// Never made, or used already.
    Unknown,
}

impl TokenSaid {
    fn says(self) -> &'static str {
        match self {
            Self::Valid => "valid",
            Self::Stale => "stale",
            Self::NotFromInput => "not from input",
            Self::Unknown => "unknown",
        }
    }
}

impl State {
    /// Whether `serial` is of the user's input to the client with the
    /// keyboard: no older than the keyboard's entering it, or the press
    /// that gave it the keyboard, which comes just before (a link clicked
    /// in a window without the focus). And which input it is, for the
    /// session's log.
    fn input_of(&self, serial: Serial, seat: &WlSeat) -> (bool, String) {
        let Some(seat) = Seat::<State>::from_resource(seat) else {
            return (false, "none: a seat gone".to_owned());
        };
        let Some(keyboard) = seat.get_keyboard() else {
            return (false, "none: a seat without a keyboard".to_owned());
        };
        let users = seat == self.seat;
        let what = match self.pointer.last_input {
            _ if !users => "an agent's input",
            Some((s, UserInput::Press)) if s == serial => "the user's last press",
            Some((s, UserInput::Release)) if s == serial => "the user's last release",
            Some((s, UserInput::Key)) if s == serial => "the user's last key",
            _ if keyboard.last_enter() == Some(serial) => "the keyboard's entering",
            Some((s, _)) if serial.is_no_older_than(&s) => "a pointer's entering or a focus",
            _ => "an earlier input",
        };
        let holder = keyboard
            .current_focus()
            .and_then(|f| f.wl_surface().map(|s| self.surface_app(&s)))
            .unwrap_or_default();
        let Some(entered) = keyboard.last_enter() else {
            return (false, format!("{what}, nothing had the keyboard"));
        };
        let since = match self.pointer.focusing_press {
            Some((press, enter)) if users && enter == entered => press,
            _ => entered,
        };
        if serial.is_no_older_than(&since) {
            let how = if serial.is_no_older_than(&entered) {
                "since the keyboard entered"
            } else {
                "before the keyboard entered, from the press that gave it to"
            };
            (true, format!("{what}, {how} {holder}"))
        } else {
            (
                false,
                format!("{what}, older than the keyboard's entering {holder}"),
            )
        }
    }

    /// Who asked for a token: the application, its process, the surface
    /// it named, and the serial and input that serial is of.
    fn token_from(&self, data: &XdgActivationTokenData, input: String) -> TokenFrom {
        let pid = data.client_id.clone().and_then(|id| {
            let credentials = self
                .display_handle
                .backend_handle()
                .get_client_credentials(id);
            credentials.ok().and_then(|c| u32::try_from(c.pid).ok())
        });
        let surface = match &data.surface {
            Some(surface) => match self.window_of_surface(&self.root_surface(surface)) {
                Some(id) => format!("window {}", id.0),
                None => format!("a surface of {}", self.surface_app(surface)),
            },
            None => "none".to_owned(),
        };
        let app = data
            .surface
            .as_ref()
            .map(|s| self.surface_app(s))
            .or_else(|| data.app_id.clone())
            .or_else(|| pid.and_then(process_name))
            .unwrap_or_default();
        TokenFrom {
            app,
            pid,
            surface,
            serial: data.serial.as_ref().map(|(s, _)| u32::from(*s)),
            input,
        }
    }

    fn keep_token(&mut self, token: String, valid: bool, from: TokenFrom) {
        let now = self.clock.now().into();
        self.arrivals
            .activation_tokens
            .retain(|_, made| now - made.at < TOKEN_KEPT);
        self.arrivals.activation_tokens.insert(
            token,
            TokenMade {
                at: now,
                valid,
                from,
            },
        );
        let kept = &self.arrivals.activation_tokens;
        self.protocols
            .activation_state
            .retain_tokens(|t, _| kept.contains_key(t.as_str()));
    }

    /// A token for a program the user starts through the desktop: its
    /// first window takes the focus with it.
    pub fn activation_token(&mut self) -> String {
        let (token, _) = self.protocols.activation_state.create_external_token(None);
        let token = token.to_string();
        let from = TokenFrom {
            input: "the desktop's".to_owned(),
            ..TokenFrom::default()
        };
        self.keep_token(token.clone(), true, from);
        token
    }

    /// The session's `xdg-open` relay asks for a token for the program it
    /// starts (#966): a link opened by a program that has none to give (a
    /// terminal multiplexer that takes the mouse). Given only within
    /// [`RELAYED_WITHIN`] of the user's last click or key, and taken for
    /// theirs: the pointer is busy until what it opens shows. The answer
    /// is the token's line, or a refusal.
    pub fn relay_token(&mut self, pid: Option<u32>) -> String {
        let now: std::time::Duration = self.clock.now().into();
        let ago = self.pointer.last_input_at.map(|at| now.saturating_sub(at));
        let what = match self.pointer.last_input {
            Some((_, UserInput::Press)) => "the user's last press",
            Some((_, UserInput::Release)) => "the user's last release",
            Some((_, UserInput::Key)) => "the user's last key",
            None => "no input of the user's",
        };
        let Some(ago) = ago.filter(|ago| *ago < RELAYED_WITHIN) else {
            tracing::info!(
                ?pid,
                input = what,
                ms_ago = ?ago.map(|a| a.as_millis()),
                "no activation token for xdg-open: no click or key in the last 2 s"
            );
            return format!(
                "{}no click or key of the user's in the last 2 s\n",
                hocus_agents::REFUSED
            );
        };
        let (token, _) = self.protocols.activation_state.create_external_token(None);
        let token = token.to_string();
        let from = TokenFrom {
            app: "xdg-open".to_owned(),
            pid,
            surface: "none".to_owned(),
            serial: self.pointer.last_input.map(|(s, _)| u32::from(s)),
            input: format!("{what}, {} ms before, through xdg-open", ago.as_millis()),
        };
        tracing::info!(
            ?pid,
            input = from.input,
            "an activation token made for xdg-open from the user's input"
        );
        self.keep_token(token.clone(), true, from);
        self.opening("xdg-open's token");
        format!("{token}\n")
    }

    /// The relay asks where a web address opened with the default
    /// browser `app` goes (#1014): to a window of that browser on the
    /// desktop shown (the focused window's screen's, every screen's when
    /// they are linked, the focused screen first), focused if it is not
    /// the browser's window focused last, so that the browser opens the
    /// tab there; with none here and the browser running, a new window;
    /// else as `xdg-open` would. Only within [`RELAYED_WITHIN`] of the
    /// user's last click or key: a link nobody clicked takes no focus.
    pub fn link_here(&mut self, pid: Option<u32>, app: &str, address: &str) -> LinkHere {
        let (answer, case, window) = self.where_a_link_goes(app, address);
        tracing::info!(
            ?pid,
            app,
            case,
            window = window.map(|w| w.0),
            "a link sent here"
        );
        answer
    }

    fn where_a_link_goes(
        &mut self,
        app: &str,
        address: &str,
    ) -> (LinkHere, &'static str, Option<WindowId>) {
        let now: std::time::Duration = self.clock.now().into();
        let recent = self
            .pointer
            .last_input_at
            .is_some_and(|at| now.saturating_sub(at) < RELAYED_WITHIN);
        if !recent {
            return (
                LinkHere::AsBefore,
                "as before: no click or key in the last 2 s",
                None,
            );
        }
        let Some(browser) = crate::browsers::of_app(app) else {
            return (
                LinkHere::AsBefore,
                "as before: not a browser it knows",
                None,
            );
        };
        let of_browser = |id: &WindowId| {
            self.windows
                .get(id)
                .and_then(|m| crate::windows::app_id(&m.window))
                .and_then(|a| crate::browsers::of_app(&a))
                == Some(browser)
        };
        // The browser's windows, the one focused last first.
        let windows: Vec<WindowId> = self
            .model
            .recent()
            .iter()
            .copied()
            .filter(of_browser)
            .collect();
        let Some(&last) = windows.first() else {
            return (
                LinkHere::AsBefore,
                "as before: the browser does not run",
                None,
            );
        };
        let focused_screen = self
            .model
            .focused()
            .and_then(|id| self.output_of(id))
            .or_else(|| self.output_under_pointer());
        let screens = focused_screen
            .map(|o| self.switching_with(&o))
            .unwrap_or_default();
        let here = windows
            .iter()
            .copied()
            .filter(|id| self.on_current_desktop(*id) || self.model.is_everywhere(*id))
            .filter_map(|id| {
                let screen = self.output_of(id)?;
                Some((screens.iter().position(|s| *s == screen)?, id))
            })
            // The focused screen first; on one screen, the window focused
            // last (the list's order, which `min_by_key` keeps).
            .min_by_key(|(screen, _)| *screen)
            .map(|(_, id)| id);
        match here {
            Some(id) => {
                if id != last {
                    self.bring(id);
                }
                (LinkHere::Here, "a window here", Some(id))
            }
            None => (
                LinkHere::NewWindow(crate::browsers::new_window_args(
                    browser.kind,
                    &[address.to_owned()],
                )),
                "a new window here",
                None,
            ),
        }
    }
}
delegate_xdg_activation!(State);

/// How long after the user's last click or key a program started through
/// the session's `xdg-open` relay is taken for theirs (#966).
const RELAYED_WITHIN: std::time::Duration = std::time::Duration::from_secs(2);

/// A process's name, read from procfs (memory, not the disk).
fn process_name(pid: u32) -> Option<String> {
    let name = std::fs::read_to_string(format!("/proc/{pid}/comm")).ok()?;
    Some(name.trim_end().to_owned())
}

impl FractionalScaleHandler for State {
    /// The largest scale of the outputs the window is on (§12, #419), or
    /// the one under the pointer.
    fn new_fractional_scale(&mut self, surface: WlSurface) {
        let scale = self
            .window_for(&surface)
            .and_then(|w| self.drawing_output(&w))
            .or_else(|| self.output_under_pointer())
            .map_or(1.0, |o| o.current_scale().fractional_scale());
        with_states(&surface, |states| {
            with_fractional_scale(states, |fs| fs.set_preferred_scale(scale));
        });
    }
}
delegate_fractional_scale!(State);

impl TabletSeatHandler for State {}

delegate_cursor_shape!(State);
delegate_viewporter!(State);
delegate_presentation!(State);
delegate_pointer_gestures!(State);
delegate_relative_pointer!(State);

/// A window asks to hold the pointer (#1050, docs/design/windows.md §4):
/// taken at once if it may, else when it may (`pointer_hold`).
impl PointerConstraintsHandler for State {
    fn new_constraint(&mut self, _: &WlSurface, pointer: &PointerHandle<Self>) {
        // An agent's pointer is never held.
        if self.seat.get_pointer().as_ref() != Some(pointer) {
            return;
        }
        self.pointer_hold_follow();
    }

    /// Read when the lock is let go, not followed while it holds: the
    /// cursor would jump under the user's eyes.
    fn cursor_position_hint(
        &mut self,
        _: &WlSurface,
        _: &PointerHandle<Self>,
        _: Point<f64, Logical>,
    ) {
    }
}
delegate_pointer_constraints!(State);

/// A client asking for every key (the Settings while they record a
/// shortcut, 6.8) gets them at once: the desktop's shortcuts wait while
/// its surface has the keyboard, and come back when it lets go.
impl KeyboardShortcutsInhibitHandler for State {
    fn keyboard_shortcuts_inhibit_state(&mut self) -> &mut KeyboardShortcutsInhibitState {
        &mut self.protocols.shortcuts_inhibit_state
    }

    fn new_inhibitor(&mut self, inhibitor: KeyboardShortcutsInhibitor) {
        tracing::info!("a client takes the desktop's shortcuts");
        inhibitor.activate();
    }

    fn inhibitor_destroyed(&mut self, _: KeyboardShortcutsInhibitor) {
        tracing::info!("the desktop's shortcuts are back");
    }
}

delegate_keyboard_shortcuts_inhibit!(State);

impl State {
    /// The surface holding the keyboard has its shortcuts' inhibitor on.
    pub fn shortcuts_inhibited(&self) -> bool {
        let Some(focus) = self.seat.get_keyboard().and_then(|k| k.current_focus()) else {
            return false;
        };
        let Some(surface) = focus.wl_surface() else {
            return false;
        };
        self.seat
            .keyboard_shortcuts_inhibitor_for_surface(&surface)
            .is_some_and(|i| i.is_active())
    }
}
