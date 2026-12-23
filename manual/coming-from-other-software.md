# Coming from Other Stacking Software

What works differently here, for those who already live stack.

| Topic | In Night Amplifier |
|---|---|
| **Darks, flats, bias** | Not used. [Hot pixels and banding](./sensor-corrections.md) are corrected on each frame. [Background Subtraction](./processing.md#background) *(Pro)* evens out vignetting, but dust shadows stay: keep the sensor window clean. |
| **Alignment** | Automatic. The best of the first six frames becomes the reference, and bad ones are taken back out. |
| **Stretch** | Automatic, no histogram to set. **Deep Sky** or **Star Fields** next to **Color mode**, then [Black level](./processing.md#black-level). |
| **Colour balance** | The sky is made neutral grey automatically. Planetary [calibrates itself on the Moon](./stacking.md#planetary). |
| **New target** | [Wanderer](./stacking.md#wanderer-mode) starts a new stack when you move the telescope. |
| **Changes while stacking** | Exposure, gain, stretch and noise settings can change at any time. **Type** can't, and **Binning** restarts the stack. |
| **Rejection** | [Sigma Clipping](./stacking.md#outlier-rejection-pro) is on by default with Pro; a plain average without it. |
| **Drift and field rotation** | Aligned. [Auto Crop](./stacking.md#auto-crop) trims the borders they leave. |
| **Files** | Subs as 16-bit FITS, or SER for Planetary; the stack as 32-bit FITS and PNG. [All off by default](./stacking.md#saving-the-stack). |
| **Mounts** | [GoTo](./push-to.md) *(Pro)* over INDI, centred by plate solving; Push-To for mounts without motors. No guiding. The **guide camera** is there to plate solve, not to guide the mount. |
| **Screens** | Runs in a browser: any number of phones, tablets and computers at once. |

Gain is the camera driver's own value, so the one you already use should carry over. There is no offset control.
