# Processing

**Settings → Processing.** How the picture looks on screen. Raw frames are never changed. Greyed controls are held by [Focus/Finder mode](./camera-and-capture.md#focusfinder-mode) or not used by Planetary.

## Colour

**Color Intensity** (20 %): richer colour without changing brightness.

**Shadow Saturation Boost** *(Pro, on)*: brings out colour in faint nebulae and galaxy arms without over-saturating stars. **Saturation Strength** (10 %) sets how much.

## Black level

How dark the sky looks. Most useful on OLED screens and at the eyepiece.

**Black level** (0 %): darkens the sky and raises contrast. Faint parts of the target darken too.

**Black floor** (−3 %): sets where black sits. Lower it for a darker sky without dimming the target; raise it above 0 if the sky shows hard black dots.

<details>
<summary>Details</summary>

- **Below 0** (down to −4.5 %): darkens the sky only. No effect for Planetary or with Color mode off.
- **Above 0**: keeps the darkest pixels just above black, because an OLED switches a black pixel fully off.
- **Darker sky** (off): lets a floor below 0 reach true black. The deepest sky, but it brings black dots back.

</details>

**Dithering** (on): prevents banding on smooth skies. Full effect only on `/eyepiece`.

## Background

**Background Neutralisation** (on, free): neutral grey sky instead of an orange or green cast. Turn off to keep the sky's own tint.

**Background Subtraction** *(Pro, on)*: removes light pollution, moon glow and vignetting gradients. Leave it on; turn it off to check whether it takes light from a large nebula that fills the frame.

<details>
<summary>Details</summary>

- **Algorithm**: **RBF (Quality)** (default) is smooth, with no seams. **Grid (Fast)** follows a steep fall-off at the frame edge more closely.
- The target is kept out. With plate solving installed, so is every catalogued object in the field.
- An uncatalogued nebula touching the edge may be partly removed. A cloud in the middle of the frame is kept as if it were a target.

</details>

Neither is used for Planetary.

## Resolution

**Processing Resolution** (**Settings → Preview**): the size the picture is processed at. **Native** (default) uses all pixels. Lower it only if the live view lags (e.g. on a Raspberry Pi); the brightness of the picture changes a little too.

### Streaming Resolution

The size sent to your screens:

| Setting | Where | For | Choices |
|---|---|---|---|
| **Streaming Resolution** | Settings → Preview | `/`, `/guest` | 1080p, 1440p, 4K, Native |
| **Eyepiece Streaming Resolution** | Settings → Eyepiece | `/eyepiece` | 1440p, 4K, Native |

Native (default) is best quality, capped at 3840 px. Lower it for weak Wi-Fi, small boards or many viewers. Noise filters run at this size, so lowering it also speeds them up.
