//! A release builds with `--no-default-features` and `scripts/build-dist.sh`'s own list,
//! which left INDI out of every release while every `cargo build` had it.

use std::path::Path;

fn read(relative: &str) -> String {
    std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join(relative))
        .unwrap_or_else(|e| panic!("read {relative}: {e}"))
}

/// The names in a `name = ["a", "b"]` line of `[features]`.
fn feature_list(manifest: &str, name: &str) -> Vec<String> {
    let prefix = format!("{name} = [");
    let line = manifest
        .lines()
        .find(|line| line.starts_with(&prefix))
        .unwrap_or_else(|| panic!("no `{name}` feature"));
    let list = line[prefix.len()..].split(']').next().unwrap_or("");
    list.split(',').map(|item| item.trim().trim_matches('"').to_string()).filter(|item| !item.is_empty()).collect()
}

fn distribution_features() -> Vec<String> {
    let script = read("scripts/build-dist.sh");
    let line = script
        .lines()
        .find_map(|line| line.strip_prefix("EXTRA_FEATURES=\""))
        .expect("build-dist.sh names its features");
    line.trim_end_matches('"').split(',').map(str::to_string).collect()
}

#[test]
fn a_release_ships_every_default_feature() {
    let shipped = distribution_features();
    let missing: Vec<_> = feature_list(&read("Cargo.toml"), "default")
        .into_iter()
        .filter(|feature| !shipped.contains(feature))
        .collect();
    assert!(missing.is_empty(), "build-dist.sh leaves out {missing:?}");
}

#[test]
fn feature_lists_are_read_as_written() {
    let manifest = "[features]\ndefault = [\"zwo\", \"indi\"]\nindi = [\"core/indi\"]\n";
    assert_eq!(feature_list(manifest, "default"), ["zwo", "indi"]);
    assert_eq!(feature_list(manifest, "indi"), ["core/indi"]);
}
