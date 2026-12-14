---
name: firetv-lightning-adb-control
description: >-
  Implements and debugs local LAN control of Amazon Fire TV Sticks and Fire OS
  devices via DIAL (:8009), the Fire TV Companion Lightning HTTPS API (:8080)
  with 4-digit PIN pairing, and pure-Rust ADB over TCP (:5555) using an
  in-process RSA-2048 mincrypt keypair. Use when discovering Fire TVs, fixing
  Lightning HTTP 500 or appsV2 icon issues, adding ADB telemetry/volume, or
  troubleshooting Fire TV wake and power caveats.
---

# Amazon Fire TV Lightning (`:8009`/`:8080`) & Pure-Rust ADB (`:5555`) Control

Production-validated runbook for controlling Amazon Fire TV devices strictly over local Wi-Fi without cloud APIs or an external `adb` binary.

## 1. Security & Self-Signed TLS Guard

- Fire TV's Lightning service on `HTTPS :8080` uses a device-generated **self-signed TLS certificate**.
- Encapsulate `danger_accept_invalid_certs(true)` / `danger_accept_invalid_hostnames(true)` inside a dedicated HTTP/1.1 client that **only accepts RFC-1918 private IPv4 targets** (`10.0.0.0/8`, `172.16.0.0/12`, `192.168.0.0/16`).
- Never use the permissive TLS client for external CDN downloads (e.g. `appsV2` Amazon CDN icon URLs); route external HTTPS URLs through a standard CA-verified client.
- Never commit real device IPs, MACs, `X-Client-Token` values, or ADB RSA private keys. Use `192.0.2.10` / `<tv-ip>` and `AA:BB:CC:DD:EE:FF`.

## 2. DIAL Discovery (`:8009`) & Non-Amazon Filtering

1. Send SSDP `M-SEARCH` to `239.255.255.250:1900` with `ST: urn:dial-multiscreen-org:service:dial:1`.
2. Fetch each hit's `LOCATION` UPnP XML descriptor (typically on `:8009`).
3. **Filter out non-Amazon Android TV / Chromecast / generic `:8009` boxes**:
   - Many set-top boxes, smart TVs, and Cast dongles answer `dial:1` on `:8009` but do **not** run Amazon Lightning (`:8080`).
   - Accept a device as Fire TV only when `<manufacturer>` contains `Amazon`, `<modelName>` starts with `AFT` (e.g., `AFTKA`, `AFTMM`, `AFTT`), or `<friendlyName>` contains `Fire TV`.
4. **DIAL Wake Before Control**:
   - Before PIN pairing or control after idle, send:
     `POST http://<tv-ip>:8009/apps/FireTVRemote` with **`Content-Length: 0` and an empty body**.
   - Expect `HTTP 200`, `201`, or `204` as success; this wakes the Fire TV companion service on `:8080`.

## 3. Lightning HTTPS (`:8080`) Protocol & Anti-HTTP-500 Rules

All Lightning requests require:
- `X-Api-Key: 0987654321`
- `User-Agent: okhttp/4.10.0`
- `X-Client-Token: <paired-token>` (on every call after PIN verification)

### Critical Anti-HTTP-500 Rule
Action endpoints (`POST /v1/FireTV?action=...`, `POST /v1/media?action=play`, `POST /v1/FireTV/app/<package>`) **must send a strictly empty body with `Content-Length: 0`** (and no `Content-Type: application/json`). Sending `{}` or omitting `Content-Length: 0` triggers `HTTP 500` on Fire OS.

### 4-Digit PIN Pairing Flow
1. Best-effort DIAL wake: `POST http://<tv-ip>:8009/apps/FireTVRemote`.
2. Display PIN on TV:
   - `POST https://<tv-ip>:8080/v1/FireTV/pin/display`
   - JSON body: `{"friendlyName": "LAN Remote"}`
3. Verify 4-digit PIN:
   - `POST https://<tv-ip>:8080/v1/FireTV/pin/verify`
   - JSON body: `{"pin": "1234"}`
   - Extract and persist `description` / `clientToken` as `X-Client-Token`.
   - `HTTP 400`/`401`/`403` on verify means wrong/expired PIN; `HTTP 401`/`403` on subsequent commands means the token was revoked and requires re-pairing.

### Core Lightning Endpoints
- **Status**: `GET /v1/FireTV/status`
- **Navigation / Actions**: `POST /v1/FireTV?action=<action>` (empty body):
  - `dpad_up`, `dpad_down`, `dpad_left`, `dpad_right`, `select`, `back`, `home`, `menu`, `sleep`
- **Media**:
  - Play/Pause: `POST /v1/media?action=play` (empty body)
  - Scan (Rewind/Fast-Forward): `POST /v1/media?action=scan` with JSON `{"direction": "backward"|"forward", "durationInSeconds": "10", "speed": "1"}`
- **Keyboard Text**: `POST /v1/FireTV/keyboard` with `{"text": "..."}` (fallback to `/v1/FireTV/text` on `404`/`405`).
- **Apps Catalog (`appsV2`) & Fire OS 7 Icon Trap**:
  - `GET /v1/FireTV/appsV2`
  - **Fire OS 7 Trap**: Do not look only for `iconArt` or `icon`; Fire OS 7 returns app artwork in **`tvIconArt`** (often a full Amazon CDN HTTPS URL or relative path). Parse `tvIconArt` first, then fall back to `iconArt` / `icon`.
- **Launch App**: `POST /v1/FireTV/app/<package_name>` (empty body).

## 4. Pure-Rust ADB over TCP (`:5555`) — Zero External Binary

When the user enables **Settings → My Fire TV → Developer Options → ADB Debugging**, connect directly over `TCP :5555` using the native ADB wire protocol (`CNXN`, `AUTH`, `OPEN`, `OKAY`, `WRTE`, `CLSE` with 24-byte little-endian headers where `magic = command ^ 0xFFFF_FFFF`):

- **Local RSA-2048 Keypair (Android `mincrypt` format)**:
  - Generate and persist a local RSA-2048 private key (PKCS#8 PEM) and encode the public key in Android's 524-byte `RSAPublicKey` struct (`len=64`, `n0inv`, `n[64]`, `rr[64]`, `exponent`) + Base64 + ` user@host\0`.
  - On `AUTH(TOKEN=1)`: sign the 20-byte token with PKCS#1 v1.5 SHA-1 (`AUTH(SIGNATURE=2)`). If rejected (first connection), send `AUTH(RSAPUBLICKEY=3)` and wait for the user to accept the RSA fingerprint prompt on the TV screen (`Always allow from this computer`).
- **Capabilities Unlocked via ADB Shell (`shell:<cmd>\0`)**:
  - **Live Foreground Telemetry**: `dumpsys window windows` / `dumpsys activity activities` to detect the active package and screen wake state.
  - **Deep-Link `VIEW` Intents**: `am start -a android.intent.action.VIEW -d "<uri>"` (validate/quote URIs strictly to prevent shell injection).
  - **Relative Volume for HDMI-CEC / Bluetooth Audio**: `input keyevent 24` (`KEYCODE_VOLUME_UP`), `25` (`KEYCODE_VOLUME_DOWN`), `164` (`KEYCODE_VOLUME_MUTE`), plus discrete media keys (`85` play/pause, `126` play, `127` pause).

## 5. Real-World Hardware & OS Caveats

- **Wall AC Power vs. TV USB Port**: If the Fire TV Stick is powered by the TV's USB port, turning off the TV cuts power completely—making network discovery, DIAL wake, and ADB impossible. Recommend powering the Stick from its wall AC adapter.
- **IR-Only Volume Limitation**: Without HDMI-CEC volume control or a paired Bluetooth speaker/soundbar (and ADB enabled), Fire TV Sticks control TV volume solely via the physical remote's **IR blaster**. Surface a clear, jargon-free fallback message in the UI rather than failing silently.
- **Vega OS Note**: Newer Amazon devices migrating from Android-based Fire OS to Linux-based **Vega OS** may restrict or remove TCP ADB `:5555` and alter Companion/Lightning behavior; treat ADB as an optional capability layer that degrades gracefully.

## 6. Quick Verification (`curl`)

Replace `192.0.2.10` with your RFC-1918 `<tv-ip>`:

```bash
# 1. DIAL wake (expect HTTP 200/201/204)
curl -i -X POST -H "Content-Length: 0" http://192.0.2.10:8009/apps/FireTVRemote

# 2. Request 4-digit PIN on TV screen
curl -sk -X POST https://192.0.2.10:8080/v1/FireTV/pin/display \
  -H "X-Api-Key: 0987654321" -H "User-Agent: okhttp/4.10.0" \
  -H "Content-Type: application/json" -d '{"friendlyName":"LAN Remote"}'

# 3. Verify paired token & fetch appsV2 (check tvIconArt fields)
curl -sk https://192.0.2.10:8080/v1/FireTV/appsV2 \
  -H "X-Api-Key: 0987654321" -H "User-Agent: okhttp/4.10.0" \
  -H "X-Client-Token: <client-token>"

# 4. Send D-Pad action (MUST use Content-Length: 0 and empty body)
curl -isk -X POST "https://192.0.2.10:8080/v1/FireTV?action=home" \
  -H "X-Api-Key: 0987654321" -H "User-Agent: okhttp/4.10.0" \
  -H "X-Client-Token: <client-token>" -H "Content-Length: 0"
```
