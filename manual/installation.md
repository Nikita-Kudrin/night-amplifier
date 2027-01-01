# Installation

## Supported platforms

| OS                        | Architecture | Supported                               |
|---------------------------|--------------|-----------------------------------------|
| Linux                     | x86_64       | ✅                                      |
| Linux                     | ARM64        | ![In Development](./in-development.svg) |
| Raspberry Pi5, Orange Pi5 | ARM64        | ✅                                      |
| Windows                   | x86_64       | ✅                                      |
| Windows                   | ARM64        | ![In Development](./in-development.svg) |
| macOS                     | x86_64       | ![In Development](./in-development.svg) |
| macOS                     | ARM64        | ![In Development](./in-development.svg) |

## Download

[Releases](https://github.com/Nikita-Kudrin/night-amplifier/releases):

- **Raspberry Pi 5 / Orange Pi 5**: the build optimised for them.
- **Desktop Linux**: the `.AppImage` ([start it with a double-click](#appimage)), or the `.tar.gz`.
- **Windows**: the `.zip`.
- **macOS**: the `.tar.gz`.

The app is free and includes Push-To; a [licence](./pro.md) unlocks Pro in the same app.

Install the SDK (driver library) for your camera brand: [System dependencies](./system-dependencies.md). INDI cameras need none.

## Run

```bash
tar xzf night-amplifier-*.tar.gz
cd night-amplifier-*/
./night-amplifier          # port 8844
./night-amplifier 3000     # another port
```

Open `http://localhost:8844`, or `http://<computer name or IP>:8844` from a phone, tablet or laptop on the same network. Any number of devices can connect at once.

### AppImage

Make the file executable (**Properties → Permissions**, or `chmod +x`), then double-click it. The app opens in your browser. It has no window of its own and keeps running when you close the browser; double-click again to get back to it.

To stop it, run `pkill night-amplifier` in a terminal. A capture in progress is saved first.

<details>
<summary>It does not start</summary>

Run it from a terminal to see why: `./Night_Amplifier-*.AppImage`. If it says *Cannot mount AppImage*, install `fuse3`, or start it with `APPIMAGE_EXTRACT_AND_RUN=1 ./Night_Amplifier-*.AppImage`.

</details>

## First start

1. Accept the licence agreement.
2. *(Pro)* A one-time hardware benchmark picks the processor for [AI denoising](./noise-reduction.md#ai-denoising). Capture waits until it finishes.

Then follow [Your First Stack](./getting-started.md).

## Files

Kept in the folder Night Amplifier is started from; the AppImage keeps them in `NightAmplifier` in your home folder, or in the folder named by `NIGHT_AMPLIFIER_DATA_DIR`:

| Path | Contents |
|---|---|
| `settings.json` | All settings. Delete it to start from defaults. |
| `captures/raw/` | [Raw frames](./stacking.md#saving-raw-frames) |
| `captures/stacked/` | [Stacked images](./stacking.md#saving-the-stack) |
| `logs/` | [Daily logs](./troubleshooting.md#logs) |

## Command line

| Option | Effect |
|---|---|
| `[PORT]` | Web port (default 8844). |
| `--open-browser` | Open the app in this computer's browser. The AppImage does so by itself. |
| `--indi-host HOST`, `--indi-port PORT` | Set the [INDI server](./indi.md) and save it. |
| `--help` | List all options. |

Stopping with `Ctrl+C` or `systemctl stop` during a capture saves the stack first.
