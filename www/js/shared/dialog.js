/**
 * Enhances native `<dialog closedby="any">` modals with:
 * - Backdrop click fallback for browsers that do not yet support `closedby="any"`
 * - Declarative `[data-close-dialog="id"]` button wiring
 * - Safe `.showModal()` helper respecting `[autofocus]`
 */
export function initDialogs() {
  const supportsClosedBy = 'closedBy' in HTMLDialogElement.prototype;

  document.querySelectorAll('dialog.modal').forEach((dialog) => {
    if (!supportsClosedBy) {
      dialog.addEventListener('pointerdown', (event) => {
        if (event.target !== dialog) return;
        const rect = dialog.getBoundingClientRect();
        const outside =
          event.clientX < rect.left ||
          event.clientX > rect.right ||
          event.clientY < rect.top ||
          event.clientY > rect.bottom;
        if (outside) {
          dialog.close('backdrop');
        }
      });
    }
  });

  document.querySelectorAll('[data-close-dialog]').forEach((btn) => {
    btn.addEventListener('click', () => {
      const id = btn.getAttribute('data-close-dialog');
      const dialog = id ? document.getElementById(id) : btn.closest('dialog');
      if (dialog?.open) {
        dialog.close('cancel');
      }
    });
  });
}

export function openModal(dialogEl) {
  if (!dialogEl || dialogEl.open) return;
  dialogEl.showModal();
  const autoFocusTarget = dialogEl.querySelector('[autofocus]');
  if (autoFocusTarget instanceof HTMLElement) {
    autoFocusTarget.focus();
  }
}

export function closeModal(dialogEl, returnValue = '') {
  if (!dialogEl || !dialogEl.open) return;
  dialogEl.close(returnValue);
}
