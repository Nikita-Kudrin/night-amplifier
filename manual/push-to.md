# GoTo / Push-To

Works out where the telescope points by matching the stars in the live picture to a star map (**plate solving**).

- **Push-To**: an arrow shows which way to push. For mounts you move by hand, like a Dobsonian.
- **GoTo** *(Pro)*: with a motorised mount [connected](#connecting-a-telescope-pro), the telescope goes there by itself and corrects its aim.

## Setup

The first time you tap the **compass**, **GoTo / Push-To Setup** opens:

1. **ASTAP Plate Solver**: installs the solver and a star database. Pick a database whose range covers your field of view (FOV): how much sky the camera sees.
2. **Target Catalogs**: about 13,000 deep-sky objects. Tick **Include HYG star catalog (~15MB)** to find stars too.

**Manage Star Databases** (bottom of the panel) adds more later.

## Connecting a telescope (Pro)

For mounts with an [INDI](./indi.md) driver. Without one, skip this and follow the arrow.

1. Start the INDI server with your mount's driver, and [align the mount](#mounts) if it needs it.
2. **Compass → Connect telescope**.
3. If it can't connect, choose **USB** or **Network**, enter the port or address, and **Try again**. The driver remembers it.
4. If it asks for its location, enter your latitude and longitude (north and east positive). The driver remembers it too.

Connecting never moves the telescope. **Disconnect** leaves the mount's driver running for other programs.

## Equipment

For the selected camera. With focal length and pixel size, solving is faster and fails less often. Without them, a ⚠ shows in the header.

- **Focal length** (mm).
- **Camera**: search the database or tap **Use connected**. **Manual sensor specs** takes pixel size and resolution instead.
- **Barlow / Reducer**: 1.0 for none, 2.0 for a 2× Barlow, 0.63 for a 0.63× reducer.
- **FOV**: the resulting field of view.
- **Database**: the star database used. A ⚠ next to the title warns when the FOV is outside its range and names one that fits.

With a [guide camera](./camera-and-capture.md#guide-camera) connected, it does the solving: select it and enter its own equipment.

## Choosing a target

- **Search**: Messier, NGC, Caldwell, common names and nicknames, other catalog IDs; stars with HYG. Tap a result, or use the arrow keys and Enter.
- **Manual Coordinates**: RA as `HH:MM:SS` or degrees, Dec as `DD:MM:SS` or degrees, then **Set Target**.

The current target shows its name and RA/Dec; **×** clears it.

**With a telescope connected, choosing a target sends it there.**

## GoTo (Pro)

1. The telescope slews. The status bar and the live view show how far is left.
2. It takes a picture, finds where it really points, and corrects up to three times.
3. *Target centred*, or the reason it isn't.

**To stop**: **Stop** in the status bar, on any tab, or **Cancel** in the search box. After **Stop** the arrow is worked out again, so you can finish by hand; **Cancel** leaves solving off until you choose a target or move the telescope. Choosing another target goes there instead.

If the connection drops on the way, the telescope may go on moving. **Stop** next to its name then stops it as soon as the connection is back.

A running stack ends when the telescope leaves and a new one starts at the target. A target the mount refuses leaves the stack alone. The finished one is saved if [Save stacked image](./stacking.md#saving-the-stack) is on.

The check needs a running camera. A [guide camera](./camera-and-capture.md#guide-camera) does it when one is connected: point it where the main camera looks. With long exposures each correction waits for a whole one.

| The telescope stays put when | |
|---|---|
| It is parked | **Unpark** it first. |
| The target is too low | Change **Lowest target**. |
| The target, or the way there in daylight, is within 20° of the Sun | It won't go. |
| The mount refuses | The message gives the mount's reason, such as a limit of its own. |

The target is still set, so you can follow the arrow.

> **Warning:** watch the first slews: Night Amplifier can't see cables, tripod legs or walls. Never point at the Sun without a solar filter. The way there is estimated; a German mount may take another.

- **Correct the mount's alignment** (on): the first correction also tells the mount where it points, so later GoTos land closer. Off, the mount's own alignment isn't touched.
- **Lowest target** (10°): needs the mount's location.

## Following the arrow

The arrow on the live view (also on `/guest` and `/eyepiece`) points towards the target. It shows the distance in degrees and in screens, i.e. fields of view. **On Target** means within 0.1°.

| You see | Meaning |
|---|---|
| Spinning compass or progress bar | Solving. |
| *last fix* | The last solve failed; the arrow is from the one before. |
| *Arrow on …* | Solved on the other camera. |

It solves again as you move. The status bar shows progress, why it is waiting, and failures. **Cancel** (in the search box) stops a solve.

Won't solve? See [Troubleshooting](./troubleshooting.md).

## Mounts

Any mount with an INDI telescope driver can be connected.

| | |
|---|---|
| **Tested** with INDI's own drivers, without the hardware | EQMod (Sky-Watcher EQ mounts), LX200 Classic and Basic |
| **Expected to work** | Everything else, such as Celestron, SynScan, iOptron, OnStep, ZWO AM5, 10Micron |
| **Digital setting circles** | Connect and show the position; you push |

<details>
<summary>Notes on some mounts</summary>

- **SynScan** and **Celestron** hand controllers: align the mount with them first. SynScan refuses to connect otherwise.
- **Celestron** firmware before 4.1 can't be told where it points: only the aim is corrected.
- Some mounts (EQMod, 10Micron) keep every correction as an alignment point. Night Amplifier makes at most one per GoTo.

</details>
