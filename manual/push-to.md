# Push-To (Pro)

Works out where the telescope points by matching the stars in the live picture to a star map (**plate solving**), then shows which way to push. For mounts you move by hand, like a Dobsonian.

## Setup

The first time you tap the **compass**, **Push-To Navigation Setup** opens:

1. **ASTAP Plate Solver**: installs the solver and a star database. Pick a database whose range covers your field of view (FOV): how much sky the camera sees.
2. **Target Catalogs**: about 13,000 deep-sky objects. Tick **Include HYG star catalog (~15MB)** to find stars too.

**Manage Star Databases** (bottom of the Push-To panel) adds more later.

## Equipment

For the selected camera. With focal length and pixel size, solving is faster and fails less often. Without them, a ⚠ shows in the header.

- **Focal length** (mm).
- **Camera**: search the database or tap **Use connected**. **Manual sensor specs** takes pixel size and resolution instead.
- **Barlow / Reducer**: 1.0 for none, 2.0 for a 2× Barlow, 0.63 for a 0.63× reducer.
- **FOV**: the resulting field of view.
- **Database**: the star database used. A ⚠ next to the title warns when the FOV is outside its range and names one that fits.

With a [guide camera](./camera-and-capture.md#guide-camera) connected, it does the solving: select it and enter its own equipment.

## Choosing a target

- **Search**: Messier, NGC, Caldwell, common names and nicknames, other catalog IDs; stars with HYG.
- **Manual Coordinates**: RA as `HH:MM:SS` or degrees, Dec as `DD:MM:SS` or degrees, then **Set Target**.

The current target shows its name and RA/Dec; **×** clears it.

## Following the arrow

The arrow on the live view (also on `/guest` and `/eyepiece`) points towards the target. It shows the distance in degrees and in screens, i.e. fields of view. **On Target** means within 0.1°.

| You see | Meaning |
|---|---|
| Spinning compass or progress bar | Solving. |
| *last fix* | The last solve failed; the arrow is from the one before. |
| *Arrow on …* | Solved on the other camera. |

It solves again as you move. The status bar shows progress, why Push-To is waiting, and failures. **Cancel solving** (in the search box) stops a solve.

Won't solve? See [Troubleshooting](./troubleshooting.md).
