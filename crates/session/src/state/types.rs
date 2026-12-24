/// What a connected camera is for.
///
/// The rig holds at most one of each: the imaging camera on the main scope, and an
/// optional guide camera on a guide scope. The role — not the camera id — is what
/// every consumer addresses, because "which handle drives the stack" and "which
/// handle feeds the plate solver" are questions about the *position* a camera
/// occupies, not about the device that happens to be in it tonight.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Hash, Default, serde::Serialize, serde::Deserialize,
)]
#[cfg_attr(feature = "api-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum CameraRole {
    /// Imaging camera: drives the capture pipeline, the stack and the disk session.
    #[default]
    Main,
    /// Guide camera on a separate scope. Free-running, never stacked, and the sole
    /// plate-solving source while it is connected.
    Guide,
}

impl CameraRole {
    pub const COUNT: usize = 2;

    pub fn all() -> [Self; Self::COUNT] {
        [Self::Main, Self::Guide]
    }

    /// Human-readable label used in log lines and user-facing messages.
    pub fn label(self) -> &'static str {
        match self {
            Self::Main => "main",
            Self::Guide => "guide",
        }
    }

    /// The role that is not this one.
    pub fn other(self) -> Self {
        match self {
            Self::Main => Self::Guide,
            Self::Guide => Self::Main,
        }
    }
}

/// The camera whose frames the plate solver gets, and the position it holds: its
/// telescope profile is the FOV hint, and its role's binning is the solve's framing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SolverCamera {
    pub role: CameraRole,
    pub name: String,
}

/// Capture session state
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CaptureState {
    /// No capture in progress
    #[default]
    Idle,
    /// Capture is starting up
    Starting,
    /// Actively capturing frames
    Capturing,
    /// Capture is stopping
    Stopping,
    /// Capture encountered an error
    Error,
    /// The capture is paused while its camera is reopened after a fault, and resumes on
    /// its own. The observer's session is still running: the UI shows it as capturing.
    Recovering,
}

impl CaptureState {
    /// Whether a capture is under way, from its start to its end: stopping, or paused for a
    /// camera to be reopened, it still is.
    pub fn in_session(self) -> bool {
        !matches!(self, Self::Idle | Self::Error)
    }
}

/// Lifecycle phase of a connected camera handle.
///
/// Orthogonal to `CaptureState`: a camera can be `WarmingUp` while the
/// capture session is `Idle` (the user disconnected but TEC must ramp down
/// before the USB handle is closed).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CameraPhase {
    /// No handle open; camera not connected.
    #[default]
    Disconnected,
    /// Handle open, cooler off or not supported — ambient.
    Idle,
    /// Handle open, cooler driving toward `target_temp_c`.
    Precooling,
    /// Handle currently owned by the capture thread, for the length of one session.
    Capturing,
    /// Handle owned by the guide camera's free-running loop, for the length of the
    /// connection.
    ///
    /// Distinct from [`Self::Capturing`] because the two answer different questions.
    /// A capture is bounded and ends on its own, so gates could treat it as "wait";
    /// a guide loop only ends when the camera goes, so the same treatment means
    /// "never" — which is how a guide camera became unswappable, its dew heater
    /// unreachable and its temperature unreported.
    Guiding,
    /// Handle open, cooler ramping off before release.
    WarmingUp,
    /// The handle was lost to a fault and a reconnect is under way. The camera stays
    /// registered — selected, and still the solve source — so a hiccup the supervisor
    /// fixes in seconds never reaches the UI as a disconnect.
    Recovering,
}
