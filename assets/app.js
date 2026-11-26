// Atlas client: focus-gated motion, live refresh via SSE, toast cleanup.
(function () {
  "use strict";

  // Continuous animation only runs while the window is focused and visible.
  function syncActive() {
    const active = document.hasFocus() && document.visibilityState === "visible";
    document.body.classList.toggle("is-active", active);
  }
  window.addEventListener("focus", syncActive);
  window.addEventListener("blur", syncActive);
  document.addEventListener("visibilitychange", syncActive);
  document.addEventListener("DOMContentLoaded", syncActive);

  // Server tells us when data changed; regions with
  // hx-trigger="atlas:changed from:body" refresh themselves.
  function connect() {
    const es = new EventSource("/events");
    es.addEventListener("changed", function () {
      htmx.trigger(document.body, "atlas:changed");
    });
    es.onerror = function () {
      // The browser retries automatically; when the server restarts,
      // refresh once it's back so the page isn't stale.
      es.addEventListener("open", function () { htmx.trigger(document.body, "atlas:changed"); }, { once: true });
    };
  }
  document.addEventListener("DOMContentLoaded", connect);

  // Toasts disappear after 8 seconds.
  document.addEventListener("htmx:afterSwap", function (evt) {
    const target = evt.detail.target;
    if (target && target.id === "toasts") {
      const toast = target.lastElementChild;
      if (toast) setTimeout(function () { toast.remove(); }, 8000);
    }
  });

  // Close any open snooze menu after picking an option or clicking away.
  document.addEventListener("click", function (evt) {
    document.querySelectorAll("details.snooze[open]").forEach(function (d) {
      if (!d.contains(evt.target) || evt.target.closest("button")) d.removeAttribute("open");
    });
  });
})();
