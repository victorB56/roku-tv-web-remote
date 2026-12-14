/**
 * Typed RCA error returned by the Rust backend on any 4xx/5xx failure.
 * Matches `{ code, layer, root_cause, evidence, remediation, correlation_id }`.
 */
export class RcaError extends Error {
  constructor(payload, status = 500) {
    const message = payload?.remediation || payload?.root_cause || `HTTP ${status}`;
    super(message);
    this.name = 'RcaError';
    this.status = status;
    this.code = payload?.code || `HTTP_${status}`;
    this.layer = payload?.layer || 'Application';
    this.root_cause = payload?.root_cause || message;
    this.evidence = payload?.evidence || '';
    this.remediation = payload?.remediation || message;
    this.correlation_id = payload?.correlation_id || '';
    this.timestamp_unix = payload?.timestamp_unix || Math.floor(Date.now() / 1000);
  }
}

/**
 * Abstract Port Contract (`RokuTransport`) decoupled from HTTP/Browser details
 * so Phase 2 (Android/Capacitor/Native) can swap in a direct ECP transport
 * without changing any UI slice.
 */
export class RokuTransport {
  // 1. Discovery, Multi-TV Devices & Setup
  async getLanInfo() { throw new Error('Not implemented: getLanInfo'); }
  async discover() { throw new Error('Not implemented: discover'); }
  async getSetupStatus() { throw new Error('Not implemented: getSetupStatus'); }
  async scanSetup(_manualIp) { throw new Error('Not implemented: scanSetup'); }
  async saveSetup(_payload) { throw new Error('Not implemented: saveSetup'); }
  async getDevices() { throw new Error('Not implemented: getDevices'); }
  async activateDevice(_id) { throw new Error('Not implemented: activateDevice'); }
  async deleteDevice(_id) { throw new Error('Not implemented: deleteDevice'); }
  async fireTvDisplayPin(_ip, _friendlyName) { throw new Error('Not implemented: fireTvDisplayPin'); }
  async fireTvVerifyPin(_ip, _pin, _deviceId) { throw new Error('Not implemented: fireTvVerifyPin'); }
  async fireTvConnectAdb(_ip, _deviceId) { throw new Error('Not implemented: fireTvConnectAdb'); }

  // 2. Power
  async setPower(_action) { throw new Error('Not implemented: setPower'); }

  // 3. Remote Input
  async keypress(_key) { throw new Error('Not implemented: keypress'); }
  async keydown(_key) { throw new Error('Not implemented: keydown'); }
  async keyup(_key) { throw new Error('Not implemented: keyup'); }
  async sendText(_text) { throw new Error('Not implemented: sendText'); }
  async globalSearch(_query) { throw new Error('Not implemented: globalSearch'); }

  // 4. Audio
  async getAudio() { throw new Error('Not implemented: getAudio'); }
  async volumeStep(_delta) { throw new Error('Not implemented: volumeStep'); }
  async volumeTarget(_target) { throw new Error('Not implemented: volumeTarget'); }
  async volumeMute() { throw new Error('Not implemented: volumeMute'); }

  // 5. Apps & Channels
  async getApps() { throw new Error('Not implemented: getApps'); }
  async getTvChannels() { throw new Error('Not implemented: getTvChannels'); }
  getIconUrl(_appId) { throw new Error('Not implemented: getIconUrl'); }
  async launchApp(_appId, _params) { throw new Error('Not implemented: launchApp'); }
  async sendDeeplink(_url) { throw new Error('Not implemented: sendDeeplink'); }
  async saveFavorites(_favorites) { throw new Error('Not implemented: saveFavorites'); }
  async setHiddenApps(_hiddenIds) { throw new Error('Not implemented: setHiddenApps'); }
  async saveAppOrder(_order) { throw new Error('Not implemented: saveAppOrder'); }

  // 6. Telemetry SSE
  subscribeEvents(_handlers) { throw new Error('Not implemented: subscribeEvents'); }

  // 7. Macros & Timers
  async getMacros() { throw new Error('Not implemented: getMacros'); }
  async saveMacro(_macro) { throw new Error('Not implemented: saveMacro'); }
  async resetMacros() { throw new Error('Not implemented: resetMacros'); }
  async deleteMacro(_id) { throw new Error('Not implemented: deleteMacro'); }
  async runMacro(_id) { throw new Error('Not implemented: runMacro'); }
  async abortMacro() { throw new Error('Not implemented: abortMacro'); }
  async setSleepTimer(_minutes) { throw new Error('Not implemented: setSleepTimer'); }

  // 8. Diagnostics RCA
  async getHealth() { throw new Error('Not implemented: getHealth'); }
  async getDiagnostics() { throw new Error('Not implemented: getDiagnostics'); }
}
