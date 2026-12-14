import { haptic, showToast, formatActiveChannel, sortAppsCatalog } from '../../shared/store.js';
import { openModal } from '../../shared/dialog.js';

/**
 * Apps, HDMI Inputs, Contextual ATSC Channels & Deep-Link slice.
 */
export function initAppsChannelsFeature({ transport, store, onRcaError, switchTab }) {
  const inputsCard = document.getElementById('inputs-card');
  const inputsGrid = document.getElementById('inputs-grid');
  const atscCard = document.getElementById('atsc-card');
  const atscStrip = document.getElementById('atsc-strip');
  const atscActiveBadge = document.getElementById('atsc-active-badge');
  const tabAppsLabel = document.getElementById('tab-apps-label');
  const appsGrid = document.getElementById('apps-grid');
  const appsCount = document.getElementById('apps-count');
  const searchInput = document.getElementById('apps-search-input');
  const favFilterBtn = document.getElementById('btn-filter-favorites');
  const hiddenFilterBtn = document.getElementById('btn-filter-hidden');
  const btnAppsReorder = document.getElementById('btn-apps-reorder');
  const appsReorderBar = document.getElementById('apps-reorder-bar');
  const btnAppsOrderReset = document.getElementById('btn-apps-order-reset');
  const btnAppsOrderDone = document.getElementById('btn-apps-order-done');

  const uninstallBar = document.getElementById('uninstall-guide-bar');
  const uninstallTitle = document.getElementById('uninstall-guide-title');
  const uninstallSteps = document.getElementById('uninstall-guide-steps');
  const btnUninstallInfo = document.getElementById('btn-uninstall-info');
  const btnUninstallDone = document.getElementById('btn-uninstall-done');

  const btnOpenDeeplink = document.getElementById('btn-open-deeplink');
  const dialogDeeplink = document.getElementById('dialog-deeplink');
  const formDeeplink = document.getElementById('form-deeplink');
  const inputDeeplinkUrl = document.getElementById('input-deeplink-url');

  let searchTerm = '';
  let onlyFavorites = false;
  let showHiddenMode = false;
  let reorderMode = false;
  let draggedAppId = null;
  let channelsLoaded = false;

  const getCapabilities = () => store.getState().tv.capabilities || {};

  const syncCapabilities = () => {
    const caps = getCapabilities();
    const supportsInputs = caps.supports_hdmi_inputs !== false;
    const supportsAtsc = caps.supports_atsc_channels !== false;

    if (inputsCard) inputsCard.hidden = !supportsInputs;
    if (tabAppsLabel) tabAppsLabel.textContent = supportsInputs ? 'Apps y HDMI' : 'Apps';
    if (!supportsAtsc && atscCard) atscCard.hidden = true;
  };

  const isLiveTvInputId = (id) => id === 'tvinput.dtv' || id === 'com.webos.app.livetv';

  const resolveActiveDtvId = () => {
    const activeId = store.getState().tv.active_app?.id;
    if (isLiveTvInputId(activeId)) return activeId;
    const dtvInput = (store.getState().catalog.inputs || []).find((inp) => isLiveTvInputId(inp.id));
    if (dtvInput) return dtvInput.id;
    return store.getState().tv.device_kind === 'lg_webos' ? 'com.webos.app.livetv' : 'tvinput.dtv';
  };

  const isDtvActive = () => {
    if (getCapabilities().supports_atsc_channels === false) return false;
    const active = store.getState().tv.active_app;
    return Boolean(active?.is_dtv || isLiveTvInputId(active?.id));
  };

  const renderInputs = () => {
    syncCapabilities();
    if (!inputsGrid || getCapabilities().supports_hdmi_inputs === false) return;
    const { inputs, loaded } = store.getState().catalog;
    const activeId = store.getState().tv.active_app?.id;

    if (!loaded) return;
    if (!inputs.length) {
      inputsGrid.innerHTML = '<p class="helper-text">No se detectaron entradas HDMI/TV.</p>';
      return;
    }

    inputsGrid.replaceChildren();
    for (const input of inputs) {
      const btn = document.createElement('button');
      btn.type = 'button';
      btn.className = `input-tile${activeId === input.id ? ' is-active' : ''}`;

      const img = document.createElement('img');
      img.className = 'input-tile__icon';
      img.src = input.icon_url || transport.getIconUrl(input.id);
      img.alt = '';
      img.loading = 'lazy';
      img.decoding = 'async';

      const label = document.createElement('span');
      label.className = 'input-tile__name';
      label.textContent = input.name;

      btn.append(img, label);
      btn.addEventListener('click', async () => {
        haptic(12);
        showToast(`Cambiando a ${input.name}…`);
        try {
          await transport.launchApp(input.id);
          if (isLiveTvInputId(input.id)) {
            loadChannels();
          }
        } catch (err) {
          onRcaError(err);
        }
      });

      inputsGrid.appendChild(btn);
    }
  };

  const renderChannels = () => {
    if (!atscCard || !atscStrip) return;
    if (getCapabilities().supports_atsc_channels === false) {
      atscCard.hidden = true;
      return;
    }
    const { channels } = store.getState().catalog;
    const activeDtv = isDtvActive();

    atscCard.hidden = !activeDtv || channels.length === 0;
    if (atscCard.hidden) return;

    const activeChLabel = formatActiveChannel(store.getState().tv.active_channel);
    if (atscActiveBadge) {
      atscActiveBadge.textContent = activeChLabel ? `Canal ${activeChLabel}` : `${channels.length} canales`;
    }

    atscStrip.replaceChildren();
    for (const ch of channels) {
      const btn = document.createElement('button');
      btn.type = 'button';
      btn.className = 'atsc-btn';

      const num = document.createElement('span');
      num.className = 'atsc-btn__num';
      num.textContent = ch.number;

      const name = document.createElement('span');
      name.className = 'atsc-btn__name';
      name.textContent = ch.name || 'TV Digital';

      btn.append(num, name);
      btn.addEventListener('click', async () => {
        haptic(10);
        showToast(`Sintonizando ${ch.number} ${ch.name || ''}…`);
        try {
          const activeDtvId = resolveActiveDtvId();
          await transport.launchApp(activeDtvId, { ch: String(ch.number) });
        } catch (err) {
          onRcaError(err);
        }
      });
      atscStrip.appendChild(btn);
    }
  };

  const toggleFavorite = async (appId) => {
    haptic(10);
    const { favorites, apps } = store.getState().catalog;
    const favSet = new Set(favorites);
    if (favSet.has(appId)) {
      favSet.delete(appId);
    } else {
      favSet.add(appId);
    }
    const nextFavs = Array.from(favSet);
    const nextApps = apps.map((a) => ({ ...a, favorite: favSet.has(a.id) }));
    store.patchCatalog({ favorites: nextFavs, apps: nextApps });

    try {
      await transport.saveFavorites(nextFavs);
    } catch (err) {
      onRcaError(err);
    }
  };

  const toggleHidden = async (app) => {
    haptic(10);
    const { hidden, apps } = store.getState().catalog;
    const hiddenSet = new Set(hidden);
    const willHide = !hiddenSet.has(app.id);
    if (willHide) {
      hiddenSet.add(app.id);
    } else {
      hiddenSet.delete(app.id);
    }
    const nextHidden = Array.from(hiddenSet);
    const nextApps = apps.map((a) => ({ ...a, hidden: hiddenSet.has(a.id) }));
    store.patchCatalog({ hidden: nextHidden, apps: nextApps });
    showToast(willHide ? `"${app.name}" ocultada en la lista` : `"${app.name}" restaurada`);

    try {
      await transport.setHiddenApps(nextHidden);
    } catch (err) {
      onRcaError(err);
    }
  };

  const startUninstallHelper = async (app) => {
    haptic(14);
    store.setUninstallGuide({ appName: app.name });
    if (!window.matchMedia('(min-width: 1024px)').matches) {
      switchTab?.('tab-remote');
    } else {
      document.querySelector('#dpad-view .dpad__btn--ok')?.focus();
    }
    showToast(`Llevando TV a Inicio para eliminar "${app.name}"…`);
    try {
      await transport.keypress('Home');
    } catch (err) {
      onRcaError(err);
    }
  };

  const renderUninstallGuide = () => {
    if (!uninstallBar) return;
    const guide = store.getState().uninstallGuide;
    uninstallBar.hidden = !guide;
    if (!guide) return;

    if (uninstallTitle) {
      uninstallTitle.textContent = `🗑 Eliminar "${guide.appName}" en TV`;
    }
    if (uninstallSteps) {
      const caps = getCapabilities();
      const optLabel = caps.supports_picture_info_macros !== false ? '✱ Opciones' : '☰ Menú';
      if (btnUninstallInfo) btnUninstallInfo.textContent = optLabel;
      uninstallSteps.textContent = `1. Muévete hasta "${guide.appName}" · 2. Toca [${optLabel}] · 3. Elige "Eliminar app" y OK`;
    }
  };

  btnUninstallInfo?.addEventListener('click', async () => {
    haptic(12);
    try {
      await transport.keypress('Info');
    } catch (err) {
      onRcaError(err);
    }
  });

  btnUninstallDone?.addEventListener('click', () => {
    store.setUninstallGuide(null);
  });

  const setReorderMode = (enabled) => {
    reorderMode = Boolean(enabled);
    draggedAppId = null;

    if (reorderMode) {
      searchTerm = '';
      onlyFavorites = false;
      showHiddenMode = false;
      if (searchInput) searchInput.value = '';
      if (favFilterBtn) favFilterBtn.setAttribute('aria-pressed', 'false');
      if (hiddenFilterBtn) hiddenFilterBtn.setAttribute('aria-pressed', 'false');
    }

    if (searchInput) searchInput.disabled = reorderMode;
    if (favFilterBtn) favFilterBtn.disabled = reorderMode;
    if (hiddenFilterBtn) hiddenFilterBtn.disabled = reorderMode;
    if (btnAppsReorder) {
      btnAppsReorder.setAttribute('aria-pressed', String(reorderMode));
      btnAppsReorder.classList.toggle('is-active', reorderMode);
    }
    if (appsReorderBar) appsReorderBar.hidden = !reorderMode;
    if (appsGrid) appsGrid.classList.toggle('is-reorder-mode', reorderMode);

    renderApps();
  };

  const commitOrder = async (nextVisibleIds) => {
    if (!Array.isArray(nextVisibleIds) || !nextVisibleIds.length) return;
    haptic(10);
    const { apps, favorites } = store.getState().catalog;
    const reorderedApps = sortAppsCatalog(apps, { favorites, appOrder: nextVisibleIds });
    store.patchCatalog({
      app_order: nextVisibleIds,
      apps: reorderedApps,
    });

    try {
      const res = await transport.saveAppOrder(nextVisibleIds);
      if (Array.isArray(res?.order)) {
        store.patchCatalog({ app_order: res.order });
      }
    } catch (err) {
      onRcaError(err);
    }
  };

  const renderApps = () => {
    if (!appsGrid) return;
    const { apps, favorites, hidden, app_order, loaded } = store.getState().catalog;
    const activeId = store.getState().tv.active_app?.id;
    const favSet = new Set(favorites);
    const hiddenSet = new Set(hidden);

    if (hiddenFilterBtn) {
      const hiddenCount = apps.filter((a) => hiddenSet.has(a.id) || a.hidden).length;
      hiddenFilterBtn.textContent = `👁 Ocultas (${hiddenCount})`;
      hiddenFilterBtn.setAttribute('aria-pressed', String(showHiddenMode));
    }

    if (!loaded) return;

    const query = reorderMode ? '' : searchTerm.trim().toLowerCase();
    const visibleRaw = apps.filter((app) => {
      const isHidden = hiddenSet.has(app.id) || Boolean(app.hidden);
      if (reorderMode) {
        return !isHidden;
      }
      if (showHiddenMode) {
        if (!isHidden) return false;
      } else if (isHidden) {
        return false;
      }
      if (onlyFavorites && !favSet.has(app.id) && !app.favorite) return false;
      if (query && !app.name.toLowerCase().includes(query)) return false;
      return true;
    });

    const filtered = sortAppsCatalog(visibleRaw, {
      favorites,
      appOrder: app_order,
    });
    const visibleIds = filtered.map((a) => a.id);

    if (appsCount) appsCount.textContent = String(filtered.length);

    if (!filtered.length) {
      appsGrid.innerHTML = showHiddenMode
        ? '<p class="helper-text">No tienes aplicaciones ocultas.</p>'
        : '<p class="helper-text">No hay aplicaciones que coincidan con el filtro.</p>';
      return;
    }

    appsGrid.replaceChildren();
    filtered.forEach((app, idx) => {
      const isFav = favSet.has(app.id) || Boolean(app.favorite);
      const isHidden = hiddenSet.has(app.id) || Boolean(app.hidden);
      const card = document.createElement('article');
      card.className = `app-card${activeId === app.id ? ' is-active' : ''}${isHidden ? ' is-hidden-item' : ''}`;
      card.dataset.appId = app.id;

      if (reorderMode) {
        card.draggable = true;
        card.addEventListener('dragstart', (event) => {
          draggedAppId = app.id;
          card.classList.add('is-dragging');
          if (event.dataTransfer) {
            event.dataTransfer.effectAllowed = 'move';
            event.dataTransfer.setData('text/plain', app.id);
          }
        });
        card.addEventListener('dragover', (event) => {
          event.preventDefault();
          if (event.dataTransfer) event.dataTransfer.dropEffect = 'move';
          if (draggedAppId && draggedAppId !== app.id) {
            card.classList.add('is-drag-over');
          }
        });
        card.addEventListener('dragleave', () => {
          card.classList.remove('is-drag-over');
        });
        card.addEventListener('drop', (event) => {
          event.preventDefault();
          card.classList.remove('is-drag-over');
          const sourceId = draggedAppId || event.dataTransfer?.getData('text/plain');
          if (!sourceId || sourceId === app.id) return;
          const fromIdx = visibleIds.indexOf(sourceId);
          const toIdx = visibleIds.indexOf(app.id);
          if (fromIdx === -1 || toIdx === -1 || fromIdx === toIdx) return;
          const nextIds = [...visibleIds];
          const [moved] = nextIds.splice(fromIdx, 1);
          nextIds.splice(toIdx, 0, moved);
          commitOrder(nextIds);
        });
        card.addEventListener('dragend', () => {
          draggedAppId = null;
          card.classList.remove('is-dragging');
          appsGrid.querySelectorAll('.is-drag-over').forEach((el) => el.classList.remove('is-drag-over'));
        });
      }

      const launchBtn = document.createElement('button');
      launchBtn.type = 'button';
      launchBtn.className = 'app-card__launch';

      const img = document.createElement('img');
      img.className = 'app-card__img';
      img.src = app.icon_url || transport.getIconUrl(app.id);
      img.alt = app.name;
      img.loading = 'lazy';
      img.decoding = 'async';
      img.draggable = false;
      img.addEventListener('error', () => {
        const fb = document.createElement('div');
        fb.className = 'app-card__fallback';
        fb.setAttribute('aria-hidden', 'true');
        const words = String(app.name || 'TV').trim().split(/\s+/);
        fb.textContent =
          words.length >= 2
            ? (words[0][0] + words[1][0]).toUpperCase()
            : String(app.name || 'TV').slice(0, 2).toUpperCase();
        img.replaceWith(fb);
      });

      const label = document.createElement('span');
      label.className = 'app-card__label';
      label.textContent = app.name;

      launchBtn.append(img, label);
      launchBtn.addEventListener('click', async () => {
        if (reorderMode) return;
        haptic(12);
        showToast(`Abriendo ${app.name}…`);
        try {
          await transport.launchApp(app.id);
        } catch (err) {
          onRcaError(err);
        }
      });

      const favBtn = document.createElement('button');
      favBtn.type = 'button';
      favBtn.className = 'app-card__fav';
      favBtn.setAttribute('aria-pressed', String(isFav));
      favBtn.setAttribute('aria-label', isFav ? `Quitar ${app.name} de favoritas` : `Marcar ${app.name} como favorita`);
      favBtn.textContent = isFav ? '★' : '☆';
      favBtn.addEventListener('click', (event) => {
        event.stopPropagation();
        toggleFavorite(app.id);
      });

      const footer = document.createElement('div');
      footer.className = 'app-card__footer';

      if (reorderMode) {
        const orderBadge = document.createElement('span');
        orderBadge.className = 'app-card__order-badge';
        orderBadge.setAttribute('aria-label', `Posición ${idx + 1}`);
        orderBadge.textContent = `#${idx + 1}`;
        card.appendChild(orderBadge);

        const moveLeftBtn = document.createElement('button');
        moveLeftBtn.type = 'button';
        moveLeftBtn.className = 'app-card__move-btn';
        moveLeftBtn.setAttribute('aria-label', `Mover ${app.name} a la posición ${idx}`);
        moveLeftBtn.title = 'Mover atrás';
        moveLeftBtn.textContent = '←';
        moveLeftBtn.disabled = idx === 0;
        moveLeftBtn.addEventListener('click', (event) => {
          event.stopPropagation();
          if (idx <= 0) return;
          const nextIds = [...visibleIds];
          [nextIds[idx - 1], nextIds[idx]] = [nextIds[idx], nextIds[idx - 1]];
          commitOrder(nextIds);
        });

        const moveRightBtn = document.createElement('button');
        moveRightBtn.type = 'button';
        moveRightBtn.className = 'app-card__move-btn';
        moveRightBtn.setAttribute('aria-label', `Mover ${app.name} a la posición ${idx + 2}`);
        moveRightBtn.title = 'Mover adelante';
        moveRightBtn.textContent = '→';
        moveRightBtn.disabled = idx === filtered.length - 1;
        moveRightBtn.addEventListener('click', (event) => {
          event.stopPropagation();
          if (idx >= filtered.length - 1) return;
          const nextIds = [...visibleIds];
          [nextIds[idx], nextIds[idx + 1]] = [nextIds[idx + 1], nextIds[idx]];
          commitOrder(nextIds);
        });

        footer.append(moveLeftBtn, moveRightBtn);
      } else if (isHidden) {
        const restoreBtn = document.createElement('button');
        restoreBtn.type = 'button';
        restoreBtn.className = 'app-card__mini-btn app-card__mini-btn--restore';
        restoreBtn.textContent = '👁 Mostrar';
        restoreBtn.addEventListener('click', (event) => {
          event.stopPropagation();
          toggleHidden(app);
        });
        footer.append(restoreBtn);
      } else {
        const hideBtn = document.createElement('button');
        hideBtn.type = 'button';
        hideBtn.className = 'app-card__mini-btn';
        hideBtn.title = `Ocultar ${app.name} de la lista`;
        hideBtn.setAttribute('aria-label', `Ocultar ${app.name}`);
        hideBtn.textContent = '👁 Ocultar';
        hideBtn.addEventListener('click', (event) => {
          event.stopPropagation();
          toggleHidden(app);
        });

        const uninstallBtn = document.createElement('button');
        uninstallBtn.type = 'button';
        uninstallBtn.className = 'app-card__mini-btn';
        uninstallBtn.title = `Asistente para eliminar ${app.name} en la TV`;
        uninstallBtn.setAttribute('aria-label', `Eliminar ${app.name} en la TV`);
        uninstallBtn.textContent = '🗑';
        uninstallBtn.addEventListener('click', (event) => {
          event.stopPropagation();
          startUninstallHelper(app);
        });

        footer.append(hideBtn, uninstallBtn);
      }

      card.append(launchBtn, favBtn, footer);
      appsGrid.appendChild(card);
    });
  };

  // Search, Favorites & Hidden filter
  searchInput?.addEventListener('input', () => {
    searchTerm = searchInput.value;
    renderApps();
  });

  favFilterBtn?.addEventListener('click', () => {
    onlyFavorites = !onlyFavorites;
    favFilterBtn.setAttribute('aria-pressed', String(onlyFavorites));
    renderApps();
  });

  hiddenFilterBtn?.addEventListener('click', () => {
    showHiddenMode = !showHiddenMode;
    renderApps();
  });

  btnAppsReorder?.addEventListener('click', () => {
    haptic(10);
    setReorderMode(!reorderMode);
  });

  btnAppsOrderDone?.addEventListener('click', () => {
    haptic(12);
    setReorderMode(false);
    showToast('Orden de apps guardado');
  });

  btnAppsOrderReset?.addEventListener('click', async () => {
    haptic(12);
    try {
      await transport.saveAppOrder([]);
      store.patchCatalog({ app_order: [] });
      showToast('Orden restablecido a A–Z');
    } catch (err) {
      onRcaError(err);
    }
  });

  // Deep-Link modal
  btnOpenDeeplink?.addEventListener('click', () => {
    openModal(dialogDeeplink);
    inputDeeplinkUrl?.focus();
  });

  formDeeplink?.addEventListener('submit', async (event) => {
    event.preventDefault();
    const url = inputDeeplinkUrl?.value.trim();
    if (!url) return;

    haptic(14);
    showToast('Enviando enlace a la TV…');
    try {
      await transport.sendDeeplink(url);
      inputDeeplinkUrl.value = '';
      dialogDeeplink?.close('submitted');
      showToast('Enlace abierto en la TV');
    } catch (err) {
      onRcaError(err);
    }
  });

  const loadChannels = async () => {
    if (channelsLoaded) return;
    try {
      const data = await transport.getTvChannels();
      if (data?.channels) {
        channelsLoaded = true;
        store.patchCatalog({ channels: data.channels });
      }
    } catch {
      // Channels may be unavailable when TV is off
    }
  };

  store.subscribe((_, slice) => {
    if (slice === 'catalog' || slice === 'tv') {
      renderInputs();
      renderApps();
      renderChannels();
      if (isDtvActive() && !channelsLoaded) {
        loadChannels();
      }
    }
    if (slice === 'uninstall_guide') {
      renderUninstallGuide();
    }
  });

  renderUninstallGuide();
  syncCapabilities();

  return {
    async refresh() {
      syncCapabilities();
      channelsLoaded = false;
      try {
        const data = await transport.getApps();
        if (data) {
          store.patchCatalog({
            inputs: data.inputs || [],
            apps: data.apps || [],
            favorites: data.favorites || [],
            hidden: data.hidden || [],
            app_order: data.app_order || [],
            channels: getCapabilities().supports_atsc_channels === false ? [] : store.getState().catalog.channels,
            loaded: true,
          });
        }
        if (isDtvActive()) {
          await loadChannels();
        }
      } catch (err) {
        const cur = store.getState().catalog;
        if (cur.inputs.length > 0 || cur.apps.length > 0) {
          store.patchCatalog({ loaded: true });
        }
        if (
          err?.code === 'ECP_PERMISSION_LIMITED' ||
          err?.code === 'WEBOS_PAIRING_REQUIRED' ||
          err?.code === 'WEBOS_PAIRING_REJECTED'
        ) {
          onRcaError(err);
        }
      }
    },
  };
}
