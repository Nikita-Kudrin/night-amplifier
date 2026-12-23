//! A mount plugin tests script: it records what it was asked and reports what it is told
//! to, so the session, the routes and the capture pipeline are tested without a driver.

use std::sync::{Arc, Mutex, MutexGuard};

use super::*;

#[derive(Default)]
struct Inner {
    events: Option<Arc<dyn MountEvents>>,
    status: MountStatus,
    calls: Vec<String>,
    refuses: Option<MountError>,
    awaits_solve: bool,
    held: bool,
}

/// Connects at once and "slews" when the test says so.
#[derive(Default, Clone)]
pub struct FakeMount(Arc<Mutex<Inner>>);

impl FakeMount {
    pub const DEVICE: &'static str = "Fake Mount";

    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn called(&self, call: impl Into<String>) {
        self.lock().calls.push(call.into());
    }

    /// What it was asked, in order: `connect Fake Mount`, `goto 10.68 41.27`, `stop`, …
    pub fn calls(&self) -> Vec<String> {
        self.lock().calls.clone()
    }

    /// Every later `goto` is refused with `error`.
    pub fn refuse(&self, error: MountError) {
        self.lock().refuses = Some(error);
    }

    /// Its driver holds the hardware open before anyone here connects.
    pub fn held_by_its_driver(&self) {
        self.lock().held = true;
    }

    pub fn events(&self) -> Arc<dyn MountEvents> {
        self.lock().events.clone().expect("the session handed its port over")
    }

    /// Changes the status and reports it.
    pub fn report(&self, change: impl FnOnce(&mut MountStatus)) {
        let status = {
            let mut inner = self.lock();
            change(&mut inner.status);
            inner.status.clone()
        };
        self.events().status(status);
    }

    /// The slew ends and the run waits for a solve.
    pub fn arrive(&self) {
        self.lock().awaits_solve = true;
        self.report(|status| {
            if let Some(run) = &mut status.run {
                run.phase = GotoPhase::Checking;
            }
        });
        self.events().slew_ended();
    }
}

#[async_trait]
impl MountStop for FakeMount {
    async fn stop(&self) {
        self.called("stop");
        let was_slewing = self.lock().status.is_slewing();
        self.lock().awaits_solve = false;
        self.report(|status| {
            if status.run.take().is_some() {
                status.outcome = Some(GotoOutcome::Stopped);
            }
        });
        if was_slewing {
            self.events().slew_ended();
        }
    }
}

#[async_trait]
impl MountPlugin for FakeMount {
    fn init(&self, events: Arc<dyn MountEvents>) {
        self.lock().events = Some(events);
    }

    async fn devices(&self, _: &MountServer) -> MountResult<Vec<MountDevice>> {
        let connected = {
            let inner = self.lock();
            inner.held || inner.status.is_connected()
        };
        Ok(vec![MountDevice { name: Self::DEVICE.into(), connected }])
    }

    async fn connect(&self, _: &MountServer, device: &str, _: Option<MountPort>) -> MountResult<Arc<dyn MountStop>> {
        self.called(format!("connect {device}"));
        if device != Self::DEVICE {
            return Err(MountError::DeviceNotFound(device.into()));
        }
        self.report(|status| {
            *status = MountStatus {
                link: MountLink::Connected,
                device: Some(device.into()),
                can_slew: true,
                ..Default::default()
            }
        });
        Ok(Arc::new(self.clone()))
    }

    async fn disconnect(&self) {
        self.called("disconnect");
        self.report(|status| *status = MountStatus::default());
    }

    async fn unpark(&self) -> MountResult<()> {
        self.called("unpark");
        self.report(|status| status.parked = false);
        Ok(())
    }

    async fn set_site(&self, site: Site) -> MountResult<()> {
        self.called(format!("site {} {}", site.latitude, site.longitude));
        self.report(|status| status.needs_site = false);
        Ok(())
    }

    async fn goto(&self, target: SkyPosition, options: GotoOptions) -> MountResult<()> {
        self.called(format!("goto {:.2} {:.2} sync {}", target.ra_degrees, target.dec_degrees, options.sync));
        // Bound first: the guard would live through the block, which locks again.
        let refusal = self.lock().refuses.clone();
        if let Some(error) = refusal {
            self.report(|status| status.outcome = Some(GotoOutcome::Failed { reason: error.to_string() }));
            return Err(error);
        }
        self.events().slew_started();
        self.events().slew_moved();
        self.report(|status| {
            status.outcome = None;
            status.run =
                Some(GotoRun { phase: GotoPhase::Slewing, correction: 0, max_corrections: 3, remaining_deg: 12.0 });
        });
        Ok(())
    }

    fn field_solved(&self, position: SkyPosition, _: f64) {
        self.called(format!("solved {:.2} {:.2}", position.ra_degrees, position.dec_degrees));
        self.lock().awaits_solve = false;
    }

    fn awaits_solve(&self) -> bool {
        self.lock().awaits_solve
    }
}
