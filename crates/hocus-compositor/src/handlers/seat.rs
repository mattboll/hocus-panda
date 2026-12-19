//! The seats' globals, and who sees which (#1053).
//!
//! Every client sees every seat, the user's (`seat0`) and each agent's,
//! but a program that handles one seat only. gamescope binds every
//! `wl_seat` it is shown into the same place and takes the pointer and
//! keyboard of the last one: an agent's, made before it starts, so the
//! user's input never reached the game. Such a program, known by its
//! executable as it connects ([`crate::state::ClientState::of`]), is
//! shown the user's seat alone.
//!
//! smithay's `delegate_seat!` gives no say over who sees a seat's global,
//! so the seat's protocol is delegated here piece by piece: every request
//! and binding goes to smithay's `SeatState` as before, and only the
//! global's visibility is the compositor's.

use std::{fmt, path::Path};

use smithay::{
    input::SeatState,
    reexports::wayland_server::{
        Client, DataInit, DisplayHandle, GlobalDispatch, New, delegate_dispatch,
        protocol::{
            wl_keyboard::WlKeyboard, wl_pointer::WlPointer, wl_seat::WlSeat, wl_touch::WlTouch,
        },
    },
    wayland::seat::{
        KeyboardUserData, PointerUserData, SeatGlobalData, SeatUserData, TouchUserData,
    },
};

use crate::{State, mcp::seat::AGENT_SEAT, state::ClientState};

/// The programs, by their executable's file name, that handle one seat
/// only, and take the last one shown.
const ONE_SEAT: &[&str] = &["gamescope"];

/// Whether the program `exe` (as `/proc/PID/exe` names it) handles one
/// seat only. One deleted since it started reads `… (deleted)`, and is
/// not: it is matched by name, wherever it is installed
/// (`/usr/games/gamescope` for Debian's, `/usr/bin` elsewhere).
pub fn handles_one_seat(exe: &Path) -> bool {
    exe.file_name()
        .and_then(|name| name.to_str())
        .is_some_and(|name| ONE_SEAT.contains(&name))
}

delegate_dispatch!(State: [WlSeat: SeatUserData<State>] => SeatState<State>);
delegate_dispatch!(State: [WlPointer: PointerUserData<State>] => SeatState<State>);
delegate_dispatch!(State: [WlKeyboard: KeyboardUserData<State>] => SeatState<State>);
delegate_dispatch!(State: [WlTouch: TouchUserData<State>] => SeatState<State>);

impl GlobalDispatch<WlSeat, SeatGlobalData<State>> for State {
    fn bind(
        state: &mut Self,
        dh: &DisplayHandle,
        client: &Client,
        resource: New<WlSeat>,
        global_data: &SeatGlobalData<State>,
        data_init: &mut DataInit<'_, Self>,
    ) {
        <SeatState<State> as GlobalDispatch<WlSeat, SeatGlobalData<State>, State>>::bind(
            state,
            dh,
            client,
            resource,
            global_data,
            data_init,
        );
    }

    fn can_view(client: Client, global_data: &SeatGlobalData<State>) -> bool {
        let one_seat = client.get_data::<ClientState>().is_some_and(|c| c.one_seat);
        !one_seat || !is_agents(global_data)
    }
}

/// Whether the seat of `global_data` is an agent's.
///
/// FRAGILE: smithay 0.7 keeps the seat behind the global's data private,
/// its name included; its `Debug` is the only way in
/// (`SeatGlobalData { arc: SeatRc { name: "agent-…", …`). Only the head
/// is written, the rest of the seat (its locked state) never formatted,
/// and only for a client that handles one seat. Should smithay write it
/// otherwise, no seat reads as an agent's and gamescope sees them all
/// again, as before #1053: `gamescope::` tests fail then. Replace this
/// with a public accessor once smithay has one.
fn is_agents(global_data: &SeatGlobalData<State>) -> bool {
    is_agents_debug(global_data)
}

/// Whether `seat`'s `Debug` names a seat whose name starts with
/// [`AGENT_SEAT`]; generic so the reading is tested alone.
fn is_agents_debug(seat: &impl fmt::Debug) -> bool {
    /// The `Debug` text's head, cut once it is long enough to hold the
    /// seat's name's start.
    struct Head(String);

    /// The head kept: wrappers' names, `name: "`, the prefix.
    const HEAD: usize = 128;

    impl fmt::Write for Head {
        fn write_str(&mut self, s: &str) -> fmt::Result {
            let room = HEAD.saturating_sub(self.0.len());
            let cut = s.floor_char_boundary(room.min(s.len()));
            self.0.push_str(&s[..cut]);
            if self.0.len() >= HEAD {
                // Stops the formatting: the rest is never written.
                Err(fmt::Error)
            } else {
                Ok(())
            }
        }
    }

    let mut head = Head(String::with_capacity(HEAD));
    // Cut short on purpose: the error is the writer's own.
    let _ = fmt::write(&mut head, format_args!("{seat:?}"));
    let Some(at) = head.0.find("name: \"") else {
        return false;
    };
    head.0
        .get(at + "name: \"".len()..)
        .is_some_and(|name| name.starts_with(AGENT_SEAT))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gamescope_handles_one_seat_wherever_installed() {
        assert!(handles_one_seat(Path::new("/usr/games/gamescope")));
        assert!(handles_one_seat(Path::new("/usr/bin/gamescope")));
        assert!(!handles_one_seat(Path::new(
            "/usr/games/gamescope (deleted)"
        )));
        assert!(!handles_one_seat(Path::new("/usr/bin/gamescope-session")));
        assert!(!handles_one_seat(Path::new("/usr/bin/firefox")));
        assert!(!handles_one_seat(Path::new("/")));
    }

    #[derive(Debug)]
    #[allow(dead_code)]
    struct Rc {
        name: String,
        inner: Vec<u8>,
    }

    #[derive(Debug)]
    #[allow(dead_code)]
    struct Global {
        arc: Rc,
    }

    fn global(name: &str, inner: usize) -> Global {
        Global {
            arc: Rc {
                name: name.to_owned(),
                inner: vec![0; inner],
            },
        }
    }

    #[test]
    fn an_agents_seat_is_read_by_its_name_alone() {
        assert!(is_agents_debug(&global("agent-Claude", 0)));
        // A long state after the name is cut, not formatted.
        assert!(is_agents_debug(&global("agent-Claude-2", 10_000)));
        assert!(!is_agents_debug(&global("seat0", 10_000)));
        assert!(!is_agents_debug(&"no name here"));
    }
}
