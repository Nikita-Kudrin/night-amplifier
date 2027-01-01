//! The app's page in the browser of the computer it runs on.

use std::process::Stdio;

use tracing::{info, warn};

#[cfg(windows)]
const OPENER: [&str; 2] = ["rundll32", "url.dll,FileProtocolHandler"];
#[cfg(target_os = "macos")]
const OPENER: [&str; 1] = ["open"];
#[cfg(not(any(windows, target_os = "macos")))]
const OPENER: [&str; 1] = ["xdg-open"];

/// Shows the server on `port` to whoever started it. No browser is no error: the page is
/// mostly read from another device.
pub fn open(port: u16) {
    let url = format!("http://localhost:{port}");
    let [program, args @ ..] = &OPENER;
    let mut command = tokio::process::Command::new(program);
    command.args(args).arg(&url).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    // Out of the terminal's Ctrl+C, which would close a browser this started with the server.
    #[cfg(unix)]
    command.process_group(0);
    match command.spawn() {
        // Dropped, not awaited: tokio reaps it, and it may live as long as the browser.
        Ok(_) => info!(url, "Opening the browser"),
        Err(e) => warn!(url, error = %e, "Could not open a browser"),
    }
}
