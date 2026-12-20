import { RokuTransport, RcaError } from './RokuTransport.js';

/**
 * WebProxyTransport — Phase 1 browser adapter talking to the local Rust axum
 * server via relative `/api/*` REST endpoints and `EventSource('/api/events')`.
 */
export class WebProxyTransport extends RokuTransport {
  constructor(baseUrl = '') {
    super();
    this.baseUrl = baseUrl.replace(/\/$/, '');
  }

  async #request(method, path, body = undefined, { timeoutMs = 0, signal = undefined } = {}) {
    const options = {
      method,
      headers: { Accept: 'application/json' },
    };

    if (body !== undefined) {
      options.headers['Content-Type'] = 'application/json';
      options.body = JSON.stringify(body);
    }

    let timeoutId = null;
    let controller = null;
    if (signal) {
      options.signal = signal;
    } else if (timeoutMs > 0 && typeof AbortController !== 'undefined') {
      controller = new AbortController();
      options.signal = controller.signal;
      timeoutId = window.setTimeout(() => controller.abort(), timeoutMs);
    }

    let response;
    try {
      response = await fetch(`${this.baseUrl}${path}`, options);
    } catch (networkErr) {
      if (networkErr?.name === 'AbortError') {
        throw new RcaError({
          code: 'REQUEST_TIMEOUT',
          layer: 'Network',
          root_cause: 'Tiempo de espera agotado esperando respuesta de la TV.',
          evidence: `${method} ${path} abortado tras ${timeoutMs || 'cancelación'} ms`,
          remediation: 'Verifica que la TV esté encendida y pulsa Aceptar en pantalla cuando aparezca el aviso.',
        }, 408);
      }
      throw new RcaError({
        code: 'PROXY_UNREACHABLE',
        layer: 'Network',
        root_cause: 'No se pudo conectar con el servidor local Roku.',
        evidence: String(networkErr?.message || networkErr),
        remediation: 'Verifica que el servidor Rust esté encendido y que estés en el mismo Wi-Fi.',
      }, 0);
    } finally {
      if (timeoutId !== null) {
        window.clearTimeout(timeoutId);
      }
    }

    const contentType = response.headers.get('content-type') || '';
    const isJson = contentType.includes('application/json');
    const data = isJson ? await response.json().catch(() => null) : null;

    if (!response.ok) {
      throw new RcaError(
        data || {
          code: `HTTP_${response.status}`,
          layer: 'Application',
          root_cause: response.statusText || 'Error en la petición',
          evidence: `${method} ${path} -> HTTP ${response.status}`,
          remediation: 'Revisa el panel de Diagnóstico RCA para más detalles.',
        },
        response.status
      );
    }

    return data;
  }

  // 1. Discovery, Multi-TV Devices & Setup
  getLanInfo() {
    return this.#request('GET', '/api/lan-info');
  }

  discover() {
    return this.#request('POST', '/api/discover', {});
  }

  getSetupStatus() {
    return this.#request('GET', '/api/setup/status');
  }

  scanSetup(manualIp = null) {
    const payload = manualIp ? { manual_ip: manualIp } : {};
    return this.#request('POST', '/api/setup/scan', payload);
  }

  saveSetup(payload) {
    return this.#request('POST', '/api/setup/save', payload);
  }

  getDevices() {
    return this.#request('GET', '/api/devices');
  }

  activateDevice(id) {
    return this.#request('POST', `/api/devices/${encodeURIComponent(id)}/activate`, {});
  }

  deleteDevice(id) {
    return this.#request('DELETE', `/api/devices/${encodeURIComponent(id)}`);
  }

  fireTvDisplayPin(ip, friendlyName = 'Control TV Hub') {
    const payload = { ip };
    if (friendlyName) payload.friendly_name = friendlyName;
    return this.#request('POST', '/api/devices/firetv/pin/display', payload);
  }

  fireTvVerifyPin(ip, pin, deviceId = null) {
    const payload = { ip, pin };
    if (deviceId) payload.device_id = deviceId;
    return this.#request('POST', '/api/devices/firetv/pin/verify', payload);
  }

  fireTvConnectAdb(ip, deviceId = null) {
    const payload = { ip };
    if (deviceId) payload.device_id = deviceId;
    return this.#request('POST', '/api/devices/firetv/adb/connect', payload);
  }

  startWebOsPairing(ip, pairingType = 'prompt', deviceId = null, { signal = undefined } = {}) {
    const payload = { ip, pairing_type: pairingType };
    if (deviceId) payload.device_id = deviceId;

    // 50s AbortController timeout for 'prompt' mode since the user has up to 45s to press Accept on the LG TV
    const timeoutMs = pairingType === 'prompt' ? 50000 : 15000;
    if (typeof AbortController === 'undefined') {
      return this.#request('POST', '/api/devices/webos/pair/start', payload, { timeoutMs });
    }

    const controller = new AbortController();
    const timer = window.setTimeout(() => controller.abort(), timeoutMs);
    const onExternalAbort = () => controller.abort();
    if (signal) {
      if (signal.aborted) {
        window.clearTimeout(timer);
        controller.abort();
      } else {
        signal.addEventListener('abort', onExternalAbort, { once: true });
      }
    }

    return this.#request('POST', '/api/devices/webos/pair/start', payload, {
      signal: controller.signal,
      timeoutMs,
    }).finally(() => {
      window.clearTimeout(timer);
      signal?.removeEventListener('abort', onExternalAbort);
    });
  }

  verifyWebOsPin(ip, pin, deviceId = null) {
    const payload = { ip, pin };
    if (deviceId) payload.device_id = deviceId;
    return this.#request('POST', '/api/devices/webos/pair/pin', payload);
  }

  startAndroidTvPair(ip, pairingPort = 6467) {
    return this.#request('POST', '/api/devices/androidtv/pair/start', {
      ip,
      pairing_port: pairingPort,
    });
  }

  verifyAndroidTvPair(ip, pin, deviceId = null) {
    const payload = { ip, pin };
    if (deviceId) payload.device_id = deviceId;
    return this.#request('POST', '/api/devices/androidtv/pair/verify', payload);
  }

  // 2. Power
  setPower(action) {
    return this.#request('POST', '/api/power', { action });
  }

  setScreenPower(action) {
    return this.#request('POST', '/api/power/screen', { action });
  }

  // 3. Remote Input & Magic Remote Pointer
  keypress(key) {
    return this.#request('POST', `/api/keypress/${encodeURIComponent(key)}`);
  }

  keydown(key) {
    return this.#request('POST', `/api/keydown/${encodeURIComponent(key)}`);
  }

  keyup(key) {
    return this.#request('POST', `/api/keyup/${encodeURIComponent(key)}`);
  }

  sendPointerEvent(evt) {
    return this.#request('POST', '/api/pointer', evt);
  }

  /**
   * Opens a low-latency WebSocket channel to `ws(s)://${location.host}/api/pointer/ws`
   * for 60Hz LG Magic Remote cursor movement, click, and wheel scroll, with automatic
   * idle auto-close, lazy reconnect, and transparent REST `POST /api/pointer` fallback.
   */
  openPointerSocket({ idleTimeoutMs = 45000, onOpen = null, onClose = null, onError = null } = {}) {
    let ws = null;
    let closedByCaller = false;
    let idleTimer = null;
    let lastConnectAttemptMs = 0;
    let moveFallbackInFlight = false;

    const resolveWsUrl = () => {
      if (this.baseUrl && /^https?:\/\//i.test(this.baseUrl)) {
        return `${this.baseUrl.replace(/^http/i, 'ws')}/api/pointer/ws`;
      }
      const proto = window.location.protocol === 'https:' ? 'wss:' : 'ws:';
      return `${proto}//${window.location.host}/api/pointer/ws`;
    };

    const clearIdleTimer = () => {
      if (idleTimer !== null) {
        window.clearTimeout(idleTimer);
        idleTimer = null;
      }
    };

    const bumpIdleTimer = () => {
      clearIdleTimer();
      if (idleTimeoutMs > 0) {
        idleTimer = window.setTimeout(() => {
          if (ws && (ws.readyState === WebSocket.OPEN || ws.readyState === WebSocket.CONNECTING)) {
            ws.close(1000, 'idle');
          }
          ws = null;
        }, idleTimeoutMs);
      }
    };

    const connect = () => {
      if (closedByCaller || typeof WebSocket === 'undefined') return null;
      if (ws && (ws.readyState === WebSocket.OPEN || ws.readyState === WebSocket.CONNECTING)) {
        return ws;
      }
      const now = Date.now();
      if (now - lastConnectAttemptMs < 1200) {
        return ws;
      }
      lastConnectAttemptMs = now;

      try {
        const socket = new WebSocket(resolveWsUrl());
        ws = socket;
        socket.onopen = () => {
          bumpIdleTimer();
          onOpen?.();
        };
        socket.onclose = () => {
          if (ws === socket) {
            ws = null;
          }
          clearIdleTimer();
          onClose?.();
        };
        socket.onerror = (err) => {
          onError?.(err);
        };
      } catch (err) {
        ws = null;
        onError?.(err);
      }
      return ws;
    };

    // Initiate initial connection on creation
    connect();

    return {
      isConnected() {
        return Boolean(ws && ws.readyState === WebSocket.OPEN);
      },
      connect,
      send: (evt) => {
        if (closedByCaller || !evt) return Promise.resolve(false);
        bumpIdleTimer();

        if (!ws || ws.readyState === WebSocket.CLOSED || ws.readyState === WebSocket.CLOSING) {
          connect();
        }

        if (ws && ws.readyState === WebSocket.OPEN) {
          try {
            ws.send(JSON.stringify(evt));
            return Promise.resolve(true);
          } catch {
            // Fall through to REST fallback
          }
        }

        // Transparent REST fallback while socket is connecting or unavailable
        if (evt.kind === 'move') {
          if (moveFallbackInFlight) return Promise.resolve(false);
          moveFallbackInFlight = true;
          return this.sendPointerEvent(evt)
            .then(() => true)
            .finally(() => {
              moveFallbackInFlight = false;
            });
        }
        return this.sendPointerEvent(evt).then(() => true);
      },
      close() {
        closedByCaller = true;
        clearIdleTimer();
        if (ws) {
          try {
            ws.close(1000, 'client_closed');
          } catch {
            // Ignore close errors
          }
          ws = null;
        }
      },
    };
  }

  sendText(text) {
    return this.#request('POST', '/api/text', { text });
  }

  globalSearch(query) {
    return this.#request('POST', '/api/search', { query });
  }

  // 4. Audio
  getAudio() {
    return this.#request('GET', '/api/audio');
  }

  volumeStep(delta) {
    return this.#request('POST', '/api/volume/step', { delta });
  }

  volumeTarget(target) {
    return this.#request('POST', '/api/volume/target', { target });
  }

  volumeMute() {
    return this.#request('POST', '/api/volume/mute', {});
  }

  // 5. Apps & Channels
  getApps() {
    return this.#request('GET', '/api/apps');
  }

  getTvChannels() {
    return this.#request('GET', '/api/tv-channels');
  }

  getIconUrl(appId) {
    return `${this.baseUrl}/api/icons/${encodeURIComponent(appId)}`;
  }

  launchApp(appId, params = undefined) {
    const body = params ? { params } : {};
    return this.#request('POST', `/api/launch/${encodeURIComponent(appId)}`, body);
  }

  sendDeeplink(url) {
    return this.#request('POST', '/api/deeplink', { url });
  }

  saveFavorites(favorites) {
    return this.#request('PUT', '/api/favorites', { favorites });
  }

  setHiddenApps(hiddenIds) {
    return this.#request('PUT', '/api/hidden-apps', { hidden: hiddenIds });
  }

  saveAppOrder(order) {
    return this.#request('PUT', '/api/apps/order', { order });
  }

  // 6. Telemetry SSE
  subscribeEvents(handlers = {}) {
    const source = new EventSource(`${this.baseUrl}/api/events`);

    const bindJsonEvent = (eventName, cb) => {
      if (typeof cb !== 'function') return;
      source.addEventListener(eventName, (ev) => {
        try {
          cb(JSON.parse(ev.data));
        } catch {
          // Ignore malformed keepalive/comment frames
        }
      });
    };

    bindJsonEvent('state', handlers.onState);
    bindJsonEvent('audio', handlers.onAudio);
    bindJsonEvent('timer', handlers.onTimer);
    bindJsonEvent('rca_alert', handlers.onRcaAlert);
    bindJsonEvent('devices', handlers.onDevices);

    source.onopen = () => {
      handlers.onOpen?.();
    };

    source.onerror = (err) => {
      handlers.onError?.(err);
    };

    return () => {
      source.close();
    };
  }

  // 7. Macros & Timers
  getMacros() {
    return this.#request('GET', '/api/macros');
  }

  saveMacro(macro) {
    return this.#request('POST', '/api/macros', macro);
  }

  resetMacros() {
    return this.#request('POST', '/api/macros/reset', {});
  }

  deleteMacro(id) {
    return this.#request('DELETE', `/api/macros/${encodeURIComponent(id)}`);
  }

  runMacro(id) {
    return this.#request('POST', `/api/macros/${encodeURIComponent(id)}/run`, {});
  }

  abortMacro() {
    return this.#request('POST', '/api/macros/abort', {});
  }

  setSleepTimer(minutes) {
    return this.#request('POST', '/api/sleep-timer', { minutes });
  }

  // 8. Diagnostics RCA
  getHealth() {
    return this.#request('GET', '/api/health');
  }

  getDiagnostics() {
    return this.#request('GET', '/api/diagnostics');
  }
}
