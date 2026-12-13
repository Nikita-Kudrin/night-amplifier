# Getting Started

## Quick start
1. Connect the camera and open Night Amplifier.
2. Select the camera, click **Connect**.
3. Set cooling, if supported.
4. Click **Start Capture**.

## Side panel

Shows one panel at a time: cameras/capture (default), **compass** → Push-To, **gear** → Settings. Tap the lit button to go back. Capture keeps running whichever is shown.

Cooler, dew heater and **Push-To → Equipment** edit the selected camera, named in the heading.

## Live view

Pinch/scroll to zoom, drag to pan, **Fit to view** to reset. Fullscreen and rotation re-fit automatically.

## Guide camera

**Connect** dropdown → **As guide camera**. One imaging and one guide camera at most; connecting into a taken role replaces it (unless capturing or warming up).

- Runs continuously from connect, independent of capture.
- Does all plate solving while connected. Set its focal length in **Push-To → Equipment**.
- Has its own exposure, gain and cooling: select it in the list to edit.
- **Start/Stop** act on the selected camera.
- Always Live view; never stacked.
- **Guide camera** switch (by the zoom controls) shows it in the live view, `/guest` and `/eyepiece`.
- Raw frame saving (**Settings → Storage**) is debug-only (`RUST_LOG=debug`), to a `-guide` folder.

## Focus/Finder mode

Capture panel switch. Trades quality for frame rate by pausing:

- Background Subtraction *(Pro)*
- Shadow Saturation Boost *(Pro)*
- Row/Column Pattern Removal
- Colour Mottle *(Pro)*
- Structure strength *(Pro)*
- Dithering
- AI denoising *(Pro)*

Hot pixel removal stays on (plate solving needs it). Turning the mode off restores your settings.

Unavailable while deep-sky stacking: starting a stack turns it off. Available in Live view and Planetary.

## Disconnecting

**Disconnect** always works.

- During a capture: asks, saves the stack, then disconnects.
- Cooled cameras warm up first (≤ 5½ min). **Disconnect now** skips it.
- Unresponsive or unplugged cameras disconnect immediately.

## Camera dropouts

USB stalls are recovered automatically: the camera is reopened and the capture resumes with its stack, settings and raw-frame folder intact. Planetary continues in `capture_2.ser`.

Messages appear only if recovery takes > 10 s:

| Message | Meaning |
|---|---|
| *Reconnecting … attempt N of 25* | Retrying, up to 5 min. |
| *… is back. Capture resumed* | Recovered. |
| *… is not sending frames* | Opens but delivers nothing. |
| *Could not bring … back* | Gave up. Check cable and power, reconnect. |
| *… has stopped responding* | Recovery starting. |

**Settings → If the camera drops out**: **Reconnect automatically** and **Resume the capture** (both on).

## INDI cameras

**Settings → INDI server** chooses where INDI cameras come from:

| Choice | What happens |
|---|---|
| **Automatic** (default) | 3 s after start, asks the last server found, this machine and `stellarmate.local`, `astroberry.local`, `astroarch.local`, `raspberrypi.local` (port 7624), for up to 10 s. Keeps the first one where an INDI driver answers, preferring one with a camera. |
| A typed `host` or `host:port` | Kept as typed; never detected over. Port 7624 if left out. **Test** checks it. |
| **Off** | No INDI cameras. |

**Detect** lists the servers found without changing anything; pick one to use it. **Scan local network** also asks every address of your network, only when you press Detect.

A server counts only when a driver answers. An INDI Web Manager with no driver started shows as *no driver running*: start the camera driver first. `--indi-host`/`--indi-port` on the command line choose the server by hand and save it, as typing it would: choose **Automatic** again to go back to detection.

The server's cameras appear in the camera list a few seconds later, and connect like any other, colour cameras debayered with the pattern their driver names. A camera no other program has connected yet is switched on by Night Amplifier; if its driver cannot open it, Connect says why at once.

## Logs

Daily log files in `logs/` beside `settings.json`. Send these when reporting problems. The startup report includes host name and paths; review before posting.

Act on these startup warnings:
- **uses CPU features the host lacks**: download the generic build.
- **runs under emulation**: use the native Arm build.
