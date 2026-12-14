import { haptic, showToast, formatCountdown } from '../../shared/store.js';
import { openModal, confirmDelete } from '../../shared/dialog.js';

/**
 * Formats macro steps for human-readable display, e.g.:
 * `Info (850ms) → Select (550ms) → Left ×4 (320ms) → Info (300ms)`
 */
function formatStepsDisplay(steps) {
  if (!Array.isArray(steps) || !steps.length) return 'Sin pasos';
  return steps
    .map((s) => {
      const rep = Number(s.repeat || 1);
      const delay = Number(s.delay_ms ?? s.delay_after_ms ?? 350);
      const repStr = rep > 1 ? ` ×${rep}` : '';
      return `${s.key}${repStr} (${delay}ms)`;
    })
    .join(' → ');
}

/**
 * Serializes macro steps into editable `Key[xN][:ms]` syntax, e.g.:
 * `Info:850, Select:550, Leftx4:320, Info:300`
 */
function serializeStepsInput(steps) {
  if (!Array.isArray(steps) || !steps.length) return '';
  return steps
    .map((s) => {
      const rep = Number(s.repeat || 1);
      const delay = Number(s.delay_ms ?? s.delay_after_ms ?? 350);
      return `${s.key}${rep > 1 ? `x${rep}` : ''}:${delay}`;
    })
    .join(', ');
}

/**
 * Parses `Key[:ms][xN]` or `Key[xN][:ms]` comma-separated tokens into
 * `[{ key, delay_ms, repeat }]`.
 */
function parseStepsInput(raw, fallbackDelay = 350) {
  const tokens = String(raw || '')
    .split(',')
    .map((t) => t.trim())
    .filter(Boolean);

  const steps = [];
  for (const token of tokens) {
    // Supports: Key, Key:850, Keyx4, Keyx4:320, Key:320x4
    const match = token.match(/^([A-Za-z0-9_]+?)(?:x(\d+))?(?::(\d+))?(?:x(\d+))?$/i);
    if (!match) continue;
    const key = match[1];
    const repeat = Math.max(1, Math.min(20, Number(match[2] || match[4] || 1)));
    const delay_ms = Math.max(50, Math.min(5000, Number(match[3] || fallbackDelay)));
    steps.push({ key, delay_ms, repeat });
  }
  return steps;
}

/**
 * Macros (*) & 24/7 Sleep Timer slice.
 */
export function initMacrosTimersFeature({ transport, store, onRcaError, switchTab }) {
  const macrosCardTitle = document.getElementById('macros-card-title');
  const sleepTimerDesc = document.getElementById('sleep-timer-desc');
  const liveCalInfoBtn = document.getElementById('live-cal-info-btn');
  const macrosList = document.getElementById('macros-list');
  const btnAbort = document.getElementById('btn-macro-abort');
  const btnRecordNew = document.getElementById('btn-macros-record');
  const btnReset = document.getElementById('btn-macros-reset');
  const homeGuardNotice = document.getElementById('macro-home-guard-notice');
  const btnOpenCalibrate = document.getElementById('btn-open-calibrate');
  const dialogCalibrate = document.getElementById('dialog-calibrate');
  const dialogTitle = document.getElementById('dialog-calibrate-title');
  const formNewMacro = document.getElementById('form-new-macro');

  const inputId = document.getElementById('input-macro-id');
  const inputName = document.getElementById('input-macro-name');
  const inputDesc = document.getElementById('input-macro-desc');
  const inputSteps = document.getElementById('input-macro-steps');
  const inputDelay = document.getElementById('input-macro-delay');
  const inputUsesInfo = document.getElementById('input-macro-uses-info');
  const btnCalClear = document.getElementById('btn-cal-clear');
  const btnModalRecordRemote = document.getElementById('btn-modal-record-remote');

  // Persistent Recording Bar elements
  const recordingBar = document.getElementById('recording-bar');
  const recTitle = document.getElementById('recording-bar-title');
  const recCount = document.getElementById('recording-bar-count');
  const recPreview = document.getElementById('recording-bar-preview');
  const btnRecUndo = document.getElementById('btn-rec-undo');
  const btnRecSave = document.getElementById('btn-rec-save');
  const btnRecCancel = document.getElementById('btn-rec-cancel');

  const timerDisplay = document.getElementById('sleep-timer-display');
  const headerTimerBadge = document.getElementById('header-timer-badge');
  const headerTimerText = document.getElementById('header-timer-text');
  const btnSleepCancel = document.getElementById('btn-sleep-cancel');
  const timerButtons = document.querySelectorAll('[data-sleep-min]');

  let countdownInterval = null;

  const startRemoteRecording = (targetMacro = null) => {
    haptic(16);
    if (dialogCalibrate?.open) {
      dialogCalibrate.close('record');
    }
    store.startRecording(targetMacro);
    if (!window.matchMedia('(min-width: 1024px)').matches) {
      switchTab?.('tab-remote');
    }
    showToast(
      targetMacro?.name
        ? `Grabando "${targetMacro.name}" — usa el control remoto`
        : 'Grabando nueva macro — usa el control remoto'
    );
  };

  const renderRecorder = () => {
    if (!recordingBar) return;
    const { active, targetMacro, steps } = store.getState().recorder;
    recordingBar.hidden = !active;
    if (!active) return;

    const totalPresses = steps.reduce((acc, s) => acc + Number(s.repeat || 1), 0);
    if (recTitle) {
      recTitle.textContent = targetMacro?.name
        ? `Grabando: ${targetMacro.name}`
        : 'Grabando: Nueva macro';
    }
    if (recCount) {
      recCount.textContent = `${totalPresses} ${totalPresses === 1 ? 'paso' : 'pasos'}`;
    }
    if (recPreview) {
      recPreview.textContent = steps.length
        ? formatStepsDisplay(steps)
        : 'Pulsa botones del control (D-Pad, OK, ✱ Info, Atrás) o flechas del teclado…';
    }
    if (btnRecUndo) btnRecUndo.disabled = steps.length === 0;
    if (btnRecSave) btnRecSave.disabled = steps.length === 0;
  };

  const supportsPictureMacros = () =>
    store.getState().tv.capabilities?.supports_picture_info_macros !== false;

  const openMacroModal = (macro = null, overrideSteps = null) => {
    const canUseInfoMacros = supportsPictureMacros();
    const stepsToUse = overrideSteps ?? macro?.steps ?? null;
    const usesInfo = Array.isArray(stepsToUse)
      ? canUseInfoMacros && stepsToUse.some((s) => String(s.key).toLowerCase() === 'info')
      : canUseInfoMacros && Boolean(macro?.uses_info_key ?? true);

    if (macro) {
      if (dialogTitle) dialogTitle.textContent = `Calibrar: ${macro.name}`;
      if (inputId) inputId.value = macro.id || '';
      if (inputName) inputName.value = macro.name || '';
      if (inputDesc) inputDesc.value = macro.description || '';
      if (inputSteps) inputSteps.value = serializeStepsInput(stepsToUse || []);
      if (inputDelay) inputDelay.value = '350';
      if (inputUsesInfo) inputUsesInfo.checked = usesInfo;
    } else {
      if (dialogTitle) dialogTitle.textContent = overrideSteps ? 'Guardar Macro Grabada' : 'Nueva Macro';
      if (inputId) inputId.value = '';
      if (inputName) inputName.value = '';
      if (inputDesc) inputDesc.value = '';
      if (inputSteps) {
        inputSteps.value = overrideSteps
          ? serializeStepsInput(overrideSteps)
          : canUseInfoMacros
            ? 'Info:850, Selectx2:550, Upx4:350, Select:550, Backx2:350'
            : 'Home:500, Down:350, Select:550';
      }
      if (inputDelay) inputDelay.value = '350';
      if (inputUsesInfo) inputUsesInfo.checked = usesInfo;
    }
    openModal(dialogCalibrate);
  };

  const renderTimer = () => {
    const { active, remaining_secs, minutes, ends_at_unix } = store.getState().timer;
    let secsLeft = remaining_secs;

    if (active && ends_at_unix) {
      secsLeft = Math.max(0, Math.round(ends_at_unix - Date.now() / 1000));
    }

    const isRunning = active && secsLeft > 0;
    const formatted = formatCountdown(secsLeft);

    if (timerDisplay) {
      timerDisplay.textContent = isRunning ? `Apagado en ${formatted}` : 'Inactivo';
    }
    if (headerTimerBadge && headerTimerText) {
      headerTimerBadge.hidden = !isRunning;
      headerTimerText.textContent = formatted;
    }
    if (btnSleepCancel) {
      btnSleepCancel.hidden = !isRunning;
    }

    timerButtons.forEach((btn) => {
      const m = Number(btn.getAttribute('data-sleep-min'));
      if (m > 0) {
        btn.classList.toggle('is-active', isRunning && minutes === m);
      }
    });
  };

  const ensureCountdownTick = () => {
    if (countdownInterval !== null) return;
    countdownInterval = window.setInterval(() => {
      const { active, remaining_secs, ends_at_unix } = store.getState().timer;
      if (!active) return;
      if (!ends_at_unix && remaining_secs > 0) {
        store.setTimer({
          ...store.getState().timer,
          remaining_secs: Math.max(0, remaining_secs - 1),
          active: remaining_secs - 1 > 0,
        });
      } else {
        renderTimer();
      }
    }, 1000);
  };

  const renderMacros = () => {
    if (!macrosList) return;
    const { items, running_macro_id, loaded } = store.getState().macros;
    const caps = store.getState().tv.capabilities || {};
    const canPictureMacros = caps.supports_picture_info_macros !== false;
    const isCecPower = Boolean(caps.supports_hdmi_cec_power);
    const isHome = Boolean(store.getState().tv.active_app?.is_home);

    if (sleepTimerDesc) {
      sleepTimerDesc.textContent = isCecPower
        ? 'Corre en el servidor Rust (independiente por habitación): envía reposo / HDMI-CEC Standby al finalizar.'
        : 'Corre en el servidor Rust (independiente por habitación): apaga la TV puntualmente con PowerOff discreto.';
    }
    if (macrosCardTitle) {
      macrosCardTitle.textContent = canPictureMacros
        ? 'Macros de Imagen y Brillo (✱)'
        : 'Macros de Navegación';
    }
    if (liveCalInfoBtn) {
      liveCalInfoBtn.textContent = canPictureMacros ? '✱ Info' : '☰ Menú';
    }
    if (btnReset) {
      btnReset.hidden = !canPictureMacros;
    }
    if (homeGuardNotice) {
      homeGuardNotice.hidden = !canPictureMacros || !isHome;
    }
    if (btnAbort) {
      btnAbort.hidden = !running_macro_id;
    }

    if (!loaded) return;

    const visibleItems = canPictureMacros
      ? items
      : items.filter((m) => !m.uses_info_key && m.target_kind !== 'roku_ecp');

    if (!visibleItems.length) {
      macrosList.innerHTML = canPictureMacros
        ? '<p class="helper-text">No hay macros configuradas todavía. Usa <strong>↺ Restaurar</strong> para recuperar las macros predefinidas o crea una nueva.</p>'
        : '<p class="helper-text">Las macros de brillo ✱ son exclusivas de Roku TV. Puedes crear macros de navegación personalizadas con "+ Nueva" o "⏺ Grabar".</p>';
      return;
    }

    macrosList.replaceChildren();
    for (const macro of visibleItems) {
      const row = document.createElement('div');
      row.className = 'macro-row';

      const info = document.createElement('div');
      info.className = 'macro-row__info';

      const name = document.createElement('div');
      name.className = 'macro-row__name';
      name.textContent = macro.name;

      const desc = document.createElement('div');
      desc.className = 'macro-row__desc';
      desc.textContent = macro.description || '';

      const stepsEl = document.createElement('div');
      stepsEl.className = 'macro-row__steps';
      stepsEl.textContent = formatStepsDisplay(macro.steps);

      info.append(name);
      if (macro.description) info.append(desc);
      info.append(stepsEl);

      const actions = document.createElement('div');
      actions.className = 'macro-row__actions';

      const recBtn = document.createElement('button');
      recBtn.type = 'button';
      recBtn.className = 'btn btn--ghost btn--sm';
      recBtn.textContent = '⏺ Grabar';
      recBtn.title = `Regrabar "${macro.name}" usando el control remoto`;
      recBtn.addEventListener('click', () => startRemoteRecording(macro));

      const calBtn = document.createElement('button');
      calBtn.type = 'button';
      calBtn.className = 'btn btn--ghost btn--sm';
      calBtn.textContent = '✎ Calibrar';
      calBtn.title = `Editar pasos y tiempos de ${macro.name}`;
      calBtn.addEventListener('click', () => openMacroModal(macro));

      actions.append(recBtn, calBtn);

      const delBtn = document.createElement('button');
      delBtn.type = 'button';
      delBtn.className = 'btn btn--danger-ghost btn--sm';
      delBtn.setAttribute('aria-label', `Eliminar macro ${macro.name}`);
      delBtn.title = macro.builtin ? 'Eliminar macro predefinida (puedes restaurarla)' : 'Eliminar macro personalizada';
      delBtn.textContent = '🗑 Eliminar';
      delBtn.addEventListener('click', async () => {
        haptic(12);
        const confirmed = await confirmDelete({
          title: `¿Eliminar macro "${macro.name}"?`,
          description: macro.builtin
            ? 'Es una macro predefinida; podrás recuperarla en cualquier momento con "↺ Restaurar".'
            : 'Esta macro personalizada se eliminará permanentemente.',
          confirmLabel: 'Eliminar',
        });
        if (!confirmed) return;
        try {
          await transport.deleteMacro(macro.id);
          const next = store.getState().macros.items.filter((m) => m.id !== macro.id);
          store.patchMacros({ items: next });
          showToast('Macro eliminada (usa ↺ Restaurar si deseas recuperarla)');
        } catch (err) {
          onRcaError(err);
        }
      });
      actions.append(delBtn);

      const runBtn = document.createElement('button');
      runBtn.type = 'button';
      runBtn.className = 'btn btn--primary btn--sm';
      const isThisRunning = running_macro_id === macro.id;
      runBtn.textContent = isThisRunning ? 'Ejecutando…' : 'Ejecutar';
      runBtn.disabled = Boolean(running_macro_id);

      runBtn.addEventListener('click', async () => {
        haptic(14);
        store.patchMacros({ running_macro_id: macro.id });
        try {
          await transport.runMacro(macro.id);
          showToast(`Macro "${macro.name}" completada`);
        } catch (err) {
          onRcaError(err);
        } finally {
          store.patchMacros({ running_macro_id: null });
        }
      });

      actions.append(runBtn);
      row.append(info, actions);
      macrosList.appendChild(row);
    }
  };

  // Abort running macro
  btnAbort?.addEventListener('click', async () => {
    haptic(16);
    try {
      await transport.abortMacro();
      store.patchMacros({ running_macro_id: null });
      showToast('Macro detenida');
    } catch (err) {
      onRcaError(err);
    }
  });

  // Reset builtin macros to OS 16.0.4 factory defaults
  btnReset?.addEventListener('click', async () => {
    haptic(12);
    try {
      const res = await transport.resetMacros();
      if (res?.macros) {
        store.patchMacros({ items: res.macros });
      }
      showToast('Macros de fábrica restauradas');
    } catch (err) {
      onRcaError(err);
    }
  });

  // Sleep timer buttons (15, 30, 60, 90, 0=cancel)
  timerButtons.forEach((btn) => {
    btn.addEventListener('click', async () => {
      const minutes = Number(btn.getAttribute('data-sleep-min'));
      haptic(12);
      try {
        const res = await transport.setSleepTimer(minutes);
        if (res) {
          store.setTimer(res);
          showToast(minutes > 0 ? `Temporizador activado: ${minutes} min` : 'Temporizador cancelado');
        }
      } catch (err) {
        onRcaError(err);
      }
    });
  });

  // Live calibration bar: sends keypress to TV AND appends/merges into step sequence
  document.querySelectorAll('[data-cal-key]').forEach((btn) => {
    btn.addEventListener('click', async () => {
      const key = btn.getAttribute('data-cal-key');
      const delay = Number(btn.getAttribute('data-cal-delay') || inputDelay?.value || 350);
      if (!key) return;

      haptic(10);
      const currentSteps = parseStepsInput(inputSteps?.value || '', delay);
      const last = currentSteps[currentSteps.length - 1];
      if (last && last.key.toLowerCase() === key.toLowerCase() && last.delay_ms === delay) {
        last.repeat = Math.min(20, (last.repeat || 1) + 1);
      } else {
        currentSteps.push({ key, delay_ms: delay, repeat: 1 });
      }

      if (inputSteps) {
        inputSteps.value = serializeStepsInput(currentSteps);
      }
      if (key === 'Info' && inputUsesInfo) {
        inputUsesInfo.checked = true;
      }

      try {
        await transport.keypress(key);
      } catch (err) {
        onRcaError(err);
      }
    });
  });

  btnCalClear?.addEventListener('click', () => {
    if (inputSteps) {
      inputSteps.value = '';
      inputSteps.focus();
    }
  });

  // Record new macro with main web remote
  btnRecordNew?.addEventListener('click', () => startRemoteRecording(null));

  // Jump from Calibration modal into live D-Pad recording for the currently edited macro
  btnModalRecordRemote?.addEventListener('click', () => {
    const id = inputId?.value.trim() || '';
    const name = inputName?.value.trim() || '';
    const description = inputDesc?.value.trim() || '';
    const target = id || name
      ? { id: id || undefined, name: name || 'Macro personalizada', description }
      : null;
    startRemoteRecording(target);
  });

  // Recording Bar controls: Undo, Save, Cancel
  btnRecUndo?.addEventListener('click', () => {
    haptic(8);
    store.undoRecordedKey();
  });

  btnRecSave?.addEventListener('click', () => {
    haptic(14);
    const { targetMacro, steps } = store.stopRecording();
    switchTab?.('tab-macros');
    if (!steps.length) return;
    openMacroModal(targetMacro, steps);
  });

  btnRecCancel?.addEventListener('click', () => {
    haptic(10);
    store.stopRecording();
    switchTab?.('tab-macros');
    showToast('Grabación cancelada');
  });

  // Create/calibrate custom or builtin macro modal
  btnOpenCalibrate?.addEventListener('click', () => openMacroModal(null));

  formNewMacro?.addEventListener('submit', async (event) => {
    event.preventDefault();
    const id = inputId?.value.trim() || undefined;
    const name = inputName?.value.trim();
    const description = inputDesc?.value.trim() || '';
    const fallbackDelay = Number(inputDelay?.value || 350);
    const usesInfoKey = Boolean(inputUsesInfo?.checked);
    const steps = parseStepsInput(inputSteps?.value || '', fallbackDelay);

    if (!name || !steps.length) {
      showToast('Agrega al menos un paso válido (ej. Info:850)', { error: true });
      return;
    }

    const payload = {
      name,
      description,
      uses_info_key: usesInfoKey,
      steps,
    };
    if (id) payload.id = id;

    try {
      const res = await transport.saveMacro(payload);
      if (res?.macro) {
        const current = store.getState().macros.items;
        const idx = current.findIndex((m) => m.id === res.macro.id);
        const next = idx >= 0
          ? current.map((m, i) => (i === idx ? res.macro : m))
          : [...current, res.macro];
        store.patchMacros({ items: next });
      }
      dialogCalibrate?.close('saved');
      showToast(`Macro "${name}" guardada`);
    } catch (err) {
      onRcaError(err);
    }
  });

  store.subscribe((_, slice) => {
    if (slice === 'macros' || slice === 'tv') renderMacros();
    if (slice === 'timer') renderTimer();
    if (slice === 'recorder') renderRecorder();
  });

  ensureCountdownTick();
  renderTimer();
  renderRecorder();

  return {
    async refresh() {
      try {
        const data = await transport.getMacros();
        if (data) {
          store.patchMacros({
            items: data.macros || [],
            running_macro_id: data.running_macro_id || null,
            loaded: true,
          });
          if (data.sleep_timer) {
            store.setTimer(data.sleep_timer);
          }
        }
      } catch {
        store.patchMacros({ loaded: true });
      }
    },
  };
}
