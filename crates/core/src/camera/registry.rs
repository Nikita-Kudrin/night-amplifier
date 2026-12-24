//! Camera registry for managing multiple providers

use super::error::{CameraError, CameraResult};
use super::identity::DeviceIdentity;
use super::traits::{Camera, CameraProvider};
use super::types::CameraInfo;

/// Entry in the camera list with provider information
#[derive(Debug, Clone)]
pub struct CameraEntry {
    /// Provider name (e.g., "PlayerOne", "ZWO")
    pub provider: String,
    /// Index within the provider
    pub index: usize,
    /// Camera information
    pub info: CameraInfo,
}

/// Registry for managing multiple camera providers (Player One, ZWO, SVBony, etc.),
/// giving a unified interface for discovering and opening cameras from any of them.
///
/// ```no_run
/// use night_amplifier_core::camera::{CameraRegistry, CaptureConfig};
///
/// let mut registry = CameraRegistry::new();
/// registry.register_vendors();
/// let mut camera = registry.open_camera("PlayerOne", 0)?;
/// # Ok::<(), night_amplifier_core::camera::CameraError>(())
/// ```
pub struct CameraRegistry {
    /// In registration order, which is the order cameras are listed in: a map reshuffled the
    /// camera list on every refresh, since each discovery builds a fresh registry.
    providers: Vec<Box<dyn CameraProvider>>,
}

impl CameraRegistry {
    /// Create a new empty registry
    pub fn new() -> Self {
        Self {
            providers: Vec::new(),
        }
    }

    /// Register a camera provider
    ///
    /// # Errors
    /// Returns `CameraError::ProviderAlreadyRegistered` if a provider with
    /// the same name is already registered.
    pub fn register<P: CameraProvider + 'static>(&mut self, provider: P) -> CameraResult<()> {
        if self.get_provider(provider.name()).is_some() {
            return Err(CameraError::ProviderAlreadyRegistered(
                provider.name().to_string(),
            ));
        }
        self.providers.push(Box::new(provider));
        Ok(())
    }

    /// Register every vendor camera provider. One built without its feature is a stub that
    /// reports unavailable, and one whose SDK is not installed returns errors when used, so
    /// the set never depends on the build or the machine.
    pub fn register_vendors(&mut self) {
        let _ = self.register(super::PlayerOneProvider::new());
        let _ = self.register(super::ZwoProvider::new());
        let _ = self.register(super::SvbonyProvider::new());
        let _ = self.register(super::QhyProvider::new());
        let _ = self.register(super::TouptekProvider::new());
    }

    /// Registered provider names, in registration order
    pub fn providers(&self) -> Vec<&str> {
        self.providers.iter().map(|p| p.name()).collect()
    }

    /// Get a specific provider by name
    pub fn get_provider(&self, name: &str) -> Option<&dyn CameraProvider> {
        self.providers
            .iter()
            .find(|p| p.name() == name)
            .map(|p| p.as_ref())
    }

    /// List cameras from a specific provider
    pub fn list_cameras(&self, provider: &str) -> CameraResult<Vec<CameraInfo>> {
        let provider = self
            .get_provider(provider)
            .ok_or_else(|| CameraError::ProviderNotFound(provider.to_string()))?;
        provider.list_cameras()
    }

    /// Open a camera from a specific provider by index
    pub fn open_camera(&self, provider: &str, index: usize) -> CameraResult<Box<dyn Camera>> {
        let provider = self
            .get_provider(provider)
            .ok_or_else(|| CameraError::ProviderNotFound(provider.to_string()))?;
        provider.open(index)
    }

    /// [`CameraProvider::open_listed`] on `provider`.
    pub fn open_listed(&self, provider: &str, index: usize, listed: &DeviceIdentity) -> CameraResult<Box<dyn Camera>> {
        let provider = self
            .get_provider(provider)
            .ok_or_else(|| CameraError::ProviderNotFound(provider.to_string()))?;
        provider.open_listed(index, listed)
    }
}

impl Default for CameraRegistry {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::camera::error::CameraError;
    use crate::camera::traits::CameraProvider;
    use crate::camera::types::{CameraInfo, SensorType};

    // Mock provider for testing
    struct MockProvider {
        cameras: Vec<CameraInfo>,
    }

    impl MockProvider {
        fn new(count: usize) -> Self {
            let cameras = (0..count)
                .map(|i| CameraInfo {
                    name: format!("Mock Camera {}", i),
                    id: i as i32,
                    max_width: 1920,
                    max_height: 1080,
                    sensor_type: SensorType::Mono,
                    ..Default::default()
                })
                .collect();
            Self { cameras }
        }
    }

    impl CameraProvider for MockProvider {
        fn name(&self) -> &'static str {
            "Mock"
        }

        fn is_available(&self) -> bool {
            true
        }

        fn camera_count(&self) -> CameraResult<usize> {
            Ok(self.cameras.len())
        }

        fn list_cameras(&self) -> CameraResult<Vec<CameraInfo>> {
            Ok(self.cameras.clone())
        }

        fn open(&self, index: usize) -> CameraResult<Box<dyn super::super::traits::Camera>> {
            if index >= self.cameras.len() {
                return Err(CameraError::InvalidCameraIndex {
                    index,
                    count: self.cameras.len(),
                });
            }
            // Return a mock camera
            Ok(Box::new(MockCamera::new(&self.cameras[index])))
        }
    }

    // Simple mock camera
    struct MockCamera {
        info: CameraInfo,
        cancel_flag: std::sync::Arc<std::sync::atomic::AtomicBool>,
    }

    impl MockCamera {
        fn new(info: &CameraInfo) -> Self {
            Self {
                info: info.clone(),
                cancel_flag: std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false)),
            }
        }
    }

    impl super::super::traits::Camera for MockCamera {
        fn info(&self) -> &CameraInfo {
            &self.info
        }
        fn status(&self) -> CameraResult<super::super::types::CameraStatus> {
            Ok(Default::default())
        }
        fn set_target_temperature(&mut self, _: f64) -> CameraResult<()> {
            Ok(())
        }
        fn set_cooler(&mut self, _: bool) -> CameraResult<()> {
            Ok(())
        }
        fn set_dew_heater(&mut self, _: bool, _: i32) -> CameraResult<()> {
            Ok(())
        }
        fn capture(
            &mut self,
            _: &super::super::types::CaptureConfig,
        ) -> CameraResult<crate::camera::RawFrame> {
            Ok(crate::camera::RawFrame {
                data: vec![0; 100 * 100].into(),
                width: 100,
                height: 100,
                format: crate::camera::ImageFormat::Raw8,
            })
        }
        fn cancel(&self) {}
        fn cancel_token(&self) -> std::sync::Arc<std::sync::atomic::AtomicBool> {
            self.cancel_flag.clone()
        }
        fn close(&mut self) -> CameraResult<()> {
            Ok(())
        }
        fn provider_name(&self) -> &'static str {
            "Mock"
        }
    }

    #[test]
    fn test_registry_new() {
        let registry = CameraRegistry::new();
        assert!(registry.providers().is_empty());
    }

    #[test]
    fn test_registry_register_provider() {
        let mut registry = CameraRegistry::new();
        assert!(registry.register(MockProvider::new(2)).is_ok());
        assert_eq!(registry.providers().len(), 1);
        assert!(registry.providers().contains(&"Mock"));
    }

    #[test]
    fn test_registry_duplicate_provider() {
        let mut registry = CameraRegistry::new();
        assert!(registry.register(MockProvider::new(1)).is_ok());
        assert!(matches!(
            registry.register(MockProvider::new(1)),
            Err(CameraError::ProviderAlreadyRegistered(_))
        ));
    }

    #[test]
    fn test_registry_list_cameras() {
        let mut registry = CameraRegistry::new();
        registry.register(MockProvider::new(3)).unwrap();

        let cameras = registry.list_cameras("Mock").unwrap();
        assert_eq!(cameras.len(), 3);

        assert!(matches!(
            registry.list_cameras("Unknown"),
            Err(CameraError::ProviderNotFound(_))
        ));
    }

    #[test]
    fn test_registry_open_camera() {
        let mut registry = CameraRegistry::new();
        registry.register(MockProvider::new(2)).unwrap();

        let camera = registry.open_camera("Mock", 0);
        assert!(camera.is_ok());
        assert_eq!(camera.unwrap().info().name, "Mock Camera 0");

        assert!(matches!(
            registry.open_camera("Mock", 10),
            Err(CameraError::InvalidCameraIndex { .. })
        ));

        assert!(matches!(
            registry.open_camera("Unknown", 0),
            Err(CameraError::ProviderNotFound(_))
        ));
    }

    /// Names are what saved camera ids start with, so a vendor keeps its own whether or not
    /// this build has its SDK. Without one it is passed over, and refuses to open.
    #[test]
    fn every_vendor_is_registered_under_its_name_with_or_without_its_sdk() {
        let mut registry = CameraRegistry::new();
        registry.register_vendors();
        for (name, built) in [
            ("PlayerOne", cfg!(feature = "playerone")),
            ("ZWO", cfg!(feature = "zwo")),
            ("SVBony", cfg!(feature = "svbony")),
            ("QHY", cfg!(feature = "qhy")),
            ("ToupTek", cfg!(feature = "touptek")),
        ] {
            let provider = registry.get_provider(name).unwrap_or_else(|| panic!("{name} is not registered"));
            assert_eq!(provider.name(), name);
            if !built {
                assert!(!provider.is_available(), "{name}");
                assert_eq!(provider.camera_count(), Err(CameraError::SdkNotAvailable(name.to_string())));
                assert!(matches!(provider.open(0), Err(CameraError::SdkNotAvailable(_))), "{name}");
            }
        }
    }
}
