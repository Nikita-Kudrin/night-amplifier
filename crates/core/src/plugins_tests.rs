//! The plugin set: licence gating, slots, and how installs merge.

use super::*;
use crate::mount::testing::FakeMount;
use crate::push_to::testing::FakePushTo;
use crate::push_to::{
    AstapStatusResponse, CatalogStatusResponse, DatabaseTypeResponse, PushToEvents, PushToResult, TelescopeSettings,
};
use crate::render::stretch::SaturationBoostConfig;

struct FakeSaturation(&'static str);

impl SaturationPlugin for FakeSaturation {
    fn apply_boost_slice(&self, row: &mut [f32], _: &SaturationBoostConfig) {
        row.fill(self.0.len() as f32);
    }
}

fn name_of(plugins: &Plugins) -> f32 {
    let mut row = [0.0; 3];
    let plugin = plugins.saturation().expect("a saturation plugin");
    plugin.apply_boost_slice(&mut row, &SaturationBoostConfig::default());
    row[0]
}

#[test]
fn community_has_nothing_in_any_slot() {
    let plugins = Plugins::none().always_licensed();
    assert!(plugins.rejection().is_none());
    assert!(plugins.saturation().is_none());
    assert!(plugins.push_to_solver().is_none());
    assert!(plugins.registered().is_empty());
    assert!(!plugins.ships_rejection());
    assert!(!plugins.ships_background());
    assert!(!plugins.ships_saturation());
}

/// Nothing in this test binary activates the process licence, so a set that follows it
/// answers nothing — while still saying what it ships.
#[test]
fn an_unlicensed_set_answers_nothing_but_still_ships() {
    let plugins = Plugins::none().with_saturation(Arc::new(FakeSaturation("a")));
    assert!(!crate::license::is_pro_active());
    assert!(plugins.saturation().is_none());
    assert_eq!(plugins.registered(), ["saturation"]);

    assert!(plugins.always_licensed().saturation().is_some());
}

#[test]
fn a_filled_slot_answers_and_is_named() {
    let plugins = Plugins::none()
        .with_saturation(Arc::new(FakeSaturation("abc")))
        .always_licensed();
    assert_eq!(name_of(&plugins), 3.0);
    assert_eq!(plugins.registered(), ["saturation"]);
}

/// Two plugins in one slot read alike in `registered`; `implementations` tells them apart,
/// which is what a cache keyed on the set needs (a fake's stack is not Pro's).
#[test]
fn implementations_name_the_type_in_each_slot() {
    struct OtherSaturation;
    impl SaturationPlugin for OtherSaturation {
        fn apply_boost_slice(&self, _: &mut [f32], _: &SaturationBoostConfig) {}
    }

    let fake = Plugins::none().with_saturation(Arc::new(FakeSaturation("a")));
    let other = Plugins::none().with_saturation(Arc::new(OtherSaturation));
    assert_eq!(fake.registered(), other.registered());
    let [(slot, implementation)] = fake.implementations()[..] else {
        panic!("one filled slot: {:?}", fake.implementations());
    };
    assert_eq!(slot, "saturation");
    assert!(implementation.ends_with("FakeSaturation"), "{implementation}");
    assert_ne!(fake.implementations(), other.implementations());
    assert!(Plugins::none().implementations().is_empty());
}

/// A later install only fills what the earlier one left empty — Pro's tests register
/// a set, then a wider one, and the first plugin of each slot stays.
#[test]
fn a_merge_keeps_the_first_plugin_of_each_slot() {
    let first = Plugins::none().with_saturation(Arc::new(FakeSaturation("one")));
    let second = Plugins::none()
        .with_saturation(Arc::new(FakeSaturation("three")))
        .always_licensed();

    let merged = first.or(second);
    assert_eq!(name_of(&merged), 3.0, "the first set's plugin");
    assert!(merged.saturation().is_some(), "licence-free if either set was");
}

/// Cloning shares the set rather than copying the slots.
#[test]
fn a_clone_is_the_same_set() {
    let plugins = Plugins::none().with_saturation(Arc::new(FakeSaturation("ab")));
    let clone = plugins.clone();
    assert!(Arc::ptr_eq(&plugins.0, &clone.0));
}

struct Installer;

#[async_trait::async_trait]
impl PushToInstallerPlugin for Installer {
    async fn get_astap_status(&self) -> AstapStatusResponse {
        unreachable!("only its slot is asked about")
    }
    async fn get_astap_databases(&self) -> Vec<DatabaseTypeResponse> {
        Vec::new()
    }
    async fn install_astap(&self, _: &[String], _: Arc<dyn PushToEvents>) -> PushToResult<()> {
        Ok(())
    }
    async fn get_catalog_status(&self) -> CatalogStatusResponse {
        unreachable!("only its slot is asked about")
    }
    async fn install_catalog(&self, _: bool, _: Arc<dyn PushToEvents>) -> PushToResult<()> {
        Ok(())
    }
}

struct StackSolve;

#[async_trait::async_trait]
impl FieldObjectsPlugin for StackSolve {
    async fn objects_in_field(
        &self,
        _: &crate::frame::Frame,
        _: Option<&str>,
        _: &TelescopeSettings,
        _: &crate::detection::StarDetector,
        _: std::time::Duration,
    ) -> PushToResult<Vec<crate::background::ProtectedRegion>> {
        Ok(Vec::new())
    }
    fn cancel(&self) -> bool {
        false
    }
}

/// What a Pro build fills beside Push-To, each slot gated.
fn push_to_and_pro() -> Plugins {
    FakePushTo::default()
        .installed_in(Plugins::none())
        .with_push_to_installer(Arc::new(Installer))
        .with_field_objects(Arc::new(StackSolve))
        .with_mount(Arc::new(FakeMount::default()))
        .with_saturation(Arc::new(FakeSaturation("a")))
}

/// `(solver, catalog, installer)`.
fn push_to_answers(plugins: &Plugins) -> (bool, bool, bool) {
    (
        plugins.push_to_solver().is_some(),
        plugins.push_to_catalog().is_some(),
        plugins.push_to_installer().is_some(),
    )
}

#[test]
fn push_to_is_gated_until_declared_free() {
    assert!(!crate::license::is_pro_active());
    assert_eq!(push_to_answers(&push_to_and_pro()), (false, false, false));
    assert_eq!(push_to_answers(&push_to_and_pro().push_to_without_licence()), (true, true, true));
}

/// The stack solve is filled by Push-To's own plugin in Pro, and is background removal's.
#[test]
fn free_push_to_unlocks_nothing_else() {
    let plugins = push_to_and_pro().push_to_without_licence();
    assert!(!plugins.licensed(), "the licence itself still reads inactive");
    assert!(plugins.field_objects().is_none());
    assert!(plugins.mount().is_none());
    assert!(plugins.saturation().is_none());
}

/// The binary installs its set through a merge.
#[test]
fn a_merge_keeps_what_is_free_from_either_side() {
    let free = || push_to_and_pro().push_to_without_licence();
    let empty = Plugins::none;
    assert_eq!(push_to_answers(&empty().or(free())), (true, true, true));
    assert_eq!(push_to_answers(&free().or(empty())), (true, true, true));
    assert_eq!(push_to_answers(&push_to_and_pro().or(free())), (false, false, false), "the first plugin stays as it was");
}

#[test]
fn a_build_without_push_to_has_nothing_to_free() {
    assert_eq!(push_to_answers(&Plugins::none().push_to_without_licence()), (false, false, false));
}
