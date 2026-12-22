# Sensor Corrections

**Settings → Sensor.** Fixes defects that sit in the same place in every frame, so stacking can't average them out. Applied to each frame before stacking; saved raw frames keep them.

## Hot pixels
The coloured dots scattered over the sky. Always corrected: a pixel far brighter than all its neighbours is replaced.

**Hot Pixel Threshold** (3σ–12σ, default 5σ): lower if dots remain, raise if stars soften.

## Row/Column Pattern Removal
Removes faint horizontal and vertical bands left by the sensor readout. Skipped for Planetary. Paused by [Focus/Finder mode](./camera-and-capture.md#focusfinder-mode).

## Superpixel Debayer
Each 2×2 pixel block becomes one colour pixel: no colour noise, half resolution. Good for large sensors; off by default.
