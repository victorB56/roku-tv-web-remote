import { haptic, showToast } from '../../shared/store.js';

/**
 * Audio slice:
 * - Live 0-100% readout fed by SSE `audio` events + initial `/api/audio`
 * - Interactive volume slider showing live Δ delta hint while dragging, firing `/api/volume/target` on release
 * - Quick step buttons (-5, -1, +1, +5) -> `/api/volume/step`
 * - Mute button (audio card + Now-Playing bar) -> `/api/volume/mute`
 * - Volume target presets (Night 10%, Diario 22%, Cine 38%)
 */
export function initAudioFeature({ transport, store, onRcaError }) {
  const valueEl = document.getElementById('audio-volume-value');
  const deltaEl = document.getElementById('audio-delta-hint');
  const sliderEl = document.getElementById('audio-volume-slider');
  const muteBtn = document.getElementById('btn-audio-mute');
  const muteIcon = document.getElementById('audio-mute-icon');
  const npVolPill = document.getElementById('np-vol-pill');
  const npMuteBtn = document.getElementById('np-mute-btn');

  let isDragging = false;

  const render = () => {
    const { volume, muted, available } = store.getState().audio;
    const displayVol = Number.isFinite(volume) ? volume : 0;

    if (valueEl) {
      valueEl.textContent = available ? (muted ? `${displayVol}% (Mute)` : `${displayVol}%`) : '--%';
    }
    if (sliderEl && !isDragging) {
      sliderEl.value = String(displayVol);
    }
    if (muteBtn) {
      muteBtn.setAttribute('aria-pressed', String(Boolean(muted)));
    }
    if (muteIcon) {
      muteIcon.textContent = muted || displayVol === 0 ? '🔇' : displayVol < 35 ? '🔉' : '🔊';
    }
    if (npVolPill) {
      npVolPill.textContent = available
        ? `${muted ? '🔇' : '🔊'} ${displayVol}%`
        : '🔊 --%';
    }
  };

  store.subscribe((_, slice) => {
    if (slice === 'audio') render();
  });

  // Slider drag -> show Δ delta hint; release -> POST /api/volume/target
  if (sliderEl) {
    sliderEl.addEventListener('pointerdown', () => {
      isDragging = true;
    });

    sliderEl.addEventListener('input', () => {
      isDragging = true;
      const target = Number(sliderEl.value);
      const current = store.getState().audio.volume;
      const delta = target - current;
      if (valueEl) valueEl.textContent = `${target}%`;
      if (deltaEl) {
        deltaEl.hidden = delta === 0;
        deltaEl.textContent = delta > 0 ? `Δ +${delta}` : `Δ ${delta}`;
      }
    });

    sliderEl.addEventListener('change', async () => {
      isDragging = false;
      const target = Number(sliderEl.value);
      if (deltaEl) deltaEl.hidden = true;
      haptic(14);
      store.patchAudio({ volume: target, available: true });

      try {
        const res = await transport.volumeTarget(target);
        if (res && typeof res.volume === 'number') {
          store.patchAudio({ volume: res.volume, muted: Boolean(res.muted), available: true });
        }
      } catch (err) {
        onRcaError(err);
      }
    });
  }

  // Step buttons (-5, -1, +1, +5)
  document.querySelectorAll('[data-vol-step]').forEach((btn) => {
    btn.addEventListener('click', async () => {
      const delta = Number(btn.getAttribute('data-vol-step'));
      if (!delta) return;
      haptic(10);
      if (store.getState().recorder.active) {
        const volKey = delta > 0 ? 'VolumeUp' : 'VolumeDown';
        const reps = Math.min(10, Math.abs(delta));
        for (let i = 0; i < reps; i += 1) {
          store.recordKey(volKey);
        }
      }
      const cur = store.getState().audio.volume;
      const optimistic = Math.max(0, Math.min(100, cur + delta));
      store.patchAudio({ volume: optimistic, muted: false, available: true });

      try {
        const res = await transport.volumeStep(delta);
        if (res && typeof res.volume === 'number') {
          store.patchAudio({ volume: res.volume, muted: Boolean(res.muted), available: true });
        }
      } catch (err) {
        onRcaError(err);
      }
    });
  });

  // Presets (Night 10%, Diario 22%, Cine 38%)
  document.querySelectorAll('[data-vol-target]').forEach((btn) => {
    btn.addEventListener('click', async () => {
      const target = Number(btn.getAttribute('data-vol-target'));
      haptic(14);
      store.patchAudio({ volume: target, muted: false, available: true });
      showToast(`Ajustando volumen a ${target}%…`);

      try {
        const res = await transport.volumeTarget(target);
        if (res && typeof res.volume === 'number') {
          store.patchAudio({ volume: res.volume, muted: Boolean(res.muted), available: true });
        }
      } catch (err) {
        onRcaError(err);
      }
    });
  });

  // Mute toggle
  const toggleMute = async () => {
    haptic(12);
    if (store.getState().recorder.active) {
      store.recordKey('VolumeMute');
    }
    const nextMuted = !store.getState().audio.muted;
    store.patchAudio({ muted: nextMuted });

    try {
      const res = await transport.volumeMute();
      if (res) {
        store.patchAudio({
          muted: Boolean(res.muted),
          volume: typeof res.volume === 'number' ? res.volume : store.getState().audio.volume,
          available: true,
        });
      }
    } catch (err) {
      onRcaError(err);
    }
  };

  muteBtn?.addEventListener('click', toggleMute);
  npMuteBtn?.addEventListener('click', toggleMute);

  render();

  return {
    async refresh() {
      try {
        const data = await transport.getAudio();
        if (data) {
          store.patchAudio({
            volume: Number(data.volume ?? 0),
            muted: Boolean(data.muted),
            available: data.available !== false,
          });
        }
      } catch {
        // Silent on initial load if TV is asleep; SSE/diagnostics handles status
      }
    },
  };
}
