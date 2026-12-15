//! A second INDI client on the simulator's server: what another program (Ekos, a control
//! panel) would do to the driver, and the test's own eyes on what *our* code sent it, read
//! back from the driver rather than from our side. Tests wait on property states, never sleep.

use std::time::Duration;

use night_amplifier::indi::device::IndiDevice;
use night_amplifier::indi::xml::{BlobEnable, PropertyState, SetBlob, SwitchState};
use night_amplifier::indi::client::BlobWatch;
use night_amplifier::indi::IndiClient;
use tokio::time::Instant;

pub struct SimClient {
    client: IndiClient,
}

impl SimClient {
    pub async fn connect(port: u16) -> Self {
        let mut client = IndiClient::new();
        client.connect("127.0.0.1", port, Duration::from_secs(3)).await.expect("connect to the simulator");
        Self { client }
    }

    pub async fn device(&self, name: &str) -> Option<IndiDevice> {
        self.client.get_device(name).await
    }

    /// `device` once `ready` holds for it; panics, naming `what`, after `budget`.
    pub async fn wait_for(
        &self,
        device: &str,
        what: &str,
        budget: Duration,
        ready: impl Fn(&IndiDevice) -> bool,
    ) -> IndiDevice {
        let deadline = Instant::now() + budget;
        loop {
            if let Some(found) = self.client.get_device(device).await.filter(|d| ready(d)) {
                return found;
            }
            assert!(Instant::now() < deadline, "{device}: not {what} within {budget:?}");
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
    }

    pub async fn is_on(&self, device: &str, property: &str, element: &str) -> bool {
        let device = self.device(device).await;
        device.and_then(|d| d.get_switch(property, element).map(|s| s.value == SwitchState::On)).unwrap_or(false)
    }

    pub async fn set_numbers(&self, device: &str, property: &str, elements: &[(&str, f64)]) {
        self.client.set_number(device, property, elements.to_vec()).await.expect("send a number vector");
    }

    /// Turns `element` on in a one-of-many switch, which turns its siblings off.
    pub async fn switch_on(&self, device: &str, property: &str, element: &str) {
        let elements = vec![(element, SwitchState::On)];
        self.client.set_switch(device, property, elements).await.expect("send a switch vector");
    }

    /// Turns the CCD simulator's Bayer mode on; `CCD_CFA` follows at its next connect.
    /// libindi 2.2.4 folded `SIMULATE_BAYER` into `SIM_TESTS`, an any-of-many switch whose
    /// `CRASH` aborts the driver, so `BAYER` is sent alone.
    pub async fn simulate_bayer(&self, device: &str) {
        let offers = |d: &IndiDevice, property: &str| d.properties.contains_key(property);
        let defined = self
            .wait_for(device, "offering Bayer mode", Duration::from_secs(15), |d| {
                offers(d, "SIM_TESTS") || offers(d, "SIMULATE_BAYER")
            })
            .await;
        let (property, element) =
            if offers(&defined, "SIM_TESTS") { ("SIM_TESTS", "BAYER") } else { ("SIMULATE_BAYER", "INDI_ENABLED") };
        self.switch_on(device, property, element).await;
        self.wait_for(device, "in Bayer mode", Duration::from_secs(15), |d| {
            d.get_switch(property, element).is_some_and(|s| s.value == SwitchState::On)
        })
        .await;
    }

    /// Switches `CONNECTION` on and waits until the driver says it is.
    pub async fn connect_device(&self, device: &str) -> IndiDevice {
        self.switch_on(device, "CONNECTION", "CONNECT").await;
        self.wait_for(device, "connected", Duration::from_secs(15), |d| {
            d.is_connected() && d.get_property_state("CONNECTION") == Some(PropertyState::Ok)
        })
        .await
    }

    pub async fn disconnect_device(&self, device: &str) {
        self.switch_on(device, "CONNECTION", "DISCONNECT").await;
        self.wait_for(device, "disconnected", Duration::from_secs(15), |d| !d.is_connected()).await;
    }

    /// Every frame `device` sends from now on, whoever triggered it: the driver sends each
    /// BLOB to every client that enabled them, so this sees the bytes our camera decodes.
    pub async fn watch_frames(&self, device: &str) -> FrameWatch {
        let blobs = self.client.watch_blobs(device, "CCD1");
        self.client.enable_blob(device, Some("CCD1"), BlobEnable::Also).await.expect("enable BLOBs");
        // indiserver applies the rule when it reads it; a frame sent before then is not ours.
        tokio::time::sleep(Duration::from_millis(200)).await;
        FrameWatch { blobs, device: device.to_string() }
    }

    /// One exposure of `seconds`, taken by this client: the driver's FITS BLOB as sent.
    pub async fn capture_blob(&self, device: &str, seconds: f64) -> SetBlob {
        let mut frames = self.watch_frames(device).await;
        self.set_numbers(device, "CCD_EXPOSURE", &[("CCD_EXPOSURE_VALUE", seconds)]).await;
        frames.next(Duration::from_secs_f64(seconds) + Duration::from_secs(20)).await
    }

    pub fn raw(&self) -> &IndiClient {
        &self.client
    }
}

pub struct FrameWatch {
    blobs: BlobWatch,
    device: String,
}

impl FrameWatch {
    /// The next FITS frame (another client's `.stream` frames passed over).
    pub async fn next(&mut self, budget: Duration) -> SetBlob {
        let deadline = Instant::now() + budget;
        loop {
            assert!(Instant::now() < deadline, "{} sent no frame within {budget:?}", self.device);
            match self.blobs.next(Duration::from_millis(250)).await.expect("the server is up") {
                Some(blob) if !blob.format.starts_with(".stream") => return blob,
                _ => {}
            }
        }
    }
}
