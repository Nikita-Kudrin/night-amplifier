# Live Stacking

Pick the **Type** in the capture panel. **Settings → Stacking** appears in Wanderer and Stacking modes.

## Deep Sky
Aligns frames on stars. Works with short subs of bright objects too; more exposure or gain gives more stars.

## Planetary
For Moon, Sun and planets. Aligns on the surface; **Auto Tracking** follows drift. Frames that can't be placed are skipped, with the reason in the status bar. Pro adds **Multi-Point Alignment** for seeing distortion.

Planetary sets its own levels: black sky, disc just under white, nothing clipped. Background removal, contrast curve, Color Intensity, Black level and Darker sky are disabled. Saved SER/FITS files are untouched.

**Daylight White Balance** (colour cameras, **Settings**) calibrates itself on the Moon and is remembered per camera. It reads *Read off the Moon* once measured, otherwise *Typical balance until Planetary shows the Moon*.

## Comet (Pro)
Aligns on the comet nucleus; rejects trailing stars. Once the comet is on screen, tap **Select comet nucleus region** (live view controls) and draw a box around the nucleus.

## Frame weighting

**Settings → Stacking → Frame Weighting**: how much each frame counts, by quality.

| Preset | Favours |
|---|---|
| **Balanced** (default) | Sharpness and signal together. |
| **Galaxies** | Sharpest frames. |
| **Nebulae** | Strongest signal. |
| **FWHM Only** / **SNR Only** | Only sharpness / only signal. |
| **Disabled** | All frames equal. |

## Outlier rejection (Pro)

**Rejection Method** removes satellite trails, aircraft and cosmic rays:
- **Sigma Clipping** (Pro default): best for satellite trails.
- **Winsorized**: steadier on small stacks.
- **None**: plain average.

**Rejection Sigma** (0.5–10, default 2.5): lower rejects more, higher keeps more signal.

Weighting and rejection changes apply from the next frame.

## Frame rejection

Status bar shows `Rejected N | Total M`; hover the icon for the last reason. Frames are dropped for too few stars, no alignment, trailing, or alignment error or star size far worse than the session's.

The first six frames are re-judged together: the best becomes the reference and bad ones are removed.

### Wanderer mode
Restarts the stack when you slew to a new target (two non-aligning frames in a row). Clouds and bumps don't trigger it.

### Auto crop
**Settings → Stacking → Auto Crop** (on, Deep Sky). From 20 frames, trims drifted borders. Applies to all views and saved files.

## Saving raw frames

**Settings → Storage → Save Raw Frames**, per mode (all off). Deep Sky/Comet: one FITS per sub. Planetary: one SER per session.

Saved to `captures/raw/<time>-<mode>/`. Live view at short exposures creates many files fast; frames are dropped rather than slowing capture.

## Saving the stack

**Settings → Storage → Save Stacked Image** (off, Stacking mode only): on Stop, writes a FITS and a stretched PNG to `captures/stacked/`, named like the session.

## Powering off

After **Stop**, wait for **Saving to disk — keep the power on** to clear while the status bar says **Connected**. System shutdown or `systemctl stop` during a capture saves safely.
