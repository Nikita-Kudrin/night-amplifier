# Troubleshooting

| Problem | Try |
|---|---|
| Camera not listed | Install its SDK ([System dependencies](./system-dependencies.md)), then **Refresh**. INDI: start the camera driver ([INDI cameras](./indi.md)). |
| Picture black or very dim, few stars | Raise **Gain** from 0 ([how to choose](./getting-started.md#2-set-the-gain)); check that **Color mode** is on and the cap is off. |
| Stars stretched into lines | Shorten the exposure; check tracking. |
| Camera keeps dropping out | Check cable, power and hub. See [Camera dropouts](./camera-and-capture.md#camera-dropouts). |
| Stack never grows, or many rejected frames | Longer exposure or more gain for more stars; check focus and tracking. Hover the status bar icon for the reason. |
| Stack restarts by itself | **Wanderer** restarts on movement; use **Stacking**. |
| Coloured dots | Lower **Hot Pixel Threshold** ([Sensor Corrections](./sensor-corrections.md#hot-pixels)). |
| Banding | **Row/Column Pattern Removal**, **Dithering**. |
| Grain or blotches | [Noise Reduction](./noise-reduction.md). |
| Target looks plastic | Lower **Structure strength**, or turn **Denoise** off to compare. |
| Live view lags | Lower [Processing Resolution](./processing.md#resolution); turn off AI denoising. |
| Stream slow on phones or eyepiece | Lower [Streaming Resolution](./processing.md#streaming-resolution). |
| *Slow disk* | Faster card, or save raw frames for fewer modes. |
| *The INDI server runs no telescope driver* | Start your mount's driver in INDI Web Manager (or however you run INDI), then **Connect telescope** again. |
| Telescope won't connect | Check the port or address and that no other program holds it; some mounts must be aligned first ([Mounts](./push-to.md#mounts)). |
| Telescope goes to the wrong place | Check the mount's location and clock, and align it. *align the telescope first* means it was more than 15° off. |
| *not checked: …* after a GoTo | Start a capture, so there is a picture to check the aim with. |
| Push-To won't solve | Enter focal length and pixel size; pick a database matching the FOV ([Equipment](./push-to.md#equipment)); focus; make sure stars show. |

## Startup warnings

- **uses CPU features the host lacks** or *Illegal instruction*: download the generic build ([details](./system-dependencies.md)).
- **runs under emulation**: use the native Arm build.

## It does not start

- *cannot write to …*: start it from a folder you can write to, such as one in your home folder.
- *Night Amplifier may be running already*: open `http://localhost:8844`, or give it [another port](./installation.md#run).

## Logs

Daily log files in `logs/` beside `settings.json`. Send these when reporting problems. The startup report includes host name and paths; review before posting.
