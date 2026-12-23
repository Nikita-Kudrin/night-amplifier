# Camera & Capture

## Camera list

Main tab. **Refresh** rescans for cameras. Select a camera to edit it: the camera hardware settings and **GoTo / Push-To → Equipment** apply to the selected camera, named in their heading.

**Connect**, or its arrow → **As guide** for a [guide camera](#guide-camera).

## Capture panel

| Control | What it does |
|---|---|
| **Capture mode** | **Live view**: each frame on its own, no stacking. Best for focusing and framing. **Wanderer**: stacks while the telescope is still and restarts when you move it ([more](./stacking.md#wanderer-mode)). **Stacking**: one stack until Stop. |
| **Type** | **Deep Sky**, **Planetary** or **Comet** *(Pro)*: see [Live Stacking](./stacking.md). Can't be changed while capturing. |
| **Start / Stop** | Acts on the selected camera (**Start guide** for the guide camera). |
| **Exposure** | Type a value and unit (µs, ms, s), or tap a preset. Longer shows fainter detail but needs better tracking. |
| **Gain** | Amplifies the signal. Starts at 0, too low for short exposures: use your camera's **HCG** or **unity gain** value ([how to choose](./getting-started.md#2-set-the-gain)). Higher costs dynamic range: bright stars and cores turn white sooner. |
| **Color mode** | Stretches the picture: brightens the dark end, where faint detail sits, so you can see it. Off shows the frame as recorded, nearly black. Choose **Deep Sky** (default) or **Star Fields**, which gives a darker, cleaner background and loses some faint outer structure. |
| **Focus/Finder mode** | See [below](#focusfinder-mode). |

## Focus/Finder mode

A faster picture while you focus or look for a target. It pauses:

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

**Daylight White Balance**: colour for Planetary. See [Planetary](./stacking.md#planetary).

**Binning** (**Settings → Advanced**): 1x1–4x4. Joins neighbouring pixels: 2x2 is 4× as sensitive at half the resolution. Changing it restarts the stack.

## Guide camera

**Connect** dropdown → **As guide**. One imaging and one guide camera at most. Connecting into a taken role replaces it (unless capturing or warming up).

- Runs continuously from connect, independent of capture.
- Does all plate solving while connected. Set its focal length in **GoTo / Push-To → Equipment**.
- Has its own exposure, gain and cooling: select it in the list to edit.
- Always Live view; never stacked.
- **Guide camera** switch (by the zoom controls) shows it in the live view, `/guest` and `/eyepiece`.
- Raw frame saving (**Settings → Storage**) is debug-only (`RUST_LOG=debug`), to a `-guide` folder.

## INDI cameras

Cameras on an INDI server appear in the same list. The server is found automatically; to choose one yourself, see [INDI](./indi.md).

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
