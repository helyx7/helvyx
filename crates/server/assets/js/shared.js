  function pageHeader(title, description, actions = "") {
    return `<header class="page-head">
      <div><h1>${title}</h1><p class="page-subtitle">${description}</p></div>
      ${actions ? `<div class="page-actions">${actions}</div>` : ""}
    </header>`;
  }

  // « Lire / Modifier » tabs of a note: click, arrows, Home and End. Only the chosen tab is in the Tab order.
  // Returns the function that picks a tab by its data-note-tab; show(name) paints the panels.
  function bindNoteTabs(root, show) {
    const tabs = [...root.querySelectorAll("[data-note-tab]")];
    const pick = (name) => {
      tabs.forEach((tab) => {
        const chosen = tab.dataset.noteTab === name;
        tab.setAttribute("aria-selected", String(chosen));
        tab.tabIndex = chosen ? 0 : -1;
      });
      show(name);
    };
    tabs.forEach((tab, index) => {
      tab.addEventListener("click", () => pick(tab.dataset.noteTab));
      tab.addEventListener("keydown", (event) => {
        if (event.altKey || event.ctrlKey || event.metaKey || event.shiftKey) return; // Alt+Left is « Retour »
        const next = { ArrowLeft: index - 1, ArrowRight: index + 1, Home: 0, End: -1 }[event.key];
        if (next === undefined) return;
        event.preventDefault();
        const target = tabs.at(next % tabs.length);
        target.focus();
        pick(target.dataset.noteTab);
      });
    });
    return pick;
  }

  function isOverdue(task) {
    return task.status === "open" && task.due_at && new Date(task.due_at).getTime() < Date.now();
  }

  // The API keeps only done tasks finished in the last 24 h (older ones live in the Corbeille).
  function recentTasks() {
    return api("/api/tasks?view=all&recent_done=true");
  }

  function sameDay(a, b) {
    if (!a || !b) return false;
    const left = new Date(a);
    const right = new Date(b);
    return left.getFullYear() === right.getFullYear()
      && left.getMonth() === right.getMonth()
      && left.getDate() === right.getDate();
  }

  function startOfLocalDay(date) {
    return new Date(date.getFullYear(), date.getMonth(), date.getDate());
  }

  function formatDate(value, options = {}) {
    if (!value) return "";
    const date = new Date(value);
    if (Number.isNaN(date.getTime())) return String(value);
    const formatOptions = {
      day: "numeric",
      month: "short",
      hour: "2-digit",
      minute: "2-digit",
      ...options,
    };
    if (formatOptions.dateOnly) {
      delete formatOptions.dateOnly;
      delete formatOptions.hour;
      delete formatOptions.minute;
    }
    return dateText(date, formatOptions);
  }

  // "dimanche 29 novembre" -> "Dimanche 29 novembre" (French keeps month names lowercase).
  function capitalize(text) {
    const value = String(text || "");
    return value.charAt(0).toLocaleUpperCase("fr") + value.slice(1);
  }

  function formatDay(value) {
    if (!value) return "";
    const date = new Date(value);
    if (Number.isNaN(date.getTime())) return String(value);
    return dateText(date, {
      weekday: "long",
      day: "numeric",
      month: "long",
    });
  }

  function localDateTimeValue(value) {
    if (!value) return "";
    const date = new Date(value);
    if (Number.isNaN(date.getTime())) return "";
    const local = new Date(date.getTime() - date.getTimezoneOffset() * 60000);
    return local.toISOString().slice(0, 16);
  }

  function rescheduleDateValue(value) {
    const existing = value ? new Date(value) : null;
    if (existing && existing.getTime() > Date.now()) return localDateTimeValue(existing);
    const tomorrow = new Date();
    tomorrow.setDate(tomorrow.getDate() + 1);
    tomorrow.setHours(9, 0, 0, 0);
    return localDateTimeValue(tomorrow);
  }

  function dateValueToIso(value) {
    const date = new Date(value);
    return Number.isNaN(date.getTime()) ? null : date.toISOString();
  }

  function taskTag(task) {
    if (task.status === "done") return `<span class="tag is-done">${t("Terminée")}</span>`;
    if (task.status === "dismissed") return `<span class="tag">${t("Retirée")}</span>`;
    if (task.status === "late") return `<span class="tag is-late">${t("En retard · gardée")}</span>`;
    if (isOverdue(task)) return `<span class="tag">${t("À décider")}</span>`;
    if (task.due_at && sameDay(task.due_at, new Date())) return `<span class="tag">${t("Aujourd’hui")}</span>`;
    return `<span class="tag">${t("À faire")}</span>`;
  }

  // Where a task or event came from, from its item and source kinds (see tasks.rs / events.rs).
  const ORIGIN_LABELS = { mail: t("Mail"), moodle: "Moodle", ics: "ICS", obsidian: "Obsidian", rss: "RSS", folder: t("Dossier"), webdav: "WebDAV", github: "GitHub", gitlab: "GitLab", manual: t("Manuel"), source: t("Source") };
  function originKey(entry) {
    if (!entry.item_id) return "manual";
    const name = fold(String(entry.source_name || ""));
    if (["mail", "message"].includes(entry.item_kind)) return "mail";
    if (name.includes("moodle") || entry.item_kind === "assignment") return "moodle";
    if (entry.source_kind === "local") return /obsidian|vault|coffre/.test(name) || entry.item_kind === "note" ? "obsidian" : "folder";
    if (entry.source_kind === "rss") return "rss";
    if (entry.source_kind === "ics" || entry.source_kind === "caldav") return "ics";
    if (["webdav", "github", "gitlab"].includes(entry.source_kind)) return entry.source_kind;
    return "source";
  }
  // A chip, not inside another button: the click opens the origin panel (captured before the row's own click).
  function originChip(entry, type) {
    const key = originKey(entry);
    const name = entry.source_name ? ` · ${entry.source_name}` : "";
    return `<button type="button" class="origin-chip is-${key}" data-origin="${type}:${Number(entry.id)}" title="${t("Provenance : {0}", [esc(ORIGIN_LABELS[key] + name)])}" aria-label="${t("Provenance : {0}", [esc(ORIGIN_LABELS[key] + name)])}">${esc(ORIGIN_LABELS[key])}</button>`;
  }

  // Origin panel: what the task or event was made from (mail: subject, sender, date, link, preview).
  async function openOrigin(type, id) {
    try {
      const list = type === "task" ? state.allTasks || [...(state.taskIndex?.values?.() || [])] : state.events || [];
      let entry = list.find((candidate) => Number(candidate.id) === Number(id));
      if (!entry || entry.source_kind === undefined) {
        const fresh = await api(`/api/${type === "task" ? "tasks" : "events"}/${Number(id)}`);
        entry = fresh.task || fresh;
      }
      const key = originKey(entry);
      const detail = entry.item_id ? await api(`/api/items/${Number(entry.item_id)}`) : null;
      const item = detail?.item;
      const mail = key === "mail";
      const when = item ? (item.start_at || item.due_at || item.created_at) : entry.created_at;
      const fact = (label, value) => (value ? `<div class="origin-fact"><dt>${label}</dt><dd>${value}</dd></div>` : "");
      const preview = item ? stripMarkdown(item.summary || item.body_md || "").slice(0, 600) : "";
      const dialog = document.createElement("dialog");
      dialog.className = "item-dialog origin-dialog";
      dialog.innerHTML = `<div class="dialog-panel">
        <header class="dialog-head"><div><p class="origin-kicker"><span class="origin-chip is-${key}">${esc(ORIGIN_LABELS[key])}</span>${t("{0} · provenance", [type === "task" ? t("Tâche") : t("Événement")])}</p><h2>${esc(item?.title || entry.title)}</h2></div>
          <button class="btn btn-icon btn-quiet" type="button" data-close aria-label="${t("Fermer")}">${icons.close}<span>${t("Fermer")}</span></button></header>
        <div class="dialog-body">
          ${item ? `<dl class="origin-facts">
            ${fact(mail ? t("Objet") : t("Titre"), esc(item.title))}
            ${fact(mail ? t("De") : t("Auteur"), item.author ? esc(item.author) : "")}
            ${fact(mail ? t("Reçu") : t("Date"), when ? esc(formatDate(when, { weekday: "long" })) : "")}
            ${fact(t("Source"), esc(detail.source?.name || entry.source_name || ORIGIN_LABELS[key]))}
            ${fact(t("Type"), esc(kindLabel(item.kind)))}
            ${fact(t("Lien"), item.url ? sourceLink(item.url) : "")}
          </dl>
          ${preview ? `<h3 class="panel-title">${t("Aperçu")}</h3><p class="origin-preview">${esc(preview)}</p>` : ""}
          <div class="settings-actions"><button class="btn" type="button" data-origin-item>${icons.documents}<span>${t("Voir l’élément complet")}</span></button></div>`
          : `<p class="panel-description">${t("Ajouté à la main dans Helvyx{0}. Aucune source externe.", [entry.created_at ? t(" le {0}", [esc(formatDate(entry.created_at, { weekday: "long" }))]) : ""])}</p>`}
        </div>
      </div>`;
      document.body.appendChild(dialog);
      dialog.querySelector("[data-close]").addEventListener("click", () => dialog.close());
      dialog.querySelector("[data-origin-item]")?.addEventListener("click", () => { dialog.close(); openItem(item.id); });
      dialog.addEventListener("click", (event) => { if (event.target === dialog) dialog.close(); });
      removeDialogOnClose(dialog);
      dialog.showModal();
    } catch (failure) {
      toast(failure.message);
    }
  }
  document.addEventListener("click", (event) => {
    const chip = event.target.closest?.("[data-origin]");
    if (!chip) return;
    event.preventDefault();
    event.stopPropagation();
    const [type, id] = chip.dataset.origin.split(":");
    openOrigin(type, Number(id));
  }, true);

  // One line of plain text for collapsed previews: the Markdown markers go, the words stay.
  function stripMarkdown(text) {
    return String(text ?? "")
      .replace(/^[ \t]*(```|~~~).*$/gm, "")
      .replace(/^[ \t]*([-*_][ \t]*){3,}$/gm, "")
      .replace(/^[ \t]*(>[ \t]?)+/gm, "")
      .replace(/(>[ \t]*)?\[![\w-]+\][+-]?[ \t]*/g, "")
      .replace(/^[ \t]*(#{1,6}|([-*+]|\d+[.)])([ \t]+\[[ xX]\])?)[ \t]+/gm, "")
      .replace(/!?\[\[([^\]|]*)(?:\|([^\]]*))?\]\]/g, (_, target, alias) => alias || target)
      .replace(/!?\[([^\]]*)\]\([^)]*\)/g, "$1")
      .replace(/(__|~~|==)(?=\S)(.+?)\1/g, "$2")
      .replace(/\*\*|`+/g, "")
      .replace(/(^|[^\w*])([*_])(?=\S)([^*_\n]+?)\2(?![\w*])/gm, "$1$3")
      .replace(/\s+/g, " ")
      .trim();
  }

  // Markdown from items and descriptions shows as plain text until it is opened; then the server renders it
  // (same sanitizer as the notes preview). A long description nobody opens costs no request.
  // Last rendered HTML per source text, so a live refresh that leaves the body unchanged sends no request.
  const markdownCache = new Map();
  async function hydrateMarkdown(root) {
    for (const el of root.querySelectorAll("[data-md]")) {
      if (el.closest("details.desc:not([open])")) continue;
      el.removeAttribute("data-md");
      const source = el.textContent;
      try {
        let html = markdownCache.get(source);
        if (html === undefined) {
          ({ html } = await api("/api/notes/render", { method: "POST", body: JSON.stringify({ body_md: source }) }));
          if (markdownCache.size >= 100) markdownCache.delete(markdownCache.keys().next().value);
          markdownCache.set(source, html);
        }
        if (el.textContent === source) el.innerHTML = html; // the text may have changed while the server rendered it
      } catch { /* keep the plain text */ }
    }
  }
  document.addEventListener("toggle", (event) => {
    if (event.target.matches?.("details.desc")) hydrateMarkdown(event.target);
  }, true);

  // Description of a task or event. Blank runs are collapsed; long text is clamped to 2 lines behind a native
  // <details> until expanded. Short Markdown is rendered in place (hydrateMarkdown). With no text, a quiet one-line fallback built from fields the row already has.
  // key ("task-3", "event-7") lets an opened description stay open across live refreshes.
  function descriptionBlock(text, fallback = "", key = "") {
    const value = String(text ?? "").replace(/[ \t]+\n/g, "\n").replace(/\n{3,}/g, "\n\n").trim();
    if (!value) return fallback ? `<p class="desc is-fallback">${esc(fallback)}</p>` : "";
    const preview = stripMarkdown(value);
    if (value.length <= 140) {
      // "prose" gives the rendered HTML normal white-space
      if (preview !== value.replace(/\s+/g, " ")) return `<div class="desc prose doc-rendered" data-md>${esc(value)}</div>`;
      if (!value.includes("\n")) return `<p class="desc">${esc(value)}</p>`;
    }
    return `<details class="desc" data-desc-key="${esc(key)}"><summary><span class="desc-preview">${esc(preview)}</span><span class="desc-toggle is-more">${t("Lire la suite")}</span><span class="desc-toggle is-less">${t("Réduire")}</span></summary><div class="doc-rendered" data-md>${esc(value)}</div></details>`;
  }

  function taskRow(task, context = "list") {
    const id = Number(task.id);
    // "dialog" rows live in the overdue dialog while the same task is also on Today:
    // each context needs its own element ids.
    const review = context === "review";
    const prefix = review ? "review" : "list";
    const active = task.status === "open" || task.status === "late";
    const done = task.status === "done";
    state.taskIndex.set(id, task);
    const due = task.due_at
      ? `<time class="m-due ${isOverdue(task) || task.status === "late" ? "is-overdue" : ""}" datetime="${esc(task.due_at)}">${dueLabel(task)}</time>`
      : `<span class="m-due">${t("Sans échéance")}</span>`;
    const actions = active ? `
      <div class="task-actions">
        <button class="btn btn-small btn-complete" type="button" onclick="HelvyxUI.taskAction(${id},'complete',this,'${prefix}')">${icons.check}<span>${t("Terminée")}</span></button>
        <button class="btn btn-small btn-quiet" type="button" onclick="HelvyxUI.toggleReschedule(${id},'${prefix}')">${t("Reporter")}</button>
        <details class="row-more"><summary aria-label="${t("Plus d’actions pour « {0} »", [esc(task.title)])}">${icons.more}<span>${t("Plus")}</span></summary>
          <div class="move-menu-list">
            <button type="button" onclick="HelvyxUI.openTaskDetail(${id})">${t("Modifier…")}</button>
            ${review || isOverdue(task) ? `<button type="button" onclick="HelvyxUI.taskAction(${id},'keep_overdue',this,'${prefix}')">${t("Garder en retard")}</button>` : ""}
            <button type="button" class="task-dismiss" onclick="HelvyxUI.taskAction(${id},'dismiss',this,'${prefix}')" title="${t("Retirer de Helvyx, sans supprimer l’élément source")}">${t("Retirer de Helvyx")}</button>
          </div>
        </details>
      </div>
      <div class="reschedule-form" id="reschedule-${prefix}-${id}" hidden>
        <div class="snooze-row"><span class="agenda-tasks-label">${t("Me rappeler")}</span>${[["1h", t("Dans 1 h")], ["evening", t("Ce soir")], ["tomorrow", t("Demain 8 h")], ["monday", t("Lundi 8 h")]].map(([preset, label]) => `<button type="button" onclick="HelvyxUI.snoozeTask(${id},'${preset}',this,'${prefix}')">${label}</button>`).join("")}</div>
        <label>${t("Ou une nouvelle échéance")}
        <input id="reschedule-date-${prefix}-${id}" type="datetime-local" value="${rescheduleDateValue(task.due_at)}">
        </label>
        <button class="btn btn-primary btn-small" type="button" onclick="HelvyxUI.saveReschedule(${id},'${prefix}',this)">${t("Enregistrer")}</button>
      </div>` : "";
    return `<article class="task-row ${isOverdue(task) ? "is-overdue" : ""} ${done ? "is-done" : ""} ${review ? "review-row" : ""}" data-task-id="${id}">
      ${review
        ? `<span class="task-mark is-decide" aria-hidden="true">${icons.clock}</span>`
        : active
          ? `<button class="task-mark" type="button" aria-label="${t("Marquer « {0} » comme terminée", [esc(task.title)])}" onclick="HelvyxUI.taskAction(${id},'complete',this,'${prefix}')">${icons.check}</button>`
          : `<button class="task-mark is-checked" type="button" aria-label="${t("Rouvrir « {0} »", [esc(task.title)])}" title="${t("Rouvrir")}" onclick="HelvyxUI.taskAction(${id},'reopen',this,'${prefix}')">${icons.check}</button>`}
      <div class="task-copy">
        <button class="task-title" type="button" onclick="HelvyxUI.openTaskDetail(${id})">${esc(task.title)}</button>
        ${descriptionBlock(task.description, "", `task-${id}`)}
        <div class="task-meta">${originChip(task, "task")}<span class="m-state">${taskTag(task)}</span>${Number(task.priority) ? `<span class="m-prio">${priorityTag(task)}</span>` : ""}${due}${plannedTag(task)}${task.category ? `<span class="m-cat">${esc(task.category)}</span>` : ""}${checklistBadge(task)}</div>
        ${actions}
      </div>
    </article>`;
  }

  function itemRow(item, compact = false) {
    const title = item.kind === "document" ? docTitle(item.title) : item.title;
    return `<article class="item-row" role="button" tabindex="0" onclick="HelvyxUI.openItem(${Number(item.id)})" onkeydown="if(event.key==='Enter'||event.key===' '){event.preventDefault();HelvyxUI.openItem(${Number(item.id)})}">
      <div class="item-copy">
        <div class="item-title"${title !== item.title ? ` title="${esc(item.title)}"` : ""}>${esc(title)}</div>
        ${compact ? "" : `<div class="item-summary">${esc(stripMarkdown((item.summary || item.body_md || "").slice(0, 1000)).slice(0, 170) || t("Aucun aperçu disponible."))}</div>`}
        <div class="item-meta">
          <span class="tag">${esc(item.category || t("À trier"))}</span>
          <span class="tag">${esc(kindLabel(item.kind))}</span>
          ${item.due_at ? `<span class="tag ${isOverdue({status:"open",due_at:item.due_at}) ? "is-overdue" : ""}">${formatDate(item.due_at)}</span>` : ""}
        </div>
      </div>
    </article>`;
  }

