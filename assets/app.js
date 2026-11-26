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

// Failed actions must never look like they worked: show the error.
(function () {
  "use strict";
  function errorToast(message) {
    const box = document.getElementById("toasts");
    if (!box) return;
    const t = document.createElement("div");
    t.className = "toast error";
    const icon = document.createElement("span");
    icon.className = "bad";
    icon.textContent = "!";
    const text = document.createElement("span");
    text.textContent = message;
    const close = document.createElement("button");
    close.type = "button";
    close.textContent = "Dismiss";
    close.addEventListener("click", function () { t.remove(); });
    t.append(icon, text, close);
    box.appendChild(t);
  }
  document.addEventListener("htmx:responseError", function (evt) {
    const xhr = evt.detail.xhr;
    const detail = (xhr && xhr.responseText ? xhr.responseText : "").slice(0, 300);
    errorToast("That didn't save (" + (xhr ? xhr.status : "?") + ")" + (detail ? ": " + detail : "") + ". Nothing was changed.");
  });
  document.addEventListener("htmx:sendError", function () {
    errorToast("Atlas isn't responding. Is it still running?");
  });
})();

// Quick add: Ctrl+K (or Cmd+K) focuses the input from anywhere on the dashboard.
document.addEventListener("keydown", function (evt) {
  if ((evt.ctrlKey || evt.metaKey) && evt.key.toLowerCase() === "k") {
    const q = document.getElementById("quick-input");
    if (q) {
      evt.preventDefault();
      q.focus();
      q.select();
    }
  }
});

// Keep typing focus across live refreshes: an input marked data-keep-focus
// gets focus back after its panel is re-rendered, and a refresh never wipes
// text you are in the middle of typing (it waits until you leave the field).
(function () {
  "use strict";
  let refocus = null;
  document.addEventListener("htmx:beforeSwap", function () {
    const a = document.activeElement;
    refocus = a && a.dataset ? a.dataset.keepFocus || null : null;
  });
  document.addEventListener("htmx:afterSwap", function () {
    if (!refocus) return;
    const el = document.querySelector('[data-keep-focus="' + refocus + '"]');
    if (el) el.focus();
    refocus = null;
  });
  document.addEventListener("htmx:confirm", function (evt) {
    const a = document.activeElement;
    const target = evt.detail.target;
    const typing = a && a.tagName === "INPUT" && a.value && target && target.contains(a) && evt.detail.verb === "get";
    if (typing) {
      evt.preventDefault();
      a.addEventListener("blur", function () { htmx.trigger(document.body, "atlas:changed"); }, { once: true });
    }
  });
})();
