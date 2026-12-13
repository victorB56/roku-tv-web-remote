/**
 * Reactive State Store fed by SSE (`/api/events`) and optimistic UI updates.
 */
export class Store {
  #state;
  #listeners = new Set();

  constructor() {
    this.#state = {
      sseConnected: false,
      tv: {
        online: false,
        power_mode: 'Unknown',
        ecp_mode: 'permissive',
        tv_ip: '',
        tv_name: '40" Hisense Roku TV',
        tv_location: 'Cuarto de estar',
        active_app: null,
        active_channel: null,
        rtt_ms: null,
      },
      audio: {
        volume: 20,
        muted: false,
        available: false,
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
    this.#state = {
      ...this.#state,
      tv: { ...this.#state.tv, ...partial },
    };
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
