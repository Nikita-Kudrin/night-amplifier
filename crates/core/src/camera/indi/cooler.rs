//! The cooler's two properties, for a camera at rest and inside a capture alike. Sent, not
//! awaited: a sensor on its way to its target keeps `CCD_TEMPERATURE` Busy for minutes.

use crate::camera::{CameraError, CameraResult};
use crate::indi::client::IndiClient;
use crate::indi::xml::SwitchState;

pub(super) async fn set_target(client: &IndiClient, device: &str, temp_c: f64) -> CameraResult<()> {
    client
        .set_number(device, "CCD_TEMPERATURE", vec![("CCD_TEMPERATURE_VALUE", temp_c)])
        .await
        .map_err(|e| CameraError::CoolingFailed(e.to_string()))
}

/// A driver without `CCD_COOLER` (many CCDs) regulates once it has a target temperature; a
/// switch it never defined is not sent.
pub(super) async fn switch(client: &IndiClient, device: &str, on: bool) -> CameraResult<()> {
    let defined = client.get_device(device).await;
    if !defined.is_some_and(|defined| defined.properties.contains_key("CCD_COOLER")) {
        return Ok(());
    }
    let (state, other) = if on { (SwitchState::On, SwitchState::Off) } else { (SwitchState::Off, SwitchState::On) };
    client
        .set_switch(device, "CCD_COOLER", vec![("COOLER_ON", state), ("COOLER_OFF", other)])
        .await
        .map_err(|e| CameraError::CoolingFailed(e.to_string()))
}
