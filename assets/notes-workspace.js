(function () {
  "use strict";
  const status = document.getElementById("note-workspace-status");
  const editor = document.getElementById("note-editor");
  const folderDialog = document.getElementById("new-folder-dialog");
  const folderForm = folderDialog.querySelector("form");
  const folderCancel = folderDialog.querySelector("[data-cancel-folder]");
  const folderError = folderDialog.querySelector("[role=alert]");
  const newSection = document.getElementById("new-section");
  const top = document.getElementById("notes-top");
  const editorControls = document.getElementById("notes-editor-controls");
  const menu = document.getElementById("notes-context-menu");
  const makeSubpage = menu.querySelector("[data-make-subpage]");
  const promote = menu.querySelector("[data-promote-page]");
  const trashTarget = menu.querySelector("[data-trash-target]");
  const parentDialog = document.getElementById("notes-parent-dialog");
  const purgeDialog = document.getElementById("notes-purge-dialog");
  let dragging;
  let cutPage;
  let marker;
  let placing = false;
  let refreshPending = false;
  let focusId;
  let contextTarget;
  let dialogOpener;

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

  newSection.addEventListener("click", () => {
    folderForm.reset();
    showFolderError("");
    folderDialog.showModal();
  });
  folderCancel.addEventListener("click", () => folderDialog.close());
  folderDialog.addEventListener("close", () => newSection.focus());
  folderDialog.addEventListener("cancel", event => {
    if (folderCancel.disabled) event.preventDefault();
  });

  function pageData(row) {
    const { notePage: path, noteId: id, noteFolder: folder, noteParent: parent } = row.dataset;
    return { path, id, folder, parent };
  }

  function parentChoices(row) {
    const pages = [...document.querySelectorAll("[data-note-page]")]
      .filter(page => page.dataset.noteFolder === row.dataset.noteFolder);
    const byId = new Map(pages.map(page => [page.dataset.noteId, page]));
    return pages.filter(page => {
      if (page === row || Number(page.dataset.noteDepth) >= 2) return false;
      const parent = byId.get(page.dataset.noteParent);
      return parent !== row && parent?.dataset.noteParent !== row.dataset.noteId;
    });
  }

  function closeContext(restoreFocus = false) {
    menu.hidden = true;
    if (restoreFocus) contextTarget?.focus({ preventScroll: true });
  }

  function openContext(target, x, y) {
    contextTarget = target;
    const isPage = target.hasAttribute("data-note-page");
    const data = target.dataset;
    makeSubpage.hidden = !isPage || !parentChoices(target).length;
    promote.hidden = !isPage || !data.noteParent;
    promote.elements.path.value = data.notePage || "";
    promote.elements.id.value = data.noteId || "";
    trashTarget.elements.path.value = isPage ? data.notePage : data.pageDestination;
    trashTarget.elements.id.value = data.noteId || "";
    trashTarget.elements.section.value = String(!isPage);
    trashTarget.querySelector("button").textContent = isPage ? "Move page to Trash" : "Move section to Trash";
    menu.hidden = false;
    menu.style.left = Math.max(4, Math.min(x, innerWidth - menu.offsetWidth - 4)) + "px";
    menu.style.top = Math.max(4, Math.min(y, innerHeight - menu.offsetHeight - 4)) + "px";
    [...menu.querySelectorAll("button")].find(button => !button.closest("[hidden]"))?.focus({ preventScroll: true });
  }

  const contextSelector = "[data-note-page], [data-note-section]";
  document.addEventListener("contextmenu", event => {
    const target = event.target.closest(contextSelector);
    if (!target) {
      closeContext();
      return;
    }
    event.preventDefault();
    openContext(target, event.clientX, event.clientY);
  });
  document.addEventListener("pointerdown", event => {
    if (!menu.hidden && !menu.contains(event.target)) closeContext();
  });
  window.addEventListener("scroll", () => closeContext(), { passive: true });

  makeSubpage.addEventListener("click", () => {
    const row = contextTarget;
    const form = parentDialog.querySelector("form");
    form.elements.path.value = row.dataset.notePage;
    form.elements.id.value = row.dataset.noteId;
    const select = form.elements.parent_id;
    select.replaceChildren(...parentChoices(row).map(candidate =>
      new Option(candidate.querySelector(".nt").textContent, candidate.dataset.noteId)
    ));
    if (row.dataset.noteParent) select.value = row.dataset.noteParent;
    closeContext();
    if (select.length) openNoteDialog(parentDialog, row);
  });

  function openNoteDialog(dialog, opener) {
    dialogOpener = opener;
    const error = dialog.querySelector("[role=alert]");
    error.textContent = "";
    error.hidden = true;
    dialog.showModal();
  }
  for (const dialog of [parentDialog, purgeDialog]) {
    const cancel = dialog.querySelector("[data-notes-dialog-cancel]");
    cancel.addEventListener("click", () => dialog.close());
    dialog.addEventListener("cancel", event => {
      if (cancel.disabled) event.preventDefault();
    });
    dialog.addEventListener("close", () => dialogOpener?.focus({ preventScroll: true }));
  }
  document.addEventListener("click", event => {
    const button = event.target.closest("[data-purge-id]");
    if (!button) return;
    purgeDialog.querySelector('input[name="id"]').value = button.dataset.purgeId;
    const contents = button.dataset.purgeSection === "true" ? " and all its pages" : "";
    document.getElementById("notes-purge-message").textContent =
      "“" + button.dataset.purgeTitle + "”" + contents + " will be permanently deleted. This cannot be undone.";
    openNoteDialog(purgeDialog, button);
  });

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
    if (row && row.dataset.noteId !== dragging.id && row.dataset.noteParent === dragging.parent) {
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
    if (event.key === "Escape" && !menu.hidden) {
      event.preventDefault();
      closeContext(true);
      return;
    }
    if (event.key === "ContextMenu" || (event.shiftKey && event.key === "F10")) {
      const item = event.target.closest(contextSelector);
      if (item) {
        event.preventDefault();
        const bounds = item.getBoundingClientRect();
        openContext(item, bounds.left, bounds.bottom);
        return;
      }
    }
    const shortcut = event.ctrlKey || event.metaKey;
    const page = event.target.closest("[data-note-page]");
    const target = event.target.closest("[data-page-destination]");
    if (shortcut && event.key.toLowerCase() === "x" && page) {
      event.preventDefault();
      cutPage = pageData(page);
      showStatus("Page selected. Focus a section and paste to move it.");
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
    let neighbor = after ? row.nextElementSibling : row.previousElementSibling;
    while (neighbor && neighbor.dataset.noteParent !== row.dataset.noteParent) {
      neighbor = after ? neighbor.nextElementSibling : neighbor.previousElementSibling;
    }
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
    if (event.detail.target.id !== "notes-pages") return;
    if (contextTarget && !contextTarget.isConnected) closeContext();
    if (!focusId) return;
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
    const dialog = form.closest("dialog");
    const error = dialog?.querySelector("[role=alert]");
    const cancel = dialog?.querySelector("[data-cancel-folder], [data-notes-dialog-cancel]");
    const report = text => {
      if (error) {
        error.textContent = text;
        error.hidden = !text;
      } else {
        showStatus(text, Boolean(text));
      }
    };
    if (menu.contains(form)) closeContext(true);
    if (cancel) cancel.disabled = true;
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
      if (cancel) cancel.disabled = false;
    }
  });
})();
