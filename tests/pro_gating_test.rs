use night_amplifier::mount::MountError;
use night_amplifier::plugins::Plugins;
use night_amplifier::push_to::PushToError;
use night_amplifier::stacking::StackingType;

#[tokio::test]
async fn test_comet_plugin_gating() {
    // Community installs no plugin, so its comet slot is empty
    assert!(Plugins::installed().comet().is_none());

    // Check if StackingType::Comet is still reported but with appropriate info
    let info = StackingType::Comet.info();
    assert_eq!(info.id, StackingType::Comet);
}

#[test]
fn test_stacking_type_info_comet() {
    let info = StackingType::Comet.info();
    assert_eq!(info.id, StackingType::Comet);
    assert!(info.supports_stacking);
}

#[test]
fn test_push_to_plugin_not_registered_in_community() {
    // In the Community version, no Push-To plugin should be registered
    assert!(
        Plugins::installed().registered().is_empty(),
        "Community must not install any plugin"
    );
}

/// Push-To is free, GoTo is not: a build without Push-To points at the free download, never
/// at Pro, and a refused telescope still names Pro.
#[test]
fn only_the_telescope_asks_for_pro() {
    let push_to = PushToError::PluginRequired.to_string();
    assert!(push_to.contains("free Night Amplifier download"), "{push_to}");
    assert!(!push_to.contains("Pro"), "{push_to}");

    let mount = MountError::PluginRequired.to_string();
    assert!(mount.contains("Night Amplifier Pro"), "{mount}");
}
