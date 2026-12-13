import { haptic, showToast } from '../../shared/store.js';

/**
 * Keyboard slice:
 * - Global Roku Search (`POST /api/search`)
 * - FIFO `Lit_` UTF-8 text sender (`POST /api/text`)
 * - Instant Spanish quick keys (`ñ á é í ó ú ü ¿ ¡`)
 */
export function initKeyboardFeature({ transport, onRcaError }) {
  const formSearch = document.getElementById('form-global-search');
  const inputSearch = document.getElementById('input-global-search');
  const btnSearch = document.getElementById('btn-global-search');

  const formText = document.getElementById('form-text-send');
  const inputText = document.getElementById('input-lit-text');
  const btnSend = document.getElementById('btn-send-text');
  const statusBadge = document.getElementById('keyboard-status');

  const setStatus = (label) => {
    if (statusBadge) statusBadge.textContent = label;
  };

  formSearch?.addEventListener('submit', async (event) => {
    event.preventDefault();
    const query = inputSearch?.value.trim();
    if (!query) return;

    haptic(14);
    if (btnSearch) btnSearch.disabled = true;
    showToast(`Buscando "${query}" en Roku…`);

    try {
      await transport.globalSearch(query);
      showToast('Búsqueda enviada a la TV');
    } catch (err) {
      onRcaError(err);
    } finally {
      if (btnSearch) btnSearch.disabled = false;
    }
  });

  formText?.addEventListener('submit', async (event) => {
    event.preventDefault();
    const text = inputText?.value;
    if (!text) return;

    haptic(12);
    if (btnSend) btnSend.disabled = true;
    setStatus('Enviando…');

    try {
      await transport.sendText(text);
      inputText.value = '';
      setStatus('Enviado');
      window.setTimeout(() => setStatus('Listo'), 1500);
    } catch (err) {
      setStatus('Error');
      onRcaError(err);
    } finally {
      if (btnSend) btnSend.disabled = false;
    }
  });

  // Spanish quick keys (instant Lit_ send)
  document.querySelectorAll('[data-lit-char]').forEach((btn) => {
    btn.addEventListener('click', async () => {
      const ch = btn.getAttribute('data-lit-char');
      if (!ch) return;
      haptic(8);
      setStatus(`Enviando "${ch}"…`);
      try {
        await transport.sendText(ch);
        setStatus('Listo');
      } catch (err) {
        setStatus('Error');
        onRcaError(err);
      }
    });
  });
}
