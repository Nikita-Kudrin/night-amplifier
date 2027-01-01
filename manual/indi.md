# INDI

INDI is a common driver system for astronomy gear on Linux. Use it for a camera on another computer or of a brand Night Amplifier has no driver of its own for, and for [telescope mounts](./push-to.md#connecting-a-telescope-pro) *(Pro)*.

## Connecting

1. Start the INDI server and your camera's driver.
2. Wait a few seconds: the camera appears in the camera list. Connect it like any other.

Not there? Open **Settings → INDI server** and press **Detect**.

## Choosing a server

**Settings → INDI server**:

| Choice | What happens |
|---|---|
| **Automatic** (default) | Shortly after start, looks for a server on this machine and on common astronomy computers (StellarMate, Astroberry, AstroArch, Raspberry Pi). |
| A typed `host` or `host:port` | Kept as typed; never detected over. Port 7624 if left out. **Test** checks it. |
| **Off** | No INDI cameras or telescopes. |

**Detect** lists the servers found without changing anything; pick one to use it. **Scan local network** makes it ask every address of your network too.

[`--indi-host`/`--indi-port`](./installation.md#command-line) save a server as typing it would: choose **Automatic** again to go back to detection.

<details>
<summary>Details</summary>

- Automatic runs 3 s after start, for up to 10 s. It asks the last server found, this machine and `stellarmate.local`, `astroberry.local`, `astroarch.local`, `raspberrypi.local` on port 7624, and keeps the first where a driver answers, preferring one with a camera. The last one is kept if the telescope you connected (Pro) is on it.
- Gain and offset past what the driver allows are sent at its limit.
- Some drivers trim a binned frame by a few pixels to fit the camera; the picture is that much smaller.
- Colour cameras are debayered with the pattern their driver names.
- Frames travel a third larger than the image: 70 MB for a 26 MP frame. Prefer a cable to Wi-Fi for large sensors.

</details>

## Problems

| You see | Meaning |
|---|---|
| *no driver running* | The server answers, but no driver is started. Start the camera driver first (in INDI Web Manager, for example). |
| Connect fails | The driver can't open the camera; the message gives its reason. |
| *rejected its settings*, with a driver's message | The driver refused a setting. The capture waits: change the setting and it goes on. |
| Capture stops with a driver's message | The driver refused the first frame, or one exposure after another. |
| *another program aborted the exposure* | Another program on the same server, such as Ekos, stopped it. The next exposure starts by itself. |

A server that goes away is treated like a USB camera dropping out: see [Camera dropouts](./camera-and-capture.md#camera-dropouts).
