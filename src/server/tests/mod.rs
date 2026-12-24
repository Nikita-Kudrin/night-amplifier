//! Comprehensive tests for the server API endpoints
//!
//! Tests cover:
//! - Success paths for all endpoints
//! - Error handling and edge cases
//! - Concurrent access scenarios
//! - WebSocket functionality

mod helpers;

mod api_response;
mod cameras;
mod capabilities;
mod capture_start_stop;
mod capture_status;
mod events;
mod guide_camera;
mod indi;
mod mount;
mod image_stream_clients;
mod push_to_state;
mod routes;
mod server_config;
mod settings;
mod simulator;
mod state_management;
mod viewed_camera;
