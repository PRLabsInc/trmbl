use std::os::raw::c_int;

extern "C" {
    fn oh_login_state() -> c_int;
    fn oh_login_set(on: c_int) -> c_int;
    fn oh_login_launched() -> c_int;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    Unavailable,
    Off,
    On,
    NeedsApproval,
}

impl State {
    fn from_code(code: c_int) -> Self {
        match code {
            0 => State::Off,
            1 => State::On,
            2 => State::NeedsApproval,
            _ => State::Unavailable,
        }
    }

    pub fn text(self) -> &'static str {
        match self {
            State::On => "On. trmbl starts when you log in and keeps counting from the menu bar, with no window.",
            State::Off => "Off. trmbl counts from the moment you open it until you quit it. Closing the window does not stop it.",
            State::NeedsApproval => "Waiting for you. Allow trmbl under System Settings, General, Login Items.",
            State::Unavailable => "Only the installed app can start at login. This copy is not one.",
        }
    }
}

pub fn state() -> State {
    State::from_code(unsafe { oh_login_state() })
}

pub fn set(on: bool) -> bool {
    unsafe { oh_login_set(on as c_int) == 1 }
}

pub fn launched_at_login() -> bool {
    unsafe { oh_login_launched() == 1 }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_copy_that_is_not_an_installed_app_never_registers() {
        assert_eq!(state(), State::Unavailable);
        assert!(!set(true));
        assert_eq!(state(), State::Unavailable);
        assert!(!launched_at_login());
    }

    #[test]
    fn every_state_reads_from_its_code_and_explains_itself() {
        assert_eq!([0, 1, 2, -1, 9].map(State::from_code), [State::Off, State::On, State::NeedsApproval, State::Unavailable, State::Unavailable]);
        for s in [State::Off, State::On, State::NeedsApproval, State::Unavailable] {
            assert!(s.text().ends_with('.'));
        }
    }
}
