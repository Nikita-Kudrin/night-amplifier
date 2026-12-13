# Getting Started

Welcome to Night Amplifier! 

This manual will guide you through setting up and using the software for your EAA sessions.

## Quick Start
1. Connect your astronomy camera.
2. Open Night Amplifier.
3. Select your camera in the UI and click "Connect".
4. Adjust cooling settings if your camera supports it.
5. Click "Start Capture" to begin live stacking.

## The side panel

The side panel shows one thing at a time. It opens on the camera list and capture controls.
The **compass** button swaps them for **Push-To** and the **gear** for **Settings**; tap the
lit button again to come back. A running capture carries on whichever is showing, and each
panel keeps what you typed or scrolled to when you switch away. The cooler, dew heater and
**Push-To → Equipment** sections edit the camera selected in the camera list; their heading
names it (for example *Guide · ASI120MM Mini*). With no camera selected, Equipment edits
the camera you last selected and names it *· not connected*.

## Live view

Pinch or scroll to zoom and drag to pan; **Fit to view** brings the whole frame back. Going
fullscreen, leaving it, and rotating the device all fit the image to the new screen on their
own. Resizing a desktop window keeps your zoom, unless you are fullscreen.

## Guide camera

You can attach a second camera on a guide scope. Click the small arrow at the right of
**Connect** and choose **As guide camera**.

At most one imaging camera and one guide camera are connected at a time. Connecting
another into a position that is already taken replaces the camera there, unless it is
capturing or warming up — those are refused, so stop them first.

What changes once a guide camera is attached:

- **It runs on its own.** The guide camera starts exposing as soon as it connects and
  keeps going whether or not a capture is running, so you can frame and plate solve
  before pressing Start.
- **It does the plate solving.** With a guide camera attached it is the only camera
  offered to the solver. Set its focal length under **Push-To → Equipment** while it is
  the selected camera — a guide scope is usually much shorter than the imaging scope,
  and the solver needs the right field to search. A camera connected for the first
  time takes its sensor from the camera, but its focal length only if it has the same
  sensor as the last camera; otherwise the field stays empty until you enter it.
- **Each camera has its own exposure, gain and cooling.** Click a camera in the list to
  select it; the capture controls then show and edit *that* camera's values, and its
  temperature and dew heater are reported and driven independently of the imaging
  camera's.
- **Start and Stop act on the selected camera.** With the imaging camera selected they
  run the capture session as always. With the guide camera selected they start and stop
  its loop instead — which is how you stop it saving raw frames without disconnecting
  it. The two are independent: stopping the capture leaves the guide camera running, and
  vice versa. Stopping the guide camera hands plate solving back to the imaging one.
  Start on a guide camera that is already running changes nothing.
- **It has no capture mode.** Nothing it produces is stacked, so Wanderer, Stacking and
  the stacking Type are offered only for the imaging camera; the guide camera always
  shows Live view.
- **A "Guide camera" switch appears** next to the zoom controls over the live view. Turn
  it on to watch the guide camera instead of the imaging one. Push-To solves on the guide
  camera, so its arrow is drawn over the guide view; the imaging view shows the distance
  and compass point with *Arrow on* and the guide camera's name — or, once the guide
  camera has disconnected, without a name until the imaging camera's own solve lands. The switch is the
  operator's: [`/guest` and `/eyepiece`](/eyepiece-display#whose-camera-it-shows) follow it,
  and every open live view shows where it stands. Disconnecting the guide camera turns it
  off; a dropout the camera recovers from does not.
- **Its raw frames have their own switch**, under **Settings → Storage → Save Raw
  Frames**, and go to a folder of their own ending `-guide`. Turning the switch off stops
  the writing on the next frame; so does stopping the camera. A stop ends that folder —
  starting again opens a new one. Saving guide frames is a diagnostic: the switch is
  offered only when the server runs with debug logging (`RUST_LOG=debug`). Without it no
  guide frame is saved, even if the switch was left on, and the switch keeps its setting
  for the next debug run.

The guide camera is only rendered while someone is looking at it. With the switch off it
still exposes and still solves, but nothing is processed or encoded for the browser.

## Focus/Finder mode

Focusing and hunting for a target want frame rate, not a clean picture. The
**Focus/Finder mode** switch under the capture panel's Color mode trades one for the
other: it holds off the six stages that cost time on every frame and buy nothing at a
focus mask.

- Background Subtraction *(Pro)*
- Shadow Saturation Boost *(Pro)*
- Row/Column Pattern Removal
- Colour Mottle *(Pro)*
- Structure strength — the brightness denoiser *(Pro)*
- Dithering

On an IMX464-sized frame that halves the preview stage — 12.8 ms per frame down to
6.6 ms — before counting the sensor corrections and the denoisers, which run elsewhere.

Hot pixel removal is not on the list and keeps running. Finding a target is when Push-To
plate-solves the most, and a frame full of hot pixels does not solve at all — see
[Hot Pixels](/sensor-corrections#hot-pixels).

Their switches under **Settings** grey out while the mode is on, because the mode
remembers what each one was set to. Turn it off once you are focused and every one goes
back to your value — including the ones you had already turned off yourself.

**AI denoising** *(Pro)* is held off too, the costliest stage of all. The mode never
changes its switch, so it is back in effect as soon as the mode ends.

## It is not available while you are stacking

One of the six — Row/Column Pattern Removal — is not a display setting. It runs on the raw
sensor mosaic, so the frame it cleans up is the frame that goes into the stack. Turning it
off part-way through an integration mixes banding into a master that **nothing can clean
afterwards**: the pattern sits in the same place in every frame, which is the whole reason
the correction exists.

So the switch is disabled while you are stacking. Starting a stacking capture while you are
focusing turns the mode off for you and puts your settings back before the first stacked frame
lands; switching a running Live view to Stacking or Wanderer does the same and says so in the
status bar. It stays available in **Live view**, which accumulates nothing, and for
**Planetary** stacking, which never uses Row/Column Pattern Removal. Switching it off is never
blocked, whatever the camera is doing.

Superpixel Debayer is deliberately left alone. It is the *cheap* debayer, so forcing it
either way would work against the frame rate this mode exists to buy — set it to
whatever suits your sensor and it stays there.

## Disconnecting a camera

**Disconnect** always works, whatever the camera is doing — including a camera you have
unplugged, or one still being reconnected.

- **During a capture**, Disconnect on the imaging camera asks first, then stops the capture
  the way Stop does (the stack is saved) and disconnects. The sub being exposed is
  discarded rather than waited for. A cooled camera shows *Warming up* within a few
  seconds, while the stack is still being saved, and its warm-up starts once the capture
  has finished. Reloading the page or locking the phone in the meantime does not cancel
  the Disconnect. The guide camera disconnects without asking; the capture carries on.
- **A cooled camera warms up first**, so its sensor is not shocked or fogged by a sudden
  change. The camera shows *Warming up* with the longest it can still take, and disconnects
  on its own once warm — after about 5½ minutes at most.
- **Disconnect now** replaces the button during a warm-up. After you confirm, it switches
  the cooler off and disconnects at once.
- **No warm-up is attempted** for a camera that has stopped answering or has been
  unplugged: there is nothing left to warm, so it disconnects straight away.

## If the camera drops out

USB stalls happen — a knocked cable, a hub that browns out, a driver hiccup. Night
Amplifier handles them in the background, and most of the time you will not notice:

- **A lost frame** costs that frame. The camera's stream is restarted on the spot and the
  capture carries on. The imaging camera's first frame after a Start or a reopen is the
  exception: if it does not come, the camera is reopened straight away, since restarting
  the stream has never brought a first frame back. If restarting has not brought that camera's frames back lately, it is
  reopened at the first stall instead, which gets frames flowing again within seconds.
  That lasts for 10 minutes after the last restart that failed, or until you connect the
  camera again. While it lasts, each lost frame briefly pauses a running capture, and a
  planetary capture continues in a new video file.
- **A camera that stops answering** is reopened without being disconnected. The view,
  the selected camera, Push-To and your capture all stay as they were; the capture pauses
  for the few seconds this takes and then continues. The status bar keeps showing
  *Capturing*.
- **An idle camera that stops answering** — between captures, its temperature reading
  turns to nonsense for about 10 seconds after having read normally — is reopened the
  same way, before you press Start, so the next capture is not the one that finds out.
  If the same thing happens again before the camera has delivered a frame, it is left
  alone: a second reopen would not help, and pressing Start reopens it if it is stuck.
- **A stopped camera stays stopped.** Stop ends the camera's video stream before it is
  set aside, and a guide camera you stopped is not restarted when it is reopened — even
  if you pressed Stop while it was being reopened.

- **A camera that reopens but never delivers a frame** is not counted as back. On its
  second such reopen in a row, the other camera on the same vendor driver (say, a Player
  One guide camera beside a Player One imaging camera) is closed so this one reopens
  alone; the other comes back on its own once this one delivers its first frame. An
  imaging camera that is capturing, or one warming up after you disconnected it, is never
  closed for this. After at least three such reopens over a minute, recovery gives up and
  tells you (*"Could not bring … back (it was opened 3 times in a row but delivered no
  frame)"*). Pressing Start or Connect yourself starts the count afresh — unless the
  camera is being reopened at that moment, when the count carries on.

The imaging and guide cameras recover independently, and a recovering camera is always
reopened as *itself* — never as the other camera, even after the USB bus has renumbered
its devices.

Starting a capture, or disconnecting the camera, clears the live view: until the first
new frame arrives you see an empty view, never the previous session's last picture.

You only see a message when recovery takes longer than about 10 seconds:

| Message | What it means |
|---|---|
| *"Reconnecting to … — attempt 4 of 25."* | Recovery is taking a while. Attempts repeat every 2, 3, 5, then 10 seconds, for up to 5 minutes; the total counts only the attempts that still fit in that time. |
| *"… is back. Capture resumed with N frames still stacked."* | It came back after that notice, and your capture picked up where it stopped. |
| *"… is not sending frames — reopened 4 times in 45 s."* | The camera opens but delivers no picture, and recovery keeps reopening it. The live view and the eyepiece say so instead of *Waiting for frames*; it clears with the first frame. |
| *"Could not bring … back …"* | Recovery gave up. Check the cable and the power supply, then reconnect by hand. The message stays on every open page until a camera connects in that role; dismissing it on one page clears it on all of them. |
| *"… has stopped responding."* | The camera failed several calls in a row; recovery is under way. |

A resumed capture keeps what it had: the same mode (Live, Wanderer, Stacking or
Planetary), the exposure and gain you last set — including a change made while it
was paused — the same raw-frame folder, and — the part that matters on a long
target — **the frames already stacked**. A dropout 90 minutes into a session costs
you the dropout, not the 90 minutes. Plate solving resumes by itself on the next
frame if a target was set.

Nothing already saved is overwritten: raw frames carry on numbering where they
stopped, and a Planetary video continues in a second file next to the first
(`capture_2.ser`).

Clicking **Connect** while a camera is recovering is harmless: it joins the recovery
rather than cancelling it. **Disconnect** or **Stop** end it.

Two switches under **Settings → If the camera drops out**:

- **Reconnect automatically** — on by default. Turn it off if you would rather
  handle dropouts yourself.
- **Resume the capture** — on by default. Turn it off to have the camera
  reconnect but leave the capture stopped.

Recovery deliberately does nothing while the camera is warming up for a
disconnect you asked for: a camera that stops answering then simply disconnects.

## Logs

Night Amplifier writes one log file a day to the `logs` folder beside `settings.json`, in
the folder you start it from. When something goes wrong, that file is the thing to send.

Every request the server refused or failed — a Start, a Disconnect — is logged with
the reason it gave you.

Every start opens with a short system report: the build, operating system, CPU, memory and
free disk space, plus the board model, CPU temperature and power warnings on a Raspberry Pi
or another Linux board. It names the computer and its folder paths, so look it over before
posting a log publicly.

Two of its warnings are worth acting on straight away:

- **uses CPU features the host lacks** — you have the build for a newer CPU; download the
  generic one. A build that cannot run at all says this and exits before the log starts
  (see [System dependencies](system-dependencies)).
- **runs under emulation** — an Intel (x64) build on an Arm computer such as an Apple
  Silicon Mac; the native Arm build is several times faster.
