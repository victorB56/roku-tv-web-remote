# Multi-TV Web Remote Hub (`roku-web`)

Control remoto web **ultraligero, instantáneo y 100% local** para **Roku TV**, **Amazon Fire TV Stick** y **LG webOS TV** en tu red Wi-Fi, construido en **Rust (`axum 0.8` + `tokio`)** bajo **Vertical Slice Architecture (VSA)** y **RCA (*Rust Clean Architecture* + *Root Cause Analysis*)**, con interfaz **Dark OLED PWA** adaptativa (*Mobile-First* + *Cockpit* de escritorio).

---

## Características Principales

- **Hub Multi-TV (Roku TV + Amazon Fire TV Stick + LG webOS TV):**
  - Controla varias televisiones y Fire TV Sticks por habitación desde una sola app web.
  - **Tema de color adaptativo:** la interfaz cambia automáticamente a **Morado** en Roku TV, **Naranja/Ámbar** en Fire TV Stick y **Crimson/Magenta** en LG webOS TV.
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

---

## Cómo Ejecutar en Local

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

## Pruebas y Calidad

```bash
# Ejecutar suite completa de pruebas (dominio, infra y endpoints HTTP)
cargo test

# Linter estático estricto
cargo clippy --all-targets -- -D warnings
```
