# Live Stacking

Averages many short exposures (**subs**) into one cleaner picture as they arrive. New to this? Start with [Your First Stack](./getting-started.md).

Pick the **Type** in the capture panel. **Settings → Stacking** appears in Wanderer and Stacking modes.

## Deep Sky
For galaxies, nebulae and clusters. Aligns frames on their stars, so each needs a few: if frames are rejected, use more exposure or gain.

## Planetary
For the Moon, Sun and planets. Aligns on the surface; **Auto Tracking** (on) follows drift. Frames that can't be placed are skipped, with the reason in the status bar.

**Multi-Point Alignment** *(Pro)*: aligns many small areas separately. Use it when the air makes the surface shimmer.

Planetary sets its own levels: black sky, disc just under white, nothing clipped. Background removal, contrast curve, Color Intensity, Black level and Darker sky are disabled. Saved SER/FITS files are untouched.

**Daylight White Balance** (colour cameras, **Settings**) calibrates itself on the Moon and is remembered per camera. It reads *Read off the Moon* once measured, otherwise *Typical balance until Planetary shows the Moon*.

## Comet (Pro)
Aligns on the comet nucleus; rejects trailing stars. Once the comet is on screen, tap **Select comet nucleus region** (live view controls) and draw a box around the nucleus. Drawing or moving the box starts a new stack, so do it early; the stack so far is saved if you save stacks.

## Wanderer mode
For touring the sky: stacks while the telescope is still and starts a new stack when you move to another target. Clouds and bumps don't restart it: that takes two frames in a row that don't match the stack.

Choose it as **Capture mode**. Its stack isn't saved; use **Stacking** for a picture you want to keep.

## Frame weighting

**Settings → Stacking → Frame Weighting**: lets better frames count for more. Leave it on **Balanced** unless one thing matters most for your target.

| Preset | Favours |
|---|---|
| **Balanced** (default) | Sharpness and signal together. |
| **Galaxies** | Sharpest frames. |
| **Nebulae** | Strongest signal. |
| **FWHM Only** | Only sharpness. FWHM is the width of a star: smaller is sharper. |
| **SNR Only** | Only signal. SNR is how far the signal stands above the noise. |
| **Disabled** | All frames equal. |

## Outlier rejection (Pro)

**Settings → Stacking → Rejection Method** removes satellite trails, aircraft and cosmic rays. Leave it on **Sigma Clipping** (default); try **Winsorized** if your stacks are short.

<details>
<summary>Details</summary>

- **Sigma Clipping** discards a pixel that is too far from the others in its place. **Winsorized** pulls it back to the limit instead, which is steadier with few frames. **None (Average)** keeps everything.
- **Rejection Sigma** (0.5–10, default 2.5) is that limit. Lower it if trails remain; raise it to keep more signal. The first six frames are compared with each other at a fixed 5 sigma instead.
- Changes to rejection and weighting apply from the next frame.

</details>

## Frame rejection

Frames that would spoil the stack are left out: too few stars, no alignment, trailing, or stars much larger than the session's usual. The status bar shows `Rejected N | Total M`; hover the icon for the last reason.

A few rejected frames are normal. The first six are judged again together: the best becomes the reference, and bad ones are removed.

## Auto crop
**Settings → Stacking → Auto Crop** (on, Deep Sky). From 20 frames, trims the noisy borders that drift leaves. Applies to all views and saved files.

## Saving the stack

**Settings → Storage → Save Stacked Image** (off, Stacking mode only): on Stop, writes to `captures/stacked/` a PNG that looks like the live view and a 32-bit FITS for further processing. The FITS is linear (no stretch) with the [Background](./processing.md#background) steps applied as they are set, and the green cast removed as in the live view.

## Saving raw frames

**Settings → Storage → Save Raw Frames**, per mode (all off): keeps every sub, to stack again in other software. Deep Sky/Comet: one 16-bit FITS per sub, whose header names a colour camera's Bayer pattern so other software debayers it right. Planetary: one SER per session.

Saved to `captures/raw/<time>-<mode>/`. Live view at short exposures creates many files fast; frames are dropped rather than slowing capture.

## Powering off

After **Stop**, wait for **Saving to disk — keep the power on** to clear while the status bar says **Connected**. System shutdown or `systemctl stop` during a capture saves safely.
