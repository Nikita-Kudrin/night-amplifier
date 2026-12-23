//! Web server module for remote camera control and image streaming: REST API
//! (start/stop capture, settings), WebSocket streaming for live preview, WebSocket
//! events for status updates.
//!
//! ```no_run
//! use night_amplifier::server::{Server, ServerConfig};
//!
//! # async fn example() {
//! let server = Server::new(ServerConfig::default());
//! server.run().await.unwrap();
//! # }
//! ```

mod api;
mod dto;
mod embedded_assets;
mod embedded_manual;
pub mod error;
mod util;
mod ws;

#[cfg(test)]
#[path = "tests/mod.rs"]
mod tests;

pub use dto::*;
pub use error::ServerError;
pub use ws::*;

use crate::session::state::AppState;

use axum::{routing::get, Router};
use std::net::SocketAddr;
use std::sync::Arc;
use tower_http::cors::{Any, CorsLayer};
use tower_http::services::ServeDir;
use tracing::{info, warn};

/// Server configuration
#[derive(Debug, Clone)]
pub struct ServerConfig {
    /// Address to bind the server to
    pub bind_addr: SocketAddr,
    /// Path to static files directory (for frontend)
    pub static_dir: Option<String>,
    /// Enable CORS for cross-origin requests
    pub enable_cors: bool,
    /// Maximum WebSocket message size in bytes
    pub max_ws_message_size: usize,
}

impl Default for ServerConfig {
    fn default() -> Self {
        Self {
            bind_addr: SocketAddr::from(([0, 0, 0, 0], 9955)),
            static_dir: None,
            enable_cors: true,
            max_ws_message_size: 16 * 1024 * 1024, // 16MB
        }
    }
}

impl ServerConfig {
    /// Create a new server configuration
    pub fn new() -> Self {
        Self::default()
    }

    /// Set the bind address
    pub fn with_bind_addr(mut self, addr: SocketAddr) -> Self {
        self.bind_addr = addr;
        self
    }

    /// Set the port (keeps existing IP)
    pub fn with_port(mut self, port: u16) -> Self {
        self.bind_addr.set_port(port);
        self
    }

    /// Set the static files directory
    pub fn with_static_dir(mut self, dir: Option<String>) -> Self {
        self.static_dir = dir;
        self
    }

    /// Enable or disable CORS
    pub fn with_cors(mut self, enabled: bool) -> Self {
        self.enable_cors = enabled;
        self
    }
}

use crate::disk_writer::DiskWriter;

/// The main server struct
pub struct Server {
    config: ServerConfig,
    state: Arc<AppState>,
    disk_writer: Option<DiskWriter>,
}

/// Hands Push-To and the mount the ports they report through.
fn init_plugins(state: &Arc<AppState>) {
    if let Some(plugin) = state.plugins.push_to_solver() {
        plugin.init(state.push_to_announcer.clone());
    }
    crate::session::services::MountService::init(state);
}

impl Server {
    /// Create a new server with the given configuration
    pub fn new(config: ServerConfig) -> Self {
        let (mut state, disk_writer) = AppState::new();
        // Logging is initialized before the server, so this reads the level it settled on.
        state.set_debug_mode(tracing::enabled!(tracing::Level::DEBUG));
        let state_arc = Arc::new(state);

        init_plugins(&state_arc);

        Self {
            config,
            state: state_arc,
            disk_writer: Some(disk_writer),
        }
    }

    /// A server over a state the caller built and whose disk writer it runs: an external
    /// test binary serves the real routes over `AppState::new_for_testing`'s isolated state
    /// (`tests/indi_sim/server_tests.rs`), not the machine's cameras and settings.
    pub fn with_state(config: ServerConfig, state: Arc<AppState>) -> Self {
        init_plugins(&state);
        Self { config, state, disk_writer: None }
    }

    /// Create a new server with default configuration
    pub fn with_defaults() -> Self {
        Self::new(ServerConfig::default())
    }

    /// Get a reference to the application state
    pub fn state(&self) -> Arc<AppState> {
        Arc::clone(&self.state)
    }

    /// Build the router with all routes. Public so an external test binary can drive the
    /// real routes against its own plugin registry (`tests/ai_compute_api_test.rs`).
    pub fn build_router(&self) -> Router {
        let api_routes = api::create_router();

        let ws_routes = ws::routes();

        let manual_routes = Router::new().fallback(get(embedded_manual::serve_manual));

        let app = Router::new()
            .nest("/api", api_routes)
            .nest("/ws", ws_routes)
            .nest("/night-amplifier", manual_routes);

        // Add CORS if enabled
        let app = if self.config.enable_cors {
            let cors = CorsLayer::new()
                .allow_origin(Any)
                .allow_methods(Any)
                .allow_headers(Any);
            app.layer(cors)
        } else {
            app
        };

        // Serve static files: prefer filesystem (for development), fall back
        // to embedded assets (for distribution).
        let disk_index = self.config.static_dir.as_ref().and_then(|dir| {
            let index_path = std::path::Path::new(dir).join("index.html");
            if index_path.exists() {
                info!(directory = %dir, "Serving the frontend from disk");
                return Some((dir.clone(), index_path));
            }
            // Loud, because the request was explicit: someone passed --static-dir and
            // would otherwise be served the embedded bundle while believing they were
            // editing the served one.
            warn!(
                directory = %dir,
                "--static-dir has no index.html; serving the embedded frontend instead"
            );
            None
        });

        let app = match disk_index {
            Some((static_dir, index_path)) => {
                // Not `ServeFile::new(index_path)`: that answers a missing
                // `/assets/*.js` with HTML at status 200, which Chromium's strict MIME
                // check turns into a silently blank page. See `serve_disk_spa_fallback`.
                let spa = axum::routing::any(move |uri| {
                    embedded_assets::serve_disk_spa_fallback(uri, index_path.clone())
                });
                app.fallback_service(ServeDir::new(static_dir).fallback(spa))
            }
            None => app.fallback(embedded_assets::serve_embedded),
        };

        app.with_state(Arc::clone(&self.state))
    }

    /// Run the server
    pub async fn run(mut self) -> Result<(), ServerError> {
        // Spawn the disk writer on a dedicated OS thread so file I/O
        // never competes with the tokio blocking-thread pool.
        if let Some(disk_writer) = self.disk_writer.take() {
            std::thread::Builder::new()
                .name("disk-writer".into())
                .spawn(move || disk_writer.run())
                .expect("failed to spawn disk writer thread");
        }

        self.propagate_telescope_settings().await;

        // Before the listener: a stored result makes the first report already `Ready`,
        // and a fresh machine shows the benchmark overlay from the first page load.
        crate::render::denoise::ai::start_benchmark(&self.state.plugins);
        crate::session::events::spawn_ai_compute_watcher(
            self.state.events.clone(),
            self.state.plugins.clone(),
        );

        let app = self.build_router();
        let listener = tokio::net::TcpListener::bind(self.config.bind_addr)
            .await
            .map_err(|e| ServerError::BindFailed(e.to_string()))?;

        info!("Server listening on {}", self.config.bind_addr);

        // Connect info lets the image streams log which client asked for which size.
        axum::serve(
            listener,
            app.into_make_service_with_connect_info::<std::net::SocketAddr>(),
        )
            .await
            .map_err(|e| ServerError::ServeFailed(e.to_string()))?;

        Ok(())
    }

    /// Hand the persisted telescope configuration to the Push-To plugin at startup.
    ///
    /// `POST /api/settings` already does this on every change, but nothing did it on
    /// boot, so a fresh process ran with the solver's compiled-in default field of
    /// view until the user happened to touch a setting. On a narrow field that default
    /// is not merely imprecise — it is unusable, and the wasted attempt is what forces
    /// the slow blind fallback. `Server::new` cannot do it because reading settings is
    /// async; here it is, and settings are already loaded by `AppState::new`.
    async fn propagate_telescope_settings(&self) {
        if self.state.plugins.push_to_solver().is_none() {
            return;
        }

        let telescope = self.state.settings.snapshot().telescope.clone();
        if let Err(e) =
            crate::session::services::PushToService::set_telescope_settings(&self.state, telescope)
                .await
        {
            warn!(error = %e, "Could not apply telescope settings to the Push-To solver at startup");
        }
    }
}

// ServerError is now defined in error.rs module

// Note: Comprehensive tests are in the tests submodule (tests.rs)
