//! INDI Client

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, Weak};
use std::time::Duration;
use tokio::sync::{broadcast, mpsc, RwLock};
use tracing::warn;

use crate::indi::connection::{BufferLimit, IndiConnection};
use crate::indi::device::{IndiDevice, IndiProperty};
use crate::indi::error::{IndiError, Result};
use crate::indi::xml::{
    BlobEnable, EnableBlob, GetProperties, IndiMessage, NewNumber, NewNumberVector, NewSwitch,
    NewSwitchVector, NewText, NewTextVector, PropertyState, SwitchState, READ_ONLY,
};

/// Room for a burst of property updates around a frame: messages are small (a BLOB's bytes
/// are shared), and a watcher that falls this far behind loses what it skipped.
const UPDATES_CAPACITY: usize = 1024;

/// What a client's watchers hear: every message from the server, then the connection's end.
#[derive(Debug, Clone)]
pub enum IndiEvent {
    Message(IndiMessage),
    /// The connection ended: closed by either side, reset, or failed.
    Disconnected,
}

/// The connection every clone of a client shares. `generation` tells a connection's reader
/// task whether a newer connection has replaced the one it reports the end of.
#[derive(Debug, Default)]
struct Link {
    connection: Option<IndiConnection>,
    generation: u64,
}

#[derive(Debug, Clone)]
pub struct IndiClient {
    devices: Arc<RwLock<HashMap<String, IndiDevice>>>,
    link: Arc<Mutex<Link>>,
    updates_tx: broadcast::Sender<IndiEvent>,
    buffer_limit: BufferLimit,
}

impl Default for IndiClient {
    fn default() -> Self {
        Self::new()
    }
}

impl IndiClient {
    pub fn new() -> Self {
        Self::with_buffer_limit(BufferLimit::default())
    }

    pub fn with_buffer_limit(buffer_limit: BufferLimit) -> Self {
        let (updates_tx, _) = broadcast::channel(UPDATES_CAPACITY);
        Self {
            devices: Arc::new(RwLock::new(HashMap::new())),
            link: Arc::default(),
            updates_tx,
            buffer_limit,
        }
    }

    pub async fn connect(&mut self, host: &str, port: u16, timeout: Duration) -> Result<()> {
        self.disconnect().await;
        let (msg_tx, mut msg_rx) = mpsc::channel(100);
        let connection = IndiConnection::connect(host, port, timeout, msg_tx, self.buffer_limit.clone()).await?;
        let generation = {
            let mut link = self.link();
            link.generation += 1;
            link.connection = Some(connection.clone());
            link.generation
        };

        // Weak: the link owns this task through the connection, and the last clone of the
        // client dropped must drop the connection with it.
        let (devices, link, updates_tx) = (self.devices.clone(), Arc::downgrade(&self.link), self.updates_tx.clone());
        let reader = tokio::spawn(async move {
            loop {
                match msg_rx.recv().await {
                    Some(Ok(msg)) => {
                        apply_message(&mut *devices.write().await, &msg);
                        let _ = updates_tx.send(IndiEvent::Message(msg));
                    }
                    Some(Err(e)) => {
                        warn!("INDI client lost its server: {e}");
                        break;
                    }
                    None => break,
                }
            }
            connection_lost(&link, generation, &updates_tx);
        });
        connection.adopt(reader.abort_handle());

        let req = GetProperties {
            version: "1.7".to_string(),
            device: None,
            name: None,
        };
        self.send_message(&req).await?;

        Ok(())
    }

    /// Lets one BLOB hold a whole frame of this size, on this connection and any it opens
    /// later.
    pub fn fit_frame(&self, width: u32, height: u32, bits_per_pixel: u32) {
        self.buffer_limit.fit_frame(width, height, bits_per_pixel);
    }

    pub fn buffer_limit(&self) -> usize {
        self.buffer_limit.get()
    }

    pub async fn is_connected(&self) -> bool {
        self.link().connection.is_some()
    }

    /// Closes the connection for this client and every clone of it, and tells its watchers.
    /// Returns once what was sent before has gone out (`IndiConnection::close`).
    pub async fn disconnect(&mut self) {
        let connection = {
            let mut link = self.link();
            link.generation += 1;
            link.connection.take()
        };
        if let Some(connection) = connection {
            let _ = self.updates_tx.send(IndiEvent::Disconnected);
            connection.close().await;
        }
        self.devices.write().await.clear();
    }

    pub async fn get_device(&self, name: &str) -> Option<IndiDevice> {
        self.devices.read().await.get(name).cloned()
    }

    pub async fn list_devices(&self) -> Vec<IndiDevice> {
        self.devices.read().await.values().cloned().collect()
    }

    pub async fn send_message<T: serde::Serialize>(&self, msg: &T) -> Result<()> {
        let connection = self.link().connection.clone();
        match connection {
            Some(connection) => connection.send_message(msg).await,
            None => Err(IndiError::Disconnected),
        }
    }

    pub async fn enable_blob(
        &self,
        device: &str,
        property: Option<&str>,
        rule: BlobEnable,
    ) -> Result<()> {
        let req = EnableBlob {
            device: device.to_string(),
            name: property.map(|s| s.to_string()),
            value: rule,
        };
        self.send_message(&req).await
    }

    pub async fn set_number(
        &self,
        device: &str,
        property: &str,
        elements: Vec<(&str, f64)>,
    ) -> Result<()> {
        let req = NewNumberVector {
            device: device.to_string(),
            name: property.to_string(),
            elements: elements
                .into_iter()
                .map(|(n, v)| NewNumber {
                    name: n.to_string(),
                    value: v,
                })
                .collect(),
        };
        self.send_message(&req).await
    }

    pub async fn set_switch(
        &self,
        device: &str,
        property: &str,
        elements: Vec<(&str, SwitchState)>,
    ) -> Result<()> {
        let req = NewSwitchVector {
            device: device.to_string(),
            name: property.to_string(),
            elements: elements
                .into_iter()
                .map(|(n, v)| NewSwitch {
                    name: n.to_string(),
                    value: v,
                })
                .collect(),
        };
        self.send_message(&req).await
    }

    pub async fn set_text(&self, device: &str, property: &str, elements: Vec<(&str, &str)>) -> Result<()> {
        let req = NewTextVector {
            device: device.to_string(),
            name: property.to_string(),
            elements: elements
                .into_iter()
                .map(|(name, value)| NewText { name: name.to_string(), value: value.to_string() })
                .collect(),
        };
        self.send_message(&req).await
    }

    /// Every message the server sends from now on, then [`IndiEvent::Disconnected`].
    pub fn updates(&self) -> broadcast::Receiver<IndiEvent> {
        self.updates_tx.subscribe()
    }

    /// Every BLOB `device` sends on `property` from now on. Taken before an exposure is
    /// triggered, so a frame that arrives before the first wait is not lost.
    pub fn watch_blobs(&self, device: &str, property: &str) -> BlobWatch {
        BlobWatch {
            updates: self.updates_tx.subscribe(),
            device: device.to_string(),
            property: property.to_string(),
        }
    }

    fn link(&self) -> MutexGuard<'_, Link> {
        self.link.lock().unwrap_or_else(|e| e.into_inner())
    }
}

/// The reader of connection `generation` ended: unless a disconnect or a newer connection
/// came first, the client is no longer connected, and its watchers are told. A reset used
/// to be logged and nothing else: the client read as connected, every capture waited out
/// its stall budget.
fn connection_lost(link: &Weak<Mutex<Link>>, generation: u64, updates_tx: &broadcast::Sender<IndiEvent>) {
    let Some(link) = link.upgrade() else { return };
    let lost = {
        let mut link = link.lock().unwrap_or_else(|e| e.into_inner());
        (link.generation == generation).then(|| link.connection.take()).flatten()
    };
    if lost.is_some() {
        let _ = updates_tx.send(IndiEvent::Disconnected);
    }
}

/// Folds one message into the device model: a `def*` (re)defines, a `set*` moves only
/// what was defined, a `delProperty` removes. Shared with the server probe.
pub fn apply_message(devs: &mut HashMap<String, IndiDevice>, msg: &IndiMessage) {
    match msg {
        IndiMessage::DefNumberVector(v) => {
            let elements = by_name(&v.elements, |el| &el.name);
            let property = IndiProperty::Number { state: v.state.clone(), read_only: v.perm == READ_ONLY, elements };
            define(devs, &v.device, &v.name, property);
        }
        IndiMessage::DefSwitchVector(v) => {
            let elements = by_name(&v.elements, |el| &el.name);
            let (state, rule) = (v.state.clone(), v.rule.clone());
            define(devs, &v.device, &v.name, IndiProperty::Switch { state, rule, read_only: v.perm == READ_ONLY, elements });
        }
        IndiMessage::DefTextVector(v) => {
            let elements = by_name(&v.elements, |el| &el.name);
            let property = IndiProperty::Text { state: v.state.clone(), elements };
            define(devs, &v.device, &v.name, property);
        }
        IndiMessage::DefLightVector(v) => {
            let elements = by_name(&v.elements, |el| &el.name);
            let property = IndiProperty::Light { state: v.state.clone(), elements };
            define(devs, &v.device, &v.name, property);
        }
        IndiMessage::DefBlobVector(v) => {
            let elements = by_name(&v.elements, |el| &el.name);
            let property = IndiProperty::Blob { state: v.state.clone(), elements };
            define(devs, &v.device, &v.name, property);
        }
        IndiMessage::SetNumberVector(v) => {
            let property = defined(devs, &v.device, &v.name);
            if let Some(IndiProperty::Number { state, elements, .. }) = property {
                update_state(state, &v.state);
                for el in &v.elements {
                    if let Some(def) = elements.get_mut(&el.name) {
                        def.value = el.value;
                        def.min = el.min.unwrap_or(def.min);
                        def.max = el.max.unwrap_or(def.max);
                        def.step = el.step.unwrap_or(def.step);
                    }
                }
            }
        }
        IndiMessage::SetSwitchVector(v) => {
            let property = defined(devs, &v.device, &v.name);
            if let Some(IndiProperty::Switch { state, elements, .. }) = property {
                update_state(state, &v.state);
                for el in &v.elements {
                    if let Some(def) = elements.get_mut(&el.name) {
                        def.value = el.value.clone();
                    }
                }
            }
        }
        IndiMessage::SetTextVector(v) => {
            let property = defined(devs, &v.device, &v.name);
            if let Some(IndiProperty::Text { state, elements }) = property {
                update_state(state, &v.state);
                for el in &v.elements {
                    if let Some(def) = elements.get_mut(&el.name) {
                        def.value = el.value.clone();
                    }
                }
            }
        }
        IndiMessage::SetLightVector(v) => {
            let property = defined(devs, &v.device, &v.name);
            if let Some(IndiProperty::Light { state, elements }) = property {
                update_state(state, &v.state);
                for el in &v.elements {
                    if let Some(def) = elements.get_mut(&el.name) {
                        def.value = el.value.clone();
                    }
                }
            }
        }
        IndiMessage::DelProperty(v) => match &v.name {
            Some(name) => {
                if let Some(dev) = devs.get_mut(&v.device) {
                    dev.properties.remove(name);
                }
            }
            // Delete entire device
            None => {
                devs.remove(&v.device);
            }
        },
        _ => {}
    }
}

fn update_state(state: &mut PropertyState, update: &Option<PropertyState>) {
    if let Some(update) = update {
        *state = update.clone();
    }
}

/// Registers a (re)defined property, creating its device on first sight.
fn define(devs: &mut HashMap<String, IndiDevice>, device: &str, name: &str, property: IndiProperty) {
    devs.entry(device.to_string())
        .or_insert_with(|| IndiDevice::new(device.to_string()))
        .properties
        .insert(name.to_string(), property);
}

/// The property a `set*Vector` updates; `None` if its device or definition is unknown.
fn defined<'a>(
    devs: &'a mut HashMap<String, IndiDevice>,
    device: &str,
    name: &str,
) -> Option<&'a mut IndiProperty> {
    devs.get_mut(device)?.properties.get_mut(name)
}

fn by_name<T: Clone>(elements: &[T], name: impl Fn(&T) -> &String) -> HashMap<String, T> {
    elements.iter().map(|el| (name(el).clone(), el.clone())).collect()
}

/// BLOBs from one property, from the moment [`IndiClient::watch_blobs`] was called.
pub struct BlobWatch {
    updates: broadcast::Receiver<IndiEvent>,
    device: String,
    property: String,
}

impl BlobWatch {
    /// The next BLOB, or `None` if none arrived within `wait`. Nothing is lost to the
    /// timeout: `broadcast::Receiver::recv` is cancel-safe.
    pub async fn next(&mut self, wait: Duration) -> Result<Option<crate::indi::xml::SetBlob>> {
        match tokio::time::timeout(wait, self.recv()).await {
            Ok(blob) => blob.map(Some),
            Err(_) => Ok(None),
        }
    }

    async fn recv(&mut self) -> Result<crate::indi::xml::SetBlob> {
        loop {
            match self.updates.recv().await {
                Ok(IndiEvent::Message(IndiMessage::SetBlobVector(v)))
                    if v.device == self.device && v.name == self.property =>
                {
                    if let Some(blob) = v.elements.into_iter().next() {
                        return Ok(blob);
                    }
                }
                Ok(IndiEvent::Disconnected) | Err(broadcast::error::RecvError::Closed) => {
                    return Err(IndiError::Disconnected);
                }
                // A frame among the skipped messages is lost: the capture stalls on it.
                Err(broadcast::error::RecvError::Lagged(skipped)) => {
                    warn!(device = %self.device, skipped, "INDI BLOB watch fell behind the server");
                }
                Ok(IndiEvent::Message(_)) => {}
            }
        }
    }
}

#[cfg(test)]
#[path = "client_tests.rs"]
mod tests;
