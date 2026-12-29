(function () {
  "use strict";
  const dash = document.getElementById("dash");
  const tools = document.getElementById("dashboard-layout-tools");
  const toggle = document.getElementById("dashboard-layout-toggle");
  const reset = document.getElementById("dashboard-layout-reset");
  const help = document.getElementById("dashboard-layout-help");
  const status = document.getElementById("dashboard-layout-status");
  const storageKey = "atlas.dashboard.tile-order";

  function tiles() {
    return Array.from(dash.querySelectorAll(".dashboard-grid > [data-tile]"));
  }

  function keys(items) {
    return items.map(tile => tile.dataset.tile);
  }

  const defaultOrder = keys(tiles());
  let order = defaultOrder;
  try {
    const saved = JSON.parse(localStorage.getItem(storageKey));
    if (Array.isArray(saved)) order = saved;
  } catch {
    // Use the built-in order if storage is unavailable or the preference is damaged.
  }

  let editing = false;
  let dragged = null;
  let marker = null;
  let refreshPending = false;
  let focusAfterRefresh = null;

  function applyOrder() {
    const items = tiles();
    const byKey = new Map(items.map(tile => [tile.dataset.tile, tile]));
    // Ignore removed tiles and append newly added tiles in their built-in order.
    const sorted = [...new Set([...order, ...byKey.keys()])].map(key => byKey.get(key)).filter(Boolean);
    if (sorted.some((tile, index) => tile !== items[index])) {
      items[0].parentElement.append(...sorted);
    }
    updateControls();
  }

  function updateControls() {
    const items = tiles();
    items.forEach((tile, index) => {
      tile.querySelector(".tile-order").hidden = !editing;
      tile.querySelector('[data-move="earlier"]').setAttribute("aria-disabled", index === 0);
      tile.querySelector('[data-move="later"]').setAttribute("aria-disabled", index === items.length - 1);
    });
  }

  function saveOrder(message) {
    order = keys(tiles());
    updateControls();
    try {
      localStorage.setItem(storageKey, JSON.stringify(order));
      status.removeAttribute("data-error");
      status.textContent = message;
    } catch {
      status.setAttribute("data-error", "");
      status.textContent = "The order changed for this window. Atlas couldn’t save it.";
    }
  }

  function moveTile(tile, target, after) {
    if (after) target.after(tile);
    else target.before(tile);
    const title = tile.querySelector(".tile-order").dataset.tileTitle;
    const position = tiles().indexOf(tile) + 1;
    saveOrder(title + " moved to position " + position + ".");
  }

  // The page applies the saved size before it is drawn, see base.html.
  const size = document.getElementById("dashboard-tile-size");
  const root = document.documentElement;
  size.value = String(Math.round((Number(root.style.getPropertyValue("--tile-zoom")) || 1) * 100));
  if (!size.value) size.value = "100";
  size.addEventListener("change", () => {
    root.style.setProperty("--tile-zoom", Number(size.value) / 100);
    root.toggleAttribute("data-small-tiles", size.value !== "100");
    try {
      localStorage.setItem("atlas:tile-size", size.value);
    } catch {
      // It still applies until the page is closed.
    }
  });

  tools.hidden = false;
  applyOrder();
  toggle.addEventListener("click", () => {
    editing = !editing;
    toggle.textContent = editing ? "Done" : "Reorder tiles";
    toggle.setAttribute("aria-expanded", editing);
    help.hidden = !editing;
    reset.hidden = !editing;
    updateControls();
  });
  reset.addEventListener("click", () => {
    order = defaultOrder;
    applyOrder();
    saveOrder("Default tile order restored.");
  });

  dash.addEventListener("click", event => {
    const button = event.target.closest("[data-move]");
    if (!editing || !button || button.getAttribute("aria-disabled") === "true") return;
    const tile = button.closest("[data-tile]");
    const later = button.dataset.move === "later";
    const target = later ? tile.nextElementSibling : tile.previousElementSibling;
    moveTile(tile, target, later);
    button.focus();
  });

  dash.addEventListener("dragstart", event => {
    const grip = event.target.closest(".tile-grip");
    if (!editing || !grip) return;
    dragged = grip.closest("[data-tile]");
    event.dataTransfer.setData("text/plain", dragged.dataset.tile);
    event.dataTransfer.effectAllowed = "move";
    dragged.setAttribute("data-dragging", "");
  });

  function edgeFor(event, target) {
    const bounds = target.getBoundingClientRect();
    const sharesRow = [target.previousElementSibling, target.nextElementSibling].some(tile =>
      tile && Math.abs(tile.getBoundingClientRect().top - bounds.top) < 1
    );
    if (sharesRow) return event.clientX < bounds.left + bounds.width / 2 ? "left" : "right";
    return event.clientY < bounds.top + bounds.height / 2 ? "top" : "bottom";
  }

  function clearMarker() {
    if (marker) marker.removeAttribute("data-drop-edge");
    marker = null;
  }

  dash.addEventListener("dragover", event => {
    if (!dragged) return;
    const target = event.target.closest("[data-tile]");
    if (marker !== target) clearMarker();
    if (!target || target === dragged) return;
    event.preventDefault();
    event.dataTransfer.dropEffect = "move";
    marker = target;
    marker.setAttribute("data-drop-edge", edgeFor(event, marker));
  });
  dash.addEventListener("dragleave", event => {
    if (marker && !marker.contains(event.relatedTarget)) clearMarker();
  });
  dash.addEventListener("drop", event => {
    const target = event.target.closest("[data-tile]");
    if (!dragged || !target || target === dragged) return;
    event.preventDefault();
    const edge = edgeFor(event, target);
    moveTile(dragged, target, edge === "right" || edge === "bottom");
    finishDrag();
  });
  document.addEventListener("dragend", finishDrag);

  function finishDrag() {
    if (!dragged) return;
    dragged.removeAttribute("data-dragging");
    dragged = null;
    clearMarker();
    if (refreshPending) {
      refreshPending = false;
      htmx.trigger(document.body, "atlas:changed");
    }
  }

  dash.addEventListener("htmx:beforeSwap", event => {
    if (event.detail.target !== dash) return;
    if (dragged) {
      event.preventDefault();
      refreshPending = true;
      return;
    }
    const active = document.activeElement;
    if (dash.contains(active) && active.matches("[data-move]")) {
      focusAfterRefresh = { key: active.closest("[data-tile]").dataset.tile, move: active.dataset.move };
    }
  });
  dash.addEventListener("htmx:afterSwap", event => {
    if (event.detail.target !== dash) return;
    applyOrder();
    if (focusAfterRefresh) {
      const { key, move } = focusAfterRefresh;
      const tile = tiles().find(tile => tile.dataset.tile === key);
      tile?.querySelector('[data-move="' + move + '"]').focus({ preventScroll: true });
      focusAfterRefresh = null;
    }
  });
})();
