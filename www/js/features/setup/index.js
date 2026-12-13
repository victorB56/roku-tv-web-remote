import { haptic, showToast } from '../../shared/store.js';
import { openModal } from '../../shared/dialog.js';

/**
 * Guided 3-Step Initial Setup Wizard (Zero-Clutter Onboarding):
 * Step 1: Auto-scan Wi-Fi & tap your Roku TV or Fire TV Stick
 * Step 2: Tap Room (+ auto-display & auto-verify 4-digit PIN on Fire TV)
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
  const macInput = document.getElementById('setup-mac-input');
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

  const goToStep = (step) => {
    currentStep = step;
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
    manualKind = kind === 'fire_tv' ? 'fire_tv' : 'roku_ecp';
    btnKindRoku?.classList.toggle('is-active', manualKind === 'roku_ecp');
    btnKindRoku?.setAttribute('aria-pressed', String(manualKind === 'roku_ecp'));
    btnKindFireTv?.classList.toggle('is-active', manualKind === 'fire_tv');
    btnKindFireTv?.setAttribute('aria-pressed', String(manualKind === 'fire_tv'));
  };

  btnKindRoku?.addEventListener('click', () => {
    haptic(8);
    setManualKind('roku_ecp');
  });
  btnKindFireTv?.addEventListener('click', () => {
    haptic(8);
    setManualKind('fire_tv');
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
    const kind = deviceKindInput?.value || 'roku_ecp';
    const isFireTv = kind === 'fire_tv';
    if (selectedDot) {
      selectedDot.dataset.kind = kind;
      selectedDot.textContent = isFireTv ? '🔥' : '📺';
    }
    if (selectedName) {
      selectedName.textContent = friendlyInput?.value || (isFireTv ? 'Amazon Fire TV Stick' : 'Roku TV');
    }
    if (selectedMeta) {
      selectedMeta.textContent = `${isFireTv ? 'Fire TV' : 'Roku TV'} · ${ipInput?.value || ''}`;
    }
    if (fireTvSection) fireTvSection.hidden = !isFireTv;
    if (fireTvAdbWrap) fireTvAdbWrap.hidden = !isFireTv;
    if (macLabel) macLabel.textContent = isFireTv ? 'MAC Wi-Fi (opcional)' : 'MAC Wi-Fi (WoWLAN)';
  };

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

  const enterStep2WithDevice = (dev) => {
    const kind = dev.kind === 'fire_tv' ? 'fire_tv' : 'roku_ecp';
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
    }

    syncRoomChips();
    updateSelectedBanner();
    goToStep(2);

    // Auto-trigger PIN on TV for new Fire TV sticks so user has 0 extra taps!
    if (kind === 'fire_tv' && dev.requires_pin && dev.ip && pinAutoRequestedForIp !== dev.ip) {
      requestFireTvPin(dev.ip, { silent: true });
    }
  };

  const renderDevices = (devices) => {
    if (!devicesList) return;
    if (!devices || devices.length === 0) {
      devicesList.innerHTML =
        '<p class="empty-state">No encontramos TVs encendidas en este momento. Enciende tu TV o usa <strong>Ingresar IP manualmente</strong> abajo.</p>';
      return;
    }

    devicesList.replaceChildren();
    for (const dev of devices) {
      const kind = dev.kind === 'fire_tv' ? 'fire_tv' : 'roku_ecp';
      const isFireTv = kind === 'fire_tv';

      const card = document.createElement('button');
      card.type = 'button';
      card.className = 'wizard-tv-card';
      card.dataset.kind = kind;

      const badgeText = isFireTv
        ? dev.requires_pin
          ? 'Fire TV · PIN en pantalla'
          : 'Fire TV · Vinculado'
        : dev.ecp_permissive
          ? 'Roku TV · Lista'
          : 'Roku TV · Revisar permisos';

      card.innerHTML = `
        <div class="wizard-tv-card__left">
          <span class="wizard-brand-dot" data-kind="${kind}" aria-hidden="true">${isFireTv ? '🔥' : '📺'}</span>
          <div class="wizard-tv-card__text">
            <span class="wizard-tv-card__name">${escapeHtml(dev.friendly_name || (isFireTv ? 'Amazon Fire TV Stick' : 'Roku TV'))}</span>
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
      devicesList.innerHTML = '<p class="empty-state">Buscando Roku TV y Fire TV Stick en tu Wi-Fi…</p>';
    }
    try {
      const res = await transport.scanSetup(manualIp);
      const found = res?.devices || [];
      if (manualIp && found.length === 1) {
        enterStep2WithDevice(found[0]);
      } else if (manualIp && found.length === 0) {
        // Allow continuing manually even if TV is currently sleeping
        enterStep2WithDevice({
          kind: manualKind,
          ip: manualIp,
          friendly_name: manualKind === 'fire_tv' ? 'Amazon Fire TV Stick' : 'Roku TV',
          requires_pin: manualKind === 'fire_tv',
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
    if (manualDetails) manualDetails.open = false;
    if (advancedDetails) advancedDetails.open = Boolean(openAdb);

    if (mode === 'edit') {
      const state = store.getState();
      const activeDev =
        state.devices.find((d) => d.id === state.active_device_id) || state.devices[0] || null;
      if (activeDev) {
        if (titleEl) titleEl.textContent = 'Editar TV y Habitación';
        if (descEl) descEl.textContent = 'Cambia la habitación, vincula ADB o agrega otra TV.';
        enterStep2WithDevice({
          kind: activeDev.kind,
          ip: activeDev.ip,
          mac: activeDev.mac,
          serial: activeDev.serial,
          friendly_name: activeDev.friendly_name,
          model_name: activeDev.model_name,
          already_configured_id: activeDev.id,
          requires_pin: activeDev.kind === 'fire_tv' && activeDev.capabilities?.requires_pairing_pin,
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
    btnDeleteDevice.disabled = true;
    try {
      const res = await transport.deleteDevice(id);
      if (res?.devices) store.setDevices(res);
      if (dialogSetup?.open) dialogSetup.close();
      showToast('TV eliminada');
      onSaved?.();
    } catch (err) {
      onRcaError(err);
    } finally {
      btnDeleteDevice.disabled = false;
    }
  });

  step2Form?.addEventListener('submit', async (e) => {
    e.preventDefault();
    const kind = deviceKindInput?.value || 'roku_ecp';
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

function escapeHtml(str) {
  return String(str)
    .replaceAll('&', '&amp;')
    .replaceAll('<', '&lt;')
    .replaceAll('>', '&gt;')
    .replaceAll('"', '&quot;')
    .replaceAll("'", '&#39;');
}
