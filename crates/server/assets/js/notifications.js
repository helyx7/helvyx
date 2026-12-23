  // Status of the reminder channels. Prefers the dedicated endpoint, falls back to /api/config.
  async function loadNotifyStatus() {
    const full = await optionalApi("/api/notifications/settings");
    if (full && typeof full === "object" && full.status) {
      const settings = full.settings || {};
      return {
        ...settings,
        ...full.status,
        in_quiet_hours: Boolean(full.status.quiet_now),
        lead_days: Array.isArray(settings.lead_days) ? settings.lead_days.join(",") : settings.lead_days,
        lead_days_list: Array.isArray(settings.lead_days) ? settings.lead_days : null,
        editable: true,
      };
    }
    const config = await optionalApi("/api/config");
    return config ? { ntfy_configured: Boolean(config.ntfy_configured), partial: true } : null;
  }

  const NOTICE_STATUS = {
    sent: [t("Envoyée"), "is-good", "check"],
    delivered: [t("Envoyée"), "is-good", "check"],
    pending: [t("Programmée"), "is-pending", "clock"],
    sending: [t("Envoi en cours"), "is-pending", "clock"],
    scheduled: [t("Programmée"), "is-pending", "clock"],
    failed: [t("Échec"), "is-error", "alert"],
    error: [t("Échec"), "is-error", "alert"],
    skipped: [t("Ignorée"), "", "bellOff"],
    quiet: [t("Heures calmes"), "", "moon"],
    cancelled: [t("Annulée"), "", "bellOff"],
  };

  function noticeRow(notice, { compact = false } = {}) {
    const [label, tone, icon] = NOTICE_STATUS[notice.status] || [notice.status || t("Inconnue"), "", "bell"];
    const when = notice.sent_at || notice.scheduled_at || notice.created_at;
    const stateClass = notice.status === "skipped" || notice.status === "cancelled" ? "is-muted"
      : tone === "is-good" ? "is-sent" : tone === "is-error" ? "is-failed" : tone === "is-pending" ? "is-pending" : "";
    const channel = { ntfy: "ntfy", desktop: t("Bureau") }[notice.channel] || notice.channel || "";
    const kind = { reminder: t("Rappel"), overdue: t("Échéance dépassée"), digest: t("Résumé du jour"), event: t("Événement"), test: t("Test") }[notice.kind] || "";
    const urgency = Number(notice.priority) >= 5 ? `<span class="tag is-error">${t("Urgent")}</span>`
      : Number(notice.priority) === 4 ? `<span class="tag is-pending">${t("Bientôt")}</span>` : "";
    const open = notice.task_id ? `<button class="btn btn-small btn-quiet" type="button" aria-label="${t("Voir la tâche : {0}", [esc(notice.title)])}" onclick="HelvyxUI.openTask(${Number(notice.task_id)})">${t("Voir la tâche")}</button>` : "";
    return `<div class="notice-row ${stateClass}">
      ${icons[icon]}
      <div class="notice-copy">
        <div class="notice-title">${esc(notice.title)}</div>
        ${notice.body ? `<div class="notice-body">${esc(String(notice.body).slice(0, 160))}</div>` : ""}
        ${notice.error && tone === "is-error" ? `<div class="settings-error">${esc(String(notice.error).slice(0, 200))}</div>` : ""}
        <div class="item-meta"><span class="tag ${tone}">${esc(label)}</span>${urgency}${!compact && kind ? `<span class="tag">${esc(kind)}</span>` : ""}${!compact && channel ? `<span class="tag">${esc(channel)}</span>` : ""}</div>
      </div>
      <div class="notice-side">
        ${when ? `<time class="notice-when" datetime="${esc(when)}">${formatDate(when)}</time>` : ""}
        ${open}
      </div>
    </div>`;
  }

  function notifyStatusBlock(status) {
    if (!status) {
      return `<div class="notify-status"><span class="source-dot is-off" aria-hidden="true"></span><span class="notify-status-copy"><strong>${t("État inconnu")}</strong><span>${t("Le serveur ne donne pas l’état des rappels.")}</span></span></div>`;
    }
    const configured = Boolean(status.ntfy_configured);
    const enabled = configured && status.ntfy_enabled !== false;
    const quiet = status.quiet_start && status.quiet_end ? t("Heures calmes {0}–{1}", [esc(status.quiet_start), esc(status.quiet_end)]) : "";
    const inQuiet = status.in_quiet_hours ? t(" · en cours") : "";
    const title = !configured ? t("ntfy non configuré") : enabled ? t("ntfy actif") : t("ntfy en pause");
    const detail = !configured
      ? `${t("Lance")} <code>helvyx connect</code> ${t("sur le serveur pour relier ton téléphone.")}`
      : [quiet ? quiet + inQuiet : "", status.lead_days ? t("Rappels {0} j avant", [esc(String(status.lead_days).replaceAll(",", "/"))]) : ""].filter(Boolean).join(" · ") || t("Les rappels partent vers ton téléphone.");
    return `<div class="notify-status">
      <span class="source-dot ${!configured ? "is-off" : enabled ? (status.in_quiet_hours ? "is-warn" : "") : "is-warn"}" aria-hidden="true"></span>
      <span class="notify-status-copy"><strong>${title}</strong><span>${detail}</span></span>
    </div>`;
  }

  // Today panel. Réglages has its own layout (settingsNotifications).
  function notificationsPanel(notices, status, { limit = 5, compact = false, exclude = new Set() } = {}) {
    // Skipped reminders (superseded by "Reporter d'un jour") are noise on Today; Réglages shows them muted.
    // On Today, reminders about tasks already listed in "À décider" would repeat them.
    const shown = notices.filter((notice) =>
      notice.status !== "skipped" && notice.status !== "failed" && notice.kind !== "test" && !exclude.has(Number(notice.task_id)));
    const failed = notices.filter((notice) => notice.status === "failed").length;
    const pending = typeof status?.pending === "number"
      ? status.pending
      : notices.filter((notice) => notice.status === "pending" || notice.status === "scheduled").length;
    const list = shown.slice(0, limit).map((notice) => noticeRow(notice, { compact })).join("") || noticesEmptyState();
    return `<section class="panel" aria-labelledby="notifyHeading">
      <header class="panel-header"><div><h2 class="panel-title" id="notifyHeading">${icons.bell}${t("Rappels")}</h2><p class="panel-description">${pending ? t("{0} rappel{1} programmé{2}", [pending, pending === 1 ? "" : "s", pending === 1 ? "" : "s"]) : t("Derniers rappels envoyés.")}</p></div>${compact ? `<button class="btn btn-small btn-quiet" type="button" onclick="HelvyxUI.openSettings('notifications')">${t("Réglages")}</button>` : ""}</header>
      ${notifyStatusBlock(status)}
      ${failed ? `<div class="notice-alert"><span class="source-dot is-error" aria-hidden="true"></span><span>${plural(failed, "envoi en échec", "envois en échec")}</span><button class="btn btn-small btn-quiet" type="button" onclick="HelvyxUI.openSettings('notifications')">${t("Voir dans Réglages")}</button></div>` : ""}<div class="list">${list}</div>
    </section>`;
  }

  function noticesEmptyState() {
    return `<div class="empty-state"><strong>${t("Aucun rappel pour l’instant.")}</strong><p>${t("Helvyx t’avertit 7, 3 et 1 jour avant une échéance, hors heures calmes.")}</p></div>`;
  }

  function notifySwitch(key, label, help, checked) {
    return settingsRow(label, help, `<label class="switch"><input type="checkbox" role="switch" ${checked ? "checked" : ""} onchange="HelvyxUI.toggleNotify(this,'${key}')"><span class="visually-hidden">${label}</span></label>`);
  }

  function settingsNotifications(notices, status) {
    const configured = Boolean(status?.ntfy_configured);
    const channels = [
      configured && typeof status.ntfy_enabled === "boolean" ? notifySwitch("ntfy_enabled", t("Rappels ntfy"), t("Les rappels partent vers ton téléphone."), status.ntfy_enabled) : "",
      typeof status?.desktop === "boolean" ? notifySwitch("desktop", t("Notifications du bureau"), t("Sur la machine qui héberge Helvyx."), status.desktop) : "",
      settingsRow(t("Notification test"), t("Vérifie que les rappels arrivent."), `<button class="btn" type="button" onclick="HelvyxUI.testNotify(this)">${icons.bell}<span>${t("Envoyer une notification test")}</span></button>`),
    ].join("");
    const recent = notices.slice(0, 3).map((notice) => noticeRow(notice)).join("") || noticesEmptyState();
    const older = notices.slice(3);
    return `<p class="settings-intro">${t("Chaque réglage s’enregistre dès que tu le modifies. Rien n’est supprimé si un envoi échoue.")}</p>
      ${notifyStatusBlock(status)}
      ${settingsGroup(t("Envoi"), channels)}
      ${status?.editable ? notifyForm(status) : ""}
      ${settingsGroup(t("Derniers rappels"), `<div class="list">${recent}</div>${older.length ? rollmenu("older-notices", t("Voir {0}", [plural(older.length, "rappel précédent", "rappels précédents")]), `<div class="list">${older.map((notice) => noticeRow(notice)).join("")}</div>`) : ""}`)}`;
  }

  // Reminder settings (Réglages only). Every field saves when it changes.
  function notifyForm(status) {
    const timeValue = (value) => (/^\d{2}:\d{2}$/.test(String(value || "")) ? esc(value) : "");
    const list = (id, name, title, help, values, options) => settingsRow(title, help, reminderField({ name, label: title, values, count: 10, ...options }), { helpId: id, attrs: "data-wide" });
    const kinds = Array.isArray(status.event_lead_minutes);
    const minutes = { max: 10080 };
    const inDays = { days: true, min: 1, max: 60, none: t("Seulement le jour même") };
    const time = (id, name, value, extra = "") => `<input id="${id}" name="${name}" type="time" value="${timeValue(value)}" ${extra}>`;
    return `<form class="settings-block" id="notifyForm" novalidate>
      <h3 class="settings-block-title settings-group-title">${t("Tâches")}</h3>
      ${kinds ? notifySwitch("tasks_enabled", t("Rappels de tâches"), t("Avant l’échéance, et quand elle est dépassée."), status.tasks_enabled) : ""}
      ${list("leadDaysHint", "lead_days", t("Jours avant l’échéance"), t("Le jour même est toujours annoncé."), status.lead_days_list || [], inDays)}
      ${kinds ? list("taskLeadHint", "task_lead_minutes", t("Avant l’heure de l’échéance"), t("Pour une tâche qui a une heure."), status.task_lead_minutes, { ...minutes, min: 1, count: 5 }) : ""}
      ${kinds ? notifySwitch("tasks_pierce_quiet", t("Laisser passer les tâches très importantes"), t("Leurs rappels arrivent aussi pendant les heures calmes."), status.tasks_pierce_quiet) : ""}
      ${kinds ? notifySwitch("digest_tasks", t("Tâches dans le résumé"), t("Échéances du jour et retards."), status.digest_tasks) : ""}
      ${kinds ? `<h3 class="settings-block-title settings-group-title">${t("Événements")}</h3>
      ${notifySwitch("events_enabled", t("Rappels d’événements"), t("Un événement peut avoir ses propres rappels, ou aucun."), status.events_enabled)}
      ${list("eventLeadHint", "event_lead_minutes", t("Avant le début"), t("Pour un événement qui a une heure."), status.event_lead_minutes, { ...minutes, count: 5 })}
      ${list("eventDayHint", "event_all_day_lead_days", t("Journée entière"), t("Envoyé à l’heure du rappel du matin."), status.event_all_day_lead_days, { days: true, max: 7, count: 5, allDay: true })}
      ${notifySwitch("digest_events", t("Événements dans le résumé"), t("Ceux du jour, répétitions comprises."), status.digest_events)}` : ""}
      <h3 class="settings-block-title settings-group-title">${t("Résumé et heures calmes")}</h3>
      ${typeof status.digest_enabled === "boolean" ? notifySwitch("digest_enabled", t("Résumé quotidien"), t("Une notification qui regroupe la journée."), status.digest_enabled) : ""}
      ${settingsRow(t("Heure du résumé"), t("Quand le résumé quotidien est envoyé."), time("digestTime", "digest_time", status.digest_time, status.digest_enabled === false ? "disabled" : ""), { forId: "digestTime" })}
      ${settingsRow(t("Heures calmes : début"), t("Laisse les deux heures vides pour les désactiver."), time("quietStart", "quiet_start", status.quiet_start, 'aria-describedby="quietHint"'), { forId: "quietStart", helpId: "quietHint" })}
      ${settingsRow(t("Heures calmes : fin"), t("Tâches et événements : aucune notification entre le début et la fin."), time("quietEnd", "quiet_end", status.quiet_end, 'aria-describedby="quietHint"'), { forId: "quietEnd" })}
      ${typeof status.ntfy_actions === "boolean" ? notifySwitch("ntfy_actions", t("Boutons dans la notification"), t("Tâche : Terminer, +1 h, Demain 8h. Événement : Ouvrir, Rappeler 10 min, Ignorer."), status.ntfy_actions) : ""}
      <div class="form-error" id="notifyFormError" role="alert"></div>
      <p class="save-status" id="notifySaveStatus" role="status" aria-live="polite"></p>
    </form>`;
  }

  function bindNotifyForm() {
    const form = document.getElementById("notifyForm");
    if (!form) return;
    bindReminders(form);
    // Unsaved edits pause background refreshes (see userIsEditing).
    form.addEventListener("input", (event) => { if (event.target.matches(TEXT_FIELDS)) form.dataset.dirty = "1"; });
    let saving = Promise.resolve();
    let pending = 0;
    // Looked up when needed: a background re-render may have replaced the form.
    const status = { set textContent(text) { const node = document.getElementById("notifySaveStatus"); if (node) node.textContent = text; } };
    const error = { set textContent(text) { const node = document.getElementById("notifyFormError"); if (node) node.textContent = text; } };
    // Validates the whole form and saves it; called on every committed change.
    const save = () => {
      const values = new FormData(form);
      error.textContent = "";
      const lists = Object.fromEntries([...form.querySelectorAll('[data-reminders] > input')].map((input) => [input.name, JSON.parse(input.value)]));
      const quietStart = String(values.get("quiet_start") || "");
      const quietEnd = String(values.get("quiet_end") || "");
      if (Boolean(quietStart) !== Boolean(quietEnd)) {
        // Wait for the second time instead of saving half a range.
        status.textContent = quietStart ? t("Heures calmes : remplis aussi la fin.") : t("Heures calmes : remplis aussi le début.");
        return;
      }
      const body = { ...lists, quiet_start: quietStart, quiet_end: quietEnd };
      if (!form.elements.digest_time.disabled && values.get("digest_time")) body.digest_time = String(values.get("digest_time"));
      status.textContent = t("Enregistrement…");
      pending += 1;
      saving = saving.then(async () => {
        try {
          await api("/api/notifications/settings", { method: "PUT", body: JSON.stringify(body) });
          if (pending === 1) {
            delete form.dataset.dirty;
            status.textContent = t("Enregistré.");
          }
        } catch (failure) {
          status.textContent = "";
          error.textContent = failure.message;
        } finally {
          pending -= 1;
        }
      });
    };
    form.addEventListener("change", (event) => {
      if (event.target.matches(TEXT_FIELDS)) save();
    });
    form.addEventListener("submit", (event) => {
      event.preventDefault();
      save();
    });
  }

  // Every "Voir" opens the task the same way: Tâches, on the filter that contains it, row highlighted.
  function openTask(id, options) {
    state.focusTask = Number(id);
    state.taskQuery = "";
    navigate("tasks", options);
  }

  function filterForTask(task) {
    if (isOverdue(task)) return "review";
    if (task.status === "done" || task.status === "dismissed") return task.status;
    return "active";
  }

  function highlightRow(row) {
    row.classList.add("is-focused");
    const reduce = window.matchMedia("(prefers-reduced-motion: reduce)").matches;
    row.scrollIntoView({ block: "center", behavior: reduce ? "auto" : "smooth" });
    row.querySelector("button")?.focus({ preventScroll: true });
    setTimeout(() => row.classList.remove("is-focused"), 4000);
  }

  async function toggleNotify(input, key) {
    const wanted = input.checked;
    input.disabled = true;
    try {
      await api("/api/notifications/settings", { method: "PUT", body: JSON.stringify({ [key]: wanted }) });
      const label = { tasks_enabled: t("Rappels de tâches"), events_enabled: t("Rappels d’événements"), digest_tasks: t("Tâches dans le résumé"), digest_events: t("Événements dans le résumé"), tasks_pierce_quiet: t("Passage des tâches très importantes"), desktop: t("Notifications du bureau"), digest_enabled: t("Résumé quotidien"), ntfy_actions: t("Boutons dans la notification") }[key] || t("Rappels ntfy");
      toast(`${label} : ${wanted ? t("activé") : t("désactivé")}.`);
      input.disabled = false;
      await refresh({ quiet: true });
    } catch (failure) {
      input.checked = !wanted;
      input.disabled = false;
      const inline = document.getElementById("notifyFormError");
      if (inline) inline.textContent = failure.message;
      toast(t("Le réglage n’a pas pu être changé : {0}", [failure.message]));
    }
  }

  async function testNotify(button) {
    const old = button.innerHTML;
    button.disabled = true;
    button.textContent = t("Envoi…");
    try {
      await api("/api/notifications/test", { method: "POST" });
      toast(t("Notification test envoyée."));
      if (state.view === "settings") setTimeout(() => refresh({ quiet: true }), 800);
    } catch (failure) {
      toast(failure.message);
    } finally {
      button.disabled = false;
      button.innerHTML = old;
    }
  }

