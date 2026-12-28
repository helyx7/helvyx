  // ---------- Agenda: week grid (desktop) and day list (phone) ----------
  function hexHue(hex) {
    const match = /^#?([0-9a-f]{6})$/i.exec(String(hex || ""));
    if (!match) return null;
    const [r, g, b] = [0, 2, 4].map((i) => parseInt(match[1].slice(i, i + 2), 16) / 255);
    const max = Math.max(r, g, b);
    const min = Math.min(r, g, b);
    if (max === min) return 0;
    const d = max - min;
    const h = max === r ? ((g - b) / d) % 6 : max === g ? (b - r) / d + 2 : (r - g) / d + 4;
    return Math.round(h * 60 + 360) % 360;
  }

  // DESIGN.md data palette: one hue per calendar, manual events are one calendar too. The filter is the legend.
  const CALENDAR_HUES = [185, 22, 42, 285, 205, 150];
  // The calendar's chosen colour (Réglages) wins over its automatic one; a manual event colour wins over both.
  function eventHue(event) {
    return hexHue(event.color) ?? calendarHue(calendarKey(event), event.source_color);
  }

  const hueGap = (a, b) => Math.min(Math.abs(a - b), 360 - Math.abs(a - b));
  // Colours saved before the palette changed (e.g. 350) map to the nearest swatch on the hue circle.
  function nearestCalendarHue(hue) {
    if (hue == null) return null;
    return CALENDAR_HUES.reduce((best, candidate) => (hueGap(candidate, hue) < hueGap(best, hue) ? candidate : best));
  }

  // Automatic colours keep clear of each other and of the chosen ones, in the order of the sources. A chosen colour never moves.
  function automaticHues() {
    const names = calendarNames();
    const keys = Object.keys(names).sort((a, b) => a - b);
    const taken = keys.map((key) => nearestCalendarHue(names[key].color)).filter((hue) => hue != null);
    const hues = {};
    for (const key of ["manual", ...keys.filter((entry) => names[entry].color == null)]) {
      const room = (hue) => Math.min(...taken.map((other) => hueGap(hue, other)));
      const choices = [key === "manual" ? 285 : CALENDAR_HUES[Number(key) % CALENDAR_HUES.length], ...CALENDAR_HUES, 95, 245, 325];
      hues[key] = choices.find((hue) => room(hue) >= 30) ?? choices.reduce((best, hue) => (room(hue) > room(best) ? hue : best));
      taken.push(hues[key]);
    }
    return hues;
  }

  function calendarHue(key, color = null) {
    return nearestCalendarHue(color) ?? automaticHues()[key] ?? CALENDAR_HUES[Number(key) % CALENDAR_HUES.length];
  }

  // A calendar is told by more than its colour: each hue has its shape or pattern, and a style draws it (css/style-*.css).
  const MARK_HUES = [...CALENDAR_HUES, 95, 245, 325];
  const calendarMark = (hue, style = "") => `data-cal="${MARK_HUES.reduce((best, other, index) => (hueGap(other, hue) < hueGap(MARK_HUES[best], hue) ? index : best), 0)}" style="--hue:${hue};${style}"`;

  function calendarNames() {
    try { return JSON.parse(readPref("calendar-names", "{}")) || {}; } catch { return {}; }
  }

  // Calendars: one per source, manual events (no source) under "Manuels". Hidden ones are kept locally.
  function calendarKey(event) {
    return event.source_id == null ? "manual" : String(event.source_id);
  }

  function hiddenCalendars() {
    try { return new Set(JSON.parse(readPref("hidden-calendars", "[]"))); } catch { return new Set(); }
  }

  function visibleEvents(list) {
    const hidden = hiddenCalendars();
    return list.filter((event) => !hidden.has(calendarKey(event)));
  }

  function calendarFilters(events) {
    const names = calendarNames();
    const seen = new Map(); // key -> { name, color } from this week's events
    for (const event of events) {
      const key = calendarKey(event);
      if (!seen.has(key)) seen.set(key, { name: event.source_name || null, color: event.source_color ?? null });
    }
    for (const [key, info] of seen) {
      if (key !== "manual") names[key] = { name: info.name || names[key]?.name || null, color: info.color };
    }
    writePref("calendar-names", JSON.stringify(names));
    // A hidden key without a known name is a deleted source: keep it out of the filters (pruneCalendars drops it).
    const keys = new Set([...seen.keys(), ...[...hiddenCalendars()].filter((key) => key === "manual" || names[key]?.name)]);
    const calendars = [...keys].map((key) => {
      if (key === "manual") return { key, name: t("Manuels"), hue: calendarHue(key) };
      const known = names[key] || {};
      return { key, name: known.name || t("Agenda sans nom"), hue: calendarHue(key, known.color ?? null) };
    });
    return calendars.sort((a, b) => a.name.localeCompare(b.name, "fr"));
  }

  // Forget hidden calendars whose source was deleted. Only called with the complete source list.
  function pruneCalendars(sourceList) {
    const known = new Set(sourceList.map((source) => String(source.id)));
    // Store each source's name and colour so idle or renamed calendars show their real name.
    const names = calendarNames();
    for (const key of Object.keys(names)) if (key !== "manual" && !known.has(key)) delete names[key];
    for (const source of sourceList) {
      const key = String(source.id);
      names[key] = { name: source.name || names[key]?.name || null, color: source.color ?? null };
    }
    writePref("calendar-names", JSON.stringify(names));
    const hidden = hiddenCalendars();
    const kept = [...hidden].filter((key) => key === "manual" || known.has(key));
    if (kept.length !== hidden.size) writePref("hidden-calendars", JSON.stringify(kept));
  }

  const agendaShowsTasks = () => readPref("agenda-tasks", "1") !== "0";

  function calendarFilterBar(calendars) {
    const hidden = hiddenCalendars();
    return `<fieldset class="calendar-filters m-0 min-w-0 border-0 p-0"><legend class="visually-hidden">${t("Agendas affichés, avec leur couleur")}</legend>
      <div class="flex flex-wrap gap-2 max-tablet:flex-nowrap max-tablet:overflow-x-auto max-tablet:p-0.5 max-tablet:pe-6 max-tablet:[mask-image:linear-gradient(to_left,transparent,#000_24px)]">${calendars.map((calendar) => `<label class="calendar-filter agenda-toggle" ${calendarMark(calendar.hue)}><input type="checkbox" value="${esc(calendar.key)}" ${hidden.has(calendar.key) ? "" : "checked"} onchange="HelvyxUI.toggleCalendar(this)"><span class="dot"></span><span>${esc(calendar.name)}</span>${icons.check}</label>`).join("")}<label class="agenda-toggle"><input type="checkbox" data-agenda-tasks ${agendaShowsTasks() ? "checked" : ""}><span class="ring-dot"></span><span>${t("Tâches")}</span>${icons.check}</label></div>
    </fieldset>`;
  }

  // Saves the choice, redraws the agenda and puts focus back on the same checkbox.
  async function toggleCalendar(input) {
    const hidden = hiddenCalendars();
    if (input.checked) hidden.delete(input.value);
    else hidden.add(input.value);
    writePref("hidden-calendars", JSON.stringify([...hidden]));
    try {
      await refresh({ quiet: true });
    } catch (failure) {
      toast(failure.message);
    }
    document.querySelector(`.calendar-filter input[value="${CSS.escape(input.value)}"]`)?.focus();
  }

  // Shows every calendar again (used by the "all hidden" empty state).
  async function showAllCalendars() {
    writePref("hidden-calendars", "[]");
    try {
      await refresh({ quiet: true });
    } catch (failure) {
      toast(failure.message);
    }
  }

  const occStart = (event) => event.occurrence_start || event.start_at;
  const occEnd = (event) => event.occurrence_end || event.end_at;

  // Does the event touch this local day? All-day ends are exclusive (next midnight).
  function eventOnDay(event, day) {
    const dayStart = startOfLocalDay(day).getTime();
    const dayEnd = addDays(startOfLocalDay(day), 1).getTime();
    const start = new Date(occStart(event)).getTime();
    const end = occEnd(event) ? new Date(occEnd(event)).getTime() : event.all_day ? addDays(new Date(start), 1).getTime() : start;
    // An end at midnight belongs to the day before. An event without a length is on the day it starts.
    return start < dayEnd && (end > dayStart || start >= dayStart);
  }

  function mondayOf(date) {
    const day = startOfLocalDay(date);
    day.setDate(day.getDate() - ((day.getDay() + 6) % 7));
    return day;
  }

  function addDays(date, days) {
    const copy = new Date(date);
    copy.setDate(copy.getDate() + days);
    return copy;
  }

  function timeLabel(value) {
    return dateText(new Date(value), { hour: "2-digit", minute: "2-digit" });
  }

  // The hours of an event, as said on `day`: a later day than its first only says when it ends.
  function eventTime(event, day = occStart(event)) {
    const shortDay = (date) => dateText(date, { weekday: "short", day: "numeric", month: "short" });
    const start = new Date(occStart(event));
    const end = occEnd(event) ? new Date(occEnd(event)) : null;
    if (event.all_day) {
      const lastDay = end && addDays(end, -1);
      return lastDay && !sameDay(lastDay, start) ? t("Jusqu’au {0}", [shortDay(lastDay)]) : t("Journée");
    }
    // An end at 00:00 is midnight of the day before.
    const midnight = end && end.getTime() === startOfLocalDay(end).getTime();
    const lastDay = end && (midnight ? addDays(end, -1) : end);
    const until = midnight ? t("minuit") : timeLabel(end);
    if (!sameDay(start, day)) return sameDay(lastDay, day) ? t("jusqu’à {0}", [until]) : t("Jusqu’au {0} {1}", [shortDay(lastDay), until]);
    if (end - start >= 86400000) return t("{0}, jusqu’au {1} {2}", [timeLabel(start), shortDay(lastDay), until]);
    return `${timeLabel(start)}${end ? `–${timeLabel(end)}` : ""}`;
  }

  // Two timed events that share some time (`conflict`, from the server): words and a red edge, never the colour alone.
  const OVERLAP_ICON = icon('<path d="M3 3h12v12H3zM9 9h12v12H9z"/>');
  const conflictMark = () => `<span class="badge conflict-mark">${OVERLAP_ICON}<span class="min-w-0 overflow-hidden text-ellipsis">${t("Chevauchement")}</span></span>`;

  function calendarLabel(event) {
    if (event.source_name) return event.source_name;
    if (event.source_id == null) return t("Manuels");
    return calendarNames()[String(event.source_id)]?.name || "";
  }

  // `rrule_supported: false`: a rule that is not read (only the first date is listed), or extra dates (RDATE) that are not. The words fit both.
  const repeatPartial = (event) => event.rrule_supported === false;
  const repeatWords = () => t("Répétition lue en partie : des dates peuvent manquer.");
  // Mois and the hours of Jour have room for the sign only: the words are in the label and the tooltip.
  const repeatSign = (event) => (repeatPartial(event) ? `<span class="repeat-partial is-sign">${icons.alert}</span>` : "");
  const repeatLine = (event, className = "") => (repeatPartial(event) ? `<span class="repeat-partial ${className}">${icons.alert}<span>${repeatWords()}</span></span>` : "");
  const repeatSaid = (event) => (repeatPartial(event) ? `. ${repeatWords()}` : "");

  function eventCard(event, linkedItems, day) {
    const linked = event.item_id && linkedItems.has(event.item_id);
    const undecided = state.pastEventIds.has(Number(event.id));
    const past = !undecided && new Date(occEnd(event) || (event.all_day ? addDays(new Date(occStart(event)), 1) : occStart(event))).getTime() < Date.now();
    const soft = past || event.hidden;
    const cal = calendarLabel(event);
    const about = [event.location, event.category && event.category !== cal ? event.category : ""].filter(Boolean).join(" · ");
    const flags = `${undecided ? `<span class="font-semibold text-rub">${t("À décider")}</span>` : ""}${event.source_id != null ? originChip(event, "event") : ""}${event.hidden ? `<span>${t("Masqué")}</span>` : ""}${linked ? `<span>${t("Tâche liée")}</span>` : ""}`;
    return `<article data-pattern="${categoryPattern("meeting", event.category)}" class="event-card cal-rail m-0 min-w-0 rounded-event p-0 ${soft ? "is-past tint-past" : "tint"}${event.conflict ? " is-conflict" : ""}" ${calendarMark(eventHue(event))} data-event-id="${Number(event.id)}">
      <button class="event-card-main block min-h-11 w-full rounded-event border-0 bg-transparent ps-3 pe-2 pt-2 pb-1 text-start text-ink" type="button" onclick="HelvyxUI.openEventDialog(${Number(event.id)})">
        <span class="event-card-time flex flex-wrap items-center gap-x-2 gap-y-0.5 type-meta text-ink2 [&_svg]:size-3.5 [&_svg]:flex-none"><span class="dot"></span>${cal ? `<span class="min-w-0 font-medium text-ink wrap-anywhere">${esc(cal)}</span>` : ""}<time class="min-w-0 wrap-anywhere" datetime="${esc(occStart(event))}">${eventTime(event, day)}</time>${event.recurring ? `<span class="visually-hidden"> ${t("(répété)")}</span>${icons.sync}` : ""}${event.reminders?.length ? `<span class="visually-hidden"> ${t("(rappel)")}</span>${icons.bell}` : ""}</span>
        ${event.conflict ? `<span class="my-1 flex min-w-0 max-w-full">${conflictMark()}</span>` : ""}
        <span class="event-card-title block type-title leading-5 wrap-anywhere ${soft ? "text-ink2" : "font-semibold"}">${esc(event.title)}</span>
        ${repeatLine(event)}
        ${about ? `<span class="event-card-meta block type-meta text-ink2 wrap-anywhere">${esc(about)}</span>` : ""}
        ${event.note ? `<span class="event-card-note block type-meta text-ink2 wrap-anywhere">${esc(event.note)}</span>` : ""}
      </button>
      ${flags ? `<span class="event-card-flags flex flex-wrap items-center gap-x-3 ps-3 pe-2 pb-2 type-meta text-ink2">${flags}</span>` : ""}
    </article>`;
  }

  // A task in the Agenda: a circle to tick and a dashed outline, never a fill. An event is filled. `className` and `style` place it.
  function agendaTask(task, { line = false, className = "", style = "" } = {}) {
    const late = isOverdue(task);
    const done = task.status === "done";
    const time = task.due_at && !task.due_all_day ? timeLabel(task.due_at) : "";
    const facts = [late ? `<strong>${line ? "¶" : t("à décider")}</strong>` : done && !line ? t("terminée") : "", time ? `<time datetime="${esc(task.due_at)}">${line ? time : t("Échéance {0}", [time])}</time>` : ""].filter(Boolean).join(line ? " " : " · ");
    return `<div class="agenda-task ${line ? "is-line" : ""} ${late ? "is-overdue" : ""} ${done ? "is-done" : ""} ${className}" ${style ? `style="${style}"` : ""}>
      <button class="agenda-tick" type="button" role="checkbox" aria-checked="${done}" aria-label="${t("Terminée : {0}", [esc(task.title)])}" data-agenda-tick="${Number(task.id)}"><span>${icons.check}</span></button>
      <button class="agenda-task-open" type="button" title="${esc(task.title)}" aria-label="${t("Tâche{0} : {1}{2}", [time ? t(", échéance {0}", [time]) : "", esc(task.title), late ? t(", à décider") : done ? t(", terminée") : ""])}" onclick="HelvyxUI.openTaskDetail(${Number(task.id)})"><span class="agenda-task-title">${esc(task.title)}</span>${facts ? `<span class="agenda-task-facts">${facts}</span>` : ""}</button>
    </div>`;
  }

  // Ticked at once, put back when the server refuses.
  const agendaTicking = new Set();
  async function tickAgendaTask(id) {
    const task = (state.allTasks || []).find((entry) => Number(entry.id) === id);
    if (!task || agendaTicking.has(id)) return;
    agendaTicking.add(id);
    const complete = task.status !== "done";
    const paint = (done) => document.querySelectorAll(`#pageView [data-agenda-tick="${id}"]`).forEach((tick) => {
      tick.setAttribute("aria-checked", String(done));
      tick.closest(".agenda-task").classList.toggle("is-done", done);
    });
    const send = (action) => api(`/api/tasks/${id}/action`, { method: "POST", body: JSON.stringify({ action }) });
    paint(complete);
    try {
      const answer = await send(complete ? "complete" : "reopen");
      // The next one of a repeating task exists already: reopening would leave two.
      const undo = complete && !answer?.next_task_id ? { label: t("Annuler|undo"), run: () => tickAgendaTask(id) } : null;
      toast(complete ? t("Tâche terminée.") : t("Tâche rouverte."), undo);
    } catch (failure) {
      paint(!complete);
      toast(failure.message);
      return;
    } finally {
      agendaTicking.delete(id);
    }
    await refresh({ quiet: true }).catch((failure) => toast(failure.message));
  }

  document.addEventListener("click", (event) => {
    const tick = event.target.closest?.("[data-agenda-tick]");
    if (tick) tickAgendaTask(Number(tick.dataset.agendaTick));
  });
  document.addEventListener("change", async (event) => {
    if (!event.target.matches?.("[data-agenda-tasks]")) return;
    writePref("agenda-tasks", event.target.checked ? "1" : "0");
    await refresh({ quiet: true }).catch((failure) => toast(failure.message));
    document.querySelector("[data-agenda-tasks]")?.focus();
  });

  async function viewCalendar(seq = state.refreshSeq) {
    const page = document.getElementById("pageView");
    showSkeleton(page, t("Chargement de l’agenda"));
    if (state.focusEvent) {
      const target = await optionalApi(`/api/events/${state.focusEvent}`);
      if (target && target.id) state.agendaDay = startOfLocalDay(new Date(occStart(target))).toISOString();
    }
    const mode = state.agendaMode || readPref("agenda-mode", window.matchMedia("(min-width: 1100px)").matches ? "week" : "list");
    state.agendaMode = mode;
    const inMonth = mode === "month";
    const inDay = mode === "day";
    const chosen = agendaDay();
    // Mois shows whole weeks, so the days around the month too.
    const weekStart = inDay ? chosen : mondayOf(inMonth ? new Date(chosen.getFullYear(), chosen.getMonth(), 1) : chosen);
    const weekEnd = inMonth ? addDays(mondayOf(new Date(chosen.getFullYear(), chosen.getMonth() + 1, 0)), 7) : addDays(weekStart, inDay ? 1 : 7);
    const range = `from=${encodeURIComponent(weekStart.toISOString())}&to=${encodeURIComponent(weekEnd.toISOString())}`;
    const [events, tasks, pastEvents] = await Promise.all([
      api(`/api/events?${range}&include_hidden=true`),
      recentTasks(),
      optionalApi("/api/events/past"),
    ]);
    if (await superseded(seq)) return; // a newer refresh owns the page
    state.events = events;
    setPastEvents(pastEvents);
    state.allTasks = tasks;
    const caps = { write: true };
    state.eventCaps = caps;
    const linkedItems = new Set(tasks.map((task) => task.item_id).filter(Boolean));
    const calendars = calendarFilters(events); // first: it learns the calendars, which the automatic colours need
    const showHidden = state.agendaShowHidden;
    const inWeek = (value) => { const time = new Date(value).getTime(); return time >= weekStart.getTime() && time < weekEnd.getTime(); };
    const weekEvents = visibleEvents(events).filter((event) => !event.archived && (showHidden || !event.hidden))
      .sort((a, b) => (Number(b.all_day) - Number(a.all_day)) || String(occStart(a)).localeCompare(String(occStart(b))));
    const hiddenCount = events.filter((event) => event.hidden && inWeek(occStart(event))).length;
    const weekTasks = !agendaShowsTasks() ? [] : tasks.filter((task) => (task.status === "open" || task.status === "late" || task.status === "done") && task.due_at && inWeek(task.due_at));
    const days = [...Array(Math.round((weekEnd - weekStart) / 86400000))].map((_, index) => addDays(weekStart, index));
    const today = startOfLocalDay(new Date()).getTime();
    const dayHtml = (day) => {
      const dayEvents = weekEvents.filter((event) => eventOnDay(event, day));
      const dayTasks = weekTasks.filter((task) => sameDay(task.due_at, day));
      // Liste follows the clock: what has no hour, then events and tasks by time. Semaine keeps the tasks last.
      const at = (value) => Math.max(new Date(value).getTime(), day.getTime());
      const cards = [...dayEvents.map((event) => ({ at: event.all_day ? 0 : at(occStart(event)), html: eventCard(event, linkedItems, day) })),
        ...dayTasks.map((task) => ({ at: mode === "list" && !task.due_all_day ? at(task.due_at) : mode === "list" ? 1 : Infinity, html: agendaTask(task) }))]
        .sort((a, b) => (a.at === b.at ? 0 : a.at - b.at)).map((card) => card.html);
      const isToday = day.getTime() === today;
      const weekday = dateText(day, { weekday: "long" });
      if (mode === "list" && !dayEvents.length && !dayTasks.length && !isToday) return "";
      const number = `<span class="agenda-day-num font-display text-[24px]/7 font-medium ${isToday ? "rounded-small bg-fill px-2 text-fill-ink" : ""}">${day.getDate()}</span>`;
      const name = `<span class="agenda-day-name type-meta text-ink2">${esc(mode === "week" ? weekday.slice(0, 3) : weekday)}${isToday ? "," : ""}</span>${isToday ? `<span class="type-meta text-ink2">${t("aujourd’hui")}</span>` : ""}`;
      return `<section class="agenda-day grid min-w-0 grid-cols-[minmax(0,1fr)] content-start gap-2 rounded-card p-2 ${mode === "week" ? "tablet:min-h-80" : ""} ${isToday ? "is-today bg-up" : "bg-card"}" id="agenda-day-${day.getDay() || 7}" ${mode === "week" ? `data-new-on="${isoDate(day)}"` : ""} aria-label="${esc(formatDay(day))}">
        <h2 class="agenda-day-head m-0 flex min-w-0 flex-wrap items-baseline gap-x-2 px-0.5 pb-1">${number}${name}</h2>
        ${cards.join("")}
        ${!dayEvents.length && !dayTasks.length ? `<p class="${mode === "week" && !isToday ? "visually-hidden" : "m-0 px-1 type-meta text-ink2"}">${t("Rien de prévu.")}</p>` : ""}
      </section>`;
    };
    const fmt = (date, options) => dateText(date, options);
    const title = inDay ? `${capitalize(formatDay(chosen))} ${chosen.getFullYear()}` : inMonth ? capitalize(fmt(chosen, { month: "long", year: "numeric" })) : t("Semaine du {0} au {1}", [fmt(weekStart, { day: "numeric", month: "short" }), fmt(addDays(weekStart, 6), { day: "numeric", month: "short" })]);
    const views = [["day", t("Jour"), "calendar"], ["week", t("Semaine"), "calendar"], ["month", t("Mois"), "calendar"], ["list", t("Liste"), "tasks"]];
    const actions = `<div class="segmented agenda-views" role="group" aria-label="${t("Affichage")}">${views.map(([key, label, icon]) => `
        <button type="button" aria-pressed="${mode === key}" onclick="HelvyxUI.setAgendaMode('${key}')">${icons[icon]}<span>${label}</span></button>`).join("")}
      </div>
      ${caps.write ? `<button class="btn new-task-action" type="button" onclick="HelvyxUI.openEventDialog()">${icons.add}<span>${t("Nouvel événement")}</span></button>` : ""}`;
    // Phone: this week starts at today, the days before are one tap away.
    const weekGrid = () => {
      const past = PHONE.matches ? days.filter((day) => day.getTime() < today && days.at(-1).getTime() >= today) : [];
      const pastDays = past.map(dayHtml).join("");
      return `${pastDays ? `<details class="past-days"><summary>${t("Jours passés")}</summary><div class="grid gap-2 pt-2">${pastDays}</div></details>` : ""}${days.slice(past.length).map(dayHtml).join("")}`;
    };
    const chips = `<nav class="agenda-chips mb-3 grid grid-cols-[repeat(7,minmax(44px,1fr))] gap-1 overflow-x-auto tablet:hidden" aria-label="${t("Jours de la semaine")}">${days.map((day, index) => {
      const isToday = day.getTime() === today;
      const name = dateText(day, { weekday: "short" }).replace(".", "");
      return `<button type="button" class="agenda-chip grid min-h-11 min-w-0 focus-visible:-outline-offset-3 justify-items-center gap-0.5 rounded-ctl border-0 bg-card px-0.5 py-2 text-ink2" aria-label="${esc(capitalize(name))} ${day.getDate()}" data-chip="agenda-day-${day.getDay() || 7}"><span class="type-meta">${esc(name)}</span><strong class="font-display text-[18px]/6 font-medium ${isToday ? "rounded-small bg-fill px-2 text-fill-ink" : "text-ink"}">${day.getDate()}</strong></button>`;
    }).join("")}</nav>`;
    const weekInRange = events.filter((event) => inWeek(occStart(event)));
    const allCalendarsHidden = hiddenCalendars().size > 0 && weekInRange.length > 0 && !visibleEvents(weekInRange).length && !weekTasks.length;
    if (seq !== state.refreshSeq) return; // a newer refresh owns the page
    const [before, now, after] = inDay ? [t("Jour précédent"), t("Aujourd’hui"), t("Jour suivant")] : inMonth ? [t("Mois précédent"), t("Ce mois"), t("Mois suivant")] : [t("Semaine précédente"), t("Cette semaine"), t("Semaine suivante")];
    const shell = `${pageHeader(t("Agenda"), "", actions)}
      <div class="agenda-bars"><div class="agenda-toolbar flex flex-wrap items-center gap-x-5 gap-y-2">
        ${inDay && state.agendaFrom ? `<button class="btn agenda-back" type="button" onclick="HelvyxUI.backToMonth()">${icons.chevronLeft}<span>${t("Retour au mois")}</span></button>` : ""}
        <div class="agenda-nav flex items-center gap-2">
          <button class="btn btn-icon" type="button" data-stretch="left" onclick="HelvyxUI.shiftAgenda(-1)" aria-label="${before}">${icons.chevronLeft}<span>${before}</span></button>
          <button class="btn" type="button" onclick="HelvyxUI.shiftAgenda(0)">${now}</button>
          <button class="btn btn-icon" type="button" onclick="HelvyxUI.shiftAgenda(1)" aria-label="${after}">${icons.chevronRight}<span>${after}</span></button>
        </div>
        <h2 class="agenda-title m-0 type-h3" tabindex="-1">${esc(title)}</h2>
        ${hiddenCount ? `<label class="switch"><input type="checkbox" role="switch" ${showHidden ? "checked" : ""} onchange="HelvyxUI.toggleHiddenEvents(this.checked)"><span>${t("Montrer {0}", [plural(hiddenCount, "événement masqué", "événements masqués")])}</span></label>` : ""}
      </div>
      ${calendarFilterBar(calendars)}</div>
      ${inMonth || inDay ? "" : chips}
      <div class="agenda agenda-${mode} ${mode === "week" ? "grid gap-2 tablet:grid-cols-[repeat(4,minmax(0,1fr))] wide:grid-cols-[repeat(7,minmax(0,1fr))]" : mode === "list" ? "grid grid-cols-[repeat(auto-fill,minmax(min(100%,380px),1fr))] items-start gap-4" : ""}"></div>`;
    const content = () => {
      const shown = inMonth ? monthGrid(days, chosen, weekEvents, weekTasks) : inDay ? dayGrid(chosen, weekEvents, weekTasks, linkedItems) : weekGrid();
      return allCalendarsHidden ? `<section class="panel">${emptyHtml(t("Tous les agendas sont masqués"), t("Affiche un agenda depuis le filtre ci-dessus pour voir ses événements."), t("Tout afficher"), () => showAllCalendars())}</section>` : shown || `<section class="panel">${emptyHtml(t("Rien de prévu cette semaine"), t("Les calendriers Moodle et Outlook apparaissent après leur synchronisation."), t("Ajouter une tâche"), () => openTaskComposer())}</section>`;
    };
    const hours = () => page.querySelector(`[data-hours="${isoDate(chosen)}"] ul`);
    const aside = hours()?.scrollLeft; // read before the old hours leave
    if (!await drawInSteps(page, shell, ".agenda", content)) return;
    if (aside && hours()) hours().scrollLeft = aside;
    page.querySelectorAll("[data-chip]").forEach((chip) => chip.addEventListener("click", () => {
      const day = document.getElementById(chip.dataset.chip);
      day?.closest("details")?.setAttribute("open", "");
      day?.scrollIntoView({ block: "start", behavior: prefersReduced() ? "auto" : "smooth" });
    }));
    hydrateMarkdown(page);
    rememberOpen(page, ".past-days", "pastDaysOpen");
    if (state.focusEvent) {
      const id = state.focusEvent;
      state.focusEvent = null;
      const card = document.querySelector(`#pageView [data-event-id="${id}"]`);
      card?.closest("details.past-days")?.setAttribute("open", "");
      if (card) highlightRow(card);
      openEventDialog(id);
    }
  }

  function shiftAgenda(direction) {
    const current = agendaDay();
    const mode = state.agendaMode;
    const next = mode === "month" ? new Date(current.getFullYear(), current.getMonth() + direction, 1) : mode === "day" ? addDays(current, direction) : addDays(mondayOf(current), direction * 7);
    const today = startOfLocalDay(new Date());
    // The month or the week of today opens on today, not on its first day.
    const isNow = direction === 0 || (mode === "month" ? next.getFullYear() === today.getFullYear() && next.getMonth() === today.getMonth() : sameDay(mode === "day" ? next : mondayOf(next), mode === "day" ? today : mondayOf(today)));
    state.agendaDay = isNow ? null : next.toISOString();
    // Quiet: the focus stays on the arrow, and the way back to the month stays in place.
    return refresh({ quiet: mode === "month" || mode === "day" }).then(() => { if (direction === 0) placeDay(); });
  }

  function agendaDay() {
    return startOfLocalDay(state.agendaDay ? new Date(state.agendaDay) : new Date());
  }

