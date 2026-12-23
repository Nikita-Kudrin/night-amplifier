//! Switching an INDI device on and reading it once its driver has defined it: a camera or
//! a mount, told apart by the property each defines only once connected.
//!
//! A CCD driver defines `CCD_INFO`, `CCD_EXPOSURE` and the frame BLOB only after
//! `CONNECTION.CONNECT`, and `CCD_CFA` after `CCD_INFO`. A refusal comes back as
//! `CONNECTION` in Alert, which only counts after our switch: an Alert left from an earlier
//! attempt is no verdict.

use std::time::Duration;

use thiserror::Error;
use tokio::sync::broadcast::{self, error::RecvError};

use crate::indi::client::{IndiClient, IndiEvent};
use crate::indi::device::{IndiDevice, CONNECTION};
use crate::indi::error::IndiError;
use crate::indi::xml::{IndiMessage, PropertyState, SwitchState};

/// No definition for this long, and a connected driver has defined all it will.
const DEFINITIONS_QUIET: Duration = Duration::from_millis(200);

/// How long a driver may take to open its device and define its properties.
const DEVICE_CONNECT_TIMEOUT: Duration = Duration::from_secs(15);

/// Why a device did not open. Its text is for the observer.
#[derive(Debug, Error)]
pub enum HandshakeError {
    #[error(transparent)]
    Link(#[from] IndiError),
    #[error("{0} did not connect")]
    TimedOut(String),
    /// The driver said no; `because` is its own reason, or empty.
    #[error("{device} refused to connect{because}")]
    Refused { device: String, because: String },
    #[error("{0} went away while connecting")]
    Gone(String),
}

/// The device as it reads once its driver holds it open. A driver defines what its hardware
/// has only after `CONNECTION.CONNECT`, so a device nothing has connected yet (no Ekos
/// session before ours) is switched on here, and any device is waited for until `ready` is
/// in, `CCD_INFO` for a camera: one connected a moment ago read 0x0 before.
pub async fn connect_device(client: &IndiClient, device: &IndiDevice, ready: &str) -> Result<IndiDevice, HandshakeError> {
    if !device.properties.contains_key(CONNECTION) {
        return Ok(device.clone());
    }
    let mut updates = client.updates();
    if !device.is_connected() {
        let switches = vec![("CONNECT", SwitchState::On), ("DISCONNECT", SwitchState::Off)];
        client.set_switch(&device.name, CONNECTION, switches).await?;
    }
    let deadline = tokio::time::Instant::now() + DEVICE_CONNECT_TIMEOUT;
    let mut reason = None;
    loop {
        if client.get_device(&device.name).await.is_some_and(|d| d.properties.contains_key(ready)) {
            return settled(client, &device.name, &mut updates, deadline).await;
        }
        if tokio::time::Instant::now() >= deadline {
            return Err(HandshakeError::TimedOut(device.name.clone()));
        }
        let Ok(update) = tokio::time::timeout(Duration::from_millis(25), updates.recv()).await else { continue };
        match connection_verdict(&device.name, update) {
            ConnectionVerdict::Failed(message) => {
                let because = message.or(reason).map(|m| format!(": {m}")).unwrap_or_default();
                return Err(HandshakeError::Refused { device: device.name.clone(), because });
            }
            ConnectionVerdict::Said(message) => reason = Some(message),
            ConnectionVerdict::Pending => {}
        }
    }
}

/// The device once its driver has stopped defining it: libindi defines `CCD_INFO` before
/// `CCD_CFA`, and a device read as `CCD_INFO` arrived was mono under load. Only this
/// device's definitions count, or another client's video stream kept it from settling.
async fn settled(
    client: &IndiClient,
    name: &str,
    updates: &mut broadcast::Receiver<IndiEvent>,
    deadline: tokio::time::Instant,
) -> Result<IndiDevice, HandshakeError> {
    let mut quiet_at = tokio::time::Instant::now() + DEFINITIONS_QUIET;
    loop {
        match tokio::time::timeout_at(quiet_at.min(deadline), updates.recv()).await {
            Err(_) | Ok(Err(RecvError::Closed)) => break,
            Ok(Ok(update)) if defines(&update, name) => quiet_at = tokio::time::Instant::now() + DEFINITIONS_QUIET,
            Ok(_) => {}
        }
    }
    client.get_device(name).await.ok_or_else(|| HandshakeError::Gone(name.to_string()))
}

fn defines(update: &IndiEvent, name: &str) -> bool {
    let IndiEvent::Message(update) = update else { return false };
    let device = match update {
        IndiMessage::DefNumberVector(v) => &v.device,
        IndiMessage::DefSwitchVector(v) => &v.device,
        IndiMessage::DefTextVector(v) => &v.device,
        IndiMessage::DefLightVector(v) => &v.device,
        IndiMessage::DefBlobVector(v) => &v.device,
        _ => return false,
    };
    device == name
}

enum ConnectionVerdict {
    Pending,
    /// The driver set `CONNECTION` to Alert after our switch, with its reason if it gave one.
    Failed(Option<String>),
    /// A `<message>` from the device: the reason a failure that follows may not repeat.
    Said(String),
}

/// What one update says about `device`'s connection. Only updates that arrive after the
/// switch count, so an Alert left over from an earlier attempt is no verdict.
fn connection_verdict(device: &str, update: Result<IndiEvent, RecvError>) -> ConnectionVerdict {
    match update {
        Ok(IndiEvent::Message(IndiMessage::SetSwitchVector(v)))
            if v.device == device && v.name == CONNECTION && v.state == Some(PropertyState::Alert) =>
        {
            ConnectionVerdict::Failed(v.message.filter(|m| !m.trim().is_empty()))
        }
        Ok(IndiEvent::Message(IndiMessage::Message(m)))
            if m.device.as_deref() == Some(device) && !m.message.trim().is_empty() =>
        {
            ConnectionVerdict::Said(m.message)
        }
        Ok(IndiEvent::Disconnected) | Err(RecvError::Closed) => {
            ConnectionVerdict::Failed(Some("the INDI server went away".to_string()))
        }
        _ => ConnectionVerdict::Pending,
    }
}
