//! Lifecycle phases: connection, the app's domain phase, compose, search,
//! refresh coalescing and OAuth setup.

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConnectionState {
    Disconnected,
    Connecting,
    Connected,
    Syncing,
    Error(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    Idle,
    Loading,
    Refreshing,
    Searching,
    Error,
}

/// Compose dialog lifecycle.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ComposePhase {
    Closed,
    Open,
    Sending,
}

impl ComposePhase {
    pub fn is_open(self) -> bool {
        !matches!(self, Self::Closed)
    }
}

/// Search bar lifecycle.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SearchPhase {
    /// No search UI visible.
    Inactive,
    /// Search input visible, keyboard routes to input.
    InputFocused,
    /// Search results displayed, keyboard back to normal shortcuts.
    Results,
}

impl SearchPhase {
    pub fn is_active(self) -> bool {
        !matches!(self, Self::Inactive)
    }

    pub fn is_focused(self) -> bool {
        matches!(self, Self::InputFocused)
    }
}

/// Refresh lane coalescing state.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RefreshPhase {
    Idle,
    InFlight {
        pending: bool,
        timeout_reported: bool,
    },
}

impl RefreshPhase {
    pub fn is_in_flight(self) -> bool {
        matches!(self, Self::InFlight { .. })
    }

    pub fn set_pending(&mut self) {
        if let Self::InFlight { pending, .. } = self {
            *pending = true;
        }
    }

    pub fn take_pending(&mut self) -> bool {
        if let Self::InFlight { pending, .. } = self {
            let was = *pending;
            *pending = false;
            was
        } else {
            false
        }
    }

    pub fn mark_timeout_reported(&mut self) {
        if let Self::InFlight {
            timeout_reported, ..
        } = self
        {
            *timeout_reported = true;
        }
    }

    pub fn is_timeout_reported(self) -> bool {
        matches!(
            self,
            Self::InFlight {
                timeout_reported: true,
                ..
            }
        )
    }
}

/// OAuth setup progress phases.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OAuthSetupPhase {
    /// Not in OAuth flow.
    Inactive,
    /// Discovering OAuth metadata + registering client + waiting for browser.
    Discovering,
}
