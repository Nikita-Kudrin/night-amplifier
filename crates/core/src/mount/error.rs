//! Why a mount did not do what it was asked.

use thiserror::Error;

/// Its text is what the observer reads, so it says what to do where there is something.
#[derive(Debug, Clone, PartialEq, Error)]
pub enum MountError {
    #[error("Telescope control requires Night Amplifier Pro")]
    PluginRequired,

    #[error("This build has no INDI support")]
    Unsupported,

    #[error("The INDI server is off: choose one in Settings, INDI server")]
    NoServer,

    #[error("No INDI server answers at {0}")]
    ServerUnreachable(String),

    #[error("The INDI server has no telescope named {0}")]
    DeviceNotFound(String),

    #[error("No telescope is connected")]
    NotConnected,

    #[error("This telescope reports where it points but cannot move itself: follow the arrow")]
    CannotSlew,

    #[error("The telescope is parked: unpark it first")]
    Parked,

    #[error("{}", too_low(*altitude_deg, *limit_deg))]
    TooLow { altitude_deg: f64, limit_deg: f64 },

    #[error("The target is {0:.0}\u{b0} from the Sun")]
    NearSun(f64),

    #[error("The way there passes {0:.0}\u{b0} from the Sun")]
    PathNearSun(f64),

    /// The driver said no; its own words when it gave any.
    #[error("The telescope refused: {0}")]
    Refused(String),

    #[error("The connection to the telescope was lost")]
    Lost,

    #[error("{0}")]
    InvalidRequest(String),
}

fn too_low(altitude_deg: f64, limit_deg: f64) -> String {
    if altitude_deg < 0.0 {
        return format!("The target is {:.0}\u{b0} below the horizon", -altitude_deg);
    }
    format!("The target is {altitude_deg:.0}\u{b0} high, below the {limit_deg:.0}\u{b0} limit")
}

pub type MountResult<T> = Result<T, MountError>;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_target_that_is_down_is_not_called_low() {
        let text = |altitude_deg| MountError::TooLow { altitude_deg, limit_deg: 10.0 }.to_string();
        assert_eq!(text(4.6), "The target is 5\u{b0} high, below the 10\u{b0} limit");
        assert_eq!(text(-51.2), "The target is 51\u{b0} below the horizon");
    }
}
