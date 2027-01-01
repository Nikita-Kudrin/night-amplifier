//! Application entry point shared between Community and Pro binaries.
//!
//! Provides `run()` which handles argument parsing, logging setup, and server startup.
//! Pro callers pass a plugin registration closure; Community passes nothing.

use crate::logging::{init_logging, LogConfig};
use crate::server::{Server, ServerConfig};
#[cfg(feature = "telemetry")]
use crate::telemetry::TelemetryConfig;
use std::net::SocketAddr;
use std::time::Duration;
use tracing::{error, info, warn};

/// How long a shutdown waits for the captures to stop and their files to reach the disk:
/// inside systemd's default 90 s `TimeoutStopSec`, after which it kills the process anyway.
const SHUTDOWN_BUDGET: Duration = Duration::from_secs(75);

/// The version the binary reports — the release's, when `build-dist.sh` names one — set
/// by `main` before `run`.
pub static APP_VERSION: std::sync::OnceLock<String> = std::sync::OnceLock::new();

/// Pro's own `git describe`, set by the Pro binary: Community's build script sees only
/// Community's checkout, so a Pro build's commit was in no log.
pub static PRO_GIT: std::sync::OnceLock<&'static str> = std::sync::OnceLock::new();

/// [`APP_VERSION`], or this crate's own when `main` set none (tests).
fn app_version() -> &'static str {
    APP_VERSION.get().map_or(env!("CARGO_PKG_VERSION"), String::as_str)
}

/// Command line arguments
struct Args {
    port: u16,
    #[cfg(feature = "telemetry")]
    telemetry: bool,
    #[cfg(feature = "telemetry")]
    otlp_endpoint: Option<String>,
    indi_host: Option<String>,
    indi_port: Option<u16>,
    span_timings: bool,
    /// Serve the frontend from this directory instead of the bundle embedded at build
    /// time. Opt-in: see `Args::parse` for why it is not inferred.
    static_dir: Option<String>,
    /// Show the page once the server is up. The AppImage asks for it: a double-click has no
    /// window and no terminal to read the address from.
    open_browser: bool,
}

impl Args {
    fn parse() -> Self {
        let default_port = if std::path::Path::new("Cargo.toml").exists()
            || std::path::Path::new("web/index.html").exists()
        {
            9955u16
        } else {
            8844u16
        };
        Self::parse_from(
            std::env::args().skip(1),
            default_port,
            std::env::var("NIGHT_AMPLIFIER_STATIC_DIR").ok(),
        )
    }

    /// The argument logic, with the process environment passed in rather than read, so
    /// it can be tested without mutating globals shared by every other test.
    fn parse_from(
        args: impl Iterator<Item = String>,
        default_port: u16,
        env_static_dir: Option<String>,
    ) -> Self {
        let mut args = args;
        let mut port = default_port;
        #[cfg(feature = "telemetry")]
        let mut telemetry = TelemetryConfig::default_enabled();
        #[cfg(feature = "telemetry")]
        let mut otlp_endpoint = None;
        let mut indi_host = None;
        let mut indi_port = None;
        let mut span_timings = false;
        let mut static_dir = None;
        let mut open_browser = false;

        while let Some(arg) = args.next() {
            match arg.as_str() {
                "--help" | "-h" => {
                    Self::print_help();
                    std::process::exit(0);
                }
                "--span-timings" => span_timings = true,
                "--open-browser" => open_browser = true,
                #[cfg(feature = "telemetry")]
                "--telemetry" => telemetry = true,
                #[cfg(feature = "telemetry")]
                "--no-telemetry" => telemetry = false,
                #[cfg(feature = "telemetry")]
                "--otlp-endpoint" => {
                    otlp_endpoint = args.next();
                    if otlp_endpoint.is_none() {
                        eprintln!("Error: --otlp-endpoint requires a value");
                        std::process::exit(1);
                    }
                }
                "--static-dir" => {
                    static_dir = args.next();
                    if static_dir.is_none() {
                        eprintln!("Error: --static-dir requires a value");
                        std::process::exit(1);
                    }
                }
                "--indi-host" => {
                    indi_host = args.next();
                    if indi_host.is_none() {
                        eprintln!("Error: --indi-host requires a value");
                        std::process::exit(1);
                    }
                }
                "--indi-port" => {
                    if let Some(port_str) = args.next() {
                        if let Ok(p) = port_str.parse::<u16>() {
                            indi_port = Some(p);
                        } else {
                            eprintln!("Error: Invalid port for --indi-port: {}", port_str);
                            std::process::exit(1);
                        }
                    } else {
                        eprintln!("Error: --indi-port requires a value");
                        std::process::exit(1);
                    }
                }
                _ => {
                    if let Ok(p) = arg.parse::<u16>() {
                        port = p;
                    } else if !arg.starts_with('-') {
                        eprintln!("Warning: Unknown argument: {}", arg);
                    } else {
                        eprintln!("Error: Unknown option: {}", arg);
                        Self::print_help();
                        std::process::exit(1);
                    }
                }
            }
        }

        if let Err(e) = check_indi_args(indi_host.as_deref(), indi_port) {
            eprintln!("Error: {e}");
            std::process::exit(1);
        }

        // Opt-in, and never inferred from the working directory.
        //
        // This used to be hardcoded to `web`, which meant that running the binary
        // anywhere near a checkout served the Vite *source* template — the one that
        // loads `/src/main.ts` and untransformed `.vue` files — in place of the built
        // bundle, for a frontend that could not start. Nothing depends on it: `npm run
        // dev` serves the UI from Vite and proxies `/api` and `/ws` here, so the
        // embedded bundle is the right default for every way the server is actually run.
        let static_dir = static_dir.or(env_static_dir);

        Self {
            port,
            #[cfg(feature = "telemetry")]
            telemetry,
            #[cfg(feature = "telemetry")]
            otlp_endpoint,
            indi_host,
            indi_port,
            span_timings,
            static_dir,
            open_browser,
        }
    }

    fn print_help() {
        println!("Night Amplifier - EAA Live Stacking Server");
        println!();
        println!("Usage: night_amplifier [OPTIONS] [PORT]");
        println!();
        println!("Arguments:");
        println!(
            "  [PORT]              Server port (default: 9955, or 8844 in distribution binary)"
        );
        println!();
        println!("Options:");
        println!("  -h, --help          Show this help message");
        println!("  --open-browser      Open the app in this computer's browser");
        println!(
            "  --span-timings      Log per-stage durations (capture, debayer, stack, render, encode)"
        );
        #[cfg(feature = "telemetry")]
        {
            println!(
                "  --telemetry         Enable OpenTelemetry tracing (default in debug builds)"
            );
            println!("  --no-telemetry      Disable OpenTelemetry tracing");
            println!("  --otlp-endpoint URL OTLP endpoint URL (default: http://localhost:4317)");
        }
        #[cfg(not(feature = "telemetry"))]
        {
            println!();
            println!("Note: OpenTelemetry support not compiled in. Build with --features telemetry to enable.");
        }
        println!();
        println!("  --indi-host HOST    INDI server host, saved as the manual server");
        println!("  --indi-port PORT    INDI server port, saved as the manual server");
        println!(
            "  --static-dir DIR    Serve the frontend from DIR (must contain index.html)"
        );
        println!(
            "                      instead of the bundle embedded at build time."
        );
        println!(
            "                      Also settable via NIGHT_AMPLIFIER_STATIC_DIR."
        );
    }
}

/// Best-effort startup check: warn immediately if the configured OTLP
/// endpoint isn't reachable, rather than letting the user discover it later
/// from an empty Jaeger UI and a stream of repeated background export
/// failures (`BatchSpanProcessor.ExportError`, once per batch, forever).
/// Telemetry stays enabled either way — the collector may come up shortly
/// after this check, and the OTLP client already retries on its own; this
/// only makes the "nothing is arriving" case obvious right away instead of
/// having to infer it from silence.
#[cfg(feature = "telemetry")]
async fn check_otlp_reachable(endpoint: &str) {
    let Some((host, port)) = parse_host_port(endpoint) else {
        return;
    };
    let connect = tokio::net::TcpStream::connect((host.as_str(), port));
    match tokio::time::timeout(std::time::Duration::from_millis(500), connect).await {
        Ok(Ok(_)) => {}
        Ok(Err(e)) => tracing::warn!(
            endpoint,
            error = %e,
            "OTLP collector unreachable — traces/metrics will not export until it is. \
             Set --otlp-endpoint or OTEL_EXPORTER_OTLP_ENDPOINT if it runs on a different host \
             than this app (the default only works when both are on the same machine)."
        ),
        Err(_) => tracing::warn!(
            endpoint,
            "OTLP collector did not respond within 500ms — traces/metrics may not export. \
             Set --otlp-endpoint or OTEL_EXPORTER_OTLP_ENDPOINT if it runs on a different host \
             than this app (the default only works when both are on the same machine)."
        ),
    }
}

/// Extract `(host, port)` from an OTLP endpoint URL like `http://host:4317`.
/// Deliberately simple string parsing rather than a full URL parser — good
/// enough for the plain `scheme://host:port` shape this endpoint always has
/// in practice. Does not handle bracketed IPv6 literals.
#[cfg(feature = "telemetry")]
fn parse_host_port(endpoint: &str) -> Option<(String, u16)> {
    let without_scheme = endpoint
        .split_once("://")
        .map(|(_, rest)| rest)
        .unwrap_or(endpoint);
    let host_port = without_scheme.split('/').next()?;
    let (host, port_str) = host_port.rsplit_once(':')?;
    let port = port_str.parse().ok()?;
    Some((host.to_string(), port))
}

/// What the startup system report needs from the application (`system_info::AppContext`).
fn startup_context(args: &Args, log_dir: std::path::PathBuf) -> crate::system_info::AppContext {
    crate::system_info::AppContext {
        port: args.port,
        static_dir: args.static_dir.clone(),
        log_dir,
        settings_file: crate::session::settings_persistence::DEFAULT_SETTINGS_FILE.into(),
        pro_active: crate::license::is_pro_active(),
        plugins: crate::plugins::Plugins::installed().registered(),
        frame_queue_budget_bytes: crate::session::capture::channel::frame_queue_budget_bytes(),
        build: crate::system_info::BuildFacts {
            version: app_version(),
            git: option_env!("NIGHT_AMPLIFIER_GIT_DESCRIBE").unwrap_or("unknown"),
            pro_git: PRO_GIT.get().copied(),
            target: option_env!("NIGHT_AMPLIFIER_TARGET").unwrap_or("unknown"),
            target_cpu: option_env!("NIGHT_AMPLIFIER_TARGET_CPU").unwrap_or("unknown"),
            rustc: option_env!("NIGHT_AMPLIFIER_RUSTC_VERSION").unwrap_or("unknown"),
        },
    }
}

/// Run the Night Amplifier server with `plugins` — [`Plugins::none`] for Community, Pro's
/// set for Pro — and the edition's licence and notice (About, the EULA gate). Installed
/// before anything else, so every later reader sees them.
///
/// [`Plugins::none`]: crate::plugins::Plugins::none
pub async fn run(plugins: crate::plugins::Plugins, license_texts: crate::license_texts::LicenseTexts) {
    let args = Args::parse();

    crate::plugins::install(plugins);
    crate::license_texts::install(license_texts);

    // Build logging configuration
    #[cfg(feature = "telemetry")]
    let (log_config, telemetry_endpoint) = {
        // `from_env()` picks up `OTEL_EXPORTER_OTLP_ENDPOINT` /
        // `OTEL_SERVICE_NAME` / `OTEL_ENABLED`; `--otlp-endpoint` overrides on
        // top when given — CLI > env > default.
        let telemetry_config = if args.telemetry {
            let mut config = TelemetryConfig::from_env().with_enabled(true);
            // Cloned: `args` is borrowed again for the startup report below
            if let Some(endpoint) = args.otlp_endpoint.clone() {
                config = config.with_endpoint(endpoint);
            }
            Some(config)
        } else {
            None
        };

        // Captured here (before `with_telemetry` consumes `telemetry_config`)
        // so `check_otlp_reachable` can be called *after* `init_logging()`
        // below — calling it here, before any subscriber exists, would mean
        // its `warn!` has nothing to record it and is silently dropped.
        let endpoint = telemetry_config.as_ref().map(|c| c.endpoint.clone());

        let log_config = LogConfig::default()
            .with_telemetry(telemetry_config)
            .with_span_events(args.span_timings);
        (log_config, endpoint)
    };

    #[cfg(not(feature = "telemetry"))]
    let log_config = LogConfig::default().with_span_events(args.span_timings);

    // Initialize logging - keep the guard alive for the duration of main
    let log_dir = log_config.log_dir.clone();
    let _log_guard = match init_logging(log_config) {
        Ok(guard) => guard,
        Err(e) => {
            eprintln!("{}", cannot_keep_files(&std::env::current_dir().unwrap_or_default(), &e));
            std::process::exit(1);
        }
    };

    info!(version = app_version(), "========== Night Amplifier - EAA Live Stacking Server is starting");
    crate::system_info::log_startup_report(startup_context(&args, log_dir)).await;

    if args.span_timings {
        info!("Span timings enabled - per-stage durations are logged on span close");
    }

    #[cfg(feature = "telemetry")]
    if args.telemetry {
        info!("OpenTelemetry tracing and metrics enabled");
        info!("View traces at http://localhost:16686 (Jaeger), metrics at http://localhost:9090 (Prometheus) or http://localhost:3000 (Grafana)");
        info!("Start the full stack: docker compose -f docker-compose.telemetry.yml up -d");
        if let Some(endpoint) = telemetry_endpoint {
            check_otlp_reachable(&endpoint).await;
        }
    }

    let port = args.port;

    let addr = SocketAddr::from(([0, 0, 0, 0], port));

    let config = ServerConfig::new()
        .with_bind_addr(addr)
        .with_static_dir(args.static_dir.clone());

    info!("Starting server on http://{}", addr);
    info!("API endpoints:");
    info!("  GET  /api/cameras          - List available cameras");
    info!("  POST /api/cameras/:id/connect    - Connect to camera");
    info!("  POST /api/cameras/:id/disconnect - Disconnect camera");
    info!("  POST /api/capture/start    - Start capture session");
    info!("  POST /api/capture/stop     - Stop capture session");
    info!("  GET  /api/capture/status   - Get capture status");
    info!("  GET  /api/settings         - Get current settings");
    info!("  POST /api/settings         - Update settings");
    info!("WebSocket endpoints:");
    info!("  WS   /ws/stream            - Live image stream");
    info!("  WS   /ws/events            - Server events");

    let server = Server::new(config);

    let listener = match server.bind().await {
        Ok(listener) => listener,
        Err(e) => {
            error!("{e}. Night Amplifier may be running already; to use another port, give it as an argument");
            // Most likely a second double-click, and the page is what it was for.
            if args.open_browser {
                crate::browser::open(port);
            }
            drop(_log_guard);
            std::process::exit(1);
        }
    };
    if args.open_browser {
        crate::browser::open(listener.local_addr().map_or(port, |bound| bound.port()));
    }

    server.state().settings.update(|settings| apply_cli_indi_override(settings, &args));
    #[cfg(feature = "indi")]
    crate::session::services::IndiService::spawn_startup_detection(&server.state());
    crate::session::services::MountService::spawn_startup_attach(&server.state());

    let state = server.state();
    tokio::select! {
        served = server.run(listener) => {
            if let Err(e) = served {
                error!("Server error: {}", e);
                std::process::exit(1);
            }
        }
        () = shutdown_signal() => {
            info!("Shutting down: stopping the cameras and saving to disk (a second signal exits at once)");
            tokio::select! {
                () = crate::session::services::CaptureService::shut_down(&state, SHUTDOWN_BUDGET) => info!("Shut down"),
                () = shutdown_signal() => warn!("Second signal: exiting without waiting for the captures"),
            }
            // Not a return: the runtime's drop waits on every blocking task, and a vendor
            // call stuck in one would hold the exit past systemd's patience.
            drop(_log_guard);
            std::process::exit(0);
        }
    }
}

/// What a start in a folder that takes no files says, in place of a panic's backtrace note.
fn cannot_keep_files(folder: &std::path::Path, error: &crate::logging::LoggingError) -> String {
    format!(
        "Night Amplifier keeps its settings, captures and logs in the folder it is started from, \
         and cannot write to {}.\nStart it from a folder you can write to. ({error})",
        folder.display()
    )
}

/// What `--indi-host`/`--indi-port` may name: the API's rule, or a run saved a server
/// (`""`, `indi://pi`) the settings page refuses.
fn check_indi_args(host: Option<&str>, port: Option<u16>) -> Result<(), String> {
    if let Some(host) = host.map(str::trim) {
        if !crate::session::state::is_valid_indi_host(host) {
            return Err(format!("--indi-host {host:?}: {}", crate::session::state::INVALID_INDI_HOST));
        }
    }
    if port == Some(0) {
        return Err("--indi-port must be 1-65535".to_string());
    }
    Ok(())
}

/// `--indi-host`/`--indi-port` name the server by hand, so startup detection keeps it. It
/// is saved like a server typed on the settings page, so later runs without the flags
/// keep it in Manual; switch Settings → INDI server back to Automatic to detect again.
fn apply_cli_indi_override(settings: &mut crate::session::state::CaptureSettings, args: &Args) {
    if args.indi_host.is_none() && args.indi_port.is_none() {
        return;
    }
    if let Some(host) = &args.indi_host {
        settings.indi_server_host = host.trim().to_string();
    }
    if let Some(port) = args.indi_port {
        settings.indi_server_port = port;
    }
    settings.indi_server_mode = crate::session::state::IndiServerMode::Manual;
}

/// Ctrl-C, or `SIGTERM` from `systemctl stop` and a system shutdown. A handler that cannot
/// be installed waits for ever, so it never reads as a signal.
async fn shutdown_signal() {
    let interrupt = async {
        if tokio::signal::ctrl_c().await.is_err() {
            std::future::pending::<()>().await;
        }
    };
    #[cfg(unix)]
    let terminate = async {
        match tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
            Ok(mut terminate) => drop(terminate.recv().await),
            Err(_) => std::future::pending::<()>().await,
        }
    };
    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();
    tokio::select! {
        () = interrupt => {}
        () = terminate => {}
    }
}

#[cfg(test)]
mod tests {
    use super::{apply_cli_indi_override, check_indi_args, Args};
    use crate::session::state::{CaptureSettings, IndiServerMode};

    #[test]
    fn a_cli_indi_server_is_manual() {
        let mut settings = CaptureSettings::default();
        apply_cli_indi_override(&mut settings, &parse(&["--indi-host", "pi.lan", "--indi-port", "7625"], None));
        assert_eq!(
            (settings.indi_server_mode, settings.indi_server_host.as_str(), settings.indi_server_port),
            (IndiServerMode::Manual, "pi.lan", 7625)
        );

        let mut settings = CaptureSettings::default();
        apply_cli_indi_override(&mut settings, &parse(&["--indi-port", "7700"], None));
        assert_eq!((settings.indi_server_mode, settings.indi_server_port), (IndiServerMode::Manual, 7700));
    }

    #[test]
    fn cli_indi_arguments_follow_the_api_s_rule() {
        assert!(check_indi_args(Some("pi.lan"), Some(7625)).is_ok());
        assert!(check_indi_args(Some(" fe80::1 "), None).is_ok());
        assert!(check_indi_args(None, None).is_ok());
        for host in ["", "  ", "indi://pi", "pi lan"] {
            assert!(check_indi_args(Some(host), None).is_err(), "{host:?}");
        }
        assert!(check_indi_args(None, Some(0)).is_err());
    }

    #[test]
    fn no_cli_indi_server_leaves_the_mode_alone() {
        let mut settings = CaptureSettings { indi_server_mode: IndiServerMode::Off, ..CaptureSettings::default() };
        apply_cli_indi_override(&mut settings, &parse(&["8080"], None));
        assert_eq!(settings.indi_server_mode, IndiServerMode::Off);
    }

    fn parse(argv: &[&str], env_static_dir: Option<&str>) -> Args {
        Args::parse_from(
            argv.iter().map(|s| s.to_string()),
            9955,
            env_static_dir.map(str::to_string),
        )
    }

    /// The regression this flag exists for. `static_dir` was hardcoded to `web`, so a
    /// binary run from anywhere near a checkout served the Vite *source* template —
    /// which loads `/src/main.ts` and untransformed `.vue` files — instead of the
    /// embedded bundle, and the frontend never started. Nothing may infer it.
    #[test]
    fn the_frontend_is_embedded_unless_asked_otherwise() {
        assert!(parse(&[], None).static_dir.is_none());
        assert!(parse(&["8080"], None).static_dir.is_none());
    }

    #[test]
    fn static_dir_comes_from_the_flag() {
        assert_eq!(
            parse(&["--static-dir", "web/dist"], None).static_dir.as_deref(),
            Some("web/dist")
        );
    }

    #[test]
    fn static_dir_falls_back_to_the_environment() {
        assert_eq!(
            parse(&[], Some("/srv/ui")).static_dir.as_deref(),
            Some("/srv/ui")
        );
    }

    /// An explicit flag outranks an environment variable someone's shell profile set.
    #[test]
    fn the_flag_outranks_the_environment() {
        assert_eq!(
            parse(&["--static-dir", "web/dist"], Some("/srv/ui"))
                .static_dir
                .as_deref(),
            Some("web/dist")
        );
    }

    /// The flag must not swallow a following argument's meaning.
    #[test]
    fn static_dir_does_not_disturb_other_arguments() {
        let args = parse(&["--static-dir", "web/dist", "8080"], None);
        assert_eq!(args.static_dir.as_deref(), Some("web/dist"));
        assert_eq!(args.port, 8080);
    }
}
