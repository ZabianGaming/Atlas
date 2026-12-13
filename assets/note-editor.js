(function () {
  "use strict";
  const shell = document.getElementById("note-editor");
  const editor = document.getElementById("note-text");
  const title = document.getElementById("note-title");
  const status = document.getElementById("note-save-status");
  const retry = document.getElementById("note-save-retry");
  const linkDialog = document.getElementById("note-link-dialog");
  const converter = new TurndownService({ headingStyle: "atx", codeBlockStyle: "fenced", bulletListMarker: "-" });
  converter.use(turndownPluginGfm.gfm);
  converter.addRule("paragraphDiv", {
    filter: "div",
    replacement: content => "\n\n" + content + "\n\n"
  });
  converter.addRule("editorCodeBlock", {
    filter: node => node.nodeName === "PRE" && node.firstElementChild?.nodeName !== "CODE",
    replacement: (_content, node) => {
      const text = node.textContent;
      const fence = "`".repeat(Math.max(3, ...(text.match(/`+/g) ?? []).map(run => run.length + 1)));
      return "\n\n" + fence + "\n" + text.replace(/\n$/, "") + "\n" + fence + "\n\n";
    }
  });
  editor.querySelectorAll('input[type="checkbox"]').forEach(input => { input.disabled = false; });
  const original = new Map([...editor.children].map(block => [
    block.dataset.noteBlock, { html: block.innerHTML, prefix: block.dataset.prefix, markdown: block.dataset.markdown }
  ]));
  editor.contentEditable = "true";
  let base = shell.dataset.base;
  let savedTitle = title?.value;
  let savedHtml = editor.innerHTML;
  let timer;
  let saving;
  let selection;

  function markdown() {
    const parts = [];
    const used = new Set();
    const pending = document.createElement("div");
    function convertPending() {
      if (!pending.hasChildNodes()) return;
      const text = converter.turndown(pending);
      if (text) parts.push({ text });
      pending.replaceChildren();
    }
    for (const node of editor.childNodes) {
      const key = node.dataset?.noteBlock;
      const block = original.get(key);
      if (block && !used.has(key)) {
        convertPending();
        if (node.innerHTML === block.html) {
          parts.push({ key, text: block.markdown });
        } else {
          const converted = converter.turndown(node);
          const originalEnd = block.markdown.match(/\n*$/)[0];
          if (converted) parts.push({ key, text: converted + originalEnd });
        }
        used.add(key);
      } else {
        pending.append(node.cloneNode(true));
      }
    }
    convertPending();
    const hasPrefix = new Set();
    let text = "";
    let previous = -1;
    parts.forEach(part => {
      const index = part.key === undefined ? NaN : Number(part.key);
      if (index === previous + 1) {
        text += original.get(part.key).prefix + part.text;
        hasPrefix.add(part.key);
      } else {
        text = appendBlock(text, part.text);
      }
      previous = index;
    });
    for (const [key, block] of original) {
      if (!hasPrefix.has(key) && block.prefix.trim()) text = appendBlock(text, block.prefix.trim());
    }
    if (previous === original.size - 1) return text + shell.dataset.unrendered;
    if (shell.dataset.unrendered.trim()) text = appendBlock(text, shell.dataset.unrendered.trim());
    return text && !text.endsWith("\n") ? text + "\n" : text;
  }

  function appendBlock(text, next) {
    return text ? text.replace(/\n*$/, "\n\n") + next : next;
  }

  function dirty() {
    return title?.value !== savedTitle || editor.innerHTML !== savedHtml;
  }

  function showStatus(message, failed = false) {
    status.textContent = message;
    status.classList.toggle("note-action-error", failed);
    retry.hidden = !failed;
  }

  async function writeChanges() {
    while (dirty()) {
      const nextTitle = title?.value;
      const nextHtml = editor.innerHTML;
      const changes = { path: shell.dataset.path, base };
      if (nextTitle !== savedTitle) changes.title = nextTitle;
      if (nextHtml !== savedHtml) changes.text = markdown();
      showStatus("Saving…");
      try {
        const body = JSON.stringify(changes);
        const response = await fetch("/notes/autosave", {
          method: "POST", headers: { "Content-Type": "application/json" }, body,
          keepalive: document.visibilityState === "hidden" && new Blob([body]).size < 60_000
        });
        if (!response.ok) {
          showStatus((await response.text()).slice(0, 240) || "Could not save this page.", true);
          return false;
        }
        base = (await response.json()).base;
        savedTitle = nextTitle;
        savedHtml = nextHtml;
        if (changes.title !== undefined) {
          const row = [...document.querySelectorAll("[data-note-id]")].find(link => link.dataset.noteId === shell.dataset.id);
          if (row) row.querySelector(".nt").textContent = nextTitle.trim() || "Untitled";
        }
      } catch {
        showStatus("Could not reach Atlas. Your edits are still here.", true);
        return false;
      }
    }
    showStatus("Saved");
    return true;
  }

  function save() {
    clearTimeout(timer);
    saving ??= writeChanges().finally(() => { saving = undefined; });
    return saving;
  }

  function queueSave() {
    clearTimeout(timer);
    if (!dirty()) return;
    showStatus("Saving…");
    timer = setTimeout(save, 550);
  }

  function editorRange() {
    const current = window.getSelection();
    if (current.rangeCount && editor.contains(current.anchorNode) && editor.contains(current.focusNode)) {
      return current.getRangeAt(0).cloneRange();
    }
    const range = document.createRange();
    range.selectNodeContents(editor);
    range.collapse(false);
    return range;
  }

  function restoreSelection(range) {
    editor.focus();
    const current = window.getSelection();
    current.removeAllRanges();
    current.addRange(range);
  }

  const commands = {
    paragraph: ["formatBlock", "p"], heading: ["formatBlock", "h2"],
    bold: ["bold"], italic: ["italic"], list: ["insertUnorderedList"], code: ["formatBlock", "pre"],
    table: ["insertHTML", "<table><thead><tr><th>Column</th><th>Column</th></tr></thead><tbody><tr><td>Value</td><td>Value</td></tr></tbody></table><p><br></p>"]
  };
  shell.querySelectorAll("[data-note-format]").forEach(button => {
    // Keep the selection when clicking a toolbar button with a mouse.
    button.addEventListener("mousedown", event => event.preventDefault());
    button.addEventListener("click", () => {
      const command = button.dataset.noteFormat;
      const range = editorRange();
      if (command === "link") {
        selection = range;
        linkDialog.querySelector("form").reset();
        linkDialog.showModal();
        return;
      }
      restoreSelection(range);
      if (command === "checklist") {
        const label = document.createElement("span");
        label.textContent = range.toString() || "Task";
        document.execCommand("insertHTML", false, "<ul><li><input type='checkbox'> " + label.innerHTML + "</li></ul>");
      } else {
        const [action, value] = commands[command];
        document.execCommand(action, false, value);
      }
      queueSave();
    });
  });

  const linkInput = linkDialog.querySelector("input");
  linkInput.addEventListener("input", () => linkInput.setCustomValidity(""));
  linkDialog.querySelector("[data-cancel-link]").addEventListener("click", () => linkDialog.close());
  linkDialog.querySelector("form").addEventListener("submit", event => {
    event.preventDefault();
    const url = linkInput.value.trim();
    try {
      if (!["http:", "https:", "mailto:"].includes(new URL(url, location.href).protocol)) throw Error();
    } catch {
      linkInput.setCustomValidity("Enter a web address, email link, or relative link.");
      linkInput.reportValidity();
      return;
    }
    linkDialog.close();
    restoreSelection(selection);
    if (selection.collapsed) {
      const link = document.createElement("a");
      link.setAttribute("href", url);
      link.textContent = url;
      document.execCommand("insertHTML", false, link.outerHTML);
    } else {
      document.execCommand("createLink", false, url);
    }
    queueSave();
  });

  editor.addEventListener("click", event => {
    if (event.target.closest("a")) event.preventDefault();
  });
  editor.addEventListener("change", event => {
    if (event.target.matches('input[type="checkbox"]')) {
      event.target.toggleAttribute("checked", event.target.checked);
      queueSave();
    }
  });
  editor.addEventListener("paste", event => {
    event.preventDefault();
    document.execCommand("insertText", false, event.clipboardData?.getData("text/plain") ?? "");
    queueSave();
  });
  editor.addEventListener("drop", event => event.preventDefault());
  editor.addEventListener("input", queueSave);
  title?.addEventListener("input", queueSave);
  title?.addEventListener("keydown", event => {
    if (event.key !== "Enter" || event.isComposing) return;
    event.preventDefault();
    restoreSelection(editorRange());
  });
  retry.addEventListener("click", save);

  window.atlasSaveNote = save;
  window.atlasHasUnsaved = dirty;
  document.addEventListener("keydown", event => {
    if ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === "s") {
      event.preventDefault();
      void save();
    }
  });
  document.addEventListener("visibilitychange", () => {
    if (document.visibilityState === "hidden" && dirty()) void save();
  });
  window.addEventListener("beforeunload", event => {
    if (!dirty()) return;
    void save();
    event.preventDefault();
    event.returnValue = "";
  });
})();
