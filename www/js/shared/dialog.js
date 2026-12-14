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

/**
 * Reusable confirmation modal (`#dialog-confirm-delete`) with safe autofocus on Cancel.
 * Returns a Promise resolving to `true` only if the user clicks the confirm button.
 */
export function confirmDelete({
  title = '¿Confirmar eliminación?',
  description = '',
  confirmLabel = 'Eliminar',
  cancelLabel = 'Cancelar',
} = {}) {
  const dialog = document.getElementById('dialog-confirm-delete');
  const titleEl = document.getElementById('confirm-delete-title');
  const descEl = document.getElementById('confirm-delete-desc');
  const cancelBtn = document.getElementById('btn-confirm-delete-cancel');
  const okBtn = document.getElementById('btn-confirm-delete-ok');

  if (!dialog || !cancelBtn || !okBtn) {
    return Promise.resolve(window.confirm(`${title}\n\n${description}`));
  }

  if (titleEl) titleEl.textContent = title;
  if (descEl) {
    descEl.textContent = description;
    descEl.hidden = !description;
  }
  cancelBtn.textContent = cancelLabel;
  okBtn.textContent = confirmLabel;

  return new Promise((resolve) => {
    let settled = false;

    const cleanup = () => {
      cancelBtn.removeEventListener('click', onCancel);
      okBtn.removeEventListener('click', onOk);
      dialog.removeEventListener('close', onClose);
    };

    const finish = (value) => {
      if (settled) return;
      settled = true;
      cleanup();
      resolve(value);
    };

    const onCancel = () => {
      closeModal(dialog, 'cancel');
      finish(false);
    };

    const onOk = () => {
      closeModal(dialog, 'confirm');
      finish(true);
    };

    const onClose = () => {
      finish(dialog.returnValue === 'confirm');
    };

    cancelBtn.addEventListener('click', onCancel);
    okBtn.addEventListener('click', onOk);
    dialog.addEventListener('close', onClose);

    openModal(dialog);
  });
}
