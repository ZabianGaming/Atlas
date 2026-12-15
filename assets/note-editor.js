(function () {
  "use strict";
  const shell = document.getElementById("note-editor");
  const editor = document.getElementById("note-text");
  const title = document.getElementById("note-title");
  const status = document.getElementById("note-save-status");
  const retry = document.getElementById("note-save-retry");
  const recovery = document.getElementById("note-save-recovery");
  const linkDialog = document.getElementById("note-link-dialog");
  const fontSize = document.getElementById("note-font-size");
  const paragraph = document.getElementById("note-paragraph");
  const alignment = document.getElementById("note-alignment");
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
  const rgbHex = value => {
    if (/^#[\da-f]{6}$/i.test(value)) return value.toLowerCase();
    const rgb = value?.match(/^rgb\(\s*(\d+),\s*(\d+),\s*(\d+)\s*\)$/);
    return rgb ? "#" + rgb.slice(1).map(channel => Number(channel).toString(16).padStart(2, "0")).join("") : null;
  };
  function inlineStyles(node) {
    const values = [];
    const size = node.style.fontSize;
    if (/^\d+pt$/.test(size) && parseInt(size, 10) >= 8 && parseInt(size, 10) <= 72) values.push("font-size:" + size);
    const color = rgbHex(node.style.color || node.getAttribute("color"));
    const highlight = rgbHex(node.style.backgroundColor);
    if (color) values.push("color:" + color);
    if (highlight) values.push("background-color:" + highlight);
    return values;
  }
  function layoutStyles(node) {
    const values = [];
    const align = node.style.textAlign || node.getAttribute("align");
    const margin = node.style.marginLeft || node.style.marginInlineStart;
    if (["left", "center", "right", "justify"].includes(align)) values.push("text-align:" + align);
    if (/^\d+px$/.test(margin) && parseInt(margin, 10) <= 240) values.push("margin-left:" + margin);
    return values;
  }
  function styled(content, styles) {
    return content && styles.length ? '<span style="' + styles.join(";") + '">' + content + "</span>" : content;
  }
  converter.addRule("inlineFormatting", {
    filter: ["span", "font", "u", "sub", "sup", "b", "strong", "i", "em", "s", "strike", "del"],
    replacement: (content, node) => {
      if (!content) return "";
      const tag = node.nodeName.toLowerCase();
      const layout = layoutStyles(node);
      const styles = inlineStyles(node).concat(layout.length ? ["display:block", ...layout] : []);
      let result = styled(content, styles);
      if (["u", "sub", "sup"].includes(tag)) result = "<" + tag + ">" + result + "</" + tag + ">";
      if (["b", "strong"].includes(tag)) result = "**" + result + "**";
      if (["i", "em"].includes(tag)) result = "*" + result + "*";
      if (tag !== "u" && node.style.textDecorationLine.includes("underline")) result = "<u>" + result + "</u>";
      if (["s", "strike", "del"].includes(tag) || node.style.textDecorationLine.includes("line-through")) result = "~~" + result + "~~";
      return result;
    }
  });
  converter.addRule("paragraphLayout", {
    filter: node => /^(P|DIV|BLOCKQUOTE|H[1-6])$/.test(node.nodeName) && layoutStyles(node).length > 0,
    replacement: (content, node) => {
      if (!content.trim()) return "";
      const heading = /^H[1-6]$/.test(node.nodeName) ? "#".repeat(Number(node.nodeName[1])) + " " : "";
      const parts = content.trim().split(/\n{2,}/).map(part => styled(part, ["display:block", ...layoutStyles(node)]));
      return "\n\n" + heading + parts.join("\n\n") + "\n\n";
    }
  });

  // Restore block layout onto the actual paragraph so native alignment
  // commands can replace it instead of styling an outer wrapper.
  for (const span of editor.querySelectorAll('span[style*="display:block"]')) {
    const parent = span.parentElement;
    if (parent.matches("p,h1,h2,h3,h4,h5,h6") && parent.childElementCount === 1 &&
        parent.textContent.trim() === span.textContent.trim() && inlineStyles(span).length === 0) {
      parent.style.textAlign = span.style.textAlign;
      parent.style.marginLeft = span.style.marginLeft;
      span.replaceWith(...span.childNodes);
    }
  }
  editor.querySelectorAll('input[type="checkbox"]').forEach(input => { input.disabled = false; });
  const original = new Map([...editor.children].map(block => [
    block.dataset.noteBlock, { html: block.innerHTML, prefix: block.dataset.prefix, markdown: block.dataset.markdown }
  ]));
  editor.contentEditable = "true";
  let base = shell.dataset.base;
  let savedTitle = title?.value;
  let savedHtml = editor.innerHTML;
  let timer;
  let dirtySince;
  let saving;
  let flushing;
  let reopening = false;
  const saveIdleMs = 1500;
  const saveMaxMs = 15000;
  let selection;
  let lastRange;
  let pendingSize = "11";

  function normalizeSize() {
    for (const font of editor.querySelectorAll('font[size="7"]')) {
      font.style.fontSize = pendingSize + "pt";
      font.removeAttribute("size");
    }
  }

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
    return !reopening && (title?.value !== savedTitle || editor.innerHTML !== savedHtml);
  }

  function showStatus(message, failed = false) {
    status.textContent = message;
    status.classList.toggle("note-action-error", failed);
    retry.hidden = !failed;
    recovery.hidden = !failed;
  }

  async function writeChanges() {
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
        const message = response.status === 409 ? "The saved page changed while you were editing."
          : response.status === 404 ? "The page was moved or deleted while you were editing."
          : (await response.text()).slice(0, 240) || "Could not save this page.";
        showStatus(message, true);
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
    return true;
  }

  function saveSnapshot() {
    clearTimeout(timer);
    if (!saving && dirty()) {
      dirtySince = undefined;
      saving = writeChanges().finally(() => { saving = undefined; });
    }
    return saving;
  }

  async function flushChanges() {
    while (saving || dirty()) {
      if (!await saveSnapshot()) return false;
    }
    showStatus("Saved");
    return true;
  }

  function save() {
    clearTimeout(timer);
    flushing ??= flushChanges().finally(() => { flushing = undefined; });
    return flushing;
  }

  function queueSave() {
    clearTimeout(timer);
    if (!dirty()) {
      dirtySince = undefined;
      if (!saving) showStatus("Saved");
      return;
    }
    const now = performance.now();
    dirtySince ??= now;
    if (saving || flushing) return;
    if (retry.hidden) showStatus("Unsaved changes");
    const delay = Math.min(saveIdleMs, Math.max(0, saveMaxMs - (now - dirtySince)));
    timer = setTimeout(async () => {
      if (await saveSnapshot()) queueSave();
    }, delay);
  }

  function editorRange() {
    const current = window.getSelection();
    if (current.rangeCount && editor.contains(current.anchorNode) && editor.contains(current.focusNode) &&
        (editor.contains(document.activeElement) || document.activeElement === editor)) {
      return current.getRangeAt(0).cloneRange();
    }
    if (lastRange && editor.contains(lastRange.commonAncestorContainer)) return lastRange.cloneRange();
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
    bold: ["bold"], italic: ["italic"], underline: ["underline"], strikeThrough: ["strikeThrough"],
    subscript: ["subscript"], superscript: ["superscript"],
    list: ["insertUnorderedList"], numbered: ["insertOrderedList"], indent: ["indent"], outdent: ["outdent"],
    clear: ["removeFormat"], code: ["formatBlock", "pre"],
    table: ["insertHTML", "<table><thead><tr><th>Column</th><th>Column</th></tr></thead><tbody><tr><td>Value</td><td>Value</td></tr></tbody></table><p><br></p>"]
  };
  function applyCommand(command, value) {
    restoreSelection(editorRange());
    document.execCommand(command, false, value);
    normalizeSize();
    queueSave();
  }

  function adjustIndent(range, direction) {
    const blocks = [...editor.querySelectorAll("p,h1,h2,h3,h4,h5,h6")].filter(block => range.intersectsNode(block));
    if (!blocks.length || blocks.some(block => block.closest("li"))) {
      document.execCommand(direction === 1 ? "indent" : "outdent");
      return;
    }
    for (const block of blocks) {
      const margin = parseInt(block.style.marginLeft, 10) || 0;
      const next = Math.max(0, Math.min(240, margin + 24 * direction));
      block.style.marginLeft = next ? next + "px" : "";
    }
  }
  fontSize.addEventListener("change", () => {
    pendingSize = fontSize.value || "11";
    document.execCommand("styleWithCSS", false, false);
    applyCommand("fontSize", "7");
  });
  paragraph.addEventListener("change", () => applyCommand("formatBlock", paragraph.value));
  alignment.addEventListener("change", () => applyCommand("justify" + alignment.value, null));
  const textColor = document.getElementById("note-color");
  const highlight = document.getElementById("note-highlight");
  textColor.addEventListener("change", () => applyCommand("foreColor", textColor.value));
  highlight.addEventListener("change", () => applyCommand("hiliteColor", highlight.value));

  document.addEventListener("selectionchange", () => {
    const current = window.getSelection();
    if ((document.activeElement !== editor && !editor.contains(document.activeElement)) ||
        !current.rangeCount || !editor.contains(current.anchorNode) || !editor.contains(current.focusNode)) return;
    lastRange = current.getRangeAt(0).cloneRange();
    const element = current.anchorNode.nodeType === Node.ELEMENT_NODE ? current.anchorNode : current.anchorNode.parentElement;
    const size = Math.round(parseFloat(getComputedStyle(element).fontSize) * .75);
    fontSize.value = [...fontSize.options].some(option => option.value === String(size)) ? String(size) : "";
    paragraph.value = element.closest("h1,h2,h3")?.nodeName.toLowerCase() || "p";
    const block = element.closest("p,h1,h2,h3,div,li");
    const align = block ? getComputedStyle(block).textAlign : "";
    alignment.value = ["center", "right", "justify"].includes(align) ? align : "left";
    for (const button of shell.querySelectorAll("[data-note-format][aria-pressed]")) {
      button.setAttribute("aria-pressed", String(document.queryCommandState(commands[button.dataset.noteFormat][0])));
    }
  });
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
      } else if (command === "indent" || command === "outdent") {
        adjustIndent(range, command === "indent" ? 1 : -1);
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

  function trimLinkPunctuation(text) {
    const opening = { ")": "(", "]": "[", "}": "{" };
    while (text) {
      const last = text.at(-1);
      if (/[.,!?;:]/.test(last)) {
        text = text.slice(0, -1);
      } else if (opening[last] && text.split(last).length > text.split(opening[last]).length) {
        text = text.slice(0, -1);
      } else {
        break;
      }
    }
    return text;
  }

  function* webLinks(text) {
    const pattern = /(^|[\s([{"'“‘<])((?:https?:\/\/|www\.)[^\s<>"'“”‘’`]+)/giu;
    for (const match of text.matchAll(pattern)) {
      const label = trimLinkPunctuation(match[2]);
      const address = /^www\./i.test(label) ? "https://" + label : label;
      let url;
      try {
        url = new URL(address);
      } catch {
        continue;
      }
      if (url.protocol !== "http:" && url.protocol !== "https:") continue;
      const link = document.createElement("a");
      link.href = url.href;
      link.textContent = label;
      const start = match.index + match[1].length;
      yield { start, end: start + label.length, tokenEnd: match.index + match[0].length, link };
    }
  }

  function insideLinkOrCode(node) {
    const element = node?.nodeType === Node.ELEMENT_NODE ? node : node?.parentElement;
    return element?.closest("a,code,pre");
  }

  editor.addEventListener("click", event => {
    const link = event.target.closest("a[href]");
    if (!link) return;
    event.preventDefault();
    if ((event.ctrlKey || event.metaKey) && ["http:", "https:", "mailto:"].includes(link.protocol)) {
      window.open(link.href, "_blank", "noopener,noreferrer");
    }
  });
  editor.addEventListener("change", event => {
    if (event.target.matches('input[type="checkbox"]')) {
      event.target.toggleAttribute("checked", event.target.checked);
      queueSave();
    }
  });
  editor.addEventListener("paste", event => {
    event.preventDefault();
    const text = event.clipboardData?.getData("text/plain") ?? "";
    const links = insideLinkOrCode(window.getSelection()?.anchorNode) ? [] : [...webLinks(text)];
    if (links.length) {
      const fragment = document.createElement("div");
      const appendText = value => {
        value.split(/\r\n?|\n/).forEach((line, index) => {
          if (index) fragment.append(document.createElement("br"));
          fragment.append(line);
        });
      };
      let offset = 0;
      for (const { start, end, link } of links) {
        appendText(text.slice(offset, start));
        fragment.append(link);
        offset = end;
      }
      appendText(text.slice(offset));
      document.execCommand("insertHTML", false, fragment.innerHTML);
    } else {
      document.execCommand("insertText", false, text);
    }
    queueSave();
  });
  editor.addEventListener("beforeinput", event => {
    if (event.inputType !== "insertText" || event.data !== " " || event.isComposing || !event.cancelable) return;
    const current = window.getSelection();
    const node = current?.anchorNode;
    if (!current?.isCollapsed || node?.nodeType !== Node.TEXT_NODE || insideLinkOrCode(node)) return;
    const text = node.data.slice(0, current.anchorOffset);
    const match = [...webLinks(text)].at(-1);
    if (match?.tokenEnd !== text.length) return;
    const fragment = document.createElement("div");
    fragment.append(match.link, text.slice(match.end), "\u00a0");
    event.preventDefault();
    current.setBaseAndExtent(node, match.start, node, text.length);
    document.execCommand("insertHTML", false, fragment.innerHTML);
    queueSave();
  });
  editor.addEventListener("drop", event => event.preventDefault());
  editor.addEventListener("input", () => {
    normalizeSize();
    queueSave();
  });
  title?.addEventListener("input", queueSave);
  title?.addEventListener("keydown", event => {
    if (event.key !== "Enter" || event.isComposing) return;
    event.preventDefault();
    restoreSelection(editorRange());
  });
  retry.addEventListener("click", save);
  document.getElementById("note-download-draft").addEventListener("click", () => {
    const header = title ? "---\ntitle: " + JSON.stringify(title.value) + "\n---\n" : "";
    const url = URL.createObjectURL(new Blob([header, markdown()], { type: "text/markdown;charset=utf-8" }));
    const download = document.createElement("a");
    download.href = url;
    download.download = "Atlas note draft.md";
    download.click();
    setTimeout(() => URL.revokeObjectURL(url), 1000);
  });
  document.getElementById("note-reopen-saved").addEventListener("click", () => {
    if (dirty() && !window.confirm("Reopen the saved page and discard unsaved edits? Cancel to download a draft first.")) return;
    reopening = true;
    clearTimeout(timer);
    const params = new URLSearchParams({ resume: "true", id: shell.dataset.id, folder: shell.dataset.noteSectionPath ?? "" });
    location.replace("/notes?" + params);
  });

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
