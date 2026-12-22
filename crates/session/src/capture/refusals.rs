//! Captures that fail as fast as they are asked for: how long a loop waits before the next,
//! and which refusals its observer has already heard.

use std::time::{Duration, Instant};

use tracing::error;

use crate::state::{AppState, CameraRole};
use night_amplifier_core::camera::CameraError;

/// How long a loop waits before retrying after a recoverable capture error, so a camera
/// erroring instantly cannot spin a core.
pub(crate) const ERROR_BACKOFF: Duration = Duration::from_millis(500);

/// Longer wait after the camera rejected the capture config. Retrying that fast is
/// pointless — nothing changes until the user edits a setting — but the loop keeps
/// polling so it recovers the moment they do.
pub(crate) const REJECTED_CONFIG_BACKOFF: Duration = Duration::from_secs(2);

/// The settings a camera rejects, told to the observer once. It will reject the identical
/// config next frame too, and the loop stays up because a settings edit is exactly how they
/// fix it: the imaging loop once retried 24 times a second, and said nothing.
#[derive(Default)]
pub(crate) struct ConfigRefusals {
    reported: Option<String>,
}

impl ConfigRefusals {
    /// Tells the observer why, unless they have just been told. True if it did.
    pub fn report(&mut self, state: &AppState, role: CameraRole, camera_name: &str, e: &CameraError) -> bool {
        let message = e.to_string();
        if self.reported.as_deref() == Some(&message) {
            return false;
        }
        let camera = match role {
            CameraRole::Main => "Camera",
            CameraRole::Guide => "Guide camera",
        };
        error!(error = %e, camera_name, role = role.label(), "The camera rejected its capture settings");
        state.send_error(format!("{camera} '{camera_name}' rejected its settings: {message}"));
        self.reported = Some(message);
        true
    }

    /// The camera took its settings: the next refusal is news again.
    pub fn frame_delivered(&mut self) {
        self.reported = None;
    }
}

/// Waits `wait`, or until `stopped`: a Stop does not sit a back-off out.
pub(crate) fn back_off(wait: Duration, stopped: impl Fn() -> bool) {
    let until = Instant::now() + wait;
    while !stopped() {
        let left = until.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return;
        }
        std::thread::sleep(left.min(Duration::from_millis(50)));
    }
}

#[cfg(test)]
#[path = "refusals_tests.rs"]
mod tests;
