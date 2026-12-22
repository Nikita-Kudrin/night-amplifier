//! What one capture hears from its driver: the answer to each property it set, a refusal
//! (Alert) of any of them or of the exposure, its frames, its abort by another program, the
//! end of the connection or of the driver.
//!
//! An INDI driver refuses a value by putting its property in Alert, often with the reason in
//! the same message or a `<message>` just before. These were not read: an offset out of range
//! captured on at the old one, and a refused exposure waited out its whole stall budget. The
//! first answer is no verdict on its own: the simulator echoes a refused `CCD_FRAME` as Ok
//! before its Alert, so an Alert on any property the capture set fails it until the frame.

use std::collections::HashSet;
use std::time::Duration;

use tokio::sync::broadcast::{self, error::RecvError};
use tokio::time::Instant;
use tracing::warn;

use crate::indi::client::{IndiClient, IndiEvent};
use crate::indi::xml::{IndiMessage, PropertyState, SetBlob};

pub(super) const EXPOSURE: &str = "CCD_EXPOSURE";

pub(super) enum Heard {
    Frame(SetBlob),
    /// The driver put a property this capture set in Alert.
    Refused { property: String, reason: Option<String> },
    /// The exposure went from Busy to Idle, which libindi sets on an abort only: ours ends
    /// the capture that sent it, so this one is another program's.
    Aborted,
    /// The connection ended, or the driver took the device or its exposure away: it crashed
    /// (indiserver deletes its device) or another program disconnected it.
    Disconnected,
}

pub(super) struct DriverWatch {
    updates: broadcast::Receiver<IndiEvent>,
    device: String,
    frames: &'static str,
    /// Set by this capture and not answered yet.
    pending: HashSet<String>,
    /// Set by this capture: an Alert on one fails it, however late.
    set: HashSet<String>,
    /// The device's last `<message>`: the reason for an Alert that carries none.
    said: Option<String>,
    /// In Alert already when set: libindi restates that before its verdict on the new value
    /// (Alert, then Ok), so a bare Alert is none. One refusal once refused every capture after.
    in_alert: HashSet<String>,
    /// The bare Alerts of those: a refusal, if nothing better has come by the deadline.
    doubtful: Option<String>,
    /// The driver has said this capture's exposure is running.
    exposing: bool,
    /// Aborts of ours the driver has yet to answer, having hung through [`Self::ended`]: the
    /// Idle of each is still to come, and is not another program's.
    aborts_unanswered: u32,
}

impl DriverWatch {
    /// Watches from now on, so nothing a later request causes is missed.
    /// `aborts_unanswered` is what the last capture's watch was left with.
    pub fn new(client: &IndiClient, device: &str, frames: &'static str, aborts_unanswered: u32) -> Self {
        Self {
            updates: client.updates(),
            device: device.to_string(),
            frames,
            pending: HashSet::new(),
            set: HashSet::new(),
            said: None,
            in_alert: HashSet::new(),
            doubtful: None,
            exposing: false,
            aborts_unanswered,
        }
    }

    /// `property`, in `state` until now, was just sent: its answer is awaited, and an Alert
    /// on it fails the capture.
    pub fn expect(&mut self, property: &str, state: Option<PropertyState>) {
        self.pending.insert(property.to_string());
        if state == Some(PropertyState::Alert) {
            self.in_alert.insert(property.to_string());
        }
        self.watch(property);
    }

    pub fn aborts_unanswered(&self) -> u32 {
        self.aborts_unanswered
    }

    /// This capture's own frame came, and a driver answers in order: every abort before it
    /// has been answered.
    pub fn frame_taken(&mut self) {
        self.aborts_unanswered = 0;
    }

    /// An Alert on `property` fails the capture; no answer is awaited.
    pub fn watch(&mut self, property: &str) {
        self.set.insert(property.to_string());
    }

    /// Until every property sent has been answered, or `deadline`: a driver that does not
    /// answer (not every one does) only costs the wait.
    pub async fn acknowledged(&mut self, deadline: Instant) -> Result<(), Heard> {
        while !self.pending.is_empty() {
            let Ok(event) = tokio::time::timeout_at(deadline, self.updates.recv()).await else {
                if let Some(property) = self.doubtful.take() {
                    return Err(Heard::Refused { property, reason: self.said.clone() });
                }
                warn!(device = %self.device, unanswered = ?self.pending, "INDI driver did not answer every setting");
                return Ok(());
            };
            match self.hear(event) {
                Some(heard @ (Heard::Refused { .. } | Heard::Disconnected)) => return Err(heard),
                // A frame before the exposure is triggered is not this capture's.
                Some(Heard::Frame(_) | Heard::Aborted) | None => {}
            }
        }
        Ok(())
    }

    /// Until an abort just sent has ended the exposure, or `wait`: its Idle, heard by the next
    /// capture behind a last Busy of this one's, would read as that capture aborted.
    pub async fn ended(&mut self, wait: Duration) {
        let over = async {
            loop {
                match self.updates.recv().await {
                    Ok(IndiEvent::Message(IndiMessage::SetNumberVector(v)))
                        if v.device == self.device && v.name == EXPOSURE && v.state != Some(PropertyState::Busy) => return,
                    Ok(IndiEvent::Disconnected) | Err(RecvError::Closed) => return,
                    Ok(_) | Err(RecvError::Lagged(_)) => {}
                }
            }
        };
        if tokio::time::timeout(wait, over).await.is_err() {
            self.aborts_unanswered += 1;
        }
    }

    /// The next thing that matters within `wait`, or `None`.
    pub async fn next(&mut self, wait: Duration) -> Option<Heard> {
        let deadline = Instant::now() + wait;
        loop {
            let event = tokio::time::timeout_at(deadline, self.updates.recv()).await.ok()?;
            if let Some(heard) = self.hear(event) {
                return Some(heard);
            }
        }
    }

    fn hear(&mut self, event: Result<IndiEvent, RecvError>) -> Option<Heard> {
        let message = match event {
            Ok(IndiEvent::Message(message)) => message,
            Ok(IndiEvent::Disconnected) | Err(RecvError::Closed) => return Some(Heard::Disconnected),
            Err(RecvError::Lagged(skipped)) => {
                warn!(device = %self.device, skipped, "INDI watch fell behind the server");
                return None;
            }
        };
        match message {
            IndiMessage::SetBlobVector(v) if v.device == self.device && v.name == self.frames => {
                v.elements.into_iter().next().map(Heard::Frame)
            }
            IndiMessage::SetNumberVector(v) if v.device == self.device => self.answer(v.name, v.state, v.message),
            IndiMessage::SetSwitchVector(v) if v.device == self.device => self.answer(v.name, v.state, v.message),
            IndiMessage::SetTextVector(v) if v.device == self.device => self.answer(v.name, v.state, v.message),
            IndiMessage::Message(m) if m.device.as_deref() == Some(self.device.as_str()) => {
                self.said = Some(m.message);
                None
            }
            IndiMessage::DelProperty(d) if d.device == self.device => {
                let gone = d.name.is_none_or(|property| property == EXPOSURE);
                gone.then_some(Heard::Disconnected)
            }
            _ => None,
        }
    }

    fn answer(&mut self, property: String, state: Option<PropertyState>, message: Option<String>) -> Option<Heard> {
        if !self.set.contains(&property) {
            return None;
        }
        let message = message.filter(|m| !m.trim().is_empty());
        match state {
            Some(PropertyState::Alert) if message.is_none() && self.in_alert.contains(&property) => {
                self.doubtful = Some(property);
                None
            }
            Some(PropertyState::Alert) => {
                let reason = message.or_else(|| self.said.clone());
                Some(Heard::Refused { property, reason })
            }
            Some(PropertyState::Idle) if property == EXPOSURE && std::mem::take(&mut self.exposing) => {
                if self.aborts_unanswered == 0 {
                    return Some(Heard::Aborted);
                }
                self.aborts_unanswered -= 1;
                None
            }
            Some(PropertyState::Ok | PropertyState::Idle) => {
                self.pending.remove(&property);
                self.in_alert.remove(&property);
                self.doubtful.take_if(|doubtful| *doubtful == property);
                None
            }
            Some(PropertyState::Busy) => {
                self.exposing |= property == EXPOSURE;
                None
            }
            None => None,
        }
    }
}
