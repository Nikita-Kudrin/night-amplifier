//! The binary as it is started: the folder it runs in, its port, and the browser.
#![cfg(target_os = "linux")]

use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use night_amplifier::session::state::{CaptureSettings, IndiServerMode};

/// Killed when the test ends, however it does.
struct Running(Child);

impl Drop for Running {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// A folder to start in, whose `xdg-open` only writes down the address. INDI is off: startup
/// detection would ask the network.
fn folder() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    let settings = CaptureSettings { indi_server_mode: IndiServerMode::Off, ..CaptureSettings::default() };
    std::fs::write(dir.path().join("settings.json"), serde_json::to_string(&settings).unwrap()).unwrap();
    let opener = dir.path().join("bin/xdg-open");
    std::fs::create_dir_all(opener.parent().unwrap()).unwrap();
    // Renamed into place, so a reader never sees it half written.
    std::fs::write(&opener, "#!/bin/sh\necho \"$1\" > opened.tmp\nmv opened.tmp opened\n").unwrap();
    std::fs::set_permissions(&opener, std::fs::Permissions::from_mode(0o755)).unwrap();
    dir
}

/// CI runs the tests from a nextest archive, unpacked where the build's own path is not.
fn binary() -> std::ffi::OsString {
    std::env::var_os("NEXTEST_BIN_EXE_night_amplifier").unwrap_or_else(|| env!("CARGO_BIN_EXE_night_amplifier").into())
}

fn night_amplifier(dir: &Path, args: &[&str]) -> Command {
    let mut command = Command::new(binary());
    command
        .args(args)
        .current_dir(dir)
        .env("PATH", format!("{}:{}", dir.join("bin").display(), std::env::var("PATH").unwrap()))
        .env("OTEL_ENABLED", "false")
        .stdout(Stdio::null());
    command
}

fn wait_for<T>(what: &str, mut look: impl FnMut() -> Option<T>) -> T {
    let since = Instant::now();
    loop {
        if let Some(found) = look() {
            return found;
        }
        assert!(since.elapsed() < Duration::from_secs(30), "no {what}");
        std::thread::sleep(Duration::from_millis(50));
    }
}

fn opened(dir: &Path) -> Option<String> {
    std::fs::read_to_string(dir.join("opened")).ok().map(|url| url.trim().to_string())
}

fn logged(dir: &Path, text: &str) -> bool {
    let Ok(logs) = std::fs::read_dir(dir.join("logs")) else { return false };
    logs.flatten().any(|log| std::fs::read_to_string(log.path()).is_ok_and(|log| log.contains(text)))
}

/// The second double-click: the first server still runs, unseen, and the page is what was
/// asked for.
#[tokio::test]
async fn the_browser_shows_the_server_also_when_it_runs_already() {
    let dir = folder();
    let _server = Running(night_amplifier(dir.path(), &["--open-browser", "0"]).spawn().unwrap());
    let url = wait_for("browser", || opened(dir.path()));
    let answer = reqwest::get(format!("{url}/api/capabilities")).await.expect("the address opened answers");
    assert!(answer.status().is_success());

    let again = folder();
    let port = url.rsplit(':').next().unwrap();
    let run = night_amplifier(again.path(), &["--open-browser", port]).status().unwrap();
    assert_eq!(run.code(), Some(1));
    assert_eq!(wait_for("browser", || opened(again.path())), url);
    assert!(logged(again.path(), "may be running already"));
}

#[test]
fn no_browser_opens_unasked() {
    let dir = folder();
    let _server = Running(night_amplifier(dir.path(), &["0"]).spawn().unwrap());
    wait_for("server", || logged(dir.path(), "Server listening").then_some(()));
    assert_eq!(opened(dir.path()), None);
    assert!(!logged(dir.path(), "browser"));
}

/// It was a panic with a note about backtraces. A file named `logs` stops root too.
#[test]
fn a_folder_that_takes_no_files_is_named() {
    let dir = folder();
    std::fs::write(dir.path().join("logs"), "").unwrap();
    let run = night_amplifier(dir.path(), &["0"]).stderr(Stdio::piped()).output().unwrap();
    let said = String::from_utf8_lossy(&run.stderr);
    assert_eq!(run.status.code(), Some(1), "{said}");
    assert!(said.contains(dir.path().canonicalize().unwrap().to_str().unwrap()) && !said.contains("panicked"), "{said}");
}
