# Processing

**Settings → Processing.** How the stretched image looks. Greyed controls are held by [Focus/Finder mode](/camera-and-capture#focus-finder-mode) or not used by Planetary.

## Colour

**Color Intensity** (20 %): richer colour without changing brightness.

**Shadow Saturation Boost** *(Pro, off)*: brings out colour in faint nebulae and galaxy arms without over-saturating stars. **Saturation Strength** (10 %) sets how much.

## Black level

**Black level** (0 %): darkens the sky and raises target contrast; smooths sky noise below black. Good for OLED screens.

**Black floor** (−3 %):
- **Positive**: lifts pure-black pixels; fixes black speckle on OLED.
- **Negative**: darkens the sky while keeping the target bright. Limit −4.5 %. Off for Planetary and with Color mode off.
- **Darker sky**: hard cut for the darkest background; causes speckle. Negative floor only.

**Dithering** (on): prevents banding on smooth skies. Full effect only on `/eyepiece`.

## Background

**Background Neutralisation** (on, free): neutral grey sky instead of an orange or green cast. Turn off to keep the sky's own tint.

**Background Subtraction** *(Pro, on)*: removes light pollution, moon glow and vignetting gradients. Targets and catalogued objects (via a background plate solve) are protected.
- **Algorithm**: **Grid** (fast, follows steep edge fall-off) or **RBF** (smooth, no seams).
- A cloud mid-frame is kept as target; uncatalogued nebulae touching the edge may be partly removed.

Neither is used for Planetary.
