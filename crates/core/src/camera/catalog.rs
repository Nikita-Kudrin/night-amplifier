//! The port the server discovers and opens cameras through.
//!
//! Discovery, connect and reconnect each used to build their own [`CameraRegistry`],
//! with provider sets that had already drifted apart. One catalog, held by `AppState`,
//! gives them the same view of the hardware — and gives tests a seam to script a USB
//! bus that reorders itself, which is the failure recovery has to survive.

use std::time::Duration;

use super::error::{CameraError, CameraResult};
use super::identity::DeviceIdentity;
use super::registry::{CameraEntry, CameraRegistry};
use super::traits::Camera;

/// A freshly opened camera and the canonical name of the provider that opened it.
pub struct OpenedCamera {
    pub camera: Box<dyn Camera>,
    pub provider: String,
}

/// What a catalog call reaches besides the vendor SDKs, read from the settings at the time
/// of the call: a scope fixed when the catalog was built missed every later settings change.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CatalogScope {
    /// The simulated camera is switched on.
    pub simulator: bool,
    /// The INDI server cameras open through, when one is set.
    pub indi: Option<IndiEndpoint>,
}

/// How long listing and opening wait for a server's definitions before reading its
/// devices: INDI marks no end to them.
pub const INDI_DEFINITIONS_WAIT: Duration = Duration::from_secs(2);

/// How long opening a camera by name waits for that device's definitions to arrive.
pub const INDI_NAMED_DEVICE_WAIT: Duration = Duration::from_secs(5);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IndiEndpoint {
    pub host: String,
    pub port: u16,
    pub definitions_wait: Duration,
    pub named_device_wait: Duration,
}

impl IndiEndpoint {
    pub fn new(host: impl Into<String>, port: u16) -> Self {
        let (definitions_wait, named_device_wait) = (INDI_DEFINITIONS_WAIT, INDI_NAMED_DEVICE_WAIT);
        Self { host: host.into(), port, definitions_wait, named_device_wait }
    }
}

impl CatalogScope {
    /// The vendor SDKs alone, plus the simulator when `simulator`.
    pub fn vendors(simulator: bool) -> Self {
        Self { simulator, indi: None }
    }
}

/// Blocking: every method may call into a vendor SDK, so async callers go through
/// `spawn_blocking`.
pub trait DeviceCatalog: Send + Sync {
    /// Every provider discovery asks, in the order it lists their cameras. Never INDI: its
    /// server takes seconds to answer, so it is listed by its own task as it answers.
    fn provider_names(&self, scope: &CatalogScope) -> Vec<String>;

    /// One provider's cameras, empty when its SDK is not installed. Discovery bounds each
    /// provider's call on its own, so one hung SDK neither holds up nor hides the others.
    fn list(&self, provider: &str, scope: &CatalogScope) -> CameraResult<Vec<CameraEntry>>;

    /// One provider's devices, in the order [`Self::open`] indexes them, without
    /// opening any. `provider` is matched case-insensitively.
    fn identities(&self, provider: &str, scope: &CatalogScope) -> CameraResult<Vec<DeviceIdentity>>;

    /// Open `provider`'s device at `index`.
    fn open(&self, provider: &str, index: usize, scope: &CatalogScope) -> CameraResult<OpenedCamera>;

    /// Open the device [`Self::identities`] listed as `listed` at `index`: by its identity
    /// where the provider's list can move under it (INDI), else as [`Self::open`].
    fn open_listed(
        &self,
        provider: &str,
        index: usize,
        listed: &DeviceIdentity,
        scope: &CatalogScope,
    ) -> CameraResult<OpenedCamera> {
        let _ = listed;
        self.open(provider, index, scope)
    }
}

/// The production catalog: every vendor provider, plus the simulator and the INDI server
/// when the scope names them.
#[derive(Debug, Clone, Copy)]
pub struct RegistryCatalog {
    vendors: bool,
}

impl RegistryCatalog {
    pub fn new() -> Self {
        Self { vendors: true }
    }

    /// The simulator alone, so tests make no vendor SDK calls whatever the machine has
    /// installed — discovery used to open real cameras from parallel tests.
    #[cfg(any(test, feature = "test-support"))]
    pub fn simulator_only() -> Self {
        Self { vendors: false }
    }

    fn registry(&self, scope: &CatalogScope) -> CameraRegistry {
        let mut registry = CameraRegistry::new();
        if self.vendors {
            registry.register_vendors();
        }
        if scope.simulator {
            let _ = registry.register(super::SimulatedProvider::new());
        }
        if let Some(endpoint) = &scope.indi {
            let _ = registry.register(super::IndiProvider::at(endpoint.clone()));
        }
        registry
    }

    fn canonical_name(registry: &CameraRegistry, provider: &str) -> CameraResult<String> {
        registry
            .providers()
            .into_iter()
            .find(|name| name.eq_ignore_ascii_case(provider))
            .map(str::to_string)
            .ok_or_else(|| CameraError::ProviderNotFound(provider.to_string()))
    }
}

impl Default for RegistryCatalog {
    fn default() -> Self {
        Self::new()
    }
}

impl DeviceCatalog for RegistryCatalog {
    fn provider_names(&self, scope: &CatalogScope) -> Vec<String> {
        self.registry(&CatalogScope::vendors(scope.simulator))
            .providers()
            .into_iter()
            .map(str::to_string)
            .collect()
    }

    fn list(&self, provider: &str, scope: &CatalogScope) -> CameraResult<Vec<CameraEntry>> {
        let registry = self.registry(scope);
        let name = Self::canonical_name(&registry, provider)?;
        let found = registry
            .get_provider(&name)
            .ok_or_else(|| CameraError::ProviderNotFound(name.clone()))?;
        if !found.is_available() {
            return Ok(Vec::new());
        }
        Ok(found
            .list_cameras()?
            .into_iter()
            .enumerate()
            .map(|(index, info)| CameraEntry {
                provider: name.clone(),
                index,
                info,
            })
            .collect())
    }

    fn identities(&self, provider: &str, scope: &CatalogScope) -> CameraResult<Vec<DeviceIdentity>> {
        let registry = self.registry(scope);
        let name = Self::canonical_name(&registry, provider)?;
        registry
            .get_provider(&name)
            .ok_or(CameraError::ProviderNotFound(name))?
            .identities()
    }

    fn open(&self, provider: &str, index: usize, scope: &CatalogScope) -> CameraResult<OpenedCamera> {
        let registry = self.registry(scope);
        let name = Self::canonical_name(&registry, provider)?;
        let camera = registry.open_camera(&name, index)?;
        Ok(OpenedCamera {
            camera,
            provider: name,
        })
    }

    fn open_listed(
        &self,
        provider: &str,
        index: usize,
        listed: &DeviceIdentity,
        scope: &CatalogScope,
    ) -> CameraResult<OpenedCamera> {
        let registry = self.registry(scope);
        let name = Self::canonical_name(&registry, provider)?;
        let camera = registry.open_listed(&name, index, listed)?;
        Ok(OpenedCamera { camera, provider: name })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn provider_names(catalog: RegistryCatalog, simulator: bool) -> Vec<String> {
        let mut names = catalog.provider_names(&CatalogScope::vendors(simulator));
        names.sort();
        names
    }

    /// Discovery, connect and recovery all see this one set, so a vendor missing from it
    /// lists nowhere and never connects — QHY, ToupTek and SVBony until 2026-09-14.
    #[test]
    fn every_vendor_provider_is_offered() {
        assert_eq!(
            provider_names(RegistryCatalog::new(), false),
            ["PlayerOne", "QHY", "SVBony", "ToupTek", "ZWO"]
        );
        assert_eq!(
            provider_names(RegistryCatalog::new(), true),
            ["PlayerOne", "QHY", "SVBony", "Simulator", "ToupTek", "ZWO"]
        );
    }

    #[test]
    fn the_test_catalog_offers_the_simulator_alone() {
        assert!(provider_names(RegistryCatalog::simulator_only(), false).is_empty());
        assert_eq!(provider_names(RegistryCatalog::simulator_only(), true), ["Simulator"]);
    }

    /// Every `/api/cameras` call builds a fresh registry and the UI does not sort, so an order
    /// that depends on the registry instance reshuffles the camera list on each refresh.
    #[test]
    fn providers_enumerate_in_the_same_order_every_time() {
        let scope = CatalogScope::vendors(true);
        let first = RegistryCatalog::new().provider_names(&scope);
        for _ in 0..20 {
            assert_eq!(RegistryCatalog::new().provider_names(&scope), first);
        }
    }

    /// Camera ids carry the provider lower-cased (`qhy_sn-…`).
    #[test]
    fn provider_names_from_camera_ids_resolve() {
        let registry = RegistryCatalog::new().registry(&CatalogScope::vendors(false));
        for (from_id, canonical) in [("qhy", "QHY"), ("touptek", "ToupTek"), ("svbony", "SVBony")] {
            assert_eq!(RegistryCatalog::canonical_name(&registry, from_id).unwrap(), canonical);
        }
    }

    /// Connect and recovery open INDI cameras through the catalog, at the server the
    /// settings name; discovery lists them on its own task, so never through here too.
    #[test]
    fn indi_opens_at_the_scope_s_server_and_is_never_offered_to_discovery() {
        let catalog = RegistryCatalog::simulator_only();
        let endpoint = IndiEndpoint::new("127.0.0.1", 1);
        let scope = CatalogScope { simulator: false, indi: Some(endpoint) };
        assert!(catalog.provider_names(&scope).is_empty());
        assert_eq!(RegistryCatalog::canonical_name(&catalog.registry(&scope), "indi").unwrap(), "indi");
        assert!(matches!(
            RegistryCatalog::canonical_name(&catalog.registry(&CatalogScope::vendors(true)), "indi"),
            Err(CameraError::ProviderNotFound(_))
        ));
    }

    #[test]
    fn listing_an_unknown_provider_is_an_error() {
        assert!(matches!(
            RegistryCatalog::new().list("NoSuchVendor", &CatalogScope::vendors(false)),
            Err(CameraError::ProviderNotFound(_))
        ));
    }

    /// The path Connect takes: the device listed, then opened, each on a blocking thread as
    /// the session runs them, at the server the scope names.
    #[cfg(feature = "indi")]
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn an_indi_camera_lists_and_opens_at_the_scope_s_server() {
        use crate::indi::testing::{FakeCcd, FAKE_CCD};
        let port = std::sync::Arc::new(FakeCcd::default().unconnected()).serve().await;
        let endpoint = IndiEndpoint { definitions_wait: Duration::from_millis(100), ..IndiEndpoint::new("127.0.0.1", port) };
        let scope = CatalogScope { simulator: false, indi: Some(endpoint) };
        let catalog = RegistryCatalog::simulator_only();

        let (listed, opened) = tokio::task::spawn_blocking(move || {
            let listed = catalog.identities("INDI", &scope).unwrap();
            (listed, catalog.open("indi", 0, &scope).unwrap())
        })
        .await
        .unwrap();
        assert_eq!(listed.iter().map(|d| d.name.as_str()).collect::<Vec<_>>(), [FAKE_CCD]);
        assert_eq!((opened.provider.as_str(), opened.camera.info().name.as_str()), ("indi", FAKE_CCD));
    }
}
