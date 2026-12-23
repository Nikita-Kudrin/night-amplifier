//! INDI Client Library
//!
//! A device-agnostic, async client library for the Instrument Neutral
//! Distributed Interface (INDI) protocol.
//!
//! This module provides the core building blocks for connecting to an INDI
//! server, sending commands, and receiving property updates. It is designed
//! to be reusable across different device classes (cameras, mounts, focusers).

pub mod blob;
pub mod client;
pub mod connection;
pub mod device;
pub mod discovery;
pub mod error;
pub mod fits_decoder;
pub mod handshake;
pub mod probe;
pub mod xml;
pub mod xml_stream;
#[cfg(any(test, feature = "test-support"))]
pub mod testing;

pub use client::IndiClient;
pub use connection::IndiConnection;
pub use device::{IndiDevice, IndiProperty};
pub use error::{IndiError, Result};
pub use xml::PropertyState;
