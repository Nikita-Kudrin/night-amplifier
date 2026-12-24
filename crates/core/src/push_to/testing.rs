//! A Push-To plugin tests script: every frame it is offered solves to the position the test
//! set, unless it was told to be quiet. Hooks run inside its calls, for a test about what
//! happens meanwhile. And a port that keeps what a plugin reports.

use std::sync::{Arc, Mutex, MutexGuard};

use super::*;

/// Every event a plugin emits, in order.
#[derive(Default)]
pub struct RecordedEvents(Mutex<Vec<PushToEvent>>);

impl RecordedEvents {
    pub fn all(&self) -> Vec<PushToEvent> {
        self.0.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }
}

impl PushToEvents for RecordedEvents {
    fn emit(&self, event: PushToEvent) {
        self.0.lock().unwrap_or_else(|e| e.into_inner()).push(event);
    }
}

type FrameHook = Arc<dyn Fn(&Frame) + Send + Sync>;
type StatusHook = Arc<dyn Fn() + Send + Sync>;

#[derive(Default)]
struct Inner {
    position: Option<(f64, f64)>,
    target: Option<(f64, f64)>,
    direction: Option<PushToDirectionResponse>,
    on_frame: Option<FrameHook>,
    on_status: Option<StatusHook>,
    restarts: usize,
    offered: usize,
    watched: usize,
    solved: usize,
    cancels: usize,
    not_ready: bool,
}

#[derive(Default, Clone)]
pub struct FakePushTo(Arc<Mutex<Inner>>);

fn coordinate((ra_degrees, dec_degrees): (f64, f64)) -> CoordinateResponse {
    CoordinateResponse { ra_degrees, dec_degrees, ra_string: String::new(), dec_string: String::new() }
}

impl FakePushTo {
    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Where every later frame solves to; `None` finds nothing to solve.
    pub fn solves_at(&self, position: Option<(f64, f64)>) {
        self.lock().position = position;
    }

    /// As without ASTAP installed.
    pub fn without_a_solver(self) -> Self {
        self.lock().not_ready = true;
        self
    }

    /// With M31 as its target.
    pub fn with_target(self) -> Self {
        self.lock().target = Some(M31);
        self
    }

    /// Reports `direction` with its status.
    pub fn pointing(self, direction: PushToDirectionResponse) -> Self {
        self.lock().direction = Some(direction);
        self
    }

    /// Runs `hook` on every frame it is handed, to solve or to watch, before answering. A
    /// hook that blocks holds the calling thread, as detection does.
    pub fn on_frame(&self, hook: impl Fn(&Frame) + Send + Sync + 'static) {
        self.lock().on_frame = Some(Arc::new(hook));
    }

    /// Runs `hook` inside every status read.
    pub fn on_status(&self, hook: impl Fn() + Send + Sync + 'static) {
        self.lock().on_status = Some(Arc::new(hook));
    }

    fn handed(&self, frame: &Frame) {
        let hook = self.lock().on_frame.clone();
        if let Some(hook) = hook {
            hook(frame);
        }
    }

    /// Frames handed over to solve, whether or not they solved.
    pub fn offered(&self) -> usize {
        self.lock().offered
    }

    /// Frames handed over while a solve ran.
    pub fn watched(&self) -> usize {
        self.lock().watched
    }

    pub fn restarts(&self) -> usize {
        self.lock().restarts
    }

    pub fn cancels(&self) -> usize {
        self.lock().cancels
    }

    pub fn solved(&self) -> usize {
        self.lock().solved
    }

    /// In both slots a session asks.
    pub fn installed_in(&self, plugins: crate::plugins::Plugins) -> crate::plugins::Plugins {
        plugins.with_push_to_solver(Arc::new(self.clone())).with_push_to_catalog(Arc::new(self.clone()))
    }
}

#[async_trait]
impl PushToSolverPlugin for FakePushTo {
    async fn process_new_frame(&self, frame: &Frame, _: &StarDetector, _: bool) -> PushToResult<FrameOutcome> {
        self.lock().offered += 1;
        self.handed(frame);
        let mut inner = self.lock();
        let Some((ra_degrees, dec_degrees)) = inner.position else { return Ok(FrameOutcome::idle()) };
        inner.solved += 1;
        let position = PushToPositionResponse {
            ra_degrees,
            dec_degrees,
            ra_string: String::new(),
            dec_string: String::new(),
            rotation_deg: 0.0,
            fov_deg: 0.6,
            stars_detected: Some(80),
            confidence: 1.0,
            solve_time_ms: 100,
        };
        Ok(FrameOutcome::solved(position, None))
    }

    async fn observe_frame(&self, frame: &Frame, _: &StarDetector, _: bool) -> PushToResult<FrameOutcome> {
        self.lock().watched += 1;
        self.handed(frame);
        Ok(FrameOutcome::idle())
    }

    async fn get_status(&self) -> PushToStatusResponse {
        let hook = self.lock().on_status.clone();
        if let Some(hook) = hook {
            hook();
        }
        let inner = self.lock();
        PushToStatusResponse {
            solver_ready: !inner.not_ready,
            is_solving: false,
            current_target: inner.target.map(entry),
            last_position: None,
            direction: inner.direction.clone(),
        }
    }

    async fn cancel_solve(&self) -> PushToResult<bool> {
        self.lock().cancels += 1;
        Ok(false)
    }

    async fn restart_solve(&self) -> PushToResult<()> {
        self.lock().restarts += 1;
        Ok(())
    }

    async fn set_telescope_settings(&self, _: TelescopeSettings) -> PushToResult<()> {
        Ok(())
    }
}

/// Every name the catalogue half is asked for.
const M31: (f64, f64) = (10.68, 41.27);

fn entry(position: (f64, f64)) -> CatalogEntryResponse {
    CatalogEntryResponse {
        designation: "NGC 224".into(),
        name: Some("Andromeda Galaxy".into()),
        catalog_type: "NGC".into(),
        ra_degrees: position.0,
        dec_degrees: position.1,
        ra_string: String::new(),
        dec_string: String::new(),
        object_type: "Galaxy".into(),
        magnitude: None,
        constellation: "And".into(),
        messier: Some("M31".into()),
        matched_name: None,
    }
}

/// Every name is M31.
#[async_trait]
impl PushToCatalogPlugin for FakePushTo {
    async fn search_catalog(&self, _: &str, _: usize) -> Vec<CatalogEntryResponse> {
        vec![entry(M31)]
    }

    async fn set_target_by_name(&self, name: &str) -> PushToResult<CatalogEntryResponse> {
        if name == "nowhere" {
            return Err(PushToError::TargetNotFound(name.into()));
        }
        self.lock().target = Some(M31);
        Ok(entry(M31))
    }

    async fn set_target_by_coords(&self, ra: f64, dec: f64) -> PushToResult<CoordinateResponse> {
        self.lock().target = Some((ra, dec));
        Ok(coordinate((ra, dec)))
    }

    async fn clear_target(&self) -> PushToResult<()> {
        self.lock().target = None;
        Ok(())
    }

    async fn load_database(&self, _: &str) -> PushToResult<()> {
        Ok(())
    }
}
