## Project Overview

Night Amplifier is an EAA (Electronically Assisted Astronomy) live stacking and auto-stretching engine in Rust.
Pipeline: raw-CFA correction → debayer → detection → registration → stacking → background → render.

## Code guidelines

When interacting with this repository suggest architectures that are scalable, maintainable, secure, and highly
readable.
Always prioritize long-term maintainability over quick hacks.

Apply these core design philosophies to all code generation and changes:

SOLID Principles:

- Single Responsibility: One reason to change.
- Open/Closed: Open for extension, closed for modification.
- Liskov Substitution: Subtypes must be substitutable for base types.
- Interface Segregation: Many client-specific interfaces are better than one general-purpose interface.
- Dependency Inversion: Depend on abstractions, not concretions.
- DRY (Don't Repeat Yourself): Abstract shared logic into reusable utilities, but do not force abstractions prematurely
  if
  it couples unrelated domains.
- KISS (Keep It Simple, Stupid): Avoid over-engineering. Choose the simplest solution that effectively solves the
  problem.

- Files over 500 lines: consider refactoring/extracting.
- Follow standard Rust conventions for backend; the frontend is strict TypeScript (`exactOptionalPropertyTypes`,
  `strictTemplates`, type-aware promise lint): no `.js` in `web/src`, relative imports without an extension, no
  `any`, and a fire-and-forget promise marked `void` (it must handle its own errors).
- Write tests for new or changed functionality.
- Don't write obvious comments — code should be self-describing; comment only non-obvious behavior.
- Keep comments, doc comments, and prose summaries (module docs, AGENTS.md sections) to 5-10 lines per point: state
  the non-obvious "why" and any load-bearing numbers, cut restated context and hedging. If an explanation is still
  ballooning past that, split it or link out rather than let it sprawl. Exempt: runnable doctest/example code,
  wire-format/byte-layout tables, and other structured reference data (tables, one-fact-per-line lists) — tighten
  wording there without breaking the structure that makes them scannable. `tests/comment_budget.rs` enforces it:
  10 prose lines a comment block, 15 for `//!` module docs (Pro runs the same file).
- Clippy is the linter (`[workspace.lints]` in Cargo.toml, limits in `clippy.toml`): defaults plus functions ≤150
  lines, nesting ≤6 blocks, and a `// SAFETY:` comment on every `unsafe` block and impl. CI denies warnings; a
  justified exception is a local `#[allow]` beside its reason, never a crate-wide one. CI lints on x86_64, aarch64
  and Windows (Pro adds macOS): a C `long`/`char` cast clean on one is a lint on another, and Linux x86 saw none.
  `rust-toolchain.toml` pins the toolchain in all three repos (`rust-version` too, but in License), as each stable
  release adds lints: bump it on purpose, fixing what it flags.
- Avoid expensive operations; never run extremely heavy ones on the fly.
- Optimize imports and remove unused code you created. No crate-wide lint `allow`s (in both repos): `dead_code` and
  `unused_imports` (and clippy's argument count) are allowed only on vendored SDK binding modules, and an import
  only a `#[cfg(test)] use super::*` child needs belongs in that child, or the non-test build warns. CI's vendor job
  builds with `-D warnings`.
- Avoid deep nesting — use if+return to simplify.
- ALWAYS prefer editing an existing file over creating a new one.
- Update docs (*.md, especially the VitePress manual in `manual/`) after code changes, concisely.
- `manual/*.md` is rendered twice: by VitePress for the app, and by skycontrast.com. Keep it plain GitHub Markdown: no
  `:::`, `{{ }}` or `@include`; links as `./page.md#anchor` with GitHub's heading ids; images local. A new page needs an entry
  in `manual/navigation.json`, whose title is the page's `#` heading. `scripts/check-portable.mjs` enforces this.
- The manual is for someone who can use a telescope but has never stacked, then for the expert. Each control: what it
  does, when to change it, default and range (Pro builds ship their own: Pro's `tests/plugin_defaults.rs`); trade-offs
  go in `<details>`, never a heading or a warning. Explain a term where a beginner first meets it. UI labels
  verbatim; no internals, history or measurements. `getting-started.md` ("Your First Stack") changes only if the
  first stack does. `npm run docs:build` also fails on a link to a missing heading (`scripts/check-anchors.mjs`).
- After big changes, run backend and frontend tests.

When asked about review follow instructions from @.agents/skills/code-review/SKILL.md.
When asked about refactoring follow instructions from @.agents/skills/refactoring/SKILL.md.

## Architecture

When designing new features or refactoring, adhere to the following architectural principles:

- Clean/Hexagonal Architecture: isolate core domain logic from UI, DB, and third-party APIs via interfaces/ports.
- Domain-Driven Design: group code by feature/domain, not technical role (controllers/models/services).
- Separation of Concerns: each module/class/function has one well-defined responsibility.
- Asynchronous Communication: favor event-driven (Pub/Sub, queues) for long-running or cross-service work.
- Design for Failure (Resilience).
- Plugin system: performance-critical / Pro-only logic lives behind traits, collected in one `plugins::Plugins`
  value (rejection, background, planetary, saturation, denoise, AI denoise, comet, Push-To's solver, catalog and
  installer, the field-objects port background protection solves stacks through, and the telescope mount) so Community works standalone. The binary `install`s its set via `app::run`; `AppState::plugins` carries
  it to stacking, rendering and Push-To, so a test hands in its own set (`always_licensed` for fakes) instead of
  filling process-wide slots. Accessors are licence-gated per call: a lapsed licence degrades the next frame.
  **Push-To is free but closed source**: Pro's `PluginSet` installs it with `push_to_without_licence()`, so it answers
  without a licence in the one released app (Pro's crate) and is missing from a build of this repo, whose messages
  name the free download, never Pro. The mount and `field_objects` stay gated. Pro decides what is free, not a slot.
  A Pro default is keyed on the build (`best_available`, `ships_*`) and resolved per frame (`resolve_rejection`,
  background subtraction and the boost gated on their plugin in `get_render_pipeline_config`): an unresolved RBF
  once failed every lapsed frame's background, and a boost Community could not run held the contrast out of the LUT.
  Fakes for other crates' tests live in `plugins::testing` (`test-support`): `FakeBackground` is a plane.
- Layers are crates, so Cargo enforces them: `night_amplifier` (root: `server`, `app.rs`, binary; re-exports the
  others at their old paths) → `night_amplifier_session` (`crates/session`: use cases, `AppState`, events) →
  `night_amplifier_core` (`crates/core`: the domain). A `cfg(test)` shortcut in session (e.g. `DISCOVERY_TIMEOUT`)
  only exists for session's own tests — test it there, not through the server. Plugin traits speak domain types — `push_to::{types, events}` (the `PushToEvents` port), `stacking::CometSettings`,
  `render::denoise::DenoiseSettings` — and the session maps them to `ServerEvent`. Pro never imports `server`, and
  `session` only in tests.
- Errors at a boundary are typed: plugin traits return `StackError`/`PushToError`, `LiveStacker` a `LiveStackError`,
  use cases an `ApiError` (Push-To's a `PushToError`), and the server maps each to HTTP once
  (`HttpStatus`; a handler answers `ApiReply` and hands errors on with `?`). Routes used to pick
  their own status, so a missing Push-To plugin was a 404 on one route and a 500 on the next; it is 403 everywhere.
- `AppState` is aggregates that keep their locks private (`CameraRoster`, `CaptureControl`, `SessionStats`,
  `SettingsStore`, `CaptureResume`, `PushToState`): std locks never held across an `await`, so capture threads read
  without `block_on`, and a decision taken on an earlier read goes through the aggregate's `transition`
  (compare-and-set): a bare read lets two concurrent Starts both pass. Bare locks stay private. The capture state
  has no plain setter outside tests (a Stop during startup was overwritten by `Capturing`), and Start refuses
  `Stopping`: it reset the cancel flag the stopping pipeline polls, which then captured on behind `Idle`.
- f32 normalization: all pixel math uses [0.0, 1.0] to prevent overflow.
- Pixel constants have one home, never a retyped literal (Pro too): `frame::{luminance, LUMA_REC709, sample_to_u8,
  sample_to_u16}`, `render::simd::luminance_x4`, `statistics::MAD_TO_SIGMA`. `LUMA_REC601` only where a consumer was
  built on it (simulator, AI denoise). The ~45 copies these replaced were bit-identical; keep the summation order.
- Rayon for multi-core processing; no allocations in hot paths (pre-allocated buffers where possible).
- ARM friendly (optimized for Raspberry Pi 5); FFI safety — all C/C++ calls wrapped with `catch_ffi_panic`.

# Test Guidelines

If you can't fix a test, don't simplify it into not testing the idea. Tests can take a minute or two; benches longer.
**Never run benchmarks alongside other tests/tasks** — it skews the numbers. One benchmark run per **machine**
at a time, counting other worktrees, checkouts and sessions: check `pgrep -af '[_]benchmark-|[c]argo bench'` comes
back empty before starting, and wait otherwise. Real-data fixtures live in
`DEFAULT_FIXTURES` (`tests/integration/common.rs`), download on demand, and count as present only if they hold
the files and bytes registered from their archive (`Contents`: a hand-cut IC 59 passed for the published set, and
a stack cut from it put IC 63 0.46 of a frame off); a test wanting one calls
`stack_depth_grain_tests::managed_session`, which **panics** rather than skip. A pending set registers its
contents too. Coordinates measured on a stack name its size (`NamedTarget::frame`).
Measurement instruments (`tests/integration/instruments.rs`) are shared with Pro via `#[path]` — no `crate::`.
A stacking test replays a fixture through `instruments::Replay` (simulated camera → `convert_captured_frame` →
`stack_frame`; a SER in the directory is one frame per frame it holds, its mosaic served raw), never a re-wired
copy of the pipeline: the old batch `StackingPipeline` scored 59 % on a set
production stacks at 87 %. A whole session at shipped settings is `instruments::replayed` (with `stack_snapshots`/
`accumulator_snapshots`, always on `load_sub`): stacked once a run into `target/tmp/replay-cache/<run>` (`replay_cache`;
nextest's run id, else a fresh directory per process: a bare pid repeats in a container), read back bit for bit by
every other test, never by another run — an earlier build's stack would pass for this one's. Its key names each
plugin slot's type (`Plugins::implementations`), not the plugin's state. An entry is about a frame per depth; a run's
entries stay until the next run. CI runs every module reading it on one runner (`REPLAY_MODULES` in `ci.yml`); the
other partitions set `NA_REPLAY_CACHE=elsewhere`, which fails a test that reaches it (`off` turns it off; any other
value moves it). A test rendering a stack's depths renders every one through `instruments::replay_held`
(one `PreviewAnalysis` and `StackCrop` per order, cut by `cut_for_render` as the render task holds and cuts them,
so its crop moves are probed), never a fresh analysis per depth:
fresh renders gave M33 back 4 levels production never shows, and hid the deep dumbbell's 3 at an auto-crop change.
**INDI runs against real libindi drivers** (`tests/indi_simulator.rs`, `tests/indi_sim/`): an `indiserver` per test
on its own port, abstract socket and `HOME` (drivers write `~/.indi`), drivers started by name through its fifo, its
log kept under `target/tmp/indi-sim/` when the test fails. Ignored by default (`cargo test --test indi_simulator --
--ignored`), **failing** without `indiserver`; CI's `rust-indi-simulator` runs it on the PPA's libindi and Ubuntu's
1.9.9. Frames are checked against cfitsio reading the same BLOB (a second client gets it too), never fixed values:
the simulator's noise is random. `FakeCcd` stays for what no driver does on demand, held to the simulator's shapes
by `fake_contract_tests` — its FITS lacked the `BZERO` every libindi frame carries, so no test saw the decode bug.
It answers settings as the simulator does (echoed Ok; a refusal in Alert with its reason), scriptable per property.
Its trimming, unsized and fixed-region modes follow the drivers' sources: no simulator does any of them.
A harness readiness check reads the server's own log: a bare connect reached another test's server on a shared port.
Server tests fake cameras with `camera::testing::FakeCamera` (builder, plus shared `CameraControls` to script or
count calls at runtime), not a hand-written `Camera` impl; Pro's tests get it, `FakeCatalog` and
`AppState::new_for_testing` via `test-support`.

## Benchmark sizing

Every case ≥~100ms (below that, overhead/thermal noise dominates); every bench binary ≤~30s. Repeat pure routines
`REPS`× in `b.iter` (suffix `_xN`); for in-place mutation use `iter_batched_ref` over `REPS` clones, never
`frame.clone()` inside `b.iter`. Match production input size/shape, and bench whole-pipeline sums too, not just
per-stage.

## Build & Test

**Prerequisite:** `nasm` (for `turbojpeg-sys`/libjpeg-turbo SIMD). `dev` profile is `opt-level = 1` in both repos
(image tests ran ~7x slower at 0) — expect optimised-out locals in a debugger.

```bash
cargo build --release
cargo test --no-fail-fast                                           # fast unit tests, all three crates
cargo clippy --workspace --all-targets --features telemetry,api-schema -- -D warnings  # as CI lints
cargo test --test integration_pipeline -- --ignored --test-threads=1 # integration (slow, ignored by default)
cargo bench --bench <name> -- --noplot                              # see Benchmark sizing
cargo run --release -- [port]
cargo run --release --features telemetry -- --telemetry
cargo run --release -- --span-timings                               # per-stage durations on span close
UPDATE_API_TYPES=1 cargo test --features api-schema --test api_types # regenerate web/src/composables/api.{types,settings,events}.ts
```

**Every run goes to the end**: `.config/nextest.toml` (both repos) sets `fail-fast = false` for every nextest
run, CI's archive runs included, and `cargo test` takes `--no-fail-fast` (no config key; it stops at the first
failing binary otherwise). A fail-fast run once left 114 of Pro's 156 integration tests unrun behind one failure.

**Licences and the third-party notice**: `scripts/licenses.sh` (Pro's wraps it) runs `cargo deny check licenses`
against `deny.toml` and regenerates `licenses.txt` with cargo-about (`about.toml`, `about.hbs`) for `build-dist.sh`'s
features on every release target, splicing in the npm notices `npm run build` / `npm run docs:build` write
(`web/`, `manual/third-party-licenses.txt`; a licence outside the allow-list, or a package with no licence text and no
`MISSING_LICENSE_TEXTS` entry, fails the build) and Pro's `licenses-extra.txt`. After a dependency change: build both,
run it, commit the results; CI's `licenses` job and Pro's release run `--check`. Each binary hands its `LicenseTexts` to
`app::run` (read from the working directory, no shipped build had them). Bundled C libraries: libjpeg-turbo,
CFITSIO + zlib are clarified with checksummed licence files in both configs, AWS-LC (complete manifest) only in
`about.toml`, which cuts its LICENSE per licence. A failing checksum is a changed licence to re-read, never a hash to
refresh blindly (cargo-deny falls back silently, so the script's cargo-about check is the alarm).

**Credits** (About's *Credits & Legal* tab, `credits.rs`): a hand-written list by category, each entry naming what
the notice calls it (a listed package and its licence, or a phrase of the hand-written part, whose licences the
quoted text must word: `NOTICE_WORDING`). `notice_mismatches` fails the edition's test once a regenerated notice
drops one: the old hand-written notice listed crates gone for months. Pro's entries ride in `LicenseTexts::credits`.
`notice.rs` reads the notice back by component (`/api/about/credits`; the EULA gate's `software-licenses` has it
whole), so each card and each other component, grouped by section, folds its own texts, each sent once. A note naming
its package ("via aws-lc-sys") goes with it and takes its section's intro along; an intro nothing shows and prose no
card quotes (the disclaimer) are notes. `unshown_lines` holds each edition to showing every line: the catalogs' "not
part of the application download" was once shown nowhere.

**Advisories**: the `advisories` workflow (Pro's too, through `.github/actions/advisories`) runs `cargo deny check
advisories` and `npm audit --audit-level=moderate` on `web/` and `manual/`, blocking on PRs that touch a manifest or
lockfile and weekly otherwise, so a new advisory never fails an unrelated PR. A vulnerability is fixed, never ignored:
`deny.toml` ignores only unmaintained crates with no successor, mirrored in the licence repo's (chrono is in its API).
Prefer `cargo update -p <crate>` over a blanket `cargo update` (307 crates the one time it was tried). npm overrides
have no room for a reason, so here: `manual/` forces vite ^6.4.6 under vitepress 1.6.4 (pinned to vite 5, every
release vulnerable) until a stable vitepress 2; `web/` lifts js-beautify's editorconfig and glob (under
`@vue/test-utils`, which pins vulnerable ones). Drop an override once its parent's own range is safe.

**Clippy while editing**: point the IDE's on-save check at clippy (rust-analyzer `check.command = "clippy"`, or
RustRover's external linter). It costs about a second over `cargo check` (2.0 → 2.8 s after touching one core file).

**One app is released, from Pro's repo.** A `v*` tag here only drafts the GitHub release with its generated notes; the
same tag on Pro builds and adds the downloads to that draft (`COMMUNITY_RELEASE_TOKEN`), so tag Community first: Pro's
workflow waits 5 minutes for the draft, then fails before building, and never builds a tag from Community's `main`.

**The AppImage starts through `scripts/AppRun`**, which gives a double-click what it lacks: one data folder
(`~/NightAmplifier`, or `NIGHT_AMPLIFIER_DATA_DIR`), `--open-browser` on a desktop, a dialog when the folder is not
writable. It changes folder before the binary starts, as Pro reads `license.jwt` from the working directory first thing.
The server takes its port (`Server::bind`) before it looks for hardware, so a second double-click only shows the page.

**CI steps both repos repeat are composite actions in `.github/actions/`** (system deps, npm, benchmarks, disk
space); Pro runs them from its Community checkout (branch of the same name, else `main`), so a change to one lands
in Community first. Pro's own `checkout-siblings` does that checkout; step timeouts stay at the call site.

Frontend commands (install/dev/build/typecheck/lint/test) run from `web/` — see README. There is no formatter:
format by hand as the surrounding file does (Prettier was removed — no config reproduced the code, it rewrote 193
of 262 files and the generated ones). Always run `cargo test --no-fail-fast` after changes, `npm run test:run` and `npm run typecheck` too.
A frontend test that reaches `fetch` unmocked fails (`src/testSetup.ts`) even where the code swallows the error:
happy-dom sends `/api/...` to `localhost:3000`, so one sent 40 real requests a run that anything on that port would
have answered mid-test.

## Core Modules (crates/core/src/, crates/session/src/, src/)

| Module             | Purpose                                                                       |
|--------------------|--------------------------------------------------------------------------------|
| `frame/`           | `Frame` with normalized f32 pixels; format conversion                         |
| `fits/`            | FITS read/write; NAXIS layout                                                  |
| `debayer/`         | RGGB/BGGR/GRBG/GBRG; Bilinear + Superpixel                                     |
| `cfa/`             | Raw-CFA stage before demosaic: hot pixels, row/column FPN                      |
| `render/denoise/`  | Denoise plugin boundary: settings, config data, buffer pool, `ai_compute`      |
| `detection/`       | Star detection, CoM centroiding, FWHM/SNR                                      |
| `registration/`    | Triangle matching + RANSAC → `AffineTransform`                                 |
| `stacking/`        | `MasterStack` accumulator, rejection, warping                                  |
| `background/`      | Background plugin boundary: wire types, `BackgroundConfig`, the `BackgroundModel` handle, catalog protection |
| `render/`          | Stretch, autostretch solver, white balance, S-curve; `display/` the f32 → RGB8 kernels and PNG |
| `render/planetary/` | Planetary's levels, max-channel curve and per-camera daylight balance          |
| `camera/`          | Traits + vendor SDKs + simulator                                               |
| `planetary/` / `ser/` | Correlation alignment, frame quality + best-share selection; SER video read/write |
| `disk_writer/`     | Async bounded-queue frame writer                                               |
| `plugins/` / `push_to/` / `mount/` | Pro-delegated trait definitions, incl. Community-side Push-To and the mount (impl in Pro) |
| `crates/session/`  | Application layer: `AppState`, capture/guide threads, camera lifecycle, services, events |
| `server/`          | Axum REST + WebSocket adapter over `session` (api, ws, dto, assets)            |
| `app.rs` / `parallel.rs` | Shared `app::run()`; `balanced_chunk_len` rayon partitioning, both shared with Pro |
| `ffi_safety.rs` / `native_library.rs` | `catch_ffi_panic`; eager dlopen of vendor libraries             |
| `logging.rs` / `telemetry/`   | `tracing` + optional OpenTelemetry (OTLP)                           |

### Server & Web Frontend (src/server/, web/)

Axum: REST `/api/*`; WS `/ws/stream` + `/ws/guest` (JPEG), `/ws/eyepiece` (lossless LZ4), `/ws/events`
(JSON). `GET /api/cameras` carries `phase`/`warmup_remaining_s` for every client, not just the one that acted.
Routes (`server/api/mod.rs` is the source of truth; 🔒 = needs a Pro licence, 🧩 = free but needs Pro's plugin; 403 without):

| Group        | Routes under `/api`                                                                              |
|--------------|---------------------------------------------------------------------------------------------------|
| About        | `about/license` GET/POST, `about/software-licenses`, `capabilities`, `ai-compute`, `ai-compute/benchmark` POST |
| Cameras      | `cameras`, `cameras/{id}`, `cameras/{id}/connect`·`disconnect` POST, `cameras/recovery/{role}` DELETE, `view/camera` PUT |
| INDI / sim   | `indi/test`·`detect` POST, `simulator/configure` POST, `simulator/config`, `simulator/{index}` DELETE |
| Capture      | `capture/start`·`stop` POST, `capture/status`, `eyepiece/snapshot`, `streams/viewers`             |
| Settings     | `settings` GET/POST, `settings/reset` POST, `settings/stacking-types`                             |
| Push-To 🧩   | `push-to/status`, `push-to/target` POST/DELETE, `push-to/cancel`·`config` POST, `push-to/catalog/search` |
| Mount 🔒     | `mount/status`·`devices`, `mount/connect`·`disconnect`·`stop`·`unpark`·`site` POST; a GoTo is `push-to/target` |
| Installs 🧩  | `astap/status`·`databases`, `astap/install` POST, `catalog/status`, `catalog/install` POST         |

**Every `/ws/events` event is a topic or a notice** (`session::events::sync`). A topic is state the server can always
restate, *including "none"* (`target_cleared`, `camera_recovery_cleared`), and is changed before its event is sent —
one aggregate records and announces under one lock (`PushToAnnouncer`, `Installs`, `DiskWarning`, `RecoveryStatus`).
A notice (`error`, `focus_mode_left`) may be lost. `ServerEvent::topic()` has no wildcard arm, so a new event does not
compile until classified. On connect and after a `Lagged` client (whose backlog is dropped, debug log only, no toast)
`send_sync` sends every **Value** topic's snapshot then `synced {cause, dropped}`, on which the client re-reads every
**Refetch** topic (settings, AI compute, camera list) via `resyncOn` — the list as `?discover=false`, the last
enumeration's devices: one per sync opened every idle QHY/ZWO camera on each reconnect and lag of every page. Before this, only 4 of 37 events were
restatable: a lost install end froze the installer and a lost `push_to_blocked` was never recovered, by any client.
Sticky topics need an end: `Installs` runs one install per kind (409 `InstallInProgress`; a refused second one once
failed the first), and a page that is installing reads a sync's `idle` as interrupted, not done (a restart showed
"installed"). A recovery give-up stays until a connect into the role or `DELETE /api/cameras/recovery/{role}` — the
warning's dismiss — since a page-only dismissal came back on every sync, all night.
`api.events.ts` is generated with every event's topic and kind; an event that flattens an enum
(`*_install_status`) is a union of its branches. Every handler table is `satisfies EventHandlers`, so a handler for
an event the server never sends, or a field it does not carry, does not compile; a handler may be async (`dispatch`
logs a rejection as it logs a throw, as `useWebSocket` does for `onMessage`);
`useEventStream.catalogue.test.ts` fails a state event no table handles (type-level, and once wired) and a refetch
topic not re-read on sync.
**Viewer sockets follow the operator**: `/ws/stream?source=` is fixed per socket (`/`), but `/ws/guest` and `/ws/eyepiece`
show `AppState::viewed_camera` (set by `/`'s Guide toggle via `PUT /api/view/camera`, snapshot route too) and switch
in place; their viewers have no control. A guide *disconnect* falls back to Main only after the roster says so
(`WarmingUp`, else the entry gone — before it, a racing select strands the view); a recovered fault keeps it.
`ViewedCamera` announces each change from under its lock, so racing toggles reach clients in order.
`GET /api/eyepiece/snapshot?circular=` is the only REST route returning image bytes; native size is costly, so
`SNAPSHOT_SLOT` *refuses* rather than queues (503 + `Retry-After`).

Vue 3 SPA, mobile-first, dark theme, proxying `/api`/`/ws` to `localhost:9955` in dev. Pro-only controls stay
visible and locked (`BaseProLock`) on `/api/capabilities`, and a `locked` `BaseToggle`/`SettingSelect` reads off (what
runs) over the saved value, which a licence brings back: the Pro build's defaults are on. A pasted licence re-reads the
capabilities (`AboutDialog`'s `licensed`), or the open page stayed locked until a reload. `useCatalogSearch` skips a programmatic query by
*value*, never a one-shot flag — a flag-based version once left M1-M9 unfindable after clearing a 1-character query.
Sockets: `useWebSocket` (reconnect, ping; no answer within `livenessTimeout` — two ping intervals, five minutes for
image streams, since a lossless frame on weak Wi-Fi outlasted a minute and was cut mid-frame forever — drops a
half-open socket with close code 4000, which the server logs beside each frame slower than 10 s to send),
`useEventStream`, `useImageStream`.
**`/ws/events` has one dispatch path**: `useEventStream` is the socket plus `on(type, fn)`, every message handed to
its type's subscribers in order — the domain tables in `composables/events/` first, then the stores, which subscribe
through `connectEvents` from `App.vue` (a `lastEvent` watcher saw one of two events landing in a tick). **One writer
per ref**: Push-To's target is written only by `events/pushToEvents.ts` (the panel hands it answers via `aimAt`),
settings only by `settingsStore`: `applySettings` (`useApplySettings`) adopts the POST's answer, and `refresh` never
runs beside a write, coalesces, and drops an answer older than the one adopted — an edit is one POST and at most one
GET (it was a POST and 2-3 GETs). A refresh asked during a request reads once more after it. Every `api.ts` call has a deadline (15 s; 120 s for connect, capture
start/stop, installs, snapshot): one hung POST held every settings refresh behind it. Stores are `createX()` + a module default + `__resetForTests()`; a composable's
lifecycle hooks go through `lifecycle.ts` (`tryOn*`), which a bare call or a module store skips. Polling only while
the socket is down: AI compute follows `ai_compute_changed` and the saved choice, a failed first load retries on sync.
**`api.types.ts`, `api.settings.ts`, `api.events.ts` (and the tests' `src/test/api.examples.ts`) are generated** from the Rust wire types, the code that clamps settings and `ServerEvent::examples()`
(`tests/api_types.rs`, feature `api-schema`, which derives `schemars::JsonSchema` only in that build); CI fails a
stale one. `DEFAULT_SETTINGS` *is* the server's default, and a control's range comes from `serverLimits(path, ui)`,
which may narrow but never widen it (`constants/serverSettings.test.ts`), and takes only a path the server clamps
(`ClampedPath`); constants live by domain behind `constants/index.ts`, help copy per panel in `constants/help/`. A settings panel section is its own component that
mirrors its keys of the panel's `settingsMirror` (`useSectionMirror`, which leaves keys edited but not yet sent out
of syncs) and emits `apply(key, value)`; one that must await the save takes it as a prop. The server replaces the
`WHOLE_GROUPS` (`eyepiece`, `denoise`, …) whole, so a section emits only the fields it changed and the panel
(`useGroupWrites`) sends them over its copy, fields still in flight laid over any answer: an earlier write's answer
once took a later edit back out, and the next write reverted it on the server. An emptied number field
sends nothing and reads its last value again (`''` was a 422, `Number('')` a 0); `ui/NumberField` also shows the value
in force once a save settles, since a value the server clamped back redraws nothing by itself. Only a typed number debounces (`SETTINGS_DEBOUNCE_MS`); a slider release or a
select sends at once. Cooler, dew heater and binning save through `useCameraHardwareSettings`, which names `camera_role` (binning
without it rebinned the imaging camera while the guide was selected).
**Debounce through `useDebouncedCall`**, which flushes on unmount: Vue drops an `emit` from an unmounted component,
so a hand-rolled timer lost an edit made just before its panel closed; a one-shot delay goes through `useTimeouts`,
and a window/document listener through `useEventListener` (`useClickOutside`), both cleared on unmount.
**Both views draw through `useFrameRenderer`**: WebGL2 → WebGL1 → Canvas2D per canvas, a JPEG decoded once for every
eye, one decode at a time with the newest waiting frame next (dropping every overtaken decode froze a view whenever
decoding was slower than the frame rate), the last image held for a restored context or a new canvas. A canvas hands out
one context type for life, so `useWebGLRenderer` probes each GL version on a scratch canvas first — a WebGL2 shader
failure on the real one once left it blank, with no Canvas2D fallback. The sidebar is **one tab at a time**
(`useSidebarTabs`: Main, Push-To, Settings), each mounted on first visit and then only hidden (`v-show`) —
remounting dropped typed coordinates and refetched. A hidden panel's watchers keep running, so mounting writes only
to record the selected camera, never optics (`useTelescopeSetup` once rewrote the telescope block on every Push-To
open), and a kept-mounted panel **follows** server state rather than snapshotting it — a profile map read once wrote
the main scope's focal length over the guide's seeded profile on the next camera click. A stored profile is shown
**whole** (a seed's missing focal length stays missing), a connect broadcasts `settings_updated`, and a sync
arriving mid-save is held until the save settles: each gap once posted the previous scope's optics or a stale value.
The camera list lives on Main, so a section editing the selected camera names it (`SelectedCameraTag`; Equipment,
with none selected, names the profile it edits), and a debounced edit is bound to that camera.

**Shared homes**: App state is provided once (`provideAppContext`) under typed `InjectionKey`s (`Symbol.for`, so a
re-imported module names the same keys), read through one accessor per key in `appContext.ts` (`useSettings()`,
`useCapabilities()`, `useSelectedCamera()`, …), each with its one default — a script-side read of the provided readonly
ref once locked comet stacking for every Pro user. Tests provide by name: `mountWithDefaults`, or `contextProvides({…})`
in a mount's `global.provide`. `globalError` replaces the whole page, so only a failed first load sets it; a request
the live view was refused is reported over the image (`useTransientMessage`). `api.ts` rejects with an `ApiError`
carrying the HTTP status; a caller to whom a Pro feature is optional uses `ignoreProOnly`, never a bare `catch {}`. Formatters, coordinates (rounded *before*
splitting), FOV (`2·atan`, as Pro's solver) and view geometry live in `utils/`. Styles take tokens from `main.css`
`:root` (colour, type scale, radii, z-order, shadows) and its shared classes; `src/styles.test.ts` fails an undefined,
self-referencing or fallback `var()` and any colour literal outside `:root` (an undefined `--danger` once blanked nine
components' error icons). A pressed button is `button.btn.active` in `main.css`, never a rule of its own (the
test checks): a touch screen leaves `.btn:hover` stuck on the tapped button, which hid each copy's active colour. Test helpers live in `src/test/`: `mockApi` (an override of the wrong shape does not compile), fixtures typed by `api.types.ts`,
`createEventStreamStub` held to `useEventStream` and `serverEvent(type, fields)` typed by `api.events.ts` and
complete (its fields over the event's required ones, a nullable one `null`: a handler reads them without a fallback),
`settings(overrides)` (a partial group over its default; the panel's `settingsMirror` is a plain copy), `mountWithDefaults`, `stubFetch`, `viewMocks` and `liveView` (the image views' stream and
renderers), `renderStubs` (canvas contexts as a browser hands them out); tests sit beside their source (`X.test.ts`, `X.<aspect>.test.ts`). Wire enums the UI
spells (`CAMERA_PHASES`, `STACKING_TYPES`) are constants held to its `*_VALUES`. A wire value the UI compares
against is a Rust enum, never a `String` (`DirectionHint`, `CaptureStatus.state`, an install event's `stage_id`);
the server sends no display text the UI does not show.

## Camera Notes

- **Camera roles**: at most one `Main` and one `Guide`, held per role by `AppState::roster` (`CameraRoster`):
  entry, selection, phase, status and fault records under one `std` lock, so a disconnect is one transaction and
  capture threads read a phase without `block_on`; a decision taken on an earlier read moves the phase with
  `transition` (compare-and-set). Every handle/monitor/cancel-token lives in `slot(role)`. `connect` to a taken role
  swaps while idle, else `CameraRoleBusy`.
- **Cooler lifecycle**: `Precooling → Idle → Capturing|Guiding → WarmingUp`, ramped ≤5°C/min. **Disconnect** stops
  capture first and cuts an in-flight sub short (stack saved) before closing the cooler — Stop alone once let
  a 300 s sub outlast it; a watchdog ends every warm-up by deadline regardless of the monitor. It waits 5 s for the
  capture, then answers *WarmingUp* and the hand-back starts the warm-up. It runs on its own task: 2026-10-24's
  dropped requests (a page reload) only stopped the capture and never warmed up or closed the camera.
- **Per-camera profiles** are keyed `"{provider}/{model}"`; **telescope profiles** by camera *name*, seeding the
  solver's FOV — without a seed, two bodies of one model share one FOV and ASTAP fails to solve (once cost 19 min).
  A settings write restarts a solve only if the **solver camera's** resolved optics or binning change
  (`optics_change`, `AppState::solver_camera`): the UI re-posts the selected camera's profile as the flat block,
  which restarted the solve on every camera click. Profile writes **upsert**, and the UI sends only the profiles it
  changed: a whole map fetched before a connect's seed erased it, and the guide solved on the imaging scope's optics.
- **Vendor SDKs are dlopen'd, never linked or shipped**: an unused `#[link]` breaks every build without that SDK,
  and QHY grants no redistribution. QHY/ToupTek/SVBony bind eagerly, since a lazy unresolved symbol kills the
  process at first call. C `long` is 32-bit on Windows, widen with `i64::from`.
  Calls go through `sdk_call`, `sdk_setting` or `sdk_reading`; "no frame yet" is told by code (`WaitError`), never by
  text. ZWO's and ToupTek's handles take their function table, so a test scripts one (`sdk::fake`) and reads what it
  was sent (`call_log`).
- **Guide camera is one thread, not the pipeline**: nothing stacked/queued, started by `connect` so solving/preview
  work *while* framing. Post-processing runs only while `guide_stream.has_viewers()`; solving/raw saving sit above
  both early exits. Raw saving is a debug-mode diagnostic (`saves_guide_raw_frames(state.debug_mode())`): outside
  it a saved switch is ignored, not cleared. `AppState::debug_mode` is set once by the server and is what
  capabilities report as `debug_logging`, since `tracing::enabled!` answers per crate and the UI could hide a switch the
  session still obeyed. Two `FrameStream`s, two counters, so one camera's payloads can't invalidate the other's;
  both encode JPEG and lossless per watched family (`stream_encoding::encode_watched`).
- **QHY and ToupTek handles are pointers** the close frees: every shim call goes through `open_sdk`, which refuses
  once the lease has closed. QHY's frame calls take no length and may write `GetQHYCCDMemLength` bytes, past the
  ROI's frame; a smaller buffer reads through a scratch copy. ToupTek refuses a buffer under its RAW frame.
- **Vendor closes take a device *index*, not a handle** — a stuck call's late `Drop` can close a reconnected
  camera; every close goes through `lease.begin_close()`, and an abandoned handle is never closed eagerly. A close
  can hang for minutes: `release` bounds a Disconnect's (5 s), `release_faulted_handle` never waits, and both count it
  in `sdk_calls`, which a Connect and a reopen wait on.
  `{provider}_{index}` ids follow USB enumeration order, so a guide reconnect can install the *imaging* camera —
  recovery keeps a device's **recorded id** even if the index moved.
- **Vendor capture loops share `camera::exposure::ExposureLoop`**, INDI's too: a vendor implements `SdkExposure`
  (apply, start, abort, poll, plus its quirks) and the loop owns re-apply, stream/single switching, cancel and stall.
  It sends a config's cooler setting apart from the rest, the stream left running, and retries a refused one every
  2 s: a capture or guide loop holds the handle, so its config is the only way a ramp step reaches the camera, and
  four of six backends once left it out. A frame's size comes from `CaptureConfig::frame_dimensions` alone, cut to
  the SDK's `CameraInfo::frame_step`: half of an ASI2600's 6248 is 3124, which ZWO refuses.
  The stall clock starts on entering `capture`, re-apply included (`CaptureConfig::stall_budget` says why). A stream
  is always stopped *before* a config is applied — SVBony's header demands it for the ROI, ToupTek's for the
  resolution — and when a loop hands its handle back (`Camera::end_stream`, bounded in
  `return_from_capture`, never on a superseded handle): 2026-11-03's Ares-C PRO, parked streaming, read -300 °C. INDI frames arrive as self-describing FITS BLOBs (`Poll::Delivered`),
  watched from before the exposure is triggered; its XML speaks the protocol's spelling (`Idle`, `On`, `Also`). INDI
  never streams: a driver's video stream is 8-bit `.stream` BLOBs on `STREAMING_EXPOSURE`, which failed every frame
  after the first, so each frame is an exposure, and another client's stream frames are passed over.
- **INDI server**: `indi_server_mode` is `auto` (detected 3 s after start, 10 s deadline), `manual` (a request naming
  a host or port without a mode makes it manual; never detected over) or `off`. Only a *verified* server is adopted
  (`indi::probe`): a device defining `CONNECTION` or `DRIVER_INFO`, which libindi drivers do before connecting; an
  idle indiserver answers 0 bytes. Adoption is a compare-and-set, so a server typed mid-run wins. A CCD defines
  `CCD_EXPOSURE` only once connected, so cameras are counted by `DRIVER_INTERFACE`, and `IndiCamera` switches
  `CONNECTION` on itself. Tests run `IndiDetectionConfig::isolated`: never this machine's 7624 or `.local` names.
  Connect and recovery open INDI through the catalog at `AppState::catalog_scope()` (read per call; INDI was missing
  and every `indi_*` Connect failed), discovery lists it on its own task. CCDs are indexed by name, as the client's
  device map reorders, but Connect and recovery open the one listed *by name* (`DeviceCatalog::open_listed`):
  each listing is its own connection, and a late driver moved every index after it. `IndiCamera` blocks on the
  runtime it opened on (capture threads have none), reads colour from `CCD_CFA`, and fails an open at once when
  the driver puts `CONNECTION` in Alert. `xml_stream` resumes its scan per read (a 24 MB BLOB re-scanned per 64 KB
  read took 2.4 s) and the buffer fits the camera's frame (`BufferLimit`; 100 MB dropped 61 MP frames). A host is
  `is_valid_indi_host`, the rule `parseHostPort` holds the UI to; `--indi-host` is saved like a typed one.
  libindi writes 16-bit FITS stored signed with `BZERO = 32768`: read as plain `u16` (until 2026-12-14) every INDI
  frame was `value XOR 0x8000`, a dark sky mid-grey. `CCD_FRAME` is in unbinned pixels, a config's ROI in binned
  ones. A driver without `CCD_COOLER` is sent no cooler switch; its target temperature alone regulates.
  `build-dist.sh` and Pro's defaults ship every Community default feature (both repos test it); INDI shipped in none.
- **INDI captures hear their driver** through one `DriverWatch` (`camera::indi::watch`): `apply` waits ≤2 s for
  each setting's answer, and an Alert on anything the capture set fails it with the driver's reason — the simulator
  echoes a refused `CCD_FRAME` Ok *before* its Alert, so an Ok is no verdict (a refusal heard in `poll` makes the
  loop apply again). Nor is a bare Alert on a property already in Alert: libindi restates it before its answer, and
  one refusal once refused every capture after. A read-only property is never answered, so never sent. The device or
  `CCD_EXPOSURE` deleted (a crash, another client's disconnect) is a lost camera, and Busy → Idle another client's
  abort: libindi sets Idle on an abort only, so ours waits for its own, and a late one is remembered.
- **An INDI frame counts** only if its `EXPTIME`/`XBINNING` are this capture's and its size the one asked, less a
  driver's alignment (`is_trimmed`: ZWO's 8 px, 2 rows). `CCD_FRAME` cannot say what was read: libindi writes the
  requested size back over the driver's. A DSLR (`indi_gphoto_ccd`) reports 0x0 until its first frame: no crop is
  sent, the frame is budgeted as 61 MP, and the camera learns its size from it — so time a capture by
  `camera.info()`, not the roster's copy.
- **An INDI connection's end** is `IndiEvent::Disconnected` to every clone (a reset once left the client "connected"
  and every capture waiting out its budget); clones share one link, which its reader task holds only weakly, or a
  dropped client never closes. A close stops reading at once but sends its queue (≤1 s): aborting the writer lost
  the cooler's switch-off before a Disconnect's close, 49 times in 50. Keepalive covers an idle link only;
  `TCP_USER_TIMEOUT` (Linux) one with a write in flight. BLOBs decode from the read buffer straight into a pooled
  buffer (`indi::blob`; `indi_stream_benchmark`: socket → frame 163 → 75 ms at 26 MP). `CameraLink::Network` budgets
  base64 at 4 MB/s. Gain/offset may live in `CCD_CONTROLS` (ZWO, Player One: `camera::indi::controls`), clamped to
  the driver's range.
- **A refused setting** (`InvalidParameter`) is told to the observer once and retried every 2 s, in both capture
  loops (`capture::refusals`): with a stack to keep, the main loop retried 24 times a second in silence.
- **Fault detection**: one detector with a per-role+name streak serves all watchdogs, so alternating faults still
  escalate. Recovery is a ladder (stream restart → quiet suspend → supervisor retry → give-up), silent before 10 s;
  a failed hand-off always resumes the monitor. A reopen is not a recovery until a **frame** arrives: opens that
  fault before their first frame are counted per role+name (`camera_health::FramelessVerdict`); the 2nd reopens with
  the same-provider sibling closed and **held closed until the first frame** (`reopen_hold`, deadline-bounded; never a
  capturing Main or one warming up after a Disconnect), the 3rd gives up once the run is 60 s old — 2026-10-12's
  Ares-C PRO reopened 20 times in silence beside an open Neptune-C II, and streamed once that was closed. A Connect,
  a Start (not one into a reopen under way), a reopen no capture judges, or a handle parked ends the run; a reopen
  after 10 s of it announces `camera_unresponsive`, cleared by the frame or the parking. The **imaging camera's first
  frame stall reopens at once** (restarts in place never brought one back; the guide loop's still restarts); a parked
  camera reading implausibly 5 times after a plausible read is reopened once until it frames (`monitor::unanswered`,
  `claim_idle_reopen`: a quirk a reopen did not cure was reopened every ~13 s). A reopened guide restarts its loop
  only if the observer wants it (`guide_wanted`, set by connect/Start, cleared by Stop — mid-reopen too; read off the
  phase, a Stop whose stream stop timed out restarted it). A monitor call hands its handle back only if the slot is
  neither `Suspended` nor past that **monitor's generation** (`claim_monitor_epoch`, retired by a suspension):
  closing on `Installing` closed the live reopened camera. Only a *named, different* camera discards the FOV cache,
  since a stale FOV *fails* hinted solves.
- **Focus/Finder mode** forces five settings off, recorded only in `focus_mode_snapshot` — **entering must be
  idempotent**, or re-snapshotting destroys the observer's values. **Mutually exclusive with an accumulating
  stack**: starting/resuming a stacking capture drops the mode instead; *leaving* is never refused.

## Push-To gating (`capture::solving`)

Two slots: `try_begin_solve` may block for a whole ASTAP ladder; `try_begin_watch` runs *during* one so a slew is
noticed and a doomed search abandoned. Loops offer frames via `offer_plate_solve` to two tasks
(`push-to-solve`/`push-to-watch`), each running the plugin under `rt.block_on`. A frame goes only to an *idle*
consumer and is dropped otherwise — never queued (spawning a task per offer once kept 27 of 32 frames alive and
stale). `PushToBlocker` announces why nothing is happening, one event per transition; the UI ranks a live blocker
above the last verdict.

**Solve lifecycle**: a frame is offered at most once a second, once the view has settled. The movement detector
(re-solve?) and the solve gate (try at all?) are separate — conflating them caused the worst Push-To bugs. Gate
states: *open* (startup, a success); *backing off* after a failure (5 s doubling to 120 s; cleared by expiry or any
arming event); *suppressed* by a cancel or a cleared target (cleared by a new target, a slew, an equipment change).
A cancel keeps the last solved position (it still drives the arrow); a failure discards it and retries. A focal
length, sensor or binning change calls `restart_solve`, which also resets the movement detector, or the field
looks unchanged and nothing re-solves. `position_solved` means a solve **on this frame**, never a cached position;
`plate_solving_cancelled` keeps the position, `plate_solving_restarted` promises a retry. Target, direction, solve
state and blocker are Value topics, and `GET /api/push-to/status` carries solve and blocker too, so a lost event
never leaves "Searching…" or a stale arrow up.

**GoTo** (Pro's mount plugin; `state::mount`, `services::mount_service`): `PushToService::set_target_*` calls
`follow_target`, so a pick is the GoTo while a telescope that can slew is connected; a cancel, a cleared target and a
shutdown stop it. A refusal leaves a Push-To target and its reason in `mount_status` (Value topic). Connecting never
moves the mount; at startup only one its driver still holds open is attached to. The last `MountStop` is kept, so Stop
outlives the licence. INDI detection keeps the saved server while the remembered telescope is on it (Pro).
**A slew and the pipeline**: `MountControl` stamps its end, and a sub counts as after it by `delivered_at - exposure`.
Until one does, subs are shown raw, stacked nowhere and offered to no solve; the first restarts the stack. The old
stack waits from the command (`Hold`) and ends once the mount moves (`Leave`), saved as at Stop under a name with the
time (`StackEnd::MidCapture`: the next target's overwrote it); a refused slew gives it back. A parked stack carries the
slews behind it. A solve of an older frame is no fix: it would repeat the correction just made. `slew_ended` calls
`solve_at_rest`, or `cancel_at_rest` after a cancel (not after the status bar's Stop).
INDI relays every client's commands to the others: `connection` drops them before parsing.

## Storage Formats

| Output           | Format | Bit Depth       |
|------------------|--------|-----------------|
| Raw frames       | FITS   | 16-bit unsigned |
| Stacked image    | FITS   | 32-bit float    |
| Stacked preview  | PNG    | 8-bit           |
| Planetary frames | SER    | 16-bit unsigned |

**The stacked preview PNG goes through the live-view encoder, not the render pipeline**, so denoise and
`DisplayOutput` pedestal/dither still apply, and it carries the stack's depth *and* coverage map — without the map
a drifting stack's border saved grainier than it streamed.

SER (planetary) is uncompressed with per-frame timestamps; color id 0 is Mono, 8-11 are BayerRGGB/GRBG/GBRG/BGGR,
100/101 are RGB/BGR. **Its header counts its frames before the stack is done**: the storage task finalizes the
container as it ends (`finish_container`; `EndSession` waits for every pipeline thread, and 2026-10-24's 26.5 GB Moon
kept a count of 0 behind a stacker until the power went), and the writer rewrites the count every 32 frames and on
every flush. `SerReader` trusts a header the file size agrees with, else reads the whole frames the file holds. Layout: `captures/raw/DD-MM-YYYY_HH-MM-SS-<mode>/frame_NNNNNN.fits` (or `capture.ser`) and
`captures/stacked/...-stacking.fits`. **A resumed capture rejoins its folder and must not overwrite it**: the
resume plan carries `next_frame`, and video writes `capture_2.ser`, etc. **A session is a name, not a folder**:
the worker creates the folder with the first frame (eager creation once left 23 empty `-live` folders in a night),
so `DiskWriterHandle` remembers issued names to keep same-second sessions apart, and a session start **probes**
`raw/` with a throwaway mkdir — the folder was the only check a read-only/full disk refused Start on. Failed writes
go to the UI once per episode (`FailureSink`), never just a log line per frame. The main capture opens one only
when *it* saves (`main_capture_saves`); guide saving keeps the writer on but files into the guide's own session.
**A write is not on disk until synced** (`core::durable`): 2026-10-16's Orange Pi lost power seconds after a Stop
and kept a 0-byte stack, PNG and three subs, all logged "written". The worker records every path it writes, per
`SyncGroup` (`Shared`: the handle's session, the imaging camera and its stack; `Owned`: the guide loop's), and
on `DiskWriterHandle::sync(group)` hands them to a `disk-sync` thread — on the writer's own, the guide's stop held
the imaging camera's frames until its queue dropped subs. Each camera syncs when *it* stops — the main pipeline
after `end_session` and before `Idle` (a Stop hands the camera back first, so a Disconnect's warm-up never waits
on the card), the guide loop after its hand-back — announcing `storage_sync` per role (a Value topic: `syncing` →
`synced`/`failed`, `idle` again when it starts; a run counter drops a sync's verdict that a restart overtook).
Syncing at the end, not per file, keeps a slow SD card from backing up the queue. The final stack *waits* for a
queue slot (`queue_stacked_*`); a raw frame is turned away. **Every wait on the writer is bounded by progress**:
`Unresponsive` after `STALL_PATIENCE` (60 s) with no write or sync step, or a pulled drive held the capture in
`Stopping` for ever. SIGTERM/Ctrl-C runs `CaptureService::shut_down` (stop, sync, 75 s budget) before exiting.
Config files (`settings.json`, Pro's state, AI-compute store, licence) go through `durable::write_atomic`: temp,
sync, rename, one at a time process-wide (writers share `<name>.tmp`; overlapping ones exposed a 0-byte file), a
snapshot of shared state built under that lock (`write_atomic_with`). Settings save off the runtime and coalesce
(`SettingsWriter`). A directory `fsync` refused with `EINVAL`/`ENOTSUP` (FUSE exFAT/NTFS) counts as done.

## Streaming Protocols

### Dynamic JPEG (SA10) — `/ws/stream`, `/ws/guest`

Default format; TurboJPEG (SIMD) encodes in the render task, not the WebSocket handlers. **Quality follows the
denoisers**: 95 below 1440p, 90 above, but 95 at every size once denoise is on — q90 would erase what the dither
and denoiser add.

```
Magic "SA10" (4B) | Width u32 LE | Height u32 LE | Payload size u32 LE | JPEG bytes
```

A viewer socket switched to a camera with no frame yet gets the text `no_frame` (on the image socket, so ordered
with frames), or the old camera's picture would stay up as the new one's. `FrameStream::clear` publishes a
payload-less version, so open sockets get `no_frame` too; Main is cleared on a fresh Start and on disconnect (never
on a quiet suspend), or the last session's frame passed for live for three minutes of a frameless capture.

**Streaming resolution is a setting, not negotiated**: every client of a family gets the **same payload**
(`streaming_resolution` / `eyepiece.stream_resolution`, both default Native, each read only by its family) — per-viewport tiers were tried and
reverted (one denoised conversion per distinct size plus unbounded concurrent first-frame encodes). **No stream exceeds
`MAX_STREAM_EDGE` (3840 px a side)**, Native included (`Resolution::bounding_box`; processing, snapshot and saved files
stay native): a 26 MP frame blacked out GPUs with a 4096 texture limit and cost ~940 MB of denoise scratch. The browser
reads it as the generated `SERVER_MAX_STREAM_EDGE` and also cuts a source to the GPU's `MAX_TEXTURE_SIZE`, keeping the
canvas at the frame's size so geometry stays in stream pixels.

### Lossless LZ4 (SA09) — `/ws/eyepiece`

Lossless for the `/eyepiece` view, in row stripes compressed in parallel; WebGL with Canvas2D
fallback. It runs all night on a kiosk with nobody to reload it, so the page bounds its work per frame. Image
sockets take `arraybuffer` (a Blob was one more copy). `useImageStream` decodes into two buffers in turn, never the
one on screen (3008² was 27 MB of garbage a frame); a page that falls behind is paced by the server's newest-frame
`watch`, since Chromium delivers a megabyte frame over several tasks and the client never sees two queued. The
texture is reallocated only on a new size or format, or after an allocation failed (`getError`, then only). A
context not restored within 10 s *shown* (`useRendererRecovery`) reloads the page once the stream is connected;
two such reloads in 5 min and the next load draws with Canvas2D, rather than reloading into a crashing GPU all night.
`GET /api/streams/viewers` says whether the kiosk's page is alive, for `kiosk_start.sh`'s watchdog
(published in the separate DIY manual).

```
Magic "SA09" (4B) | Width u32 LE | Height u32 LE | Payload size u32 LE | Stripe count u32 LE
per stripe: Compressed size u32 LE | Size u32 LE, then every stripe's LZ4 RGB8 block
```

**Downsampling** area-averages down to the configured box (`render::display::axis_taps`: a 1 px tent per source sample,
not a whole-pixel box, which once averaged a different sample count on different lines and left a visible
lattice). WebGL needs `UNPACK_ALIGNMENT` 1 for the frontend's unpadded RGB rows.

## Adding a Stacking Type / Settings Persistence

Add a `StackingType` variant (`crates/core/src/stacking/config.rs`), update `all()`, and implement its capability methods
(`display_name`, `uses_star_registration`, `uses_fpn_removal`, `tone_profile`, etc.). A type with its own accumulator also gets a
`LiveStacker` impl (`crates/session/src/capture/context/`) and a `create_live_stacker` arm; the stacking task drives every mode
through that trait, and a carried stack only resumes under its own `kind()`.

**`CaptureSettings` is the one settings schema**: `settings.json` (in the server working directory, loaded on
startup, saved on `POST /api/settings`), the `/api/settings` answer (minus the Focus/Finder snapshot) and the
defaults are all its serde. A new setting is a field there, one in `UpdateSettingsRequest` and a name in
`SettingsService::apply`'s copy list, and is classified in `CaptureSettings::reset_to_defaults` (`state/settings_reset.rs`,
destructured with no `..`): Settings → Reset puts a field the Settings tab edits back at its default and keeps the
rest (capture controls, camera hardware, Equipment, the EULA). Some Settings-tab values are kept too: the cooler and
dew heater controls (camera hardware), the Simulated Camera toggle and the AI compute unit (`denoise.ai_compute`); a
Pro stage comes back on only while its plugin is licensed. A key missing from a file takes `Default`; a key an older build named
differently is rewritten by `settings_persistence::migrate`; ranges live in `CaptureSettings::sanitized`, which load,
update and save all run. `SettingsService` checks a request whole before applying any of it — a refused one changes
nothing — then runs the reactions its `SettingsDelta` names, outside the write lock.

## Full Image Processing Pipeline

Multi-phase linear/non-linear pipeline: raw-CFA → debayer → detection → registration → stacking →
background → statistics → autostretch solve → black point → stretch → saturation → contrast → 8-bit.

### Phase 1: Sensor Data Acquisition

There are no master darks or flats. A flat belongs in the stage below, per colour site: divided into a debayered
frame it tints it.

**The raw-CFA stage** (`cfa/`) runs before demosaic, one colour site at a time. **`hot_pixels`** is gated on the
*fraction* of centre amplitude the brightest neighbour carries (not a raw diff), so star cores survive — it's
**unconditional** (no setting), since without it bilinear turns each hot pixel into a star-sized blob and the
solver fails. **`fpn`** levels each line against a narrow even-order average of its own neighbours.

**Frame memory layout is plane-major** (`idx = channel*w*h + y*w + x`); every 8-bit output format is interleaved —
crossing wrongly still compiles and greys the channels. Use `planes()`/`channel_data()`/`get_pixel()`, never
`frame.data()` with `* channels` math.

### Phase 2: Debayering (Demosaicing)

Bayer mosaic → full RGB, by the pattern the camera names (RGGB if a colour sensor names none; `detect_cfa_pattern`
is for test fixtures). **Bilinear** is the default. **Superpixel**: one RGB pixel per 2x2 quad, worth it only when
the sensor oversamples the display. **Invariant**: at a green pixel, red interpolates by **row only, never column** — keying on column
once misrouted GRBG's odd-row greens over a quarter of every frame.

### Phase 3: Star Detection & Centroiding

Estimates local background (Median/MAD), thresholds to find local maxima while rejecting isolated hot pixels,
locates sub-pixel coordinates via Center of Mass, and computes FWHM/SNR.

### Phase 4: Image Registration (Alignment)

**Deep Sky**: scale/rotation-invariant triangle patterns + RANSAC → `AffineTransform`, then **refit over every
detected star** (`registration::refine`): the ladder fits from ≤30 stars with 6–8 px inlier slack, which left
corners 1–4 px off and a stack's corner stars up to 19 % fatter. `FrameGate` still judges the **ladder's** fit: the
refit locks onto one image of a multi-image sub, which then slipped past the residual gate and lit the sky around
every star.

The ladder sees **clutter-suppressed** lists (`registration::clutter`, one detection per 25 px): noise on a bright
nebula makes maxima brighter than a thin sub's stars (Cat's Eye 0.7 s: 27 of the top 30), and every fit was a
coincidence. No credible rung → **voting** (`registration::translation`): shifts at turns within ±0.6° of the
session's last rotation (`register_near`'s prior), since on shifts alone an alt-az field that had turned 0.3° lost
every sub only voting registers. **Credible** (`Support`) = pairs within 1.5 px against chance at the *local*
density (Poisson ≤ 1e-6) and scale within 1 %, the stronger of the full and suppressed lists (each fails a real
set: nebula maxima, M42's fat stars). It replaced a 25 % match share that a thin sub's true fit (10–19 of 200
detections) never reaches. A vote also pays for the ~10^4 offsets it searched (`Support::searched`): unpriced, 1
in ~100 unrelated sparse fields passed. A refit with < 8 pairs holds scale at 1 (a thin fit carried 1.0034).

**Planetary**: surface cross-correlation in a window half the frame's short side (on the reference's centroid with
auto-tracking), searched **coarse to fine** (`planetary::alignment`): exhaustive only on the coarsest 2^k level of a
`LuminancePyramid`, then a climb to a 3x3 local maximum on each finer one, whose neighbours the subpixel fit reuses
(fixed ±2 px boxes could hand back their own edge); the reference's windows are built once (`AlignmentReference`).
The exhaustive ±50 px search over 1504² took 134 s a frame on the Pi (2026-10-24's Moon) and Stop waited behind it;
now ~8 ms on 20 x86 cores. The search starts at the **last correlated shift**, then ±200 px around the centroids'
estimate: that Moon drifted 255 px in 80 s, and 77 % of its frames matched on the edge of a ±50 px search around 0.
A match on the search's or the frame's edge (`TargetOutOfReach`) or under 0.3 (`SurfaceNotFound`) is **not
stacked**, and the status bar says which; only a flat window stacks by centroids. Pro's multi-point gets the global
shift as its `Search` (±8 px a point) and the session's pyramids, building none.

**The window keeps 16 px from the frame's edges** (an eighth of a short side at most): clamped against one, a
frame that had not moved peaked where its outward neighbour lay off the frame, so a planet off to one side lost
every frame that had not moved in. Its NCC sums are taken about the reference's mean: one-pass f32 `E[x²]-E[x]²`
placed a 0.07 %-contrast surface 3 px off at NCC 0.99. Guarded on the `moon-drifting-imx533-ser` fixture
(`planetary_tests`, oracle shifts in `planetary::FRAMES`) and `planetary_moon_benchmark`.

**Comet** [Pro]: centroids the nucleus so stars trail while the comet stacks sharp.

A sub that **will not register** is explained before it is called movement (`FrameGate::explain_unregistered`):
doubled stars (a bump: companion offsets that *agree*, `detection::doubled_star_share`, judged against the
session's own baseline — a dense field scores ~55 % on every sub) or bloated ones are soft verdicts Wanderer holds
through. The baseline is the share's **lower quartile**, so a rough night's doubled subs can't become its normal.
Doubled needs same-field proof (collapsed, the sub registers); bloated has none, so `BLOATED_RUN_LIMIT` (5) in a row
is movement — nothing unregistered updates the star size, and a new field of fatter stars held the stack forever.
Registered doubled subs still stack: dropping them cost 6.6 % sky noise for 2.5 % smaller stars. Wanderer restarts
on **two** movement verdicts in a row (`capture::wanderer`): a thin session's fits sit near the bar, and one
marginal sub used to wipe its stack.

### Phase 5: Live Stacking & Rejection

`MasterStack` accumulates in O(1) memory (16 B/pixel, 434 MB at 3008²x3). **Never estimate the clip threshold from
samples that survived the clip**: an early underestimate once rejected the samples that would have widened it,
discarding 15% of real subs. `m2` is now a running mean of squared deviations over *every* offered sample, rejected
ones winsorised to the threshold — cosmic rays can't widen the window, but a collapsed scale still recovers
geometrically. `RejectionMethod` has four variants but the live path implements only two (`MinMax` would need
per-pixel min/max, +650 MB); the plain-mean path maintains `m2` too, so a settings toggle lands mid-stack without
opening a gap.

**The warp re-anchors its row walk** every `ANCHOR_EVERY` (32) pixels (`stacking::warp`): stepping a whole 3008 px
row in f32 drifted samples up to 0.37 px (a 1.2e-4 rad turn is half an ulp past 2048), now 0.005; computing every
pixel from its index cost 10 % of a rotated warp. Registration is held to a least-squares oracle on the same subs
(`registration_keeps_what_a_least_squares_fit_would`), which seeing cannot fail as it fails a sub-vs-stack size.

**A stack's first six subs are on probation** (`context::probation`): sub 1 used to become the
reference unjudged (a bumped one: stars +40 %), and Pro cannot clip a pixel's first three samples.
They stream as before but are held at f16 (54 MB each at 3008²x3); at sub 6 the reference is
elected by **consensus** (median pairs the others line up on it; never FWHM, which reads a smeared
sub *sharper*), sub 1 keeping it within 90 %. Subs pairing under half the best are `Outvoted`, the
rest face the gate against the agreeing subs' medians (three clouded subs of six dragged the whole
batch's down until the clear ones read bloated), and the stack is rebuilt once
(`MasterStack::restack`, set-wide weights, Pro's `reject_batch`); no FWHM re-base follows, unless
nobody was elected. A restack refuses before clearing or not at all (plugin resolved once, the
plain mean if it errs), a batch drop counts as `offered`, and `StackedFrame::stack_generation`
tells the render cache. Held subs are capped by `MemAvailable` (`probation::affordable`).
`early_subs_tests` / Pro `early_subs_regression` score it on `early-bad-subs-imx533` and injected
defects against an oracle and the legacy stream (`StackSettings::probation_subs` 0).

**Auto crop** (`stacking::crop`, setting `auto_crop`, off = nothing cut anywhere) is the largest rectangle
whose coverage cells all hold ≥ 0.95 of the stack, kept while they hold ≥ 0.85, and none before depth 20
(`MIN_CROP_DEPTH`: shallower, 0.95 is every sub, and one early bump cut the view for 14 subs). The subs'
common footprint lost 44 % of a frame to one bumped sub, and the raw rectangle moved on 51 of 64 drifting subs. It is
decided once per snapshot in the stacking task and travels as `StackedFrame::crop`, so live view, eyepiece
and saved FITS/PNG agree. It is cut **before the render pipeline**: the thin border inflated the sky MAD
the stretch is solved from by 13-20 %. The bin is resolved on the uncropped size, a crop change keeps
`NoiseTrend` (rebased), and solving keeps the uncropped frame. The render task cuts and bins in one pass
(`cut_display_frame`): `make_mut` on a stack a solve shared copied all of it (4.1 -> 42.7 ms). Its
`stack_crop_changed` names the live frame size the cut arrives at, and the live view waits for that frame:
the two travel on different sockets, and reframing an old frame still in flight lost the zoom.

**A crop move is not a change in the noise** (`capture::analysis`, `NoiseTrend::move_window`). The frame MAD reads
the target's structure too, so a move that cut sky rose it +14 % in one sub (the 106-sub dumbbell at 41) and gave
back 3 levels of target contrast by 64. Each move is measured **two-sided**: the stack's rows on the crop it left
(`render_task::cut_for_render` hands them over) and the frame's on the one it entered, through the last window's white
balance and model (`BackgroundModel::windowed`, ≤ 3.5 % past it; `every_nth_row`), ~400k pixels a side on rows of the
stack's grid, so the overlap reads the same pixels (~10 ms a move). Their ratio sets the window, kept for the stack
across settings and Processing Resolution changes, and by the saved PNG with the crop it was measured on
(`StackNoiseWindow`). Measured against the trend instead, each move took the trend's error once its exponent froze
(0.61 by 300 subs; the dumbbell 0.81, now 0.87). The frame still refits on schedule and that step is served, not
bridged: refits of consecutive subs read 1.3-2.8 ADU on Fireworks and 6.1-8.7 on M31.

### Phase 6: Background Extraction (Light Pollution Removal)

**The model is Pro's** (`plugins::background`, documented in Pro's AGENTS.md: node classifier, Grid/PCHIP and
RBF/TPS interpolants, edge profiles). Community owns the boundary (`background/`): `BackgroundExtractionAlgorithm`
(the wire enum), `BackgroundConfig` (algorithm, the stack's catalog footprints, whether to profile the edges), the
`BackgroundModel` handle (`subtract_from`, `windowed`, `every_nth_row`, so the analysis cache and the window probe
never see the model's type) and the gates. Without a licensed plugin the stage is skipped, never an error: the
toggle is Pro-locked like the boost (default `ships_background`, the API refuses `true`, a reset and leaving
Focus/Finder restore it only with the plugin). The saved choices are kept for a renewal.

**Pro plate-solves each stack once** (`capture::field_solve`, depth >= 6, 90 s, never blind; only with the
background plugin to use the answer) and catalog footprints (`FieldProtection`, a generation in the analysis key)
stay out of the sky. It solves on the **stack's** rig (the imaging camera's, not a guide holding Push-To, whose
FOV refused every stack) and leaves Push-To's state alone: sharing it left a Push-To spinner up and sent Push-To's
next bad frame blind. Push-To comes first — a Push-To solve cancels it — and a cancel (or Stop) retries on the next
sub, never gives the stack up. `edge_profiles` is off for a single frame (from `showing_stack`): live view
re-estimates every frame and a sub's noise buries a band.

### Phase 7-8: Statistics & Auto-Color

Robust per-channel statistics (Phase 7) feed background neutralization of light-pollution colour casts (Phase 8).
Neutralisation is Community's and has its own switch (`CaptureSettings::background_neutralization`, on by default,
never Pro-gated, to `RenderPipelineConfig::neutralize_background` for deep-sky frames only; not one of the settings
Focus/Finder mode manages): it used to ride on the Background Subtraction toggle, which locking that toggle in
Community would have taken with it. Off, the live view and the saved FITS keep the sky's own tint.

### Phase 9: Black Point Calculation

`black_point = mode - k * sigma`, so the sky estimate must resolve far finer than the sky itself. Reporting a
histogram bin's *centre* made the mode a step function of depth, once snapping a whole bin and blacking out half a
target — **the binned peak picks the region; the value is refined** by re-binning inside the winning bin. The sky
level comes from the **samples** the refined peak points at, whose own spread uses the samples **below** the peak
only (their *lower quartile*) — safe *upwards* against a frame-filling target and *downwards* against a population
darker than the sky.

**Where a target fills the frame the mode is the target** (M33 at 250 mm: its disk), and the real sky at the edges
sinks under a black point that closes in with depth (10 -> 5 output levels by 34 subs). Open: a real-sky anchor
(8b43910, reverted 2026-10-28) lifted M33 3 levels on average but coarsened its disk and lost its outer halo.

### Phase 10-12: Autostretch Solver, Tone Mapping & Saturation Boost

**One render path**: `render::linear` (neutralise, background, SCNR; the estimates are handed in), `render::tone`
(solve, black point, the scale table), then the encoders' row loop (stretch, saturation, contrast, floor, 8-bit).
The live view, `/guest`, `/eyepiece` and the saved PNG are those calls; a test asking what a frame looks like uses
`render::testing::render_rgb8`, never a loop of its own: a whole-frame twin of the row loop once drifted from it
while tests and benchmarks measured the twin.

The core asinh/MTF stretch: **Asinh** solves for `stretch_factor` such that
`input = adjusted_median` maps to `output = target_background` (default 0.15), via Newton-Raphson/Bisection. **MTF**
solves algebraically for `m`. Steps: compute statistics → black point `= Median - c×Sigma` → solve the tone
parameter → subtract black point → apply the stretch.

**The gap's sigma stays the frame's MAD**, though under structure it lies flat (M33's read 1.39x the sky's noise at
34 subs, the 106-sub M27 crop's 1.85x) and the depth gain then spends depth on nothing. Counting the gap in the sky's
noise was tried and dropped: calibrated on six sky-dominated sessions (0.88-1.05x the MAD), it put the grain back on
the curve (M33 0.59x a sub's, the deep dumbbell 0.60x against 0.46x), but the structure's MAD was also what kept
bright targets in range — M27's core burned (197 -> 251 levels) and M31 at 250 mm, whose MAD is 4.5x its faint
disk's noise, rendered core/mid/outer at 241/241/241 against 239/181/117. It needs a re-tuned depth curve and a way
to tell a frame with no sky from one with a sky ring.

### Planetary tone (`render::planetary`)

**Planetary runs none of the deep-sky stages** (`ToneProfile::Planetary`, set in `get_render_pipeline_config`
whatever the settings say): the gradient model read a lunar disc as gradient (`Moon_Mosaic` 19_47_45's median at 4
of 255), neutralising a black sky turned Jupiter green, and the S-curve clipped 53-67 % of every Jupiter. Instead,
levels off the frame's brightest-channel histogram: black the sky (0 with none, a band between), white the target's
p99.9, both read off neighbouring pairs so no isolated hot pixel sets them, then `asinh(2x)/asinh(2)` to 0.94. The
table is `ScaleBasis::MaxChannel`: by luminance, an H-alpha disc clipped red on 99.7 % of it. A per-camera
`DaylightBalance` sets colour, never grey-world per frame (Mars went khaki). Guarded by `planetary_render_tests` on
`Moon_Mosaic`, `Planets` and the drifting Moon.

**The balance is read off the Moon, automatically** (`render::planetary::target`, `capture::daylight_tracker`): a
colour camera starts at `DaylightBalance::PRIOR` (R x1.10, B x1.95: within 25 % of any Sony sensor behind a UV/IR
cut, where identity left the Moon yellow-green), and every 2 s of Planetary the render task measures the frame on
screen. It is the Moon if its limb is as bright as its centre (Jupiter darkens to 0.40-0.44), it has texture past
its own grain (a featureless disc or a twilight sky has none), its sky is flat (16 px blocks spread under 2 % of
the target: a glow towards the disc is not) and its colour under the balance in force is within x2 in red and x1.33
in blue of the Moon's (Mars, an eclipse, the ice giants are not). Colour, texture and limb are read above the sky's
per-channel block median (`planetary::sky`): one black point once counted a 0.6 % pedestal times the blue gain as
haze, refusing a Moon at a fifth of full scale. Sizes count sensor pixels through the preview's bin, and with the
stretch off the tracker solves the levels itself. The balance that renders it as `MOON_COLOUR` (1.10, 1, 0.92: between B-V's 0.85 blue and seven
IMX533 Sun-like stars' 0.99) replaces the camera's when it moves past 0.5 %, saved to the profile as
`daylight_balance_source: Moon` and announced as `settings_updated`; a profile with source `Prior` renders the prior
whatever gains it carries, so pre-measure files with identity migrate. Planets render through the stored balance,
never re-greyed. A mono camera's goes back to the prior on connect. The sky fades out of the black point as it nears
the target's threshold (`SKY_LEVEL_BAND`: it fell 0.068 -> 0 in one frame); a sky past it, daylight Venus's, is not
taken off — open, the histogram cannot tell it from maria without a daylight fixture.

### Phase 13: Final Output Mapping & Contrast

Everything below runs in the streaming encoders at display resolution, not in the pipeline proper.

**Spatial denoising** (Pro's denoise plugin): à trous wavelet luma, tuned in Pro (`plugins::denoise`).
Community owns the boundary — `DenoiseConfig` (`Default` is always `OFF`, byte-identical output without the
plugin) and the gates: Planetary is refused before the plugin is asked; the switch is unmanaged by Focus/Finder
mode.
**No chroma smoothing, in any form**: the luminance-guided Cb/Cr filter ("Colour Mottle") was removed in
2026-12 because it tones the colours of targets and stars down dramatically; do not add colour smoothing back. The **grain-split dial** (`background_grain`) spends three levers in order — below the
middle only the cheap finest wavelet level moves (fine speckle), above it the coarse pair (levels 5-6) takes over,
the only mechanism reaching 16-64 px noise; the dial's own tone-curve split never runs past `DEFAULT_GRAIN_SPLIT`
(1/8, not an even 1/4), since spending more there costs target brightness 1:1 with the grain removed. **Detail**
(levels 2-4 local contrast) ships on by default, held off the sky/stars by the plugin.

**The AI denoiser** (Pro's AI denoise plugin) is display-referred, not linear — it runs after the
stretch, before saturation/S-curve/floor (why: Pro AGENTS.md "AI denoising"). Gated like the classic filters;
its compute-unit benchmark never runs under a capture (Pro AGENTS.md "AI compute"). Community and its user docs
name the feature and its controls only — nothing about the model, its training or its data.

**The stack's noise map** (`frame::NoiseField`) carries **coverage, never the full variance** — the variance's
brightness term fattened every star, so the per-frame path carries only a 1/8-grid coverage plane. Coverage counts
subs that *reached* a pixel, not subs *kept*, or sigma clipping breaks its bit-identity.

**The f32 → 8-bit boundary** (`sample_to_u8`): `dither` uses **64x64 void-and-cluster blue noise**, not an ordered
matrix, since an 8x8 Bayer tile once quantised a smooth sky into a visible lattice — judge it after the encoder,
since JPEG takes most of it back. `black_point_sigma` is scale-invariant; `depth_grain_gain` scales it by `N^s`, so
**any** renderer of a stack must pass `stack_depth` through `AnalysisContext`, never `stacked_count`. The fused
scale LUT's cache key is quantised *relatively*, not by an absolute step — the latter once let two tone curves 3%
apart collide, so whichever rendered *second* silently reused the first's curve. **The table is indexed by the
luminance's float bits** (`stretch::scale_lut_position`: 512 entries an octave from 2^-24 to 1, 12289 entries,
0.2 % apart at every level; within 0.15 of a level of the exact curve at any solve, `stretch::tests`). Spread evenly,
its 8192 entries stepped 2 ADU of a 14-bit sensor: once the gap fell under a step the sky was interpolated from the
curve's limit at zero and sank with depth (Cat's Eye 10.9 -> 6.2 levels by 27 subs, Ring-2 and Globular 64 too),
its grain with it. A table is a `ScaleLut` (`scale_lut_from`), whose fixed length rules out one of another
layout (a short one read silently wrong); `asinh` takes a series under 0.01, as f32's `ln` loses it.

**The darkening half of the black floor** (`black_floor` negative) is a spatial gain from a 3x3 local mean — the
sky itself is measured in-kernel as the *darkest* histogram peak holding ≥20% of samples, not the median, or a
bright nebula over half the frame gets darkened like sky. Any pointwise darkening or soft-thresholded coarse
wavelet level digs a ring around every star; the coarse pair needs a non-negative garrote instead.

#### S-Curve Contrast (`ContrastConfig`)

**`strength` is 1.0, `midpoint` 0.2** — below the sky, which is what makes full strength affordable: the sky lands
on the curve's compressive half, the target on its expansive one, so one pass brightens the target and darkens the
sky at once. Lowering the midpoint below 0.2 washes the background out instead.

## Logging & Performance

`RUST_LOG` overrides levels; `tracing` + daily file rotation. The file layer uses its own `PlainFields` formatter,
since tracing-subscriber caches formatted fields per formatter *type* — sharing one with the coloured console once
leaked ANSI escapes into the file. **Startup system report** (`system_info`) logs build/host/CPU/memory facts as
INFO events, self-contained, collected on `spawn_blocking` under a 5 s timeout. Its build line carries `APP_VERSION`
(the release's, from `build-dist.sh`), Community's `git` and Pro's `pro_git` (Pro's own `build.rs`, via
`app::PRO_GIT`). PlayerOne logs its SDK version on load and every bus rescan made while a camera is open.

A dropped *capture* frame is signal lost for good, so render/stacking favour stacking: the display copy is gated
by `want_display` but the frame always stacks; the capture→stacking queue is **latency-bounded** at 2s of
exposures. **Except after Stop**: queued frames stack for `STOP_DRAIN` (5 s, from the first Stop, `cancelled_for`),
then are taken off unstacked and the stack saved (`capture::stop_drain`; their raw files and the SER are kept) —
2026-10-24 sat 42 minutes in *Stopping* behind 19 frames. A capture that ends on its own still drains whole. Per-stack estimates (white balance, background) are reused and refreshed only on proportional depth
growth.

**A static sky must render the same frame after frame**: live view re-solves everything every frame, which is what
holds it still; stacked view keeps one consistent snapshot and carries its MAD forward along a noise trend instead
of re-measuring fresh each frame; signal-fraction gates are **bands**, not steps, so a field living in one still
renders its own small jitter rather than a hard curve-flip. `IncrementalPixel` (16B/sample, 434MB at 3008²x3) is
read+written whole every frame — already the memory ceiling.

`--span-timings` logs every stage span's duration (per-frame work belongs at `info_span!`, not `debug_span!`, or
it's invisible); `--features telemetry` adds histograms/counters/queue-depth gauges, and in debug mode the UI
shows the **drop rate** over delivered frames (beside LiveView's FPS and resolution). Build `--profile profiling` for `perf`.
