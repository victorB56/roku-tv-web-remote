---
name: lg-webos-ssap-control
description: >-
  Implements and debugs local LAN control of LG webOS TVs (webOS 4.x through
  webOS 22-26) using SSAP over WSS :3001 (with legacy WS :3000 fallback),
  signature-less PROMPT and 8-digit PIN pairing, 0-polling push subscriptions,
  Magic Remote pointer sockets, Active Standby 1008 handling, Wake-on-WLAN, and
  cross-platform Rust TLS configuration. Use when building or fixing LG webOS
  network remotes, blacklisted certificate 403 errors, 10054 resets, or wakeups.
---

# LG webOS TV SSAP (`WSS :3001`) & Magic Remote Control

Production-validated runbook for controlling modern LG webOS TVs locally over WebSocket SSAP without legacy Connect SDK failures.

## 1. Security & RFC-1918 Boundary

- Gate all SSAP WebSocket connections, icon downloads, and SSDP/ARP lookups strictly to **RFC-1918 private IPv4** addresses.
- Treat `client-key` as a secret credential: persist only in git-ignored local storage and redact it in all logs and diagnostics.
- Use `192.0.2.10` / `<tv-ip>` and `AA:BB:CC:DD:EE:FF` in examples and tests.

## 2. SSDP Discovery & Automatic MAC Resolution

Probe `239.255.255.250:1900` with three `ST` targets for maximum model coverage:
- `urn:lge-com:service:webos-second-screen:1`
- `upnp:rootdevice`
- `urn:dial-multiscreen-org:service:dial:1`

Extract metadata from SSDP headers (percent-decoding UTF-8 values):
- Friendly name: `DLNADeviceName.lge.com` or `LGLINK-NAME` (or UPnP XML `<friendlyName>`).
- Wake-on-WLAN MAC: `WAKEUP: MAC=AA:BB:CC:DD:EE:FF;Timeout=...`.
- **Auto-MAC fallback**: If `WAKEUP` is absent, immediately call an OS ARP table lookup (`arp_lookup_by_ip(<tv-ip>)`) right after discovery/pairing while the TV's ARP entry is warm.

## 3. Mandatory `wss://<tv-ip>:3001` & Anti-Downgrade Self-Healing

- Modern LG webOS (2022–2026) enforces **TLS on `wss://<tv-ip>:3001`** with a self-signed certificate.
- **The `:3000` Reset Trap**: Plaintext `ws://<tv-ip>:3000` still accepts the TCP handshake on modern TVs and then immediately resets the connection (`os error 10054` / `ECONNRESET`).
- **Connection Cascade**:
  1. **Always attempt `wss://<tv-ip>:3001` first** (even if a legacy config persisted port `3000`, self-healing it back to `3001`).
  2. Only fall back to `ws://<tv-ip>:3000` if TCP `:3001` is closed/refused (pre-2018 webOS 1–3 TVs).

## 4. The 2024/2025/2026 Firmware Trap & Dual Pairing (`PROMPT` + `PIN`)

### Critical Firmware Trap (`403 blacklisted certificate detected`)
LG firmware 2024/2025/2026 blacklists the old Connect SDK `com.lge.test` certificate.
- **NEVER include `signatures` or `signed` fields** inside the `register` `manifest`.
- Send a clean signature-less manifest:
  ```json
  {
    "id": "reg_1",
    "type": "register",
    "payload": {
      "forcePairing": false,
      "pairingType": "PROMPT",
      "client-key": "<optional-existing-key>",
      "manifest": {
        "manifestVersion": 1,
        "permissions": [
          "LAUNCH", "LAUNCH_WEBAPP", "APP_TO_APP", "CLOSE",
          "CONTROL_AUDIO", "CONTROL_DISPLAY", "CONTROL_INPUT_JOYSTICK",
          "CONTROL_INPUT_MEDIA_PLAYBACK", "CONTROL_INPUT_TV",
          "CONTROL_POWER", "CONTROL_TV_SCREEN", "CONTROL_TV_STANDBY",
          "CONTROL_MOUSE_AND_KEYBOARD", "READ_APP_STATUS",
          "READ_CURRENT_CHANNEL", "READ_INPUT_DEVICE_LIST",
          "READ_RUNNING_APPS", "READ_TV_CHANNEL_LIST",
          "WRITE_NOTIFICATION_TOAST", "READ_POWER_STATE",
          "READ_INSTALLED_APPS"
        ]
      }
    }
  }
  ```

### Dual Pairing Modes
- **Mode A (`PROMPT` — 1-Tap on TV)**: Send `register` with `"pairingType": "PROMPT"`. The TV replies with `{"type":"response","payload":{"pairingType":"PROMPT","returnValue":true}}`, displays an Allow/Deny popup on screen, and—once accepted (allow a **45–50 s** timeout)—sends `{"type":"registered","payload":{"client-key":"..."}}`.
- **Mode B (`PIN` — 8-Digit Code)**:
  1. Send `register` with `"pairingType": "PIN"` and keep that **exact same WebSocket open and parked** (do not close and reconnect!).
  2. Wait for the TV's `PROMPT`/`PIN` ready response (TV displays the 8-digit PIN).
  3. On the **same parked WebSocket**, send:
     `{"id":"pin_1","type":"request","uri":"ssap://pairing/setPin","payload":{"pin":"12345678"}}`.
  4. Wait for the `registered` frame delivering `client-key`.

## 5. Zero-Polling Push Subscriptions & Core SSAP Commands

Once `registered`, attach persistent `type: "subscribe"` streams on the same WebSocket (zero polling):
- `ssap://audio/getVolume` (parse both top-level `volume`/`muted` and webOS 22+ nested `volumeStatus.volume`/`muteStatus`/`soundOutput`)
- `ssap://com.webos.applicationManager/getForegroundAppInfo` (`appId`)
- `ssap://com.webos.service.tvpower/power/getPowerState` (`state`: `Active` → on, `Screen Off` → Audio-Only/Headless, `Active Standby`/`Suspend`/`Power Off` → standby)
- `ssap://tv/getCurrentChannel`

Core control URIs:
- **Atomic Volume (`0–100`)**: `ssap://audio/setVolume` `{"volume": 24}` and `ssap://audio/setMute` `{"mute": true|false}`.
- **External Inputs**: `ssap://tv/getExternalInputList`, switch via `ssap://tv/switchInput` `{"inputId": "HDMI_1"}`. Normalize canonical app IDs as `com.webos.app.hdmi1`..`hdmi4` and `com.webos.app.livetv`.
- **Apps & Icon Proxy**: `ssap://com.webos.applicationManager/listLaunchPoints` (launch with `ssap://system.launcher/launch` `{"id": "<appId>"}`). Proxy icon URLs through the backend using the RFC-1918 self-signed TLS client so browsers do not fail on TV self-signed certs.
- **Unicode IME Keyboard**: `ssap://com.webos.service.ime/insertText` `{"text": "...", "replace": 0}`, `ssap://com.webos.service.ime/deleteCharacters` `{"count": 1}`, `ssap://com.webos.service.ime/sendEnterKey`.
- **Audio-Only Mode (Screen Off)**: `ssap://com.webos.service.tvpower/power/turnOffScreen` `{"standbyMode": "active"}` (restore via `turnOnScreen`).

## 6. Magic Remote Pointer Socket & Media/Menu Quirks

Request the secondary socket URI via `ssap://com.webos.service.networkinput/getPointerInputSocket` (`socketPath`) and connect using the same TLS connector. Send **newline-delimited text frames** terminated by `\n\n`:

```text
type:button\nname:HOME\n\n
type:move\ndx:12\ndy:-4\ndown:0\n\n
type:click\n\n
type:scroll\ndx:0\ndy:-3\n\n
```

### Real-World Button Quirks (Validated on Modern webOS)
- **Settings / Quick Menu**: Send **`MENU`** (not `QMENU`, which modern webOS `networkinput` silently ignores). If the pointer socket is unavailable, fall back to launching `com.palm.app.settings`.
- **Discrete `PAUSE` and `PLAY` (YouTube / Netflix / Disney+)**: Send **both** the pointer socket hardware button (`type:button\nname:PAUSE\n\n` or `PLAY`) **and** the SSAP media command (`ssap://media.controls/pause` or `play`). Both are strictly discrete and idempotent (`PAUSE` never unpauses; `PLAY` never pauses), ensuring compatibility across streaming apps and native/CEC players.

## 7. Active Standby `1008 Try Again Later (EWS)` Trap & WoWLAN

When a modern LG TV is turned off, it often remains in **Active Standby** where **TCP `:3001` stays open**, but the WebSocket handshake or `register` fails with **`1008 Try Again Later (EWS)`**.

- **Do NOT skip Wake-on-WLAN just because TCP `:3001` connects**: verify a real SSAP `registered` handshake before assuming the TV is awake.
- **Do NOT misclassify `1008 Try Again Later` as `WEBOS_PAIRING_REQUIRED`**: preserve it as a standby/transport error so the stored `client-key` is not discarded.
- **TV Prerequisites for Reliable Wake**:
  - Enable **Settings → General → External Devices → LG Connect Apps** (or **Connection** on webOS 4.5–6).
  - Enable **Mobile TV On → Turn on via Wi-Fi**.
  - **webOS 22–26 Fix**: Disable **Quick Start+** (*Inicio rápido+*) under **General → System → Additional Settings** if WoL magic packets fail to wake the TV from standby.

## 8. Cross-Platform Rust TLS Strategy (`Cargo.toml`)

To compile cleanly on both Windows (`x86_64-pc-windows-gnullvm` without `gcc.exe` or MSVC) and minimal Linux Docker images (without compiling `aws-lc-sys`):

```toml
[target.'cfg(windows)'.dependencies]
reqwest = { version = "0.12", default-features = false, features = ["native-tls", "json"] }
native-tls = "0.2"
tokio-tungstenite = { version = "0.29", default-features = false, features = ["connect", "handshake", "native-tls"] }

[target.'cfg(not(windows))'.dependencies]
reqwest = { version = "0.12", default-features = false, features = ["rustls-tls", "json"] }
rustls = { version = "0.23", default-features = false, features = ["ring", "std", "tls12"] }
rustls-pki-types = "1"
tokio-tungstenite = { version = "0.29", default-features = false, features = ["connect", "handshake", "rustls-tls-webpki-roots"] }
```

Use `Connector::NativeTls(...)` (with `danger_accept_invalid_certs(true)`) on Windows and `Connector::Rustls(Arc::new(...))` with a custom `ServerCertVerifier` (scoped strictly to RFC-1918 targets) on Linux.
