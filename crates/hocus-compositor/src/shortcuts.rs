//! The desktop's own keyboard shortcuts (docs/design/windows.md §13): the
//! chords the `[shortcuts]` section binds to actions, and what each action
//! does. Nested, `Super` is `Alt+Super`, so that the host keeps its own.
//! An action may have several shortcuts.

use std::{collections::BTreeMap, fmt, str::FromStr};

use hocus_config::triggers::Trigger;
use hocus_link::LevelKey;
use serde::{
    Deserialize, Deserializer,
    de::{self, SeqAccess, Visitor},
};
use smithay::input::keyboard::{Keysym, ModifiersState, xkb};

use crate::{
    State,
    model::{Side, Snap},
    programs,
};

/// What a shortcut does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    /// Opens a terminal (`[programs] terminal`).
    Terminal,
    /// The session menu's log-out confirmation (7.4): 10 s, cancellable;
    /// without a shell, the session ends at once.
    LogOut,
    /// Locks the session (7.1, 7.4).
    Lock,
    /// Asks the focused window to close.
    Close,
    /// Minimises the focused window.
    Minimize,
    /// The keys of windows.md §9 on the focused window.
    Snap(Snap),
    /// Focuses the window on that side.
    FocusToward(i32, i32),
    /// Alt+Tab, or Alt+Shift+Tab (§11).
    SwitchWindows {
        backward: bool,
    },
    /// The desktop on that side, of the screen under the pointer (§12).
    DesktopBy(i32),
    /// That desktop (from 0).
    Desktop(usize),
    /// Sends the focused window to that desktop.
    SendToDesktop(usize),
    /// And goes there with it.
    TakeToDesktop(usize),
    /// Takes the focused window to the desktop on that side of its
    /// screen, going there with it.
    TakeToDesktopBy(i32),
    /// Sends the focused window to the screen on that side, onto the
    /// desktop it shows (8.4).
    MoveToScreen(i32),
    /// The bar's other form, on the screen under the pointer.
    ToggleBar,
    /// The keyboard into the bar of the focused window's screen (else the
    /// pointer's); held by a bar already, into the next screen's, then
    /// back to the window (bar.md §11).
    FocusBar,
    /// Volume, a mute (the sound's, the microphone's) or brightness: to
    /// the shell, which keeps them.
    Level(LevelKey),
    /// The launcher, on the screen under the pointer; open, it closes.
    Launcher,
    /// The overview, on every screen; open, it closes (8.5 A).
    Overview,
    /// Every desktop at once, each screen's in a grid; from the overview
    /// too; open, back to the desktop shown before (#944).
    AllDesktops,
    /// The clipboard's history, on the focused window's screen; open, it
    /// closes (5.6).
    Clipboard,
    /// The emoji picker, under the focused application's caret; open, it
    /// closes (5.7).
    Emoji,
    /// The tasks' popover, its field holding the keyboard, on the focused
    /// window's screen (#1015, spec §3.7); open, it closes.
    Tasks,
    /// The screen capture, on every screen (5.8).
    Capture,
    /// A capture taken at once, without choosing (5.8).
    CaptureNow(CaptureNow),
    /// A recording with the last settings, or the one under way stopped
    /// (5.10).
    Record,
    /// The meeting whose reminder shows, else the one starting next within
    /// 10 min, joined (Day.6).
    Join,
    /// The magnifier a step in, turning it on; a step out, off at 1×; off
    /// (#424, `crate::magnifier`).
    MagnifierIn,
    MagnifierOut,
    MagnifierOff,
    /// The screen reader started, or stopped (#734,
    /// `crate::screen_reader`).
    ScreenReader,
    /// The actions palette, for the focused window; open, it closes
    /// (#736, `crate::actions`).
    Actions,
    /// Every MCP agent stopped, or let go on (docs/design/mcp.md): even
    /// while a window holds the shortcuts back.
    StopAgents,
    /// The screens mirrored, or extended again (#931,
    /// `crate::mirror`): at once, nothing opening.
    Mirror,
}

impl Action {
    /// The magnifier's and the screen reader's: they work on the lock
    /// screen and in the authentication dialog too.
    pub fn magnifier(self) -> bool {
        matches!(
            self,
            Self::MagnifierIn | Self::MagnifierOut | Self::MagnifierOff | Self::ScreenReader
        )
    }
}

/// What `Shift+Print` and `Alt+Print` capture at once.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CaptureNow {
    /// The whole screen under the pointer.
    Screen,
    /// The focused window.
    Window,
}

/// Modifiers and a key, as `Super+Shift+E`. The key is the one of the
/// keyboard's first Latin layout, so that a shortcut stays where it is
/// whatever layout is active.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Chord {
    pub logo: bool,
    pub shift: bool,
    pub ctrl: bool,
    pub alt: bool,
    /// Lower case for letters.
    pub key: Keysym,
}

impl Chord {
    /// No key: what an action run by a corner or a swipe is held by.
    pub const NONE: Self = Self {
        logo: false,
        shift: false,
        ctrl: false,
        alt: false,
        key: Keysym::NoSymbol,
    };

    /// As the file writes it: `Super+Ctrl+Alt+Shift+KEY`, the key by its
    /// XKB name.
    pub fn written(&self) -> String {
        let mut parts: Vec<String> = [
            (self.logo, "Super"),
            (self.ctrl, "Ctrl"),
            (self.alt, "Alt"),
            (self.shift, "Shift"),
        ]
        .iter()
        .filter(|(held, _)| *held)
        .map(|(_, name)| (*name).to_owned())
        .collect();
        parts.push(xkb::keysym_get_name(self.key));
        parts.join("+")
    }

    /// Whether this chord is what is pressed: exactly these modifiers (and
    /// `Alt` with `Super` when nested), and the key.
    pub fn matches(&self, mods: &ModifiersState, key: Keysym, nested: bool) -> bool {
        let alt = self.alt || (nested && self.logo);
        mods.logo == self.logo
            && mods.shift == self.shift
            && mods.ctrl == self.ctrl
            && mods.alt == alt
            && key == self.key
    }
}

/// A chord that does not read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParseChordError(String);

impl fmt::Display for ParseChordError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for ParseChordError {}

impl FromStr for Chord {
    type Err = ParseChordError;

    /// `Super+Shift+E`: modifiers (`Super`, `Shift`, `Ctrl`, `Alt`, in any
    /// case and order) then an XKB key name (`Return`, `E`, `F1`, `space`).
    fn from_str(text: &str) -> Result<Self, Self::Err> {
        let err = |why: &str| ParseChordError(format!("shortcut {text:?}: {why}"));
        let mut parts: Vec<&str> = text.split('+').map(str::trim).collect();
        let key = parts
            .pop()
            .filter(|k| !k.is_empty())
            .ok_or_else(|| err("no key"))?;
        let mut chord = Self {
            logo: false,
            shift: false,
            ctrl: false,
            alt: false,
            key: Keysym::NoSymbol,
        };
        for modifier in parts {
            let held = match modifier.to_ascii_lowercase().as_str() {
                "super" | "logo" | "mod4" => &mut chord.logo,
                "shift" => &mut chord.shift,
                "ctrl" | "control" => &mut chord.ctrl,
                "alt" | "mod1" => &mut chord.alt,
                _ => return Err(err(&format!("unknown modifier {modifier:?}"))),
            };
            if std::mem::replace(held, true) {
                return Err(err(&format!("{modifier} twice")));
            }
        }
        // XKB is handed a C string.
        if key.contains('\0') {
            return Err(err("not a key name"));
        }
        // Case-insensitive, letters come lower case: what a key's first
        // level gives.
        chord.key = xkb::keysym_from_name(key, xkb::KEYSYM_CASE_INSENSITIVE);
        if chord.key == Keysym::NoSymbol {
            return Err(err(&format!("unknown key {key:?}")));
        }
        Ok(chord)
    }
}

/// A screen corner or a touchpad swipe bound to an action in
/// `[shortcuts]` (issue #893), beside its keys.
#[derive(Debug, Clone, Copy)]
pub struct Bound {
    pub trigger: Trigger,
    /// Its action's key in `[shortcuts]`, as the struct's field names it
    /// (`desktop_left`).
    pub field: &'static str,
    pub action: Action,
    /// The action's line is not in the file: one of its defaults, which an
    /// older switch may take away (`hocus_config::triggers::RETIRED`).
    pub by_default: bool,
}

/// Two are the same when they bind the same: whether the file wrote the
/// line is not compared (the shipped file, uncommented, is the defaults).
impl PartialEq for Bound {
    fn eq(&self, other: &Self) -> bool {
        (self.trigger, self.field, self.action) == (other.trigger, other.field, other.action)
    }
}

impl Eq for Bound {}

/// An action's line read: its chords and its triggers.
fn bindings(text: &[String]) -> Result<(Vec<Chord>, Vec<Trigger>), String> {
    let mut chords = Vec::new();
    let mut triggers = Vec::new();
    for text in text.iter().map(|t| t.trim()).filter(|t| !t.is_empty()) {
        if Trigger::meant(text) {
            let trigger = Trigger::parse(text).ok_or_else(|| {
                format!("{text:?}: not a corner nor a swipe of three or four fingers")
            })?;
            triggers.push(trigger);
        } else {
            chords.push(text.parse::<Chord>().map_err(|e| e.to_string())?);
        }
    }
    Ok((chords, triggers))
}

/// The `[shortcuts]` section: every shortcut of the desktop, in one place,
/// with its defaults and its action. A shortcut, or a list of them; an
/// empty string or list turns an action's off. A list takes screen
/// corners and swipes too (`"corner:top-left"`, `"swipe:4:down"`): those
/// are [`Shortcuts::triggers`], in the section's order.
macro_rules! shortcuts {
    ($($field:ident: [$($default:literal),*] => $action:expr,)*) => {
        #[derive(Debug, Clone, PartialEq, Eq)]
        pub struct Shortcuts {
            $(pub $field: Vec<Chord>,)*
            /// The corners and swipes, in the section's order.
            pub triggers: Vec<Bound>,
        }

        impl Default for Shortcuts {
            fn default() -> Self {
                let mut out = Self {
                    $($field: Vec::new(),)*
                    triggers: Vec::new(),
                };
                $(
                    let texts: &[&str] = &[$($default),*];
                    let texts: Vec<String> = texts.iter().map(|t| (*t).to_owned()).collect();
                    if let Ok((chords, triggers)) = bindings(&texts) {
                        out.$field = chords;
                        out.triggers.extend(triggers.into_iter().map(|trigger| Bound {
                            trigger,
                            field: stringify!($field),
                            action: $action,
                            by_default: true,
                        }));
                    }
                )*
                out
            }
        }

        impl<'de> Deserialize<'de> for Shortcuts {
            fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
                let mut lines = BTreeMap::<String, Texts>::deserialize(deserializer)?;
                let unset = Self::default();
                let mut out = unset.clone();
                out.triggers.clear();
                $(
                    let key = stringify!($field).replace('_', "-");
                    match lines.remove(&key) {
                        Some(Texts(texts)) => {
                            let (chords, triggers) = bindings(&texts)
                                .map_err(|e| de::Error::custom(format!("shortcut {e}")))?;
                            out.$field = chords;
                            out.triggers.extend(triggers.into_iter().map(|trigger| Bound {
                                trigger,
                                field: stringify!($field),
                                action: $action,
                                by_default: false,
                            }));
                        }
                        None => out.triggers.extend(
                            unset.triggers.iter().filter(|b| b.field == stringify!($field)),
                        ),
                    }
                )*
                if let Some(key) = lines.keys().next() {
                    return Err(de::Error::custom(format!("unknown key `{key}` in [shortcuts]")));
                }
                Ok(out)
            }
        }

        impl Shortcuts {
            /// Each key of the file and its chords as the file writes
            /// them (`Super+Shift+3`), in the file's order.
            pub fn written(&self) -> Vec<(String, Vec<String>)> {
                vec![$((
                    stringify!($field).replace('_', "-"),
                    self.$field.iter().map(Chord::written).collect(),
                ),)*]
            }

            /// Every shortcut and its action, in the file's order.
            pub fn all(&self) -> Vec<(Chord, Action)> {
                let mut all = Vec::new();
                $(all.extend(self.$field.iter().map(|chord| (*chord, $action)));)*
                all
            }
        }
    };
}

shortcuts! {
    terminal: ["Super+Return"] => Action::Terminal,
    log_out: ["Super+Shift+E"] => Action::LogOut,
    lock: ["Super+L"] => Action::Lock,
    close: ["Super+Q", "Alt+F4"] => Action::Close,
    minimize: ["Super+H"] => Action::Minimize,
    snap_left: ["Super+Left"] => Action::Snap(Snap::Half(Side::Start)),
    snap_right: ["Super+Right"] => Action::Snap(Snap::Half(Side::End)),
    maximize: ["Super+Up"] => Action::Snap(Snap::Maximize),
    restore: ["Super+Down"] => Action::Snap(Snap::Restore),
    quarter_up: ["Super+Shift+Up"] => Action::Snap(Snap::QuarterTop),
    quarter_down: ["Super+Shift+Down"] => Action::Snap(Snap::QuarterBottom),
    quarter_left: ["Super+Shift+Left"] => Action::Snap(Snap::QuarterLeft),
    quarter_right: ["Super+Shift+Right"] => Action::Snap(Snap::QuarterRight),
    focus_left: [] => Action::FocusToward(-1, 0),
    focus_right: [] => Action::FocusToward(1, 0),
    focus_up: [] => Action::FocusToward(0, -1),
    focus_down: [] => Action::FocusToward(0, 1),
    switch_windows: ["Alt+Tab"] => Action::SwitchWindows { backward: false },
    switch_windows_backward: ["Alt+Shift+Tab"] => Action::SwitchWindows { backward: true },
    // Fingers going right bring the desktop on the left: the strip follows
    // them.
    desktop_left: ["Super+Ctrl+Left", "swipe:3:right"] => Action::DesktopBy(-1),
    desktop_right: ["Super+Ctrl+Right", "swipe:3:left"] => Action::DesktopBy(1),
    desktop_1: ["Super+1"] => Action::Desktop(0),
    desktop_2: ["Super+2"] => Action::Desktop(1),
    desktop_3: ["Super+3"] => Action::Desktop(2),
    desktop_4: ["Super+4"] => Action::Desktop(3),
    desktop_5: ["Super+5"] => Action::Desktop(4),
    desktop_6: ["Super+6"] => Action::Desktop(5),
    desktop_7: ["Super+7"] => Action::Desktop(6),
    desktop_8: ["Super+8"] => Action::Desktop(7),
    desktop_9: ["Super+9"] => Action::Desktop(8),
    send_to_desktop_1: ["Super+Shift+1"] => Action::SendToDesktop(0),
    send_to_desktop_2: ["Super+Shift+2"] => Action::SendToDesktop(1),
    send_to_desktop_3: ["Super+Shift+3"] => Action::SendToDesktop(2),
    send_to_desktop_4: ["Super+Shift+4"] => Action::SendToDesktop(3),
    send_to_desktop_5: ["Super+Shift+5"] => Action::SendToDesktop(4),
    send_to_desktop_6: ["Super+Shift+6"] => Action::SendToDesktop(5),
    send_to_desktop_7: ["Super+Shift+7"] => Action::SendToDesktop(6),
    send_to_desktop_8: ["Super+Shift+8"] => Action::SendToDesktop(7),
    send_to_desktop_9: ["Super+Shift+9"] => Action::SendToDesktop(8),
    take_to_desktop_1: ["Super+Ctrl+Shift+1"] => Action::TakeToDesktop(0),
    take_to_desktop_2: ["Super+Ctrl+Shift+2"] => Action::TakeToDesktop(1),
    take_to_desktop_3: ["Super+Ctrl+Shift+3"] => Action::TakeToDesktop(2),
    take_to_desktop_4: ["Super+Ctrl+Shift+4"] => Action::TakeToDesktop(3),
    take_to_desktop_5: ["Super+Ctrl+Shift+5"] => Action::TakeToDesktop(4),
    take_to_desktop_6: ["Super+Ctrl+Shift+6"] => Action::TakeToDesktop(5),
    take_to_desktop_7: ["Super+Ctrl+Shift+7"] => Action::TakeToDesktop(6),
    take_to_desktop_8: ["Super+Ctrl+Shift+8"] => Action::TakeToDesktop(7),
    take_to_desktop_9: ["Super+Ctrl+Shift+9"] => Action::TakeToDesktop(8),
    take_to_desktop_left: ["Super+Ctrl+Shift+Left"] => Action::TakeToDesktopBy(-1),
    take_to_desktop_right: ["Super+Ctrl+Shift+Right"] => Action::TakeToDesktopBy(1),
    move_to_screen_left: ["Super+Alt+Left"] => Action::MoveToScreen(-1),
    move_to_screen_right: ["Super+Alt+Right"] => Action::MoveToScreen(1),
    toggle_bar: ["Super+Shift+B"] => Action::ToggleBar,
    focus_bar: ["Super+B"] => Action::FocusBar,
    launcher: ["Super+Space", "swipe:4:up"] => Action::Launcher,
    actions: ["Super+P"] => Action::Actions,
    overview: ["Super+W", "corner:top-left", "swipe:4:down"] => Action::Overview,
    all_desktops: ["Super+Shift+W", "corner:top-right", "swipe:3:down"] => Action::AllDesktops,
    clipboard: ["Super+V"] => Action::Clipboard,
    emoji: ["Super+period"] => Action::Emoji,
    tasks: ["Super+T"] => Action::Tasks,
    volume_up: ["XF86AudioRaiseVolume"] => Action::Level(LevelKey::VolumeUp),
    volume_down: ["XF86AudioLowerVolume"] => Action::Level(LevelKey::VolumeDown),
    mute: ["XF86AudioMute"] => Action::Level(LevelKey::Mute),
    mic_mute: ["XF86AudioMicMute"] => Action::Level(LevelKey::MicMute),
    brightness_up: ["XF86MonBrightnessUp"] => Action::Level(LevelKey::BrightnessUp),
    brightness_down: ["XF86MonBrightnessDown"] => Action::Level(LevelKey::BrightnessDown),
    capture: ["Print"] => Action::Capture,
    capture_screen: ["Shift+Print"] => Action::CaptureNow(CaptureNow::Screen),
    capture_window: ["Alt+Print"] => Action::CaptureNow(CaptureNow::Window),
    record: ["Super+Shift+R"] => Action::Record,
    join: ["Super+J"] => Action::Join,
    // `plus`: Shift and the `=` key; the keypad's for keyboards where `-`
    // shares a key with a digit (`6` on AZERTY, which `Super+minus` takes).
    magnifier_in: ["Super+equal", "Super+plus", "Super+KP_Add"] => Action::MagnifierIn,
    magnifier_out: ["Super+minus", "Super+KP_Subtract"] => Action::MagnifierOut,
    magnifier_off: ["Super+Escape"] => Action::MagnifierOff,
    screen_reader: ["Super+Alt+S"] => Action::ScreenReader,
    stop_agents: ["Super+Shift+Escape"] => Action::StopAgents,
    // Last: a file that gives either key to another action keeps it.
    mirror: ["Super+Shift+P", "XF86Display"] => Action::Mirror,
}

impl Shortcuts {
    /// The action of what is pressed, if it is a shortcut, and its chord as
    /// it is held. Nested, a chord with `Super` takes `Alt` too, and
    /// Alt+Tab takes `Super`: the host keeps its own Alt+Tab. Other chords
    /// without `Super` (Alt+F4) stay as they are: the host sees them
    /// first, and those it keeps never reach the desktop.
    pub fn action(
        &self,
        mods: &ModifiersState,
        key: Keysym,
        nested: bool,
    ) -> Option<(Action, Chord)> {
        // Nested, `Super` is already `Alt+Super`: the default
        // `Super+Alt+←/→` would be `Super+←/→`'s, so the screens have no
        // default there; one set in the file is the user's.
        let unset = Self::default();
        self.all().into_iter().find_map(|(mut chord, action)| {
            if nested && matches!(action, Action::SwitchWindows { .. }) && chord.alt {
                chord.logo = true;
            }
            if nested
                && matches!(action, Action::MoveToScreen(_))
                && unset
                    .move_to_screen_left
                    .iter()
                    .chain(&unset.move_to_screen_right)
                    .any(|c| *c == chord)
            {
                return None;
            }
            chord.matches(mods, key, nested).then_some((action, chord))
        })
    }
}

/// An action's line: one text, `"Super+Q"`, or several, `["Super+Q",
/// "Alt+F4"]`; an empty string or list for none.
struct Texts(Vec<String>);

impl<'de> Deserialize<'de> for Texts {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct Visit;

        impl<'de> Visitor<'de> for Visit {
            type Value = Texts;

            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("a shortcut, as \"Super+Q\", or a list of them")
            }

            fn visit_str<E: de::Error>(self, text: &str) -> Result<Self::Value, E> {
                Ok(Texts(vec![text.to_owned()]))
            }

            fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Self::Value, A::Error> {
                let mut texts = Vec::new();
                while let Some(text) = seq.next_element::<String>()? {
                    texts.push(text);
                }
                Ok(Texts(texts))
            }
        }

        deserializer.deserialize_any(Visit)
    }
}

impl crate::Config {
    /// Whether an older switch that took default triggers away is off
    /// (`[touchpad] swipe-desktops = false`).
    fn switch_off(&self, switch: [&str; 2]) -> bool {
        match switch {
            ["touchpad", "swipe-desktops"] => !self.touchpad.swipe_desktops,
            ["touchpad", "swipe-launcher"] => !self.touchpad.swipe_launcher,
            ["overview", "hot-corner"] => !self.overview.hot_corner,
            _ => false,
        }
    }

    /// What `trigger` runs: the first action whose line the file writes
    /// that names it, else the first one by default, unless an older
    /// switch took that default away. A default gives way to a line the
    /// file writes (#944: `corner:top-right` given to another action
    /// stays there).
    pub fn trigger_action(&self, trigger: Trigger) -> Option<Action> {
        let named = |b: &&Bound| {
            b.trigger == trigger
                && !(b.by_default
                    && hocus_config::triggers::retired(&b.field.replace('_', "-"), trigger, |s| {
                        self.switch_off(s)
                    }))
        };
        let triggers = &self.shortcuts.triggers;
        triggers
            .iter()
            .filter(|b| !b.by_default)
            .find(named)
            .or_else(|| triggers.iter().find(named))
            .map(|b| b.action)
    }

    /// Whether some action takes a swipe of `fingers`.
    pub fn swipes_of(&self, fingers: u32) -> bool {
        hocus_config::triggers::Toward::ALL
            .into_iter()
            .any(|toward| {
                u8::try_from(fingers).is_ok_and(|fingers| {
                    self.trigger_action(Trigger::Swipe { fingers, toward })
                        .is_some()
                })
            })
    }
}

/// Why the compositor is ending.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ending {
    /// The user logged out.
    LoggedOut,
    /// logind restarts the machine (7.4).
    Restarted,
    /// logind powers it off (7.4).
    PoweredOff,
    /// SIGTERM or SIGINT.
    Signalled,
}

impl State {
    /// Runs `action`, from its shortcut `chord` as it is held (as
    /// [`Shortcuts::action`] gives it).
    pub fn run_action(&mut self, action: Action, chord: Chord) {
        // Held level keys repeat at the keyboard's rate: not worth a line.
        if matches!(action, Action::Level(_)) {
            tracing::debug!(?action, "shortcut");
        } else {
            tracing::info!(?action, "shortcut");
        }
        match action {
            Action::Terminal => {
                // The window it opens takes the focus (§4).
                self.arrivals.spawned_at = Some(self.now());
                self.opening("the terminal's shortcut");
                let env = programs::Env::of(self).with_activation(self.activation_token());
                programs::spawn_terminal(self.config.programs.terminal.clone(), env);
            }
            Action::LogOut => self.leave_shortcut(),
            Action::Lock => self.lock_now(),
            Action::Close => self.close_focused(),
            Action::Minimize => {
                if let Some(id) = self.model.focused() {
                    self.minimize(id);
                }
            }
            Action::Snap(snap) => self.keyboard_snap(snap),
            Action::FocusToward(dx, dy) => self.focus_toward(dx, dy),
            Action::SwitchWindows { backward } => {
                let hold = crate::switcher::Hold {
                    alt: chord.alt,
                    logo: chord.logo,
                    ctrl: chord.ctrl,
                };
                self.open_switcher(backward, hold, chord.key);
            }
            Action::DesktopBy(delta) => self.switch_desktop_by(delta),
            Action::Desktop(to) => self.switch_desktop_to(to),
            Action::SendToDesktop(to) => self.send_to_desktop(to, false),
            Action::TakeToDesktop(to) => self.send_to_desktop(to, true),
            Action::TakeToDesktopBy(delta) => self.take_to_desktop_by(delta),
            Action::MoveToScreen(toward) => self.move_to_screen(toward),
            Action::ToggleBar => {
                if let Some(output) = self.output_under_pointer() {
                    self.toggle_bar(&output.name());
                }
            }
            Action::FocusBar => self.focus_bar(),
            Action::Level(key) => self.level_key(key),
            Action::Launcher => self.toggle_launcher(),
            Action::Overview => self.toggle_overview(),
            Action::AllDesktops => self.toggle_all_desktops(),
            Action::Clipboard => self.toggle_clipboard(),
            Action::Emoji => self.toggle_emoji(),
            Action::Tasks => self.toggle_tasks(),
            Action::Capture => self.open_capture(),
            Action::CaptureNow(what) => self.capture_now(what),
            Action::Record => self.record_shortcut(),
            Action::Join => self.join_shortcut(),
            Action::MagnifierIn => self.magnifier_step(true),
            Action::MagnifierOut => self.magnifier_step(false),
            Action::MagnifierOff => self.magnifier_off(),
            Action::ScreenReader => self.toggle_screen_reader(),
            Action::Actions => self.toggle_actions(),
            Action::StopAgents => self.mcp_toggle_stop(),
            Action::Mirror => self.mirror_toggle(),
        }
    }

    /// Stops the loop: the compositor ends, and with it the session.
    pub fn end(&mut self, why: Ending) {
        self.ending = Some(why);
        self.loop_signal.stop();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use hocus_config::triggers::{Corner, Toward};

    fn mods(logo: bool, shift: bool, ctrl: bool, alt: bool) -> ModifiersState {
        ModifiersState {
            logo,
            shift,
            ctrl,
            alt,
            ..ModifiersState::default()
        }
    }

    #[test]
    fn a_chord_reads_in_any_case_and_order() -> anyhow::Result<()> {
        let chord: Chord = "shift+SUPER+e".parse()?;
        assert_eq!(chord, "Super+Shift+E".parse()?);
        assert!(chord.logo && chord.shift && !chord.ctrl && !chord.alt);
        assert_eq!(chord.key, Keysym::e);
        assert_eq!("Ctrl+Alt+return".parse::<Chord>()?.key, Keysym::Return);
        assert_eq!("F11".parse::<Chord>()?.key, Keysym::F11);
        for bad in [
            "",
            "Super+",
            "Hyper+E",
            "Super+Super+E",
            "Super+NoSuchKey",
            "Super+\0",
        ] {
            assert!(bad.parse::<Chord>().is_err(), "{bad:?}");
        }
        Ok(())
    }

    #[test]
    fn a_chord_needs_exactly_its_modifiers() -> anyhow::Result<()> {
        let chord: Chord = "Super+Shift+E".parse()?;
        assert!(chord.matches(&mods(true, true, false, false), Keysym::e, false));
        assert!(!chord.matches(&mods(true, false, false, false), Keysym::e, false));
        assert!(!chord.matches(&mods(true, true, true, false), Keysym::e, false));
        assert!(!chord.matches(&mods(true, true, false, false), Keysym::r, false));
        Ok(())
    }

    #[test]
    fn nested_super_is_alt_super() -> anyhow::Result<()> {
        let chord: Chord = "Super+Return".parse()?;
        assert!(!chord.matches(&mods(true, false, false, false), Keysym::Return, true));
        assert!(chord.matches(&mods(true, false, false, true), Keysym::Return, true));
        assert!(!chord.matches(&mods(true, false, false, true), Keysym::Return, false));
        // Without Super, nested changes nothing.
        let plain: Chord = "Ctrl+Alt+T".parse()?;
        assert!(plain.matches(&mods(false, false, true, true), Keysym::t, true));
        Ok(())
    }

    #[test]
    fn the_default_shortcuts() {
        let shortcuts = Shortcuts::default();
        let action = |m, k| shortcuts.action(&m, k, false).map(|(a, _)| a);
        assert_eq!(
            action(mods(true, false, false, false), Keysym::Return),
            Some(Action::Terminal)
        );
        assert_eq!(
            action(mods(true, true, false, false), Keysym::e),
            Some(Action::LogOut)
        );
        assert_eq!(action(mods(true, false, false, false), Keysym::e), None);
        assert_eq!(
            action(mods(true, false, false, false), Keysym::l),
            Some(Action::Lock)
        );
        assert_eq!(
            action(mods(false, false, false, false), Keysym::Return),
            None
        );
        // Super+Ctrl+arrows switch desktops; focusing by side has no
        // default (the maintainer's decision on #323).
        assert_eq!(
            action(mods(true, false, true, false), Keysym::Right),
            Some(Action::DesktopBy(1))
        );
        assert_eq!(shortcuts.focus_left, []);
        assert_eq!(
            action(mods(true, true, false, false), Keysym::_3),
            Some(Action::SendToDesktop(2))
        );
        assert_eq!(
            action(mods(true, true, true, false), Keysym::_2),
            Some(Action::TakeToDesktop(1))
        );
        assert_eq!(
            action(mods(true, true, true, false), Keysym::Left),
            Some(Action::TakeToDesktopBy(-1))
        );
        assert_eq!(
            action(mods(false, false, false, true), Keysym::Tab),
            Some(Action::SwitchWindows { backward: false })
        );
        assert_eq!(
            action(mods(false, true, false, true), Keysym::Tab),
            Some(Action::SwitchWindows { backward: true })
        );
        // The launcher's (#365, #391).
        assert_eq!(
            action(mods(true, false, false, false), Keysym::space),
            Some(Action::Launcher)
        );
        // Close has two: Super+Q and Alt+F4.
        assert_eq!(
            action(mods(true, false, false, false), Keysym::q),
            Some(Action::Close)
        );
        assert_eq!(
            action(mods(false, false, false, true), Keysym::F4),
            Some(Action::Close)
        );
        assert_eq!(action(mods(false, false, false, false), Keysym::F4), None);
        // Nested, Alt+Tab is the host's: Alt+Super+Tab is the desktop's,
        // and the switcher is held as it was pressed.
        let nested = |m, k| shortcuts.action(&m, k, true);
        assert_eq!(nested(mods(false, false, false, true), Keysym::Tab), None);
        let switch = nested(mods(true, false, false, true), Keysym::Tab);
        assert_eq!(
            switch.map(|(a, held)| (a, held.alt && held.logo)),
            Some((Action::SwitchWindows { backward: false }, true))
        );
        // Super+Q is Alt+Super+Q; Alt+F4, without Super, stays as it is:
        // the host sees it first.
        assert_eq!(
            nested(mods(true, false, false, true), Keysym::q).map(|(a, _)| a),
            Some(Action::Close)
        );
        assert_eq!(nested(mods(true, false, false, false), Keysym::q), None);
        assert_eq!(
            nested(mods(false, false, false, true), Keysym::F4).map(|(a, _)| a),
            Some(Action::Close)
        );
        // Super+Alt+arrows send the focused window to the screen beside
        // (8.4); nested, they are Super+arrows': no default there, one set
        // in the file is taken.
        assert_eq!(
            action(mods(true, false, false, true), Keysym::Right),
            Some(Action::MoveToScreen(1))
        );
        assert_eq!(
            action(mods(true, false, false, true), Keysym::Left),
            Some(Action::MoveToScreen(-1))
        );
        assert_eq!(
            nested(mods(true, false, false, true), Keysym::Left).map(|(a, _)| a),
            Some(Action::Snap(Snap::Half(Side::Start)))
        );
        let set = Shortcuts {
            move_to_screen_right: vec!["Ctrl+Alt+Right".parse().expect("a chord")],
            ..Shortcuts::default()
        };
        assert_eq!(
            set.action(&mods(false, false, true, true), Keysym::Right, true)
                .map(|(a, _)| a),
            Some(Action::MoveToScreen(1))
        );
        // The level keys, alone, nested or not.
        let none = mods(false, false, false, false);
        for (key, level) in [
            (Keysym::XF86_AudioRaiseVolume, LevelKey::VolumeUp),
            (Keysym::XF86_AudioLowerVolume, LevelKey::VolumeDown),
            (Keysym::XF86_AudioMute, LevelKey::Mute),
            (Keysym::XF86_AudioMicMute, LevelKey::MicMute),
            (Keysym::XF86_MonBrightnessUp, LevelKey::BrightnessUp),
            (Keysym::XF86_MonBrightnessDown, LevelKey::BrightnessDown),
        ] {
            assert_eq!(action(none, key), Some(Action::Level(level)));
            assert_eq!(
                nested(none, key).map(|(a, _)| a),
                Some(Action::Level(level))
            );
        }
        assert_eq!(
            action(mods(true, false, false, false), Keysym::XF86_AudioMute),
            None
        );
        // The magnifier's (#424): `=`, `plus` (Shift held, as the key
        // types it), the keypad's, `-`, Escape.
        let logo = mods(true, false, false, false);
        for key in [Keysym::equal, Keysym::plus, Keysym::KP_Add] {
            assert_eq!(action(logo, key), Some(Action::MagnifierIn), "{key:?}");
        }
        for key in [Keysym::minus, Keysym::KP_Subtract] {
            assert_eq!(action(logo, key), Some(Action::MagnifierOut), "{key:?}");
        }
        assert_eq!(action(logo, Keysym::Escape), Some(Action::MagnifierOff));
        assert_eq!(action(none, Keysym::Escape), None);
        assert!(Action::MagnifierOut.magnifier() && !Action::Desktop(5).magnifier());
        // The screen reader's (#734), on the lock screen too.
        let logo_alt = mods(true, false, false, true);
        assert_eq!(action(logo_alt, Keysym::s), Some(Action::ScreenReader));
        assert!(Action::ScreenReader.magnifier());
    }

    #[test]
    fn print_captures_and_with_shift_or_alt_at_once() {
        let shortcuts = Shortcuts::default();
        let action = |m, nested| shortcuts.action(&m, Keysym::Print, nested).map(|(a, _)| a);
        for nested in [false, true] {
            assert_eq!(
                action(mods(false, false, false, false), nested),
                Some(Action::Capture)
            );
            assert_eq!(
                action(mods(false, true, false, false), nested),
                Some(Action::CaptureNow(CaptureNow::Screen))
            );
            assert_eq!(
                action(mods(false, false, false, true), nested),
                Some(Action::CaptureNow(CaptureNow::Window))
            );
        }
        assert_eq!(action(mods(true, false, false, false), false), None);
    }

    fn swipe(fingers: u8, toward: Toward) -> Trigger {
        Trigger::Swipe { fingers, toward }
    }

    #[test]
    fn corners_and_swipes_are_read_beside_the_keys() -> anyhow::Result<()> {
        let unset = crate::Config::default();
        assert_eq!(
            unset.trigger_action(Trigger::Corner(Corner::TopLeft)),
            Some(Action::Overview)
        );
        assert_eq!(
            unset.trigger_action(swipe(3, Toward::Left)),
            Some(Action::DesktopBy(1))
        );
        assert_eq!(
            unset.trigger_action(swipe(3, Toward::Right)),
            Some(Action::DesktopBy(-1))
        );
        assert_eq!(
            unset.trigger_action(swipe(4, Toward::Up)),
            Some(Action::Launcher)
        );
        assert_eq!(
            unset.trigger_action(swipe(4, Toward::Down)),
            Some(Action::Overview)
        );
        assert_eq!(unset.trigger_action(swipe(3, Toward::Up)), None);
        // Every desktop (#944): the top-right corner, three fingers down.
        assert_eq!(
            unset.trigger_action(Trigger::Corner(Corner::TopRight)),
            Some(Action::AllDesktops)
        );
        assert_eq!(
            unset.trigger_action(swipe(3, Toward::Down)),
            Some(Action::AllDesktops)
        );
        assert_eq!(unset.shortcuts.overview, ["Super+W".parse()?]);
        assert_eq!(unset.shortcuts.all_desktops, ["Super+Shift+W".parse()?]);
        // A line written: its own triggers, the others' defaults kept.
        let set: crate::Config = toml::from_str(
            "[shortcuts]\noverview = [\"Super+W\", \"corner:bottom-right\"]\n\
             lock = [\"Super+L\", \"swipe:3:up\"]\n",
        )?;
        assert_eq!(set.shortcuts.overview, ["Super+W".parse()?]);
        assert_eq!(set.shortcuts.lock, ["Super+L".parse()?]);
        let action = |t| set.trigger_action(t);
        assert_eq!(
            action(Trigger::Corner(Corner::BottomRight)),
            Some(Action::Overview)
        );
        assert_eq!(action(Trigger::Corner(Corner::TopLeft)), None);
        assert_eq!(action(swipe(4, Toward::Down)), None);
        assert_eq!(action(swipe(3, Toward::Up)), Some(Action::Lock));
        assert_eq!(action(swipe(4, Toward::Up)), Some(Action::Launcher));
        // Two actions naming one: the first in the section's order.
        let twice: crate::Config =
            toml::from_str("[shortcuts]\nclose = \"swipe:3:down\"\nlock = \"swipe:3:down\"\n")?;
        assert_eq!(
            twice.trigger_action(swipe(3, Toward::Down)),
            Some(Action::Lock)
        );
        // A default gives way to a line the file writes, whatever their
        // order (#944).
        let given: crate::Config = toml::from_str(
            "[shortcuts]\ncapture = [\"Print\", \"corner:top-right\"]\n\
             close = [\"Super+Q\", \"swipe:3:down\"]\n",
        )?;
        assert_eq!(
            given.trigger_action(Trigger::Corner(Corner::TopRight)),
            Some(Action::Capture)
        );
        assert_eq!(
            given.trigger_action(swipe(3, Toward::Down)),
            Some(Action::Close)
        );
        for bad in [
            "close = \"swipe:5:left\"",
            "close = [\"Super+Q\", \"corner:middle\"]",
            "close = \"swipe:3\"",
        ] {
            assert!(toml::from_str::<Shortcuts>(bad).is_err(), "{bad}");
        }
        Ok(())
    }

    #[test]
    fn the_older_switches_take_their_defaults_away() -> anyhow::Result<()> {
        let read = |text: &str| toml::from_str::<crate::Config>(text);
        let off = read("[touchpad]\nswipe-desktops = false\n")?;
        assert_eq!(off.trigger_action(swipe(3, Toward::Left)), None);
        assert_eq!(off.trigger_action(swipe(3, Toward::Right)), None);
        assert_eq!(off.trigger_action(swipe(3, Toward::Down)), None);
        assert!(!off.swipes_of(3) && off.swipes_of(4));
        let off = read("[touchpad]\nswipe-launcher = false\n")?;
        assert_eq!(off.trigger_action(swipe(4, Toward::Up)), None);
        assert_eq!(off.trigger_action(swipe(4, Toward::Down)), None);
        assert_eq!(
            off.trigger_action(Trigger::Corner(Corner::TopLeft)),
            Some(Action::Overview)
        );
        let off = read("[overview]\nhot-corner = false\n")?;
        assert_eq!(off.trigger_action(Trigger::Corner(Corner::TopLeft)), None);
        assert_eq!(
            off.trigger_action(swipe(4, Toward::Down)),
            Some(Action::Overview)
        );
        // The action's line written: the file's, whatever the switch.
        let mine = read(
            "[overview]\nhot-corner = false\n\n[shortcuts]\noverview = [\"corner:top-left\"]\n",
        )?;
        assert_eq!(
            mine.trigger_action(Trigger::Corner(Corner::TopLeft)),
            Some(Action::Overview)
        );
        Ok(())
    }

    #[test]
    fn a_shortcut_or_a_list_of_them() -> anyhow::Result<()> {
        let read = |text: &str| toml::from_str::<Shortcuts>(text);
        let both = read("close = [\"Super+Q\", \"Alt+F4\"]\n")?;
        assert_eq!(both.close, ["Super+Q".parse()?, "Alt+F4".parse()?]);
        assert_eq!(read("close = \"Ctrl+W\"\n")?.close, ["Ctrl+W".parse()?]);
        assert_eq!(read("close = \"\"\n")?.close, []);
        assert_eq!(read("close = []\n")?.close, []);
        // Super+Q off, Alt+F4 kept.
        let one = read("close = [\"Alt+F4\"]\n")?;
        let close = |m, k| one.action(&m, k, false).map(|(a, _)| a);
        assert_eq!(close(mods(true, false, false, false), Keysym::q), None);
        assert_eq!(
            close(mods(false, false, false, true), Keysym::F4),
            Some(Action::Close)
        );
        for bad in [
            "close = [\"Super+Q\", \"Hyper+Q\"]",
            "close = 4",
            "close = [4]",
            "closes = \"Alt+F4\"",
        ] {
            assert!(read(bad).is_err(), "{bad}");
        }
        Ok(())
    }
}
