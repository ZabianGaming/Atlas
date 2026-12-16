(() => {
  "use strict";

  const choices = { daily: "day", weekly: "week", monthly: "month", yearly: "year" };
  const calendar = widget => widget.dataset.calendar === "true";
  const field = (widget, key) => widget.querySelector(`[data-repeat-value="${key}"]`);
  const saved = (widget, key) => widget.querySelector(`[name="repeat_${key}"]`);
  const eventField = (widget, key) => widget.closest("form").elements.namedItem(key);
  const weekdays = widget => [...widget.querySelectorAll("[data-weekday]")];
  const value = (widget, key) => field(widget, key).value;

  function changeGroup(widget, key, show) {
    const group = widget.querySelector(`[data-repeat-group="${key}"]`);
    group.hidden = !show;
  }

  function refresh(widget) {
    const frequency = value(widget, "frequency");
    const repeats = Object.hasOwn(choices, frequency);
    const monthBased = frequency === "monthly" || frequency === "yearly";
    const ordinal = value(widget, "month_style") === "weekday";
    const end = value(widget, "end");
    changeGroup(widget, "pattern", repeats);
    changeGroup(widget, "weekly", frequency === "weekly");
    changeGroup(widget, "month", frequency === "yearly");
    changeGroup(widget, "month-style", monthBased);
    changeGroup(widget, "month-day", monthBased && !ordinal);
    changeGroup(widget, "ordinal", monthBased && ordinal);
    changeGroup(widget, "range", repeats);
    changeGroup(widget, "until", end === "on");
    changeGroup(widget, "count", end === "after");
    for (const control of widget.querySelectorAll("dialog input, dialog select")) {
      control.disabled = !!control.closest("[hidden]");
    }
    const unit = choices[frequency] ?? "";
    widget.querySelector("[data-repeat-unit]").textContent = unit && Number(value(widget, "interval")) !== 1 ? `${unit}s` : unit;
    field(widget, "until").min = value(widget, "start") || "0001-01-01";

    if (calendar(widget)) {
      const minutes = time => time ? Number(time.slice(0, 2)) * 60 + Number(time.slice(3, 5)) : null;
      const start = minutes(widget.querySelector('[data-event-field="time"]').value);
      const finish = minutes(widget.querySelector('[data-event-field="end_time"]').value);
      let label = "Leave times blank for an all-day event.";
      if (start !== null && finish !== null && finish > start) {
        const duration = finish - start;
        label = `Duration ${Math.floor(duration / 60)} h ${duration % 60} min`;
      }
      widget.querySelector("[data-repeat-duration]").textContent = label;
    }
    widget.querySelector("[data-repeat-error]").hidden = true;
  }

  function defaults(widget) {
    const start = calendar(widget) ? eventField(widget, "date").value : saved(widget, "start").value;
    const date = new Date(`${start}T00:00:00Z`);
    const valid = Number.isFinite(date.getTime());
    const weekday = valid ? (date.getUTCDay() + 6) % 7 : 0;
    return {
      start, interval: "1", days: String(1 << weekday),
      frequency: saved(widget, "mode").value === "once" ? "once" : "weekly",
      month: valid ? String(date.getUTCMonth() + 1) : "1",
      month_style: "day", month_day: valid ? String(date.getUTCDate()) : "1",
      ordinal: "1", weekday: String(weekday), end: "never", until: start, count: "10",
    };
  }

  function open(widget) {
    const dialog = widget.querySelector("dialog");
    const initial = defaults(widget);
    const mode = saved(widget, "mode").value;
    dialog.querySelector("fieldset").disabled = false;
    for (const control of dialog.querySelectorAll("[data-repeat-value]")) {
      const key = control.dataset.repeatValue;
      control.value = key === "start" && calendar(widget)
        ? initial.start : saved(widget, key).value || initial[key];
    }
    if (mode === "none") field(widget, "frequency").value = "none";
    const mask = Number(saved(widget, "days").value || initial.days);
    for (const day of weekdays(widget)) day.checked = (mask & Number(day.dataset.weekday)) !== 0;
    for (const time of dialog.querySelectorAll("[data-event-field]")) {
      time.value = eventField(widget, time.dataset.eventField).value;
    }
    refresh(widget);
    dialog.showModal();
  }

  function showError(widget, message, control) {
    const error = widget.querySelector("[data-repeat-error]");
    error.textContent = message;
    error.hidden = false;
    control.focus();
  }

  const selectedLabel = (widget, key) => field(widget, key).selectedOptions[0].textContent;

  function summary(widget, frequency) {
    if (frequency === "once") return `Once on ${value(widget, "start")}`;
    if (frequency === "none") return "Does not repeat";
    const interval = Number(value(widget, "interval"));
    const unit = choices[frequency];
    let text = interval === 1 ? `Every ${unit}` : `Every ${interval} ${unit}s`;
    if (frequency === "weekly") {
      text += ` on ${weekdays(widget).filter(day => day.checked).map(day => day.parentElement.textContent).join(", ")}`;
    }
    if (frequency === "yearly") text += ` in ${selectedLabel(widget, "month")}`;
    if (frequency === "monthly" || frequency === "yearly") {
      text += value(widget, "month_style") === "day"
        ? ` on day ${value(widget, "month_day")}`
        : ` on the ${selectedLabel(widget, "ordinal").toLowerCase()} ${selectedLabel(widget, "weekday")}`;
    }
    if (value(widget, "end") === "on") text += ` through ${value(widget, "until")}`;
    if (value(widget, "end") === "after") {
      const count = Number(value(widget, "count"));
      text += ` for ${count} occurrence${count === 1 ? "" : "s"}`;
    }
    return text;
  }

  function close(widget) {
    const dialog = widget.querySelector("dialog");
    dialog.close();
    dialog.querySelector("fieldset").disabled = true;
  }

  function apply(widget) {
    const dialog = widget.querySelector("dialog");
    const frequency = value(widget, "frequency");
    for (const control of dialog.querySelectorAll("input, select")) {
      if (!control.reportValidity()) return;
    }
    const mask = weekdays(widget).reduce((mask, day) => mask + (day.checked ? Number(day.dataset.weekday) : 0), 0);
    if (frequency === "weekly" && !mask) {
      showError(widget, "Select at least one weekday.", weekdays(widget)[0]);
      return;
    }
    if (calendar(widget)) {
      const start = dialog.querySelector('[data-event-field="time"]');
      const end = dialog.querySelector('[data-event-field="end_time"]');
      if (end.value && (!start.value || end.value <= start.value)) {
        showError(widget, "End time must be after the start time on the same day.", end);
        return;
      }
      const date = eventField(widget, "date");
      date.value = value(widget, "start");
      date.labels[0].textContent = frequency === "none" ? "Date" : "Series start";
      eventField(widget, "time").value = start.value;
      eventField(widget, "end_time").value = end.value;
    }
    for (const control of dialog.querySelectorAll("[data-repeat-value]")) {
      saved(widget, control.dataset.repeatValue).value = control.value;
    }
    saved(widget, "days").value = String(mask);
    saved(widget, "mode").value = choices[frequency] ? "rule" : frequency;
    widget.querySelector("[data-repeat-summary]").textContent = summary(widget, frequency);
    close(widget);
  }

  document.addEventListener("click", event => {
    const widget = event.target.closest("[data-recurrence]");
    if (!widget) return;
    if (event.target.closest("[data-repeat-open]")) open(widget);
    if (event.target.closest("[data-repeat-apply]")) apply(widget);
    if (event.target.closest("[data-repeat-cancel]")) close(widget);
  });

  document.addEventListener("change", event => {
    const widget = event.target.closest("[data-recurrence] dialog");
    if (widget) refresh(widget.closest("[data-recurrence]"));
  });

  document.addEventListener("cancel", event => {
    if (!event.target.matches(".recurrence-dialog")) return;
    event.preventDefault();
    close(event.target.closest("[data-recurrence]"));
  }, true);

  document.addEventListener("keydown", event => {
    const dialog = event.target.closest(".recurrence-dialog");
    if (!dialog || event.key !== "Enter" || !event.target.matches("input:not([type=checkbox])")) return;
    event.preventDefault();
    apply(dialog.closest("[data-recurrence]"));
  });
})();
