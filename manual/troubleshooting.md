# Troubleshooting

| Problem | Try |
|---|---|
| Camera not listed | Install its SDK ([System dependencies](/system-dependencies)), then **Refresh**. INDI: start the camera driver ([INDI cameras](/indi)). |
| Picture black or very dim, few stars | Raise **Gain** from 0 ([how to choose](/getting-started#_2-set-the-gain)); check that **Color mode** is on and the cap is off. |
| Stars stretched into lines | Shorten the exposure; check tracking. |
| Camera keeps dropping out | Check cable, power and hub. See [Camera dropouts](/camera-and-capture#camera-dropouts). |
| Stack never grows, or many rejected frames | Longer exposure or more gain for more stars; check focus and tracking. Hover the status bar icon for the reason. |
| Stack restarts by itself | **Wanderer** restarts on movement; use **Stacking**. |
| Coloured dots | Lower **Hot Pixel Threshold** ([Sensor Corrections](/sensor-corrections#hot-pixels)). |
| Banding | **Row/Column Pattern Removal**, **Dithering**. |
| Grain or blotches | [Noise Reduction](/noise-reduction). |
| Target looks plastic | Lower **Structure strength**, or turn **Denoise** off to compare. |
| Live view lags | Lower [Processing Resolution](/processing#resolution); turn off AI denoising. |
| Stream slow on phones or eyepiece | Lower [Streaming Resolution](/processing#streaming-resolution). |
| *Slow disk* | Faster card, or save raw frames for fewer modes. |
| Push-To won't solve | Enter focal length and pixel size; pick a database matching the FOV ([Equipment](/push-to#equipment)); focus; make sure stars show. |

## Startup warnings

- **uses CPU features the host lacks** or *Illegal instruction*: download the generic build ([details](/system-dependencies)).
- **runs under emulation**: use the native Arm build.

## Logs

Daily log files in `logs/` beside `settings.json`. Send these when reporting problems. The startup report includes host name and paths; review before posting.
