// A tray press can span a focus change. Only the release commits the action.
// The icon uses the legacy callback format. Use WM_LBUTTONUP for mouse
// input and NIN_KEYSELECT for keyboard input. NIN_SELECT is not a second
// press, even if painting the window delayed processing the message.
pub const BUTTON_UP: isize = 0x0202;
#[cfg(test)]
pub const SELECT: isize = 0x0400;
pub const KEY_SELECT: isize = 0x0401;

#[derive(Debug, PartialEq, Eq)]
pub enum Action {
    Open,
    Hide,
    Ignore,
}

#[derive(Default)]
pub struct Gesture {
    pressed_open: bool,
    dismissed_by_shell: bool,
}

impl Gesture {
    pub fn shell_dismissed(&mut self) {
        self.dismissed_by_shell = true;
    }
    pub fn waiting(&self) -> bool {
        self.dismissed_by_shell
    }
    pub fn leave_shell(&mut self) {
        self.dismissed_by_shell = false;
    }
    pub fn down(&mut self, visible: bool) {
        self.pressed_open = visible || self.dismissed_by_shell;
    }
    pub fn activate(&mut self, visible: bool, message: isize) -> Action {
        let keyboard = match message {
            BUTTON_UP => false,
            KEY_SELECT => true,
            _ => return Action::Ignore,
        };
        let dismissed = self.dismissed_by_shell || (!keyboard && self.pressed_open);
        self.dismissed_by_shell = false;
        self.pressed_open = false;
        if visible {
            Action::Hide
        } else if dismissed {
            Action::Ignore
        } else {
            Action::Open
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ordinary_and_rapid_taps_alternate_even_with_selection_echoes() {
        let mut g = Gesture::default();
        for visible in [false, true, false, true] {
            g.down(visible);
            assert_eq!(
                g.activate(visible, BUTTON_UP),
                if visible { Action::Hide } else { Action::Open }
            );
            assert_eq!(g.activate(!visible, SELECT), Action::Ignore);
        }
    }
    #[test]
    fn overflow_or_taskbar_dismissal_before_down_consumes_one_click() {
        let mut g = Gesture::default();
        g.shell_dismissed();
        g.down(false);
        g.leave_shell();
        assert_eq!(g.activate(false, BUTTON_UP), Action::Ignore);
        g.down(false);
        assert_eq!(g.activate(false, BUTTON_UP), Action::Open);
    }
    #[test]
    fn abandoned_tray_interaction_does_not_block_next_open() {
        let mut g = Gesture::default();
        g.shell_dismissed();
        g.leave_shell();
        g.down(false);
        assert_eq!(g.activate(false, BUTTON_UP), Action::Open);
    }
    #[test]
    fn dismissal_between_down_and_up_does_not_reopen() {
        let mut g = Gesture::default();
        g.down(true);
        assert_eq!(g.activate(false, BUTTON_UP), Action::Ignore);
    }
    #[test]
    fn keyboard_activation_does_not_require_mouse_down() {
        let mut g = Gesture::default();
        assert_eq!(g.activate(false, KEY_SELECT), Action::Open);
        assert_eq!(g.activate(true, KEY_SELECT), Action::Hide);
    }
}
