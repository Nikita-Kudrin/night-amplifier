# Live Stacking

## Deep Sky
Aligns frames on stars. Works with short subs of bright objects too; more exposure or gain gives more stars.

## Planetary
For Moon, Sun and planets. Aligns on the surface; **Auto tracking** follows drift. Frames that can't be placed are skipped, with the reason in the status bar. Pro adds **Multi-point alignment** for seeing distortion.

Planetary sets its own levels: black sky, disc just under white, nothing clipped. Background removal, contrast curve, Color Intensity, Black level and Darker sky are disabled. Saved SER/FITS files are untouched.

**Daylight White Balance** (colour cameras) calibrates itself on the Moon and is remembered per camera.

## Comet (Pro)
Aligns on the comet nucleus; rejects trailing stars.

## Frame rejection

Status bar shows `Rejected N | Total M`; hover the icon for the last reason. Frames are dropped for too few stars, no alignment, trailing, or alignment error or star size far worse than the session's.

The first six frames are re-judged together: the best becomes the reference and bad ones are removed.

### Wanderer mode
Restarts the stack when you slew to a new target (two non-aligning frames in a row). Clouds and bumps don't trigger it.

### Auto crop
**Settings → Stacking → Auto Crop** (on). From 20 frames, trims drifted borders. Applies to all views and saved files.

## Background removal (Pro)

**Settings → Processing → Background Subtraction** removes light pollution, moon glow and vignetting gradients. Targets and catalogued objects (via background plate solve) are protected. Not used for Planetary.

- **Background Neutralisation** (free, on): neutral grey sky.
- **Algorithm**: Grid or RBF.

A cloud mid-frame is kept as target; uncatalogued nebulae touching the edge may be partly removed.

## Outlier rejection (Pro)

Removes satellite trails, aircraft and cosmic rays. **Sigma Clipping** (default) or **Winsorized**.

## Saving raw frames

**Settings → Storage → Save Raw Frames**, per mode (all off). Deep Sky/Comet: one FITS per sub. Planetary: one SER per session.

Saved to `captures/raw/<time>-<mode>/`. Live view at short exposures creates many files fast.

**Save Stacked Image** is Stacking-only.

## Powering off

After **Stop**, wait for **Saving to disk — keep the power on** to clear while the status bar says **Connected**. System shutdown or `systemctl stop` during a capture saves safely.
