(function () {
  "use strict";
  const status = document.getElementById("note-workspace-status");
  const editor = document.getElementById("note-editor");
  const folderDialog = document.getElementById("new-folder-dialog");
  const folderForm = folderDialog.querySelector("form");
  const folderCancel = folderDialog.querySelector("[data-cancel-folder]");
  const folderError = folderDialog.querySelector("[role=alert]");
  const top = document.getElementById("notes-top");
  const editorControls = document.getElementById("notes-editor-controls");
  let dragging;
  let cutPage;
  let marker;
  let placing = false;
  let refreshPending = false;
  let focusId;
  let folderOpener;

  function sizeStickyControls() {
    const topHeight = top.offsetHeight;
    document.documentElement.style.setProperty("--notes-top-height", topHeight + "px");
    document.documentElement.style.scrollPaddingTop = (topHeight + (editorControls?.offsetHeight ?? 0) + 8) + "px";
  }
  const stickyResize = new ResizeObserver(sizeStickyControls);
  stickyResize.observe(top);
  if (editorControls) stickyResize.observe(editorControls);
  sizeStickyControls();

  function showStatus(text, failed = false) {
    status.hidden = !text;
    status.textContent = text;
    status.classList.toggle("note-action-error", failed);
  }

  function showFolderError(text) {
    folderError.textContent = text;
    folderError.hidden = !text;
  }

  document.querySelectorAll("[data-new-folder]").forEach(button => {
    button.addEventListener("click", () => {
      folderOpener = button;
      const section = button.dataset.folderKind === "section";
      folderForm.reset();
      folderForm.elements.parent.value = button.dataset.newFolder;
      document.getElementById("new-folder-title").textContent = section ? "New section" : "New notebook";
      document.getElementById("new-folder-label").textContent = section ? "Section name" : "Notebook name";
      showFolderError("");
      folderDialog.showModal();
    });
  });
  folderCancel.addEventListener("click", () => folderDialog.close());
  folderDialog.addEventListener("close", () => folderOpener?.focus());
  folderDialog.addEventListener("cancel", event => {
    if (folderCancel.disabled) event.preventDefault();
  });

  function pageData(row) {
    const { notePage: path, noteId: id, noteFolder: folder } = row.dataset;
    return { path, id, folder };
  }

  function clearMarker() {
    marker?.removeAttribute("data-page-drop");
    marker = undefined;
  }

  function endDrag() {
    document.querySelector("[data-page-dragging]")?.removeAttribute("data-page-dragging");
    dragging = undefined;
    clearMarker();
    if (refreshPending && !placing) {
      refreshPending = false;
      htmx.trigger(document.body, "atlas:changed");
    }
  }

  function targetAt(event) {
    const row = event.target.closest("[data-page-order] [data-note-page]");
    if (row && row.dataset.noteId !== dragging.id) {
      const bounds = row.getBoundingClientRect();
      const after = event.clientY >= bounds.top + bounds.height / 2;
      return { element: row, folder: row.dataset.noteFolder, anchor: row.dataset.notePage, after };
    }
    const element = event.target.closest("[data-page-destination]");
    if (element && element.dataset.pageDestination !== dragging.folder) {
      return { element, folder: element.dataset.pageDestination };
    }
  }

  async function place(page, destination, keepFocus = false) {
    if (placing) return;
    placing = true;
    if (editor) editor.inert = true;
    showStatus("");
    try {
      if (await window.atlasSaveNote?.() === false) return;
      const response = await fetch("/notes/pages/place", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ ...page, folder: destination.folder, anchor: destination.anchor, after: !!destination.after })
      });
      if (!response.ok) {
        showStatus((await response.text()).slice(0, 240) || "Could not place this page.", true);
        return;
      }
      const result = await response.json();
      if (result.moved) {
        location.assign(result.href);
      } else {
        if (keepFocus) focusId = page.id;
      }
    } catch {
      showStatus("Could not reach Atlas. Try moving the page again.", true);
    } finally {
      placing = false;
      if (editor) editor.inert = false;
      refreshPending = false;
      htmx.trigger(document.body, "atlas:changed");
    }
  }

  document.addEventListener("dragstart", event => {
    const row = event.target.closest("[data-note-page]");
    if (!row || placing) return;
    dragging = pageData(row);
    row.setAttribute("data-page-dragging", "");
    event.dataTransfer.setData("application/x-atlas-note", dragging.id);
    event.dataTransfer.effectAllowed = "move";
  });
  document.addEventListener("dragover", event => {
    if (!dragging) return;
    clearMarker();
    const target = targetAt(event);
    if (!target) return;
    event.preventDefault();
    event.dataTransfer.dropEffect = "move";
    marker = target.element;
    marker.dataset.pageDrop = target.anchor ? (target.after ? "after" : "before") : "folder";
  });
  document.addEventListener("dragleave", event => {
    if (marker && !marker.contains(event.relatedTarget)) clearMarker();
  });
  document.addEventListener("drop", event => {
    if (!dragging) return;
    const destination = targetAt(event);
    if (!destination) return;
    event.preventDefault();
    void place(dragging, destination);
    endDrag();
  });
  document.addEventListener("dragend", endDrag);

  document.addEventListener("keydown", event => {
    const shortcut = event.ctrlKey || event.metaKey;
    const page = event.target.closest("[data-note-page]");
    const target = event.target.closest("[data-page-destination]");
    if (shortcut && event.key.toLowerCase() === "x" && page) {
      event.preventDefault();
      cutPage = pageData(page);
      showStatus("Page selected. Focus a notebook or section and paste to move it.");
      return;
    }
    if (shortcut && event.key.toLowerCase() === "v" && target && cutPage) {
      event.preventDefault();
      if (cutPage.folder !== target.dataset.pageDestination) {
        void place(cutPage, { folder: target.dataset.pageDestination });
      }
      return;
    }
    const row = event.target.closest("[data-page-order] [data-note-page]");
    if (!row || !event.altKey || !["ArrowUp", "ArrowDown"].includes(event.key)) return;
    event.preventDefault();
    const after = event.key === "ArrowDown";
    const neighbor = after ? row.nextElementSibling : row.previousElementSibling;
    if (!neighbor?.matches("[data-note-page]")) return;
    void place(pageData(row), { folder: row.dataset.noteFolder, anchor: neighbor.dataset.notePage, after }, true);
  });

  document.addEventListener("htmx:beforeSwap", event => {
    if (event.detail.target.id === "notes-pages" && (dragging || placing)) {
      event.preventDefault();
      refreshPending = true;
    }
  });
  document.addEventListener("htmx:afterSwap", event => {
    if (event.detail.target.id !== "notes-pages" || !focusId) return;
    [...document.querySelectorAll("[data-note-id]")].find(row => row.dataset.noteId === focusId)?.focus();
    focusId = undefined;
  });

  document.addEventListener("click", async event => {
    if (event.defaultPrevented || event.button !== 0 || event.ctrlKey || event.metaKey || event.altKey || event.shiftKey ||
        !window.atlasHasUnsaved?.()) return;
    const link = event.target.closest("a[href]");
    if (!link || (link.target && link.target !== "_self") || link.hasAttribute("download") ||
        link.getAttribute("href").startsWith("#")) return;
    event.preventDefault();
    if (await window.atlasSaveNote()) location.assign(link.href);
  });

  window.navigation?.addEventListener("navigate", async event => {
    if (!event.cancelable || event.navigationType !== "traverse" || event.destination.sameDocument ||
        !window.atlasHasUnsaved?.()) return;
    event.preventDefault();
    event.stopImmediatePropagation();
    if (await window.atlasSaveNote()) window.navigation.traverseTo(event.destination.key);
  }, true);

  document.addEventListener("submit", async event => {
    if (event.defaultPrevented) return;
    const form = event.target;
    if (!form.matches("form[data-note-action]")) {
      if (form.matches(".note-search") && window.atlasHasUnsaved?.()) {
        event.preventDefault();
        if (await window.atlasSaveNote()) form.requestSubmit();
      }
      return;
    }
    event.preventDefault();
    const button = form.querySelector('button[type="submit"], button:not([type])');
    if (button.disabled) return;
    const body = new URLSearchParams(new FormData(form));
    button.disabled = true;
    if (editor) editor.inert = true;
    const creatingFolder = form === folderForm;
    const report = creatingFolder ? showFolderError : text => showStatus(text, Boolean(text));
    if (creatingFolder) folderCancel.disabled = true;
    report("");
    try {
      if (await window.atlasSaveNote?.() === false) {
        report("Resolve the unsaved changes on the open page, then try again.");
        return;
      }
      const response = await fetch(form.action, { method: "POST", body });
      if (response.ok && response.redirected) {
        location.assign(response.url);
      } else {
        report((await response.text()).slice(0, 250) || "Atlas could not save this change.");
      }
    } catch {
      report("Atlas is not responding. Try again.");
    } finally {
      button.disabled = false;
      if (editor) editor.inert = false;
      if (creatingFolder) folderCancel.disabled = false;
    }
  });
})();
