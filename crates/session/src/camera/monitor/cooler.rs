//! The monitor's cooler work: ramping toward a target, and the warm-up that ends a
//! session by switching the cooler off and closing the camera.

use std::sync::Arc;
use std::time::Instant;
use tracing::{debug, info, warn};

use super::ffi_worker::{with_camera_bounded, FFI_CALL_TIMEOUT};
use super::{give_up_on_camera, read_status, MonitorCtx};
use crate::camera::health::FaultKind;
use crate::camera::lifecycle::{self, DisconnectCause};
use crate::camera::ramp::RampState;
use crate::camera::{WARMUP_RAMP_TARGET_C, WARMUP_TIMEOUT};

pub(super) fn handle_update_cooler_target(
    ctx: &mut MonitorCtx,
    enabled: bool,
    target: Option<f64>,
    fast: bool,
) {
    if !enabled {
        ctx.cooldown_ramp = None;
        ctx.settle_samples = 0;
        return;
    }
    let Some(final_target) = target else {
        ctx.cooldown_ramp = None;
        return;
    };

    if fast {
        ctx.cooldown_ramp = Some(RampState::snapped_to(final_target, Instant::now()));
        ctx.settle_samples = 0;
        debug!(
            camera_name = %ctx.camera_name,
            final_target_c = final_target,
            "Installed fast-mode cooldown"
        );
        // Now rather than at the next tick, which retries it if the camera refuses.
        drive_ramp(ctx, |ctx| &mut ctx.cooldown_ramp);
        return;
    }

    // Seed the ramp start from the freshest sensor reading we can get. If
    // everything fails we fall back to the final target (ramp becomes a
    // no-op, which is the old behavior).
    let start = current_sensor_temp(ctx).unwrap_or(final_target);
    let ramp = RampState::new_from_current(start, final_target, Instant::now());
    debug!(
        camera_name = %ctx.camera_name,
        start_c = start,
        final_target_c = final_target,
        "Installed cooldown ramp"
    );
    ctx.cooldown_ramp = Some(ramp);
    ctx.settle_samples = 0;
}

pub(super) fn start_warmup(ctx: &mut MonitorCtx, fast: bool) {
    if ctx.warming_up {
        return;
    }
    ctx.warming_up = true;
    ctx.warmup_started_at = Some(Instant::now());
    ctx.warm_samples = 0;
    // Cooldown ramp is no longer relevant while warming up.
    ctx.cooldown_ramp = None;

    if fast {
        // Fast mode: disable the TEC immediately and let the sensor rise
        // naturally. The WarmingUp tick branch still watches for the
        // warm-enough predicate before closing the handle.
        ctx.warmup_ramp = None;
        let result = with_camera_bounded(ctx, FFI_CALL_TIMEOUT, |cam| cam.set_cooler(false));
        if let Err(e) = result {
            warn!(error = %e, "Failed to disable cooler at fast-warmup start");
        }
        info!(camera_name = %ctx.camera_name, "Warmup started (fast — cooler disabled)");
        return;
    }

    // Seed the warmup ramp from the current sensor temperature so the first
    // commanded setpoint matches the PID's current operating point and we
    // avoid a jump up to ambient.
    let start = current_sensor_temp(ctx).unwrap_or(WARMUP_RAMP_TARGET_C);
    ctx.warmup_ramp = Some(RampState::new_from_current(start, WARMUP_RAMP_TARGET_C, Instant::now()));

    // Push the initial setpoint so the TEC starts coasting up.
    // Keep the cooler ON — the user requirement is that duty falls naturally
    // as setpoint rises past ambient.
    if !drive_ramp(ctx, |ctx| &mut ctx.warmup_ramp) {
        return;
    }
    info!(
        camera_name = %ctx.camera_name,
        start_c = start,
        final_target_c = WARMUP_RAMP_TARGET_C,
        "Warmup started (ramped)"
    );
}

pub(super) fn cancel_warmup(ctx: &mut MonitorCtx) {
    if !ctx.warming_up {
        return;
    }
    ctx.warming_up = false;
    ctx.warmup_started_at = None;
    ctx.warm_samples = 0;
    ctx.warmup_ramp = None;
    info!(camera_name = %ctx.camera_name, "Warmup cancelled");
}

/// Whether the warm-up has run past `WARMUP_TIMEOUT`.
pub(super) fn warmup_overran(ctx: &MonitorCtx) -> bool {
    ctx.warmup_started_at
        .is_some_and(|started| started.elapsed() >= WARMUP_TIMEOUT)
}

/// End a warm-up — complete or out of time — and the session with it.
pub(super) fn finish_warmup(ctx: &mut MonitorCtx) {
    // Disable the cooler here (moved from start_warmup). By this point the setpoint is at
    // or past ambient so duty is already near 0 % — this just latches it off before we
    // close.
    let result = with_camera_bounded(ctx, FFI_CALL_TIMEOUT, |cam| cam.set_cooler(false));
    if let Err(e) = result {
        warn!(error = %e, "Failed to disable cooler at warmup finalize");
    }
    ctx.warmup_ramp = None;

    // Finalize disconnect from the monitor thread. `finalize_disconnect` will clear this
    // slot's monitor sender (ours) and close the handle.
    let state = Arc::clone(&ctx.state);
    let name = ctx.camera_name.clone();
    let role = ctx.role;
    ctx.rt.block_on(async move {
        lifecycle::finalize_disconnect(&state, role, &name, DisconnectCause::Requested).await;
    });
}

/// Read the current sensor temperature for ramp seeding. Prefers a fresh
/// hardware sample, falling back to the last cached status if the handle is
/// unavailable (e.g. momentarily held by another path).
fn current_sensor_temp(ctx: &mut MonitorCtx) -> Option<f64> {
    if let Ok(status) = read_status(ctx) {
        return Some(status.temperature_c);
    }
    ctx.state.get_camera_status(ctx.role, &ctx.camera_name).map(|s| s.temperature_c)
}

/// Advance one of the monitor's ramps and push what it is due. A setpoint the camera does
/// not take stays due, so the next tick retries it. Returns `false` once the camera has
/// been given up on.
pub(super) fn drive_ramp(
    ctx: &mut MonitorCtx,
    ramp: impl Fn(&mut MonitorCtx) -> &mut Option<RampState>,
) -> bool {
    let Some(setpoint) = ramp(ctx).as_mut().and_then(|ramp| ramp.due(Instant::now())) else {
        return true;
    };
    let pushed = with_camera_bounded(ctx, FFI_CALL_TIMEOUT, move |cam| {
        cam.set_target_temperature(setpoint)
    });
    let Err(e) = pushed else {
        ctx.refused_setpoint = None;
        if let Some(ramp) = ramp(ctx) {
            ramp.sent(setpoint);
        }
        return true;
    };

    // Once per setpoint: a camera that never takes one is retried at every tick.
    if ctx.refused_setpoint.replace(setpoint) == Some(setpoint) {
        debug!(camera_name = %ctx.camera_name, setpoint, error = %e, "Setpoint still not accepted");
    } else {
        warn!(camera_name = %ctx.camera_name, setpoint, error = %e, "Failed to push setpoint");
    }

    // A warm-up ends on the first sign the device is gone; see `tick`.
    if !e.is_device_lost() || !(ctx.fault_is_persistent || ctx.warming_up) {
        return true;
    }
    give_up_on_camera(ctx, FaultKind::DeviceLost);
    false
}

#[cfg(test)]
mod tests {
    use super::super::tick;
    use super::*;
    use crate::state::{AppState, CameraPhase, CameraRole, ConnectedCameraInfo};
    use night_amplifier_core::camera::testing::{CameraControls, FakeCamera};
    use night_amplifier_core::camera::Camera;
    use std::sync::atomic::Ordering;

    /// A pre-cooling camera bound for `target_c`, whose ramp has got to `setpoint_c`, and
    /// the monitor driving it. Ticked by hand: no thread, no waiting.
    fn precooling(setpoint_c: f64, target_c: f64, rt: &tokio::runtime::Runtime) -> (MonitorCtx, Arc<CameraControls>) {
        let _rt = rt.enter();
        let state = Arc::new(AppState::new_for_testing().0);
        state.settings.update(|s| {
            s.cooler_enabled = true;
            s.target_temp_c = Some(target_c);
        });
        let camera = FakeCamera::new("Cooled").cooled().reporting_temperature(setpoint_c);
        let (info, controls) = (camera.info().clone(), camera.controls());
        let name = info.name.clone();
        let role = CameraRole::Main;
        state.roster.install(
            ConnectedCameraInfo { id: "mock_0".into(), provider: "Mock".into(), index: 0, role, info },
            true,
        );
        *state.slot(role).handle.lock().unwrap() = Some(Box::new(camera));
        state.set_camera_phase(role, &name, CameraPhase::Precooling);
        let epoch = state.slot(role).claim_monitor_epoch();
        let mut ctx = MonitorCtx::new(state, role, name, epoch, rt.handle().clone());
        ctx.cooldown_ramp = Some(RampState::new_from_current(setpoint_c, target_c, Instant::now()));
        (ctx, controls)
    }

    fn last_target(controls: &CameraControls) -> Option<f64> {
        controls.cooler_targets.lock().unwrap().last().copied()
    }

    /// The ramp pushed its fractional setpoint once and counted it as the rounded one, so
    /// for -10 the last command was -9.6, which ZWO and Player One truncate to -9.
    #[test]
    fn the_last_command_of_a_precool_is_the_target_itself() {
        let rt = tokio::runtime::Runtime::new().unwrap();
        let (mut ctx, controls) = precooling(-9.6, -10.0, &rt);
        for _ in 0..2 {
            assert!(tick(&mut ctx));
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        assert_eq!(last_target(&controls), Some(-10.0));
    }

    #[test]
    fn a_setpoint_the_camera_did_not_take_is_pushed_again() {
        let rt = tokio::runtime::Runtime::new().unwrap();
        let (mut ctx, controls) = precooling(-9.6, -10.0, &rt);
        controls.target_failures.store(1, Ordering::SeqCst);
        assert!(tick(&mut ctx));
        assert_eq!(last_target(&controls), None, "refused");
        assert!(tick(&mut ctx));
        assert_eq!(last_target(&controls), Some(-10.0));
        tick(&mut ctx);
        assert_eq!(controls.cooler_targets.lock().unwrap().len(), 1, "taken once, not sent again");
    }

    /// Fast mode installs no ramp to retry from: one failed push left the camera at its old
    /// setpoint while the monitor read the pre-cool as finished.
    #[test]
    fn a_fast_setpoint_the_camera_did_not_take_is_pushed_again() {
        let rt = tokio::runtime::Runtime::new().unwrap();
        let (mut ctx, controls) = precooling(-9.0, -10.0, &rt);
        controls.target_failures.store(1, Ordering::SeqCst);
        handle_update_cooler_target(&mut ctx, true, Some(-10.0), true);
        for _ in 0..3 {
            assert!(tick(&mut ctx));
        }
        assert_eq!(last_target(&controls), Some(-10.0));
    }
}
