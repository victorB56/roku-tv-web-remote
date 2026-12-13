import { haptic, showToast } from '../../shared/store.js';

const HOLD_THRESHOLD_MS = 260;
const SWIPE_THRESHOLD_PX = 38;

/**
 * Remote Input slice:
 * - Circular D-Pad with tap (`keypress`) and long-press (`keydown` + `keyup` paired with 2.5s backend watchdog)
 * - Swipe Trackpad surface (swipe Up/Down/Left/Right, tap for OK)
 * - Quick nav & media transport buttons (`[data-key]`)
 * - PC keyboard shortcuts when not typing in an input or modal
 */
export function initRemoteFeature({ transport, store, onRcaError }) {
  const infoBtn = document.getElementById('btn-remote-info');
  const infoIcon = document.getElementById('btn-remote-info-icon');
  const infoLabel = document.getElementById('btn-remote-info-label');

  const syncCapabilities = () => {
    const caps = store.getState().tv.capabilities || {};
    const isPictureInfo = caps.supports_picture_info_macros !== false;
    if (infoIcon) infoIcon.textContent = isPictureInfo ? '✱' : '☰';
    if (infoLabel) infoLabel.textContent = isPictureInfo ? 'Info' : 'Menú';
    if (infoBtn) {
      infoBtn.setAttribute('aria-label', isPictureInfo ? 'Opciones asterisco' : 'Menú de opciones');
    }
  };

  store.subscribe((_, slice) => {
    if (slice === 'tv') syncCapabilities();
  });
  syncCapabilities();

  const sendKey = async (key) => {
    haptic(10);
    if (store.getState().recorder.active) {
      store.recordKey(key);
    }
    try {
      await transport.keypress(key);
    } catch (err) {
      onRcaError(err);
    }
  };

  // 1. All single-press [data-key] buttons across the UI (quick nav, OK, media, keyboard Backspace/Enter)
  document.querySelectorAll('[data-key]').forEach((btn) => {
    btn.addEventListener('click', () => {
      const key = btn.getAttribute('data-key');
      if (key) sendKey(key);
    });
  });

  // 2. D-Pad directional buttons with tap vs. hold (keydown / keyup)
  document.querySelectorAll('[data-hold-key]').forEach((btn) => {
    const key = btn.getAttribute('data-hold-key');
    if (!key) return;

    let holdTimer = null;
    let isHolding = false;
    let activePointerId = null;

    const release = async (wasCanceled = false) => {
      if (holdTimer !== null) {
        window.clearTimeout(holdTimer);
        holdTimer = null;
      }
      btn.classList.remove('is-pressed');

      if (isHolding) {
        isHolding = false;
        try {
          await transport.keyup(key);
        } catch (err) {
          onRcaError(err);
        }
      } else if (!wasCanceled && activePointerId !== null) {
        await sendKey(key);
      }
      activePointerId = null;
    };

    btn.addEventListener('pointerdown', (event) => {
      if (event.button !== 0 && event.pointerType === 'mouse') return;
      event.preventDefault();
      activePointerId = event.pointerId;
      btn.setPointerCapture?.(event.pointerId);
      btn.classList.add('is-pressed');
      haptic(10);

      holdTimer = window.setTimeout(async () => {
        holdTimer = null;
        isHolding = true;
        try {
          await transport.keydown(key);
        } catch (err) {
          isHolding = false;
          onRcaError(err);
        }
      }, HOLD_THRESHOLD_MS);
    });

    btn.addEventListener('pointerup', () => release(false));
    btn.addEventListener('pointercancel', () => release(true));
    btn.addEventListener('lostpointercapture', () => {
      if (isHolding) release(true);
    });

    // Keyboard activation (Enter/Space on focused button)
    btn.addEventListener('keydown', (event) => {
      if (event.key === 'Enter' || event.key === ' ') {
        event.preventDefault();
        sendKey(key);
      }
    });
  });

  // 3. Mode Toggle: D-Pad <-> Trackpad
  const btnDpad = document.getElementById('btn-mode-dpad');
  const btnTrackpad = document.getElementById('btn-mode-trackpad');
  const dpadView = document.getElementById('dpad-view');
  const trackpadView = document.getElementById('trackpad-view');

  const setPadMode = (mode) => {
    const isTrackpad = mode === 'trackpad';
    dpadView.hidden = isTrackpad;
    trackpadView.hidden = !isTrackpad;
    btnDpad.classList.toggle('is-active', !isTrackpad);
    btnDpad.setAttribute('aria-pressed', String(!isTrackpad));
    btnTrackpad.classList.toggle('is-active', isTrackpad);
    btnTrackpad.setAttribute('aria-pressed', String(isTrackpad));
  };

  btnDpad?.addEventListener('click', () => setPadMode('dpad'));
  btnTrackpad?.addEventListener('click', () => setPadMode('trackpad'));

  // 4. Trackpad Swipe Gestures
  const surface = document.getElementById('trackpad-surface');
  const feedback = document.getElementById('trackpad-feedback');

  if (surface && feedback) {
    let startX = 0;
    let startY = 0;
    let moved = false;
    let tracking = false;
    let resetFeedbackTimer = null;

    const flashFeedback = (text) => {
      feedback.textContent = text;
      window.clearTimeout(resetFeedbackTimer);
      resetFeedbackTimer = window.setTimeout(() => {
        feedback.textContent = 'Desliza ↑ ↓ ← → · Toca para OK';
      }, 900);
    };

    surface.addEventListener('pointerdown', (event) => {
      event.preventDefault();
      tracking = true;
      moved = false;
      startX = event.clientX;
      startY = event.clientY;
      surface.classList.add('is-active');
      surface.setPointerCapture?.(event.pointerId);
    });

    surface.addEventListener('pointermove', (event) => {
      if (!tracking) return;
      const dx = event.clientX - startX;
      const dy = event.clientY - startY;

      if (Math.abs(dx) < SWIPE_THRESHOLD_PX && Math.abs(dy) < SWIPE_THRESHOLD_PX) {
        return;
      }

      moved = true;
      startX = event.clientX;
      startY = event.clientY;

      if (Math.abs(dx) > Math.abs(dy)) {
        const key = dx > 0 ? 'Right' : 'Left';
        flashFeedback(dx > 0 ? '▶ Derecha' : '◀ Izquierda');
        sendKey(key);
      } else {
        const key = dy > 0 ? 'Down' : 'Up';
        flashFeedback(dy > 0 ? '▼ Abajo' : '▲ Arriba');
        sendKey(key);
      }
    });

    const endTrack = (wasCanceled) => {
      if (!tracking) return;
      tracking = false;
      surface.classList.remove('is-active');
      if (!wasCanceled && !moved) {
        flashFeedback('● OK');
        sendKey('Select');
      }
    };

    surface.addEventListener('pointerup', () => endTrack(false));
    surface.addEventListener('pointercancel', () => endTrack(true));
  }

  // 5. PC Keyboard Shortcuts (active when no input/modal is focused)
  window.addEventListener('keydown', (event) => {
    if (event.ctrlKey || event.metaKey || event.altKey) return;
    const tag = document.activeElement?.tagName;
    if (tag === 'INPUT' || tag === 'TEXTAREA' || tag === 'SELECT') return;
    if (document.querySelector('dialog[open]')) return;

    const map = {
      ArrowUp: 'Up',
      ArrowDown: 'Down',
      ArrowLeft: 'Left',
      ArrowRight: 'Right',
      Enter: 'Select',
      Backspace: 'Back',
      Escape: 'Back',
      ' ': 'Play',
      '*': 'Info',
      i: 'Info',
      I: 'Info',
    };

    if (map[event.key]) {
      event.preventDefault();
      sendKey(map[event.key]);
      return;
    }

    if (event.key === 'm' || event.key === 'M') {
      event.preventDefault();
      if (store.getState().recorder.active) store.recordKey('VolumeMute');
      transport.volumeMute().then((res) => {
        if (res) store.patchAudio({ muted: res.muted, volume: res.volume ?? store.getState().audio.volume });
      }).catch(onRcaError);
    } else if (event.key === '+' || event.key === '=') {
      event.preventDefault();
      if (store.getState().recorder.active) store.recordKey('VolumeUp');
      transport.volumeStep(1).catch(onRcaError);
    } else if (event.key === '-') {
      event.preventDefault();
      if (store.getState().recorder.active) store.recordKey('VolumeDown');
      transport.volumeStep(-1).catch(onRcaError);
    } else if (event.key === 'h' || event.key === 'H') {
      event.preventDefault();
      sendKey('Home');
      showToast('Inicio');
    }
  });
}
