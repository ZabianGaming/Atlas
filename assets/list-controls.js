(function () {
  "use strict";
  const dialog = document.getElementById("list-item-dialog");
  const form = document.getElementById("list-item-form");
  const error = document.getElementById("list-item-error");
  const submit = form.querySelector('[type="submit"]');
  const cancel = form.querySelector("[data-cancel-list-edit]");
  const fields = form.elements;
  const dash = document.getElementById("dash");
  let openerId;
  let endpoint;
  let swapState;

  function showError(message = "") {
    error.textContent = message;
    error.hidden = !message;
  }

  function syncOrderButton() {
    const toggle = document.getElementById("reorder-lists");
    if (!toggle) {
      dash?.removeAttribute("data-ordering-lists");
      return;
    }
    const ordering = dash.hasAttribute("data-ordering-lists");
    toggle.setAttribute("aria-expanded", String(ordering));
    toggle.textContent = ordering ? "Done reordering" : "Reorder lists";
  }

  document.addEventListener("click", event => {
    if (event.target.closest("#reorder-lists")) {
      dash.toggleAttribute("data-ordering-lists");
      syncOrderButton();
      return;
    }
    const button = event.target.closest("[data-list-edit]");
    if (!button) return;
    openerId = button.id;
    endpoint = button.dataset.listEdit;
    fields.text.value = fields.expected_text.value = button.dataset.text;
    fields.due.value = fields.expected_due.value = button.dataset.due;
    showError();
    dialog.showModal();
    fields.text.focus();
  });

  cancel.addEventListener("click", () => dialog.close());
  dialog.addEventListener("cancel", event => {
    if (submit.disabled) event.preventDefault();
  });
  dialog.addEventListener("close", () => document.getElementById(openerId)?.focus());

  form.addEventListener("submit", async event => {
    event.preventDefault();
    if (submit.disabled) return;
    const body = new URLSearchParams(new FormData(form));
    submit.disabled = cancel.disabled = true;
    showError();
    try {
      const response = await fetch(endpoint, { method: "POST", body });
      if (response.ok) {
        dialog.close();
        htmx.trigger(document.body, "atlas:changed");
        return;
      }
      showError(response.status === 404 ? "This list was removed." : await response.text());
    } catch {
      showError("Could not reach Atlas. Try saving again.");
    } finally {
      submit.disabled = cancel.disabled = false;
    }
  });

  document.addEventListener("htmx:beforeSwap", event => {
    const target = event.detail.target;
    if (target.id !== "dash" && target.id !== "rec") return;
    const active = document.activeElement;
    swapState = {
      focus: target.contains(active) && active.matches("[data-list-focus]") ? active.id : null,
      archives: Array.from(target.querySelectorAll(".list-archive[open]"), details => details.id)
    };
  });

  document.addEventListener("htmx:afterSwap", event => {
    if (event.detail.target.id !== "dash" && event.detail.target.id !== "rec") return;
    syncOrderButton();
    for (const id of swapState?.archives ?? []) {
      document.getElementById(id)?.setAttribute("open", "");
    }
    document.getElementById(swapState?.focus)?.focus({ preventScroll: true });
    swapState = null;
  });
})();
