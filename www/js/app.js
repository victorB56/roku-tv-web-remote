import { WebProxyTransport } from './shared/transport/WebProxyTransport.js';
import { Store, haptic, showToast, formatActiveChannel } from './shared/store.js';
import { initDialogs, openModal, confirmDelete } from './shared/dialog.js';
import { initRemoteFeature } from './features/remote/index.js';
import { initAudioFeature } from './features/audio/index.js';
import { initAppsChannelsFeature } from './features/apps-channels/index.js';
import { initKeyboardFeature } from './features/keyboard/index.js';
import { initMacrosTimersFeature } from './features/macros-timers/index.js';
import { initDiagnosticsFeature } from './features/diagnostics/index.js';
import { initSetupFeature } from './features/setup/index.js';
import { initEasyModeFeature } from './features/easy-mode/index.js?v=10';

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
  'FIRETV_PIN_REQUIRED',
  'FIRETV_PIN_INVALID',
  'FIRETV_USB_POWER_SUSPECTED',
  'FIRETV_ADB_UNAUTHORIZED',
  'FIRETV_REQUEST_FAILED',
  'FIRETV_VOLUME_UNSUPPORTED',
  'FIRETV_VEGA_OS_UNSUPPORTED',
  'WEBOS_PAIRING_REQUIRED',
  'WEBOS_PAIRING_REJECTED',
  'WEBOS_PIN_INVALID',
  'WEBOS_MOBILE_TV_ON_DISABLED',
  'WEBOS_TLS_HANDSHAKE_FAILED',
  'FEATURE_UNSUPPORTED_FOR_DEVICE',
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

function initHeaderAndPower({ transport, store, onRcaError, onDeviceActivated, onAddTv }) {
  const switcherWrap = document.getElementById('device-switcher');
  const switcherBtn = document.getElementById('btn-device-switcher');
  const switcherMenu = document.getElementById('device-switcher-menu');
  const switcherList = document.getElementById('device-switcher-list');
  const btnSwitcherAdd = document.getElementById('btn-switcher-add-tv');

  const statusDot = document.getElementById('tv-status-dot');
  const tvNameEl = document.getElementById('tv-name');
  const tvSubtitleEl = document.getElementById('tv-subtitle');
  const powerBtn = document.getElementById('btn-power-toggle');
  const powerLabel = document.getElementById('power-btn-label');

  const npDot = document.getElementById('np-dot');
  const npAppName = document.getElementById('np-app-name');
  const npMeta = document.getElementById('np-meta');

  const dialogPowerOff = document.getElementById('dialog-power-off');
  const dialogPowerTitle = document.getElementById('dialog-power-title');
  const dialogPowerDesc = document.getElementById('dialog-power-desc');
  const btnPowerCancel = document.getElementById('btn-power-cancel');
  const btnPowerConfirm = document.getElementById('btn-power-confirm');

  const closeSwitcher = () => {
    if (!switcherMenu || !switcherBtn) return;
    switcherMenu.hidden = true;
    switcherBtn.setAttribute('aria-expanded', 'false');
  };

  const toggleSwitcher = () => {
    if (!switcherMenu || !switcherBtn) return;
    const willOpen = switcherMenu.hidden;
    switcherMenu.hidden = !willOpen;
    switcherBtn.setAttribute('aria-expanded', String(willOpen));
  };

  switcherBtn?.addEventListener('click', (event) => {
    event.stopPropagation();
    haptic(8);
    toggleSwitcher();
  });

  document.addEventListener('click', (event) => {
    if (switcherMenu && !switcherMenu.hidden && switcherWrap && !switcherWrap.contains(event.target)) {
      closeSwitcher();
    }
  });

  document.addEventListener('keydown', (event) => {
    if (event.key === 'Escape' && switcherMenu && !switcherMenu.hidden) {
      closeSwitcher();
      switcherBtn?.focus();
    }
  });

  btnSwitcherAdd?.addEventListener('click', () => {
    haptic(10);
    closeSwitcher();
    onAddTv?.();
  });

  const renderSwitcherList = () => {
    if (!switcherList) return;
    const { devices, active_device_id } = store.getState();

    if (!devices.length) {
      switcherList.innerHTML = '<p class="helper-text" style="padding: 8px 10px;">Sin televisores vinculados.</p>';
      return;
    }

    switcherList.replaceChildren();
    for (const dev of devices) {
      const isActive = dev.id === active_device_id;
      const btn = document.createElement('button');
      btn.type = 'button';
      btn.role = 'option';
      btn.className = `device-switcher__item${isActive ? ' is-active' : ''}`;
      btn.setAttribute('aria-selected', String(isActive));

      const main = document.createElement('div');
      main.className = 'device-switcher__item-main';

      const dot = document.createElement('span');
      dot.className = 'status-dot';
      dot.dataset.state = dev.online
        ? dev.power_mode === 'PowerOn' || dev.power_mode === 'Awake'
          ? 'online'
          : 'standby'
        : 'offline';

      const textWrap = document.createElement('div');
      textWrap.className = 'device-switcher__item-text';

      const roomEl = document.createElement('span');
      roomEl.className = 'device-switcher__item-room';
      roomEl.textContent = dev.room || 'Sin habitación';

      const nameEl = document.createElement('span');
      nameEl.className = 'device-switcher__item-name';
      nameEl.textContent = dev.friendly_name || dev.ip || dev.id;

      textWrap.append(roomEl, nameEl);
      main.append(dot, textWrap);

      const badge = document.createElement('span');
      const isWebOs = dev.kind === 'lg_webos';
      const isFireTv = dev.kind === 'fire_tv';
      const isAndroidTv = dev.kind === 'android_tv';
      const badgeMod = isWebOs
        ? 'device-switcher__kind-badge--webos'
        : isAndroidTv
          ? 'device-switcher__kind-badge--androidtv'
          : isFireTv
            ? 'device-switcher__kind-badge--firetv'
            : 'device-switcher__kind-badge--roku';
      badge.className = `device-switcher__kind-badge ${badgeMod}`;
      badge.textContent = isWebOs
        ? 'LG webOS'
        : isAndroidTv
          ? 'Android TV'
          : isFireTv
            ? 'Fire TV'
            : 'Roku';

      btn.append(main, badge);
      btn.addEventListener('click', async () => {
        haptic(12);
        closeSwitcher();
        if (isActive) return;
        try {
          const res = await transport.activateDevice(dev.id);
          if (res?.devices) {
            store.setDevices(res);
          } else {
            store.setDevices(store.getState().devices, dev.id);
          }
          showToast(`Cambiado a ${dev.room || dev.friendly_name}`);
          onDeviceActivated?.();
        } catch (err) {
          onRcaError(err);
        }
      });

      const roomLabel = dev.room || 'Sin habitación';
      const nameLabel = dev.friendly_name || dev.ip || dev.id;
      const delBtn = document.createElement('button');
      delBtn.type = 'button';
      delBtn.className = 'device-switcher__delete-btn';
      delBtn.setAttribute('aria-label', `Eliminar ${roomLabel} (${nameLabel})`);
      delBtn.title = 'Eliminar esta TV';
      delBtn.textContent = '🗑';
      delBtn.addEventListener('click', async (event) => {
        event.stopPropagation();
        haptic(12);
        closeSwitcher();
        const confirmed = await confirmDelete({
          title: `¿Eliminar "${roomLabel}"?`,
          description: `Se quitará "${nameLabel}" (${roomLabel}) de tu Hub. Podrás volver a vincularla cuando quieras.`,
          confirmLabel: 'Eliminar TV',
        });
        if (!confirmed) return;
        try {
          const res = await transport.deleteDevice(dev.id);
          if (res?.devices) {
            store.setDevices(res);
          }
          showToast('TV eliminada');
          if (!res?.devices?.length) {
            onAddTv?.();
          } else {
            onDeviceActivated?.();
          }
        } catch (err) {
          onRcaError(err);
        }
      });

      const row = document.createElement('div');
      row.className = 'device-switcher__row';
      row.append(btn, delBtn);
      switcherList.appendChild(row);
    }

    // Also render the always-visible 1-tap Quick Device Switcher Bar
    const quickBar = document.getElementById('quick-device-bar');
    if (quickBar) {
      quickBar.replaceChildren();
      for (const dev of devices) {
        const isActive = dev.id === active_device_id;
        const isWebOs = dev.kind === 'lg_webos';
        const isFireTv = dev.kind === 'fire_tv';
        const isAndroidTv = dev.kind === 'android_tv';
        const pill = document.createElement('button');
        pill.type = 'button';
        pill.className = `quick-device-pill${isActive ? ' is-active' : ''}`;
        pill.dataset.kind = dev.kind || 'roku_ecp';
        pill.setAttribute('aria-pressed', String(isActive));

        const dot = document.createElement('span');
        dot.className = 'status-dot';
        dot.dataset.state = dev.online
          ? dev.power_mode === 'PowerOn' || dev.power_mode === 'Awake'
            ? 'online'
            : 'standby'
          : 'offline';

        const label = document.createElement('span');
        label.textContent = dev.room || dev.friendly_name || dev.id;

        const tag = document.createElement('span');
        const tagMod = isWebOs
          ? 'quick-device-pill__tag--webos'
          : isAndroidTv
            ? 'quick-device-pill__tag--androidtv'
            : isFireTv
              ? 'quick-device-pill__tag--firetv'
              : 'quick-device-pill__tag--roku';
        tag.className = `quick-device-pill__tag ${tagMod}`;
        tag.textContent = isWebOs
          ? 'LG webOS'
          : isAndroidTv
            ? 'Android TV'
            : isFireTv
              ? 'Fire TV'
              : 'Roku';

        pill.append(dot, label, tag);
        pill.addEventListener('click', async () => {
          haptic(12);
          if (isActive) return;
          try {
            const res = await transport.activateDevice(dev.id);
            if (res?.devices) {
              store.setDevices(res);
            } else {
              store.setDevices(store.getState().devices, dev.id);
            }
            showToast(`Control: ${dev.room || dev.friendly_name}`);
            onDeviceActivated?.();
          } catch (err) {
            onRcaError(err);
          }
        });
        quickBar.appendChild(pill);
      }

      const addPill = document.createElement('button');
      addPill.type = 'button';
      addPill.className = 'quick-device-pill quick-device-pill--add';
      addPill.textContent = '＋ TV';
      addPill.title = 'Vincular otra TV (Roku, Fire TV o LG webOS)';
      addPill.addEventListener('click', () => {
        haptic(10);
        onAddTv?.();
      });
      quickBar.appendChild(addPill);
    }
  };

  const isTvOn = () => {
    const { online, power_mode } = store.getState().tv;
    return online && (power_mode === 'PowerOn' || power_mode === 'Awake');
  };

  const render = () => {
    const { tv, sseConnected } = store.getState();
    const caps = tv.capabilities || {};
    const isCecPower = Boolean(caps.supports_hdmi_cec_power);
    const isWebOs = tv.device_kind === 'lg_webos';
    const isAndroidTv = tv.device_kind === 'android_tv';
    const isFireTvTheme = !isWebOs && !isAndroidTv && (tv.device_kind === 'fire_tv' || isCecPower);
    const theme = isWebOs ? 'webos' : isAndroidTv ? 'androidtv' : isFireTvTheme ? 'firetv' : 'roku';
    document.documentElement.dataset.deviceTheme = theme;

    const btnPlayPause = document.getElementById('btn-media-playpause');
    const btnPlayOnly = document.getElementById('btn-media-play-only');
    const btnPauseOnly = document.getElementById('btn-media-pause-only');
    if (btnPlayPause) btnPlayPause.hidden = isWebOs;
    if (btnPlayOnly) btnPlayOnly.hidden = !isWebOs;
    if (btnPauseOnly) btnPauseOnly.hidden = !isWebOs;

    const channelsCard = document.getElementById('remote-channels-card');
    if (channelsCard) {
      channelsCard.hidden = caps.supports_atsc_channels === false;
    }
    const on = isTvOn();

    let dotState = 'connecting';
    if (on) dotState = 'online';
    else if (tv.online) dotState = 'standby';
    else if (sseConnected) dotState = 'offline';

    if (statusDot) statusDot.dataset.state = dotState;
    if (npDot) npDot.dataset.state = on ? 'online' : 'offline';
    if (tvNameEl) {
      const roomLabel = tv.tv_location ? `${tv.tv_location} · ` : '';
      tvNameEl.textContent = `${roomLabel}${tv.tv_name || 'TV'}`;
    }

    if (tvSubtitleEl) {
      if (on) {
        const rtt = typeof tv.rtt_ms === 'number' ? ` · ${tv.rtt_ms} ms` : '';
        tvSubtitleEl.textContent = `${tv.tv_ip || 'LAN'} · Encendida${rtt}`;
      } else if (tv.online && tv.power_mode === 'Headless') {
        tvSubtitleEl.textContent = `${tv.tv_ip || 'LAN'} · Solo Audio (Pantalla apagada)`;
      } else if (tv.online) {
        tvSubtitleEl.textContent = `${tv.tv_ip || 'LAN'} · En reposo (${tv.power_mode})`;
      } else {
        tvSubtitleEl.textContent = sseConnected
          ? 'TV en reposo profundo / sin respuesta'
          : 'Reconectando…';
      }
    }

    if (powerBtn) powerBtn.dataset.power = on ? 'on' : 'off';
    if (powerLabel) powerLabel.textContent = on ? 'Apagar' : 'Encender';

    // Power-off confirmation modal text (capability-driven)
    if (dialogPowerTitle) {
      dialogPowerTitle.textContent = `¿Apagar ${tv.tv_name || 'la TV'}?`;
    }
    if (dialogPowerDesc) {
      dialogPowerDesc.textContent = isWebOs
        ? 'Se enviará el comando discreto turnOff (SSAP) para apagar tu TV LG webOS.'
        : isCecPower
          ? 'Se enviará reposo por red + HDMI-CEC Standby. Algunas TVs antiguas pueden mostrar "Sin señal" hasta su auto-apagado.'
          : 'Se enviará el comando discreto PowerOff para poner el televisor en reposo.';
    }

    // Now Playing bar
    const defaultHomeLabel = isWebOs
      ? 'LG webOS Home'
      : isAndroidTv
        ? 'Android TV / Izzi'
        : isFireTvTheme
          ? 'Fire TV Home'
          : 'Roku Home';
    const appName = tv.active_app?.name || (on ? defaultHomeLabel : 'TV en reposo');
    if (npAppName) npAppName.textContent = appName;
    if (npMeta) {
      const chLabel = formatActiveChannel(tv.active_channel);
      if (chLabel) {
        npMeta.textContent = `TV Abierta · Canal ${chLabel}`;
      } else if (on) {
        npMeta.textContent = tv.active_app?.is_home
          ? 'Pantalla de inicio'
          : `Activo en ${tv.tv_name || 'TV'}`;
      } else if (tv.online && tv.power_mode === 'Headless') {
        npMeta.textContent = 'Modo Solo Audio activo · Pulsa Encender para activar pantalla';
      } else {
        npMeta.textContent = isCecPower
          ? 'Pulsa Encender para despertar por HDMI-CEC'
          : 'Pulsa Encender para despertar por WoWLAN';
      }
    }
  };

  powerBtn?.addEventListener('click', async () => {
    haptic(14);
    if (isTvOn()) {
      openModal(dialogPowerOff);
      return;
    }

    const isCecPower = Boolean(store.getState().tv.capabilities?.supports_hdmi_cec_power);
    showToast(isCecPower ? 'Despertando por HDMI-CEC…' : 'Despertando TV (Smart Wake WoWLAN)…');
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
        const { device_kind, capabilities } = store.getState().tv;
        const isCecPower = Boolean(capabilities?.supports_hdmi_cec_power);
        showToast(
          device_kind === 'lg_webos'
            ? 'Comando turnOff enviado a TV LG'
            : isCecPower
              ? 'Comando Sleep / HDMI-CEC enviado'
              : 'Comando PowerOff enviado'
        );
      }
    } catch (err) {
      onRcaError(err);
    }
  });

  store.subscribe((_, slice) => {
    if (slice === 'tv' || slice === 'sse') render();
    if (slice === 'devices' || slice === 'tv') renderSwitcherList();
  });

  render();
  renderSwitcherList();

  // Numeric Keypad (0-9) for direct TV channel entry (Izzi / Android TV, LG webOS, Roku)
  const btnToggleNumpad = document.getElementById('btn-toggle-numpad');
  const remoteNumpad = document.getElementById('remote-numpad');
  btnToggleNumpad?.addEventListener('click', () => {
    if (!remoteNumpad) return;
    const willOpen = remoteNumpad.hidden;
    remoteNumpad.hidden = !willOpen;
    btnToggleNumpad.setAttribute('aria-expanded', String(willOpen));
    btnToggleNumpad.textContent = willOpen ? '✕ Ocultar 0–9' : '🔢 Teclado 0–9';
    haptic(8);
  });
  remoteNumpad?.addEventListener('click', async (event) => {
    const btn = event.target.closest('[data-digit]');
    if (!btn) return;
    const digit = btn.dataset.digit;
    haptic(10);
    try {
      await transport.sendText(digit);
    } catch (err) {
      onRcaError(err);
    }
  });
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

  let tabController = null;
  const switchTab = (tabId) => tabController?.switchTab(tabId);
  let setupFeature = null;

  const refreshActiveDeviceSlices = () => {
    store.patchCatalog({ inputs: [], apps: [], app_order: [], channels: [], loaded: false });
    store.patchMacros({ loaded: false });
    audioFeature.refresh();
    appsFeature.refresh();
    macrosFeature.refresh();
    diagFeature.refresh();
  };

  initHeaderAndPower({
    transport,
    store,
    onRcaError,
    onDeviceActivated: () => refreshActiveDeviceSlices(),
    onAddTv: () => setupFeature?.openSetup({ autoScan: true, mode: 'add' }),
  });

  initRemoteFeature({ transport, store, onRcaError });
  const audioFeature = initAudioFeature({
    transport,
    store,
    onRcaError,
    onOpenAdbSetup: () => setupFeature?.openSetup({ autoScan: false, mode: 'edit', openAdb: true }),
  });
  const appsFeature = initAppsChannelsFeature({ transport, store, onRcaError, switchTab });
  initKeyboardFeature({ transport, onRcaError });
  const macrosFeature = initMacrosTimersFeature({
    transport,
    store,
    onRcaError,
    switchTab,
  });
  const diagFeature = initDiagnosticsFeature({
    transport,
    store,
    onRcaError,
    onOpenSetup: ({ openAdb = false } = {}) =>
      setupFeature?.openSetup({ autoScan: false, mode: 'edit', openAdb }),
  });
  setupFeature = initSetupFeature({
    transport,
    store,
    onRcaError,
    onSaved: () => refreshActiveDeviceSlices(),
  });
  initEasyModeFeature({
    transport,
    store,
    onRcaError,
    onDeviceActivated: () => refreshActiveDeviceSlices(),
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
    onDevices(payload) {
      if (payload) store.setDevices(payload);
    },
  });

  // Initial parallel hydration (< 100 ms)
  Promise.allSettled([
    transport.getDevices().then((res) => {
      if (res) store.setDevices(res);
    }),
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
