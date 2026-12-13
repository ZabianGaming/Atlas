(function () {
  "use strict";
  const editor = document.getElementById("note-text");
  const inline = {
    bold: ["**", "**", "text"],
    italic: ["*", "*", "text"],
    code: ["`", "`", "code"],
    link: ["[", "](https://example.com)", "link text"]
  };
  const prefixes = { heading: "## ", list: "- ", checklist: "- [ ] " };

  document.querySelectorAll("[data-note-format]").forEach(button => {
    button.addEventListener("click", () => {
      const command = button.dataset.noteFormat;
      const { value, selectionStart: start, selectionEnd: end } = editor;
      const selected = value.slice(start, end);
      editor.focus();
      if (command in inline) {
        const [before, after, placeholder] = inline[command];
        const text = selected || placeholder;
        editor.setRangeText(before + text + after, start, end);
        editor.setSelectionRange(start + before.length, start + before.length + text.length);
      } else if (command in prefixes) {
        const first = start === 0 ? 0 : value.lastIndexOf("\n", start - 1) + 1;
        const next = value.indexOf("\n", Math.max(start, end - 1));
        const last = next < 0 ? value.length : next;
        const replacement = value.slice(first, last).split("\n").map(line => prefixes[command] + line).join("\n");
        editor.setRangeText(replacement, first, last, "end");
      } else if (command === "table") {
        const table = "\n\n| Column | Column |\n| --- | --- |\n| Value | Value |\n\n";
        editor.setRangeText(table, end, end, "end");
      }
      editor.dispatchEvent(new Event("input", { bubbles: true }));
    });
  });

  document.querySelectorAll("form[data-note-action]").forEach(form => {
    const button = form.querySelector("button");
    const error = document.createElement("p");
    error.className = "note-action-error";
    error.setAttribute("role", "alert");
    error.hidden = true;
    form.append(error);

    function showError(message) {
      error.textContent = message;
      error.hidden = !message;
    }

    form.addEventListener("submit", async event => {
      event.preventDefault();
      if (button.disabled) return;
      if (window.atlasHasUnsaved?.()) {
        showError("Save the open page before changing the workspace.");
        return;
      }
      showError("");
      const body = new URLSearchParams(new FormData(form));
      button.disabled = true;
      try {
        const response = await fetch(form.action, { method: "POST", body });
        if (response.ok && response.redirected) {
          location.assign(response.url);
        } else {
          showError((await response.text()).slice(0, 250) || "Atlas could not save this change.");
        }
      } catch {
        showError("Atlas is not responding. Try again.");
      } finally {
        button.disabled = false;
      }
    });
  });
})();
