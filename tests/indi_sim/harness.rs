//! A real `indiserver` per test. Drivers start through its fifo (`start <exec> -n <name>`, as
//! INDI Web Manager starts them), so one test can run two cameras, a mount, or none.
//!
//! Hermetic: a free port, an abstract local socket (`-u`) and a `HOME` of its own — libindi
//! drivers read and write `~/.indi/<device>_config.xml` and `ParkData.xml`. indiserver
//! cannot bind one interface, so a simulator is reachable on the network while it runs.
//! Logs go to `target/tmp/indi-sim/<test>/indiserver.log`, kept when the test fails.

use std::io::Write;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::OnceLock;
use std::time::Duration;

use night_amplifier::camera::IndiEndpoint;
use night_amplifier::process::{ChildGuard, ExternalProcess};
use tokio::process::Command;
use tokio::time::Instant;

use super::sim_client::SimClient;

/// How long indiserver may take to listen, and a driver to define itself.
pub const READY_WITHIN: Duration = Duration::from_secs(15);

const MISSING: &str = "indiserver not found: install libindi (`apt install indi-bin`, or ppa:mutlaqja/ppa) \
                       or point NA_INDISERVER at the binary";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Driver {
    Ccd,
    Telescope,
    /// Another instance of a driver under a device name of its own (`-n`, `INDIDEV`).
    Named { exec: &'static str, device: &'static str },
}

/// A second CCD simulator, as a guide camera.
pub const GUIDE_CCD: Driver = Driver::Named { exec: "indi_simulator_ccd", device: "Guide Simulator" };

impl Driver {
    pub fn exec(self) -> &'static str {
        match self {
            Self::Ccd => "indi_simulator_ccd",
            Self::Telescope => "indi_simulator_telescope",
            Self::Named { exec, .. } => exec,
        }
    }

    pub fn device(self) -> &'static str {
        match self {
            Self::Ccd => "CCD Simulator",
            Self::Telescope => "Telescope Simulator",
            Self::Named { device, .. } => device,
        }
    }

    fn renamed(self) -> Option<&'static str> {
        match self {
            Self::Named { device, .. } => Some(device),
            _ => None,
        }
    }

    fn fifo_line(self, verb: &str) -> String {
        match self.renamed() {
            Some(name) => format!("{verb} {} -n \"{name}\"\n", self.exec()),
            None => format!("{verb} {}\n", self.exec()),
        }
    }
}

pub struct IndiSim {
    port: u16,
    dir: PathBuf,
    socket: String,
    drivers: Vec<Driver>,
    process: Option<ChildGuard>,
}

impl IndiSim {
    /// indiserver running no driver, as an idle INDI Web Manager leaves it.
    pub async fn idle() -> Self {
        Self::with(&[]).await
    }

    /// indiserver with `drivers` started, each once it has defined its device.
    pub async fn with(drivers: &[Driver]) -> Self {
        Self::with_programs(drivers, &[]).await
    }

    /// [`Self::with`], and `(name, shell script)` programs the drivers find on their `PATH`
    /// before any other: the CCD simulator asks one called `gsc` for its stars.
    pub async fn with_programs(drivers: &[Driver], programs: &[(&str, &str)]) -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let dir = run_dir(n);
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("home")).expect("create the simulator's home");
        make_fifo(&dir.join("fifo"));
        install(&dir.join("bin"), programs);
        let socket = format!("/tmp/na-indi-sim-{}-{n}", std::process::id());
        let mut sim = Self { port: 0, dir, socket, drivers: Vec::new(), process: None };
        sim.launch(None).await;
        for &driver in drivers {
            sim.start_driver(driver).await;
        }
        sim
    }

    pub fn port(&self) -> u16 {
        self.port
    }

    /// The endpoint as production opens it: the shipped definition and device waits.
    pub fn endpoint(&self) -> IndiEndpoint {
        IndiEndpoint::new("127.0.0.1", self.port)
    }

    pub fn home(&self) -> PathBuf {
        self.dir.join("home")
    }

    /// A client of its own: another program on the same server (Ekos, a control panel).
    pub async fn client(&self) -> SimClient {
        SimClient::connect(self.port).await
    }

    pub async fn start_driver(&mut self, driver: Driver) {
        self.write_fifo(&driver.fifo_line("start")).await;
        self.client().await.wait_for(driver.device(), "defined", READY_WITHIN, |d| d.has_driver_identity()).await;
        self.drivers.push(driver);
    }

    pub async fn stop_driver(&mut self, driver: Driver) {
        self.write_fifo(&driver.fifo_line("stop")).await;
        self.drivers.retain(|started| *started != driver);
        let client = self.client().await;
        let deadline = Instant::now() + READY_WITHIN;
        // The device goes a moment before indiserver reaps the process.
        while client.device(driver.device()).await.is_some() || self.driver_pid(driver).is_some() {
            assert!(Instant::now() < deadline, "{} still running after stop", driver.device());
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
    }

    /// SIGKILLs the driver, as a crash would; indiserver deletes its device and restarts it.
    pub fn kill_driver(&self, driver: Driver) {
        let pid = self.driver_pid(driver).unwrap_or_else(|| panic!("{} is not running", driver.device()));
        // SAFETY: `kill` takes a pid and a signal, no memory; the pid is our server's child.
        let killed = unsafe { libc::kill(pid as libc::pid_t, libc::SIGKILL) };
        assert_eq!(killed, 0, "kill {pid}: {}", std::io::Error::last_os_error());
    }

    /// The driver's process: indiserver's child running its executable, under its name.
    pub fn driver_pid(&self, driver: Driver) -> Option<u32> {
        let server = self.process.as_ref()?.process.as_ref()?.id()?;
        let children = std::fs::read_to_string(format!("/proc/{server}/task/{server}/children")).ok()?;
        children.split_whitespace().filter_map(|pid| pid.parse().ok()).find(|&pid| runs(pid, driver))
    }

    /// The driver's process once indiserver has restarted it after `crashed` died.
    pub async fn restarted(&self, driver: Driver, crashed: u32) -> u32 {
        let deadline = Instant::now() + READY_WITHIN;
        loop {
            match self.driver_pid(driver) {
                Some(pid) if pid != crashed => return pid,
                _ => assert!(Instant::now() < deadline, "{} was not restarted", driver.device()),
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
    }

    /// Ends the server and its drivers, and waits until the port is free.
    pub async fn kill(&mut self) {
        let Some(mut process) = self.process.take().and_then(|mut guard| guard.disarm()) else { return };
        let _ = process.kill().await;
        let _ = process.wait().await;
    }

    /// Starts the server again on the same port with the drivers it ran, as after a reboot.
    pub async fn restart(&mut self) {
        self.kill().await;
        self.launch(Some(self.port)).await;
        for driver in std::mem::take(&mut self.drivers) {
            self.start_driver(driver).await;
        }
    }

    pub fn log(&self) -> String {
        std::fs::read_to_string(self.dir.join("indiserver.log")).unwrap_or_default()
    }

    /// Listens on `port`, or on a free one: a port picked free may be taken before
    /// indiserver binds it (by another test's server), so that is retried.
    async fn launch(&mut self, port: Option<u16>) {
        for _ in 0..5 {
            self.port = port.unwrap_or_else(free_port);
            let logged = self.log().len();
            let mut guard = self.spawn();
            match self.listening(&mut guard, logged).await {
                Ok(()) => {
                    self.process = Some(guard);
                    return;
                }
                Err(Refused::InUse) if port.is_none() => eprintln!("indiserver lost port {}; retrying", self.port),
                Err(Refused::InUse) => panic!("port {} is taken\n{}", self.port, tail(&self.log())),
                Err(Refused::Failed(why)) => panic!("indiserver did not start on {}: {why}\n{}", self.port, tail(&self.log())),
            }
        }
        panic!("indiserver found no free port\n{}", tail(&self.log()));
    }

    /// Listening once it logs so (`-v`), which only the server that bound the port does: a
    /// connect alone may reach another test's server on a port both picked.
    async fn listening(&self, guard: &mut ChildGuard, logged: usize) -> Result<(), Refused> {
        let started = Instant::now();
        let deadline = started + READY_WITHIN;
        let bound = format!("listening to port {} ", self.port);
        loop {
            let log = self.log();
            let ours = log.get(logged..).unwrap_or_default();
            if ours.contains("bind:") || ours.contains("in use") {
                return Err(Refused::InUse);
            }
            if let Some(Ok(Some(status))) = guard.process.as_mut().map(|p| p.child.try_wait()) {
                return Err(Refused::Failed(format!("exited: {status}")));
            }
            if ours.contains(&bound) {
                return Ok(());
            }
            // An indiserver that words it otherwise: alive a while, unrefused, and answering.
            if started.elapsed() >= Duration::from_secs(3) && tokio::net::TcpStream::connect(("127.0.0.1", self.port)).await.is_ok() {
                return Ok(());
            }
            if Instant::now() >= deadline {
                return Err(Refused::Failed(format!("not listening within {READY_WITHIN:?}")));
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    }

    fn spawn(&self) -> ChildGuard {
        let log = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(self.dir.join("indiserver.log"))
            .expect("open the simulator's log");
        let mut command = Command::new(indiserver());
        command.args(["-v", "-p", &self.port.to_string(), "-f"]).arg(self.dir.join("fifo"));
        if takes_local_socket() {
            command.args(["-u", &self.socket]);
        }
        command
            .env("HOME", self.home())
            .env("PATH", driver_path(&self.dir.join("bin")))
            .current_dir(&self.dir)
            .stdin(Stdio::null())
            .stdout(log.try_clone().expect("share the log"))
            .stderr(log);
        ChildGuard::new(ExternalProcess::spawn_command(command).expect("spawn indiserver"))
    }

    /// indiserver holds its fifo open for reading, so a non-blocking open succeeds while
    /// it runs and fails (rather than hangs) without it. It listens a moment before it opens
    /// the fifo, so a refusal (`ENXIO`) is retried for a while.
    async fn write_fifo(&self, line: &str) {
        let deadline = Instant::now() + READY_WITHIN;
        let open = || std::fs::OpenOptions::new().write(true).custom_flags(libc::O_NONBLOCK).open(self.dir.join("fifo"));
        let mut fifo = loop {
            match open() {
                Ok(fifo) => break fifo,
                Err(e) if e.raw_os_error() == Some(libc::ENXIO) && Instant::now() < deadline => {
                    tokio::time::sleep(Duration::from_millis(20)).await;
                }
                Err(e) => panic!("indiserver is not reading its fifo: {e}\n{}", tail(&self.log())),
            }
        };
        fifo.write_all(line.as_bytes()).expect("write to the fifo");
    }
}

impl Drop for IndiSim {
    /// The process group is killed by its guard. A passing test's files go; a failing
    /// test keeps its log for CI to upload.
    fn drop(&mut self) {
        drop(self.process.take());
        if !std::thread::panicking() {
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }
}

/// `target/tmp/indi-sim/<test>-<pid>-<n>`: the test's name, as libtest names its thread.
fn run_dir(n: usize) -> PathBuf {
    let thread = std::thread::current();
    let test: String = thread
        .name()
        .unwrap_or("sim")
        .replace("::", "-")
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '_' })
        .collect();
    Path::new(env!("CARGO_TARGET_TMPDIR")).join("indi-sim").join(format!("{test}-{}-{n}", std::process::id()))
}

fn make_fifo(path: &Path) {
    let name = std::ffi::CString::new(path.as_os_str().as_bytes()).expect("a path without NUL");
    // SAFETY: `name` is a NUL-terminated path that outlives the call.
    let made = unsafe { libc::mkfifo(name.as_ptr(), 0o600) };
    assert_eq!(made, 0, "mkfifo {}: {}", path.display(), std::io::Error::last_os_error());
}

/// A port free now and never handed out before in this process; another process's
/// server may still take it first, which `launch` retries.
fn free_port() -> u16 {
    static GIVEN: std::sync::Mutex<Vec<u16>> = std::sync::Mutex::new(Vec::new());
    let mut given = GIVEN.lock().unwrap_or_else(|e| e.into_inner());
    loop {
        let port = std::net::TcpListener::bind("0.0.0.0:0").and_then(|l| l.local_addr()).expect("a free port").port();
        if !given.contains(&port) {
            given.push(port);
            return port;
        }
    }
}

enum Refused {
    /// Another server bound the port first.
    InUse,
    Failed(String),
}

/// Whether `pid` runs `driver`: its executable, and its `INDIDEV` if renamed (none if not).
fn runs(pid: u32, driver: Driver) -> bool {
    let cmdline = std::fs::read(format!("/proc/{pid}/cmdline")).unwrap_or_default();
    let exec = cmdline.split(|&b| b == 0).next().unwrap_or_default();
    if !exec.ends_with(driver.exec().as_bytes()) {
        return false;
    }
    let environ = std::fs::read(format!("/proc/{pid}/environ")).unwrap_or_default();
    let renamed = environ.split(|&b| b == 0).find_map(|var| var.strip_prefix(b"INDIDEV="));
    renamed == driver.renamed().map(str::as_bytes)
}

fn indiserver() -> &'static Path {
    static FOUND: OnceLock<PathBuf> = OnceLock::new();
    FOUND.get_or_init(|| {
        if let Some(path) = std::env::var_os("NA_INDISERVER") {
            return PathBuf::from(path);
        }
        let paths = std::env::var_os("PATH").unwrap_or_default();
        std::env::split_paths(&paths).map(|dir| dir.join("indiserver")).find(|p| p.is_file()).expect(MISSING)
    })
}

fn install(dir: &Path, programs: &[(&str, &str)]) {
    use std::os::unix::fs::PermissionsExt;
    std::fs::create_dir_all(dir).expect("create the simulator's bin");
    for (name, script) in programs {
        let path = dir.join(name);
        std::fs::write(&path, script).expect("write a program for the drivers");
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).expect("make it executable");
    }
}

/// `PATH` with the test's own programs first, then `NA_INDISERVER`'s directory, where its
/// drivers are.
fn driver_path(programs: &Path) -> std::ffi::OsString {
    let inherited = std::env::var_os("PATH").unwrap_or_default();
    let own = indiserver().parent().map(Path::to_path_buf);
    let dirs = std::iter::once(programs.to_path_buf()).chain(own).chain(std::env::split_paths(&inherited));
    std::env::join_paths(dirs).expect("a joinable PATH")
}

/// Whether this indiserver takes `-u` (libindi 2.x): without it, every server on the
/// machine would share `/tmp/indiserver`.
fn takes_local_socket() -> bool {
    static TAKES: OnceLock<bool> = OnceLock::new();
    *TAKES.get_or_init(|| {
        let help = std::process::Command::new(indiserver()).arg("--help").output().expect(MISSING);
        let text = String::from_utf8_lossy(&help.stderr) + String::from_utf8_lossy(&help.stdout);
        text.contains("-u path")
    })
}

pub fn tail(log: &str) -> String {
    let lines: Vec<&str> = log.lines().collect();
    lines[lines.len().saturating_sub(40)..].join("\n")
}
