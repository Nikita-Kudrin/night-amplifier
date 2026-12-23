# Your First Stack

A camera takes the place of the eyepiece. Night Amplifier adds up its short exposures (**subs**) as they arrive, so noise fades and faint detail appears while you watch. This is live stacking.

You need Night Amplifier [installed](./installation.md) and open in a browser, and a camera at the telescope's focus.

> **No camera or no clear sky?** Practise indoors with the [simulated camera](./camera-and-capture.md#simulated-camera) and a folder of your own subs: connect it, then go to step 6.

## 1. Connect the camera

Select it in the camera list and click **Connect**. If it has a cooler, open **Settings**, turn on **Cool** and pick a temperature 20–30 °C below the air around you.

## 2. Set the gain

**Gain** amplifies the signal. It starts at 0, which is too low for short exposures.

Look up your camera on its maker's website and enter its **HCG** (high conversion gain) value, or its **unity gain** if no HCG is listed. Noise is low there, which is what short exposures need. Brands count gain on different scales, so don't copy the number from another camera.

Neither listed? Set about a quarter of the slider for now. Once you are in focus (step 3), raise it until no more faint stars appear, and stop there.

## 3. Focus

1. Set **Capture mode** to **Live view** and turn on **Focus/Finder mode** for a faster picture.
2. Set **Exposure** to about 1 s and click **Start**.
3. Point at a bright star and turn the focuser until the star is as small as it gets. Shorten the exposure if it is a big white blob.

## 4. Find a target

Start with something bright: the Orion Nebula (M42) in winter, the Hercules Cluster (M13), the Dumbbell (M27) or the Ring Nebula (M57) in summer, the core of the Andromeda Galaxy (M31) in autumn.

Centre it in the live view. With Pro, [GoTo / Push-To](./push-to.md) takes a motorised mount there, or shows which way to push.

## 5. Set the exposure

| Mount | Start with |
|---|---|
| Tracks the sky | 5 s |
| Doesn't track (e.g. a Dobsonian) | 0.2 s |

Then look at the stars:

- **Stretched into lines**: shorten the exposure.
- **Round**: try a longer one. It shows fainter stars, which also helps stacking.

Night Amplifier brightens the picture by itself, so judge the exposure by the stars, not by how bright the sky looks.

## 6. Stack

Set **Type** to **Deep Sky** and **Capture mode** to **Stacking**. If you clicked **Stop**, click **Start**.

`Total` in the status bar counts the frames, and the picture gets smoother as it grows. The biggest change comes early: going from 1 to 10 frames helps more than going from 50 to 60.

![The Dumbbell Nebula after 1, 8 and 30 frames](./stack_progress.jpg)

*The Dumbbell Nebula (M27) after 1, 8 and 30 frames of 2 s.*

## 7. If something looks wrong

| You see | Do this |
|---|---|
| `Rejected` climbs with `Total` | Too few stars, or they are stretched. Go back to step 5 and check focus. |
| Sky too bright | Next to **Color mode**, choose **Star Fields**. |
| Grain | Keep stacking first. With Pro, then raise [Background Grain](./noise-reduction.md#background-grain). |

Leave the other settings alone for now; the defaults suit most targets. More in [Troubleshooting](./troubleshooting.md).

## 8. Save it

Turn on **Settings → Storage → Save Stacked Image** *before* you stop: it is off by default. Click **Stop**, and leave the power on until **Saving to disk** disappears. The picture is in `captures/stacked/`.

## Next

- Move from target to target without restarting: [Wanderer](./stacking.md#wanderer-mode).
- Share the view with guests or use an eyepiece screen: [Eyepiece Display](./eyepiece-display.md).
- What each control does: [Camera & Capture](./camera-and-capture.md) and [Live Stacking](./stacking.md).
