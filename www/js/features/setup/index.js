import { haptic, showToast } from '../../shared/store.js';
import { openModal, confirmDelete } from '../../shared/dialog.js';

/**
 * Guided 3-Step Initial Setup Wizard (Zero-Clutter Onboarding):
 * Step 1: Auto-scan Wi-Fi & tap your Roku TV, Fire TV Stick, or LG webOS TV
 * Step 2: Tap Room (+ auto 1-touch PROMPT / 8-digit PIN on LG webOS, or 4-digit PIN on Fire TV)
 * Step 3: Done! Add another TV or start controlling
 */
export function initSetupFeature({ transport, store, onRcaError, onSaved }) {
  const btnOpenSetup = document.getElementById('btn-open-setup');
  const dialogSetup = document.getElementById('dialog-setup');
  const titleEl = document.getElementById('dialog-setup-title');
  const descEl = document.getElementById('dialog-setup-desc');
  const stepper = document.getElementById('setup-stepper');

  const step1El = document.getElementById('setup-step-1');
  const step2Form = document.getElementById('form-setup-save');
  const step3El = document.getElementById('setup-step-3');

  const btnScan = document.getElementById('btn-setup-scan');
  const devicesList = document.getElementById('setup-devices-list');
  const manualDetails = document.getElementById('setup-manual-details');
  const manualIpInput = document.getElementById('setup-manual-ip');
  const btnProbeIp = document.getElementById('btn-setup-probe-ip');
  const btnKindRoku = document.getElementById('setup-kind-roku');
  const btnKindFireTv = document.getElementById('setup-kind-firetv');
  const btnKindWebOs = document.getElementById('setup-kind-webos');
  const btnKindAndroidTv = document.getElementById('setup-kind-androidtv');

  const selectedDot = document.getElementById('setup-selected-dot');
  const selectedName = document.getElementById('setup-selected-name');
  const selectedMeta = document.getElementById('setup-selected-meta');
  const btnBackStep1 = document.getElementById('btn-setup-back-step1');

  const deviceIdInput = document.getElementById('setup-device-id');
  const deviceKindInput = document.getElementById('setup-device-kind');
  const serialInput = document.getElementById('setup-serial');
  const friendlyInput = document.getElementById('setup-friendly-name');
  const modelInput = document.getElementById('setup-model-name');
  const fireTvTokenInput = document.getElementById('setup-firetv-token');

  const roomChipsBox = document.getElementById('setup-room-chips');
  const roomInput = document.getElementById('setup-room-input');
  const ipInput = document.getElementById('setup-ip-input');
  const macInput = document.getElementById('setup-mac-input') || document.getElementById('input-setup-mac');
  const macLabel = document.getElementById('setup-mac-label');
  const advancedDetails = document.getElementById('setup-advanced-details');

  const fireTvSection = document.getElementById('setup-firetv-section');
  const fireTvAdbWrap = document.getElementById('setup-firetv-adb-wrap');
  const wallPowerCheck = document.getElementById('setup-wall-power-check');
  const btnPinDisplay = document.getElementById('btn-firetv-pin-display');
  const pinInput = document.getElementById('setup-firetv-pin');
  const pinHint = document.getElementById('setup-pin-hint');
  const btnPinVerify = document.getElementById('btn-firetv-pin-verify');
  const pinStatusPill = document.getElementById('setup-firetv-pin-status');
  const btnAdbConnect = document.getElementById('btn-firetv-adb-connect');
  const adbStatusPill = document.getElementById('setup-firetv-adb-status');
  const cecVolCheck = document.getElementById('setup-firetv-cec-vol');

  // LG webOS Dual Pairing Card elements
  const webOsCard = document.getElementById('setup-webos-card');
  const webOsHint = document.getElementById('setup-webos-hint');
  const webOsStatusPill = document.getElementById('setup-webos-status');
  const webOsPromptRow = document.getElementById('setup-webos-prompt-row');
  const btnWebOsRetryPrompt = document.getElementById('btn-webos-retry-prompt');
  const webOsPinRow = document.getElementById('setup-webos-pin-row');
  const webOsPinInput = document.getElementById('setup-webos-pin');
  const btnWebOsPinRetry = document.getElementById('btn-webos-pin-retry');
  const btnWebOsToggleMode = document.getElementById('btn-webos-toggle-mode');

  // Android TV / Izzi TV 6-Char Hex PIN Card elements
  const androidTvCard = document.getElementById('setup-androidtv-card');
  const androidTvHint = document.getElementById('setup-androidtv-hint');
  const androidTvStatusPill = document.getElementById('setup-androidtv-status');
  const androidTvPinInput = document.getElementById('setup-androidtv-pin');
  const btnAndroidTvPinStart = document.getElementById('btn-androidtv-pin-start');
  const btnAndroidTvPinVerify = document.getElementById('btn-androidtv-pin-verify');
  let androidTvPaired = false;

  const btnSave = document.getElementById('btn-setup-save');
  const btnDeleteDevice = document.getElementById('btn-setup-delete-device');

  const doneTitle = document.getElementById('setup-done-title');
  const doneSub = document.getElementById('setup-done-sub');
  const btnAddAnother = document.getElementById('btn-setup-add-another');
  const btnFinish = document.getElementById('btn-setup-finish');

  let currentStep = 1;
  let manualKind = 'roku_ecp';
  let adbAuthorized = false;
  let pinVerified = false;
  let pinAutoRequestedForIp = '';

  // LG webOS Pairing State
  let webOsMode = 'prompt'; // 'prompt' | 'pin'
  let webOsPaired = false;
  let webOsPinVerifying = false;
  let pairedWebOsKey = null;
  let pairedWebOsPort = 3001;
  let pairedWebOsSsl = true;
  let pairedWebOsSwVersion = null;
  let webOsAbortController = null;
  let webOsAttemptSeq = 0;

  const normalizeKind = (kind) => {
    if (kind === 'lg_webos') return 'lg_webos';
    if (kind === 'fire_tv') return 'fire_tv';
    if (kind === 'android_tv') return 'android_tv';
    return 'roku_ecp';
  };

  const cancelWebOsPairingAttempt = () => {
    webOsAttemptSeq += 1;
    if (webOsAbortController) {
      webOsAbortController.abort();
      webOsAbortController = null;
    }
  };

  dialogSetup?.addEventListener('close', () => {
    cancelWebOsPairingAttempt();
  });

  const goToStep = (step) => {
    currentStep = step;
    if (step !== 2) {
      cancelWebOsPairingAttempt();
    }
    if (step1El) step1El.hidden = step !== 1;
    if (step2Form) step2Form.hidden = step !== 2;
    if (step3El) step3El.hidden = step !== 3;

    stepper?.querySelectorAll('[data-step-dot]').forEach((item) => {
      const n = Number(item.dataset.stepDot);
      item.classList.toggle('is-active', n === step);
      item.classList.toggle('is-done', n < step);
    });
  };

  const setManualKind = (kind) => {
    manualKind = normalizeKind(kind);
    btnKindRoku?.classList.toggle('is-active', manualKind === 'roku_ecp');
    btnKindRoku?.setAttribute('aria-pressed', String(manualKind === 'roku_ecp'));
    btnKindFireTv?.classList.toggle('is-active', manualKind === 'fire_tv');
    btnKindFireTv?.setAttribute('aria-pressed', String(manualKind === 'fire_tv'));
    btnKindWebOs?.classList.toggle('is-active', manualKind === 'lg_webos');
    btnKindWebOs?.setAttribute('aria-pressed', String(manualKind === 'lg_webos'));
    btnKindAndroidTv?.classList.toggle('is-active', manualKind === 'android_tv');
    btnKindAndroidTv?.setAttribute('aria-pressed', String(manualKind === 'android_tv'));
  };

  btnKindRoku?.addEventListener('click', () => {
    haptic(8);
    setManualKind('roku_ecp');
  });
  btnKindFireTv?.addEventListener('click', () => {
    haptic(8);
    setManualKind('fire_tv');
  });
  btnKindWebOs?.addEventListener('click', () => {
    haptic(8);
    setManualKind('lg_webos');
  });
  btnKindAndroidTv?.addEventListener('click', () => {
    haptic(8);
    setManualKind('android_tv');
  });

  const setAndroidTvStatus = (ok, label) => {
    androidTvPaired = ok;
    if (!androidTvStatusPill) return;
    androidTvStatusPill.textContent = label;
    androidTvStatusPill.className = `ecp-pill ${ok ? 'ecp-pill--ok' : 'ecp-pill--warn'}`;
  };

  const requestAndroidTvPin = async (ip, { silent = false } = {}) => {
    if (!ip) return;
    if (btnAndroidTvPinStart) btnAndroidTvPinStart.disabled = true;
    setAndroidTvStatus(false, 'Enviando…');
    try {
      await transport.startAndroidTvPair(ip);
      setAndroidTvStatus(false, 'Código en TV');
      if (androidTvHint) {
        androidTvHint.textContent = 'Mira tu TV y escribe los 6 caracteres (0–9, A–F) que aparecieron en pantalla.';
      }
      if (!silent) showToast('Código mostrado en tu Android TV / Izzi TV');
      androidTvPinInput?.focus();
    } catch (err) {
      setAndroidTvStatus(false, 'Error');
      if (!silent) onRcaError(err);
    } finally {
      if (btnAndroidTvPinStart) btnAndroidTvPinStart.disabled = false;
    }
  };

  btnAndroidTvPinStart?.addEventListener('click', () => {
    const ip = ipInput?.value.trim();
    if (ip) requestAndroidTvPin(ip);
  });

  btnAndroidTvPinVerify?.addEventListener('click', async () => {
    const ip = ipInput?.value.trim();
    const pin = (androidTvPinInput?.value || '').trim().toUpperCase();
    if (!ip || pin.length !== 6) {
      showToast('Escribe los 6 caracteres del código en tu TV', { error: true });
      return;
    }
    if (btnAndroidTvPinVerify) btnAndroidTvPinVerify.disabled = true;
    setAndroidTvStatus(false, 'Verificando…');
    try {
      await transport.verifyAndroidTvPair(ip, pin, deviceIdInput?.value.trim() || null);
      setAndroidTvStatus(true, 'Vinculado ✓');
      if (androidTvHint) {
        androidTvHint.textContent = '¡Android TV / Izzi TV vinculado! Pulsa "Guardar TV ✓" para empezar a controlarlo.';
      }
      haptic([10, 25, 10]);
      showToast('¡Android TV vinculado correctamente!');
    } catch (err) {
      setAndroidTvStatus(false, 'Código inválido');
      onRcaError(err);
    } finally {
      if (btnAndroidTvPinVerify) btnAndroidTvPinVerify.disabled = false;
    }
  });

  const setPinStatus = (ok, label) => {
    pinVerified = ok;
    if (!pinStatusPill) return;
    pinStatusPill.textContent = label;
    pinStatusPill.className = `ecp-pill ${ok ? 'ecp-pill--ok' : 'ecp-pill--warn'}`;
  };

  const setAdbStatus = (ok, label) => {
    adbAuthorized = ok;
    if (!adbStatusPill) return;
    adbStatusPill.textContent = label;
    adbStatusPill.className = `ecp-pill ${ok ? 'ecp-pill--ok' : 'ecp-pill--warn'}`;
  };

  const setWebOsStatus = (ok, label) => {
    webOsPaired = ok;
    if (!webOsStatusPill) return;
    webOsStatusPill.textContent = label;
    webOsStatusPill.className = `ecp-pill ${ok ? 'ecp-pill--ok' : 'ecp-pill--warn'}`;
  };

  const setWebOsModeUi = (mode) => {
    webOsMode = mode === 'pin' ? 'pin' : 'prompt';
    const isPin = webOsMode === 'pin';
    if (webOsPromptRow) webOsPromptRow.hidden = isPin;
    if (webOsPinRow) webOsPinRow.hidden = !isPin;
    if (btnWebOsToggleMode) {
      btnWebOsToggleMode.textContent = isPin
        ? '← Volver a aviso "Aceptar" en pantalla'
        : '¿Tu TV muestra un código PIN de 8 dígitos?';
    }
  };

  const syncRoomChips = () => {
    if (!roomChipsBox || !roomInput) return;
    const current = roomInput.value.trim().toLowerCase();
    roomChipsBox.querySelectorAll('[data-room]').forEach((chip) => {
      const matches = chip.dataset.room.toLowerCase() === current;
      chip.classList.toggle('is-active', matches);
      chip.setAttribute('aria-pressed', String(matches));
    });
  };

  roomChipsBox?.addEventListener('click', (e) => {
    const chip = e.target.closest('[data-room]');
    if (!chip || !roomInput) return;
    haptic(10);
    roomInput.value = chip.dataset.room;
    syncRoomChips();
  });

  roomInput?.addEventListener('input', syncRoomChips);

  const updateSelectedBanner = () => {
    const kind = normalizeKind(deviceKindInput?.value);
    const isWebOs = kind === 'lg_webos';
    const isFireTv = kind === 'fire_tv';
    const isAndroidTv = kind === 'android_tv';
    if (selectedDot) {
      selectedDot.dataset.kind = kind;
      selectedDot.classList.toggle('wizard-brand-dot--webos', isWebOs);
      selectedDot.textContent = isWebOs ? '✨' : isAndroidTv ? '🤖' : isFireTv ? '🔥' : '📺';
    }
    if (selectedName) {
      selectedName.textContent =
        friendlyInput?.value ||
        (isWebOs
          ? 'LG webOS TV'
          : isAndroidTv
            ? 'Android TV / Izzi TV'
            : isFireTv
              ? 'Amazon Fire TV Stick'
              : 'Roku TV');
    }
    if (selectedMeta) {
      const brandLabel = isWebOs
        ? 'LG webOS'
        : isAndroidTv
          ? 'Android TV'
          : isFireTv
            ? 'Fire TV'
            : 'Roku TV';
      selectedMeta.textContent = `${brandLabel} · ${ipInput?.value || ''}`;
    }
    if (fireTvSection) fireTvSection.hidden = !isFireTv;
    if (fireTvAdbWrap) fireTvAdbWrap.hidden = !isFireTv;
    if (webOsCard) webOsCard.hidden = !isWebOs;
    if (androidTvCard) androidTvCard.hidden = !isAndroidTv;
    if (macLabel) macLabel.textContent = isFireTv ? 'MAC Wi-Fi (opcional)' : 'MAC Wi-Fi (WoWLAN)';
  };

  const applyWebOsPairResult = (res) => {
    if (res?.client_key && res.client_key !== '***paired***') {
      pairedWebOsKey = res.client_key;
    }
    if (typeof res?.port === 'number') {
      pairedWebOsPort = res.port;
    }
    if (typeof res?.use_ssl === 'boolean') {
      pairedWebOsSsl = res.use_ssl;
    }
    if (res?.sw_version) {
      pairedWebOsSwVersion = res.sw_version;
    }
    if (res?.mac && macInput) {
      macInput.value = res.mac;
    }
    if (res?.model_name && modelInput && !modelInput.value) {
      modelInput.value = res.model_name;
    }
    if (
      res?.friendly_name &&
      friendlyInput &&
      (!friendlyInput.value || friendlyInput.value === 'LG webOS TV')
    ) {
      friendlyInput.value = res.friendly_name;
    }
    updateSelectedBanner();
    setWebOsStatus(true, 'Vinculada ✓');
    if (webOsHint) {
      webOsHint.textContent = '¡Vinculación completada! Ahora elige la habitación y toca Guardar TV.';
    }
    haptic([12, 30, 12]);
    showToast('TV LG webOS vinculada correctamente');
  };

  // Mode A: Automatic 1-Touch Prompt on LG TV screen (waits up to 50s)
  const startWebOsPromptPairing = async (ip, { silent = false } = {}) => {
    const cleanIp = (ip || ipInput?.value || '').trim();
    if (!cleanIp) return;

    cancelWebOsPairingAttempt();
    setWebOsModeUi('prompt');
    const seq = ++webOsAttemptSeq;
    const controller = typeof AbortController !== 'undefined' ? new AbortController() : null;
    webOsAbortController = controller;

    setWebOsStatus(false, 'Esperando TV…');
    if (webOsHint) {
      webOsHint.innerHTML = 'Mira tu TV LG y pulsa <strong>Aceptar</strong> con tu control remoto…';
    }
    if (!silent) {
      showToast('Aviso enviado a tu TV LG — pulsa Aceptar');
    }

    try {
      const devId = deviceIdInput?.value.trim() || null;
      const res = await transport.startWebOsPairing(cleanIp, 'prompt', devId, {
        signal: controller?.signal,
      });
      if (seq !== webOsAttemptSeq) return;
      if (res?.paired) {
        applyWebOsPairResult(res);
      } else {
        setWebOsStatus(false, 'Reintentar');
      }
    } catch (err) {
      if (seq !== webOsAttemptSeq || controller?.signal.aborted) return;
      setWebOsStatus(false, 'Reintentar');
      if (webOsHint) {
        webOsHint.textContent =
          'No recibimos confirmación a tiempo. Pulsa "↻ Reintentar aviso en TV" o usa código PIN de 8 dígitos.';
      }
      if (!silent || err?.code !== 'REQUEST_TIMEOUT') {
        onRcaError(err);
      }
    }
  };

  // Mode B: 8-Digit PIN on LG TV screen
  const startWebOsPinPairing = async (ip, { silent = false } = {}) => {
    const cleanIp = (ip || ipInput?.value || '').trim();
    if (!cleanIp) return;

    cancelWebOsPairingAttempt();
    setWebOsModeUi('pin');
    if (webOsPinInput) webOsPinInput.value = '';
    const seq = ++webOsAttemptSeq;
    const controller = typeof AbortController !== 'undefined' ? new AbortController() : null;
    webOsAbortController = controller;

    setWebOsStatus(false, 'Mostrando PIN…');
    if (webOsHint) {
      webOsHint.textContent = 'Solicitando código PIN de 8 dígitos en tu TV LG…';
    }
    if (btnWebOsPinRetry) btnWebOsPinRetry.disabled = true;

    try {
      const devId = deviceIdInput?.value.trim() || null;
      const res = await transport.startWebOsPairing(cleanIp, 'pin', devId, {
        signal: controller?.signal,
      });
      if (seq !== webOsAttemptSeq) return;
      if (typeof res?.port === 'number') pairedWebOsPort = res.port;
      if (typeof res?.use_ssl === 'boolean') pairedWebOsSsl = res.use_ssl;

      if (res?.paired) {
        applyWebOsPairResult(res);
        return;
      }

      setWebOsStatus(false, 'PIN en TV');
      if (webOsHint) {
        webOsHint.textContent = 'Escribe el código PIN de 8 dígitos que aparece en tu TV LG:';
      }
      if (!silent) showToast('PIN de 8 dígitos mostrado en tu TV LG');
      webOsPinInput?.focus();
    } catch (err) {
      if (seq !== webOsAttemptSeq || controller?.signal.aborted) return;
      setWebOsStatus(false, 'Reintentar PIN');
      onRcaError(err);
    } finally {
      if (btnWebOsPinRetry) btnWebOsPinRetry.disabled = false;
    }
  };

  const verifyWebOsPinNow = async () => {
    const cleanIp = ipInput?.value.trim() || '';
    const pin = webOsPinInput?.value.trim() || '';
    if (!cleanIp || pin.length !== 8 || webOsPinVerifying) return;

    webOsPinVerifying = true;
    setWebOsStatus(false, 'Verificando…');
    try {
      const devId = deviceIdInput?.value.trim() || null;
      const res = await transport.verifyWebOsPin(cleanIp, pin, devId);
      if (res?.paired) {
        applyWebOsPairResult(res);
      } else {
        setWebOsStatus(false, 'PIN inválido');
      }
    } catch (err) {
      setWebOsStatus(false, 'PIN inválido');
      onRcaError(err);
      webOsPinInput?.select();
    } finally {
      webOsPinVerifying = false;
    }
  };

  btnWebOsRetryPrompt?.addEventListener('click', () => {
    haptic(10);
    startWebOsPromptPairing(ipInput?.value.trim(), { silent: false });
  });

  btnWebOsToggleMode?.addEventListener('click', () => {
    haptic(10);
    const cleanIp = ipInput?.value.trim();
    if (webOsMode === 'prompt') {
      startWebOsPinPairing(cleanIp, { silent: false });
    } else {
      startWebOsPromptPairing(cleanIp, { silent: false });
    }
  });

  btnWebOsPinRetry?.addEventListener('click', () => {
    haptic(10);
    startWebOsPinPairing(ipInput?.value.trim(), { silent: false });
  });

  // Auto-verify on 8th digit for LG webOS PIN!
  webOsPinInput?.addEventListener('input', () => {
    const digits = webOsPinInput.value.replace(/\D/g, '').slice(0, 8);
    if (webOsPinInput.value !== digits) webOsPinInput.value = digits;
    if (digits.length === 8 && !webOsPaired && !webOsPinVerifying) {
      verifyWebOsPinNow();
    }
  });

  const requestFireTvPin = async (ip, { silent = false } = {}) => {
    if (!ip) return;
    if (btnPinDisplay) btnPinDisplay.disabled = true;
    setPinStatus(false, 'Enviando PIN…');
    try {
      await transport.fireTvDisplayPin(ip);
      pinAutoRequestedForIp = ip;
      setPinStatus(false, 'Mira tu TV');
      if (pinHint) pinHint.textContent = 'Escribe los 4 números que aparecieron en la pantalla de tu TV:';
      if (!silent) showToast('PIN mostrado en tu TV');
      pinInput?.focus();
    } catch (err) {
      setPinStatus(false, 'Reintentar PIN');
      if (!silent) onRcaError(err);
    } finally {
      if (btnPinDisplay) btnPinDisplay.disabled = false;
    }
  };

  const verifyFireTvPin = async () => {
    const ip = ipInput?.value.trim() || '';
    const pin = pinInput?.value.trim() || '';
    if (!ip || pin.length !== 4) return;
    if (btnPinVerify) btnPinVerify.disabled = true;
    setPinStatus(false, 'Verificando…');
    try {
      const res = await transport.fireTvVerifyPin(ip, pin);
      if (fireTvTokenInput && res?.client_token) {
        fireTvTokenInput.value = res.client_token;
      }
      setPinStatus(true, 'Vinculado ✓');
      if (pinHint) pinHint.textContent = '¡Código aceptado! Ahora solo elige la habitación y guarda.';
      haptic([12, 30, 12]);
      showToast('Fire TV vinculado correctamente');
    } catch (err) {
      setPinStatus(false, 'PIN inválido');
      onRcaError(err);
    } finally {
      if (btnPinVerify) btnPinVerify.disabled = false;
    }
  };

  // Auto-verify on 4th digit!
  pinInput?.addEventListener('input', () => {
    const digits = pinInput.value.replace(/\D/g, '').slice(0, 4);
    if (pinInput.value !== digits) pinInput.value = digits;
    if (digits.length === 4 && !pinVerified) {
      verifyFireTvPin();
    }
  });

  btnPinDisplay?.addEventListener('click', () => {
    haptic(10);
    requestFireTvPin(ipInput?.value.trim());
  });

  btnPinVerify?.addEventListener('click', () => {
    haptic(10);
    verifyFireTvPin();
  });

  const isWebOsDeviceAlreadyPaired = (dev, matchedExisting) => {
    if (dev.paired === true || dev.has_client_key === true) return true;
    if (dev.requires_pairing === true || dev.requires_pin === true) return false;
    if (matchedExisting) {
      if (matchedExisting.webos_config?.client_key) return true;
      if (matchedExisting.capabilities?.requires_pairing_pin === false) return true;
    }
    return Boolean(dev.already_configured_id && dev.requires_pin === false);
  };

  const enterStep2WithDevice = (dev) => {
    cancelWebOsPairingAttempt();
    const kind = normalizeKind(dev.kind);
    // Never overwrite a device of a different kind
    const existingList = store.getState().devices || [];
    const matchedExisting = dev.already_configured_id
      ? existingList.find((d) => d.id === dev.already_configured_id && d.kind === kind)
      : null;

    if (deviceIdInput) deviceIdInput.value = matchedExisting?.id || '';
    if (deviceKindInput) deviceKindInput.value = kind;
    if (ipInput) ipInput.value = dev.ip || '';
    if (macInput) macInput.value = dev.mac || matchedExisting?.mac || '';
    if (serialInput) serialInput.value = dev.serial || matchedExisting?.serial || '';
    if (friendlyInput) friendlyInput.value = dev.friendly_name || matchedExisting?.friendly_name || '';
    if (modelInput) modelInput.value = dev.model_name || matchedExisting?.model_name || '';
    if (roomInput) roomInput.value = matchedExisting?.room || '';
    if (pinInput) pinInput.value = '';
    if (webOsPinInput) webOsPinInput.value = '';
    if (btnDeleteDevice) btnDeleteDevice.hidden = !matchedExisting;

    if (kind === 'fire_tv') {
      const hasToken = Boolean(matchedExisting && !dev.requires_pin);
      if (fireTvTokenInput) fireTvTokenInput.value = '';
      setPinStatus(hasToken, hasToken ? 'Ya vinculado ✓' : 'Pendiente');
      if (pinHint) {
        pinHint.textContent = hasToken
          ? 'Este Fire TV ya está vinculado; puedes cambiar su habitación o reenviar PIN.'
          : 'Enviamos un código a tu pantalla; escríbelo abajo para vincular.';
      }
      setAdbStatus(false, dev.adb_port_open ? 'ADB listo' : 'No vinculado');
      if (cecVolCheck) cecVolCheck.checked = false;
      if (wallPowerCheck) wallPowerCheck.checked = true;
    } else if (kind === 'lg_webos') {
      const existingCfg = dev.webos_config || matchedExisting?.webos_config || null;
      pairedWebOsKey = null;
      pairedWebOsPort = existingCfg?.port || dev.port || 3001;
      pairedWebOsSsl = existingCfg?.use_ssl !== undefined ? existingCfg.use_ssl : (dev.use_ssl ?? true);
      pairedWebOsSwVersion = existingCfg?.sw_version || dev.sw_version || null;
      const hasClientKey = isWebOsDeviceAlreadyPaired(dev, matchedExisting);

      setWebOsModeUi(existingCfg?.pairing_type === 'pin' && !hasClientKey ? 'pin' : 'prompt');
      setWebOsStatus(hasClientKey, hasClientKey ? 'Vinculada ✓' : 'Esperando TV…');
      if (webOsHint) {
        if (hasClientKey) {
          webOsHint.textContent =
            'Esta TV LG webOS ya está vinculada; puedes cambiar su habitación o volver a vincular si lo necesitas.';
        } else {
          webOsHint.innerHTML = 'Mira tu TV LG y pulsa <strong>Aceptar</strong> con tu control remoto…';
        }
      }
    } else if (kind === 'android_tv') {
      const alreadyPaired = Boolean(matchedExisting?.androidtv_config?.paired) || dev.requires_pin === false;
      setAndroidTvStatus(alreadyPaired, alreadyPaired ? 'Vinculado ✓' : 'Pendiente');
      if (androidTvPinInput) androidTvPinInput.value = '';
      if (androidTvHint) {
        androidTvHint.textContent = alreadyPaired
          ? 'Este Android TV / Izzi TV ya está vinculado. Puedes cambiar su habitación o volver a vincularlo.'
          : 'Pulsa "📺 Mostrar código" para ver el código de 6 caracteres en tu pantalla.';
      }
    }

    syncRoomChips();
    updateSelectedBanner();
    goToStep(2);

    // Auto-trigger pairing on TV so user has 0 extra taps!
    if (kind === 'fire_tv' && dev.requires_pin && dev.ip && pinAutoRequestedForIp !== dev.ip) {
      requestFireTvPin(dev.ip, { silent: true });
    } else if (kind === 'lg_webos' && !isWebOsDeviceAlreadyPaired(dev, matchedExisting) && dev.ip) {
      startWebOsPromptPairing(dev.ip, { silent: true });
    } else if (kind === 'android_tv' && !androidTvPaired && dev.ip) {
      requestAndroidTvPin(dev.ip, { silent: true });
    }
  };

  const renderDevices = (devices) => {
    if (!devicesList) return;
    if (!devices || devices.length === 0) {
      devicesList.innerHTML =
        '<p class="empty-state">No encontramos TVs encendidas en este momento. Enciende tu TV o usa <strong>Ingresar IP manualmente</strong> abajo.</p>';
      return;
    }

    const existingList = store.getState().devices || [];
    const newDevices = filterNewDiscoveredDevices(devices, existingList);
    if (newDevices.length === 0) {
      devicesList.innerHTML =
        '<p class="empty-state">Todas las TVs encontradas ya están agregadas. Si tu TV nueva no aparece, enciéndela o usa <strong>Ingresar IP manualmente</strong> abajo.</p>';
      return;
    }

    devicesList.replaceChildren();
    for (const dev of newDevices) {
      const kind = normalizeKind(dev.kind);
      const isWebOs = kind === 'lg_webos';
      const isFireTv = kind === 'fire_tv';
      const isAndroidTv = kind === 'android_tv';
      const matchedExisting = dev.already_configured_id
        ? existingList.find((d) => d.id === dev.already_configured_id && d.kind === kind)
        : null;

      const card = document.createElement('button');
      card.type = 'button';
      card.className = 'wizard-tv-card';
      card.dataset.kind = kind;

      let badgeText;
      if (isWebOs) {
        const paired = isWebOsDeviceAlreadyPaired(dev, matchedExisting);
        badgeText = paired ? 'LG webOS · Vinculada' : 'LG webOS · Toca para vincular';
      } else if (isAndroidTv) {
        badgeText = dev.requires_pin ? 'Android TV · Código en pantalla' : 'Android TV · Vinculado';
      } else if (isFireTv) {
        badgeText = dev.requires_pin ? 'Fire TV · PIN en pantalla' : 'Fire TV · Vinculado';
      } else {
        badgeText = dev.ecp_permissive ? 'Roku TV · Lista' : 'Roku TV · Revisar permisos';
      }

      const brandIcon = isWebOs ? '✨' : isAndroidTv ? '🤖' : isFireTv ? '🔥' : '📺';
      const brandDotClass = isWebOs ? 'wizard-brand-dot wizard-brand-dot--webos' : 'wizard-brand-dot';
      const fallbackName = isWebOs
        ? 'LG webOS TV'
        : isAndroidTv
          ? 'Android TV / Izzi TV'
          : isFireTv
            ? 'Amazon Fire TV Stick'
            : 'Roku TV';

      card.innerHTML = `
        <div class="wizard-tv-card__left">
          <span class="${brandDotClass}" data-kind="${kind}" aria-hidden="true">${brandIcon}</span>
          <div class="wizard-tv-card__text">
            <span class="wizard-tv-card__name">${escapeHtml(dev.friendly_name || fallbackName)}</span>
            <span class="wizard-tv-card__sub">${escapeHtml(badgeText)} · ${escapeHtml(dev.ip)}</span>
          </div>
        </div>
        <span class="wizard-tv-card__arrow" aria-hidden="true">→</span>
      `;

      card.addEventListener('click', () => {
        haptic(10);
        enterStep2WithDevice(dev);
      });
      devicesList.appendChild(card);
    }
  };

  const runScan = async (manualIp = null) => {
    if (btnScan) btnScan.disabled = true;
    if (btnProbeIp) btnProbeIp.disabled = true;
    if (devicesList) {
      devicesList.innerHTML = '<p class="empty-state">Buscando Roku TV, Fire TV y LG webOS en tu Wi-Fi…</p>';
    }
    try {
      const res = await transport.scanSetup(manualIp);
      const found = res?.devices || [];
      if (manualIp && found.length === 1) {
        enterStep2WithDevice(found[0]);
      } else if (manualIp && found.length === 0) {
        // Allow continuing manually even if TV is currently sleeping or firewall blocks multicast
        const fallbackName =
          manualKind === 'lg_webos'
            ? 'LG webOS TV'
            : manualKind === 'android_tv'
              ? 'Android TV / Izzi TV'
              : manualKind === 'fire_tv'
                ? 'Amazon Fire TV Stick'
                : 'Roku TV';
        enterStep2WithDevice({
          kind: manualKind,
          ip: manualIp,
          friendly_name: fallbackName,
          requires_pin: manualKind === 'fire_tv' || manualKind === 'lg_webos',
        });
      } else {
        renderDevices(found);
      }
    } catch (err) {
      renderDevices([]);
      onRcaError(err);
    } finally {
      if (btnScan) btnScan.disabled = false;
      if (btnProbeIp) btnProbeIp.disabled = false;
    }
  };

  const openSetup = async ({ mode = 'add', autoScan = true, openAdb = false } = {}) => {
    pinAutoRequestedForIp = '';
    cancelWebOsPairingAttempt();
    if (manualDetails) manualDetails.open = false;
    if (advancedDetails) advancedDetails.open = Boolean(openAdb);

    if (mode === 'edit') {
      const state = store.getState();
      const activeDev =
        state.devices.find((d) => d.id === state.active_device_id) || state.devices[0] || null;
      if (activeDev) {
        if (titleEl) titleEl.textContent = 'Editar TV y Habitación';
        if (descEl) descEl.textContent = 'Cambia la habitación, vincula tu TV o agrega otra.';
        enterStep2WithDevice({
          kind: activeDev.kind,
          ip: activeDev.ip,
          mac: activeDev.mac,
          serial: activeDev.serial,
          friendly_name: activeDev.friendly_name,
          model_name: activeDev.model_name,
          already_configured_id: activeDev.id,
          webos_config: activeDev.webos_config || null,
          requires_pin:
            (activeDev.kind === 'fire_tv' || activeDev.kind === 'lg_webos') &&
            Boolean(activeDev.capabilities?.requires_pairing_pin),
          adb_port_open: activeDev.capabilities?.supports_adb_telemetry,
        });
        openModal(dialogSetup);
        return;
      }
    }

    if (titleEl) titleEl.textContent = 'Agregar una TV';
    if (descEl) descEl.textContent = 'Elige tu TV en 2 toques y dale un nombre de habitación.';
    goToStep(1);
    openModal(dialogSetup);
    if (autoScan) {
      runScan(null);
    }
  };

  btnOpenSetup?.addEventListener('click', () => {
    haptic(10);
    openSetup({ mode: 'edit', autoScan: false });
  });

  btnBackStep1?.addEventListener('click', () => {
    haptic(8);
    goToStep(1);
    runScan(null);
  });

  btnScan?.addEventListener('click', () => {
    haptic(10);
    runScan(null);
  });

  btnProbeIp?.addEventListener('click', () => {
    const manualIp = manualIpInput?.value.trim();
    if (!manualIp) {
      showToast('Ingresa una IP local (ej. 192.168.1.105)', { error: true });
      return;
    }
    haptic(10);
    runScan(manualIp);
  });

  btnAdbConnect?.addEventListener('click', async () => {
    const ip = ipInput?.value.trim() || '';
    if (!ip) return;
    haptic(12);
    btnAdbConnect.disabled = true;
    setAdbStatus(false, 'Autoriza en la TV…');
    try {
      await transport.fireTvConnectAdb(ip);
      setAdbStatus(true, 'ADB vinculado ✓');
      showToast('ADB :5555 autorizado');
    } catch (err) {
      setAdbStatus(false, 'Pendiente RSA');
      onRcaError(err);
    } finally {
      btnAdbConnect.disabled = false;
    }
  });

  btnDeleteDevice?.addEventListener('click', async () => {
    const id = deviceIdInput?.value.trim();
    if (!id) return;
    haptic(14);

    const room = roomInput?.value.trim() || '';
    const name = friendlyInput?.value.trim() || selectedName?.textContent?.trim() || 'esta TV';
    const label = room ? `${room} · ${name}` : name;

    const confirmed = await confirmDelete({
      title: `¿Eliminar TV "${label}"?`,
      description: `Se quitará "${name}"${room ? ` (${room})` : ''} de tu Hub. Podrás volver a vincularla cuando quieras.`,
      confirmLabel: 'Eliminar TV',
    });
    if (!confirmed) return;

    btnDeleteDevice.disabled = true;
    try {
      const res = await transport.deleteDevice(id);
      if (res?.devices) store.setDevices(res);
      showToast('TV eliminada');
      if (!res?.devices?.length) {
        if (titleEl) titleEl.textContent = 'Configurar tu TV';
        if (descEl) descEl.textContent = 'No quedan televisores vinculados. Elige tu TV en tu Wi-Fi.';
        goToStep(1);
        runScan(null);
      } else {
        if (dialogSetup?.open) dialogSetup.close();
        onSaved?.();
      }
    } catch (err) {
      onRcaError(err);
    } finally {
      btnDeleteDevice.disabled = false;
    }
  });

  step2Form?.addEventListener('submit', async (e) => {
    e.preventDefault();
    cancelWebOsPairingAttempt();
    const kind = normalizeKind(deviceKindInput?.value);
    const ip = ipInput?.value.trim() || '';
    const room = roomInput?.value.trim() || '';
    if (!ip || !room) {
      showToast('Elige una habitación para continuar', { error: true });
      return;
    }

    const payload = {
      id: deviceIdInput?.value.trim() || null,
      kind,
      ip,
      mac: macInput?.value.trim() || null,
      serial: serialInput?.value.trim() || null,
      friendly_name: friendlyInput?.value.trim() || null,
      model_name: modelInput?.value.trim() || null,
      room,
    };

    if (kind === 'fire_tv') {
      const token = fireTvTokenInput?.value.trim() || null;
      const cecVol = Boolean(cecVolCheck?.checked);
      const adbEnabled = adbAuthorized || cecVol;
      const protocolMode = adbEnabled && (token || pinVerified)
        ? 'hybrid'
        : adbEnabled
          ? 'adb_only'
          : 'lightning_pin';
      payload.firetv_config = {
        protocol_mode: protocolMode,
        client_token: token,
        adb_enabled: adbEnabled,
        adb_authorized: adbAuthorized,
        cec_volume_enabled: cecVol,
        wall_power_confirmed: Boolean(wallPowerCheck?.checked),
      };
    } else if (kind === 'lg_webos') {
      payload.webos_config = {
        client_key: pairedWebOsKey || null,
        port: pairedWebOsPort || 3001,
        use_ssl: pairedWebOsSsl !== false,
        pairing_type: webOsMode === 'pin' ? 'pin' : 'prompt',
      };
      if (pairedWebOsSwVersion) {
        payload.webos_config.sw_version = pairedWebOsSwVersion;
      }
    } else if (kind === 'android_tv') {
      payload.androidtv_config = {
        paired: Boolean(androidTvPaired),
        control_port: 6466,
        pairing_port: 6467,
      };
    }

    if (btnSave) btnSave.disabled = true;
    try {
      const res = await transport.saveSetup(payload);
      if (res?.devices) store.setDevices(res);
      const status = res?.status;
      store.patchTv({
        device_kind: status?.device_kind || kind,
        tv_ip: status?.ip || ip,
        tv_location: status?.room || room,
        tv_name: status?.friendly_name || friendlyInput?.value || store.getState().tv.tv_name,
        capabilities: status?.capabilities || store.getState().tv.capabilities,
      });

      if (doneTitle) doneTitle.textContent = `¡${room} lista para controlar!`;
      if (doneSub) {
        doneSub.textContent = `${status?.friendly_name || friendlyInput?.value || 'Tu TV'} quedó guardada y activa en tu Hub.`;
      }
      haptic([12, 30, 12]);
      goToStep(3);
      onSaved?.();
    } catch (err) {
      onRcaError(err);
    } finally {
      if (btnSave) btnSave.disabled = false;
    }
  });

  btnAddAnother?.addEventListener('click', () => {
    haptic(10);
    openSetup({ mode: 'add', autoScan: true });
  });

  btnFinish?.addEventListener('click', () => {
    haptic(10);
    if (dialogSetup?.open) dialogSetup.close();
  });

  const checkFirstRun = async () => {
    try {
      const [status, devList] = await Promise.all([
        transport.getSetupStatus(),
        transport.getDevices().catch(() => null),
      ]);
      if (devList?.devices) store.setDevices(devList);
      if (status?.room || status?.capabilities) {
        store.patchTv({
          device_kind: status.device_kind || store.getState().tv.device_kind,
          tv_location: status.room || store.getState().tv.tv_location,
          capabilities: status.capabilities || store.getState().tv.capabilities,
        });
      }
      if (status && (!status.configured || !status.room)) {
        await openSetup({ mode: 'add', autoScan: true });
      }
    } catch {
      // Non-fatal on boot
    }
  };

  return { openSetup, checkFirstRun };
}

function normalizeIp(ip) {
  return typeof ip === 'string' ? ip.trim().toLowerCase() : '';
}

function normalizeMac(mac) {
  return typeof mac === 'string' ? mac.trim().replaceAll('-', ':').toLowerCase() : '';
}

/**
 * Filters out already-saved/configured TVs from a LAN discovery scan
 * by matching `already_configured_id`, IP, or non-empty MAC address (case-insensitively).
 */
export function filterNewDiscoveredDevices(scannedDevices, savedDevices) {
  const saved = (Array.isArray(savedDevices) ? savedDevices : []).filter(
    (d) => d && d.configured !== false
  );
  const savedIps = new Set(saved.map((d) => normalizeIp(d.ip)).filter(Boolean));
  const savedMacs = new Set(saved.map((d) => normalizeMac(d.mac)).filter(Boolean));

  return (Array.isArray(scannedDevices) ? scannedDevices : []).filter((dev) => {
    if (!dev) return false;
    if (dev.already_configured_id) return false;
    const ip = normalizeIp(dev.ip);
    if (ip && savedIps.has(ip)) return false;
    const mac = normalizeMac(dev.mac);
    if (mac && savedMacs.has(mac)) return false;
    return true;
  });
}

function escapeHtml(str) {
  return String(str)
    .replaceAll('&', '&amp;')
    .replaceAll('<', '&lt;')
    .replaceAll('>', '&gt;')
    .replaceAll('"', '&quot;')
    .replaceAll("'", '&#39;');
}
