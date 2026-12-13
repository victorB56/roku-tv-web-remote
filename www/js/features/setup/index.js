import { haptic, showToast } from '../../shared/store.js';
import { openModal } from '../../shared/dialog.js';

/**
 * Setup Inicial & Room Selector slice:
 * - Automatically opens on first run when `GET /api/setup/status` returns `configured: false`
 * - Can be reopened anytime from the top-bar `⚙` button
 * - Scans LAN for Roku TVs (or probes manual IP), checks ECP permissive mode, and persists room
 */
export function initSetupFeature({ transport, store, onRcaError, onSaved }) {
  const btnOpenSetup = document.getElementById('btn-open-setup');
  const dialogSetup = document.getElementById('dialog-setup');
  const btnScan = document.getElementById('btn-setup-scan');
  const devicesList = document.getElementById('setup-devices-list');
  const manualIpInput = document.getElementById('setup-manual-ip');
  const btnProbeIp = document.getElementById('btn-setup-probe-ip');

  const formSave = document.getElementById('form-setup-save');
  const serialInput = document.getElementById('setup-serial');
  const friendlyInput = document.getElementById('setup-friendly-name');
  const modelInput = document.getElementById('setup-model-name');
  const roomChipsBox = document.getElementById('setup-room-chips');
  const roomInput = document.getElementById('setup-room-input');
  const ipInput = document.getElementById('setup-ip-input');
  const macInput = document.getElementById('setup-mac-input');
  const btnSave = document.getElementById('btn-setup-save');

  let selectedIp = '';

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

  const selectDevice = (dev) => {
    selectedIp = dev.ip || '';
    if (ipInput) ipInput.value = dev.ip || '';
    if (macInput && dev.mac) macInput.value = dev.mac;
    if (serialInput) serialInput.value = dev.serial || '';
    if (friendlyInput) friendlyInput.value = dev.friendly_name || '';
    if (modelInput) modelInput.value = dev.model_name || '';

    devicesList?.querySelectorAll('.setup-device-card').forEach((card) => {
      card.classList.toggle('is-selected', card.dataset.ip === selectedIp);
    });
  };

  const renderDevices = (devices) => {
    if (!devicesList) return;
    if (!devices || devices.length === 0) {
      devicesList.innerHTML = '<p class="empty-state">No se encontraron Roku TVs activas. Si está dormida, ingresa su IP manualmente abajo.</p>';
      return;
    }

    devicesList.innerHTML = '';
    devices.forEach((dev, idx) => {
      const btn = document.createElement('button');
      btn.type = 'button';
      btn.className = 'setup-device-card';
      btn.dataset.ip = dev.ip;
      if (dev.ip === selectedIp || (!selectedIp && idx === 0)) {
        btn.classList.add('is-selected');
      }

      const ecpBadgeClass = dev.ecp_permissive ? 'ecp-pill--ok' : 'ecp-pill--warn';
      const ecpLabel = dev.ecp_permissive ? 'ECP Permisivo' : `ECP ${dev.ecp_mode} (requiere Permisivo)`;

      btn.innerHTML = `
        <div class="setup-device-card__top">
          <strong>${escapeHtml(dev.friendly_name || 'Roku TV')}</strong>
          <span class="ecp-pill ${ecpBadgeClass}">${escapeHtml(ecpLabel)}</span>
        </div>
        <div class="setup-device-card__meta">
          <span>${escapeHtml(dev.ip)}</span> ·
          <span>${escapeHtml(dev.model_name || 'Roku')}</span> ·
          <span>${dev.rtt_ms} ms</span>
        </div>
        ${dev.mac ? `<div class="setup-device-card__meta">MAC: ${escapeHtml(dev.mac)} · Serial: ${escapeHtml(dev.serial || '—')}</div>` : ''}
      `;

      btn.addEventListener('click', () => {
        haptic(10);
        selectDevice(dev);
      });
      devicesList.appendChild(btn);
    });

    if (!selectedIp && devices[0]) {
      selectDevice(devices[0]);
    }
  };

  const runScan = async (manualIp = null) => {
    if (btnScan) btnScan.disabled = true;
    if (btnProbeIp) btnProbeIp.disabled = true;
    if (devicesList) {
      devicesList.innerHTML = '<p class="empty-state">Escaneando red local en busca de Roku TV…</p>';
    }
    try {
      const res = await transport.scanSetup(manualIp);
      renderDevices(res?.devices || []);
    } catch (err) {
      renderDevices([]);
      onRcaError(err);
    } finally {
      if (btnScan) btnScan.disabled = false;
      if (btnProbeIp) btnProbeIp.disabled = false;
    }
  };

  const openSetup = async ({ autoScan = true } = {}) => {
    try {
      const status = await transport.getSetupStatus();
      if (status) {
        if (ipInput && status.ip) {
          ipInput.value = status.ip;
          selectedIp = status.ip;
        }
        if (macInput && status.mac) macInput.value = status.mac;
        if (serialInput && status.serial) serialInput.value = status.serial;
        if (friendlyInput && status.friendly_name) friendlyInput.value = status.friendly_name;
        if (modelInput && status.model_name) modelInput.value = status.model_name;
        if (roomInput && status.room) roomInput.value = status.room;
        syncRoomChips();
      }
    } catch {
      // Ignore prefill errors
    }

    openModal(dialogSetup);
    if (autoScan) {
      runScan(null);
    }
  };

  btnOpenSetup?.addEventListener('click', () => {
    haptic(10);
    openSetup({ autoScan: true });
  });

  btnScan?.addEventListener('click', () => {
    haptic(12);
    runScan(null);
  });

  btnProbeIp?.addEventListener('click', () => {
    const manualIp = manualIpInput?.value.trim();
    if (!manualIp) {
      showToast('Ingresa una IP privada (ej. 192.168.1.100)', { error: true });
      return;
    }
    haptic(12);
    runScan(manualIp);
  });

  formSave?.addEventListener('submit', async (e) => {
    e.preventDefault();
    const ip = ipInput?.value.trim() || '';
    const room = roomInput?.value.trim() || '';
    if (!ip || !room) {
      showToast('Indica la IP de la TV y la habitación', { error: true });
      return;
    }

    if (btnSave) btnSave.disabled = true;
    try {
      const res = await transport.saveSetup({
        ip,
        mac: macInput?.value.trim() || null,
        serial: serialInput?.value.trim() || null,
        friendly_name: friendlyInput?.value.trim() || null,
        model_name: modelInput?.value.trim() || null,
        room,
      });

      const status = res?.status;
      store.patchTv({
        tv_ip: status?.ip || ip,
        tv_location: status?.room || room,
        tv_name: status?.friendly_name || store.getState().tv.tv_name,
      });

      if (dialogSetup?.open) dialogSetup.close();
      haptic([12, 30, 12]);
      showToast(`TV configurada en "${room}"`);
      onSaved?.();
    } catch (err) {
      onRcaError(err);
    } finally {
      if (btnSave) btnSave.disabled = false;
    }
  });

  const checkFirstRun = async () => {
    try {
      const status = await transport.getSetupStatus();
      if (status?.room) {
        store.patchTv({ tv_location: status.room });
      }
      if (status && (!status.configured || !status.room)) {
        await openSetup({ autoScan: true });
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
