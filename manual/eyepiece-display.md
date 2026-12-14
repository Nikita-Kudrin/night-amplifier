# Eyepiece Display

## Pages

- **`/eyepiece`**: lossless, follows **Binoview**. For eyepiece screens and kiosks.
- **`/guest`**: lighter JPEG with pinch zoom. For guests' phones.

::: warning Renamed
Old `/eyepiece` → `/guest`; old `/eyepiece_quality` → `/eyepiece`. Update kiosk scripts.
:::

Controls (bottom-right) fade after 10 s; tap to show.

| Control | Action |
|---|---|
| Fullscreen | Fill screen (not on iPhone). |
| Fit all | Reset zoom (`/guest`). |
| Download | Round eyepiece PNG at full resolution. |
| Download original | Uncropped frame. |

## Camera shown
Both pages follow the operator's **Guide camera** switch on `/`.

[Push-To](/push-to#following-the-arrow) shows an arrow plus distance in degrees and screens (needs focal length or a plate solve). A spinning compass means solving; *last fix* means the last solve failed.

## Eyepiece settings

![Circular view](./eyepiece_view.png)

**Settings → Eyepiece:**

- **Circular view** (on): crops to a round field, like a real eyepiece. Off shows the whole frame.
- **Binoview** (off): splits `/eyepiece` into one image per eye for a binocular viewer. Enter the panel's physical **Width** × **Height** (mm or inches) and pixel **Resolution** so the split matches the screen.
- **Eyepiece Streaming Resolution**: see [Streaming Resolution](/noise-reduction#streaming-resolution).

**Settings → Advanced → Show focus image** (on): a focusing target on the eyepiece pages instead of *Waiting for frames*, for setting up the screen and eyepiece focus. **Now** shows it even while frames arrive.

## Kiosk

`/eyepiece` reconnects forever and shows the last frame instantly. If frames are slow, lower **Eyepiece Streaming Resolution**.

Run `kiosk_start.sh` from Night Amplifier's folder. It restarts Chromium on crash or hang and logs to `logs/kiosk.log`:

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

8844 is the default port.

## Display settings
Black level, Black floor, Darker sky and Dithering: [Processing](/processing#black-level).

## Not fixed here
Coloured dots: [Sensor Corrections](/sensor-corrections). Grain: [Noise Reduction](/noise-reduction).
