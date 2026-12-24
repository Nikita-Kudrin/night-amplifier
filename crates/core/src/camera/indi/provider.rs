//! INDI Camera Provider Implementation

use std::time::Duration;
use tracing::debug;

use super::controls::{self, GAIN};
use crate::camera::{
    Camera, CameraInfo, CameraLink, CameraProvider, CameraResult, DeviceIdentity, ImageFormat, IndiEndpoint,
    SensorType,
};
use crate::indi::client::IndiClient;
use crate::indi::device::IndiDevice;

pub struct IndiProvider {
    endpoint: IndiEndpoint,
}

impl IndiProvider {
    pub fn new(host: String, port: u16) -> Self {
        Self::at(IndiEndpoint::new(host, port))
    }

    pub fn at(endpoint: IndiEndpoint) -> Self {
        Self { endpoint }
    }

    pub fn slugify_device_name(name: &str) -> String {
        name.chars()
            .map(|c| {
                if c.is_alphanumeric() {
                    c.to_ascii_lowercase()
                } else {
                    '-'
                }
            })
            .collect::<String>()
            .split('-')
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join("-")
    }

    pub async fn list_cameras_async(&self) -> CameraResult<Vec<CameraInfo>> {
        let IndiEndpoint { host, port, definitions_wait, .. } = &self.endpoint;
        let mut client = IndiClient::new();
        if let Err(e) = client.connect(host, *port, Duration::from_secs(3)).await {
            debug!("INDI provider failed to connect: {}", e);
            return Ok(vec![]);
        }
        tokio::time::sleep(*definitions_wait).await;

        let cameras = ccd_devices(client.list_devices().await)
            .iter()
            .enumerate()
            .map(|(index, device)| camera_info(device, index))
            .collect();
        client.disconnect().await;
        Ok(cameras)
    }
}

/// The server's CCDs in the order both listing and [`IndiCamera::connect`] index them: by
/// name, since the client keeps its devices in a map whose order changes per connection,
/// and CCDs only, or a mount listed between two cameras moved the second one's index.
///
/// [`IndiCamera::connect`]: super::IndiCamera::connect
pub(super) fn ccd_devices(devices: Vec<IndiDevice>) -> Vec<IndiDevice> {
    let mut ccds: Vec<_> = devices.into_iter().filter(IndiDevice::is_ccd).collect();
    ccds.sort_by(|a, b| a.name.cmp(&b.name));
    ccds
}

/// What a device's properties say about its sensor. A CCD defines `CCD_INFO` and `CCD_CFA`
/// only once connected, so a listing taken before reads zero for its size, and mono.
pub(super) fn camera_info(device: &IndiDevice, index: usize) -> CameraInfo {
    let number = |property: &str, element: &str| device.get_number(property, element);
    let value = |property: &str, element: &str| number(property, element).map(|n| n.value);
    let temperature = number("CCD_TEMPERATURE", "CCD_TEMPERATURE_VALUE");
    let gain = controls::find(device, &GAIN).map(|(_, gain)| gain);
    let exposure = number("CCD_EXPOSURE", "CCD_EXPOSURE_VALUE");
    let (max_width, max_height) = sensor_size(device);
    let bayer_pattern = device.cfa_pattern();
    let supported_bins = number("CCD_BINNING", "HOR_BIN")
        .map_or_else(|| vec![1], |bin| (1..=(bin.max as u8).max(1)).collect());
    CameraInfo {
        id: index as i32,
        name: device.name.clone(),
        max_width,
        max_height,
        pixel_size_x_um: value("CCD_INFO", "CCD_PIXEL_SIZE_X").unwrap_or(0.0),
        pixel_size_y_um: value("CCD_INFO", "CCD_PIXEL_SIZE_Y").unwrap_or(0.0),
        supported_bins,
        frame_step: (1, 1), // the driver cuts its own; `exposure::is_trimmed` allows for it
        has_cooler: device.properties.contains_key("CCD_TEMPERATURE"),
        sensor_type: if bayer_pattern.is_some() { SensorType::Color } else { SensorType::Mono },
        bayer_pattern,
        min_gain: gain.map_or(0, |g| g.min as i32),
        max_gain: gain.map_or(100, |g| g.max as i32),
        min_exposure_us: exposure.map_or(1, |e| (e.min * 1_000_000.0) as u64),
        max_exposure_us: exposure.map_or(3_600_000_000, |e| (e.max * 1_000_000.0) as u64),
        supported_formats: vec![ImageFormat::Raw16, ImageFormat::Raw8],
        bit_depth: value("CCD_INFO", "CCD_BITSPERPIXEL").map_or(16, |bits| bits as u8),
        min_temp_c: temperature.map(|t| t.min),
        max_temp_c: temperature.map(|t| t.max),
        has_shutter: false,
        is_usb3: false,
        unity_gain: 0,
        hcg_gain: 0,
        sensor_modes: Vec::new(),
        has_dew_heater: false,
        serial: None,
        link: CameraLink::Network,
    }
}

/// The sensor's size, or 0x0 while the driver does not know it.
pub(super) fn sensor_size(device: &IndiDevice) -> (u32, u32) {
    let pixels = |element| device.get_number("CCD_INFO", element).map_or(0, |n| n.value as u32);
    (pixels("CCD_MAX_X"), pixels("CCD_MAX_Y"))
}

impl CameraProvider for IndiProvider {
    fn name(&self) -> &'static str {
        "indi"
    }

    fn is_available(&self) -> bool {
        // We do async checks elsewhere
        true
    }

    fn camera_count(&self) -> CameraResult<usize> {
        Ok(self.list_cameras()?.len())
    }

    fn list_cameras(&self) -> CameraResult<Vec<CameraInfo>> {
        // Expected to be called asynchronously via tokio::spawn
        tokio::task::block_in_place(|| {
            tokio::runtime::Handle::current().block_on(self.list_cameras_async())
        })
    }

    fn open(&self, index: usize) -> CameraResult<Box<dyn Camera>> {
        let camera = tokio::task::block_in_place(|| {
            tokio::runtime::Handle::current().block_on(super::IndiCamera::connect(&self.endpoint, index))
        })?;

        Ok(Box::new(camera))
    }

    fn open_listed(&self, index: usize, listed: &DeviceIdentity) -> CameraResult<Box<dyn Camera>> {
        let connect = super::IndiCamera::connect_named(&self.endpoint, &listed.name, index);
        let camera = tokio::task::block_in_place(|| tokio::runtime::Handle::current().block_on(connect))?;
        Ok(Box::new(camera))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::indi::testing::{FakeIndiServer, FakeReply};

    /// Listing and opening index the same list: CCDs only, by name, whatever order the
    /// server defined them in.
    #[tokio::test]
    async fn cameras_are_the_ccds_by_name_numbered_as_they_open() {
        let drivers = vec![("Zeta CCD", 22), ("Telescope Simulator", 5), ("Alpha CCD", 22)];
        let server = FakeIndiServer::start(FakeReply::Drivers(drivers)).await;
        let endpoint = IndiEndpoint { definitions_wait: Duration::from_millis(200), ..IndiEndpoint::new("127.0.0.1", server.port) };
        let cameras = IndiProvider::at(endpoint).list_cameras_async().await.unwrap();
        let listed: Vec<_> = cameras.iter().map(|c| (c.id, c.name.as_str())).collect();
        assert_eq!(listed, [(0, "Alpha CCD"), (1, "Zeta CCD")]);
    }
}
