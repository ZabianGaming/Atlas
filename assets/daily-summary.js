// Daily desktop notifications, opt-in per Atlas browser profile.
(function () {
  "use strict";
  const preferenceKey = "atlas.daily-summary.enabled";
  const dateKey = "atlas.daily-summary.last-date";

  document.addEventListener("DOMContentLoaded", function () {
    const control = document.getElementById("daily-summary");
    const button = control.querySelector("button");
    const label = button.querySelector("span");
    const status = document.getElementById("daily-summary-status");
    control.hidden = false;

    if (!window.Notification || !navigator.locks) {
      button.disabled = true;
      status.textContent = "Daily summaries require a supported desktop browser.";
      return;
    }

    function enabled() {
      return localStorage.getItem(preferenceKey) === "true";
    }

    function updateControl() {
      const isEnabled = enabled();
      const action = isEnabled ? "Disable daily summary" : "Enable daily summary";
      const permission = Notification.permission;
      let message = "One desktop notification per day when items are overdue.";
      if (permission === "denied" || (isEnabled && permission !== "granted")) {
        message = "Allow notifications in your browser settings to receive summaries.";
      } else if (isEnabled) {
        message = "On while Atlas is open.";
      }
      if (label.textContent !== action) label.textContent = action;
      if (status.textContent !== message) status.textContent = message;
    }

    function canNotify() {
      return Notification.permission === "granted" && enabled();
    }

    async function checkSummary() {
      if (!canNotify()) return;

      // Serialize checks across windows so a second window sees the saved date.
      await navigator.locks.request(dateKey, async function () {
        if (!canNotify()) return;
        const response = await fetch("/daily-summary", { signal: AbortSignal.timeout(5000) });
        if (!response.ok) return;

        const { date, total, titles } = await response.json();
        const lastDate = localStorage.getItem(dateKey);
        if (!total || (lastDate && lastDate >= date) || !canNotify()) return;

        const lines = titles.map(function (title) {
          const characters = Array.from(title.replace(/\s+/g, " ").trim());
          return characters.length > 60 ? characters.slice(0, 59).join("") + "…" : characters.join("");
        });
        if (total > titles.length) lines.push("+" + (total - titles.length) + " more");

        // Save before showing so a reload cannot show the same date twice.
        localStorage.setItem(dateKey, date);
        let summary;
        try {
          summary = new Notification("Atlas · " + total + " overdue " + (total === 1 ? "item" : "items"), {
            body: lines.join("\n"),
            icon: "/assets/atlas.png",
            tag: "atlas-daily-summary",
          });
        } catch (error) {
          if (lastDate) localStorage.setItem(dateKey, lastDate);
          else localStorage.removeItem(dateKey);
          throw error;
        }
        summary.onclick = function () {
          window.focus();
          summary.close();
        };
      });
    }

    function refresh() {
      updateControl();
      checkSummary().catch(function (error) {
        console.warn("Atlas daily summary check failed", error);
      });
    }

    try {
      refresh();
    } catch (error) {
      button.disabled = true;
      status.textContent = "Allow site storage in your browser to enable summaries.";
      return;
    }

    let changing = false;
    button.addEventListener("click", async function () {
      if (changing) return;
      changing = true;
      try {
        if (enabled()) {
          localStorage.removeItem(preferenceKey);
        } else if (Notification.permission === "granted" || await Notification.requestPermission() === "granted") {
          localStorage.setItem(preferenceKey, "true");
        }
        refresh();
      } catch (error) {
        status.textContent = "Could not change daily summaries. Check your browser settings.";
      } finally {
        changing = false;
      }
    });

    document.addEventListener("atlas:changed", refresh);
    window.addEventListener("focus", refresh);
    window.addEventListener("pageshow", function (event) {
      if (event.persisted) refresh();
    });
    window.addEventListener("storage", function (event) {
      if (event.key === preferenceKey || event.key === null) refresh();
    });
  });
})();
