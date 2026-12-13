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

  async #request(method, path, body = undefined) {
    const options = {
      method,
      headers: { Accept: 'application/json' },
    };

    if (body !== undefined) {
      options.headers['Content-Type'] = 'application/json';
      options.body = JSON.stringify(body);
    }

    let response;
    try {
      response = await fetch(`${this.baseUrl}${path}`, options);
    } catch (networkErr) {
      throw new RcaError({
        code: 'PROXY_UNREACHABLE',
        layer: 'Network',
        root_cause: 'No se pudo conectar con el servidor local Roku.',
        evidence: String(networkErr?.message || networkErr),
        remediation: 'Verifica que el servidor Rust esté encendido y que estés en el mismo Wi-Fi.',
      }, 0);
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

  // 2. Power
  setPower(action) {
    return this.#request('POST', '/api/power', { action });
  }

  // 3. Remote Input
  keypress(key) {
    return this.#request('POST', `/api/keypress/${encodeURIComponent(key)}`);
  }

  keydown(key) {
    return this.#request('POST', `/api/keydown/${encodeURIComponent(key)}`);
  }

  keyup(key) {
    return this.#request('POST', `/api/keyup/${encodeURIComponent(key)}`);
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
