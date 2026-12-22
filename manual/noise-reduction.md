# Noise Reduction (Pro)

Grain fades as the stack grows; these filters clean up what is left. The defaults suit most targets.

**Settings → Noise Reduction.** **Denoise** (on) switches all filters: turn it off to compare with the plain stack. Not applied to Planetary.

## Background Grain
How smooth the sky is. Default 50 %.
- **Raise it** if the sky looks blotchy. The target barely dims.
- **Lower it** to brighten a faint target, at the cost of grain.

**Structure strength** (default 50 %): smooths soft blotches on the target itself. Lower it if the target looks waxy or plastic; 0 % turns it off.

## Detail
Brings out lanes, knots and spiral arms without touching the background or stars. Default 25 %. Lower it if the target looks grainy. Disabled when Structure strength is 0 %.

## AI denoising
**Settings → Advanced → AI denoising** (off). Removes the fine grain and colour speckle of a short stack. Try it when you have only a few frames. It takes the most computing power of all filters, so the picture refreshes more slowly on a small board.

<details>
<summary>Details</summary>

- While it runs it replaces Structure strength and Detail. Background Grain keeps working.
- Skipped in Focus/Finder mode, on the guide camera and for Planetary.
- **Settings → Advanced → AI compute** chooses the processor. **Auto** takes the fastest one measured on first start, leaving the CPU free for stacking. After installing a driver, press **Measure again**. Drivers: [System dependencies](./system-dependencies.md).

</details>

## Not noise
Coloured dots: hot pixels, see [Sensor Corrections](./sensor-corrections.md#hot-pixels). Banding: Row/Column Pattern Removal.

There is no colour smoothing, by design: it would dull the colours of targets and stars.
