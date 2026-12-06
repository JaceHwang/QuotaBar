//! Pure detail-card hover/pin/lock interaction state machine and tray click gate.

use serde::{Deserialize, Serialize};

/// Pure interaction state controlling whether the quota detail popover is shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[allow(clippy::struct_excessive_bools)]
pub struct QuotaDetailInteractionState {
    is_pinned: bool,
    is_locked_open: bool,
    is_pointer_inside: bool,
    suppress_hover_until_exit: bool,
}

impl QuotaDetailInteractionState {
    /// Creates an initial hidden interaction state.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            is_pinned: false,
            is_locked_open: false,
            is_pointer_inside: false,
            suppress_hover_until_exit: false,
        }
    }

    /// Returns whether the detail popover is currently pinned via click.
    #[must_use]
    pub const fn is_pinned(&self) -> bool {
        self.is_pinned
    }

    /// Returns whether the detail popover is explicitly locked open.
    #[must_use]
    pub const fn is_locked_open(&self) -> bool {
        self.is_locked_open
    }

    /// Returns whether the detail popover should currently be visible.
    #[must_use]
    pub const fn should_show_detail(&self) -> bool {
        self.is_locked_open
            || self.is_pinned
            || (self.is_pointer_inside && !self.suppress_hover_until_exit)
    }

    /// Updates pointer hover state; exiting clears post-unpin hover suppression.
    pub const fn update_pointer_inside(&mut self, inside: bool) {
        if !inside {
            self.suppress_hover_until_exit = false;
        }
        self.is_pointer_inside = inside;
    }

    /// Toggles pinned state in response to clicking the indicator or floating badge.
    pub const fn toggle_pinned(&mut self, pointer_inside: bool) {
        self.is_pointer_inside = pointer_inside;
        if self.is_pinned {
            self.is_pinned = false;
            self.suppress_hover_until_exit = pointer_inside;
        } else {
            self.is_pinned = true;
            self.suppress_hover_until_exit = false;
        }
    }

    /// Toggles locked-open state in response to the header lock button.
    pub const fn toggle_locked_open(&mut self, pointer_inside: bool) {
        self.is_pointer_inside = pointer_inside;
        if self.is_locked_open {
            self.is_locked_open = false;
        } else {
            self.is_locked_open = true;
            self.is_pinned = false;
        }
        self.suppress_hover_until_exit = false;
    }

    /// Dismisses a pinned or hovered detail popover on outside click (preserving locked-open).
    pub const fn dismiss_for_outside_interaction(&mut self) {
        self.is_pinned = false;
        self.is_pointer_inside = false;
        self.suppress_hover_until_exit = false;
    }

    /// Dismisses detail popover (including locked-open) when opening a context menu.
    pub const fn dismiss_for_context_menu(&mut self) {
        self.is_pinned = false;
        self.is_locked_open = false;
        self.is_pointer_inside = true;
        self.suppress_hover_until_exit = true;
    }

    /// Resets all interaction flags to initial defaults.
    pub const fn reset(&mut self) {
        *self = Self::new();
    }
}

/// Unifies a global mouse-down dismissal with the subsequent native tray click.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct TrayClickGate {
    dismissed: bool,
}

impl TrayClickGate {
    /// Creates a new click gate.
    #[must_use]
    pub const fn new() -> Self {
        Self { dismissed: false }
    }

    /// Starts a new mouse-down cycle.
    pub const fn begin_mouse_down(&mut self) {
        self.dismissed = false;
    }

    /// Records that the current mouse-down dismissed an open popover.
    pub const fn outside_dismissed(&mut self) {
        self.dismissed = true;
    }

    /// Returns true if the tray click belongs to the same press that dismissed the popover,
    /// resetting the flag.
    pub const fn suppress_tray_click(&mut self) -> bool {
        let same_press = self.dismissed;
        self.dismissed = false;
        same_press
    }
}

#[cfg(test)]
mod tests {
    use super::{QuotaDetailInteractionState, TrayClickGate};

    #[test]
    fn hover_pin_lock_and_context_menu_transitions() {
        let mut state = QuotaDetailInteractionState::new();
        assert!(!state.should_show_detail());

        state.update_pointer_inside(true);
        assert!(state.should_show_detail());

        state.toggle_pinned(true);
        assert!(state.is_pinned());
        assert!(state.should_show_detail());

        // Unpinning while pointer is inside suppresses hover until exit.
        state.toggle_pinned(true);
        assert!(!state.is_pinned());
        assert!(!state.should_show_detail());

        state.update_pointer_inside(false);
        state.update_pointer_inside(true);
        assert!(state.should_show_detail());

        state.toggle_locked_open(true);
        assert!(state.is_locked_open());
        state.dismiss_for_outside_interaction();
        assert!(state.should_show_detail());

        state.dismiss_for_context_menu();
        assert!(!state.is_locked_open());
        assert!(!state.should_show_detail());
    }

    #[test]
    fn tray_click_gate_suppresses_only_same_press() {
        let mut gate = TrayClickGate::new();
        gate.begin_mouse_down();
        gate.outside_dismissed();
        assert!(gate.suppress_tray_click());
        assert!(!gate.suppress_tray_click());
    }
}
