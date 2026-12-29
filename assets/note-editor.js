(function () {
  "use strict";
  const shell = document.getElementById("note-editor");
  const editor = document.getElementById("note-text");
  const writingFlow = editor.parentElement;
  const title = document.getElementById("note-title");
  const status = document.getElementById("note-save-status");
  const retry = document.getElementById("note-save-retry");
  const recovery = document.getElementById("note-save-recovery");
  const linkDialog = document.getElementById("note-link-dialog");
  const fontSize = document.getElementById("note-font-size");
  const paragraph = document.getElementById("note-paragraph");
  const alignment = document.getElementById("note-alignment");
  const spacing = document.getElementById("note-spacing");
  const attachButton = document.getElementById("note-attach");
  const insertButton = document.getElementById("note-insert");
  const insertMenu = document.getElementById("note-insert-menu");
  const attachmentPicker = document.getElementById("note-attachment-picker");
  const attachmentStatus = document.getElementById("note-attachment-status");
  const photoMenu = document.getElementById("note-photo-menu");
  const photoChoices = [...photoMenu.querySelectorAll("[data-photo-placement]")];
  const photoSelection = document.getElementById("note-photo-selection");
  const photoResize = document.getElementById("note-photo-resize");
  const photoPreview = document.getElementById("note-photo-drop-preview");
  const spacingKey = "atlas:note-spacing";
  // Only changes how notes look here. Set first, because photos are placed by where the text is.
  function showSpacing() {
    editor.style.setProperty("--note-gap", spacing.value + "pt");
  }
  try {
    const stored = localStorage.getItem(spacingKey);
    // The first version had names instead of sizes.
    const saved = { "0.35": "4", "1": "10", "1.6": "16" }[stored] ?? stored;
    if ([...spacing.options].some(option => option.value === saved)) spacing.value = saved;
  } catch {
    // The usual spacing is used when browser storage is unavailable.
  }
  showSpacing();
  const attachmentEndpoint = "/notes/attachments";
  const attachmentPrefix = attachmentEndpoint + "/";
  const photoWrapperSelector = ".note-photo-inline,.note-photo-wrap,.note-photo-margin,.note-photo-free,.note-photo-free-wrap";
  const maxAttachmentSize = 25 * 1024 * 1024;
  const textTab = "\u2003";
  const converter = new TurndownService({
    headingStyle: "atx", codeBlockStyle: "fenced", bulletListMarker: "-",
    blankReplacement: (_content, node) => {
      const tabs = (node.textContent.match(/\u2003/g) ?? []).map(() => "&emsp;").join("");
      return node.isBlock ? "\n\n" + tabs + "\n\n" : tabs;
    }
  });
  const escapeMarkdown = converter.escape.bind(converter);
  converter.escape = text => escapeMarkdown(text).replaceAll(textTab, "&emsp;");
  converter.addRule("attachmentImage", {
    filter: node => node.matches(`img[src^="${attachmentPrefix}"]`),
    replacement: (_content, node) =>
      "![" + escapeMarkdown(node.alt) + "](" + node.getAttribute("src") + ")"
  });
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
  // Looks like the page's own text color, and is left out when saving.
  const automaticColor = "#eceefa";
  function insideColor(node) {
    const outer = node.parentElement?.closest('[color],[style*="color:"]');
    if (!outer) return false;
    const color = rgbHex(outer.style.color || outer.getAttribute("color"));
    return color && color !== automaticColor ? true : insideColor(outer);
  }
  function inlineStyles(node) {
    const values = [];
    const size = node.style.fontSize;
    if (/^\d+pt$/.test(size) && parseInt(size, 10) >= 8 && parseInt(size, 10) <= 72) values.push("font-size:" + size);
    const color = rgbHex(node.style.color || node.getAttribute("color"));
    const highlight = rgbHex(node.style.backgroundColor);
    if (color && (color !== automaticColor || insideColor(node))) values.push("color:" + color);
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

  converter.addRule("photoPlacement", {
    filter: node => node.matches(photoWrapperSelector) && !!node.querySelector(":scope > img"),
    replacement: (content, node) => {
      const width = node.style.getPropertyValue("--note-photo-width");
      const mode = photoMode(node);
      let dimensions = /^\d+px$/.test(width) ? "--note-photo-width:" + width : "";
      if (isFreePhoto(node)) {
        dimensions += ";--note-photo-x:" + photoOffset(node, "x") + "px;--note-photo-y:" + photoOffset(node, "y") + "px";
      }
      const style = dimensions ? ' style="' + dimensions + '"' : "";
      const side = mode === "free-wrap" && node.classList.contains("note-photo-wrap-left") ? " note-photo-wrap-left" : "";
      return '<span class="note-photo-' + mode + side + '"' + style + ">" + content + "</span>";
    }
  });

  let original;
  /** Makes blocks from the server editable and remembers their exact source. */
  function prepareBlocks() {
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
    editor.querySelectorAll("img").forEach(image => { image.tabIndex = 0; });
    original = new Map([...editor.children].map(block => [
      block.dataset.noteBlock, { html: block.innerHTML, prefix: block.dataset.prefix, markdown: block.dataset.markdown }
    ]));
  }
  prepareBlocks();
  editor.contentEditable = "true";
  let base = shell.dataset.base;
  let savedTitle = title?.value;
  let savedHtml = editor.innerHTML;
  let timer;
  let dirtySince;
  let saving;
  let flushing;
  let reopening = false;
  let uploading;
  let draggingPhoto;
  let selectedPhoto;
  let resizingPhoto;
  let movingPhoto;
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
    if (uploading) return uploading.then(save);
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
      normalizeLists();
      return;
    }
    for (const block of blocks) {
      const margin = parseInt(block.style.marginLeft, 10) || 0;
      const next = Math.max(0, Math.min(240, margin + 24 * direction));
      block.style.marginLeft = next ? next + "px" : "";
    }
  }

  function selectionElement(node) {
    return node?.nodeType === Node.ELEMENT_NODE ? node : node?.parentElement;
  }

  function normalizeLists() {
    // Chromium's indent commands can leave lists or items under invalid
    // parents. Repair those after the command so Markdown keeps each level.
    const selection = window.getSelection();
    const { anchorNode, anchorOffset, focusNode, focusOffset } = selection;
    let repaired = false;
    for (const nested of editor.querySelectorAll("ul > :is(ul,ol), ol > :is(ul,ol)")) {
      const previous = nested.previousElementSibling;
      if (previous?.matches("li")) previous.append(nested);
      else nested.replaceWith(...nested.childNodes);
      repaired = true;
    }
    for (const item of [...editor.querySelectorAll("li > li")].reverse()) {
      const parent = item.parentElement;
      const tail = item.nextElementSibling;
      if (tail?.matches("ul,ol")) {
        if (tail.children.length) item.append(tail);
        else tail.remove();
      }
      parent.after(item);
      repaired = true;
    }
    if (repaired && editor.contains(anchorNode) && editor.contains(focusNode)) {
      const limit = (node, offset) => Math.min(offset, node.nodeType === Node.TEXT_NODE ? node.length : node.childNodes.length);
      selection.setBaseAndExtent(anchorNode, limit(anchorNode, anchorOffset), focusNode, limit(focusNode, focusOffset));
    }
  }

  function changeListIndent(item, decrease) {
    const list = item.parentElement;
    if (!decrease && !item.previousElementSibling) return;
    if (decrease && !list.parentElement.closest("ul,ol")) {
      document.execCommand(list.nodeName === "OL" ? "insertOrderedList" : "insertUnorderedList");
    } else {
      document.execCommand(decrease ? "outdent" : "indent");
    }
    normalizeLists();
  }

  function removeTextTab(range, tab) {
    const { startContainer: node, startOffset: offset } = range;
    if (node.nodeType !== Node.TEXT_NODE) return false;
    const start = node.data.lastIndexOf("\n", offset - 1) + 1;
    const index = node.data[offset - 1] === tab ? offset - 1 : start;
    if (node.data[index] !== tab) return false;
    const deletion = range.cloneRange();
    deletion.setStart(node, index);
    deletion.setEnd(node, index + 1);
    restoreSelection(deletion);
    document.execCommand("delete");
    if (index < offset - 1 && node.isConnected) window.getSelection().collapse(node, offset - 1);
    return true;
  }

  let tabMovesFocus = false;
  editor.addEventListener("keydown", event => {
    const moveFocus = tabMovesFocus;
    tabMovesFocus = event.key === "Escape";
    if (moveFocus && event.key === "Tab") return;
    if (event.key !== "Tab" || event.target !== editor || event.ctrlKey || event.altKey || event.metaKey || event.isComposing) return;
    const current = window.getSelection();
    if (!current.rangeCount || !editor.contains(current.anchorNode)) return;
    event.preventDefault();
    const range = current.getRangeAt(0);
    const element = selectionElement(range.startContainer);
    const item = element?.closest("li");
    if (item) {
      changeListIndent(item, event.shiftKey);
    } else if (!range.collapsed) {
      adjustIndent(range, event.shiftKey ? -1 : 1);
    } else {
      const tab = element?.closest("pre") ? "\t" : textTab;
      if (!event.shiftKey) document.execCommand("insertText", false, tab);
      else if (!removeTextTab(range, tab) && element?.closest("p,h1,h2,h3,h4,h5,h6")?.style.marginLeft) {
        adjustIndent(range, -1);
      }
    }
    queueSave();
  });
  fontSize.addEventListener("change", () => {
    pendingSize = fontSize.value || "11";
    document.execCommand("styleWithCSS", false, false);
    applyCommand("fontSize", "7");
  });
  paragraph.addEventListener("change", () => applyCommand("formatBlock", paragraph.value));
  function showAlignment() {
    alignment.parentElement.querySelector("use").setAttribute("href", "/assets/icons.svg#align-" + alignment.value);
  }
  alignment.addEventListener("change", () => {
    showAlignment();
    applyCommand("justify" + alignment.value, null);
  });
  spacing.addEventListener("change", () => {
    showSpacing();
    updatePhotoLayout();
    updatePhotoSelection();
    try {
      localStorage.setItem(spacingKey, spacing.value);
    } catch {
      // It still applies until the page is closed.
    }
  });
  // Text colors stay readable on the page, and highlights stay readable under its light text.
  const hues = ["Gray", "Red", "Orange", "Amber", "Green", "Teal", "Blue", "Indigo", "Purple", "Pink"];
  const palettes = {
    color: {
      none: "Automatic",
      shades: [
        "#e1e3f2 #fddbda #fdddcc #fee1a6 #a4fea7 #73fff7 #d2e7fe #dee3fe #ebddfe #fed9e9",
        "#c8c9d8 #feb4b3 #fdb993 #fdc010 #7ce782 #1ce7df #a2cfff #bec6fe #d9bbfe #feafd4",
        "#aeb0be #fe898b #fd914e #dea80b #61cc69 #0dcbc3 #6fb6fe #9fa9fe #c896ff #fe7fc0",
        "#9597a5 #ef656b #e8721c #bf9007 #46b250 #17aea8 #319cfc #828afe #b179eb #e266a7",
        "#7d7f8c #d24b54 #c85d02 #a17904 #279936 #0a938e #0d83de #6b71e3 #9860d0 #c74c8e"
      ],
      standard: [["White", "#eceefb"], ["Gray", "#a2aac9"], ["Red", "#fb7f93"], ["Orange", "#ff9b62"], ["Amber", "#f6c04f"], ["Green", "#5fdc92"], ["Teal", "#4fd6cf"], ["Blue", "#6cabff"], ["Purple", "#b08cff"], ["Pink", "#f58ac8"]]
    },
    highlight: {
      none: "No highlight",
      shades: [
        "#242530 #4f000e #401a02 #322403 #013007 #032d2b #00274a #1d185f #350c54 #4a002e",
        "#333440 #650d1a #562603 #443205 #00420c #023e3c #013762 #2a2971 #441f65 #5e0f3e",
        "#434450 #782129 #6e3104 #594100 #045514 #09504d #03477c #383a83 #543077 #71234e",
        "#535461 #8c3439 #863e05 #6d5001 #1e6626 #06625f #0e5794 #474b96 #65418a #84345f",
        "#61626f #9c4246 #984b16 #7d5e07 #2f7434 #0a726e #2266a4 #545aa6 #734f99 #94436d"
      ],
      standard: [["Gray", "#444a68"], ["Red", "#742c42"], ["Orange", "#7d4020"], ["Amber", "#80611a"], ["Olive", "#56611f"], ["Green", "#23614a"], ["Teal", "#1f5a66"], ["Blue", "#28508a"], ["Purple", "#553a96"], ["Pink", "#7a2f68"]]
    }
  };

  const toolbarMenus = [];
  /** Opens a menu below its button. The cursor stays in the page, unless the keyboard is used. */
  function connectMenu(button, menu, move) {
    toolbarMenus.push(menu);
    let wasOpen = false;
    // Pressing the button closes the open menu before the click arrives.
    button.addEventListener("pointerdown", () => { wasOpen = menu.matches(":popover-open"); });
    button.addEventListener("mousedown", event => event.preventDefault());
    button.addEventListener("click", event => {
      const byKeyboard = event.detail === 0;
      if (wasOpen && !byKeyboard) {
        wasOpen = false;
        menu.hidePopover();
        return;
      }
      menu.showPopover();
      const bounds = button.getBoundingClientRect();
      menu.style.left = Math.max(4, Math.min(bounds.left, innerWidth - menu.offsetWidth - 4)) + "px";
      menu.style.top = Math.max(4, Math.min(bounds.bottom + 4, innerHeight - menu.offsetHeight - 4)) + "px";
      if (byKeyboard) menu.querySelector("button").focus();
    });
    menu.addEventListener("mousedown", event => event.preventDefault());
    menu.addEventListener("toggle", event => button.setAttribute("aria-expanded", String(event.newState === "open")));
    // Closes first, so the choice then works on the page's own selection.
    menu.addEventListener("click", event => { if (event.target.closest("button")) menu.hidePopover(); }, true);
    menu.addEventListener("keydown", event => {
      const choices = [...menu.querySelectorAll("button")];
      const next = move(event.key, choices.indexOf(document.activeElement), choices);
      if (next === undefined) return;
      event.preventDefault();
      choices.at(next % choices.length).focus();
    });
  }
  const closeToolbarMenus = () => toolbarMenus.forEach(menu => menu.hidePopover());
  window.addEventListener("scroll", closeToolbarMenus, { passive: true });
  window.addEventListener("resize", closeToolbarMenus);

  function connectPalette(name, command, none) {
    const button = document.getElementById("note-" + name);
    const custom = document.getElementById("note-" + name + "-custom");
    const menu = document.getElementById("note-" + name + "-menu");
    const { none: noneLabel, shades, standard } = palettes[name];
    const choose = value => {
      applyCommand(command, value);
      show(value === none ? null : value);
    };
    const item = (label, value) => {
      const choice = document.createElement("button");
      choice.type = "button";
      choice.setAttribute("role", "menuitemradio");
      choice.dataset.value = value;
      choice.addEventListener("click", () => choose(value));
      if (value === none) {
        const box = document.createElement("span");
        box.className = "note-palette-none";
        if (name === "color") box.style.background = "var(--text)";
        choice.append(box, label);
      } else {
        choice.className = "note-swatch";
        choice.style.setProperty("--swatch", value);
        choice.setAttribute("aria-label", label);
        choice.title = label;
      }
      return choice;
    };
    const section = (title, choices) => {
      const heading = document.createElement("span");
      heading.className = "note-palette-title";
      heading.textContent = title;
      const swatches = document.createElement("div");
      swatches.className = "note-swatches";
      swatches.setAttribute("role", "group");
      swatches.setAttribute("aria-label", title);
      swatches.append(...choices);
      return [heading, swatches];
    };
    const more = document.createElement("button");
    more.type = "button";
    more.setAttribute("role", "menuitem");
    more.textContent = "More colors…";
    more.addEventListener("click", () => custom.click());
    menu.append(
      item(noneLabel, none),
      ...section("Shades", shades.flatMap((row, i) => row.split(" ").map((value, n) => item(hues[n] + " " + (i + 1), value)))),
      ...section("Standard colors", standard.map(([label, value]) => item(label, value))),
      more
    );
    custom.addEventListener("change", () => choose(custom.value));

    function show(value) {
      const icon = button.querySelector(".note-color-icon");
      const bar = value ?? (name === "color" ? "var(--text)" : null);
      if (bar) icon.style.setProperty("--note-color", bar);
      else icon.removeAttribute("style");
      if (value) custom.value = value;
      let found = false;
      for (const choice of menu.querySelectorAll("[role=menuitemradio]")) {
        const same = !found && choice.dataset.value === (value ?? none);
        found ||= same;
        choice.setAttribute("aria-checked", String(same));
      }
    }
    show(null);
    connectMenu(button, menu, (key, index, choices) => {
      // One choice above the swatches, which come in rows of ten, and one below.
      const last = choices.length - 1;
      const row = index === 0 || index === last;
      return {
        ArrowRight: index + 1, ArrowLeft: index - 1, Home: 0, End: last,
        ArrowDown: row ? index + 1 : Math.min(index + 10, last),
        ArrowUp: row ? index - (index === last ? 10 : 1) : Math.max(index - 10, 0)
      }[key];
    });
    return show;
  }
  const showTextColor = connectPalette("color", "foreColor", automaticColor);
  const showHighlight = connectPalette("highlight", "hiliteColor", "transparent");
  /** The color set on the text at the cursor, or null. */
  function chosenColor(element, read) {
    for (let node = element; node && node !== editor; node = node.parentElement) {
      const color = rgbHex(read(node));
      if (color) return color === automaticColor ? null : color;
    }
    return null;
  }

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
    showAlignment();
    showTextColor(chosenColor(element, node => node.style.color || node.getAttribute("color")));
    showHighlight(chosenColor(element, node => node.style.backgroundColor));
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

  connectMenu(insertButton, insertMenu, (key, index) => ({ ArrowDown: index + 1, ArrowUp: index - 1, Home: 0, End: -1 })[key]);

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
    return selectionElement(node)?.closest("a,code,pre");
  }

  function showAttachmentStatus(message, failed = false) {
    attachmentStatus.textContent = message;
    attachmentStatus.hidden = !message;
    attachmentStatus.classList.toggle("note-action-error", failed);
  }

  // Any other file is an image too, of its icon, so it can be placed and sized like a photo.
  const iconSuffix = "?icon";
  const isFileIcon = image => image.getAttribute("src").startsWith(attachmentPrefix) && image.getAttribute("src").endsWith(iconSuffix);

  function attachmentImage(source, name) {
    const image = document.createElement("img");
    image.setAttribute("src", source);
    image.alt = name;
    image.tabIndex = 0;
    return image;
  }

  function openAttachment(url, name) {
    const download = document.createElement("a");
    download.href = url;
    download.download = name;
    download.click();
  }
  const openFileIcon = image => openAttachment(image.getAttribute("src").slice(0, -iconSuffix.length), image.alt);

  /** Switches a file between its icon and a link in the text. */
  function showFileAs(element, kind) {
    if (kind === "icon") {
      const image = attachmentImage(element.getAttribute("href") + iconSuffix, element.textContent);
      element.replaceWith(image);
      image.focus({ preventScroll: true });
    } else {
      const link = document.createElement("a");
      link.setAttribute("href", element.getAttribute("src").slice(0, -iconSuffix.length));
      link.textContent = element.alt;
      selectPhoto(undefined);
      (photoWrapper(element) ?? element).replaceWith(link, " ");
    }
    updatePhotoLayout();
    queueSave();
  }

  async function uploadFiles(files, range, dropPoint) {
    const fragment = document.createElement("div");
    const droppedPhotos = [];
    const failures = [];
    attachButton.disabled = true;
    editor.inert = true;
    showAttachmentStatus(files.length === 1 ? "Attaching file…" : "Attaching files…");
    try {
      for (const file of files) {
        const name = file.name || "Pasted image.png";
        try {
          if (file.size > maxAttachmentSize) throw new Error("Files can be up to 25 MiB.");
          const query = new URLSearchParams({ path: shell.dataset.path, id: shell.dataset.id, name });
          const response = await fetch(attachmentEndpoint + "?" + query, {
            method: "POST", headers: { "Content-Type": "application/octet-stream" }, body: file
          });
          if (!response.ok) throw new Error((await response.text()).slice(0, 160) || "Upload failed.");
          const saved = await response.json();
          const item = attachmentImage(saved.image ? saved.url : saved.url + iconSuffix, name);
          if (dropPoint) {
            await item.decode().catch(() => {});
            droppedPhotos.push(item);
            continue;
          }
          if (fragment.firstChild) fragment.append(saved.image ? document.createElement("br") : " ");
          fragment.append(item);
        } catch (error) {
          failures.push(name + " — " + error.message);
        }
      }
    } finally {
      editor.inert = false;
      attachButton.disabled = false;
    }
    showAttachmentStatus(failures.join(" "), failures.length > 0);
    if (fragment.firstChild || droppedPhotos.length) {
      const target = editor.contains(range.commonAncestorContainer) ? range : editorRange();
      const element = selectionElement(target.commonAncestorContainer);
      const photo = element?.matches("img") ? photoWrapper(element) ?? element
        : element?.closest(photoWrapperSelector);
      const context = photo ?? insideLinkOrCode(target.commonAncestorContainer);
      if (context) {
        target.setStartAfter(context.closest("pre") ?? context);
        target.collapse(true);
      }
      restoreSelection(target);
      let inserted = false;
      if (fragment.firstChild) {
        inserted = document.execCommand("insertHTML", false, fragment.innerHTML);
        if (!inserted) {
          failures.push("Could not insert the attachments. Try again from the page text.");
          showAttachmentStatus(failures.join(" "), true);
        }
      }
      if (droppedPhotos.length) {
        insertDroppedPhotos(droppedPhotos, target, dropPoint);
        inserted = true;
      }
      if (inserted) queueSave();
    }
  }

  function insertAttachments(files, range, dropPoint) {
    if (attachButton && files.length && !uploading) {
      uploading = uploadFiles(files, range, dropPoint).finally(() => { uploading = undefined; });
    }
  }

  if (attachButton) {
    let pickerRange;
    attachButton.addEventListener("mousedown", event => event.preventDefault());
    attachButton.addEventListener("click", () => {
      pickerRange = editorRange();
      attachmentPicker.click();
    });
    attachmentPicker.addEventListener("change", () => {
      insertAttachments([...attachmentPicker.files], pickerRange ?? editorRange());
      attachmentPicker.value = "";
    });
  }

  function appendLinkedText(container, text, linkify = true) {
    let offset = 0;
    const append = value => value.split(/\r\n?|\n/).forEach((line, index) => {
      if (index) container.append(document.createElement("br"));
      container.append(line);
    });
    for (const { start, end, link } of linkify ? webLinks(text) : []) {
      append(text.slice(offset, start));
      container.append(link);
      offset = end;
    }
    append(text.slice(offset));
  }

  function pasteHtmlList(html) {
    const template = document.createElement("template");
    template.innerHTML = html;
    if (!template.content.querySelector("ul > li, ol > li")) return null;
    const fragment = document.createElement("div");
    function copy(source, target) {
      for (const node of source.childNodes) {
        if (node.nodeType === Node.TEXT_NODE) {
          if (target.matches("ul,ol") && !node.data.trim()) continue;
          if (!node.data.trim()) target.append(node.data);
          else appendLinkedText(target, node.data.replace(/[\r\n]+/g, " "), !target.closest("a,code,pre"));
        } else if (node.nodeType === Node.ELEMENT_NODE && !node.matches("script,style,template,svg,math,iframe,object")) {
          if (!node.matches("ul,ol,li,p,div,br,b,strong,i,em,u,s,del,code,pre,a")) {
            copy(node, target);
            continue;
          }
          const child = document.createElement(node.localName);
          if (node.matches("ol[start]") && /^\d+$/.test(node.getAttribute("start"))) {
            child.start = node.start;
          }
          if (child.matches("a") && node.hasAttribute("href") && ["http:", "https:", "mailto:"].includes(node.protocol)) {
            child.href = node.href;
          }
          target.append(child);
          copy(node, child);
        }
      }
    }
    copy(template.content, fragment);
    return fragment;
  }

  function pasteTextList(text) {
    const lines = text.split(/\r\n?|\n/);
    const bullet = /^([\t \u00a0]*)(?:[-*+•◦▪‣●○·\uf0b7]|\d+\.)[\t \u00a0]+(.+)$/;
    if (!lines.some(line => bullet.test(line))) return null;
    const fragment = document.createElement("div");
    const levels = [];
    for (const line of lines) {
      const match = line.match(bullet);
      if (!match) {
        levels.length = 0;
        const paragraph = document.createElement("p");
        if (line) appendLinkedText(paragraph, line);
        else paragraph.append(document.createElement("br"));
        fragment.append(paragraph);
        continue;
      }
      const depth = match[1].replaceAll("\t", "    ").length;
      const number = line.trimStart().match(/^\d+/);
      const type = number ? "ol" : "ul";
      while (levels.at(-1)?.depth > depth) levels.pop();
      if (levels.at(-1)?.depth === depth && levels.at(-1).list.localName !== type) levels.pop();
      if (levels.at(-1)?.depth !== depth) {
        const list = document.createElement(type);
        if (number && Number(number[0]) > 1) list.start = Number(number[0]);
        (levels.at(-1)?.list.lastElementChild ?? fragment).append(list);
        levels.push({ depth, list });
      }
      const item = document.createElement("li");
      appendLinkedText(item, match[2]);
      levels.at(-1).list.append(item);
    }
    return fragment;
  }

  editor.addEventListener("click", event => {
    const image = event.target.closest("img");
    if (image && !event.ctrlKey && !event.metaKey) {
      event.preventDefault();
      image.focus({ preventScroll: true });
      return;
    }
    const link = event.target.closest("a[href]");
    if (!link) return;
    event.preventDefault();
    if (link.getAttribute("href").startsWith(attachmentPrefix)) {
      openAttachment(link.href, link.textContent);
      return;
    }
    if ((event.ctrlKey || event.metaKey) && ["http:", "https:", "mailto:"].includes(link.protocol)) {
      window.open(link.href, "_blank", "noopener,noreferrer");
    }
  });

  function photoWrapper(image) {
    return image.parentElement?.matches(photoWrapperSelector) ? image.parentElement : null;
  }

  function photoMode(wrapper) {
    if (wrapper?.classList.contains("note-photo-margin")) return "margin";
    if (wrapper?.classList.contains("note-photo-wrap")) return "wrap";
    if (wrapper?.classList.contains("note-photo-free")) return "free";
    if (wrapper?.classList.contains("note-photo-free-wrap")) return "free-wrap";
    return "inline";
  }

  function isFreePhoto(wrapper) {
    return wrapper?.matches(".note-photo-free,.note-photo-free-wrap");
  }

  function positionedPhoto(wrapper) {
    return wrapper.classList.contains("note-photo-free-wrap") ? wrapper.querySelector(":scope > img") : wrapper;
  }

  function savedPhotoWidth(wrapper) {
    return parseInt(wrapper?.style.getPropertyValue("--note-photo-width"), 10) || 0;
  }

  function sizePhoto(image, width) {
    let wrapper = photoWrapper(image);
    if (!wrapper) {
      wrapper = document.createElement("span");
      wrapper.className = "note-photo-inline";
      image.before(wrapper);
      wrapper.append(image);
    }
    wrapper.style.setProperty("--note-photo-width", Math.max(24, Math.min(1200, Math.round(width))) + "px");
    return wrapper;
  }

  function hasPhotoMargin() {
    return getComputedStyle(editor).getPropertyValue("--note-photo-margin-enabled").trim() === "1";
  }

  const photoExclusions = new Map();
  const photoWrapGap = 14;
  const minimumPhotoWrapWidth = 128;

  function photoFloatsLeft(photo, flow) {
    const leftRoom = photo.left - flow.left - photoWrapGap;
    const rightRoom = flow.right - photo.right - photoWrapGap;
    return leftRoom < minimumPhotoWrapWidth && rightRoom >= minimumPhotoWrapWidth;
  }

  function updatePhotoExclusions(movedPhoto, nextBounds) {
    const flow = writingFlow.getBoundingClientRect();
    const photos = [...editor.querySelectorAll(".note-photo-free-wrap:has(> img)")].map(wrapper => {
      const bounds = wrapper === movedPhoto ? nextBounds : positionedPhoto(wrapper).getBoundingClientRect();
      const floatLeft = photoFloatsLeft(bounds, flow);
      const reserved = floatLeft ? bounds.right - flow.left : flow.right - bounds.left;
      const width = flow.width - reserved - photoWrapGap < minimumPhotoWrapWidth ? flow.width : Math.max(0, reserved + photoWrapGap);
      return {
        wrapper, floatLeft, width,
        top: Math.max(0, bounds.top - flow.top - photoWrapGap),
        bottom: Math.max(0, bounds.bottom - flow.top + photoWrapGap)
      };
    });
    const current = new Set(photos.map(photo => photo.wrapper));
    writingFlow.toggleAttribute("data-photo-wrap", photos.length > 0);
    for (const [wrapper, float] of photoExclusions) {
      if (!current.has(wrapper)) {
        float.remove();
        photoExclusions.delete(wrapper);
      }
    }

    // Keep exclusion boxes ahead of all editable content, including lists.
    // Their shapes start at the photo edge, independently of its text anchor.
    for (const { wrapper, floatLeft, width, top, bottom } of photos) {
      let float = photoExclusions.get(wrapper);
      if (!float) {
        float = document.createElement("span");
        float.className = "note-photo-exclusion";
        float.setAttribute("aria-hidden", "true");
        writingFlow.insertBefore(float, editor);
        photoExclusions.set(wrapper, float);
      }
      float.style.cssFloat = floatLeft ? "left" : "right";
      float.style.width = Math.ceil(width) + "px";
      float.style.height = Math.ceil(bottom) + "px";
      float.style.shapeOutside = `inset(${Math.floor(top)}px 0 0 0)`;
    }
  }

  function updatePhotoLayout() {
    const defaultWidth = Math.max(130, Math.min(260, editor.clientWidth * .24));
    const width = Math.max(0, ...[...editor.querySelectorAll(".note-photo-margin:has(> img)")].map(wrap => savedPhotoWidth(wrap) || defaultWidth));
    if (width) editor.style.setProperty("--note-photo-lane-request", width + "px");
    else editor.style.removeProperty("--note-photo-lane-request");
    updatePhotoExclusions();
    const top = editor.getBoundingClientRect().top;
    const bottom = Math.max(0, ...[...editor.querySelectorAll(".note-photo-free,.note-photo-free-wrap")]
      .map(photo => positionedPhoto(photo)?.getBoundingClientRect().bottom ?? top)
      .map(bottom => bottom - top + 8));
    if (bottom) editor.style.setProperty("--note-photo-extent", Math.ceil(bottom) + "px");
    else editor.style.removeProperty("--note-photo-extent");
  }

  function photoOffset(wrapper, axis) {
    return parseInt(wrapper.style.getPropertyValue("--note-photo-" + axis), 10) || 0;
  }

  function positionFreePhoto(wrapper, left, top) {
    const photo = positionedPhoto(wrapper);
    const bounds = editor.getBoundingClientRect();
    const { width, height } = photo.getBoundingClientRect();
    const maxLeft = Math.max(bounds.left + 4, bounds.right - 4 - width);
    const clampedLeft = Math.max(bounds.left + 4, Math.min(maxLeft, left));
    const clampedTop = Math.max(bounds.top + 4, top);
    if (photoMode(wrapper) === "free-wrap") {
      const nextBounds = { left: clampedLeft, right: clampedLeft + width, top: clampedTop, bottom: clampedTop + height };
      wrapper.classList.toggle("note-photo-wrap-left", photoFloatsLeft(nextBounds, writingFlow.getBoundingClientRect()));
      // Apply the new exclusion before measuring the anchor. Reflow can
      // otherwise move the paragraph and pull the photo away from the pointer.
      updatePhotoExclusions(wrapper, nextBounds);
    }
    const anchor = (photo.offsetParent ?? editor).getBoundingClientRect();
    for (const [axis, value] of Object.entries({ x: clampedLeft - anchor.left, y: clampedTop - anchor.top })) {
      wrapper.style.setProperty("--note-photo-" + axis, Math.round(Math.max(-100000, Math.min(100000, value))) + "px");
    }
  }

  function resetPhotoOffsets(wrapper) {
    wrapper.style.removeProperty("--note-photo-x");
    wrapper.style.removeProperty("--note-photo-y");
    wrapper.style.removeProperty("--note-photo-ratio");
  }

  function anchorFreePhoto(wrapper, left, top) {
    if (photoMode(wrapper) === "free-wrap") {
      const blocks = [...editor.children];
      const block = blocks.findLast(block => block.getBoundingClientRect().top <= top - 14) ?? blocks[0];
      const leading = block?.hasAttribute("data-note-block") ? block.firstElementChild : block;
      const item = leading?.matches("ul,ol") ? leading.querySelector(":scope > li") : null;
      const anchor = item?.querySelector(":scope > p") ?? item ?? leading ?? wrapper.parentElement;
      if (anchor !== wrapper && !wrapper.contains(anchor) && anchor.firstChild !== wrapper) anchor.prepend(wrapper);
      positionFreePhoto(wrapper, left, top);
      return;
    }
    const paragraphs = editor.querySelectorAll(":scope > :is(p,h1,h2,h3,h4,h5,h6), :scope > div > :is(p,h1,h2,h3,h4,h5,h6)");
    let anchor;
    for (const paragraph of paragraphs) {
      if (paragraph.getBoundingClientRect().top > top + 1) break;
      anchor = paragraph;
    }
    if (anchor && !anchor.contains(wrapper)) {
      anchor.prepend(wrapper);
    }
    positionFreePhoto(wrapper, left, top);
  }

  function moveFreePhoto(wrapper, left, top) {
    const anchor = positionedPhoto(wrapper).offsetParent;
    if (photoMode(wrapper) === "free-wrap" && anchor && top < anchor.getBoundingClientRect().top - 1) {
      anchorFreePhoto(wrapper, left, top);
    } else {
      positionFreePhoto(wrapper, left, top);
    }
  }

  function insertDroppedPhotos(photos, target, point) {
    const bounds = editor.getBoundingClientRect();
    const left = bounds.left + point.x;
    let top = bounds.top + point.y;
    for (const image of photos) {
      target.insertNode(image);
      const wrapper = sizePhoto(image, Math.min(image.naturalWidth || 240, 480));
      wrapper.className = "note-photo-free";
      anchorFreePhoto(wrapper, left, top);
      top += wrapper.getBoundingClientRect().height + 12;
    }
    updatePhotoLayout();
  }

  function positionPhotoOverlay(overlay, left, top, width, height) {
    const bounds = shell.getBoundingClientRect();
    Object.assign(overlay.style, { left: (left - bounds.left) + "px", top: (top - bounds.top) + "px", width: width + "px", height: height + "px" });
    overlay.hidden = false;
  }

  function updatePhotoSelection() {
    if (!selectedPhoto || !editor.contains(selectedPhoto) || draggingPhoto) {
      photoSelection.hidden = true;
      return;
    }
    const wrapper = photoWrapper(selectedPhoto);
    const box = selectedPhoto.getBoundingClientRect();
    const mode = photoMode(wrapper);
    photoSelection.toggleAttribute("data-margin", mode === "margin" && hasPhotoMargin());
    positionPhotoOverlay(photoSelection, box.left, box.top, box.width, box.height);
  }

  const photoObserver = new ResizeObserver(() => {
    updatePhotoLayout();
    updatePhotoSelection();
  });
  // Older notes could anchor a wrapping photo partway through a list.
  // Move the anchor in memory before layout, preserving the saved position.
  function anchorSavedPhotos() {
    const savedWraps = [...editor.querySelectorAll(".note-photo-free-wrap:has(> img)")];
    writingFlow.toggleAttribute("data-photo-wrap", savedWraps.length > 0);
    const savedWrapPositions = savedWraps
      .map(wrapper => ({ wrapper, bounds: positionedPhoto(wrapper).getBoundingClientRect() }));
    for (const { wrapper, bounds } of savedWrapPositions) anchorFreePhoto(wrapper, bounds.left, bounds.top);
    savedHtml = editor.innerHTML;
  }
  anchorSavedPhotos();
  photoObserver.observe(editor);
  editor.addEventListener("load", event => {
    if (event.target.matches("img")) updatePhotoLayout();
  }, true);
  function selectPhoto(image) {
    if (image === selectedPhoto) return;
    if (selectedPhoto) photoObserver.unobserve(selectedPhoto);
    selectedPhoto = image;
    if (image) photoObserver.observe(image);
    updatePhotoSelection();
  }

  document.addEventListener("focusin", event => {
    if (photoMenu.contains(event.target)) return;
    closePhotoMenu();
    const image = event.target.closest("img");
    if (image && editor.contains(image)) selectPhoto(image);
    else if (!photoSelection.contains(event.target)) selectPhoto(undefined);
  });
  document.addEventListener("pointerdown", event => {
    if (photoMenu.contains(event.target)) return;
    closePhotoMenu();
    if (!event.target.closest("img") && !photoSelection.contains(event.target)) selectPhoto(undefined);
  });

  function setPhotoPlacement(image, mode) {
    const previous = photoWrapper(image);
    if (mode === photoMode(previous)) return;
    const bounds = image.getBoundingClientRect();
    const wrapper = sizePhoto(image, savedPhotoWidth(previous) || bounds.width);
    wrapper.className = "note-photo-" + mode;
    if (isFreePhoto(wrapper)) {
      if (mode === "free") wrapper.style.removeProperty("--note-photo-ratio");
      anchorFreePhoto(wrapper, bounds.left, bounds.top);
    } else {
      resetPhotoOffsets(wrapper);
    }
    updatePhotoLayout();
    updatePhotoSelection();
    queueSave();
  }

  editor.addEventListener("dblclick", event => {
    const image = event.target.closest("img");
    if (!image || !isFileIcon(image)) return;
    event.preventDefault();
    openFileIcon(image);
  });

  function closePhotoMenu(restoreFocus = false) {
    if (photoMenu.hidden) return;
    photoMenu.hidden = true;
    if (restoreFocus) selectedPhoto?.focus({ preventScroll: true });
  }

  const fileActions = [...photoMenu.querySelectorAll("[data-file-action]")];
  let menuFile;
  /** For a photo, a file's icon, or the link to a file. */
  function openPhotoMenu(target, x, y) {
    const image = target.matches("img") ? target : undefined;
    const icon = image && isFileIcon(image);
    selectPhoto(image);
    menuFile = icon || !image ? target : undefined;
    for (const part of photoMenu.children) {
      const action = part.dataset.fileAction;
      if (action) part.hidden = !menuFile || action === (icon ? "icon" : "link");
      else part.hidden = part.matches(".note-menu-file") ? !icon : !image;
    }
    const current = image && photoMode(photoWrapper(image));
    for (const choice of photoChoices) {
      choice.setAttribute("aria-checked", String(choice.dataset.photoPlacement === current));
    }
    photoMenu.hidden = false;
    photoMenu.style.left = Math.max(4, Math.min(x, innerWidth - photoMenu.offsetWidth - 4)) + "px";
    photoMenu.style.top = Math.max(4, Math.min(y, innerHeight - photoMenu.offsetHeight - 4)) + "px";
    (image ? photoChoices.find(choice => choice.dataset.photoPlacement === current) : fileActions.find(action => !action.hidden))?.focus({ preventScroll: true });
  }
  const menuTarget = event => event.target.closest?.(`img, a[href^="${attachmentPrefix}"]`);

  editor.addEventListener("contextmenu", event => {
    const target = menuTarget(event);
    if (!target) return;
    event.preventDefault();
    openPhotoMenu(target, event.clientX, event.clientY);
  });
  editor.addEventListener("keydown", event => {
    const image = event.target.closest("img");
    if (event.key === "Enter" && image && isFileIcon(image)) {
      event.preventDefault();
      openFileIcon(image);
      return;
    }
    if (event.key !== "ContextMenu" && !(event.shiftKey && event.key === "F10")) return;
    if (!image) return;
    event.preventDefault();
    const bounds = image.getBoundingClientRect();
    openPhotoMenu(image, bounds.left, bounds.bottom);
  });
  photoMenu.addEventListener("click", event => {
    const action = event.target.closest("[data-file-action]")?.dataset.fileAction;
    if (action && menuFile) {
      closePhotoMenu();
      if (action !== "open") showFileAs(menuFile, action);
      else if (menuFile.matches("img")) openFileIcon(menuFile);
      else openAttachment(menuFile.href, menuFile.textContent);
      return;
    }
    const choice = event.target.closest("[data-photo-placement]");
    if (!choice || !selectedPhoto) return;
    setPhotoPlacement(selectedPhoto, choice.dataset.photoPlacement);
    closePhotoMenu(true);
  });
  photoMenu.addEventListener("keydown", event => {
    if (event.key === "Escape" || event.key === "Tab") {
      if (event.key === "Escape") event.preventDefault();
      closePhotoMenu(true);
      return;
    }
    const choices = [...photoMenu.querySelectorAll("button")].filter(choice => !choice.hidden);
    const index = choices.indexOf(event.target);
    if (index >= 0 && (event.key === "Enter" || event.key === " ")) {
      event.preventDefault();
      choices[index].click();
      return;
    }
    const next = {
      ArrowDown: (index + 1) % choices.length,
      ArrowUp: (index + choices.length - 1) % choices.length,
      Home: 0,
      End: choices.length - 1
    }[event.key];
    if (next === undefined) return;
    event.preventDefault();
    choices[next].focus({ preventScroll: true });
  });
  window.addEventListener("scroll", () => closePhotoMenu(true), { passive: true });
  window.addEventListener("resize", () => closePhotoMenu(true));

  photoResize.addEventListener("pointerdown", event => {
    if (!selectedPhoto || event.button !== 0) return;
    event.preventDefault();
    photoResize.setPointerCapture(event.pointerId);
    resizingPhoto = { x: event.clientX, width: selectedPhoto.getBoundingClientRect().width, fromLeft: photoSelection.hasAttribute("data-margin") };
    clearTimeout(timer);
  });
  photoResize.addEventListener("pointermove", event => {
    if (!resizingPhoto || !selectedPhoto) return;
    const delta = event.clientX - resizingPhoto.x;
    sizePhoto(selectedPhoto, resizingPhoto.width + delta * (resizingPhoto.fromLeft ? -1 : 1));
    updatePhotoLayout();
    updatePhotoSelection();
  });
  photoResize.addEventListener("lostpointercapture", () => {
    if (!resizingPhoto) return;
    resizingPhoto = undefined;
    queueSave();
  });
  photoResize.addEventListener("keydown", event => {
    const step = { ArrowLeft: -1, ArrowDown: -1, ArrowRight: 1, ArrowUp: 1 }[event.key];
    if (!selectedPhoto || !step) return;
    event.preventDefault();
    const width = selectedPhoto.getBoundingClientRect().width;
    sizePhoto(selectedPhoto, width + step * (event.shiftKey ? 10 : 1));
    updatePhotoLayout();
    updatePhotoSelection();
    queueSave();
  });

  function photoDropMode(event) {
    if (event.shiftKey || Math.abs(event.clientX - draggingPhoto.x) < 28) return photoMode(photoWrapper(draggingPhoto.image));
    const bounds = editor.getBoundingClientRect();
    const position = (event.clientX - bounds.left) / bounds.width;
    if (position >= .78 && hasPhotoMargin()) return "margin";
    return position >= .57 ? "wrap" : "inline";
  }

  function photoDropTarget(event, mode) {
    const bounds = editor.getBoundingClientRect();
    const rightPad = parseFloat(getComputedStyle(editor).paddingRight) || 0;
    const textRight = bounds.right - rightPad - 2;
    const x = Math.min(event.clientX, mode === "inline" ? textRight : bounds.left + (textRight - bounds.left) * .86);
    let target = document.caretRangeFromPoint(x, event.clientY);
    if (!target || !editor.contains(target.startContainer)) {
      target = document.createRange();
      target.selectNodeContents(editor);
      target.collapse(false);
    }
    const image = draggingPhoto.image;
    const original = photoWrapper(image) ?? image;
    if (original.contains(target.startContainer)) {
      target.setStartBefore(original);
      target.collapse(true);
    }
    const inCodeOrLink = insideLinkOrCode(target.startContainer);
    if (inCodeOrLink) {
      target.setStartAfter(inCodeOrLink.closest("pre") ?? inCodeOrLink);
      target.collapse(true);
    }
    return target;
  }

  function previewPhotoDrop(target, mode) {
    const caret = target.getClientRects()[0] ?? selectionElement(target.startContainer).getBoundingClientRect();
    if (mode === "inline") {
      positionPhotoOverlay(photoPreview, caret.left, caret.top, 2, Math.min(caret.height || 18, 28));
      return;
    }
    const bounds = editor.getBoundingClientRect();
    const width = Math.min(draggingPhoto.width, bounds.width * .55);
    positionPhotoOverlay(photoPreview, bounds.right - width - 8, caret.top, width, 2);
  }

  function movePhoto(event) {
    const mode = photoDropMode(event);
    const target = photoDropTarget(event, mode);
    const { image, width } = draggingPhoto;
    const wrapper = sizePhoto(image, savedPhotoWidth(photoWrapper(image)) || width);
    wrapper.className = "note-photo-" + mode;
    target.insertNode(wrapper);
    updatePhotoLayout();
    image.focus({ preventScroll: true });
    queueSave();
  }

  editor.addEventListener("keydown", event => {
    const image = event.target.closest("img");
    if (!image || event.isComposing) return;
    const wrapper = photoWrapper(image);
    if (isFreePhoto(wrapper) && ["ArrowLeft", "ArrowRight", "ArrowUp", "ArrowDown"].includes(event.key) &&
        !event.ctrlKey && !event.metaKey && !event.altKey) {
      event.preventDefault();
      const bounds = positionedPhoto(wrapper).getBoundingClientRect();
      const step = event.shiftKey ? 10 : 1;
      const dx = (Number(event.key === "ArrowRight") - Number(event.key === "ArrowLeft")) * step;
      const dy = (Number(event.key === "ArrowDown") - Number(event.key === "ArrowUp")) * step;
      moveFreePhoto(wrapper, bounds.left + dx, bounds.top + dy);
      updatePhotoLayout();
      updatePhotoSelection();
      queueSave();
      return;
    }
    if (!["Backspace", "Delete"].includes(event.key)) return;
    event.preventDefault();
    const photo = wrapper ?? image;
    const range = document.createRange();
    range.selectNode(photo);
    restoreSelection(range);
    document.execCommand("delete");
    if (photo.isConnected) photo.remove();
    selectPhoto(undefined);
    updatePhotoLayout();
    queueSave();
  });

  editor.addEventListener("pointerdown", event => {
    const image = event.target.closest("img");
    if (!image || event.button !== 0 || event.ctrlKey || event.metaKey) return;
    const wrapper = photoWrapper(image);
    if (!isFreePhoto(wrapper)) return;
    event.preventDefault();
    image.focus({ preventScroll: true });
    const bounds = positionedPhoto(wrapper).getBoundingClientRect();
    movingPhoto = { image, wrapper, pointerId: event.pointerId, left: event.clientX - bounds.left, top: event.clientY - bounds.top, x: event.clientX, y: event.clientY, moved: false };
  });
  editor.addEventListener("pointermove", event => {
    if (movingPhoto?.pointerId !== event.pointerId) return;
    const { wrapper, left, top, x, y, moved } = movingPhoto;
    if (!moved && Math.hypot(event.clientX - x, event.clientY - y) < 3) return;
    if (!moved) {
      // Capture only after a drag starts. A click must still reach the
      // photo, and the editor keeps capture if its paragraph moves.
      editor.setPointerCapture(event.pointerId);
      clearTimeout(timer);
    }
    movingPhoto.moved = true;
    editor.setAttribute("data-moving-photo", "");
    moveFreePhoto(wrapper, event.clientX - left, event.clientY - top);
    updatePhotoLayout();
    updatePhotoSelection();
  });
  function clearPhotoPress(event) {
    if (movingPhoto?.pointerId === event.pointerId && !movingPhoto.moved) movingPhoto = undefined;
  }
  document.addEventListener("pointerup", clearPhotoPress);
  document.addEventListener("pointercancel", clearPhotoPress);
  editor.addEventListener("lostpointercapture", event => {
    if (movingPhoto?.pointerId !== event.pointerId) return;
    const { image, wrapper, moved } = movingPhoto;
    movingPhoto = undefined;
    editor.removeAttribute("data-moving-photo");
    if (!moved) return;
    const bounds = positionedPhoto(wrapper).getBoundingClientRect();
    anchorFreePhoto(wrapper, bounds.left, bounds.top);
    image.focus({ preventScroll: true });
    updatePhotoLayout();
    updatePhotoSelection();
    queueSave();
  });

  editor.addEventListener("dragstart", event => {
    const image = event.target.closest("img");
    if (!image || !event.dataTransfer) return;
    if (isFreePhoto(photoWrapper(image))) {
      event.preventDefault();
      return;
    }
    draggingPhoto = { image, x: event.clientX, width: image.getBoundingClientRect().width };
    updatePhotoSelection();
    event.dataTransfer.clearData();
    event.dataTransfer.setData("application/x-atlas-note-photo", "move");
    event.dataTransfer.effectAllowed = "move";
  });
  function endPhotoDrag() {
    draggingPhoto = undefined;
    editor.removeAttribute("data-photo-drop");
    photoPreview.hidden = true;
    updatePhotoSelection();
  }
  document.addEventListener("dragend", endPhotoDrag);
  editor.addEventListener("change", event => {
    if (event.target.matches('input[type="checkbox"]')) {
      event.target.toggleAttribute("checked", event.target.checked);
      queueSave();
    }
  });
  editor.addEventListener("paste", event => {
    event.preventDefault();
    const files = [...(event.clipboardData?.files ?? [])];
    if (attachButton && files.length) {
      insertAttachments(files, editorRange());
      return;
    }
    const text = event.clipboardData?.getData("text/plain") ?? "";
    const plainOnly = insideLinkOrCode(window.getSelection()?.anchorNode);
    const list = plainOnly ? null : pasteHtmlList(event.clipboardData?.getData("text/html") ?? "") ?? pasteTextList(text);
    const fragment = list ?? document.createElement("div");
    if (!list && !plainOnly) appendLinkedText(fragment, text);
    if (list || fragment.querySelector("a")) {
      document.execCommand("insertHTML", false, fragment.innerHTML);
    } else {
      document.execCommand("insertText", false, text);
    }
    queueSave();
  });
  editor.addEventListener("beforeinput", event => {
    if (event.isComposing || !event.cancelable) return;
    const current = window.getSelection();
    const node = current?.anchorNode;
    if (event.inputType === "deleteContentBackward" && current?.isCollapsed) {
      const item = selectionElement(node)?.closest("li");
      if (!item || !editor.contains(item)) return;
      const prefix = document.createRange();
      prefix.selectNodeContents(item);
      prefix.setEnd(node, current.anchorOffset);
      if (prefix.toString().trim() || prefix.cloneContents().querySelector("br,img,ul,ol")) return;
      event.preventDefault();
      changeListIndent(item, true);
      queueSave();
      return;
    }
    if (event.inputType !== "insertText" || event.data !== " ") return;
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
  editor.addEventListener("dragover", event => {
    if (draggingPhoto) {
      event.preventDefault();
      event.dataTransfer.dropEffect = "move";
      const mode = photoDropMode(event);
      editor.dataset.photoDrop = { margin: "Right margin", wrap: "Wrap text", inline: "Inline" }[mode];
      previewPhotoDrop(photoDropTarget(event, mode), mode);
      return;
    }
    if (!attachButton || !event.dataTransfer?.types.includes("Files")) return;
    event.preventDefault();
    event.dataTransfer.dropEffect = "copy";
    editor.setAttribute("data-file-drop", "");
  });
  editor.addEventListener("dragleave", event => {
    if (!editor.contains(event.relatedTarget)) {
      editor.removeAttribute("data-file-drop");
      editor.removeAttribute("data-photo-drop");
      photoPreview.hidden = true;
    }
  });
  editor.addEventListener("drop", event => {
    event.preventDefault();
    editor.removeAttribute("data-file-drop");
    if (draggingPhoto) {
      movePhoto(event);
      endPhotoDrag();
      return;
    }
    const files = [...(event.dataTransfer?.files ?? [])];
    if (!attachButton || !files.length) return;
    const range = document.caretRangeFromPoint(event.clientX, event.clientY);
    const bounds = editor.getBoundingClientRect();
    insertAttachments(files, range && editor.contains(range.startContainer) ? range : editorRange(),
      { x: event.clientX - bounds.left, y: event.clientY - bounds.top });
  });
  editor.addEventListener("input", () => {
    normalizeSize();
    updatePhotoLayout();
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
    if (uploading) return;
    if (dirty() && !window.confirm("Reopen the saved page and discard unsaved edits? Cancel to download a draft first.")) return;
    reopening = true;
    clearTimeout(timer);
    const params = new URLSearchParams({ resume: "true", id: shell.dataset.id, folder: shell.dataset.noteSectionPath ?? "" });
    location.replace("/notes?" + params);
  });

  // A change from the phone or another program shows up in the open page.
  let refreshing = false;
  let refreshAgain = false;
  let refreshTimer;
  let composing = false;
  editor.addEventListener("compositionstart", () => { composing = true; });
  editor.addEventListener("compositionend", () => { composing = false; });

  /** Whether replacing the text now would interrupt something. */
  function busy() {
    return dirty() || Boolean(saving || flushing || uploading || draggingPhoto || movingPhoto || resizingPhoto) ||
      composing || editor.inert || linkDialog.open || !photoMenu.hidden || toolbarMenus.some(menu => menu.matches(":popover-open"));
  }

  /** The selection as text positions, which still mean something after the text is replaced. */
  function textSelection() {
    const current = window.getSelection();
    if (!current.rangeCount || !editor.contains(current.anchorNode) || !editor.contains(current.focusNode)) return;
    return [[current.anchorNode, current.anchorOffset], [current.focusNode, current.focusOffset]].map(([node, offset]) => {
      const before = document.createRange();
      before.selectNodeContents(editor);
      before.setEnd(node, offset);
      return before.toString().length;
    });
  }

  function textPosition(offset) {
    const walker = document.createTreeWalker(editor, NodeFilter.SHOW_TEXT);
    let last;
    while (walker.nextNode()) {
      last = walker.currentNode;
      if (offset <= last.length) return [last, offset];
      offset -= last.length;
    }
    return last ? [last, last.length] : [editor, 0];
  }

  function showSavedPage(page) {
    const positions = textSelection();
    const focused = document.activeElement === editor;
    const scroll = window.scrollY;
    const oldText = editor.textContent;
    selectPhoto(undefined);
    lastRange = undefined;
    for (const name of ["path", "base", "unrendered", "noteSectionPath"]) {
      if (page.dataset[name] !== undefined) shell.dataset[name] = page.dataset[name];
    }
    base = page.dataset.base;
    const nextTitle = page.querySelector("#note-title")?.getAttribute("value") ?? "";
    if (title) {
      if (title.value !== nextTitle) title.value = nextTitle;
      savedTitle = title.value;
    }
    editor.replaceChildren(...page.querySelector("#note-text").childNodes);
    prepareBlocks();
    anchorSavedPhotos();
    updatePhotoLayout();
    if (positions && focused) {
      // Text around the change keeps its place, so the cursor moves with it.
      const text = editor.textContent;
      const shortest = Math.min(oldText.length, text.length);
      let start = 0;
      while (start < shortest && oldText[start] === text[start]) start += 1;
      let end = 0;
      while (end < shortest - start && oldText.at(-1 - end) === text.at(-1 - end)) end += 1;
      const [anchor, focus] = positions.map(position => textPosition(
        position <= start ? position : Math.max(start, text.length - Math.min(end, oldText.length - position))
      ));
      window.getSelection().setBaseAndExtent(...anchor, ...focus);
    }
    window.scrollTo({ top: scroll, behavior: "instant" });
    showStatus("Saved");
  }

  async function refreshPage() {
    clearTimeout(refreshTimer);
    if (reopening || !title) return;
    if (refreshing) {
      refreshAgain = true;
      return;
    }
    if (busy()) {
      // Saving finds out by itself whether the page changed meanwhile. A failed one waits for a choice.
      if (retry.hidden) refreshTimer = setTimeout(refreshPage, 1000);
      return;
    }
    refreshing = true;
    refreshAgain = false;
    const known = base;
    try {
      const response = await fetch("/notes?" + new URLSearchParams({ id: shell.dataset.id }), { cache: "no-store" });
      if (!response.ok) return;
      const page = new DOMParser().parseFromString(await response.text(), "text/html").getElementById("note-editor");
      if (page?.dataset.id !== shell.dataset.id) return;
      // Something was typed or saved while this was loading.
      if (base !== known || busy()) refreshAgain = true;
      else if (page.dataset.base !== base) showSavedPage(page);
    } catch {
      // The next change, or the reconnection, tries again.
    } finally {
      refreshing = false;
      if (refreshAgain) refreshTimer = setTimeout(refreshPage, 1000);
    }
  }
  document.body.addEventListener("atlas:changed", refreshPage);

  window.atlasSaveNote = save;
  window.atlasHasUnsaved = () => dirty() || Boolean(uploading);
  document.addEventListener("keydown", event => {
    if ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === "s") {
      event.preventDefault();
      void save();
    }
  });
  document.addEventListener("visibilitychange", () => {
    if (document.visibilityState === "hidden" && window.atlasHasUnsaved()) void save();
  });
  window.addEventListener("beforeunload", event => {
    if (!window.atlasHasUnsaved()) return;
    void save();
    event.preventDefault();
    event.returnValue = "";
  });
})();
