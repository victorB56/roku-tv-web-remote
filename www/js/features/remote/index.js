import { haptic, showToast } from '../../shared/store.js';

const HOLD_THRESHOLD_MS = 260;
const SWIPE_THRESHOLD_PX = 38;
const MAGIC_TAP_MAX_TRAVEL_PX = 10;
const MAGIC_TAP_MAX_MS = 280;
const MAGIC_SCROLL_STEP_PX = 20;

/**
 * Remote Input slice:
 * - Circular D-Pad with tap (`keypress`) and long-press (`keydown` + `keyup` paired with 2.5s backend watchdog)
 * - Dual Trackpad surface:
 *   * `Cursor Magic` (LG webOS 60Hz Air-Mouse via `/api/pointer/ws` + REST fallback, tap=click, wheel/2-finger=scroll)
 *   * `Gestos D-Pad` (swipe Up/Down/Left/Right, tap for OK)
 * - OLED Audio-Only Screen Off (`#btn-screen-off` -> `POST /api/power/screen`)
 * - Quick nav & media transport buttons (`[data-key]`)
 * - PC keyboard shortcuts when not typing in an input or modal
 */
export function initRemoteFeature({ transport, store, onRcaError }) {
  const infoBtn = document.getElementById('btn-remote-info');
  const infoIcon = document.getElementById('btn-remote-info-icon');
  const infoLabel = document.getElementById('btn-remote-info-label');

  const btnScreenOff = document.getElementById('btn-screen-off');
  const btnScreenOffIcon = document.getElementById('btn-screen-off-icon');
  const btnScreenOffLabel = document.getElementById('btn-screen-off-label');

  const btnDpad = document.getElementById('btn-mode-dpad');
  const btnTrackpad = document.getElementById('btn-mode-trackpad');
  const dpadView = document.getElementById('dpad-view');
  const trackpadView = document.getElementById('trackpad-view');

  const submodeBar = document.getElementById('trackpad-submode-bar');
  const btnSubMagic = document.getElementById('btn-trackpad-magic');
  const btnSubDpad = document.getElementById('btn-trackpad-dpad');
  const magicStrip = document.getElementById('trackpad-magic-strip');
  const btnMagicClick = document.getElementById('btn-magic-click');
  const btnMagicScrollUp = document.getElementById('btn-magic-scroll-up');
  const btnMagicScrollDown = document.getElementById('btn-magic-scroll-down');
  const surface = document.getElementById('trackpad-surface');
  const feedback = document.getElementById('trackpad-feedback');
  const trackpadHelperText = document.getElementById('trackpad-helper-text');

  let padMode = 'dpad'; // 'dpad' | 'trackpad'
  let trackpadSubmode = 'magic'; // 'magic' | 'dpad'
  let lastPointerCapable = false;
  let lastActiveDeviceId = null;
  let pointerSocket = null;

  const closePointerSocket = () => {
    if (pointerSocket) {
      pointerSocket.close();
      pointerSocket = null;
    }
  };

  const ensurePointerSocket = () => {
    if (!pointerSocket) {
      pointerSocket = transport.openPointerSocket();
    }
    return pointerSocket;
  };

  const isMagicSubmodeActive = () => {
    const caps = store.getState().tv.capabilities || {};
    return Boolean(caps.supports_pointer_cursor) && trackpadSubmode === 'magic';
  };

  const defaultTrackpadHint = () =>
    isMagicSubmodeActive()
      ? 'Mueve el cursor Magic · Toca = Clic · 2 dedos = Scroll'
      : 'Desliza ↑ ↓ ← → · Toca para OK';

  const syncTrackpadUi = () => {
    const caps = store.getState().tv.capabilities || {};
    const supportsPointer = Boolean(caps.supports_pointer_cursor);
    const magicActive = supportsPointer && trackpadSubmode === 'magic';

    if (submodeBar) submodeBar.hidden = !supportsPointer;
    if (btnSubMagic) {
      btnSubMagic.classList.toggle('is-active', trackpadSubmode === 'magic');
      btnSubMagic.setAttribute('aria-pressed', String(trackpadSubmode === 'magic'));
    }
    if (btnSubDpad) {
      btnSubDpad.classList.toggle('is-active', trackpadSubmode === 'dpad');
      btnSubDpad.setAttribute('aria-pressed', String(trackpadSubmode === 'dpad'));
    }
    if (magicStrip) magicStrip.hidden = !magicActive;
    if (surface) {
      surface.dataset.submode = magicActive ? 'magic' : 'dpad';
      surface.setAttribute(
        'aria-label',
        magicActive
          ? 'Trackpad Magic Remote: desliza para mover el cursor, toca para clic, 2 dedos o rueda para scroll'
          : 'Superficie táctil: desliza para navegar, toca para OK'
      );
    }
    if (feedback) {
      feedback.textContent = defaultTrackpadHint();
    }
    if (trackpadHelperText) {
      trackpadHelperText.textContent = magicActive
        ? 'Rueda del ratón o 2 dedos para Scroll · En PC también funcionan Flechas, Enter y M.'
        : 'En PC también puedes usar Flechas, Enter, Backspace, Espacio y M.';
    }

    if (padMode === 'trackpad' && magicActive) {
      ensurePointerSocket();
    } else {
      closePointerSocket();
    }
  };

  const syncCapabilities = () => {
    const state = store.getState();
    const caps = state.tv.capabilities || {};
    const isPictureInfo = caps.supports_picture_info_macros !== false;
    const isWebOs = state.tv.device_kind === 'lg_webos';

    if (infoIcon) infoIcon.textContent = isPictureInfo ? '✱' : '☰';
    if (infoLabel) infoLabel.textContent = isPictureInfo ? 'Info' : isWebOs ? 'Q.Menu' : 'Menú';
    if (infoBtn) {
      infoBtn.setAttribute(
        'aria-label',
        isPictureInfo ? 'Opciones asterisco' : isWebOs ? 'Menú rápido Q.Menu' : 'Menú de opciones'
      );
    }

    // OLED Audio-Only Screen Off button (`supports_screen_off_audio`)
    const supportsScreenOff = Boolean(caps.supports_screen_off_audio);
    if (btnScreenOff) {
      btnScreenOff.hidden = !supportsScreenOff;
      if (supportsScreenOff) {
        const isScreenOff = state.tv.power_mode === 'Headless';
        btnScreenOff.setAttribute('aria-pressed', String(isScreenOff));
        if (btnScreenOffIcon) btnScreenOffIcon.textContent = isScreenOff ? '☀️' : '🌙';
        if (btnScreenOffLabel) {
          btnScreenOffLabel.textContent = isScreenOff ? 'Encender pantalla' : 'Solo Audio';
        }
      }
    }

    // Reset pointer socket if active device changed, and default to `Cursor Magic` on LG webOS
    const supportsPointer = Boolean(caps.supports_pointer_cursor);
    if (state.active_device_id !== lastActiveDeviceId) {
      closePointerSocket();
      lastActiveDeviceId = state.active_device_id;
      if (supportsPointer) {
        trackpadSubmode = 'magic';
      }
    } else if (supportsPointer && !lastPointerCapable) {
      trackpadSubmode = 'magic';
    }
    lastPointerCapable = supportsPointer;

    syncTrackpadUi();
  };

  store.subscribe((_, slice) => {
    if (slice === 'tv' || slice === 'devices') syncCapabilities();
  });
  syncCapabilities();

  // Audio-Only Screen Off (`POST /api/power/screen`)
  btnScreenOff?.addEventListener('click', async () => {
    haptic(14);
    const isCurrentlyHeadless = store.getState().tv.power_mode === 'Headless';
    const nextAction = isCurrentlyHeadless ? 'on' : 'off';
    try {
      const res = await transport.setScreenPower(nextAction);
      if (nextAction === 'off') {
        store.patchTv({ power_mode: res?.power_mode || 'Headless' });
        showToast('Pantalla apagada (modo Solo Audio) — toca cualquier botón para encenderla');
      } else {
        store.patchTv({ power_mode: res?.power_mode || 'PowerOn' });
        showToast('Pantalla encendida');
      }
    } catch (err) {
      onRcaError(err);
    }
  });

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

  const sendPointer = (evt) => {
    const sock = ensurePointerSocket();
    sock.send(evt).catch((err) => {
      if (evt.kind !== 'move') {
        onRcaError(err);
      }
    });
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

  // 3. Mode Toggle: D-Pad <-> Trackpad (+ Magic / D-Pad Sub-Mode)
  const setPadMode = (mode) => {
    padMode = mode === 'trackpad' ? 'trackpad' : 'dpad';
    const isTrackpad = padMode === 'trackpad';
    if (dpadView) dpadView.hidden = isTrackpad;
    if (trackpadView) trackpadView.hidden = !isTrackpad;
    btnDpad?.classList.toggle('is-active', !isTrackpad);
    btnDpad?.setAttribute('aria-pressed', String(!isTrackpad));
    btnTrackpad?.classList.toggle('is-active', isTrackpad);
    btnTrackpad?.setAttribute('aria-pressed', String(isTrackpad));
    syncTrackpadUi();
  };

  btnDpad?.addEventListener('click', () => setPadMode('dpad'));
  btnTrackpad?.addEventListener('click', () => setPadMode('trackpad'));

  btnSubMagic?.addEventListener('click', () => {
    haptic(8);
    trackpadSubmode = 'magic';
    syncTrackpadUi();
  });

  btnSubDpad?.addEventListener('click', () => {
    haptic(8);
    trackpadSubmode = 'dpad';
    syncTrackpadUi();
  });

  // 4. Dual Trackpad Surface: 60Hz Magic Remote Cursor + 2-Finger/Wheel Scroll + D-Pad Swipe Gestures
  let resetFeedbackTimer = null;
  const flashFeedback = (text) => {
    if (!feedback) return;
    feedback.textContent = text;
    window.clearTimeout(resetFeedbackTimer);
    resetFeedbackTimer = window.setTimeout(() => {
      feedback.textContent = defaultTrackpadHint();
    }, 900);
  };

  // Dedicated 1-Thumb Mobile Helper Strip (`🖱 Clic`, `🎡 Scroll ↑ / ↓`)
  btnMagicClick?.addEventListener('click', () => {
    haptic(10);
    flashFeedback('🖱 Clic');
    sendPointer({ kind: 'click' });
  });

  btnMagicScrollUp?.addEventListener('click', () => {
    haptic(8);
    flashFeedback('🎡 Scroll ↑');
    sendPointer({ kind: 'scroll', dx: 0, dy: 2 });
  });

  btnMagicScrollDown?.addEventListener('click', () => {
    haptic(8);
    flashFeedback('🎡 Scroll ↓');
    sendPointer({ kind: 'scroll', dx: 0, dy: -2 });
  });

  if (surface && feedback) {
    // Classic D-Pad Swipe state
    let dpadStartX = 0;
    let dpadStartY = 0;
    let dpadMoved = false;
    let dpadTracking = false;

    // Magic Remote 60Hz Cursor + Multi-Touch Scroll state
    const activePointers = new Map();
    let tapCandidate = false;
    let gestureStartMs = 0;
    let totalTravelPx = 0;
    let scrollAccumY = 0;
    let pendingDx = 0;
    let pendingDy = 0;
    let rafId = null;

    const flushPointerMove = () => {
      rafId = null;
      const dx = Math.max(-127, Math.min(127, Math.trunc(pendingDx)));
      const dy = Math.max(-127, Math.min(127, Math.trunc(pendingDy)));
      pendingDx -= dx;
      pendingDy -= dy;

      if (dx !== 0 || dy !== 0) {
        sendPointer({ kind: 'move', dx, dy, down: false });
      }

      if (Math.abs(pendingDx) >= 1 || Math.abs(pendingDy) >= 1) {
        rafId = window.requestAnimationFrame(flushPointerMove);
      }
    };

    const scheduleMoveFlush = () => {
      if (rafId === null) {
        rafId = window.requestAnimationFrame(flushPointerMove);
      }
    };

    surface.addEventListener('pointerdown', (event) => {
      if (event.button !== 0 && event.pointerType === 'mouse') return;
      event.preventDefault();
      surface.classList.add('is-active');
      surface.setPointerCapture?.(event.pointerId);

      if (!isMagicSubmodeActive()) {
        dpadTracking = true;
        dpadMoved = false;
        dpadStartX = event.clientX;
        dpadStartY = event.clientY;
        return;
      }

      ensurePointerSocket();
      activePointers.set(event.pointerId, {
        x: event.clientX,
        y: event.clientY,
      });

      if (activePointers.size === 1) {
        tapCandidate = true;
        gestureStartMs = performance.now();
        totalTravelPx = 0;
        scrollAccumY = 0;
      } else {
        // 2+ fingers -> enter vertical scroll gesture; cancel tap & pending air-mouse delta
        tapCandidate = false;
        pendingDx = 0;
        pendingDy = 0;
      }
    });

    surface.addEventListener('pointermove', (event) => {
      if (!isMagicSubmodeActive()) {
        if (!dpadTracking) return;
        const dx = event.clientX - dpadStartX;
        const dy = event.clientY - dpadStartY;

        if (Math.abs(dx) < SWIPE_THRESHOLD_PX && Math.abs(dy) < SWIPE_THRESHOLD_PX) {
          return;
        }

        dpadMoved = true;
        dpadStartX = event.clientX;
        dpadStartY = event.clientY;

        if (Math.abs(dx) > Math.abs(dy)) {
          const key = dx > 0 ? 'Right' : 'Left';
          flashFeedback(dx > 0 ? '▶ Derecha' : '◀ Izquierda');
          sendKey(key);
        } else {
          const key = dy > 0 ? 'Down' : 'Up';
          flashFeedback(dy > 0 ? '▼ Abajo' : '▲ Arriba');
          sendKey(key);
        }
        return;
      }

      const pt = activePointers.get(event.pointerId);
      if (!pt) return;

      const rawDx = event.clientX - pt.x;
      const rawDy = event.clientY - pt.y;
      pt.x = event.clientX;
      pt.y = event.clientY;

      const stepDist = Math.hypot(rawDx, rawDy);
      if (stepDist === 0) return;

      totalTravelPx += stepDist;
      if (totalTravelPx > MAGIC_TAP_MAX_TRAVEL_PX) {
        tapCandidate = false;
      }

      // 2-finger vertical touch drag -> Magic Remote wheel scroll
      if (activePointers.size >= 2) {
        scrollAccumY += rawDy / activePointers.size;
        if (Math.abs(scrollAccumY) >= MAGIC_SCROLL_STEP_PX) {
          const notches = Math.max(-6, Math.min(6, Math.trunc(scrollAccumY / MAGIC_SCROLL_STEP_PX)));
          scrollAccumY -= notches * MAGIC_SCROLL_STEP_PX;
          if (notches !== 0) {
            flashFeedback(notches < 0 ? '🎡 Scroll ↓' : '🎡 Scroll ↑');
            sendPointer({ kind: 'scroll', dx: 0, dy: notches });
          }
        }
        return;
      }

      // 1-finger Magic Remote Air-Mouse with ergonomic acceleration (`gain * speed^1.25`)
      const accelGain = Math.min(3.6, 1.15 * Math.pow(Math.max(stepDist, 0.5), 0.25));
      pendingDx += rawDx * accelGain;
      pendingDy += rawDy * accelGain;
      scheduleMoveFlush();
    });

    const endPointer = (event, wasCanceled) => {
      if (!isMagicSubmodeActive()) {
        if (!dpadTracking) return;
        dpadTracking = false;
        surface.classList.remove('is-active');
        if (!wasCanceled && !dpadMoved) {
          flashFeedback('● OK');
          sendKey('Select');
        }
        return;
      }

      activePointers.delete(event.pointerId);
      if (activePointers.size === 0) {
        surface.classList.remove('is-active');
        const elapsed = performance.now() - gestureStartMs;
        if (
          !wasCanceled &&
          tapCandidate &&
          totalTravelPx <= MAGIC_TAP_MAX_TRAVEL_PX &&
          elapsed <= MAGIC_TAP_MAX_MS
        ) {
          haptic(10);
          flashFeedback('🖱 Clic');
          sendPointer({ kind: 'click' });
        }
        tapCandidate = false;
        scrollAccumY = 0;
      }
    };

    surface.addEventListener('pointerup', (event) => endPointer(event, false));
    surface.addEventListener('pointercancel', (event) => endPointer(event, true));

    // Mouse wheel / PC two-finger scroll over trackpad surface
    surface.addEventListener(
      'wheel',
      (event) => {
        if (!isMagicSubmodeActive()) return;
        event.preventDefault();
        const normY = event.deltaMode === 1 ? event.deltaY * 32 : event.deltaY;
        if (Math.abs(normY) < 2) return;
        const mag = Math.max(1, Math.min(6, Math.round(Math.abs(normY) / 48)));
        const dy = normY > 0 ? -mag : mag;
        flashFeedback(dy < 0 ? '🎡 Scroll ↓' : '🎡 Scroll ↑');
        sendPointer({ kind: 'scroll', dx: 0, dy });
      },
      { passive: false }
    );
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
