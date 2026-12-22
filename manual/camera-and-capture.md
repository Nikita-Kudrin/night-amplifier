# Camera & Capture

## Camera list

Main tab. **Refresh** rescans for cameras. Select a camera to edit it: the camera hardware settings and **Push-To → Equipment** apply to the selected camera, named in their heading.

**Connect**, or its arrow → **As guide** for a [guide camera](#guide-camera).

## Capture panel

| Control | What it does |
|---|---|
| **Capture mode** | **Live view**: each frame on its own, no stacking. Best for focusing and framing. **Wanderer**: stacks while the scope is still and restarts after a slew ([more](/stacking#wanderer-mode)). **Stacking**: one stack until Stop. |
| **Type** | **Deep Sky**, **Planetary** or **Comet** *(Pro)*: see [Live Stacking](/stacking). Can't be changed while capturing. |
| **Start / Stop** | Acts on the selected camera (**Start guide** for the guide camera). |
| **Exposure** | Type a value and unit (µs, ms, s), or tap a preset. Longer shows fainter detail but needs better tracking. |
| **Gain** | Brighter image, more noise. |
| **Color mode** | Auto stretch: makes faint detail and colour visible. Off shows the frame as recorded. Choose **Deep Sky** (default) or **Star Fields**, which gives a darker, cleaner background and loses some faint outer structure. |
| **Focus/Finder mode** | See [below](#focus-finder-mode). |

## Focus/Finder mode

Trades quality for frame rate by pausing:

- Background Subtraction *(Pro)*
- Shadow Saturation Boost *(Pro)*
- Row/Column Pattern Removal
- Structure strength *(Pro)*
- Dithering
- AI denoising *(Pro)*

Hot pixel removal stays on (plate solving needs it). Turning the mode off restores your settings.

Unavailable while deep-sky stacking: starting a stack turns it off. Available in Live view and Planetary.

## Camera hardware

At the top of **Settings**, for the selected camera. Shown only if the camera has the feature.

**Camera cooler**
- **Cool** + **Target Temperature**: pick 20–30 °C below ambient, a level the cooler can hold. Cools only during a capture, at up to 5 °C/min. If you start before it's reached, frames until then carry more thermal noise.
- **Fast**: skips the 5 °C/min limit. Risks condensation; not for regular use.
- **Sensor**, **Power** and **State** (Off, Cooling, Stable, Warming) show live readings.

**Dew Heater**: **Heater Enabled** (on), **Heater Power** (10 %). Keeps the sensor window free of dew.

**Daylight White Balance**: colour for Planetary. See [Planetary](/stacking#planetary).

**Binning** (**Settings → Advanced**): 1x1–4x4. 2x2 is 4× as sensitive at half the resolution. Changing it restarts the stack.

## Guide camera

**Connect** dropdown → **As guide**. One imaging and one guide camera at most. Connecting into a taken role replaces it (unless capturing or warming up).

- Runs continuously from connect, independent of capture.
- Does all plate solving while connected. Set its focal length in **Push-To → Equipment**.
- Has its own exposure, gain and cooling: select it in the list to edit.
- Always Live view; never stacked.
- **Guide camera** switch (by the zoom controls) shows it in the live view, `/guest` and `/eyepiece`.
- Raw frame saving (**Settings → Storage**) is debug-only (`RUST_LOG=debug`), to a `-guide` folder.

## INDI cameras

**Settings → INDI server** chooses where INDI cameras come from:

| Choice | What happens |
|---|---|
| **Automatic** (default) | 3 s after start, asks the last server found, this machine and `stellarmate.local`, `astroberry.local`, `astroarch.local`, `raspberrypi.local` (port 7624), for up to 10 s. Keeps the first one where an INDI driver answers, preferring one with a camera. |
| A typed `host` or `host:port` | Kept as typed; never detected over. Port 7624 if left out. **Test** checks it. |
| **Off** | No INDI cameras. |

**Detect** lists the servers found without changing anything; pick one to use it. **Scan local network** also asks every address of your network, only when you press Detect.

A server counts only when a driver answers. An INDI Web Manager with no driver started shows as *no driver running*: start the camera driver first. [`--indi-host`/`--indi-port`](/installation#command-line) choose the server by hand and save it, as typing it would: choose **Automatic** again to go back to detection.

The server's cameras appear in the camera list a few seconds later and connect like any other. Colour cameras are debayered with the pattern their driver names. Night Amplifier switches on a camera no other program has connected yet. If its driver can't open it, Connect says why at once.

Gain and offset past what the driver allows are sent at its limit (ZWO and Player One drivers keep both under *Controls*). Some drivers trim a binned frame by a few pixels to fit the camera. A setting the driver refuses is reported with the driver's own reason, and the capture waits for you to change it; refused on the first frame, or one exposure after another, it stops the capture. If another program on the server aborts an exposure, the next one starts by itself. A server that goes away or stops answering is treated like a USB camera dropping out ([Camera dropouts](#camera-dropouts)). Frames travel as text a third larger than the image, 70 MB for a 26 MP frame, so over Wi-Fi Night Amplifier waits for a frame as long as 4 MB/s would take before calling the camera stalled.

## Simulated camera

**Settings → Advanced → Simulated Camera** adds a **Simulator** section to the camera list. Add a folder of FITS, TIFF or PNG images and it plays them as a camera: good for practice or demos. **Preload Count** (5): images held in memory; higher plays smoother and uses more RAM.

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
