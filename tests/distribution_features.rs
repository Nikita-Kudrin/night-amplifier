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

/// The app is built in Pro's repo. A build here under the same tag would publish a second
/// one beside it, without Push-To.
#[test]
fn the_release_workflow_drafts_notes_and_builds_nothing() {
    let workflow = read(".github/workflows/release.yml");
    assert!(workflow.contains("generate_release_notes: true"), "no \"What's changed\"");
    assert!(workflow.contains("draft: true"), "published before its downloads are there");
    for builds in ["build-dist.sh", "cargo", "upload-artifact", "files:"] {
        assert!(!workflow.contains(builds), "the release workflow has `{builds}`");
    }
}

#[cfg(unix)]
mod appimage {
    use std::os::unix::fs::PermissionsExt;
    use std::path::{Path, PathBuf};
    use std::process::{Command, Output};

    fn executable(path: &Path, script: &str) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, script).unwrap();
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).unwrap();
    }

    /// A build of Pro's repo with `tool` standing in for appimagetool, which is a download.
    /// The scripts are copies: one that ignores `PROJECT_ROOT` writes into `dir` too.
    fn build(dir: &Path, tool: &str) -> (Output, PathBuf) {
        let (tools, scripts) = (dir.join("tools"), dir.join("community/scripts"));
        let project = dir.join("night-amplifier-pro");
        std::fs::create_dir_all(project.join("dist")).unwrap();
        std::fs::create_dir_all(&scripts).unwrap();
        for script in ["build-appimage.sh", "AppRun"] {
            let from = Path::new(env!("CARGO_MANIFEST_DIR")).join("scripts").join(script);
            std::fs::copy(from, scripts.join(script)).unwrap();
        }
        executable(&tools.join("appimagetool"), tool);
        // Says where it was started and with what, as the AppImage's user would see it.
        executable(&dir.join("night-amplifier"), "#!/bin/sh\npwd\necho \"args: $*\"\n");
        let run = Command::new("bash")
            .arg(scripts.join("build-appimage.sh"))
            .args(["--version", "1.2.3", "--arch", "x86_64-unknown-linux-gnu", "--binary"])
            .arg(dir.join("night-amplifier"))
            .env("PROJECT_ROOT", &project)
            .env("PATH", format!("{}:{}", tools.display(), std::env::var("PATH").unwrap()))
            .output()
            .unwrap();
        (run, project.join("dist/Night_Amplifier-1.2.3-x86_64.AppImage"))
    }

    fn stderr(run: &Output) -> String {
        String::from_utf8_lossy(&run.stderr).into_owned()
    }

    /// Pro's wrapper names its own repo in `PROJECT_ROOT`, and its workflow uploads that repo's
    /// `dist/`. The AppImage was left in this one's, so a release had none and nothing failed.
    #[test]
    fn an_appimage_lands_beside_the_archive_of_the_repo_being_built() {
        let dir = tempfile::tempdir().unwrap();
        let (run, image) = build(dir.path(), "#!/bin/sh\necho image > \"$2\"\n");
        assert!(run.status.success(), "{}", stderr(&run));
        assert!(image.exists(), "not in the built repo's dist/: {}", String::from_utf8_lossy(&run.stdout));
    }

    #[test]
    fn a_build_without_its_appimage_fails() {
        let dir = tempfile::tempdir().unwrap();
        let (run, image) = build(dir.path(), "#!/bin/sh\nexit 1\n");
        assert!(!run.status.success() && !image.exists());
    }

    /// The unpacked AppImage, started as a file manager does: from its own folder, with no
    /// terminal.
    struct Unpacked {
        dir: tempfile::TempDir,
    }

    impl Unpacked {
        fn new() -> Self {
            let dir = tempfile::tempdir().unwrap();
            let unpacked = dir.path().join("unpacked");
            let (run, _) = build(dir.path(), &format!("#!/bin/sh\ncp -r \"$1\" '{}'\n", unpacked.display()));
            assert!(run.status.success(), "{}", stderr(&run));
            std::fs::create_dir_all(dir.path().join("home")).unwrap();
            Self { dir }
        }

        fn home(&self) -> PathBuf {
            self.dir.path().canonicalize().unwrap().join("home")
        }

        /// Dialogs are stand-ins that only note what they were told: the real ones wait for
        /// a click.
        fn start(&self, args: &[&str], env: &[(&str, &str)]) -> Output {
            let tools = self.dir.path().join("dialogs");
            let note = format!("#!/bin/sh\necho \"$*\" >> '{}'\n", self.dir.path().join("shown").display());
            executable(&tools.join("zenity"), &note);
            Command::new(self.dir.path().join("unpacked/AppRun"))
                .args(args)
                .current_dir(self.dir.path())
                .env_remove("DISPLAY")
                .env_remove("WAYLAND_DISPLAY")
                .env_remove("NIGHT_AMPLIFIER_DATA_DIR")
                .env("HOME", self.home())
                .env("PATH", format!("{}:{}", tools.display(), std::env::var("PATH").unwrap()))
                .envs(env.iter().copied())
                .output()
                .unwrap()
        }

        fn shown(&self) -> Option<String> {
            std::fs::read_to_string(self.dir.path().join("shown")).ok()
        }
    }

    fn lines(run: &Output) -> Vec<String> {
        assert!(run.status.success(), "{}", stderr(run));
        String::from_utf8_lossy(&run.stdout).lines().map(str::to_string).collect()
    }

    /// The file manager picks the folder a double-click starts in, so settings and a licence
    /// saved one day were not there the next.
    #[test]
    fn it_keeps_its_files_in_one_folder_wherever_it_is_started() {
        let app = Unpacked::new();
        let folder = app.home().join("NightAmplifier");
        assert_eq!(lines(&app.start(&["3000"], &[])), [folder.to_str().unwrap(), "args: 3000"]);
        assert_eq!(lines(&app.start(&[], &[]))[0], folder.to_str().unwrap(), "a second start");
    }

    #[test]
    fn another_data_folder_can_be_named() {
        let app = Unpacked::new();
        let folder = app.home().join("my sky");
        let run = app.start(&[], &[("NIGHT_AMPLIFIER_DATA_DIR", folder.to_str().unwrap())]);
        assert_eq!(lines(&run)[0], folder.to_str().unwrap());
        assert!(!app.home().join("NightAmplifier").exists());
    }

    /// Without a desktop (ssh, a service) xdg-open starts a text browser, or nothing.
    #[test]
    fn it_opens_the_browser_only_on_a_desktop() {
        let app = Unpacked::new();
        for desktop in ["DISPLAY", "WAYLAND_DISPLAY"] {
            assert_eq!(lines(&app.start(&["3000"], &[(desktop, ":0")]))[1], "args: --open-browser 3000");
        }
        assert_eq!(lines(&app.start(&["3000"], &[]))[1], "args: 3000");
    }

    /// A file where the folder goes: refused to root too, unlike a folder without permission.
    #[test]
    fn a_folder_it_cannot_write_is_said_where_it_can_be_read() {
        let app = Unpacked::new();
        std::fs::write(app.home().join("NightAmplifier"), "").unwrap();

        let run = app.start(&[], &[]);
        assert_eq!(run.status.code(), Some(1));
        assert!(stderr(&run).contains("NightAmplifier") && stderr(&run).contains("NIGHT_AMPLIFIER_DATA_DIR"), "{}", stderr(&run));
        assert_eq!(app.shown(), None, "a dialog without a desktop");

        app.start(&[], &[("DISPLAY", ":0")]);
        assert!(app.shown().expect("a dialog").contains("Cannot write to"));
    }
}

#[test]
fn feature_lists_are_read_as_written() {
    let manifest = "[features]\ndefault = [\"zwo\", \"indi\"]\nindi = [\"core/indi\"]\n";
    assert_eq!(feature_list(manifest, "default"), ["zwo", "indi"]);
    assert_eq!(feature_list(manifest, "indi"), ["core/indi"]);
}
