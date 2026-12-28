  // Phrase de synchro pour Aujourd'hui : du texte, en plus de la couleur (PRODUCT: statut honnête).
  function relativeAgo(value) {
    const minutes = Math.round((Date.now() - new Date(value).getTime()) / 60000);
    if (!Number.isFinite(minutes)) return "";
    if (!(minutes >= 1)) return t("à l’instant");
    if (minutes < 60) return t("il y a {0} min", [minutes]);
    const hours = Math.round(minutes / 60);
    return hours < 24 ? t("il y a {0} h", [hours]) : t("il y a {0} j", [Math.round(hours / 24)]);
  }

  // Recurring events come expanded: each occurrence carries its own occurrence_start.
  function dayOf(events, now) {
    return {
      todayEvents: events.filter((event) => !event.hidden && eventOnDay(event, now)),
      nextEvent: events
        .filter((event) => !event.hidden && new Date(occEnd(event) || occStart(event)).getTime() >= now.getTime())
        .sort((a, b) => String(occStart(a)).localeCompare(String(occStart(b))))[0],
    };
  }

  // From 1800 px, Tâches and Boîte keep the day beside their lists. Narrower screens do not load it.
  const COCKPIT = window.matchMedia("(min-width: 1800px)");
  COCKPIT.addEventListener("change", () => { if (["tasks", "inbox"].includes(state.view)) refresh({ quiet: state.view === "tasks" }); });
  const cockpitEvents = async () => (COCKPIT.matches ? optionalApi("/api/events").catch(() => null) : null);
  function dayPane(allEvents) {
    if (!allEvents) return "";
    const now = new Date();
    const events = state.events = visibleEvents(allEvents);
    const { todayEvents, nextEvent } = dayOf(events, now);
    return `<aside class="day-pane" aria-labelledby="dayPaneHeading"><section class="panel">
      <header class="panel-header"><h2 class="panel-title" id="dayPaneHeading">${t("Aujourd’hui")}</h2><span class="panel-count">${todayEvents.length ? plural(todayEvents.length, "événement") : t("Rien de prévu")}</span></header>
      ${dayAgenda(todayEvents, nextEvent, now)}
      <div class="mt-2"><button class="btn btn-quiet -ms-[calc(var(--space-2)+1px)]" type="button" onclick="HelvyxUI.navigate('calendar')">${t("Voir l’agenda")}</button></div>
    </section></aside>`;
  }

  async function viewToday(seq = state.refreshSeq) {
    const page = document.getElementById("pageView");
    showSkeleton(page, t("Chargement de la vue du jour"), "today");
    const [dashboard, tasks, allEvents, sources, notices, notifyStatus, allPastEvents, stats] = await Promise.all([
      api("/api/dashboard"),
      api("/api/tasks?view=active&recent_done=true"),
      api("/api/events"),
      api("/api/sources"),
      optionalApi("/api/notifications?limit=20"),
      loadNotifyStatus(),
      optionalApi("/api/events/past"),
      optionalApi("/api/stats?period=7d"),
    ]);
    pruneCalendars(sources);
    const events = visibleEvents(allEvents);
    state.events = events;
    const pastEvents = setPastEvents(allPastEvents);
    setBadge("trash", dashboard.trash ?? dashboard.totals?.trash ?? 0);
    if (dashboard.inbox != null) setBadge("inbox", dashboard.inbox);
    const now = new Date();
    const todayStart = startOfLocalDay(now);
    const tomorrow = new Date(todayStart);
    tomorrow.setDate(tomorrow.getDate() + 1);
    const weekEnd = new Date(todayStart);
    weekEnd.setDate(weekEnd.getDate() + 7);
    const needsDecision = tasks.filter(isOverdue);
    const decideTotal = needsDecision.length + (pastEvents?.length || 0);
    const late = tasks.filter((task) => task.status === "late");
    const dueToday = tasks.filter((task) =>
      task.status === "open" && task.due_at && sameDay(task.due_at, now) && !isOverdue(task),
    );
    setBadge("today", dueToday.length);
    setTaskBadge(tasks);
    const dueWeek = tasks.filter((task) => {
      if (task.status !== "open" || !task.due_at || isOverdue(task) || sameDay(task.due_at, now)) return false;
      const time = new Date(task.due_at).getTime();
      return time >= tomorrow.getTime() && time < weekEnd.getTime();
    });
    const unscheduled = tasks.filter((task) => task.status === "open" && !task.due_at);
    // Done today = finished today (done_at). The API keeps tasks finished in the last 24 h, which covers the whole
    // local day (local midnight is never more than 24 h ago), so none is missing.
    const doneTodayRows = tasks.filter((task) => task.status === "done" && task.done_at && sameDay(task.done_at, now));
    const doneCount = doneTodayRows.length;
    // Struck through in the day's list at the time it was finished; then leaves the list.
    const doneToday = doneTodayRows.map((task) => ({ ...task, due_at: task.done_at }));
    const { todayEvents, nextEvent } = dayOf(events, now);
    const sourceErrors = sources.filter((source) => source.enabled && source.last_status === "error");
    // Sync succeeded but some events could not be read: a quiet warning, never an error.
    const sourceWarnings = sources.filter((source) => source.enabled && source.unreadable_note);
    const sourceSummary = sourceErrors.length
      ? t("{0} source{1} à vérifier", [sourceErrors.length, sourceErrors.length === 1 ? "" : "s"])
      : t("{0} source{1} connectée{2}", [sources.filter((source) => source.enabled).length, sources.filter((source) => source.enabled).length === 1 ? "" : "s", sources.filter((source) => source.enabled).length === 1 ? "" : "s"]);
    const latestSync = sources.map((source) => source.last_sync_at).filter(Boolean).sort().at(-1);
    const recent = dashboard.recent.slice(0, 5);
    const dayTasks = [...[...dueToday].sort((a, b) => new Date(a.due_at) - new Date(b.due_at)), ...doneToday];
    const thursday = addDays(mondayOf(now), 3);
    const yearDay = (date) => Math.round((Date.UTC(date.getFullYear(), date.getMonth(), date.getDate()) - Date.UTC(date.getFullYear(), 0, 0)) / 86400000);

    if (await superseded(seq)) return; // a newer refresh owns the page
    const col = "grid min-w-0 content-start gap-6 max-tablet:contents";
    const foot = "mt-2 flex flex-wrap items-center gap-x-3 gap-y-1";
    const rubric = (id, title, side = "", red = false) => `<header class="panel-header ${red ? "border-0 border-b-3 border-double border-rub" : ""}"><h2 class="panel-title ${red ? "text-rub" : ""}" id="${id}">${title}</h2>${side !== "" ? `<span class="panel-count">${side}</span>` : ""}</header>`;
    const unsent = document.getElementById("quickLineText")?.value || ""; // words left in the quick line
    page.innerHTML = `<div class="td grid grid-cols-[minmax(0,1fr)_minmax(0,1.1fr)_minmax(0,1fr)] grid-rows-[auto_1fr] gap-6 cockpit:grid-cols-4 cockpit:grid-rows-1 tablet:max-wide:grid-rows-none tablet:max-wide:grid-cols-[1fr_1fr] tablet:max-wide:gap-6 max-tablet:flex max-tablet:flex-col max-tablet:gap-4">
      <div class="${col} td-decide row-span-2 cockpit:row-span-1 tablet:max-wide:row-span-1 tablet:max-wide:row-start-2">
        <section class="panel max-tablet:order-2" aria-labelledby="reviewHeading">
          ${rubric("reviewHeading", t("À décider"), decideTotal ? plural(decideTotal, "date passée", "dates passées") : "", true)}
          ${needsDecision.length ? `<div class="list">${needsDecision.map((task) => taskRow(task, "review")).join("")}</div>` : ""}
          ${pastEventsBlock(pastEvents)}
          ${decideTotal ? "" : `<div class="empty-state all-clear"><strong>${t("Rien à rattraper")}</strong><p>${t("Toutes tes échéances passées ont une suite.")}</p></div>`}
        </section>
        ${late.length ? `<section class="panel max-tablet:order-6" aria-labelledby="lateHeading">${rubric("lateHeading", t("Gardées en retard"), late.length)}<div class="list">${late.map((task) => taskRow(task)).join("")}</div></section>` : ""}
        <div class="max-tablet:order-9" data-fold="notices">${notificationsPanel(notices || [], notifyStatus, { limit: 3, compact: true, exclude: new Set(needsDecision.map((task) => Number(task.id))) })}</div>
      </div>
      <div class="${col} td-day row-span-2 cockpit:row-span-1 max-wide:contents">
        <section class="td-hero max-tablet:order-1 max-tablet:grid max-tablet:grid-cols-[auto_minmax(0,1fr)] max-tablet:items-center max-tablet:gap-x-4">
          <span class="hero-day -ms-[.04em] block pt-1 pb-[.08em] font-display text-[clamp(112px,10vw,156px)]/[.82] font-medium tracking-[-.03em] normal-nums max-wide:text-[112px] max-tablet:row-[1/3] max-tablet:pt-1 max-tablet:pb-2 max-tablet:text-[84px] max-narrow:text-[72px]" aria-hidden="true">${dateDigits(now)}</span>
          <h1 class="m-0 font-display text-[28px]/8 normal-nums max-tablet:self-end max-tablet:text-[24px]/7 max-narrow:text-[22px]/7"><span class="visually-hidden">${t("Aujourd’hui,")} </span>${capitalize(dateText(now, { weekday: "long" }))} <span class="visually-hidden">${now.getDate()}</span><br>${dateText(now, { month: "long", year: "numeric" })}</h1>
          <p class="m-0 text-ink2 max-tablet:type-small max-tablet:self-start">${t("Semaine {0}, jour {1} de l’année", [Math.ceil(yearDay(thursday) / 7), yearDay(now)])}</p>
          <i class="art" data-art="hero" aria-hidden="true"></i><time class="hero-clock" data-now-time aria-hidden="true">${timeLabel(now)}</time></section>
        <section class="panel max-tablet:order-4" aria-labelledby="todayHeading">
          ${rubric("todayHeading", t("Agenda"), todayEvents.length ? plural(todayEvents.length, "événement") : t("Rien de prévu"))}
          ${dayAgenda(todayEvents, nextEvent, now)}
          ${hiddenCalendars().size ? `<p class="mt-0 mb-3 text-ink2">${plural(hiddenCalendars().size, "agenda masqué", "agendas masqués")}</p>` : ""}
          <div class="${foot}"><button class="btn btn-quiet -ms-[calc(var(--space-2)+1px)]" type="button" onclick="HelvyxUI.navigate('calendar')">${t("Voir l’agenda")}</button><button class="btn btn-quiet" type="button" onclick="HelvyxUI.openShutdown()">${t("Clore la journée")}</button></div>
        </section>
        <section class="panel tablet:max-wide:col-span-full tablet:max-wide:row-start-4 max-tablet:order-7" data-fold="sync" aria-labelledby="sourceHealthHeading">
          ${rubric("sourceHealthHeading", t("Synchronisation"), latestSync ? relativeAgo(latestSync) : "")}
          ${sources.length ? `<div class="sync-text pt-3 *:m-0"><p>${sourceErrors.length ? `<span class="rub p">${plural(sourceErrors.length, "source en erreur", "sources en erreur")}</span>` : esc(sourceSummary)}</p>
            ${sourceErrors.slice(0, 2).map((source) => `<p>${esc(source.name)} : ${esc(source.last_error_info?.message || source.last_error || t("échec de synchronisation"))}</p>`).join("")}
            ${sourceWarnings.slice(0, 2).map((source) => `<p>${esc(source.name)} : ${esc(source.unreadable_note)}</p>`).join("")}
            <p class="type-small text-ink2">${dashboard.sync?.next_sync_at ? t("Prochain passage : {0}", [formatDate(dashboard.sync.next_sync_at, { weekday: "short" })]) : t("Prochain passage selon le planning")}</p></div>
            <div class="${foot}"><button class="btn btn-quiet -ms-[calc(var(--space-2)+1px)]" type="button" onclick="HelvyxUI.navigate('settings')">${t("Voir dans Réglages")}</button></div>` : sourcesEmptyState()}
        </section>
      </div>
      <div class="${col} td-do tablet:max-wide:row-start-2">
        <section class="panel max-tablet:order-3" aria-labelledby="towerHeading">
          ${rubric("towerHeading", t("À faire"), `${plural(dueToday.length, "restante")}, ${plural(doneCount, "faite")}`)}
          <form class="grid grid-cols-[minmax(0,1fr)_auto] border-b border-ink" id="quickLine"><label class="visually-hidden" for="quickLineText">${t("Ajout rapide")}</label><input class="min-h-12 border-0 px-0 py-2 text-[16px]" id="quickLineText" name="title" maxlength="300" autocomplete="off" placeholder="${t("Rapport lundi 14h !2 #stage")}"><button class="btn btn-quiet" type="submit">${t("Ajouter")}</button></form>
          <div class="list">${dayTasks.map(dayTaskRow).join("") || `<div class="empty-state"><strong>${t("Rien de prévu aujourd’hui")}</strong></div>`}</div>
        </section>
        <section class="panel max-tablet:order-5" aria-labelledby="weekHeading">
          ${rubric("weekHeading", t("Prochains jours"), plural(dueWeek.length, "échéance"))}
          <div class="list">${dueWeek.map((task) => `<div class="grid min-h-12 grid-cols-[88px_minmax(0,1fr)] items-center gap-x-3 border-b border-line py-2" data-task-id="${Number(task.id)}"><time class="type-small min-w-0 self-start leading-6 text-ink2 capitalize" datetime="${esc(task.due_at)}">${dueChip(task, now, { weekday: "short", day: "numeric", month: "short" })}</time><span><button class="min-h-6 border-0 bg-transparent p-0 text-start wrap-anywhere decoration-1 underline-offset-3 hover:underline max-tablet:relative max-tablet:max-w-full max-tablet:after:absolute max-tablet:after:inset-x-0 max-tablet:after:-inset-y-2.5" type="button" onclick="HelvyxUI.openTask(${Number(task.id)})">${esc(task.title)}</button>${task.category ? `<span class="block type-meta text-ink2">${esc(task.category)}</span>` : ""}</span></div>`).join("") || `<div class="empty-state"><strong>${t("Aucune échéance cette semaine")}</strong></div>`}</div>
          <div class="${foot}"><button class="btn btn-quiet -ms-[calc(var(--space-2)+1px)]" type="button" onclick="HelvyxUI.navigate('tasks')">${t("Toutes les tâches")}</button>${unscheduled.length ? `<span class="panel-count">${t("dont {0} sans échéance", [unscheduled.length])}</span>` : ""}</div>
        </section>
      </div>
      <div class="${col} td-rest wide:max-cockpit:col-start-3 tablet:max-wide:col-span-full tablet:max-wide:row-start-3 tablet:max-wide:grid-cols-2 tablet:max-wide:gap-6">
        ${stats?.punctuality ? `<section class="panel max-tablet:order-8" data-fold="week" aria-labelledby="weekGraphHeading">${rubric("weekGraphHeading", t("Sept derniers jours"))}${dayBars(stats.punctuality)}</section>` : ""}
        <section class="panel max-tablet:order-9" data-fold="recent" aria-labelledby="recentHeading">
          ${rubric("recentHeading", t("Récemment reçu"), plural(dashboard.totals.items, "élément"))}
          <div class="activity-list">${recent.map((item) => itemRow(item, true)).join("") || emptyHtml(t("Rien de reçu pour l’instant"), t("Les éléments de tes sources arrivent ici après une synchro."), t("Voir les sources"), () => navigate("settings"))}</div>
          <div class="${foot}"><button class="btn btn-quiet -ms-[calc(var(--space-2)+1px)]" type="button" onclick="HelvyxUI.navigate('inbox')">${t("Tout voir")}</button><span class="panel-count">${plural(Number(dashboard.totals.unread) || 0, "non lu", "non lus")}</span></div>
        </section>
      </div>
    </div>`;
    document.getElementById("quickLineText").value = unsent;
    document.getElementById("quickLine").addEventListener("submit", (event) => {
      event.preventDefault();
      const line = document.getElementById("quickLineText");
      openTaskComposer({ title: line.value.trim(), saved: () => { line.value = ""; line.dataset.sent = "1"; } });
    });
    if (PHONE.matches) foldRubrics(page);
    rememberOpen(page, ".past-rest", "pastRestOpen");
    hydrateMarkdown(page);
    focusTaskRow();
  }

  // Phone: the rubrics marked data-fold become one line that opens on tap. The choice is kept on this device.
  // A line still says it when something is wrong inside.
  function foldRubrics(page) {
    page.querySelectorAll("[data-fold]").forEach((block) => {
      const header = block.querySelector(".panel-header");
      if (!header) return;
      const key = `fold-${block.dataset.fold}`;
      const fold = document.createElement("details");
      fold.className = "fold";
      fold.open = readPref(key, "0") === "1";
      const summary = document.createElement("summary");
      const body = document.createElement("div");
      body.className = "fold-body";
      const alert = block.querySelector(".sync-text .rub, .notice-alert > span:not(.source-dot)");
      const count = header.querySelector(".panel-count");
      summary.append(header.querySelector(".panel-title"));
      if (alert) summary.insertAdjacentHTML("beforeend", `<span class="panel-count rub">${esc(alert.textContent)}</span>`);
      else if (count) summary.append(count);
      const description = header.querySelector(".panel-description");
      const action = header.querySelector("button");
      const section = header.parentElement;
      header.remove();
      if (description) body.append(description);
      body.append(...section.childNodes);
      if (action) body.append(action);
      fold.append(summary, body);
      section.append(fold);
      fold.addEventListener("toggle", () => writePref(key, fold.open ? "1" : "0"));
    });
  }

  // A list kept open by the user stays open when the page redraws itself.
  function rememberOpen(page, selector, key) {
    const list = page.querySelector(selector);
    if (!list) return;
    if (!state.quietRefresh) state[key] = false;
    list.open = Boolean(state[key]);
    list.addEventListener("toggle", () => { state[key] = list.open; });
  }
  PHONE.addEventListener("change", () => { if (["today", "calendar"].includes(state.view)) refresh({ quiet: true }); });

  // ---------- À décider: past events (inbox) ----------
  // The inbox is a section on Today, never a blocking dialog. null = endpoint missing (older server): hidden.
  function setPastEvents(list) {
    state.pastEvents = Array.isArray(list) ? list : null;
    state.pastEventIds = new Set((state.pastEvents || []).map((event) => Number(event.id)));
    return state.pastEvents;
  }

  function pastEventsBlock(list) {
    if (!Array.isArray(list) || !list.length) return "";
    const shown = PHONE.matches ? 3 : list.length;
    const rest = list.length - shown;
    return `<div>
      <div class="mt-2 flex min-h-11 flex-wrap items-center justify-between gap-2 border-b border-line">
        <h3 class="type-title m-0 flex items-center gap-2">${t("Événements passés")} <span class="panel-count is-danger">${list.length}</span></h3>
        ${list.length > 1 ? `<button class="btn btn-small btn-quiet" type="button" onclick="HelvyxUI.archiveAllPastEvents(this)">${t("Tout archiver")}</button>` : ""}
      </div>
      <div class="list">${list.slice(0, shown).map(pastEventRow).join("")}</div>
      ${rest > 0 ? `<details class="past-rest"><summary>${rest > 1 ? t("Voir les {0} autres", [rest]) : t("Voir 1 autre")}</summary><div class="list">${list.slice(shown).map(pastEventRow).join("")}</div></details>` : ""}
    </div>`;
  }

  // All-day events end at the next midnight (exclusive): show their last day, without a time.
  function pastEventWhen(event) {
    const ended = occEnd(event) || occStart(event);
    if (!event.all_day) return formatDate(ended);
    const last = new Date(new Date(ended).getTime() - 60000);
    return formatDate(Number.isNaN(last.getTime()) ? ended : last, { dateOnly: true });
  }

  function pastEventRow(event) {
    const id = Number(event.id);
    const ended = occEnd(event) || occStart(event);
    const title = esc(event.title);
    return `<article class="border-b border-line py-3" data-past-event-id="${id}">
      <div class="grid min-w-0 gap-1">
        <div class="type-h3 leading-6.5 wrap-anywhere">${title}</div>
        <div class="mt-1 text-[length:var(--fs-xs)] wrap-anywhere text-ink2"><time class="rub p" datetime="${esc(ended)}">${t("Passé · {0}", [esc(pastEventWhen(event))])}</time>${event.location ? ` · ${esc(event.location)}` : ""}</div>
      </div>
      <div class="mt-3 flex flex-wrap gap-2">
        <button class="btn btn-small max-tablet:px-2 max-tablet:text-[15px] max-tablet:whitespace-normal" type="button" onclick="HelvyxUI.createTaskFromPastEvent(${id})">${t("Créer une tâche")}</button>
        <button class="btn btn-small max-tablet:text-[15px]" type="button" onclick="HelvyxUI.decideEvent(${id},'archive',this)">${t("Archiver")}</button>
        <button class="btn btn-small btn-quiet max-tablet:px-2 max-tablet:text-[15px]" type="button" onclick="HelvyxUI.decideEvent(${id},'trash',this)">${t("Supprimer")}</button>
      </div>
    </article>`;
  }

  // Archive or trash one past event now; "Annuler" in the toast restores it (5 s).
  async function decideEvent(id, action, button) {
    const event = (state.pastEvents || []).find((entry) => Number(entry.id) === Number(id));
    const title = event?.title || t("L’événement");
    const lead = leadOn(button);
    if (button) button.disabled = true;
    try {
      await api(`/api/events/${id}/decide`, { method: "POST", body: JSON.stringify({ action }) });
      await lead();
      const undo = { label: t("Annuler|undo"), run: () => restoreEvents([id]) };
      if (action === "trash") toast(t("Mis à la corbeille."), undo);
      else toast(t("« {0} » archivé.", [title]), undo);
    } catch (failure) {
      if (button) button.disabled = false;
      toast(failure.message);
    }
  }

  async function archiveAllPastEvents(button) {
    const ids = (state.pastEvents || []).map((event) => Number(event.id));
    if (!ids.length) return;
    if (button) button.disabled = true;
    try {
      const result = await api("/api/events/past/decide-all", { method: "POST", body: JSON.stringify({ action: "archive" }) });
      await refresh({ quiet: true });
      const count = Number(result?.count ?? ids.length);
      toast(t("{0} archivé{1}.", [plural(count, "événement"), count > 1 ? "s" : ""]), { label: t("Annuler|undo"), run: () => restoreEvents(ids) });
    } catch (failure) {
      if (button) button.disabled = false;
      toast(failure.message);
    }
  }

  async function restoreEvents(ids) {
    try {
      for (const id of ids) await api(`/api/trash/event/${id}/restore`, { method: "POST" });
      await refresh({ quiet: true });
      toast(t("Restauré."));
    } catch (failure) {
      toast(failure.message);
    }
  }

  // "Créer une tâche": the composer opens prefilled; on save it goes through the event's decide route,
  // so the task is linked to the event and the event leaves the inbox.
  function createTaskFromPastEvent(eventId) {
    const event = (state.pastEvents || []).find((entry) => Number(entry.id) === Number(eventId));
    if (!event) return toast(t("Événement introuvable. Actualise la page."));
    return openTaskComposer({ title: event.title, category: event.category || "", decide_event: Number(eventId) });
  }

  // "dans 35 min", "en cours", "demain à 10:00", "jeudi à 08:15"
  function relativeWhen(event, now) {
    const start = new Date(event.start_at);
    const end = event.end_at ? new Date(event.end_at) : null;
    if (start <= now && end && end > now) return t("En cours");
    const minutes = Math.round((start - now) / 60000);
    if (minutes >= 0 && minutes < 60) return minutes <= 1 ? t("Maintenant") : t("Dans {0} min", [minutes]);
    if (event.all_day) return sameDay(start, now) ? t("Aujourd’hui") : capitalize(formatDay(start));
    if (sameDay(start, now)) return t("Aujourd’hui à {0}", [timeLabel(start)]);
    if (sameDay(start, addDays(now, 1))) return t("Demain à {0}", [timeLabel(start)]);
    return t("{0} à {1}", [capitalize(dateText(start, { weekday: "long", day: "numeric", month: "short" })), timeLabel(start)]);
  }

  // Live label for the next event, refreshed by the clock tick without a re-render.
  function countdownText(event, now = new Date()) {
    const start = new Date(occStart(event));
    const end = occEnd(event) ? new Date(occEnd(event)) : null;
    if (!event.all_day && start <= now && end && end > now) return t("En cours · finit à {0}", [timeLabel(end)]);
    const minutes = Math.round((start - now) / 60000);
    if (!event.all_day && minutes >= 60 && minutes < 1440) return t("Dans {0} h {1}", [Math.floor(minutes / 60), String(minutes % 60).padStart(2, "0")]);
    return relativeWhen({ ...event, start_at: occStart(event), end_at: occEnd(event) }, now);
  }

  // One task of the day: circle, title, facts, hour.
  function dayTaskRow(task) {
    const id = Number(task.id);
    const done = task.status === "done";
    state.taskIndex.set(id, task);
    const facts = [task.category, Number(task.priority) > 0 ? PRIORITY_LABEL[task.priority] : ""].filter(Boolean).map(esc).join(" · ");
    return `<div class="grid min-h-13 grid-cols-[34px_minmax(0,1fr)_auto] items-center border-b border-line py-2" data-task-id="${id}">
      <button class="task-mark m-0 ${done ? "is-checked" : ""}" type="button" aria-label="${done ? t("Rouvrir « {0} »", [esc(task.title)]) : t("Marquer « {0} » comme terminée", [esc(task.title)])}" onclick="HelvyxUI.taskAction(${id},'${done ? "reopen" : "complete"}',this,'list')">${icons.check}</button>
      <span><button class="task-title min-h-6 ${done ? "type-body" : "type-title"}" type="button" onclick="HelvyxUI.openTaskDetail(${id})">${esc(task.title)}</button>${facts || checklistBadge(task) ? `<span class="block type-meta text-ink2">${facts} ${checklistBadge(task)}</span>` : ""}</span>
      <time class="ms-3" datetime="${esc(task.due_at)}">${task.due_all_day && !done ? "" : timeLabel(task.due_at)}</time>
    </div>`;
  }

  // Finished tasks, each in one state: on time (solid), after its due date (slanted), without one (outlined).
  // Shared with Statistiques, which shows the same figures for the same days.
  const doneTotal = (day) => day.on_time + day.late + day.no_due;
  const doneText = (when, day) => t("{0} : {1}, dont {2} après l’échéance et {3} sans échéance", [when, plural(doneTotal(day), "terminée"), day.late, day.no_due]);
  const doneParts = (day, height) => [["undated", day.no_due], ["after", day.late], ["done", day.on_time]].map(([name, count]) => (count ? `<i class="${name}" style="height:${height(count)}"></i>` : "")).join("");
  const doneKey = (figures) => `<p class="ink-key">${[["done", "on_time", t("à l’heure")], ["after", "late", t("après l’échéance")], ["undated", "no_due", t("sans échéance")]].map(([name, figure, label]) => `<span><i class="${name}" aria-hidden="true"></i>${label} <b data-figure="${figure}">${figures[figure].value}</b></span>`).join("")}</p>`;

  // One bar per day; the last one is today. An empty day shows only the rule.
  function dayBars(figures) {
    const days = figures.days.value;
    const unit = 96 / Math.max(4, ...days.map(doneTotal));
    return `<div class="ink-days is-done">${days.map((day, i) => {
      const date = new Date(`${day.day}T12:00:00`);
      const text = esc(doneText(capitalize(formatDay(date)), day));
      const name = `${capitalize(dateText(date, { weekday: "short" }).replace(".", ""))} `;
      return `<div class="ink-day ${i === days.length - 1 ? "is-today" : ""}" role="img" aria-label="${text}" title="${text}"><span class="ink-bar">${doneTotal(day) ? `<b>${doneTotal(day)}</b>` : ""}${doneParts(day, (count) => `${(count * unit).toFixed(1)}px`)}</span><span class="ink-name">${name}${date.getDate()}</span></div>`;
    }).join("")}</div>
    ${doneKey(figures)}`;
  }

  function isoDay(date) {
    return `${date.getFullYear()}-${String(date.getMonth() + 1).padStart(2, "0")}-${String(date.getDate()).padStart(2, "0")}`;
  }

  // Events of the day in order, with the "now" line between them. The next event counts down, even on another day.
  function dayAgenda(events, next, now) {
    const list = [...events].sort((a, b) => Number(Boolean(b.all_day)) - Number(Boolean(a.all_day)) || new Date(occStart(a)) - new Date(occStart(b)));
    const nowRow = `<li class="grid grid-cols-[64px_minmax(0,1fr)] items-center gap-3 border-b border-line py-1"><time class="rub" data-now-time>${timeLabel(now)}</time><i class="h-0.5 bg-rub" role="img" aria-label="${t("Maintenant")}"></i></li>`;
    const row = (event, day = "") => {
      const past = !event.all_day && new Date(occEnd(event) || occStart(event)) < now;
      const begun = !event.all_day && new Date(occStart(event)) < startOfLocalDay(now); // its column says when it ends
      const cal = calendarLabel(event);
      const facts = [cal, event.location, event.all_day ? t("toute la journée") : past ? t("terminé") : occEnd(event) && !begun ? t("jusqu’à {0}", [timeLabel(occEnd(event))]) : ""].filter(Boolean).map(esc).join(" · ");
      const soon = event === next && !event.all_day ? `<span class="block ps-4 rub p" data-countdown="${esc(occStart(event))}" data-countdown-end="${esc(occEnd(event) || "")}">${esc(countdownText(event, now))}</span>` : "";
      return `<li class="border-b border-line"><button class="group grid min-h-14 w-full grid-cols-[64px_minmax(0,1fr)] gap-3 border-0 bg-transparent px-0 py-2 text-start max-tablet:min-h-11" type="button" onclick="HelvyxUI.openEventDialog(${Number(event.id)})"><time datetime="${esc(occStart(event))}">${event.all_day ? t("Journée") : begun ? esc(eventTime(event, now)) : timeLabel(occStart(event))}</time><span class="min-w-0"><span class="flex min-w-0 items-start gap-2"><span class="dot mt-2" ${calendarMark(eventHue(event))}></span><b class="min-w-0 wrap-anywhere decoration-1 underline-offset-3 group-hover:underline ${past ? "font-normal text-ink2" : "font-medium"}">${esc(event.title)}</b></span><span class="block ps-4 type-meta text-ink2 wrap-anywhere">${day}${facts}</span>${repeatLine(event, "ps-4")}${soon}</span></button></li>`;
    };
    let placed = false;
    const rows = list.map((event) => {
      const line = !placed && !event.all_day && new Date(occStart(event)) > now ? ((placed = true), nowRow) : "";
      return line + row(event);
    }).join("") + (placed ? "" : nowRow);
    const later = next && !events.includes(next) ? row(next, `${esc(capitalize(formatDay(occStart(next))))} · `) : "";
    return `<ol class="m-0 list-none p-0">${rows}${later}</ol>`;
  }

  // Moves the clock and the countdown every 30 s without re-rendering the page.
  function tickClock() {
    const now = new Date();
    document.querySelectorAll("[data-now-time]").forEach((node) => { node.textContent = timeLabel(now); });
    document.querySelectorAll("[data-countdown]").forEach((node) => {
      node.textContent = countdownText({ occurrence_start: node.dataset.countdown, occurrence_end: node.dataset.countdownEnd || null }, now);
    });
  }

  function openTasks(filter) {
    state.taskFilter = filter;
    state.taskQuery = "";
    navigate("tasks");
  }

