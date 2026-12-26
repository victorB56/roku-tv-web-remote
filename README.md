# Multi-TV Remote Hub (`roku-web` + App Android Nativa)

Control remoto **ultraligero, instantáneo y 100% local** para **Roku TV**, **Amazon Fire TV Stick**, **LG webOS TV** y **Android TV / Google TV** (incluyendo cajas de operador como Izzi TV, Chromecast con Google TV, Xiaomi Mi Box, Sony/TCL/Hisense Android TV) en tu red Wi-Fi.

Incluye **dos implementaciones independientes**:
1. **Hub Web 24/7 (`src/` + `www/`):** servidor **Rust (`axum 0.8` + `tokio`)** bajo **Vertical Slice Architecture (VSA)** y **RCA** con interfaz **Dark OLED PWA** instalable y despliegue Docker.
2. **App Android 100% Nativa Autónoma (`android/`):** aplicación **Kotlin + Jetpack Compose + Material 3** para **Android 12 en adelante (`minSdk = 31`, `targetSdk = 35`)** que controla tus TVs **directamente por Wi-Fi sin necesitar servidor Linux**.

---

## Características Principales

- **Hub Multi-TV (Roku TV + Amazon Fire TV Stick + LG webOS TV + Android TV / Google TV):**
  - Controla varias televisiones, sticks y decodificadores Android TV por habitación desde una sola interfaz.
  - **Tema de color adaptativo:** la interfaz cambia automáticamente a **Morado** en Roku TV, **Naranja/Ámbar** en Fire TV Stick, **Crimson/Magenta** en LG webOS TV y **Verde Esmeralda** en Android TV / Google TV.
  - **Soporte Nativo Android TV / Google TV (`Remote Protocol v2 mTLS :6466 / :6467`):** sin necesidad de activar ADB ni Modo Desarrollador; vinculación segura con código hexadecimal de 6 caracteres (validado por SHA-256), telemetría push de volumen y app activa, navegación D-Pad, **Canales de TV (`Canal − / Guía / Canal +`)** y **Teclado Numérico `0–9`** directo.
  - **Barra de cambio rápido en 1 toque:** alterna entre habitaciones (`Recámara · Roku`, `Sala · Fire TV`, `LG webOS`, `＋ TV`) al instante sin abrir menús.
- **Asistente de Configuración Inicial en 3 Pasos (`＋ TV` / `⚙`):**
  - **Paso 1 (`Elegir TV`):** escaneo automático de tu Wi-Fi (**SSDP `:1900` + ARP + ECP `:8060` + DIAL `:8009` + SSAP `:3001`/`:3000`**) con tarjetas listas para tocar; la IP manual queda oculta en un desplegable.
  - **Paso 2 (`Habitación` y Vinculación):** 6 botones grandes de habitación (*Sala*, *Recámara*, *Cuarto de estar*, *Recámara principal*, *Comedor*, *Estudio*) o nombre libre. En **Fire TV Stick**, el PIN de 4 dígitos se muestra y verifica al 4.º dígito; en **LG webOS**, vincula en 1 toque aceptando en pantalla (`PROMPT`) o con PIN de 8 dígitos y auto-resuelve la MAC por ARP.
  - **Paso 3 (`¡Listo!`):** confirmación directa con acceso a **`＋ Agregar otra TV`** o **`🎮 Ir a mi control`**.
- **Soporte Nativo LG webOS TV (`SSAP WSS :3001` / `WS :3000` + Magic Remote):**
  - Adaptador WebSocket puro en Rust (`tokio-tungstenite`) sin firmas heredadas bloqueadas, suscripciones push 0-polling (`getVolume`, `getForegroundAppInfo`, `getPowerState`, `getCurrentChannel`), salto atómico de volumen `0–100%`, entradas HDMI, canales Live TV, proxy de íconos locales (`/api/icons/webos_*`), teclado IME Unicode, botones discretos **`▶` / `⏸`**, modo **`🌙 Solo Audio`** (`turnOffScreen`) y **Trackpad Dual con Cursor Air-Mouse Magic Remote a 60 Hz (`/api/pointer/ws`)**.
- **Soporte Nativo Fire TV Stick (`Lightning :8009/:8080` + ADB Puro en Rust `:5555`):**
  - Descubrimiento DIAL (`:8009`), vinculación segura por PIN en pantalla (`HTTPS :8080`), lista de apps con íconos locales (`appsV2` / `tvIconArt`), navegación D-Pad, búsqueda y teclado.
  - **ADB opcional 100% en Rust (`TCP :5555` con llave RSA-2048 local):** sin instalar `adb` externo; permite telemetría en vivo y control de volumen en barras de sonido HDMI-CEC o bocinas Bluetooth.
- **Dictado por Voz Local (Web Speech API):**
  - Usa el micrófono del navegador en español para dictar búsquedas y enviarlas directo a Roku TV o Fire TV sin depender de APIs en la nube.
- **Encendido y Apagado Discreto (*Smart Wake* WoWLAN):**
  - Nunca usa `Power` toggle: envía `PowerOn` y `PowerOff` discretos (con diálogo de confirmación anti-accidentes).
  - Despierta la TV desde reposo profundo enviando ráfagas **Magic Packet UDP (`:9` y `:7`)** a la MAC Wi-Fi y sondeando `/query/device-info`.
- **Navegación Dual (D-Pad + Trackpad Gestual) y Watchdog `2.5 s`:**
  - D-Pad táctil con desplazamiento continuo al mantener presionado protegido por **KeyHoldWatchdog** (corta automáticamente si el navegador pierde conexión).
  - Trackpad gestual (*swipe*, toque = `OK`, doble toque = `Atrás`) y atajos de teclado físico en PC (`Flechas`, `Enter`, `Esc`/`Backspace`, `H`, `I`/`*`, `M`, `+`/`-`, `/`).
- **Volumen Real `0–100%` (`/query/audio-device`):**
  - Muestra el porcentaje exacto y estado `muted` en tiempo real mediante **Server-Sent Events (SSE)** y permite saltar a un volumen objetivo calculando $\Delta = V_{\text{obj}} - V_{\text{act}}$.
- **Entradas HDMI/TV, Canales ATSC, Apps y *Deep-Linking*:**
  - Normaliza nombres de entradas `tvin` (elimina `\u00a0` y desambigua puertos HDMI), muestra guía rápida para sintonizador digital **ATSC** (`tvinput.dtv`), cachea iconos locales (`WebP`/`PNG`), soporta **Favoritos (`★`)**, **Ocultar/Mostrar apps** y **Asistente "Eliminar en TV"**.
  - Lanzador **Enviar Enlace a la TV** para URLs de YouTube, Netflix, Prime Video, Disney+ y Spotify.
- **Teclado UTF-8 (`Lit_`) y Búsqueda Global:**
  - Soporte completo para español (`ñ`, tildes, `¿¡`) mediante cola FIFO (`70 ms`/carácter) y macro de búsqueda global (`PowerOn → Search → 750 ms → Lit_`).
- **Macros de Brillo / Imagen (`*`), Grabadora en Vivo y *Sleep Timer*:**
  - Macros calibrables para menús `*` protegidas por **HomeScreenGuard** (bloquea `Info (*)` si la TV está en *Roku Home* para no mover ni borrar canales).
  - Modo **`⏺ Grabar con control`** para grabar secuencias directamente usando el D-Pad o teclado de la app, más *Sleep Timer* corriendo en el servidor Tokio.
- **Reordenamiento Visual de Aplicaciones por TV (`PUT /api/apps/order`):**
  - Reordena tus apps por televisor con **`⇅ Ordenar`** usando *Drag & Drop* en escritorio o botones táctiles grandes **`←` / `→`** en móvil, sincronizado en `data/devices.json` para toda la LAN (con **`↺ Orden A–Z`** para restablecer) y respetado automáticamente en Modo Fácil.
- **Eliminación Segura de TVs y Macros (`🗑 Eliminar` + `↺ Restaurar`):**
  - Elimina cualquier televisor vinculado (desde el selector de dispositivos o el asistente de configuración) y cualquier macro (personalizada o predefinida) siempre protegido por diálogo de confirmación explícito, manteniendo **`↺ Restaurar`** (`POST /api/macros/reset`) para recuperar las macros de fábrica en 1 toque.
- **Modo Fácil para Personas de la 3.ª Edad (`👵 Modo Fácil`):**
  - Interfaz dedicada de alto contraste **WCAG AAA** con botones gigantes (`≥ 64–76 px`), tipografía legible (`≥ 18–22 px`), selector de habitaciones, encendido/apagado con confirmación, volumen, canales, D-Pad extra grande, Top 4–6 apps y cero jerga técnica.
  - Se guarda **por navegador en `localStorage` (`roku_easy_mode`)** con salida protegida por confirmación, para que el teléfono de un adulto mayor abra siempre en Modo Fácil sin afectar el control completo en otros dispositivos.
- **Diagnóstico de Causa Raíz (RCA) en Vivo:**
  - Errores tipados `{ code, layer, root_cause, evidence, remediation }` para diagnosticar `HTTP 403` (*ECP Limited*), cambios de IP por DHCP, aislamiento multicast SSDP o reposo profundo WoWLAN.

---

## Arquitectura (Vertical Slice + RCA)

```mermaid
flowchart TB
    UI["Frontend www/ (HTML5 + CSS3 + ES2022 Modules · PWA)"] -->|"REST /api/* + SSE /api/events"| VSA
    subgraph VSA["8 Vertical Slices en src/features/ (axum 0.8)"]
        S1["discovery (Setup, Cascada 4 niveles, QR)"]
        S2["power (Smart Wake WoWLAN + PowerOff)"]
        S3["remote_input (D-Pad, Watchdog 2.5s, Lit_)"]
        S4["audio (Telemetría 0-100% y Delta)"]
        S5["apps_channels (Apps, HDMI, ATSC, Iconos, DeepLink)"]
        S6["telemetry_sse (Poller 0-req-idle + Diffs SSE)"]
        S7["macros_timers (Macros *, Guarda Home, SleepTimer)"]
        S8["diagnostics_rca (Healthcheck + Bitácora RCA)"]
    end
    subgraph Core["Núcleo RCA en src/shared/"]
        Ports["Ports (Traits async: EcpGateway, LanDiscoveryPort, WolPort, StoragePort, DiagnosticsPort)"]
        Domain["Domain puro (RFC-1918 Guard, RemoteKey, VolumePlan, HomeScreenGuard, RootCauseCode)"]
        Infra["Infra (Roku ECP + Fire TV Lightning/ADB + LG webOS SSAP puro Rust, SSDP/DIAL/WoL, FileStorage)"]
        Ports --> Domain
        Infra -.-> Ports
    end
    VSA --> Ports
```

### Estructura del Proyecto

```text
├── Cargo.toml                 # Dependencias puras Rust y perfil release optimizado
├── .env.example               # Plantilla de variables de entorno (opcional)
├── src/
│   ├── main.rs                # Arranque CLI (--healthcheck), hidratación local, servidor HTTP
│   ├── app_state.rs           # Estado compartido Arc<AppState> y tokens de cancelación
│   ├── shared/
│   │   ├── domain/            # Lógica pura de dominio y taxonomía RCA
│   │   ├── ports/             # Traits desacoplados
│   │   └── infra/             # Adaptadores Roku ECP, Fire TV Lightning/ADB, LG webOS SSAP, SSDP/ARP, WoL y RCA
│   └── features/              # 8 rebanadas verticales autónomas (axum 0.8)
├── .agents/skills/            # 4 Skills Antigravity reutilizables y sanitizadas (Roku, Fire TV, LG webOS, Android TV)
├── android/                   # App Android 100% Nativa Autónoma (Kotlin + Jetpack Compose + Material 3, API 31–35)
└── www/                       # Frontend Vanilla ES2022 Modules + PWA (manifest + sw.js + PNG icons)
```

---

## Requisitos en tus Dispositivos

### Roku TV
Para que el control completo (incluyendo volumen y teclas remotas) funcione sin `HTTP 403`:

1. En tu Roku TV ve a **Configuración → Sistema → Configuración avanzada del sistema → Control por aplicaciones móviles**.
2. Selecciona **Permisivo** (o *Habilitado*).
3. *(Opcional para Wake-on-WLAN)* En **Sistema → Energía → Inicio rápido del televisor**, actívalo si deseas encenderla por red desde reposo.

### Amazon Fire TV Stick
1. Asegúrate de estar en la misma red Wi-Fi (el emparejamiento usa el PIN de 4 dígitos en pantalla, sin cuentas ni APIs externas).
2. **Consejo de encendido:** conecta el Fire TV Stick al **enchufe de pared** (no al USB de la TV) para poder despertarlo por red.
3. *(Opcional — solo si quieres volumen por Bluetooth/HDMI-CEC o telemetría ADB)*: activa **Configuración → Mi Fire TV → Opciones para desarrolladores → Depuración ADB** y acepta la huella RSA en pantalla la primera vez.

### LG webOS TV
1. Verifica que **LG Connect Apps** esté encendido (`Configuración → General → Dispositivos externos → LG Connect Apps`, o en `Conexión` en webOS 4.5–6).
2. *(Para encender la TV desde la app cuando esté apagada)*: activa **Encendido de TV con móvil → Encender mediante Wi-Fi** (y si usas webOS 22–26 y no despierta, desactiva **Inicio rápido+** en `General → Sistema → Ajustes adicionales`).
3. En la primera vinculación, pulsa **Aceptar** en el aviso de tu TV LG (o elige modo **PIN de 8 dígitos**); el servidor guarda el `client-key` y resuelve la MAC automáticamente.

### Android TV / Google TV (y cajas de operador)
1. Asegúrate de que el dispositivo esté encendido en la misma red Wi-Fi (no requiere activar Depuración ADB ni Modo Desarrollador).
2. La app utiliza el **Android TV Remote Protocol v2** oficial (`:6467` emparejamiento / `:6466` control por mTLS + Protobuf) y descubrimiento por `:6466` + Google Cast `:8008`.
3. En la primera vinculación, captura el **código hexadecimal de 6 caracteres (`0–9`, `A–F`)** que aparece en la pantalla de tu TV; el certificado cliente RSA-2048 se guarda localmente en el dispositivo.

---

## App Android 100% Nativa Autónoma (`android/`)

La carpeta [`android/`](android/) contiene una aplicación nativa de Android (**Kotlin 2.0 + Jetpack Compose + Material 3 Dark OLED**) compatible con **Android 12 en adelante (`minSdk = 31`, `targetSdk = 35`)**.

### ¿Cómo funciona?
- **100% Autónoma (Cero Servidor):** el teléfono se comunica directamente por Wi-Fi local con tus dispositivos sin pasar por la nube ni requerir el servidor Rust/Docker encendido. Funciona en cualquier casa o red Wi-Fi.
- **Descubrimiento y Despertado LAN:** adquiere `WifiManager.MulticastLock` para descubrimiento **SSDP** (Roku, LG webOS, DIAL Fire TV) y sondeo paralelo de puertos privados **RFC-1918** (`:6466`/`:8008` priorizado antes de `:8009`, `:8060`, `:3001`, `:8080`), además de enviar paquetes **Wake-on-LAN UDP** directamente desde el celular.
- **Almacenamiento 100% Local Cifrado:** las TVs vinculadas, llaves de emparejamiento (`client-key`, `clientToken`, certificado mTLS RSA-2048 cifrado con **AndroidKeyStore AES-256-GCM**), orden de apps, favoritas, temas y preferencias de Modo Fácil se guardan únicamente en el teléfono (**Jetpack DataStore** + almacenamiento privado con `allowBackup="false"`).
- **Seguridad de Red:** toda conexión local valida estrictamente que la IP destino pertenezca a rangos privados **RFC-1918** (`10.0.0.0/8`, `172.16.0.0/12`, `192.168.0.0/16`), sin enviar telemetría a servicios externos.

### Pantallas y Funciones Nativas
- **Asistente de Primer Inicio (4 pasos):** bienvenida, escaneo radar Wi-Fi, selección o nombre editable de habitación (`✎`), vinculación guiada según la marca (1 toque en Roku, Aviso/PIN 8 dígitos en LG, PIN 4 dígitos en Fire TV, código hex 6 caracteres en Android TV) y elección de modo inicial.
- **Control Principal y Temas / Personalización:** selector rápido de TV mediante **Material 3 Bottom Sheet**, hoja **Tema y Personalización** con **8 temas** (*Auto por marca*, *OLED Puro*, *Cyber Violet*, *Emerald Matrix*, *Crimson Pulse*, *Ocean Cyan*, *Amber Gold* y *Modo Claro / Daylight*), interruptor negro puro OLED, intensidad háptica, escala de botones, modo inicial (D-Pad/Trackpad) e **intercepción configurable de botones físicos laterales de volumen (`onKeyDown`)**, D-Pad + Trackpad Magic Remote, **Canales de TV (`Canal − / Guía / Canal +`)** y **Teclado Numérico `0–9`**.
- **Apps y Entradas (Launcher 3 columnas):** selector único de **Entrada de Video** (`Bottom Sheet` HDMI / TV en Vivo / AV), buscador en vivo, filtro **★ Favoritas** y modo **`✎ Ordenar`** con intercambio táctil (*Tap-to-Swap*).
- **Modo Fácil (Diseño de Control Remoto Físico):** chasis táctil esculpido con LED de estado, botón Power SVG, acceso directo **`🔢 123 · Canal`** (Bottom Sheet gigante `0–9`), rueda D-Pad, palancas verticales **VOL** y **CANAL**, y personalizador de accesos rápidos (`2 / 4 / 6 / Todas`).
- **Voz y Teclado Nativo:** dictado en español con `SpeechRecognizer` nativo de Android + entrada UTF-8.
- **Widget de Escritorio 4×2 (Jetpack Glance, Android 12+) + Quick Settings Tile:** alterna de TV directo en el widget, enciende/apaga con WoL, ajusta volumen/silencio y abre **Netflix / YouTube / Guía o HDMI 1** sin abrir la app.

### Instalar el APK firmado (Release v1.1.0 con R8)
Descarga la versión más reciente del **APK Release firmado y optimizado con R8 (~5.1 MB)** desde **[GitHub Releases (`releases/latest`)](https://github.com/victorB56/roku-tv-web-remote/releases/latest)** directamente en tu teléfono (Android 12+), o instálalo por USB con `adb`:

```bash
adb install -r MultiTV-Remote-v1.1.0-release.apk
```

### Compilar desde el código fuente
Requiere **JDK 17** y **Android SDK API 35**:

```bash
cd android
./gradlew testDebugUnitTest assembleRelease
# APK Release firmado generado en: android/app/build/outputs/apk/release/app-release.apk
```

---

## Cómo Ejecutar el Hub Web en Local

### 1. Requisitos
- **Rust (`1.80+`)** con `cargo`.
  - *Nota en Windows GNU:* si usas el target `x86_64-pc-windows-gnullvm` con linker autocontenido (`rust-lld`), no necesitas instalar Visual Studio C++ Build Tools.

### 2. Clonar y compilar

```bash
git clone https://github.com/victorB56/roku-tv-web-remote.git
cd roku-tv-web-remote

# Opcional: copiar variables de entorno (si no, el Setup Inicial te guía en el navegador)
cp .env.example .env

# Compilar y ejecutar
cargo run --release
```

En Windows con `x86_64-pc-windows-gnullvm`:

```powershell
cargo run --target x86_64-pc-windows-gnullvm
```

### 3. Abrir en el navegador
- **En la misma PC:** `http://127.0.0.1:8090` (instalable como PWA desde Chrome/Edge).
- **Desde celulares en tu Wi-Fi:** abre la URL LAN mostrada en consola (o escanea el botón **QR** en la esquina superior derecha).

> **Seguridad de Red:** El servidor valida estrictamente que toda IP destino pertenezca a rangos privados **RFC-1918** (`10.0.0.0/8`, `172.16.0.0/12`, `192.168.0.0/16`). Todos los datos locales de tus dispositivos (`data/devices.json`, tokens PIN, llaves RSA ADB, iconos y macros) permanecen excluidos de Git mediante `.gitignore`.

---

## Despliegue 24/7 con Docker

Para ejecutar la aplicación de forma permanente en un servidor Linux de tu red local (con `network_mode: host` para descubrimiento **SSDP**, **Wake-on-WLAN** y acceso directo por LAN):

### En el servidor Linux
```bash
docker compose up -d --build
```
- Persiste la configuración (`device.json`, `macros.json`, `hidden_apps.json` e iconos) en `./data:/app/data`.
- Incluye `HEALTHCHECK` nativo (`roku-web --healthcheck`) y reinicio automático (`unless-stopped`).

### Despliegue remoto desde Windows (PowerShell + SSH)
1. Copia `.env.deploy.example` a `.env.deploy` y ajusta `DEPLOY_HOST` y `DEPLOY_DIR` (sin contraseñas; usa llave SSH pública).
2. Ejecuta:
```powershell
.\scripts\deploy.ps1
```
El script empaqueta el proyecto excluyendo `target/`, `data/` y `.env*`, lo transfiere por SSH preservando los datos remotos, reconstruye el contenedor y valida `/api/health`.

---

## Skills Reutilizables de Antigravity (`.agents/skills/`)

Este repositorio incluye **4 skills independientes y 100% sanitizadas** (sin IPs reales, MACs, seriales ni tokens) descubiertas automáticamente por Antigravity para reutilizar todo el conocimiento de protocolos Multi-TV en otros proyectos:

- **`.agents/skills/roku-ecp-control/SKILL.md`** — Cascada de descubrimiento LAN de 4 niveles (`:8060` + SSDP + ARP + `/24`), `ecp-setting-mode` (`HTTP 403`), energía discreta + WoWLAN UDP `:9`/`:7`, volumen real `0–100%` con delta cancelable, teclado UTF-8 `Lit_`, `KeyHoldWatchdog` `2.5 s`, `HomeScreenGuard` Roku OS 16 y `tvin`/ATSC/deep-links.
- **`.agents/skills/firetv-lightning-adb-control/SKILL.md`** — Descubrimiento y wake DIAL (`:8009`), filtrado de dispositivos no-Amazon, Lightning `HTTPS :8080` con PIN de 4 dígitos y cuerpo vacío estricto (`Content-Length: 0`), íconos `appsV2` (`tvIconArt` en Fire OS 7), ADB puro en Rust (`:5555` RSA-2048 mincrypt) y consideraciones de hardware/Vega OS.
- **`.agents/skills/lg-webos-ssap-control/SKILL.md`** — Descubrimiento SSDP + auto-MAC por ARP, `WSS :3001` obligatorio con auto-sanación frente a resets `:3000` (`10054`), manifiesto sin firmas heredadas para firmware 2024–2026 (`PROMPT` y `PIN` de 8 dígitos), suscripciones push 0-polling, Magic Remote pointer socket (`MENU`, `PAUSE`/`PLAY` dual), Active Standby `1008` y estrategia TLS multiplataforma en Rust.
- **`.agents/skills/androidtv-remote2-control/SKILL.md`** — Android TV Remote Protocol v2 (`:6467` mTLS + código hex 6 caracteres con verificación SHA-256; `:6466` handshake estricto `RemoteConfigure → RemoteSetActive`, streams lectura/escritura separados, ping/pong automático, campos Protobuf verificados `6/7/8` y `10/12`, prioridad de descubrimiento `:6466`/`:8008` sobre `:8009`, y mapeo de canales/dígitos `0–9`).

---

## Pruebas y Calidad

```bash
# Ejecutar suite completa de pruebas (dominio, infra y endpoints HTTP)
cargo test

# Linter estático estricto
cargo clippy --all-targets -- -D warnings
```
