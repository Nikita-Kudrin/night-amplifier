# Noise Reduction (Pro)

**Settings → Noise Reduction.** **Denoise** toggles all filters; off shows the unfiltered stack. Not applied to Planetary.

## Background Grain
One dial, default 50 %.
- **Above 50 %**: removes broad blotchy grain.
- **Below 50 %**: brightens faint targets at the cost of grain.

**Structure strength** (default 50 %, max 100 %): smooths mottle on the target. If the target looks waxy or plastic, set 0 %.

## Detail
Boosts nebula and galaxy structure without affecting background or stars. Default 25 %. Lower if grainy. Disabled when Structure strength is 0 %.

## AI denoising
**Settings → Advanced → AI denoising**. Removes the fine grain and the colour speckle of a short stack; it replaces Structure strength and Detail while it runs. Costly, so it's skipped in Focus/Finder mode, on the guide camera and for Planetary.

**Settings → Advanced → AI compute**: **Auto** picks the fastest non-CPU unit (benchmarked on first start). Override or **Measure again** here. Drivers: [System dependencies](/system-dependencies).

## Processing Resolution
**Settings → Preview**. **Native** (default) uses all pixels. Lower it only if the live view lags (e.g. Raspberry Pi); it changes shadow brightness.

## Streaming Resolution

| Setting | Where | For | Choices |
|---|---|---|---|
| **Streaming Resolution** | Settings → Preview | `/`, `/guest` | 1080p, 1440p, 4K, Native |
| **Eyepiece Streaming Resolution** | Settings → Eyepiece | `/eyepiece` | 1440p, 4K, Native |

Native (default) is best quality, capped at 3840 px. Lower for weak Wi-Fi, small boards or many viewers. Filters run at this size, so lowering it also speeds them up.

## Not noise
Coloured dots: hot pixels, see [Sensor Corrections](/sensor-corrections#hot-pixels). Banding: Row/Column Pattern Removal.

There is deliberately no colour smoothing: a Colour Mottle filter existed until 2026-12 and was removed because it toned the colours of targets and stars down dramatically.
