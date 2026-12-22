# TIDAL Connect

Sonora implements both a **TIDAL Connect receiver** (so official TIDAL apps and other controllers can cast to Sonora) and a **TIDAL Connect controller** (so Sonora can discover and cast to other TIDAL Connect receivers on your local network).

## Setup

1. Sign in to **TIDAL** in Sonora.
2. Open **Settings** → **TIDAL Connect** and enable **Show as a TIDAL Connect device**.
3. Configure a **Device certificate** PEM file (a single PEM containing both the certificate chain and private key) using any of:
   - **Settings → TIDAL Connect → Device certificate → Choose PEM**
   - `settings.toml`:
     ```toml
     [tidal]
     connect_certificate = "/path/to/certificate.pem"
     ```
   - The `TIDAL_CONNECT_CERTIFICATE` environment variable.

Sonora does not bundle a TIDAL Connect device certificate. Without a certificate configured, Sonora will still browse for and control other receivers on the LAN, but it will not advertise itself as a receiver.

### Network & firewall

- **mDNS discovery:** UDP port `5353` (`_tidalconnect._tcp.local.`)
- **WebSocket server:** TCP port `2019` (falls back to an ephemeral port if `2019` is already in use)

Both devices must be on the same local network with mDNS and TCP `2019` reachable.

## Using TIDAL Connect

- **Casting to Sonora (receiver):** Open the TIDAL app on your phone or desktop, tap the speaker/Connect icon on the Now Playing screen, and select Sonora. You can change Sonora's advertised name in **Settings → TIDAL Connect**.
- **Casting from Sonora (controller):** Discovered receivers on your LAN appear in Sonora's **Devices** menu. Pick a receiver to hand off playback and control play/pause, next/previous, seek, volume, repeat, and shuffle. Pick your local device to pull playback back.

## Known limitations

- **Official TIDAL apps are controller-only:** Official TIDAL mobile and desktop apps do not advertise themselves as receivers, so you cannot push playback from Sonora to your phone. To switch between your phone and Sonora, use the Connect picker in the TIDAL phone app.
- **No cloud playback sync:** Unlike Spotify Connect, TIDAL Connect is strictly LAN point-to-point. A controller (such as your phone) will not know a receiver is already playing until you select that receiver and start a session, which takes over control.
- **Quality badge in the official TIDAL app:** Sonora streams at your configured quality (including `HI_RES_LOSSLESS` up to 24-bit/192 kHz FLAC) and reports `audioQuality` in `mediaInfo.customData`, but the official TIDAL app may still display `LOW` or omit the badge for third-party receivers.
- **Port `2019` on the official mobile app:** The official TIDAL mobile app always connects to TCP port `2019` on the receiver's IP, ignoring ephemeral mDNS ports. If two receivers run on the same IP, the phone will only reach whichever instance bound port `2019`. Sonora-to-Sonora respects the advertised mDNS port.

## Testing two Sonora instances on one machine

Sonora enforces a single instance per `XDG_RUNTIME_DIR` and derives its TIDAL Connect device ID from `/etc/machine-id`. To run a second instance alongside your main one on Linux:

```sh
BASE=/tmp/sonora-2
mkdir -p "$BASE"/{runtime,config,data/sonora,cache,state}
cp -r ~/.local/share/sonora/accounts "$BASE/data/sonora/" 2>/dev/null || true

# Keep Wayland, audio, D-Bus, and default browser working with overridden XDG dirs
ln -sfn "$XDG_RUNTIME_DIR/$WAYLAND_DISPLAY" "$BASE/runtime/$WAYLAND_DISPLAY"
for s in pipewire-0 pulse bus; do
  [ -e "$XDG_RUNTIME_DIR/$s" ] && ln -sfn "$XDG_RUNTIME_DIR/$s" "$BASE/runtime/$s"
done
[ -e ~/.config/mimeapps.list ] && ln -sfn ~/.config/mimeapps.list "$BASE/config/mimeapps.list"
[ -e ~/.local/share/applications ] && ln -sfn ~/.local/share/applications "$BASE/data/applications"

TIDAL_CONNECT_DEVICE_ID="sonora-2" \
TIDAL_CONNECT_CERTIFICATE="/path/to/certificate.pem" \
XDG_RUNTIME_DIR="$BASE/runtime" \
XDG_CONFIG_HOME="$BASE/config" \
XDG_DATA_HOME="$BASE/data" \
XDG_CACHE_HOME="$BASE/cache" \
XDG_STATE_HOME="$BASE/state" \
cargo run --locked --package sonora
```

Give the second instance a custom Connect name in Settings so the two instances are easy to tell apart in the **Devices** menu.
