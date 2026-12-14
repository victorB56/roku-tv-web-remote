---
name: roku-ecp-control
description: >-
  Implements and debugs local LAN control of Roku TVs and Roku streaming devices
  using Roku External Control Protocol (ECP :8060), SSDP multicast discovery,
  Wake-on-WLAN (WoWLAN), real 0-100% audio telemetry, UTF-8 text input, and Roku
  OS 16 HomeScreenGuard macros. Use when building, integrating, or diagnosing
  Roku TV network remotes, ECP 403 errors, WoWLAN wakeups, or picture macros.
---

# Roku TV External Control Protocol (ECP) Control

Production-validated runbook for controlling Roku TVs over a local LAN (`HTTP :8060`) without cloud accounts or external binaries.

## 1. Security & SSRF Boundary (Mandatory)

- Restrict every outbound ECP HTTP request and discovery probe strictly to **RFC-1918 private IPv4** ranges (`10.0.0.0/8`, `172.16.0.0/12`, `192.168.0.0/16`). Reject loopback, link-local, multicast, and public IPs at the domain boundary.
- Never commit real TV IPs, MAC addresses, or serial numbers; use `192.0.2.10` / `<tv-ip>` and `AA:BB:CC:DD:EE:FF` in examples and tests.

## 2. Four-Level LAN Discovery Cascade

DHCP leases change and routers occasionally drop multicast. Resolve the TV using this ordered cascade:

1. **Cached IP + Serial Validation**: `GET http://<tv-ip>:8060/query/device-info` and verify `<serial-number>` matches the stored device before trusting the IP.
2. **SSDP Multicast (`239.255.255.250:1900`)**:
   - Send `M-SEARCH * HTTP/1.1` with `MAN: "ssdp:discover"`, `MX: 2`, `ST: roku:ecp`.
   - Parse `LOCATION: http://<tv-ip>:8060/` and also extract `WAKEUP: MAC=AA:BB:CC:DD:EE:FF;Timeout=...` when present.
3. **Local ARP Table Lookup**: Probe known LAN neighbors from the OS ARP table (`ip neigh` / `arp -a`) on `:8060/query/device-info`.
4. **Bounded `/24` Port `:8060` Scan**: Concurrent TCP/HTTP sweep across the host's active `/24` subnet as a last resort when AP client isolation or IGMP snooping blocks SSDP.

## 3. Critical Permission Gate: `ecp-setting-mode` (`HTTP 403`)

Modern Roku OS defaults to restricting `POST /keypress/*` and `POST /launch/*` with **`HTTP 403 Forbidden`** even though `GET /query/device-info` returns `200 OK`.

- Inspect `<ecp-setting-mode>` in `/query/device-info`:
  - `permissive` (or `enabled`): full control works.
  - `limited` (or `disabled`): `POST /keypress/*` fails with `403`.
- **Exact TV Remediation Path**:
  - English: **Settings → System → Advanced system settings → Control by mobile apps → Network access → Permissive** (or **Enabled**).
  - Spanish: **Configuración → Sistema → Configuración avanzada del sistema → Control por aplicaciones móviles → Permisivo** (o **Habilitado**).

## 4. Discrete Power & Smart Wake (WoWLAN)

- **Never use the `Power` toggle key** (`POST /keypress/Power`); it causes desync when state is stale. Always send discrete **`PowerOn`** and **`PowerOff`** (protect `PowerOff` with an explicit confirmation prompt in UIs).
- **Smart Wake Sequence** (when `/query/device-info` is unreachable or `<power-mode>` is `DisplayOff` / `Headless`):
  1. Build a 102-byte Magic Packet (`6 × 0xFF` + `16 × MAC`).
  2. **Bind the UDP socket to the physical LAN NIC IPv4** facing the TV's subnet (probe with an unconnected/connected UDP socket to the subnet gateway) so hosts with Docker, WSL, Hyper-V, or VPN virtual adapters do not broadcast on the wrong interface.
  3. Transmit 3 bursts (60 ms apart) to both directed subnet broadcast (e.g. `192.0.2.255`) and `255.255.255.255` on **UDP ports `9` and `7`**.
  4. Poll `GET /query/device-info` until reachable, then issue `POST /keypress/PowerOn`.
  5. Note: TV must have **Fast TV Start** (*Inicio rápido del televisor*) enabled under **Settings → System → Power** for Wi-Fi wake from deep standby.

## 5. Real `0–100%` Volume & Cooperative Delta Ramp

Roku ECP has no atomic `setVolume(n)` endpoint, but Roku TVs expose exact volume telemetry:

- Read `GET http://<tv-ip>:8060/query/audio-device` (or `/query/media-player` fallback) to obtain integer `volume` (`0–100`) and boolean `muted`.
- To jump to a target volume $V_{\text{target}}$:
  - Compute $\Delta = V_{\text{target}} - V_{\text{current}}$.
  - Step with `POST /keypress/VolumeUp` or `POST /keypress/VolumeDown` spaced ~75–90 ms apart.
  - Attach a **cooperative cancellation token** so any newer volume slider move, mute press, or device switch cancels the in-flight ramp immediately.

## 6. Spanish UTF-8 Text Input, Global Search & `KeyHoldWatchdog`

- **UTF-8 Keyboard (`Lit_`)**: Send each Unicode scalar as `POST /keypress/Lit_<utf8-percent-encoded>` (e.g., `ñ` → `Lit_%C3%B1`, space → `Lit_%20`) through a **serialized FIFO queue** spaced **~70 ms** per character so rapid typing never drops or reorders characters.
- **Global Search Macro**: `PowerOn` → `Search` → wait **750 ms** → enqueue `Lit_` characters (plus optional `Select`).
- **2.5s `KeyHoldWatchdog`**: When implementing continuous D-Pad hold (`POST /keydown/<key>` on press, `POST /keyup/<key>` on release), always arm a server-side **2.5-second watchdog** that automatically sends `keyup` if the client disconnects, switches tabs, or loses touch events—preventing runaway infinite scrolling.

## 7. Roku OS 16 `HomeScreenGuard` & Calibrated `*` Macros

Pressing `Info` (`*`) inside an app or HDMI input opens Picture/Audio settings, whereas pressing `Info` (`*`) on the Roku Home screen opens channel management (risking moving or deleting apps).

- **Roku OS 16 `HomeScreenGuard`**: Inspect `GET /query/active-app` before executing any macro containing `Info`:
  - Legacy Roku OS Home: `<app>Roku</app>` with empty/missing `id`.
  - **Roku OS 16+ Home**: `<app id="562859" type="home" ui-location="home">Roku Dynamic Menu</app>`.
  - Block the macro whenever `id` is empty, `type == "home"`, `ui-location == "home"`, or name equals `"Roku"` / `"Roku Dynamic Menu"`.
- **Calibrated Roku OS 16 `*` Sidebar Timings**:
  - After `Info`: wait **850 ms** for the options sidebar to animate open.
  - After `Select`: wait **550 ms** for sub-menus.
  - Between `Up` / `Down` / `Right` / `Back` steps: wait **350 ms**.

## 8. Apps, `tvin` Normalization, ATSC Channels, Deep-Links & Icons

- **Apps & Inputs**: `GET /query/apps` returns `<app id="..." type="appl|tvin|menu">Name</app>`.
  - **NBSP Normalization**: Roku TV `tvin` labels (e.g. HDMI inputs) frequently contain non-breaking spaces (`\u00a0`). Replace `\u00a0` with standard ASCII space, collapse whitespace, and disambiguate duplicate HDMI labels using the `id` (`tvinput.hdmi1`, `tvinput.hdmi2`, etc.).
- **ATSC Digital Tuner**: Query `GET /query/tv-channels` and tune via `POST /launch/tvinput.dtv?ch=<major.minor>`.
- **Deep-Linking**: Launch content directly via `POST /launch/<app-id>?contentId=<id>&mediaType=<movie|episode|live|shortFormVideo>` (e.g., YouTube `837`, Netflix `12`, Prime Video `13`, Disney+ `291097`, Spotify `22297`).
- **Icon Caching**: Fetch `GET /query/icon/<app-id>`, inspect `Content-Type` (`image/webp` or `image/png`), and cache locally on disk keyed by device + app ID to avoid hammering the TV on every UI load.

## 9. Quick Verification (`curl`)

Replace `192.0.2.10` with your RFC-1918 `<tv-ip>`:

```bash
# 1. Verify reachability, serial, power-mode, and ecp-setting-mode
curl -sS http://192.0.2.10:8060/query/device-info

# 2. Verify active app (check Roku OS 16 type="home" / ui-location="home")
curl -sS http://192.0.2.10:8060/query/active-app

# 3. Verify real 0-100% audio telemetry
curl -sS http://192.0.2.10:8060/query/audio-device

# 4. Verify permissive ECP control (expects HTTP 200; HTTP 403 = limited mode)
curl -i -X POST http://192.0.2.10:8060/keypress/VolumeUp
```
