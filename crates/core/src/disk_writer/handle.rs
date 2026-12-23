use chrono::Local;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{mpsc, Arc, Mutex, RwLock};
use std::time::{Duration, Instant};
use tracing::{info, warn};

use super::config::{
    DiskWriterMessage, FrameType, WriteRequest, WritingSessionType, QUEUE_WARNING_THRESHOLD,
};
use super::error::DiskWriterError;
use super::{SyncGroup, STALL_PATIENCE};
use crate::camera::RawFrame;
use crate::fits::FitsMetadata;
use crate::frame::Frame;
use crate::telemetry::metrics as telemetry_metrics;

/// The capture session currently open for writing.
///
/// Directory and container type are one fact and are read as one: every queued frame is
/// stamped with both, so the worker never has to consult live state to decide where a
/// frame goes or what format it takes. That is what lets a session be rolled while the
/// queue still holds frames from the session before it.
#[derive(Debug, Clone)]
pub struct OpenSession {
    pub dir: PathBuf,
    pub session_type: WritingSessionType,
    /// Which sync settles its files: `Shared` once published as the handle's session.
    pub group: SyncGroup,
}

/// Handle to the disk writer for sending write requests
#[derive(Clone)]
pub struct DiskWriterHandle {
    /// Channel sender for write requests
    pub(crate) sender: mpsc::SyncSender<DiskWriterMessage>,
    /// Current queue depth
    pub(crate) queue_depth: Arc<AtomicUsize>,
    /// Warning flag for queue overflow
    pub(crate) queue_warning: Arc<AtomicBool>,
    /// Bumped by the writer and its sync thread at each write or sync step: what a wait on
    /// them measures progress by. See [`STALL_PATIENCE`].
    pub(crate) activity: Arc<AtomicU64>,
    /// The open capture session, if any
    pub(crate) session: Arc<RwLock<Option<OpenSession>>>,
    /// Whether saving is enabled
    pub(crate) enabled: Arc<AtomicBool>,
    /// Stacked output directory
    pub(crate) stacked_dir: PathBuf,
    /// Every session path handed out so far. A session's directory only appears with
    /// its first frame, so the disk alone no longer says which names are taken.
    pub(crate) issued: Arc<Mutex<HashSet<PathBuf>>>,
}

impl DiskWriterHandle {
    /// Get current queue depth
    pub fn queue_depth(&self) -> usize {
        self.queue_depth.load(Ordering::SeqCst)
    }

    /// Check if queue warning is active
    pub fn has_queue_warning(&self) -> bool {
        self.queue_warning.load(Ordering::SeqCst)
    }

    /// Clear queue warning flag
    pub fn clear_queue_warning(&self) {
        self.queue_warning.store(false, Ordering::SeqCst);
    }

    /// Check if saving is enabled
    pub fn is_enabled(&self) -> bool {
        self.enabled.load(Ordering::SeqCst)
    }

    /// Enable or disable saving
    pub fn set_enabled(&self, enabled: bool) {
        self.enabled.store(enabled, Ordering::SeqCst);
    }

    /// Start a new capture session.
    ///
    /// The directory itself is created by the worker with the session's first frame:
    /// a capture that saves nothing — a Live view run, a mode switched and stopped
    /// before a sub landed — used to leave an empty timestamped folder behind each time.
    ///
    /// `name_suffix` is appended to the timestamp so the folder records which capture
    /// mode filled it. The caller owns the vocabulary — `disk_writer` has no notion of
    /// capture modes and takes the string as given.
    pub fn start_session(
        &self,
        session_type: WritingSessionType,
        name_suffix: &str,
    ) -> std::io::Result<PathBuf> {
        let session = self.create_session(session_type, name_suffix)?;
        let path = session.dir.clone();
        self.open(session.dir, session.session_type);

        info!(session_dir = ?path, ?session_type, "Started new capture session");
        Ok(path)
    }

    /// Where every session's folder goes, beside `stacked/`.
    pub fn raw_dir(&self) -> PathBuf {
        self.stacked_dir
            .parent()
            .unwrap_or(Path::new("."))
            .join("raw")
    }

    /// Name a new session and hand it back **without** publishing it
    /// as the handle's current one.
    ///
    /// For a producer that owns its own session for its whole life rather than sharing
    /// the handle's slot — the guide loop, which runs alongside a main capture that has
    /// its own directory open. Every `WriteRequest` already carries the session it
    /// belongs to (see [`super::config::WriteRequest::session`]), so the worker files
    /// both correctly; the shared slot is the only thing that assumed one at a time.
    pub fn create_session(
        &self,
        session_type: WritingSessionType,
        name_suffix: &str,
    ) -> std::io::Result<OpenSession> {
        let raw_dir = self.raw_dir();
        probe_writable(&raw_dir)?;
        let timestamp = Local::now().format("%d-%m-%Y_%H-%M-%S").to_string();
        let mut issued = self.issued.lock().unwrap_or_else(|e| e.into_inner());
        let session_path = unused_session_path(&raw_dir, &timestamp, name_suffix, |path| {
            issued.contains(path)
        });
        issued.insert(session_path.clone());

        Ok(OpenSession {
            dir: session_path,
            session_type,
            group: SyncGroup::Owned,
        })
    }

    /// Reopen an existing session as an unpublished one, for a producer resuming after a
    /// dropout. Counterpart to [`Self::create_session`]; the directory may not exist yet
    /// if the run before the dropout saved nothing.
    pub fn reopen_session(
        &self,
        dir: PathBuf,
        session_type: WritingSessionType,
    ) -> std::io::Result<OpenSession> {
        match dir.parent() {
            Some(parent) if !dir.is_dir() => probe_writable(parent)?,
            _ => probe_writable(&dir)?,
        }
        self.issued
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(dir.clone());
        Ok(OpenSession { dir, session_type, group: SyncGroup::Owned })
    }

    /// Publish the session that frames queued from now on belong to.
    fn open(&self, dir: PathBuf, session_type: WritingSessionType) {
        *self.session.write().unwrap_or_else(|e| e.into_inner()) =
            Some(OpenSession { dir, session_type, group: SyncGroup::Shared });
    }

    /// Reopen an existing session directory instead of creating a new one.
    ///
    /// Used when a capture resumes after an automatic reconnect: the frames on
    /// either side of the dropout belong to one observation, and a fresh
    /// `start_session` would scatter them across timestamped folders.
    pub fn resume_session(
        &self,
        session_path: PathBuf,
        session_type: WritingSessionType,
    ) -> std::io::Result<PathBuf> {
        let session = self.reopen_session(session_path, session_type)?;
        let path = session.dir.clone();
        self.open(session.dir, session.session_type);
        info!(session_dir = ?path, ?session_type, "Resumed capture session");
        Ok(path)
    }

    /// Start a session only if saving is on and none is open.
    ///
    /// `POST /api/settings` can turn saving on partway through a capture, long
    /// after `initialize_capture_session` ran. Without this the writer accepted
    /// frames it had nowhere to put and logged "No active session" for every
    /// one of them.
    pub fn ensure_session(
        &self,
        session_type: WritingSessionType,
        name_suffix: &str,
    ) -> std::io::Result<()> {
        if !self.is_enabled() || self.session_dir().is_some() {
            return Ok(());
        }
        self.start_session(session_type, name_suffix)?;
        Ok(())
    }

    /// End the current capture session, finalizing a SER container if one is open.
    ///
    /// Blocks until the worker has been told. Finalization is what writes a SER's frame
    /// count into its header, so a container whose `EndSession` went missing is
    /// unreadable — this used to go out with `try_send` and be dropped silently
    /// whenever the disk had fallen behind. Call it from a blocking context: at capture
    /// end, which is the only place it belongs, the producing threads have already been
    /// joined, so the queue is draining; a writer that stalls is given up on.
    pub fn end_session(&self) -> Option<PathBuf> {
        let session = self.take_session();
        if session.is_some() {
            if let Err(e) = self.send_patiently(DiskWriterMessage::EndSession, &mut Patience::new(self)) {
                warn!(error = %e, "The disk writer was not told the session ended");
            }
        }
        session.map(|s| s.dir)
    }

    /// Finalize `group`'s open SER container once its last frame is queued, leaving the
    /// session open for the stack still to come. The storage task calls it as it ends:
    /// `end_session` waits for every pipeline thread, and on 2026-10-24 the stacker held it
    /// for minutes until the power went, leaving a 26.5 GB SER whose header counted 0 frames.
    /// Blocking, and bounded by the writer's progress, as `end_session` is.
    pub fn finish_container(&self, group: SyncGroup) {
        if self.session_dir().is_none() {
            return;
        }
        let message = DiskWriterMessage::FinishContainer(group);
        if let Err(e) = self.send_patiently(message, &mut Patience::new(self)) {
            warn!(error = %e, "The disk writer was not told the container's frames ended");
        }
    }

    /// Block until every file `group` wrote so far is on the storage device, not just in
    /// the OS's cache, and say what made it. Call it from a blocking context, after the
    /// group's last write was queued: the answer covers exactly what was queued before.
    /// `Unresponsive` once nothing moved for [`STALL_PATIENCE`], however long the queue.
    pub fn sync(&self, group: SyncGroup) -> Result<super::SyncReport, DiskWriterError> {
        let (reply, answer) = mpsc::channel();
        let mut patience = Patience::new(self);
        self.send_patiently(DiskWriterMessage::Sync(group, reply), &mut patience)?;
        loop {
            match answer.recv_timeout(Duration::from_millis(100)) {
                Ok(report) => return Ok(report),
                Err(mpsc::RecvTimeoutError::Disconnected) => return Err(DiskWriterError::WriterClosed),
                Err(mpsc::RecvTimeoutError::Timeout) => patience.check(&self.activity)?,
            }
        }
    }

    /// Queue `message`, waiting for room while the writer is making progress. `std`'s
    /// bounded channel has no timed send, hence the polling; only Stop's few messages take
    /// this path, never a frame.
    fn send_patiently(&self, mut message: DiskWriterMessage, patience: &mut Patience) -> Result<(), DiskWriterError> {
        loop {
            match self.sender.try_send(message) {
                Ok(()) => return Ok(()),
                Err(mpsc::TrySendError::Disconnected(_)) => return Err(DiskWriterError::WriterClosed),
                Err(mpsc::TrySendError::Full(back)) => message = back,
            }
            patience.check(&self.activity)?;
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    /// Stop writing into the open session without ending it.
    ///
    /// For rolling a session mid-capture, where the wait `end_session` accepts would
    /// land on an API request thread. Nothing is lost by not signalling: the frames
    /// queued so far still carry the old directory, and the worker closes out a SER
    /// container as soon as it sees a frame belonging to a different session — or at
    /// capture end, whichever comes first.
    pub fn abandon_session(&self) -> Option<PathBuf> {
        self.take_session().map(|s| s.dir)
    }

    fn take_session(&self) -> Option<OpenSession> {
        self.session
            .write()
            .unwrap_or_else(|e| e.into_inner())
            .take()
    }

    /// Get the current session directory
    pub fn session_dir(&self) -> Option<PathBuf> {
        self.session
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .as_ref()
            .map(|s| s.dir.clone())
    }

    /// Get the session name (directory name) for the current session
    pub fn session_name(&self) -> Option<String> {
        self.session_dir()
            .as_deref()
            .and_then(|p| p.file_name())
            .map(|s| s.to_string_lossy().to_string())
    }

    /// Queue a frame for writing
    ///
    /// Stamps the request with the session that is open now — directory and container
    /// type both, overwriting whatever the caller put there. The worker files the frame
    /// accordingly whenever it gets to it, so a session rolled in between — a mid-capture
    /// mode change — cannot pull a queued frame into the folder of a mode it was not
    /// captured in, nor write it in a format that session never used.
    pub fn queue_frame(&self, request: WriteRequest) -> Result<bool, DiskWriterError> {
        let session = self
            .session
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        self.queue_frame_in(session, request)
    }

    fn queue_final(&self, request: WriteRequest) -> Result<bool, DiskWriterError> {
        let session = self.session.read().unwrap_or_else(|e| e.into_inner()).clone();
        self.enqueue(session, request, Enqueue::WaitForRoom)
    }

    /// Queue a frame against a session the caller owns, rather than the handle's shared
    /// one.
    ///
    /// The guide loop holds its own session for the life of the connection while a main
    /// capture holds the shared one; both write through here and the worker keeps them in
    /// separate directories, because the session travels on the request.
    pub fn queue_frame_in(
        &self,
        session: Option<OpenSession>,
        request: WriteRequest,
    ) -> Result<bool, DiskWriterError> {
        self.enqueue(session, request, Enqueue::TurnAwayWhenFull)
    }

    fn enqueue(
        &self,
        session: Option<OpenSession>,
        mut request: WriteRequest,
        mode: Enqueue,
    ) -> Result<bool, DiskWriterError> {
        if !self.is_enabled() {
            return Ok(false);
        }

        request.session = session;

        let depth = self.queue_depth.fetch_add(1, Ordering::SeqCst) + 1;
        telemetry_metrics::record_disk_writer_queue_depth(depth as u64);

        if depth > QUEUE_WARNING_THRESHOLD {
            // `queue_warning` is a latch the consumer clears once the backlog drains, so
            // swapping it reports the *start* of an episode rather than every frame
            // inside one. At the short exposures raw-saving Live view allows, the latter
            // was a line per frame for as long as the disk stayed behind.
            if !self.queue_warning.swap(true, Ordering::SeqCst) {
                warn!(
                    queue_depth = depth,
                    "Disk writer queue depth exceeds threshold"
                );
            }
        }

        let message = DiskWriterMessage::WriteFrame(Box::new(request));
        let sent = match mode {
            Enqueue::TurnAwayWhenFull => self.sender.try_send(message).map_err(|e| match e {
                mpsc::TrySendError::Full(_) => DiskWriterError::QueueFull,
                mpsc::TrySendError::Disconnected(_) => DiskWriterError::WriterClosed,
            }),
            Enqueue::WaitForRoom => self.send_patiently(message, &mut Patience::new(self)),
        };
        // Not logged here: every caller reports the returned error, and the raw path
        // rate-limits it. Logging both put two unthrottled lines in the log for each frame
        // a busy disk turned away.
        sent.map(|()| true).inspect_err(|_| {
            self.queue_depth.fetch_sub(1, Ordering::SeqCst);
            telemetry_metrics::record_disk_writer_queue_depth(self.queue_depth.load(Ordering::SeqCst) as u64);
        })
    }

    /// Queue a raw frame for writing into the handle's current session.
    pub fn queue_raw_frame(
        &self,
        frame: std::sync::Arc<RawFrame>,
        frame_number: u64,
        metadata: FitsMetadata,
        sensor_type: crate::camera::SensorType,
        bayer_pattern: Option<crate::CfaPattern>,
    ) -> Result<bool, DiskWriterError> {
        let session = self
            .session
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        self.queue_raw_frame_in(session, frame, frame_number, metadata, sensor_type, bayer_pattern)
    }

    /// Queue a raw frame into a session the caller owns. See [`Self::queue_frame_in`].
    pub fn queue_raw_frame_in(
        &self,
        session: Option<OpenSession>,
        frame: std::sync::Arc<RawFrame>,
        frame_number: u64,
        metadata: FitsMetadata,
        sensor_type: crate::camera::SensorType,
        bayer_pattern: Option<crate::CfaPattern>,
    ) -> Result<bool, DiskWriterError> {
        self.queue_frame_in(
            session,
            WriteRequest {
                frame_type: FrameType::Raw(frame),
                session: None,
                name_suffix: None,
                frame_number,
                metadata,
                sensor_type,
                bayer_pattern,
            },
        )
    }

    /// Queue the capture's final stack, waiting for room: a queue still full of raw frames
    /// at Stop turned it away, and the stack is the capture's one irreplaceable output.
    /// Call it from a blocking context. A writer that stalls is given up on (`Unresponsive`).
    ///
    /// Filed under the capture's name, plus `suffix` for a stack ended while the capture
    /// goes on: the next one would overwrite it.
    pub fn queue_stacked_frame(
        &self,
        frame: std::sync::Arc<Frame>,
        metadata: FitsMetadata,
        suffix: Option<String>,
    ) -> Result<bool, DiskWriterError> {
        self.queue_final(WriteRequest {
            frame_type: FrameType::Stacked(frame),
            session: None,
            name_suffix: suffix,
            frame_number: 0,
            metadata,
            sensor_type: crate::camera::SensorType::Color,
            bayer_pattern: None,
        })
    }

    /// Queue an already-rendered stretched PNG for writing.
    ///
    /// `rgb8` must be interleaved 8-bit RGB at `width` x `height`, produced by
    /// `crate::render::display::frame_to_rgb8_downsampled` (or an equivalent
    /// call through the same encoder) so the file matches what the live view
    /// rendered — see `FrameType::StackedPng`. Waits for room, as `queue_stacked_frame`.
    pub fn queue_stacked_png(
        &self,
        rgb8: std::sync::Arc<Vec<u8>>,
        width: u32,
        height: u32,
        stacked_count: u64,
        suffix: Option<String>,
    ) -> Result<bool, DiskWriterError> {
        self.queue_final(WriteRequest {
            frame_type: FrameType::StackedPng {
                rgb8,
                width,
                height,
            },
            session: None,
            name_suffix: suffix,
            frame_number: stacked_count,
            metadata: FitsMetadata::new(),
            sensor_type: crate::camera::SensorType::Color,
            bayer_pattern: None,
        })
    }
}

#[derive(Debug, Clone, Copy)]
enum Enqueue {
    /// A raw frame: a camera never waits on the disk, so a full queue drops it.
    TurnAwayWhenFull,
    WaitForRoom,
}

/// A wait on the writer that ends once it has made no progress for [`STALL_PATIENCE`].
struct Patience {
    seen: u64,
    since: Instant,
}

impl Patience {
    fn new(handle: &DiskWriterHandle) -> Self {
        Self { seen: handle.activity.load(Ordering::SeqCst), since: Instant::now() }
    }

    fn check(&mut self, activity: &AtomicU64) -> Result<(), DiskWriterError> {
        let now = activity.load(Ordering::SeqCst);
        if now != self.seen {
            (self.seen, self.since) = (now, Instant::now());
        } else if self.since.elapsed() >= STALL_PATIENCE {
            return Err(DiskWriterError::Unresponsive);
        }
        Ok(())
    }
}

/// Prove `dir` takes writes by creating and removing a throwaway directory in it.
///
/// With session folders deferred to the first frame, this is the only point an unusable
/// disk reaches the observer before the capture runs: an SD card the kernel remounted
/// read-only, or a full one, passes `create_dir_all` on a `raw/` that already exists and
/// then fails every frame. One mkdir and rmdir per session, never per frame.
fn probe_writable(dir: &Path) -> std::io::Result<()> {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    std::fs::create_dir_all(dir)?;
    let probe = dir.join(format!(
        ".write-probe-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    std::fs::create_dir(&probe)?;
    std::fs::remove_dir(&probe)
}

/// A session path under `raw_dir` that no earlier session is already using.
///
/// The timestamp has one-second resolution and a session can roll faster than
/// that — flipping capture mode twice inside a second used to land back on the
/// first folder. `create_dir_all` succeeds silently on an existing directory, so
/// the two sessions merged, and for planetary `SerWriter::create` truncated the first one's `capture.ser`.
/// `issued` covers names handed out whose directory has no frame in it yet.
///
/// The counter goes *before* the suffix so the name still ends with the mode it names — `CaptureMode::from_session_dir_name` reads it with `ends_with`.
fn unused_session_path(
    raw_dir: &Path,
    timestamp: &str,
    name_suffix: &str,
    issued: impl Fn(&Path) -> bool,
) -> PathBuf {
    let free = |path: &Path| !path.exists() && !issued(path);
    let first = raw_dir.join(format!("{}{}", timestamp, name_suffix));
    if free(&first) {
        return first;
    }
    for n in 2..=u32::MAX {
        let candidate = raw_dir.join(format!("{}_{}{}", timestamp, n, name_suffix));
        if free(&candidate) {
            return candidate;
        }
    }
    first
}
