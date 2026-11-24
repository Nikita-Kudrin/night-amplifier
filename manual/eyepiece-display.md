# Eyepiece Display

Three settings decide what the darkest part of the image does when it reaches
your screen. They matter far more at the eyepiece than on a desk monitor,
because an OLED panel a few centimetres from your eye shows you every individual
pixel.

Find them under **Settings → Processing**.

## The eyepiece view

Two pages show it:

- **`/eyepiece`** sends the picture losslessly, at Eyepiece Streaming Resolution,
  and follows **Binoview** — the split-screen layout lives here. It is the page for
  an eyepiece screen or a display left running all night.
- **`/guest`** is for a guest's phone or tablet: a lighter JPEG stream, always a
  single image whatever Binoview is set to, with pinch zoom.

::: warning After upgrading
These pages were renamed, with no redirect: the old `/eyepiece` is now `/guest`, and
the old `/eyepiece_quality` is now `/eyepiece`. An old `/eyepiece_quality` address
opens the operator's page instead, so a kiosk script still naming it restarts
Chromium every minute: change both places in it (see
[Running it as a dedicated display](#running-it-as-a-dedicated-display)). A display
already on `/eyepiece` now gets the lossless stream and follows **Binoview**: check
Settings → Eyepiece → Binoview before the night starts.
:::

The controls sit in the bottom-right corner and **fade out after ten seconds**,
so nothing stands between you and the sky. Tap or click the image to bring them
back, and tap again to dismiss them early. Push-To chevrons are exempt: they stay
on screen while you are navigating to a target.

| Control | What it does |
|---|---|
| Fullscreen | Fills the screen, and fits the image to it — leaving fullscreen fits it again to the smaller viewport. Rotating the device or resizing the window re-fits while fullscreen; windowed, your own zoom is left alone. Hidden on iPhone, which has no fullscreen for web pages. |
| Fit all | On `/guest`, appears once you have pinched or scrolled in. Returns to the whole frame. |
| Download | Saves the round eyepiece image: a square PNG, black outside the field stop — the view as you were looking at it. |
| Download original | On the button's dropdown. The same picture uncropped — the full rectangular frame. |

Both downloads come from the server at the frame's own resolution, not at the
[streaming resolution](/noise-reduction#streaming-resolution), so they are worth keeping. That render is
big enough that only one runs at a time: if somebody on another device is already
saving one, the button keeps spinning and retries for up to fifteen seconds before
telling you the server is busy.

## Whose camera it shows

Both `/guest` and `/eyepiece` show the camera the operator picks with the
**Guide camera** switch over the live view on `/` — the imaging camera unless that switch
is on. Neither page has a switch of its own: the person at the eyepiece sees
what the operator chooses, and the open view changes camera without reconnecting. If the
camera switched to has not produced a picture yet, the view says *Waiting for frames*
rather than keep the other camera's — or, while that camera is being reconnected or
reopened without frames, says that instead (under the focusing image, if it is on). If the guide camera disconnects — or starts warming
up to disconnect — the eyepiece returns to the imaging camera; if it drops out and
recovers on its own, the eyepiece waits for it.

Push-To arrows and **Download** follow too: the arrows are placed against the guide
scope's field, and the download saves the guide camera's frame. An arrow is drawn only
over the camera that solved it — a guide camera's rotation is not the imaging camera's —
so on the imaging camera the eyepiece shows the distance and compass point instead, and
names the guide camera while it is connected. Once the guide camera disconnects nothing
names it; the imaging camera's own first solve brings the arrow back.

The readout beside an arrow gives the distance in degrees and in screens: how many frames
you would push across, measured the way the arrow points, so a sideways push on a wide
guide frame counts widths and a push up or down counts heights. Every page gives the same
count, the round eyepiece too: it counts frames of the camera image, not the circle, though
the arrow still moves to the circle's edge once the target is hidden behind it. The screens count needs
the field of the camera on screen: its focal length under **Push-To → Equipment**, or a
plate solve on that same camera. Without either, only the degrees are shown.

While Push-To is plate solving, a turning compass — the header's Push-To icon — takes the
readout's place, at the readout's size; the arrow keeps pointing the last known way. A search
trying several ways in turn adds a bar under the compass, one segment per way and as wide as the
readout, lit up to the one being tried; near the target it sits under *On Target* instead. When the compass stops and the readout returns, the numbers are fresh —
unless that solve failed: then the readout comes back dimmed and marked *last fix*, the
numbers from before it, until a solve succeeds. After a failure the compass keeps turning a
few seconds longer, since Push-To tries again with the next frame. Right after you pick a
target there is no arrow yet, so the compass turns alone in the middle of the view until the
first solve lands.

The screens count needs the camera's picture too: between captures, or while the stream
reconnects, it is measured on the camera's sensor until the next frame arrives.

## Running it as a dedicated display

A tablet or a small panel left on `/eyepiece` all night needs nothing from
you once it is up:

- The view **reconnects on its own, indefinitely**, backing off from one second to
  thirty. Restarting Night Amplifier mid-session no longer leaves a black screen
  that only a page reload can clear — which matters when the display has no keyboard.
  A connection that goes silent is replaced after five minutes, long enough for a
  large frame to arrive over weak Wi-Fi. If the server log shows *"Image stream frame
  was slow to send"*, the link is too slow for that view's size: lower its Eyepiece
  Streaming Resolution or move the display closer to the access point.
- It shows the **last rendered frame the moment it connects**, rather than waiting
  for the next exposure. At 60-second subs that used to be a minute of black, and a
  display opened after capture had stopped stayed black indefinitely.
- Its size is **Settings → Eyepiece → Eyepiece Streaming Resolution**, not the
  display's own. Native, the default, is the best quality; if frames arrive slowly,
  a size matching the panel — 1440p for a 1440×1440 screen — sends about a quarter
  of the data (see [Streaming Resolution](/noise-reduction#streaming-resolution)).

Launch it in kiosk mode from your startup script, in a loop that waits for the server
before every launch (Chromium will not retry a page that failed to load) and starts
Chromium again whenever it exits. A crashed kiosk otherwise left the panel on the
desktop until a reboot. The loop also watches the page itself: a crashed tab
("Aw, Snap!") or a hung one leaves Chromium running, so when the server has not heard
from this machine's `/eyepiece` page for a minute, Chromium is restarted.
Save it as `kiosk_start.sh` and run it from Night Amplifier's folder, so the browser's
output lands in `logs/kiosk.log`, beside Night Amplifier's own log, and survives the reboot:

```bash
cd /opt/night-amplifier && mkdir -p logs
kiosk=http://localhost:8844
note() { echo "$(date -u +%FT%TZ) $*" >> logs/kiosk.log; }
up() { curl -sf -o /dev/null --max-time 2 "$kiosk/"; }
# This machine's page is connected and spoke within 90 s (it pings every 30 s).
alive() {
  heard=$(curl -sf --max-time 2 "$kiosk/api/streams/viewers?page=/eyepiece&local=true" |
    sed -n 's/.*"heard_s":\([0-9]*\).*/\1/p')
  [ -n "$heard" ] && [ "$heard" -lt 90 ]
}
while true; do
  until up; do sleep 1; done
  note "starting Chromium"
  # Through a pipe: a Snap's confinement may drop a log file handed to it.
  chromium --kiosk "$kiosk/eyepiece" \
      --noerrdialogs --disable-infobars --no-first-run --hide-crash-restore-bubble \
      --ozone-platform-hint=auto --password-store=basic > >(cat >> logs/kiosk.log) 2>&1 &
  pid=$! dead=0
  while kill -0 "$pid" 2>/dev/null; do
    sleep 10
    if alive || ! up; then dead=0; else dead=$((dead + 10)); fi
    [ "$dead" -eq 60 ] && note "page not alive for 60 s; restarting Chromium" && kill "$pid"
    [ "$dead" -ge 90 ] && kill -9 "$pid"
  done
  wait "$pid"; status=$?   # read at once: any command in between resets $?
  note "Chromium exited with status $status"
  sleep 3
done
```

8844 is the port the downloadable build listens on; use yours if you start it with
another. If the browser's GPU fails for good, the view reloads itself once the server
answers; after two such reloads within five minutes it draws without WebGL rather
than reloading into a crashing GPU all night. A view hidden behind another window
or app (a phone at `/guest`) waits until it is shown before reloading.

Upgrading the binary does not need the browser cache cleared. The interface is
served with validators, so Chromium re-checks `index.html` on every load and reuses
the fingerprinted bundle only while it is still the current one.

## Black level

How dark the background sky is pushed; it starts at 0 %. Raising it darkens the sky
and lifts the contrast of the target — and it also pushes more of the sky's noise below black,
so the background looks smoother as well as darker.

This slider is not the only thing that calms the sky any more. A deeper stack
does it too: the auto-stretch now spends part of what stacking buys on a quieter
background and the rest on the target, instead of all of it on the target. Sixteen
frames render about half the grain of one, sixty-four about a third, and the target
keeps growing the whole time. It stops there: past sixty-four frames a real
session's noise no longer falls fast enough to pay for both, so everything beyond
that goes to the target.

::: warning Changed behaviour
Two things moved here. The slider used to push the black point the *other* way,
so raising it made the sky grainier and clipped more of it to pure black — the
opposite of what it described. And deep stacks used to look exactly as grainy as
single frames. If you kept this slider high to get a smooth sky out of an earlier
version, expect a darker, smoother one at the same setting now, and turn it down
if the faint outskirts of your target have gone.
:::

### While a stack builds

The picture changes only as fast as the stack does. Colour balance and the
background model are re-measured every few frames rather than every frame — they
are expensive and move slowly — and in between, the stack's noise figure used to
be held still while the stack kept getting deeper. Faint signal faded a little for
a few frames and then jumped back: on a short-exposure session, a pulse every few
seconds. The noise figure now follows the stack's own rate of improvement in
between, so faint structure brightens steadily.

A target that fills a large part of the frame — a bright nebula, a big galaxy —
also used to brighten in one jump at the moment the stack judged the frame mostly
signal. That judgement is now gradual, spread over the frames where it happens.

## Black floor

Sets where black sits. The slider runs both ways from zero, and the two
directions solve opposite problems.

### Positive: keeping the darkest pixels lit

The black point sits below the sky level by design, so a few per cent of sky
pixels land at exactly zero — 0.8 % on the reference frame. On an LCD they are
just very dark. On an OLED they are switched fully off, and at eyepiece
magnification each one is large enough for your eye to resolve on its own, so
they read as hard black speckle scattered through a grey sky rather than as sky.

The floor lifts everything just clear of that. 4 % of full scale is around output
level 10 — dark enough to still read as black, bright enough that the panel keeps
the pixel lit.

Raise it if the background shows hard black dots. Lower it for maximum contrast
on a screen that does not switch pixels off.

### Negative: a darker sky

With the floor at zero the sky still sits at 14 to 17 output levels, which
through an eyepiece lens is a clearly visible grey rather than a night sky.
Raising **Black level** darkens it, but that works by weakening the stretch,
so the target dims with the background: at full travel it takes the sky down by
half and the target's contrast down by nearly two thirds. (These figures, and
the table below, were measured when Black level's default was 30 %.)

The negative half of Black floor lowers the background *without* touching the
stretch, so the target keeps its brightness. The default is −3 %. Measured on the
reference frames:

| Setting | Sky | Target contrast |
|---|---|---|
| 0 % | 11 and 13 levels | — |
| −3 % | 7 and 8 levels (−36 to −39 %) | +14 % and +12 % |
| −4.5 % (end stop) | 4 levels (−64 to −69 %) | +25 % and +33 % |
| Black level at full | About half the sky, and the target's contrast down by nearly two thirds |

Those are code values. What reaches your eye falls further, because the panel
applies its own gamma on top.

The end stop is −4.5 %, and where it sits is calibrated rather than chosen: it is the
point past which **Darker sky** would start clipping above the sky and eating the
target instead of separating it from the background. It moved in from −6 % when the
contrast curve was strengthened, which darkened the sky before the floor ever sees
it — so the darkest background you can reach is unchanged.

It works by dimming the sky, not by cutting it off: each pixel is darkened
according to its small neighbourhood, so flat sky darkens evenly while stars and
the faint glow of a nebula or globular cluster keep their level. The grain in the
sky shrinks with it, instead of turning into dark clumps and bright specks.

The setting follows the sky it measures, not full scale, so one position behaves
the same on a bright target and a faint one. A large dark area in the frame — a roof,
a tree, a dewed-over corner — is not mistaken for the sky. It does nothing with **Auto stretch**
off, and nothing in **Planetary** mode — there the middle of the frame is the Moon
or the planet rather than sky, so it would darken the subject instead.

### Darker sky

The negative half never switches a pixel fully off. **Darker sky** replaces the
dimming with a hard cut at the chosen level.

It buys the deepest possible background, and it costs the black speckle the
positive half of this slider exists to remove — a third to a half of the sky ends
up fully off. Worth trying on an LCD, or on a target bright enough that you do not
care what happens to the background. It does nothing while Black floor is positive.

## Dithering

Breaks up the steps between brightness levels before the image is reduced to
8 bits. The pattern is blue noise: fine and random-looking, with no grid of its own
for the eye to pick out of a smooth sky, which the regular 8×8 pattern it replaced
left there.

**You will probably see no difference, and that is the expected result.** A sky
with visible grain already dithers itself — the noise is doing the job. This
matters once the background is genuinely smooth, which is what
[Noise Reduction](/noise-reduction) is for: a smoothed low-slope gradient
quantised to 256 levels is exactly what shows banding, and this is what prevents
it. Leave it on and judge it after the denoisers, not before.

It arrives whole only on `/eyepiece`, which sends the picture exactly as
rendered — at the price of a few percent more data per frame. `/guest` and the
live view are JPEG, and JPEG takes back much of what the dither adds between two
brightness levels; with Noise Reduction on they are compressed more gently for this
reason, which keeps about half of it (see
[Streaming Resolution](/noise-reduction#streaming-resolution)).

## What these do not fix

Black speckle is the black point clipping; hard *coloured* dots are hot pixels,
which are in the same place in every frame and want
[Sensor Corrections](/sensor-corrections) instead. Neither the floor nor the
dither removes grain — that is
[Noise Reduction](/noise-reduction), and above all its **Star protection**
control.
