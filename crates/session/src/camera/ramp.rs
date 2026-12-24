//! The rate-limited TEC setpoint ramp, shared by everything that drives a cooler.
//!
//! Its own module because it has two drivers now: the monitor, for a camera parked in
//! its slot, and `capture::guide_task`, for a guide camera whose handle the monitor can
//! never check out. One ramp implementation is the only way `RAMP_RATE_C_PER_MIN` means
//! the same thing on both cameras.

use std::time::Instant;

use super::RAMP_RATE_C_PER_MIN;

/// Direction of a ramp — determines the sign of the per-step delta and the
/// `is_at_final_target` clamp.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RampDirection {
    /// Cooldown: setpoint decreases toward `final_target_c`.
    Cooling,
    /// Warmup: setpoint increases toward `final_target_c`.
    Warming,
}

/// Rate-limited TEC setpoint ramp. Used for both cooldown and warmup.
///
/// The logical setpoint is `f64`, advanced by the wall clock; what is commanded is that in
/// whole degrees, the coarsest an SDK takes (sub-degree steps truncated to nothing there).
/// The driver asks what is `due` and reports what the camera took with `sent`, so a push
/// that failed is due again.
#[derive(Debug, Clone)]
pub(crate) struct RampState {
    final_target_c: f64,
    current_setpoint_c: f64,
    /// The setpoint the camera last accepted.
    accepted_c: Option<f64>,
    last_tick_at: Instant,
    direction: RampDirection,
}

impl RampState {
    pub(crate) fn new_from_current(start_c: f64, final_target_c: f64, now: Instant) -> Self {
        let direction = if final_target_c < start_c {
            RampDirection::Cooling
        } else {
            RampDirection::Warming
        };
        Self {
            final_target_c,
            current_setpoint_c: start_c,
            accepted_c: None,
            last_tick_at: now,
            direction,
        }
    }

    /// A ramp already at its target: fast mode's one step.
    pub(crate) fn snapped_to(target_c: f64, now: Instant) -> Self {
        Self::new_from_current(target_c, target_c, now)
    }

    /// Advance the commanded setpoint by `dt_sec * RAMP_RATE_C_PER_MIN / 60`,
    /// clamped to not overshoot `final_target_c`. Returns the new setpoint.
    fn step(&mut self, now: Instant) -> f64 {
        let dt_sec = now
            .saturating_duration_since(self.last_tick_at)
            .as_secs_f64();
        self.last_tick_at = now;
        if dt_sec <= 0.0 {
            return self.current_setpoint_c;
        }
        let step_c = dt_sec * RAMP_RATE_C_PER_MIN / 60.0;
        self.current_setpoint_c = match self.direction {
            RampDirection::Cooling => (self.current_setpoint_c - step_c).max(self.final_target_c),
            RampDirection::Warming => (self.current_setpoint_c + step_c).min(self.final_target_c),
        };
        self.current_setpoint_c
    }

    fn is_at_final_target(&self) -> bool {
        (self.current_setpoint_c - self.final_target_c).abs() < 1e-6
    }

    /// Advance to `now` and return the setpoint to command: whole degrees, never past the
    /// target, and at the end the target itself, fraction included.
    pub(crate) fn setpoint(&mut self, now: Instant) -> f64 {
        let logical = self.step(now);
        if self.is_at_final_target() {
            return self.final_target_c;
        }
        match self.direction {
            RampDirection::Cooling => logical.round().max(self.final_target_c),
            RampDirection::Warming => logical.round().min(self.final_target_c),
        }
    }

    /// The setpoint to push at `now`, if the camera does not hold it already.
    pub(crate) fn due(&mut self, now: Instant) -> Option<f64> {
        Some(self.setpoint(now)).filter(|setpoint| self.accepted_c != Some(*setpoint))
    }

    /// Record that the camera accepted `setpoint_c`.
    pub(crate) fn sent(&mut self, setpoint_c: f64) {
        self.accepted_c = Some(setpoint_c);
    }

    /// The camera holds the final target.
    pub(crate) fn is_done(&self) -> bool {
        self.is_at_final_target() && self.accepted_c == Some(self.final_target_c)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn step_respects_rate_cooling() {
        let now = Instant::now();
        let mut ramp = RampState::new_from_current(20.0, -15.0, now);
        let later = now + Duration::from_secs(12);
        let sp = ramp.step(later);
        // At 1200 °C/min (test rate) over 12 s, a huge delta — clamped to target.
        // So instead use a direct rate calc in the assertion:
        let expected_step = 12.0 * RAMP_RATE_C_PER_MIN / 60.0;
        let expected = (20.0 - expected_step).max(-15.0);
        assert!(
            (sp - expected).abs() < 1e-6,
            "expected {}, got {}",
            expected,
            sp
        );
    }

    #[test]
    fn step_clamps_to_target_cooling() {
        let now = Instant::now();
        let mut ramp = RampState::new_from_current(-14.9, -15.0, now);
        let later = now + Duration::from_secs(600); // very long dt
        let sp = ramp.step(later);
        assert!((sp - -15.0).abs() < 1e-6);
        assert!(ramp.is_at_final_target());
    }

    #[test]
    fn step_clamps_to_target_warming() {
        let now = Instant::now();
        let mut ramp = RampState::new_from_current(19.9, 20.0, now);
        let later = now + Duration::from_secs(600);
        let sp = ramp.step(later);
        assert!((sp - 20.0).abs() < 1e-6);
        assert!(ramp.is_at_final_target());
    }

    #[test]
    fn step_wall_clock_catches_up() {
        // Missed ticks: a 3-second gap should produce a 3-second worth step
        // (not one tick worth). Target chosen far away so the clamp doesn't
        // fire — the point is to verify wall-clock accounting, not clamping.
        let now = Instant::now();
        let mut ramp = RampState::new_from_current(20.0, -1000.0, now);
        let later = now + Duration::from_secs(3);
        let sp = ramp.step(later);
        let expected = 20.0 - (3.0 * RAMP_RATE_C_PER_MIN / 60.0);
        assert!(
            (sp - expected).abs() < 1e-6,
            "expected {}, got {}",
            expected,
            sp
        );
    }

    #[test]
    fn direction_inferred_from_endpoints() {
        let now = Instant::now();
        let cooling = RampState::new_from_current(20.0, -15.0, now);
        assert_eq!(cooling.direction, RampDirection::Cooling);
        let warming = RampState::new_from_current(-15.0, 20.0, now);
        assert_eq!(warming.direction, RampDirection::Warming);
    }

    /// Every command of a ramp from `start` to `target`, asked for once a second.
    fn commands(start: f64, target: f64) -> Vec<(Duration, f64)> {
        let began = Instant::now();
        let mut ramp = RampState::new_from_current(start, target, began);
        let mut commands = Vec::new();
        for second in 0..3600 {
            // Fine enough steps for the test rate to pass through every whole degree.
            let at = Duration::from_secs_f64(second as f64 * 5.0 / RAMP_RATE_C_PER_MIN);
            if let Some(setpoint) = ramp.due(began + at) {
                ramp.sent(setpoint);
                commands.push((at, setpoint));
            }
            if ramp.is_done() {
                return commands;
            }
        }
        panic!("the ramp never finished: {commands:?}");
    }

    #[test]
    fn a_ramp_commands_every_whole_degree_and_ends_on_the_target() {
        let cooling: Vec<f64> = commands(-7.7, -10.0).iter().map(|c| c.1).collect();
        assert_eq!(cooling, [-8.0, -9.0, -10.0]);
        let warming: Vec<f64> = commands(17.6, 20.0).iter().map(|c| c.1).collect();
        assert_eq!(warming, [18.0, 19.0, 20.0]);
    }

    #[test]
    fn a_fractional_target_is_neither_overshot_nor_rounded_away() {
        let last = |start, target| commands(start, target).last().map(|c| c.1);
        assert_eq!(last(0.0, -9.7), Some(-9.7));
        assert_eq!(last(0.0, -10.2), Some(-10.2));
        assert!(commands(0.0, -9.7).iter().all(|c| c.1 >= -9.7));
    }

    /// Rounding may lead the ramp by half a degree, never more.
    #[test]
    fn commands_keep_to_the_ramp_rate() {
        for (at, setpoint) in commands(20.0, -10.0) {
            let allowed = 20.0 - at.as_secs_f64() * RAMP_RATE_C_PER_MIN / 60.0 - 0.5;
            assert!(setpoint >= allowed - 1e-6, "{setpoint} commanded at {at:?}, ramp allows {allowed}");
        }
    }

    #[test]
    fn a_setpoint_is_due_until_the_camera_takes_it() {
        let now = Instant::now();
        let mut ramp = RampState::snapped_to(-10.0, now);
        assert_eq!(ramp.due(now), Some(-10.0));
        assert_eq!(ramp.due(now), Some(-10.0));
        assert!(!ramp.is_done());
        ramp.sent(-10.0);
        assert_eq!(ramp.due(now), None);
        assert!(ramp.is_done());
    }
}
