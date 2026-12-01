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
  let version = null;
  function checkVersion(done) {
    fetch("/version", { cache: "no-store" })
      .then(function (r) { return r.ok ? r.text() : null; })
      .then(function (v) {
        const changed = version !== null && v !== null && v !== version;
        if (v !== null && version === null) version = v;
        done(changed);
      })
      .catch(function () { done(false); });
  }
  document.addEventListener("DOMContentLoaded", function () { checkVersion(function () {}); });

  let liveUpdates = null;
  function disconnect() {
    liveUpdates?.close();
    liveUpdates = null;
  }

  function connect(refreshOnOpen = false) {
    if (liveUpdates) return;
    const es = new EventSource("/events");
    liveUpdates = es;
    es.addEventListener("changed", function () {
      htmx.trigger(document.body, "atlas:changed");
    });
    es.onerror = function () {
      // The browser retries automatically. When the server is back: a new
      // build reloads the whole page (fresh CSS/JS); otherwise just refresh.
      refreshOnOpen = true;
    };
    es.addEventListener("open", function () {
      if (!refreshOnOpen) return;
      refreshOnOpen = false;
      checkVersion(function (changed) {
        if (liveUpdates !== es) return;
        if (changed && window.atlasHasUnsaved && window.atlasHasUnsaved()) {
          const box = document.getElementById("toasts");
          if (box) {
            const t = document.createElement("div");
            t.className = "toast";
            t.textContent = "Atlas was updated. Save your note, then refresh (F5) to load the new version.";
            box.appendChild(t);
          }
        } else if (changed) location.reload();
        else htmx.trigger(document.body, "atlas:changed");
      });
    });
  }
  document.addEventListener("DOMContentLoaded", function () { connect(); });
  window.addEventListener("pagehide", disconnect);
  window.addEventListener("pageshow", function (event) {
    if (event.persisted) connect(true);
  });
  // Release the HTTP connection before the next document asks for a socket.
  window.navigation?.addEventListener("navigate", function (event) {
    if (!event.destination.sameDocument && event.downloadRequest === null) disconnect();
  });
  window.navigation?.addEventListener("navigateerror", function () { connect(true); });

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

// Keep day buttons in place as their agenda changes so double-click still works.
document.addEventListener("htmx:configRequest", function (event) {
  if (event.detail.elt.id !== "dash") return;
  const month = document.querySelector("#cal [data-month]");
  const agenda = document.getElementById("cal-agenda-content");
  if (month) event.detail.parameters.month = month.dataset.month;
  if (agenda?.dataset.selected) event.detail.parameters.date = agenda.dataset.selected;
});

document.addEventListener("htmx:afterSwap", function (event) {
  if (event.detail.target.id !== "cal-agenda-content") return;
  const selected = document.getElementById("cal-agenda-content").dataset.selected;
  document.querySelectorAll("#cal [data-cal-date]").forEach(function (day) {
    day.setAttribute("aria-pressed", String(day.dataset.calDate === selected));
  });
});

document.addEventListener("dblclick", function (event) {
  const day = event.target.closest("[data-add-event]");
  if (!day) return;
  const control = event.target.closest("a, button");
  if (control && control !== day) return;
  window.location.assign(day.dataset.addEvent);
});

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

// Live refreshes never wait and never lose what you're typing: before a panel
// is re-rendered, the text, cursor and focus of every [data-keep-focus] input
// are saved, and restored on the new input with the same key afterwards.
(function () {
  "use strict";
  let saved = null;
  document.addEventListener("htmx:beforeSwap", function (evt) {
    const target = evt.detail.target;
    if (!target) return;
    const active = document.activeElement;
    saved = [];
    target.querySelectorAll("[data-keep-focus]").forEach(function (el) {
      if (el.value || el === active) {
        saved.push({
          key: el.dataset.keepFocus,
          value: el.value,
          focused: el === active,
          start: el.selectionStart,
          end: el.selectionEnd,
        });
      }
    });
  });
  document.addEventListener("htmx:afterSwap", function () {
    if (!saved) return;
    saved.forEach(function (s) {
      const el = document.querySelector('[data-keep-focus="' + s.key + '"]');
      if (!el) return;
      el.value = s.value;
      if (s.focused) {
        el.focus();
        try { el.setSelectionRange(s.start, s.end); } catch (e) { /* not a text input */ }
      }
    });
    saved = null;
  });
})();

// Notes editor: Ctrl+S saves, an "Unsaved changes" marker, and a warning
// before leaving the page with unsaved text.
(function () {
  "use strict";
  let dirty = false;
  function setDirty(v) {
    dirty = v;
    const m = document.getElementById("unsaved");
    if (m) m.hidden = !v;
  }
  document.addEventListener("input", function (evt) {
    if (evt.target && evt.target.id === "note-text") setDirty(true);
  });
  document.addEventListener("keydown", function (evt) {
    if ((evt.ctrlKey || evt.metaKey) && evt.key.toLowerCase() === "s") {
      const form = document.querySelector("form.editor");
      if (form) {
        evt.preventDefault();
        htmx.trigger(form, "submit");
      }
    }
  });
  let submitted = null;
  document.addEventListener("htmx:beforeRequest", function (evt) {
    const el = evt.detail.elt;
    if (el && el.matches && el.matches("form.editor")) {
      const ta = document.getElementById("note-text");
      submitted = ta ? ta.value : null;
    }
  });
  document.addEventListener("htmx:afterRequest", function (evt) {
    const el = evt.detail.elt;
    if (el && el.matches && el.matches("form.editor") && evt.detail.successful) {
      // Only clean if nothing was typed while the save was in flight.
      const ta = document.getElementById("note-text");
      if (ta && ta.value === submitted) setDirty(false);
    }
  });
  window.atlasHasUnsaved = function () { return dirty; };
  window.addEventListener("beforeunload", function (evt) {
    if (dirty) {
      evt.preventDefault();
      evt.returnValue = "";
    }
  });
})();
