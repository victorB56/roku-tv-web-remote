import { WebProxyTransport } from './shared/transport/WebProxyTransport.js';
import { Store, haptic, showToast } from './shared/store.js';
import { initDialogs, openModal } from './shared/dialog.js';
import { initRemoteFeature } from './features/remote/index.js';
import { initAudioFeature } from './features/audio/index.js';
import { initAppsChannelsFeature } from './features/apps-channels/index.js';
import { initKeyboardFeature } from './features/keyboard/index.js';
import { initMacrosTimersFeature } from './features/macros-timers/index.js';
import { initDiagnosticsFeature } from './features/diagnostics/index.js';
import { initSetupFeature } from './features/setup/index.js';

if ('serviceWorker' in navigator && window.isSecureContext) {
  window.addEventListener('load', () => {
    navigator.serviceWorker.register('/sw.js').catch(() => {});
  });
}

const DESKTOP_MQ = window.matchMedia('(min-width: 1024px)');

const BANNER_RCA_CODES = new Set([
  'ECP_PERMISSION_LIMITED',
  'TV_DEEP_SLEEP_WOWLAN',
  'MACRO_GUARD_ROKU_HOME',
  'RFC1918_SECURITY_REJECT',
  'DHCP_IP_DRIFT_HEALED',
  'PROXY_UNREACHABLE',
]);

function initTabs(onTabActivate) {
  const tablist = document.getElementById('main-tablist');
  if (!tablist) return;

  const tabs = Array.from(tablist.querySelectorAll('[role="tab"]'));
  const panels = tabs.map((t) => document.getElementById(t.getAttribute('aria-controls')));

  const activateTab = (targetTab, { focus = false } = {}) => {
    tabs.forEach((tab, idx) => {
      const selected = tab === targetTab;
      tab.setAttribute('aria-selected', String(selected));
      tab.tabIndex = selected ? 0 : -1;
      const panel = panels[idx];
      if (panel) {
        panel.hidden = !selected;
      }
    });
    if (focus) targetTab.focus();
    onTabActivate?.(targetTab.id);
  };

  tabs.forEach((tab) => {
    tab.addEventListener('click', () => activateTab(tab));
  });

  // WAI-ARIA roving tabindex keyboard navigation
  tablist.addEventListener('keydown', (event) => {
    const visibleTabs = tabs.filter((t) => window.getComputedStyle(t).display !== 'none');
    const currentIdx = visibleTabs.indexOf(document.activeElement);
    if (currentIdx === -1) return;

    let nextIdx = -1;
    if (event.key === 'ArrowRight') nextIdx = (currentIdx + 1) % visibleTabs.length;
    else if (event.key === 'ArrowLeft') nextIdx = (currentIdx - 1 + visibleTabs.length) % visibleTabs.length;
    else if (event.key === 'Home') nextIdx = 0;
    else if (event.key === 'End') nextIdx = visibleTabs.length - 1;

    if (nextIdx !== -1) {
      event.preventDefault();
      activateTab(visibleTabs[nextIdx], { focus: true });
    }
  });

  // Sync desktop cockpit (>= 1024px) where panel-remote is pinned left
  const syncViewportTabs = () => {
    const selectedTab = tabs.find((t) => t.getAttribute('aria-selected') === 'true');
    if (DESKTOP_MQ.matches) {
      if (!selectedTab || selectedTab.id === 'tab-remote') {
        const appsTab = document.getElementById('tab-apps');
        if (appsTab) activateTab(appsTab);
      }
    } else if (!selectedTab) {
      const remoteTab = document.getElementById('tab-remote');
      if (remoteTab) activateTab(remoteTab);
    }
  };

  DESKTOP_MQ.addEventListener('change', syncViewportTabs);
  syncViewportTabs();

  return {
    switchTab(tabId) {
      const target = document.getElementById(tabId);
      if (target) activateTab(target);
    },
  };
}

function initHeaderAndPower({ transport, store, onRcaError }) {
  const statusDot = document.getElementById('tv-status-dot');
  const tvNameEl = document.getElementById('tv-name');
  const tvSubtitleEl = document.getElementById('tv-subtitle');
  const powerBtn = document.getElementById('btn-power-toggle');
  const powerLabel = document.getElementById('power-btn-label');

  const npDot = document.getElementById('np-dot');
  const npAppName = document.getElementById('np-app-name');
  const npMeta = document.getElementById('np-meta');

  const dialogPowerOff = document.getElementById('dialog-power-off');
  const btnPowerCancel = document.getElementById('btn-power-cancel');
  const btnPowerConfirm = document.getElementById('btn-power-confirm');

  const isTvOn = () => {
    const { online, power_mode } = store.getState().tv;
    return online && power_mode === 'PowerOn';
  };

  const render = () => {
    const { tv, sseConnected } = store.getState();
    const on = isTvOn();

    let dotState = 'connecting';
    if (on) dotState = 'online';
    else if (tv.online) dotState = 'standby';
    else if (sseConnected) dotState = 'offline';

    if (statusDot) statusDot.dataset.state = dotState;
    if (npDot) npDot.dataset.state = on ? 'online' : 'offline';
    if (tvNameEl && tv.tv_name) tvNameEl.textContent = tv.tv_name;

    if (tvSubtitleEl) {
      const roomPrefix = tv.tv_location ? `${tv.tv_location} · ` : '';
      if (on) {
        const rtt = typeof tv.rtt_ms === 'number' ? ` · ${tv.rtt_ms} ms` : '';
        tvSubtitleEl.textContent = `${roomPrefix}${tv.tv_ip || 'LAN'} · Encendida${rtt}`;
      } else if (tv.online) {
        tvSubtitleEl.textContent = `${roomPrefix}${tv.tv_ip || 'LAN'} · En reposo (${tv.power_mode})`;
      } else {
        tvSubtitleEl.textContent = sseConnected
          ? `${roomPrefix}TV en reposo profundo / sin respuesta`
          : `${roomPrefix}Reconectando…`;
      }
    }

    if (powerBtn) powerBtn.dataset.power = on ? 'on' : 'off';
    if (powerLabel) powerLabel.textContent = on ? 'Apagar' : 'Encender';

    // Now Playing bar
    const appName = tv.active_app?.name || (on ? 'Roku Home' : 'TV en reposo');
    if (npAppName) npAppName.textContent = appName;
    if (npMeta) {
      if (tv.active_channel) {
        npMeta.textContent = `Antena ATSC · Canal ${tv.active_channel}`;
      } else if (on) {
        npMeta.textContent = tv.active_app?.is_home ? 'Pantalla de inicio' : 'Reproduciendo en Hisense 40H4+';
      } else {
        npMeta.textContent = 'Pulsa Encender para despertar por WoWLAN';
      }
    }
  };

  powerBtn?.addEventListener('click', async () => {
    haptic(14);
    if (isTvOn()) {
      openModal(dialogPowerOff);
      return;
    }

    showToast('Despertando TV (Smart Wake WoWLAN)…');
    try {
      const res = await transport.setPower('on');
      if (res) {
        store.patchTv({ online: true, power_mode: res.power_mode || 'PowerOn' });
        showToast(res.woke_via_wol ? 'TV despertada por WoWLAN' : 'TV encendida');
      }
    } catch (err) {
      onRcaError(err);
    }
  });

  btnPowerCancel?.addEventListener('click', () => {
    dialogPowerOff?.close('cancel');
  });

  btnPowerConfirm?.addEventListener('click', async () => {
    dialogPowerOff?.close('confirm');
    haptic(18);
    showToast('Apagando TV…');
    try {
      const res = await transport.setPower('off');
      if (res) {
        store.patchTv({ power_mode: res.power_mode || 'DisplayOff' });
        showToast('Comando PowerOff enviado');
      }
    } catch (err) {
      onRcaError(err);
    }
  });

  store.subscribe((_, slice) => {
    if (slice === 'tv' || slice === 'sse') render();
  });

  render();
}

function bootstrap() {
  const transport = new WebProxyTransport('');
  const store = new Store();

  const onRcaError = (err) => {
    if (!err) return;
    const code = err.code || 'ERROR';
    if (BANNER_RCA_CODES.has(code)) {
      store.setRcaAlert({
        code,
        layer: err.layer || 'Application',
        root_cause: err.root_cause || err.message,
        evidence: err.evidence || '',
        remediation: err.remediation || err.message,
      });
    }
    showToast(err.remediation || err.message || 'Error al comunicarse con la TV', { error: true });
  };

  initDialogs();
  initHeaderAndPower({ transport, store, onRcaError });

  let tabController = null;
  const switchTab = (tabId) => tabController?.switchTab(tabId);

  initRemoteFeature({ transport, store, onRcaError });
  const audioFeature = initAudioFeature({ transport, store, onRcaError });
  const appsFeature = initAppsChannelsFeature({ transport, store, onRcaError, switchTab });
  initKeyboardFeature({ transport, onRcaError });
  const macrosFeature = initMacrosTimersFeature({
    transport,
    store,
    onRcaError,
    switchTab,
  });
  const diagFeature = initDiagnosticsFeature({ transport, store, onRcaError });
  const setupFeature = initSetupFeature({
    transport,
    store,
    onRcaError,
    onSaved: () => {
      audioFeature.refresh();
      appsFeature.refresh();
      macrosFeature.refresh();
      diagFeature.refresh();
    },
  });

  tabController = initTabs((tabId) => {
    if (tabId === 'tab-diagnostics') {
      diagFeature.refresh();
    } else if (tabId === 'tab-apps' && !store.getState().catalog.loaded) {
      appsFeature.refresh();
    } else if (tabId === 'tab-macros' && !store.getState().macros.loaded) {
      macrosFeature.refresh();
    }
  });

  // Subscribe to SSE telemetry stream (`/api/events`)
  transport.subscribeEvents({
    onOpen() {
      store.setSseConnected(true);
    },
    onError() {
      store.setSseConnected(false);
    },
    onState(payload) {
      if (!payload) return;
      store.patchTv(payload);
      if (payload.online) {
        const cat = store.getState().catalog;
        if (cat.inputs.length === 0 && cat.apps.length === 0) {
          appsFeature.refresh();
        }
      }
    },
    onAudio(payload) {
      if (payload) store.patchAudio(payload);
    },
    onTimer(payload) {
      if (payload) store.setTimer(payload);
    },
    onRcaAlert(payload) {
      if (payload) store.setRcaAlert(payload);
    },
  });

  // Initial parallel hydration (< 100 ms)
  Promise.allSettled([
    transport.getLanInfo().then((info) => {
      if (info) {
        store.patchTv({
          tv_ip: info.tv_ip || store.getState().tv.tv_ip,
          tv_name: info.tv_name || store.getState().tv.tv_name,
          tv_location: info.tv_location || store.getState().tv.tv_location,
        });
      }
    }),
    audioFeature.refresh(),
    appsFeature.refresh(),
    macrosFeature.refresh(),
    diagFeature.refresh(),
    setupFeature.checkFirstRun(),
  ]);
}

bootstrap();
