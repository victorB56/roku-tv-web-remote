import { haptic, showToast } from '../../shared/store.js';
import { openModal } from '../../shared/dialog.js';

const RCA_SEVERITY = {
  ECP_PERMISSION_LIMITED: 'danger',
  RFC1918_SECURITY_REJECT: 'danger',
  TV_DEEP_SLEEP_WOWLAN: 'warn',
  MACRO_GUARD_ROKU_HOME: 'warn',
  KEY_HOLD_WATCHDOG_CUT: 'warn',
  SSDP_MULTICAST_BLOCKED: 'info',
  DHCP_IP_DRIFT_HEALED: 'info',
  FIRETV_PIN_REQUIRED: 'danger',
  FIRETV_PIN_INVALID: 'warn',
  FIRETV_USB_POWER_SUSPECTED: 'warn',
  FIRETV_ADB_UNAUTHORIZED: 'warn',
  FIRETV_REQUEST_FAILED: 'danger',
  FIRETV_VOLUME_UNSUPPORTED: 'info',
  FIRETV_VEGA_OS_UNSUPPORTED: 'danger',
  WEBOS_PAIRING_REQUIRED: 'danger',
  WEBOS_PAIRING_REJECTED: 'danger',
  WEBOS_PIN_INVALID: 'warn',
  WEBOS_MOBILE_TV_ON_DISABLED: 'warn',
  WEBOS_TLS_HANDSHAKE_FAILED: 'danger',
  WEBOS_WS_DISCONNECTED: 'warn',
  FEATURE_UNSUPPORTED_FOR_DEVICE: 'warn',
};

const DEVICE_KIND_LABELS = {
  roku_ecp: 'Roku TV',
  fire_tv: 'Fire TV Stick',
  lg_webos: 'LG webOS TV',
};

const PROTOCOL_MODE_LABELS = {
  ecp_8060: 'ECP :8060',
  lightning_pin: 'Lightning :8080 (PIN)',
  firetv_lightning_8080: 'Lightning :8080 (PIN)',
  adb_only: 'ADB :5555',
  firetv_adb_5555: 'ADB :5555',
  hybrid: 'Híbrido :8080 + ADB :5555',
  firetv_hybrid: 'Híbrido :8080 + ADB :5555',
  webos_wss_3001: 'SSAP WSS :3001',
  webos_ws_3000: 'SSAP WS :3000',
  webos_ssap_wss: 'SSAP WSS :3001',
  webos_ssap_ws: 'SSAP WS :3000',
};

/**
 * Diagnostics RCA & QR LAN slice:
 * - Guided RCA Alert Banner (HTTP 403 / Deep Sleep WoWLAN / HomeScreenGuard / DHCP drift)
 * - Live `/api/diagnostics` telemetry table & circular incident log
 * - Rediscover TV (`POST /api/discover`)
 * - QR LAN modal rendering `/api/lan-info` SVG safely
 */
export function initDiagnosticsFeature({ transport, store, onRcaError, onOpenSetup }) {
  // RCA Banner elements
  const banner = document.getElementById('rca-banner');
  const bannerCode = document.getElementById('rca-banner-code');
  const bannerTitle = document.getElementById('rca-banner-title');
  const bannerRemediation = document.getElementById('rca-banner-remediation');
  const bannerEvidence = document.getElementById('rca-banner-evidence');
  const bannerCta = document.getElementById('rca-banner-cta');
  const bannerDismiss = document.getElementById('rca-banner-dismiss');

  // Diagnostics panel elements
  const diagTvIp = document.getElementById('diag-tv-ip');
  const diagRtt = document.getElementById('diag-rtt');
  const diagDeviceProtocol = document.getElementById('diag-device-protocol');
  const diagEcpMode = document.getElementById('diag-ecp-mode');
  const diagPowerMode = document.getElementById('diag-power-mode');
  const diagDiscovery = document.getElementById('diag-discovery-method');
  const diagClientsCache = document.getElementById('diag-clients-cache');
  const incidentsCount = document.getElementById('diag-incidents-count');
  const incidentsList = document.getElementById('diag-incidents-list');
  const btnRefresh = document.getElementById('btn-diag-refresh');
  const btnDiscover = document.getElementById('btn-discover-now');

  // QR LAN Modal elements
  const btnOpenQr = document.getElementById('btn-open-qr');
  const dialogQr = document.getElementById('dialog-qr');
  const qrSvgContainer = document.getElementById('qr-svg-container');
  const qrUrlText = document.getElementById('qr-url-text');
  const qrTvMeta = document.getElementById('qr-tv-meta');
  const btnCopyUrl = document.getElementById('btn-copy-lan-url');

  let cachedLanUrl = '';

  const renderBanner = () => {
    if (!banner) return;
    const alert = store.getState().activeRcaAlert;
    if (!alert) {
      banner.hidden = true;
      return;
    }

    const code = alert.code || 'RCA_ALERT';
    const severity = RCA_SEVERITY[code] || 'warn';
    banner.dataset.severity = severity;
    banner.hidden = false;

    if (bannerCode) bannerCode.textContent = code;
    if (bannerTitle) bannerTitle.textContent = alert.root_cause || 'Diagnóstico RCA';
    if (bannerRemediation) bannerRemediation.textContent = alert.remediation || '';
    if (bannerEvidence) {
      bannerEvidence.textContent = alert.evidence ? `Evidencia: ${alert.evidence}` : '';
      bannerEvidence.hidden = !alert.evidence;
    }
    if (bannerCta) {
      if (code === 'TV_DEEP_SLEEP_WOWLAN') {
        bannerCta.hidden = false;
        bannerCta.textContent = 'Encender (WoWLAN)';
        bannerCta.dataset.action = 'wake';
      } else if (code === 'WEBOS_MOBILE_TV_ON_DISABLED' || code === 'WEBOS_WS_DISCONNECTED') {
        bannerCta.hidden = false;
        bannerCta.textContent = 'Reintentar Encendido (WoL)';
        bannerCta.dataset.action = 'wake';
      } else if (
        code === 'WEBOS_PAIRING_REQUIRED' ||
        code === 'WEBOS_PAIRING_REJECTED' ||
        code === 'WEBOS_PIN_INVALID'
      ) {
        bannerCta.hidden = false;
        bannerCta.textContent = 'Vincular TV LG';
        bannerCta.dataset.action = 'setup-pin';
      } else if (code === 'FIRETV_PIN_REQUIRED' || code === 'FIRETV_PIN_INVALID') {
        bannerCta.hidden = false;
        bannerCta.textContent = 'Vincular PIN';
        bannerCta.dataset.action = 'setup-pin';
      } else if (code === 'FIRETV_ADB_UNAUTHORIZED') {
        bannerCta.hidden = false;
        bannerCta.textContent = 'Autorizar ADB';
        bannerCta.dataset.action = 'setup-adb';
      } else {
        bannerCta.hidden = true;
        bannerCta.dataset.action = '';
      }
    }
  };

  bannerDismiss?.addEventListener('click', () => {
    store.setRcaAlert(null);
  });

  bannerCta?.addEventListener('click', async () => {
    haptic(16);
    const action = bannerCta.dataset.action;
    if (action === 'setup-pin') {
      store.setRcaAlert(null);
      onOpenSetup?.({ openAdb: false });
      return;
    }
    if (action === 'setup-adb') {
      store.setRcaAlert(null);
      onOpenSetup?.({ openAdb: true });
      return;
    }

    showToast('Enviando Magic Packet WoWLAN (hasta 10 s)…');
    try {
      await transport.setPower('on');
      store.setRcaAlert(null);
      showToast('TV encendida');
    } catch (err) {
      onRcaError(err);
    }
  });

  const renderDiagnostics = () => {
    const diag = store.getState().diagnostics;
    if (!diag) return;

    if (diagTvIp) diagTvIp.textContent = diag.tv_ip || 'No resuelta';
    if (diagRtt) diagRtt.textContent = typeof diag.rtt_ms === 'number' ? `${diag.rtt_ms} ms` : '—';
    if (diagDeviceProtocol) {
      const kindLabel = DEVICE_KIND_LABELS[diag.device_kind] || diag.device_kind || 'Roku TV';
      const protoLabel = PROTOCOL_MODE_LABELS[diag.protocol_mode] || diag.protocol_mode || 'ECP :8060';
      diagDeviceProtocol.textContent = `${kindLabel} · ${protoLabel}`;
    }
    if (diagEcpMode) {
      diagEcpMode.textContent = diag.pairing_status || diag.ecp_mode || '—';
    }
    if (diagPowerMode) diagPowerMode.textContent = diag.power_mode || (diag.online ? 'PowerOn' : 'Offline');
    if (diagDiscovery) diagDiscovery.textContent = diag.discovery_method || '—';
    if (diagClientsCache) {
      const sse = diag.sse_clients ?? 0;
      const icons = diag.icon_cache_count ?? 0;
      diagClientsCache.textContent = `${sse} SSE · ${icons} iconos`;
    }

    const incidents = Array.isArray(diag.incidents) ? diag.incidents : [];
    if (incidentsCount) incidentsCount.textContent = String(incidents.length);

    if (!incidentsList) return;
    if (!incidents.length) {
      incidentsList.innerHTML = '<p class="helper-text">Sin incidentes registrados. Todo operando con normalidad.</p>';
      return;
    }

    incidentsList.replaceChildren();
    for (const inc of [...incidents].reverse()) {
      const item = document.createElement('article');
      item.className = 'incident-item';

      const top = document.createElement('div');
      top.className = 'incident-item__top';

      const codeSpan = document.createElement('span');
      codeSpan.className = 'incident-item__code';
      const roomTag = inc.device_room ? ` · ${inc.device_room}` : '';
      codeSpan.textContent = `${inc.code} · ${inc.layer || ''}${roomTag}`;

      const timeSpan = document.createElement('span');
      timeSpan.className = 'incident-item__time';
      timeSpan.textContent = inc.timestamp_unix
        ? new Date(inc.timestamp_unix * 1000).toLocaleTimeString('es-MX')
        : '';

      top.append(codeSpan, timeSpan);

      const cause = document.createElement('div');
      cause.textContent = inc.root_cause || '';

      const rem = document.createElement('div');
      rem.className = 'helper-text';
      rem.textContent = inc.remediation || inc.evidence || '';

      item.append(top, cause, rem);
      incidentsList.appendChild(item);
    }
  };

  const refreshDiagnostics = async () => {
    try {
      const data = await transport.getDiagnostics();
      if (data) store.setDiagnostics(data);
    } catch (err) {
      onRcaError(err);
    }
  };

  btnRefresh?.addEventListener('click', () => {
    haptic(10);
    refreshDiagnostics();
  });

  btnDiscover?.addEventListener('click', async () => {
    haptic(14);
    btnDiscover.disabled = true;
    showToast('Buscando dispositivo en la LAN…');
    try {
      const res = await transport.discover();
      if (res?.found) {
        showToast(`TV encontrada en ${res.ip} (${res.method})`);
        store.patchTv({
          online: true,
          tv_ip: res.ip,
          power_mode: res.device?.power_mode || store.getState().tv.power_mode,
          ecp_mode: res.device?.ecp_mode || store.getState().tv.ecp_mode,
        });
      } else {
        showToast('No se encontró la TV en la red local', { error: true });
      }
      await refreshDiagnostics();
    } catch (err) {
      onRcaError(err);
    } finally {
      btnDiscover.disabled = false;
    }
  });

  // QR LAN Modal
  const openQrModal = async () => {
    openModal(dialogQr);
    try {
      const info = await transport.getLanInfo();
      if (!info) return;
      cachedLanUrl = info.url || `http://${info.lan_ip}:${info.port}`;
      if (qrUrlText) qrUrlText.textContent = cachedLanUrl;
      if (qrTvMeta) {
        qrTvMeta.textContent = `${info.tv_name || 'Roku TV'} · Serial ${info.tv_serial || '—'} · ${info.tv_location || 'Sin habitación'}`;
      }
      if (qrSvgContainer && info.qr_svg) {
        const img = document.createElement('img');
        img.alt = 'Código QR LAN';
        img.src = `data:image/svg+xml;charset=utf-8,${encodeURIComponent(info.qr_svg)}`;
        img.style.width = '100%';
        img.style.height = 'auto';
        img.style.display = 'block';
        qrSvgContainer.replaceChildren(img);
      }
    } catch (err) {
      onRcaError(err);
    }
  };

  btnOpenQr?.addEventListener('click', openQrModal);

  btnCopyUrl?.addEventListener('click', async () => {
    if (!cachedLanUrl) return;
    try {
      await navigator.clipboard.writeText(cachedLanUrl);
      showToast('URL copiada al portapapeles');
    } catch {
      showToast(cachedLanUrl);
    }
  });

  store.subscribe((_, slice) => {
    if (slice === 'rca_alert') renderBanner();
    if (slice === 'diagnostics') renderDiagnostics();
  });

  return {
    refresh: refreshDiagnostics,
  };
}
