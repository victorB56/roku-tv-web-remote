import {
  haptic,
  showToast,
  normalizeVolumeMode,
  sortAppsCatalog,
} from '../../shared/store.js';
import { openModal, closeModal } from '../../shared/dialog.js';

const EASY_MODE_STORAGE_KEY = 'roku_easy_mode';

function roomEmoji(roomName) {
  const s = String(roomName || '').toLowerCase();
  if (s.includes('sala') || s.includes('estar') || s.includes('living')) return '🛋️';
  if (s.includes('recámara') || s.includes('recamara') || s.includes('cuarto') || s.includes('dormitorio')) return '🛏️';
  if (s.includes('comedor') || s.includes('cocina')) return '🍽️';
  if (s.includes('estudio') || s.includes('oficina')) return '💻';
  return '📺';
}

/**
 * Fase 7.4 — Modo Fácil para Personas de la 3.ª Edad (Senior Mode).
 * Dedicated WCAG AAA high-contrast view persisted per browser via `localStorage`.
 */
export function initEasyModeFeature({ transport, store, onRcaError, onDeviceActivated }) {
  const btnEnterEasy = document.getElementById('btn-enter-easy-mode');
  const btnExitEasy = document.getElementById('btn-exit-easy-mode');

  const roomsBar = document.getElementById('easy-rooms-bar');
  const btnPower = document.getElementById('btn-easy-power');
  const powerLabel = document.getElementById('easy-power-label');

  const volLabel = document.getElementById('easy-volume-label');
  const volControlsRow = document.getElementById('easy-volume-controls');
  const volIrNote = document.getElementById('easy-volume-ir-note');
  const btnVolDown = document.getElementById('btn-easy-vol-down');
  const btnVolMute = document.getElementById('btn-easy-vol-mute');
  const btnVolUp = document.getElementById('btn-easy-vol-up');

  const channelsSection = document.getElementById('easy-channels-section');

  const btnPlayPause = document.getElementById('btn-easy-playpause');
  const btnPlayOnly = document.getElementById('btn-easy-play-only');
  const btnPauseOnly = document.getElementById('btn-easy-pause-only');

  const appsGrid = document.getElementById('easy-apps-grid');

  // Confirmation dialogs
  const dialogExit = document.getElementById('dialog-confirm-exit-easy');
  const btnExitCancel = document.getElementById('btn-exit-easy-cancel');
  const btnExitConfirm = document.getElementById('btn-exit-easy-confirm');

  const dialogPowerOff = document.getElementById('dialog-easy-power-off');
  const powerOffDesc = document.getElementById('easy-power-off-desc');
  const btnPowerCancel = document.getElementById('btn-easy-power-cancel');
  const btnPowerConfirm = document.getElementById('btn-easy-power-confirm');

  const applyUiMode = (enabled) => {
    const mode = enabled ? 'easy' : 'standard';
    document.documentElement.dataset.uiMode = mode;
    try {
      window.localStorage.setItem(EASY_MODE_STORAGE_KEY, enabled ? '1' : '0');
    } catch {
      // Ignore storage quota / private mode restrictions
    }
  };

  // Sync initial attribute with localStorage (reinforcing anti-FOUC script)
  let initialEasy = false;
  try {
    initialEasy = window.localStorage.getItem(EASY_MODE_STORAGE_KEY) === '1';
  } catch {
    initialEasy = false;
  }
  document.documentElement.dataset.uiMode = initialEasy ? 'easy' : 'standard';

  const isTvOn = () => {
    const { online, power_mode } = store.getState().tv;
    return online && (power_mode === 'PowerOn' || power_mode === 'Awake');
  };

  const renderRooms = () => {
    if (!roomsBar) return;
    const { devices, active_device_id } = store.getState();

    roomsBar.replaceChildren();
    if (!devices.length) {
      const span = document.createElement('span');
      span.className = 'easy-rooms__empty';
      span.textContent = 'Sin televisor conectado';
      roomsBar.appendChild(span);
      return;
    }

    for (const dev of devices) {
      const isActive = dev.id === active_device_id;
      const roomName = dev.room || dev.friendly_name || 'Mi Tele';
      const btn = document.createElement('button');
      btn.type = 'button';
      btn.className = `easy-room-pill${isActive ? ' is-active' : ''}`;
      btn.setAttribute('aria-pressed', String(isActive));
      btn.textContent = `${roomEmoji(roomName)} ${roomName}`;
      btn.addEventListener('click', async () => {
        haptic(16);
        if (isActive) return;
        try {
          const res = await transport.activateDevice(dev.id);
          if (res?.devices) {
            store.setDevices(res);
          } else {
            store.setDevices(store.getState().devices, dev.id);
          }
          showToast(`Controlando: ${roomName}`);
          onDeviceActivated?.();
        } catch (err) {
          onRcaError?.(err);
        }
      });
      roomsBar.appendChild(btn);
    }
  };

  const renderTvAndControls = () => {
    const { tv, audio } = store.getState();
    const caps = tv.capabilities || {};
    const on = isTvOn();
    const isWebOs = tv.device_kind === 'lg_webos';
    const volMode = normalizeVolumeMode(caps.volume_mode);
    const supportsChannels = caps.supports_atsc_channels !== false;

    // Power button
    if (btnPower) {
      btnPower.dataset.power = on ? 'on' : 'off';
      btnPower.setAttribute('aria-label', on ? 'Apagar tele' : 'Encender tele');
    }
    if (powerLabel) {
      powerLabel.textContent = on ? 'APAGAR TELE' : 'ENCENDER TELE';
    }

    // Volume section
    if (volMode === 'unsupported_ir_only') {
      if (volLabel) volLabel.textContent = '🔊 Volumen';
      if (volControlsRow) volControlsRow.hidden = true;
      if (volIrNote) volIrNote.hidden = false;
    } else {
      if (volControlsRow) volControlsRow.hidden = false;
      if (volIrNote) volIrNote.hidden = true;
      if (volLabel) {
        if (audio.muted) {
          volLabel.textContent = '🔇 En silencio';
        } else if (volMode === 'absolute_0_to_100' && audio.available && typeof audio.volume === 'number') {
          volLabel.textContent = `🔊 Volumen: ${audio.volume}%`;
        } else {
          volLabel.textContent = '🔊 Volumen';
        }
      }
      if (btnVolMute) {
        btnVolMute.setAttribute('aria-pressed', String(Boolean(audio.muted)));
        btnVolMute.classList.toggle('is-muted', Boolean(audio.muted));
      }
    }

    // Channels row (hidden on Fire TV / devices without ATSC channels)
    if (channelsSection) {
      channelsSection.hidden = !supportsChannels;
    }

    // Playback buttons (LG webOS split Play/Pause vs Roku/Fire TV combined Play/Pause)
    if (btnPlayPause) btnPlayPause.hidden = isWebOs;
    if (btnPlayOnly) btnPlayOnly.hidden = !isWebOs;
    if (btnPauseOnly) btnPauseOnly.hidden = !isWebOs;
  };

  const renderApps = () => {
    if (!appsGrid) return;
    const { apps, favorites, hidden, app_order, loaded } = store.getState().catalog;
    const activeAppId = store.getState().tv.active_app?.id;
    const hiddenSet = new Set(hidden || []);

    if (!loaded && !apps.length) {
      appsGrid.innerHTML = '<p class="easy-apps__empty">Cargando tus aplicaciones…</p>';
      return;
    }

    const visible = (apps || []).filter((app) => !hiddenSet.has(app.id) && !app.hidden);
    const ordered = sortAppsCatalog(visible, {
      favorites,
      appOrder: app_order,
    }).slice(0, 6);

    if (!ordered.length) {
      appsGrid.innerHTML = '<p class="easy-apps__empty">Enciende la tele para ver tus aplicaciones.</p>';
      return;
    }

    appsGrid.replaceChildren();
    for (const app of ordered) {
      const tile = document.createElement('button');
      tile.type = 'button';
      tile.className = `easy-app-tile${activeAppId === app.id ? ' is-active' : ''}`;
      tile.setAttribute('aria-label', `Abrir ${app.name}`);

      const img = document.createElement('img');
      img.className = 'easy-app-tile__icon';
      img.src = app.icon_url || transport.getIconUrl(app.id);
      img.alt = '';
      img.loading = 'lazy';
      img.decoding = 'async';
      img.addEventListener('error', () => {
        const fb = document.createElement('span');
        fb.className = 'easy-app-tile__fallback';
        fb.setAttribute('aria-hidden', 'true');
        const words = String(app.name || 'TV').trim().split(/\s+/);
        fb.textContent =
          words.length >= 2
            ? (words[0][0] + words[1][0]).toUpperCase()
            : String(app.name || 'TV').slice(0, 2).toUpperCase();
        img.replaceWith(fb);
      });

      const nameEl = document.createElement('span');
      nameEl.className = 'easy-app-tile__name';
      nameEl.textContent = app.name;

      tile.append(img, nameEl);
      tile.addEventListener('click', async () => {
        haptic(16);
        showToast(`Abriendo ${app.name}…`);
        try {
          await transport.launchApp(app.id);
        } catch (err) {
          onRcaError?.(err);
        }
      });

      appsGrid.appendChild(tile);
    }
  };

  // Enter Easy Mode (1-tap from standard header)
  btnEnterEasy?.addEventListener('click', () => {
    haptic(16);
    applyUiMode(true);
    renderRooms();
    renderTvAndControls();
    renderApps();
    window.scrollTo({ top: 0, behavior: 'instant' });
  });

  // Protected Exit from Easy Mode
  btnExitEasy?.addEventListener('click', () => {
    haptic(12);
    openModal(dialogExit);
  });

  btnExitCancel?.addEventListener('click', () => {
    closeModal(dialogExit, 'cancel');
  });

  btnExitConfirm?.addEventListener('click', () => {
    closeModal(dialogExit, 'confirm');
    haptic(14);
    applyUiMode(false);
    window.scrollTo({ top: 0, behavior: 'instant' });
  });

  // Giant Power Button
  btnPower?.addEventListener('click', async () => {
    haptic(16);
    if (isTvOn()) {
      const room = store.getState().tv.tv_location || store.getState().tv.tv_name || 'esta habitación';
      if (powerOffDesc) {
        powerOffDesc.textContent = `¿Seguro que quieres apagar la tele de ${room}?`;
      }
      openModal(dialogPowerOff);
      return;
    }

    showToast('Encendiendo la tele…');
    try {
      const res = await transport.setPower('on');
      if (res) {
        store.patchTv({ online: true, power_mode: res.power_mode || 'PowerOn' });
        showToast('Tele encendida');
      }
    } catch (err) {
      onRcaError?.(err);
    }
  });

  btnPowerCancel?.addEventListener('click', () => {
    closeModal(dialogPowerOff, 'cancel');
  });

  btnPowerConfirm?.addEventListener('click', async () => {
    closeModal(dialogPowerOff, 'confirm');
    haptic(18);
    showToast('Apagando la tele…');
    try {
      const res = await transport.setPower('off');
      if (res) {
        store.patchTv({ power_mode: res.power_mode || 'DisplayOff' });
        showToast('Tele apagada');
      }
    } catch (err) {
      onRcaError?.(err);
    }
  });

  // Volume buttons
  const stepVolume = async (direction) => {
    haptic(16);
    const volMode = normalizeVolumeMode(store.getState().tv.capabilities?.volume_mode);
    const delta = volMode === 'absolute_0_to_100' ? direction * 2 : direction;
    try {
      const res = await transport.volumeStep(delta);
      if (res && typeof res.volume === 'number') {
        store.patchAudio({ volume: res.volume, muted: Boolean(res.muted), available: true });
      }
    } catch (err) {
      onRcaError?.(err);
    }
  };

  btnVolDown?.addEventListener('click', () => stepVolume(-1));
  btnVolUp?.addEventListener('click', () => stepVolume(1));

  btnVolMute?.addEventListener('click', async () => {
    haptic(16);
    try {
      const res = await transport.volumeMute();
      if (res && typeof res.muted === 'boolean') {
        store.patchAudio({ muted: res.muted });
      }
    } catch (err) {
      onRcaError?.(err);
    }
  });

  // D-Pad, Channels, Navigation & Playback buttons via `[data-easy-key]`
  const easyView = document.getElementById('easy-mode-view');
  easyView?.querySelectorAll('[data-easy-key]').forEach((btn) => {
    btn.addEventListener('click', async () => {
      const key = btn.getAttribute('data-easy-key');
      if (!key) return;
      haptic(16);
      try {
        await transport.keypress(key);
      } catch (err) {
        onRcaError?.(err);
      }
    });
  });

  store.subscribe((_, slice) => {
    if (slice === 'devices' || slice === 'tv') {
      renderRooms();
      renderTvAndControls();
    }
    if (slice === 'audio') {
      renderTvAndControls();
    }
    if (slice === 'catalog' || slice === 'tv') {
      renderApps();
    }
  });

  renderRooms();
  renderTvAndControls();
  renderApps();

  return {
    isEasyMode: () => document.documentElement.dataset.uiMode === 'easy',
    setEasyMode: (enabled) => {
      applyUiMode(Boolean(enabled));
      renderRooms();
      renderTvAndControls();
      renderApps();
    },
  };
}
