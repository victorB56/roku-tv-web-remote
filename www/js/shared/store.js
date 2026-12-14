/**
 * Safe default capabilities (Roku TV ECP) used before the first SSE `state` arrives.
 */
export const DEFAULT_ROKU_CAPABILITIES = Object.freeze({
  supports_wake_on_wlan: true,
  supports_hdmi_cec_power: false,
  volume_mode: 'absolute_0_to_100',
  supports_hdmi_inputs: true,
  supports_atsc_channels: true,
  supports_picture_info_macros: true,
  supports_key_hold: true,
  supports_global_search: true,
  supports_deep_links: true,
  requires_pairing_pin: false,
  supports_adb_telemetry: false,
  supports_pointer_cursor: false,
  supports_screen_off_audio: false,
  supports_push_telemetry: false,
});

/**
 * Normalizes backend `volume_mode` across serde snake_case variants
 * (`absolute_0_to_100` / `absolute0_to100`, `relative_steps_only`, `unsupported_ir_only`).
 */
export function normalizeVolumeMode(mode) {
  const m = String(mode || '').toLowerCase();
  if (m === 'relative_steps_only' || m === 'relative_cec_bt') return 'relative_steps_only';
  if (m === 'unsupported_ir_only' || m === 'ir_only') return 'unsupported_ir_only';
  return 'absolute_0_to_100';
}

/**
 * Reactive State Store fed by SSE (`/api/events`) and optimistic UI updates.
 */
export class Store {
  #state;
  #listeners = new Set();

  constructor() {
    this.#state = {
      sseConnected: false,
      devices: [],
      active_device_id: null,
      tv: {
        online: false,
        power_mode: 'Unknown',
        ecp_mode: 'permissive',
        tv_ip: '',
        tv_name: '40" Hisense Roku TV',
        tv_location: 'Cuarto de estar',
        device_kind: 'roku_ecp',
        capabilities: { ...DEFAULT_ROKU_CAPABILITIES },
        active_app: null,
        active_channel: null,
        rtt_ms: null,
      },
      audio: {
        volume: 20,
        muted: false,
        available: false,
        mode: 'absolute',
      },
      timer: {
        active: false,
        remaining_secs: 0,
        minutes: 0,
        ends_at_unix: null,
      },
      catalog: {
        inputs: [],
        apps: [],
        favorites: [],
        hidden: [],
        app_order: [],
        channels: [],
        loaded: false,
      },
      macros: {
        items: [],
        running_macro_id: null,
        loaded: false,
      },
      diagnostics: null,
      activeRcaAlert: null,
      uninstallGuide: null,
      recorder: {
        active: false,
        targetMacro: null,
        steps: [],
      },
    };
  }

  getState() {
    return this.#state;
  }

  subscribe(listener) {
    this.#listeners.add(listener);
    return () => this.#listeners.delete(listener);
  }

  #emit(changedSlice) {
    for (const listener of this.#listeners) {
      listener(this.#state, changedSlice);
    }
  }

  setSseConnected(connected) {
    if (this.#state.sseConnected === connected) return;
    this.#state = { ...this.#state, sseConnected: connected };
    this.#emit('sse');
  }

  patchTv(partial) {
    if (!partial) return;
    const nextTv = { ...this.#state.tv, ...partial };
    if (partial.capabilities && typeof partial.capabilities === 'object') {
      nextTv.capabilities = {
        ...DEFAULT_ROKU_CAPABILITIES,
        ...partial.capabilities,
      };
    }
    const nextActiveId =
      partial.active_device_id !== undefined
        ? partial.active_device_id
        : this.#state.active_device_id;

    this.#state = {
      ...this.#state,
      active_device_id: nextActiveId,
      tv: nextTv,
    };
    this.#emit('tv');
  }

  setDevices(devicesOrPayload, explicitActiveId = undefined) {
    let devices = this.#state.devices;
    let activeId = this.#state.active_device_id;

    if (Array.isArray(devicesOrPayload)) {
      devices = devicesOrPayload;
      if (explicitActiveId !== undefined) {
        activeId = explicitActiveId;
      }
    } else if (devicesOrPayload && typeof devicesOrPayload === 'object') {
      if (Array.isArray(devicesOrPayload.devices)) {
        devices = devicesOrPayload.devices;
      }
      if (devicesOrPayload.active_device_id !== undefined) {
        activeId = devicesOrPayload.active_device_id;
      }
    }

    const activeDevice = devices.find((d) => d.id === activeId) || devices[0] || null;
    let nextTv = this.#state.tv;
    if (activeDevice) {
      nextTv = {
        ...nextTv,
        tv_ip: activeDevice.ip || nextTv.tv_ip,
        tv_name: activeDevice.friendly_name || nextTv.tv_name,
        tv_location: activeDevice.room || nextTv.tv_location,
        device_kind: activeDevice.kind || nextTv.device_kind,
        capabilities: activeDevice.capabilities
          ? { ...DEFAULT_ROKU_CAPABILITIES, ...activeDevice.capabilities }
          : nextTv.capabilities,
      };
    }

    this.#state = {
      ...this.#state,
      devices,
      active_device_id: activeId ?? activeDevice?.id ?? null,
      tv: nextTv,
    };
    this.#emit('devices');
    this.#emit('tv');
  }

  patchAudio(partial) {
    this.#state = {
      ...this.#state,
      audio: { ...this.#state.audio, ...partial },
    };
    this.#emit('audio');
  }

  setTimer(timer) {
    this.#state = {
      ...this.#state,
      timer: {
        active: Boolean(timer?.active),
        remaining_secs: Number(timer?.remaining_secs || 0),
        minutes: Number(timer?.minutes || 0),
        ends_at_unix: timer?.ends_at_unix ?? null,
      },
    };
    this.#emit('timer');
  }

  patchCatalog(partial) {
    this.#state = {
      ...this.#state,
      catalog: { ...this.#state.catalog, ...partial },
    };
    this.#emit('catalog');
  }

  patchMacros(partial) {
    this.#state = {
      ...this.#state,
      macros: { ...this.#state.macros, ...partial },
    };
    this.#emit('macros');
  }

  setDiagnostics(diag) {
    this.#state = { ...this.#state, diagnostics: diag };
    this.#emit('diagnostics');
  }

  setRcaAlert(alert) {
    this.#state = { ...this.#state, activeRcaAlert: alert };
    this.#emit('rca_alert');
  }

  setUninstallGuide(guide) {
    this.#state = { ...this.#state, uninstallGuide: guide };
    this.#emit('uninstall_guide');
  }

  startRecording(targetMacro = null) {
    this.#state = {
      ...this.#state,
      recorder: {
        active: true,
        targetMacro,
        steps: [],
      },
    };
    this.#emit('recorder');
  }

  recordKey(key) {
    const rec = this.#state.recorder;
    if (!rec.active || !key) return;

    const delay_ms = key === 'Info' ? 850 : key === 'Select' ? 550 : 350;
    const steps = rec.steps.map((s) => ({ ...s }));
    const last = steps[steps.length - 1];

    if (last && last.key === key && last.delay_ms === delay_ms) {
      last.repeat = Math.min(20, (last.repeat || 1) + 1);
    } else {
      steps.push({ key, delay_ms, repeat: 1 });
    }

    this.#state = {
      ...this.#state,
      recorder: { ...rec, steps },
    };
    this.#emit('recorder');
  }

  undoRecordedKey() {
    const rec = this.#state.recorder;
    if (!rec.active || !rec.steps.length) return;

    const steps = rec.steps.map((s) => ({ ...s }));
    const last = steps[steps.length - 1];
    if ((last.repeat || 1) > 1) {
      last.repeat -= 1;
    } else {
      steps.pop();
    }

    this.#state = {
      ...this.#state,
      recorder: { ...rec, steps },
    };
    this.#emit('recorder');
  }

  stopRecording() {
    const snapshot = {
      targetMacro: this.#state.recorder.targetMacro,
      steps: this.#state.recorder.steps.map((s) => ({ ...s })),
    };
    this.#state = {
      ...this.#state,
      recorder: {
        active: false,
        targetMacro: null,
        steps: [],
      },
    };
    this.#emit('recorder');
    return snapshot;
  }
}

/**
 * Lightweight haptic pulse on supported mobile browsers.
 */
export function haptic(ms = 12) {
  if (typeof navigator !== 'undefined' && typeof navigator.vibrate === 'function') {
    navigator.vibrate(ms);
  }
}

/**
 * Ephemeral toast helper.
 */
export function showToast(message, { error = false, durationMs = 2600 } = {}) {
  const region = document.getElementById('toast-region');
  if (!region) return;

  const toast = document.createElement('div');
  toast.className = error ? 'toast toast--error' : 'toast';
  toast.textContent = message;
  region.appendChild(toast);

  window.setTimeout(() => {
    toast.remove();
  }, durationMs);
}

/**
 * Format seconds as MM:SS or H:MM:SS for the sleep timer.
 */
export function formatCountdown(totalSeconds) {
  const secs = Math.max(0, Math.floor(totalSeconds));
  const h = Math.floor(secs / 3600);
  const m = Math.floor((secs % 3600) / 60);
  const s = secs % 60;
  const pad = (n) => String(n).padStart(2, '0');
  return h > 0 ? `${h}:${pad(m)}:${pad(s)}` : `${pad(m)}:${pad(s)}`;
}

/**
 * Formats `tv.active_channel` cleanly whether it is a string/number (Roku)
 * or an object `{ number, name, id }` (LG webOS SSE state).
 */
export function formatActiveChannel(ch) {
  if (!ch) return '';
  if (typeof ch === 'string' || typeof ch === 'number') {
    return String(ch).trim();
  }
  if (typeof ch === 'object') {
    const num = ch.number != null ? String(ch.number).trim() : '';
    const name = ch.name != null ? String(ch.name).trim() : '';
    if (num && name) return `${num} ${name}`;
    return num || name || (ch.id != null ? String(ch.id).trim() : '');
  }
  return '';
}

/**
 * Sorts an app list respecting custom per-TV `app_order` (Fase 7.1).
 * - If `appOrder.length > 0`: apps in `appOrder` appear first in that exact order,
 *   followed by any newly installed/unlisted apps sorted A-Z ('es', tie-break by id).
 * - If `appOrder.length === 0`: favorites first, then A-Z ('es').
 */
export function sortAppsCatalog(apps, { favorites = [], appOrder = [] } = {}) {
  const list = Array.isArray(apps) ? [...apps] : [];
  const orderList = Array.isArray(appOrder) ? appOrder : [];

  if (orderList.length > 0) {
    const orderMap = new Map();
    orderList.forEach((id, idx) => {
      if (!orderMap.has(id)) orderMap.set(id, idx);
    });
    return list.sort((a, b) => {
      const aPos = orderMap.has(a.id) ? orderMap.get(a.id) : Number.MAX_SAFE_INTEGER;
      const bPos = orderMap.has(b.id) ? orderMap.get(b.id) : Number.MAX_SAFE_INTEGER;
      if (aPos !== bPos) return aPos - bPos;
      const cmp = String(a.name || '').localeCompare(String(b.name || ''), 'es');
      if (cmp !== 0) return cmp;
      return String(a.id || '').localeCompare(String(b.id || ''));
    });
  }

  const favSet = new Set(favorites || []);
  return list.sort((a, b) => {
    const aFav = favSet.has(a.id) || a.favorite ? 1 : 0;
    const bFav = favSet.has(b.id) || b.favorite ? 1 : 0;
    if (aFav !== bFav) return bFav - aFav;
    return String(a.name || '').localeCompare(String(b.name || ''), 'es');
  });
}
