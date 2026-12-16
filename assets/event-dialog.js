(function () {
  "use strict";
  const dialog = document.getElementById("event-dialog");
  const content = document.getElementById("event-dialog-content");
  const status = document.getElementById("event-dialog-status");
  const title = document.getElementById("event-dialog-title");
  let opener = null;
  let load = null;
  let saving = false;
  let pressedBackdrop = false;

  function setStatus(message = "") {
    status.hidden = !message;
    status.textContent = message;
  }

  function showForm(html) {
    content.innerHTML = html;
    content.dispatchEvent(new Event("atlas:event-form", { bubbles: true }));
  }

  async function openEvent(url, trigger, heading = "Add event") {
    if (typeof dialog.showModal !== "function") {
      window.location.assign(url);
      return;
    }
    const navigating = dialog.open;
    if (saving || (navigating && !content.contains(trigger))) return;
    load?.abort();
    if (!navigating) {
      content.replaceChildren();
      pressedBackdrop = false;
      opener = trigger;
      title.textContent = heading;
      dialog.showModal();
    }
    setStatus("Loading event…");
    const request = new AbortController();
    load = request;
    const endpoint = new URL(url, location.href);
    endpoint.searchParams.set("dialog", "true");
    try {
      const response = await fetch(endpoint, { signal: request.signal });
      if (!response.ok) {
        if (load === request) {
          setStatus(response.status === 409 || response.status === 404
            ? "This event changed. Refresh Calendar and reopen it."
            : "Could not load the event. Try again.");
        }
        return;
      }
      const html = await response.text();
      if (load !== request || !dialog.open) return;
      title.textContent = heading;
      showForm(html);
      setStatus();
      const focus = content.querySelector("[data-event-focus], #event-title, button[type=submit]");
      (focus ?? dialog.querySelector("[data-event-dismiss]")).focus();
    } catch {
      if (load === request) setStatus("Could not load the event. Try again.");
    }
  }

  document.addEventListener("click", function (event) {
    const link = event.target.closest("a[data-event-dialog]");
    if (!link || event.defaultPrevented || event.button !== 0
        || event.ctrlKey || event.metaKey || event.shiftKey || event.altKey) return;
    event.preventDefault();
    openEvent(link.href, link, link.dataset.eventDialog || undefined);
  });

  document.addEventListener("dblclick", function (event) {
    const day = event.target.closest("[data-add-event]");
    if (!day) return;
    const control = event.target.closest("a, button");
    if (control && control !== day) return;
    openEvent(day.dataset.addEvent, control || day.querySelector("[data-event-dialog]"));
  });

  dialog.addEventListener("pointerdown", function (event) {
    pressedBackdrop = event.target === dialog;
  });
  dialog.addEventListener("click", function (event) {
    if (saving) return;
    const clickedBackdrop = event.target === dialog && pressedBackdrop;
    if (clickedBackdrop || event.target.closest("[data-event-dismiss]")) dialog.close();
    pressedBackdrop = false;
  });
  dialog.addEventListener("cancel", function (event) {
    if (saving) event.preventDefault();
  });
  dialog.addEventListener("close", function () {
    // A click can reopen the dialog before the previous close event runs.
    if (dialog.open) return;
    load?.abort();
    load = null;
    content.replaceChildren();
    if (opener) {
      const focusKey = opener.matches("[data-cal-date]") ? "data-cal-date" : "href";
      const replacement = opener.isConnected ? opener : Array.from(document.querySelectorAll("[data-cal-date], [data-event-dialog]"))
        .find(control => control.getAttribute(focusKey) === opener.getAttribute(focusKey));
      replacement?.focus({ preventScroll: true });
    }
    opener = null;
  });

  dialog.addEventListener("submit", async function (event) {
    if (event.defaultPrevented) return;
    event.preventDefault();
    if (saving) return;
    saving = true;
    const form = event.target;
    const controls = Array.from(dialog.querySelectorAll("button"));
    controls.forEach(button => { button.disabled = true; });
    setStatus("Saving event…");
    try {
      const response = await fetch(form.action, {
        method: "POST",
        body: new URLSearchParams(new FormData(form)),
      });
      if (response.status === 204) {
        dialog.close();
        htmx.trigger(document.body, "atlas:changed");
      } else if ((response.status === 422 || response.status === 409)
          && response.headers.get("content-type")?.startsWith("text/html")) {
        showForm(await response.text());
        setStatus();
        content.querySelector("[role=alert]")?.focus();
      } else if (response.status === 409 || response.status === 404) {
        setStatus("This event changed. Refresh Calendar and reopen it.");
      } else {
        setStatus("Atlas could not confirm the save. Check the calendar before trying again.");
      }
    } catch {
      setStatus("Atlas could not confirm the save. Check the calendar before trying again.");
    } finally {
      saving = false;
      controls.forEach(button => { button.disabled = false; });
    }
  });
})();
