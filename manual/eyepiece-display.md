# Eyepiece Display

Shows the live picture on another screen: one at the eyepiece, or your guests' phones.

## Pages

Add these to the address you open Night Amplifier with, e.g. `http://<computer name or IP>:8844/guest`:

- **`/eyepiece`**: best quality, follows **Binoview**. For an eyepiece screen or a dedicated display.
- **`/guest`**: lighter, with pinch zoom. For guests' phones.

Controls (bottom-right) fade after 10 s; tap to show.

| Control | Action |
|---|---|
| Fullscreen | Fill screen (not on iPhone). |
| Fit all | Reset zoom (`/guest`). |
| Download | Round eyepiece PNG at full resolution. |
| Download original | Uncropped frame. |

## Camera shown
Both pages follow the operator's **Guide camera** switch on `/`.

[Push-To](./push-to.md#following-the-arrow) shows an arrow plus distance in degrees and screens (needs focal length or a plate solve). A spinning compass means solving; *last fix* means the last solve failed. While a telescope slews, the distance left shows instead.

## Eyepiece settings

![Circular view](./eyepiece_view.png)

**Settings → Eyepiece:**

- **Circular view** (on): crops to a round field, like a real eyepiece. Off shows the whole frame.
- **Binoview** (off): splits `/eyepiece` into one image per eye for a binocular viewer. Enter the panel's physical **Width** × **Height** (mm or inches) and pixel **Resolution** so the split matches the screen.
- **Eyepiece Streaming Resolution**: see [Streaming Resolution](./processing.md#streaming-resolution).

**Settings → Advanced → Show focus image** (on): a focusing target on the eyepiece pages instead of *Waiting for frames*, for setting up the screen and eyepiece focus. **Now** shows it even while frames arrive.

## Dedicated screen

A screen can stay on `/eyepiece` all night: it reconnects by itself and shows the last frame at once. If frames are slow, lower **Eyepiece Streaming Resolution**.

## Display settings
Black level, Black floor, Darker sky and Dithering: [Processing](./processing.md#black-level).

## Not fixed here
Coloured dots: [Sensor Corrections](./sensor-corrections.md). Grain: [Noise Reduction](./noise-reduction.md).
