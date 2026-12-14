# Sensor Corrections

**Settings → Sensor.** Fixes defects stacking can't average out.

## Hot pixels
Always on. Replaces pixels far brighter than all neighbours.

**Hot Pixel Threshold** (3σ–12σ, default 5σ): lower if dots remain, raise if stars soften.

## Row/Column Pattern Removal
Removes readout banding. Skipped for Planetary. Paused by [Focus/Finder mode](/camera-and-capture#focus-finder-mode).

## Superpixel Debayer
Each 2×2 pixel block becomes one colour pixel: no colour noise, half resolution. Good for large sensors; off by default.
