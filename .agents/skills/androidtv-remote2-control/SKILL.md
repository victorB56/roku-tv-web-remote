---
name: androidtv-remote2-control
description: Implements and debugs local LAN control of Android TV, Google TV, and operator Android TV set-top boxes (e.g., Izzi TV, Chromecast with Google TV, Xiaomi Mi Box, Sony/TCL/Hisense Android TV) using Android TV Remote Protocol v2 (mTLS + Protobuf on :6466 control and :6467 pairing with 6-character hex PIN) and Google Cast Eureka discovery (:8008) without requiring ADB or Developer Mode.
---

# Android TV / Google TV Remote Protocol v2 Control Skill

Use this skill whenever building, integrating, or troubleshooting local Wi-Fi network remote control for Android TV, Google TV, or operator Android TV set-top boxes (no ADB, no Developer Mode, no cloud account required).

---

## 1. Protocol Architecture & Ports

| Port | Transport | Purpose |
| :--- | :--- | :--- |
| **`6467/TCP`** | **mTLS (Client + Server X.509)** + varint-framed Protobuf (`PairingMessage`) | One-time pairing using a 6-character hexadecimal code displayed on the TV screen. |
| **`6466/TCP`** | **mTLS (Same Client X.509)** + varint-framed Protobuf (`RemoteMessage`) | Persistent two-way control channel: keypresses, channels, volume push, foreground app push, power state, and deep-link app launching. |
| **`8008/TCP`** | Plain HTTP (`GET /setup/eureka_info?options=detail`) | Read-only Google Cast metadata (device name, `cast_build_revision`) for reliable discovery and health probing. |
| **`8009/TCP`** | TLS (Google Cast / DIAL) | Shared with Fire TV DIAL — **never** use `:8009` alone to distinguish Fire TV from Android TV. |
| **`9/UDP`** | Wake-on-LAN Magic Packet | Optional wake from deep sleep when MAC is known via ARP. |

---

## 2. Discovery Priority Rule (Critical Pitfall)

Android TV / Chromecast Built-in devices listen on **both `:6466` and `:8009`**.
- **ALWAYS** probe Android TV (`TCP :6466` + `GET http://<ip>:8008/setup/eureka_info`) **BEFORE** classifying a host as Amazon Fire TV via `:8009` DIAL!
- Exclude confirmed Android TV IPs from Fire TV fallback port scans (`:8009`).
- For mDNS discovery (on Android / Linux), browse `_androidtvremote2._tcp.local.`. For cross-platform LAN/Docker environments where mDNS multicast may be blocked, a fast `/24` TCP port scan on `:6466` (350 ms timeout) + `:8008/setup/eureka_info` works 100% reliably.

---

## 3. Wire Framing & mTLS Identity

1. **Framing:** Every Protobuf message on `:6467` and `:6466` is prefixed by a **base-128 unsigned varint** length.
2. **Persistent Client Identity:**
   - Generate a persistent **RSA-2048** private key (PKCS#8 DER) and self-signed **X.509 v3** certificate (DER, `sha256WithRSAEncryption`) stored outside Git (e.g., `data/androidtv_cert.der` & `data/androidtv_key.der` or Android `KeyStore`).
   - Present this client certificate on **both** `:6467` (pairing) and `:6466` (control).
   - Accept the TV's self-signed server certificate **strictly for RFC-1918 private LAN IPs** (`10.0.0.0/8`, `172.16.0.0/12`, `192.168.0.0/16`).
3. **Cross-Platform Rust TLS (Zero C-Compiler / OpenSSL-Sys):**
   - **Linux (`#[cfg(not(windows))]`):** `tokio-rustls` + `rustls` (`ring` provider) + custom `ServerCertVerifier` accepting LAN certs + `.with_client_auth_cert(chain, key)`.
   - **Windows `gnullvm` (`#[cfg(windows)]`):** `tokio-native-tls` + `native-tls::Identity::from_pkcs12` built in pure Rust with `p12::PFX::new(&cert_der, &key_pkcs8_der, ...)` + `danger_accept_invalid_certs(true)`.

---

## 4. Pairing Flow (`:6467`) & SHA-256 Secret Verification

1. Connect mTLS to `<ip>:6467` and capture the server's peer certificate DER.
2. Extract unsigned big-endian RSA `(modulus, exponent)` from both the client cert and server cert (strip any leading `0x00` ASN.1 sign byte!).
3. Exchange `PairingMessage` (`protocol_version = 2`, `status = 200`):
   - Client → `PairingRequest` (`field 10`: `service_name`, `client_name`) → Server replies `PairingRequestAck` (`field 11`).
   - Client → `PairingOption` (`field 20`: `input_encodings = [{ type: 3 (HEX), symbol_length: 6 }]`, `preferred_role = 1 (INPUT)`) → Server replies `PairingOption` (`field 20`).
   - Client → `PairingConfiguration` (`field 30`: `encoding = { type: 3, symbol_length: 6 }`, `client_role = 1`) → Server replies `PairingConfigurationAck` (`field 31`).
   - **Keep the `:6467` mTLS socket open** (TTL ~120s) — the 6-character hex PIN is now displayed on the TV screen.
4. When the user enters the 6-char hex PIN (e.g. `A4F29C` → 3 bytes `[b0, b1, b2]`):
   ```text
   digest = SHA256(client_mod || client_exp || server_mod || server_exp || [b1, b2])
   ```
   - **Verify locally:** `digest[0] == b0` (instant invalid-PIN feedback without closing the session prematurely).
   - Send `PairingSecret` (`field 40`: `secret = digest[0..32]`) → Server replies `PairingSecretAck` (`field 41`, `status = 200`).

---

## 5. Control Session (`:6466`) — Strict Handshake & Split I/O

> [!WARNING]
> **Common Bug ("buttons do nothing" with no error):** Sending `RemoteSetActive` before reading the server's `RemoteSetActive`, or running a non-cancel-safe TLS `read_exact` inside `tokio::select!`, causes Android TV to silently discard injected keys or drop the TLS stream.

### Required Handshake Sequence
1. Connect mTLS to `<ip>:6466` with the paired client certificate.
2. **Read** server's `RemoteConfigure` (`field 1`) → **Write** client `RemoteConfigure` (`field 1`: `code1 = 622`, `RemoteDeviceInfo`).
3. **Read** server's `RemoteSetActive` (`field 2`) → **Write** client `RemoteSetActive` (`field 2`: `active = 622`).
4. **Split the TLS stream** (`tokio::io::split(stream)` in Rust, or separate `InputStream` / `OutputStream` coroutines in Kotlin):
   - **Reader task:** continuously reads framed `RemoteMessage`s, forwards `RemotePingRequest` (`field 8`) → `RemotePingResponse` (`field 9`) to the writer channel, and updates live state.
   - **Writer task:** drains outgoing commands (`RemoteKeyInject`, `RemoteAppLinkLaunchRequest`, `RemotePingResponse`) sequentially.
   - Remove the session handle on EOF/error so the next command transparently reconnects.

### Verified `remotemessage.proto` Field Numbers
- `field 1`: `RemoteConfigure` (`code1 = 1`, `device_info = 2`)
- `field 2`: `RemoteSetActive` (`active = 1`)
- `field 3`: `RemoteError`
- `field 8`: `RemotePingRequest` (`val1 = 1`) → reply with `field 9`: `RemotePingResponse` (`val1 = 1`)
- `field 10`: `RemoteKeyInject` (`key_code = 1`, `direction = 2` where `1 = START_LONG`, `2 = END_LONG`, `3 = SHORT`)
- `field 20`: `RemoteImeKeyInject` → `app_info` (`field 1`) → **`label = 10`, `app_package = 12`** (live foreground app!)
- `field 40`: `RemoteStart` (`started = 1`, bool power state)
- `field 50`: `RemoteSetVolumeLevel` → **`volume_max = 6`, `volume_level = 7`, `volume_muted = 8`** (note: fields 1–5 are metadata/model; do NOT read volume from 3–5!)
- `field 90`: `RemoteAppLinkLaunchRequest` (`app_link = 1`, e.g. `https://www.youtube.com`, `https://www.netflix.com/title`)

### Essential Android `KeyEvent` KeyCodes (TV & Set-Top Boxes)
- Navigation: `HOME = 3`, `BACK = 4`, `DPAD_UP = 19`, `DPAD_DOWN = 20`, `DPAD_LEFT = 21`, `DPAD_RIGHT = 22`, `DPAD_CENTER = 23`, `MENU = 82`, `SEARCH = 84`
- Media: `MEDIA_PLAY_PAUSE = 85`, `MEDIA_REWIND = 89`, `MEDIA_FAST_FORWARD = 90`, `MEDIA_PLAY = 126`, `MEDIA_PAUSE = 127`
- Audio & Power: `VOLUME_UP = 24`, `VOLUME_DOWN = 25`, `VOLUME_MUTE = 164`, `POWER = 26`, `WAKEUP = 224`
- Live TV / Operator Boxes (e.g. Izzi TV): `CHANNEL_UP = 166`, `CHANNEL_DOWN = 167`, `GUIDE = 172`, `TV_INPUT = 178`, Digits **`0`–`9` = `7`–`16`**, `DEL = 67`, `ENTER = 66`
