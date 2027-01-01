# Night Amplifier

Live stacking Web application for Electronically Assisted Astronomy - https://skycontrast.com/software/night-amplifier

|                             Eyepiece View                              |                             Mobile Main View                              |                          Desktop Main View                           |
|:----------------------------------------------------------------------:|:-------------------------------------------------------------------------:|:--------------------------------------------------------------------:|
| <img src="manual/eyepiece_view.png" height="450" alt="Eyepiece View"/> | <img src="manual/mobile_device_view.png" height="450" alt="Mobile View"/> | <img src="manual/desktop_view.png" height="450" alt="Desktop View"/> |

## Supported Platforms

| OS                        | Architecture | Supported                                    |
|---------------------------|--------------|----------------------------------------------|
| Linux                     | x86_64       | ✅                                           |
| Linux                     | ARM64        | ![In Development](manual/in-development.svg) |
| Raspberry Pi5, Orange Pi5 | ARM64        | ✅                                           |
| Windows                   | x86_64       | ✅                                           |
| Windows                   | ARM64        | ![In Development](manual/in-development.svg) |
| macOS                     | x86_64       | ![In Development](manual/in-development.svg) |
| macOS                     | ARM64        | ![In Development](manual/in-development.svg) |

[![CI](https://github.com/Nikita-Kudrin/night-amplifier/actions/workflows/ci.yml/badge.svg)](https://github.com/Nikita-Kudrin/night-amplifier/actions/workflows/ci.yml)

## Camera SDK Support

Player One, ZWO, ToupTek, QHYCCD, SVBony and INDI cameras, plus a simulator. Camera SDKs are optional and loaded at
runtime; install the ones you need as described in [System dependencies](manual/system-dependencies.md), which also lists what
AI denoising needs to use a GPU or an NPU. The INDI server is detected at start (this machine and the usual astro-Pi
hostnames) or set under **Settings → INDI server**; `--indi-host`/`--indi-port` set it by hand (and save it).

## Features

- **Stacking modes** - Deep Sky, Planetary (![In Development](manual/in-development.svg)).
- **Frame weighting and rejection** - quality-weighted stacking (presets for galaxies or nebulae); trailed,
  unaligned or bloated frames are dropped, and the first six are re-judged together to pick the reference.
- **Wanderer mode** - the stack restarts when you slew to a new target; clouds and bumps don't trigger it.
- **Auto crop** - trims a drifting stack's thin borders, in every view and in saved files.
- **Auto stretching** - colour-preserving stretch, with neutralisation of the sky's colour cast (switchable).
- **Focus/Finder mode** - trades quality for frame rate while you focus or find a target.
- **Cooled camera control** - target-temperature setpoint, pre-cooling/warm-up.
- **Guide camera** - a second camera on a guide scope free-runs, plate-solves from its own optics and can be previewed
  instead of the main image. Start/Stop act on the selected camera, so each runs independently.
- **Eyepiece view** - `/eyepiece` streams losslessly and follows the binocular/monocular setting; `/guest`, for
  guests' phones, is monocular JPEG with pinch zoom. Both have fullscreen, auto-hiding controls and PNG download
  (round or uncropped). The `/eyepiece` page can run unattended as a kiosk.
- **Sensor corrections** - hot-pixel rejection and row/column pattern removal on the raw mosaic, before demosaic;
  optional superpixel debayer.
- **Push-To navigation** (via ASTAP) - shows where to push a manual mount to reach a target. Free in the
  [download](https://github.com/Nikita-Kudrin/night-amplifier/releases), but closed source: a build from this repository
  does not have it ![In Development](manual/in-development.svg)

The [user manual](manual/index.md) covers every setting.

> [!NOTE]
> Pro features, unlocked in the same download by a licence key (their controls show a lock without one):
> - **GoTo** - sends an INDI mount to a target and centers it by plate solving ![In Development](manual/in-development.svg)
> - **Comet Stacking** - aligns frames on the comet's nucleus ![In Development](manual/in-development.svg)
> - **Multi-Point Alignment** (Planetary) - aligns many points across the disc to undo seeing distortion
> - **Outlier Rejection** - removes satellite trails, aircraft and cosmic rays (Sigma clipping, Winsorized)
> - **Background removal** - the gradient model (light pollution, moon, vignetting), Grid or RBF, with catalog protection
> - **Shadow Saturation Boost** - colour in faint nebulae and galaxy arms without over-saturating stars
> - **Noise Reduction** - scale-selective grain removal and detail boost at your viewing resolution
> - **AI Denoising** - runs on the fastest NPU or GPU found by a one-time hardware benchmark

## Frame Storage

Raw frames are saved as FITS for the modes enabled under **Settings → Storage → Save Raw Frames** (Live view, Wanderer,
Stacking, Guide camera; each independent, all off by default). The finished stack is saved in Stacking mode only. The
guide camera writes to its own folder while its loop runs — select it and press Stop to end both.

**Image Storage Formats:**

| Output                  | Format | Bit Depth       |
|-------------------------|--------|-----------------|
| Raw frames              | FITS   | 16-bit unsigned |
| Stacked image           | FITS   | 32-bit float    |
| Stacked image (preview) | PNG    | 8-bit           |
| Planetary frames        | SER    | 16-bit unsigned |

**Directory Structure:**

One directory per session, named by start time and mode:

```
captures/
├── raw/
│   ├── DD-MM-YYYY_HH-MM-SS-live/        # Live view session
│   ├── DD-MM-YYYY_HH-MM-SS-wanderer/    # Wanderer session
│   ├── DD-MM-YYYY_HH-MM-SS-guide/       # Guide camera, runs alongside the others
│   └── DD-MM-YYYY_HH-MM-SS-stacking/    # Stacking session
│       ├── frame_000001.fits            # Individual raw frames (Deep Sky, Comet)
│       ├── frame_000002.fits            # Planetary writes one capture.ser instead
│       └── ...
└── stacked/
    └── DD-MM-YYYY_HH-MM-SS-stacking.fits # Final stacked result (same name as session)
```

Switching mode mid-capture opens a new directory; sessions starting in the same second get a counter before the suffix
(`DD-MM-YYYY_HH-MM-SS_2-stacking`).

**FITS Metadata:** Each file includes standard FITS headers:

- `EXPTIME` / `EXPOSURE` - Exposure time in seconds
- `GAIN` - Camera gain setting
- `OFFSET` - Camera offset (black level)
- `INSTRUME` - Camera name
- `DATE-OBS` - ISO 8601 timestamp
- `FRAMENUM` - Frame number in sequence
- `NCOMBINE` - Number of stacked frames (for stacked results)
- `XBINNING` / `YBINNING` - Binning factor
- `CCD-TEMP` - Sensor temperature in Celsius (cooled cameras only)
- `SET-TEMP` - Target sensor temperature in Celsius (cooled cameras only)
- `SOFTWARE` - "Night Amplifier"

**Slow Disk Warning:** if disk I/O can't keep up, the web UI warns once the write queue exceeds 5 frames and shows its
depth.

## Distribution Builds

A single self-contained binary with the web UI embedded — no external files needed.

The downloads are one app: free, with Push-To, and unlocked to Pro by a licence key. It contains closed-source parts, so
it comes under its own licence. A build from this repository is the AGPL-3.0 part alone, without Push-To and the Pro
features.

### Pre-built Downloads

[Releases](https://github.com/Nikita-Kudrin/night-amplifier/releases) has Linux (x86_64, ARM64) and Windows (x86_64,
ARM64) binaries, including optimized Raspberry Pi 5 / Orange Pi 5 builds. On desktop Linux, the `.AppImage` is easiest:
make it executable and double-click it, and the app opens in your browser
([details](manual/installation.md#appimage)). Otherwise extract the `.tar.gz` for your platform and run:

```bash
tar xzf night-amplifier-*.tar.gz
cd night-amplifier-*/
./night-amplifier          # Default port 9955 (or 8844 for distribution builds)
./night-amplifier 3000     # Custom port
```

### Building Locally

Local Arm builds are optimized for the CPU they are built on (`-C target-cpu=native`), which is critical for maximum
performance on devices like Raspberry Pi 5 or Orange Pi 5. x86-64 builds target `x86-64-v3` (any CPU with AVX2) so the
archive runs on other computers; pass `--target-cpu native` to tune it to this machine only.

```bash
./scripts/build-dist.sh
```

The archive is created in `dist/`. Extract and run `./night-amplifier`.

### Cross-compile for ARM64

```bash
# Requires: cargo install cross
./scripts/build-dist.sh --cross --target aarch64-unknown-linux-gnu --target-cpu cortex-a76
```

### Build Options

| Flag                 | Description                          |
|----------------------|--------------------------------------|
| `--target <triple>`  | Rust target triple (default: host)   |
| `--target-cpu <cpu>` | CPU optimization (default: `x86-64-v3` on x86-64, `native` on Arm) |
| `--cross`            | Use `cross` for cross-compilation    |
| `--no-frontend`      | Skip web frontend build              |
| `--appimage`         | Also create an AppImage              |

## Building from Source

**System prerequisites:**

- **nasm** — required by `turbojpeg-sys` (libjpeg-turbo SIMD acceleration)

```bash
sudo apt-get install nasm   # Debian/Ubuntu/Raspberry Pi OS
sudo dnf install nasm       # Fedora
brew install nasm           # macOS
choco install nasm          # Windows

cargo build --release       # or `cargo build` for a debug build
```

## Running Tests

```bash
cargo test --no-fail-fast   # or `cargo nextest run`, which never stops early here
cargo test --test indi_simulator -- --ignored   # INDI against real libindi simulators (needs indi-bin)
```

Camera SDK installation and udev rules: see [System dependencies](manual/system-dependencies.md#camera-sdks).

### Web Server

Remote camera control and live image streaming.

```bash
# Run the server (default port 9955)
cargo run --release

# Run on a custom port
cargo run --release -- 3000

# Run with OpenTelemetry tracing enabled
cargo run --release --features telemetry -- --telemetry
```

REST under `/api`, WebSocket streams under `/ws`; the Push-To and mount routes need plugins that only the
[download](https://github.com/Nikita-Kudrin/night-amplifier/releases) has.
The route list and the Push-To solve lifecycle are developer reference, kept in [AGENTS.md](AGENTS.md).

The Vue 3 frontend is embedded in the binary; `--static-dir web/dist` serves it from disk instead.

#### Live Stream Scaling

Each stream is encoded once per frame in the render task, not once per connected client, at a size chosen in
Settings: **Streaming Resolution** for the live view and `/guest` (JPEG), **Eyepiece Streaming Resolution** for
the lossless `/eyepiece` — 1080p (JPEG only), 1440p, 4K or Native (up to 3840 px a side), both Native by default
for the best quality; a smaller size saves bandwidth and streams more responsively. Every client of a stream
receives the same frame, so ten phones cost one encode per frame, and a stream nobody is watching costs nothing.

#### Adding New Camera Providers

To add support for a new camera manufacturer:

1. Create a new module in `crates/core/src/camera/` (e.g., `zwo/`)
2. Implement the `Camera` trait for your camera handle
3. Implement the `CameraProvider` trait for discovery/factory
4. Add the feature flag to `crates/core/Cargo.toml`, forwarded from the root `Cargo.toml`
5. Add its stand-in for builds without the feature to `camera/unavailable.rs`
6. Register in `CameraRegistry::register_vendors()`

### OpenTelemetry

Optional tracing and metrics for debugging and performance monitoring, built with `--features telemetry`:

```bash
cargo run --release --features telemetry -- --telemetry                                            # default endpoint http://localhost:4317
cargo run --release --features telemetry -- --telemetry --otlp-endpoint http://192.168.1.100:4317  # remote collector
cargo run --release --features telemetry -- --no-telemetry                                         # force off
```

**Environment variables:**

| Variable                      | Default                 | Description             |
|-------------------------------|-------------------------|-------------------------|
| `OTEL_EXPORTER_OTLP_ENDPOINT` | `http://localhost:4317` | OTLP collector endpoint |
| `OTEL_SERVICE_NAME`           | `night-amplifier`       | Service name in traces  |

**Full observability stack:** `docker compose -f docker-compose.telemetry.yml up -d` starts Jaeger (traces), the
OpenTelemetry Collector, Prometheus (metrics) and Grafana (dashboards); then run the server with `--telemetry` as above.

| URL                        | What you see                                                       |
|----------------------------|--------------------------------------------------------------------|
| **http://localhost:16686** | Jaeger UI — distributed **traces** (spans, request timelines)      |
| **http://localhost:9090**  | Prometheus UI — raw **metrics** queries (gauges, counters)         |
| **http://localhost:3000**  | Grafana UI — **metric dashboards** and graphs (login: admin/admin) |

> **Traces vs Metrics:** Jaeger shows only traces (spans). For gauges such as `pipeline.queue_depth` or
> `disk_writer.queue_depth`, use Prometheus or Grafana; Prometheus names replace dots with underscores
> (`disk_writer_queue_depth`).

### Web Frontend

Vue 3 and strict TypeScript interface for camera control from any browser: mobile-first, dark theme for night use, real-time WebSocket
streaming (dynamic JPEG for WiFi, LZ4 for the lossless eyepiece), WebGL rendering with Canvas2D fallback,
pinch-to-zoom, and a GoTo / Push-To panel. All npm commands run from `web/`:

```bash
npm install
npm run dev       # development server, proxies API to localhost:9955
npm run build     # production build to web/dist/, which the server binary embeds
npm test          # tests in watch mode (npm run test:run: single run)
npm run typecheck # vue-tsc over the TypeScript (CI runs it; build does not)
npm run lint      # check for issues, type-aware for promises (npm run lint:fix: auto-fix)
```

`src/composables/api.types.ts` (TypeScript types of the server's answers) is generated from the Rust types,
`src/composables/api.settings.ts` (default settings and the ranges the server clamps them to) from the code that
enforces them, and `src/composables/api.events.ts` (every `/ws/events` event, and `SERVER_EVENTS`: the topic each
states) from `ServerEvent` and one sample per variant (`ServerEvent::examples()`), which the tests' event builder
also starts from (`src/test/api.examples.ts`); after changing any, run
`UPDATE_API_TYPES=1 cargo test --features api-schema --test api_types` from the repository root. A new event
needs a sample, and the frontend's guard tests (`useEventStream.catalogue.test.ts`) fail one that states a topic
nobody follows.

## Commercial license

The source code in this repository is free under the AGPL-3.0, companies included, as long as every product that ships
it or serves it over a network publishes its complete source under the AGPL too.   
If you build it into a smart telescope, a digital
eyepiece, an astronomy computer or an app whose source you keep closed, a commercial license from the copyright holder
replaces those obligations: write to [info@skycontrast.com](mailto:info@skycontrast.com) (details at
[skycontrast.com/software/commercial-license](https://skycontrast.com/software/commercial-license)). Third-party
components keep their own licenses (their notices are in `licenses.txt`), and the "Night Amplifier" and "SkyContrast"
names are not included unless agreed separately.

## License

Copyright (c) 2026- Nikita Kudrin (+ Night Amplifier contributors)

Licensed under GNU Affero General Public License as stated in the LICENSE:

Copyright (c) 2026- Nikita Kudrin & other Night Amplifier contributors

This program is free software: you can redistribute it and/or modify it under the terms of the GNU Affero General Public
License as published by the Free Software Foundation, either version 3 of the License, or (at your option) any later
version.

This program is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied
warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE. See the GNU Affero General Public License for more
details.

You should have received a copy of the GNU Affero General Public License along with this program. If not,
see https://www.gnu.org/licenses/