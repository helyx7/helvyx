  // ---------- Agenda: Jour ----------
  // What has hours goes in the grid, cut at midnight. Beside it, above it on the phone: whole days and due tasks. Beside it, today, also what comes next.
  const HOUR = 56; // px
  function dayGrid(day, events, tasks, linkedItems) {
    const LOW = PHONE.matches ? 46 : 26; // px, the lowest block: with its gap, a touch target of 44 on the phone
    const from = day.getTime();
    const to = addDays(day, 1).getTime();
    const now = new Date();
    const isToday = sameDay(day, now);
    const minutes = (date) => date.getHours() * 60 + date.getMinutes(); // as the clock says, also when it changes
    const whole = [];
    const timed = [];
    for (const event of events) {
      const start = new Date(occStart(event)).getTime();
      const end = occEnd(event) ? new Date(occEnd(event)).getTime() : start;
      if (!eventOnDay(event, day)) continue;
      if (event.all_day || (start <= from && end >= to)) whole.push(event);
      else {
        const top = start <= from ? 0 : minutes(new Date(start));
        const bottom = end >= to ? 1440 : end <= start ? top + 30 : minutes(new Date(end));
        // Low blocks collide as they are drawn, not as they last. At the end of the day they move up.
        const height = Math.max((bottom - top) * HOUR / 60, LOW);
        const at = Math.min(top * HOUR / 60, 24 * HOUR - height);
        timed.push({ event, at, end: at + height });
      }
    }
    // A task with an hour ends at that hour. 48 px: 44 to touch, inside its outline.
    const TASK = 48;
    for (const task of tasks.filter((entry) => !entry.due_all_day && sameDay(entry.due_at, day))) {
      const end = Math.max(minutes(new Date(task.due_at)) * HOUR / 60, TASK);
      timed.push({ task, at: end - TASK, end });
    }
    // Side by side: each block takes the first free column; a group of blocks that touch shares the width.
    timed.sort((a, b) => a.at - b.at || b.end - a.end);
    let group = [];
    let reach = 0;
    const close = () => { const columns = Math.max(...group.map((block) => block.column)) + 1; group.forEach((block) => { block.columns = columns; }); };
    for (const block of timed) {
      if (group.length && block.at >= reach) { close(); group = []; }
      const taken = new Set(group.filter((other) => other.end > block.at).map((other) => other.column));
      block.column = 0;
      while (taken.has(block.column)) block.column += 1;
      group.push(block);
      reach = Math.max(group.length > 1 ? reach : 0, block.end);
    }
    if (group.length) close();
    // Too many side by side to read: each keeps 88 px and the blocks scroll sideways, the hours stay. A refresh keeps the place (viewAgenda).
    const crowded = Math.max(0, ...timed.map((block) => block.columns)) > (PHONE.matches ? 2 : 4);
    const place = ({ at, end, column, columns }) => {
      const width = crowded ? `max(${100 / columns}%, 88px)` : `${100 / columns}%`;
      return `top:${y(at)}px;height:${end - at}px;left:calc(${column} * ${width});width:${width}`;
    };
    // 7 h to 21 h, and further when something is earlier or later.
    const first = Math.min(7, ...timed.map((block) => Math.floor(block.at / HOUR)), ...(isToday ? [now.getHours()] : []));
    const last = Math.max(21, ...timed.map((block) => Math.ceil(block.end / HOUR)), ...(isToday ? [now.getHours() + 1] : []));
    const y = (px) => px - first * HOUR;
    const blocks = timed.map((block) => {
      const { event, task, at, end } = block;
      if (task) return `<li class="absolute px-0.5 py-px" style="${place(block)}">${agendaTask(task, { line: true, className: "h-full bg-card" })}</li>`;
      const undecided = state.pastEventIds.has(Number(event.id));
      const cal = calendarLabel(event);
      const label = `${t("{0} : {1}", [eventTime(event, day), event.title])}${cal ? `, ${cal}` : ""}${event.location ? `, ${event.location}` : ""}${event.recurring ? t(", répété") : ""}${event.conflict ? t(", chevauchement") : ""}${undecided ? t(", à décider") : ""}${event.hidden ? t(", masqué") : ""}${repeatSaid(event)}`;
      const height = end - at;
      const low = height < 46;
      const roomy = height >= 74;
      const tight = PHONE.matches && block.columns > 1; // half a phone: the word does not fit, the sign stays
      // The word needs about 2 h 20 of height, else it cuts the title: under that, the sign and the red edge.
      const word = event.conflict && !tight && height >= 130;
      // Little room and the whole event on this day: its start only. The height, the label and the tooltip give the end.
      const compact = low || tight || crowded;
      const startOnly = compact && new Date(occStart(event)).getTime() >= from && (!occEnd(event) || new Date(occEnd(event)).getTime() <= to);
      const past = !undecided && new Date(occEnd(event) || occStart(event)).getTime() < now.getTime();
      // Calendar name shrinks with ellipsis so hours stay whole (full name always in label).
      const showCal = cal && !low && !tight && !crowded && (roomy || block.columns === 1);
      const calHtml = showCal ? `<span class="min-w-0 truncate type-meta font-medium text-ink">${esc(cal)}</span>` : "";
      const time = `<span class="${compact && !(low && startOnly && !crowded) ? `min-w-0 ${low ? "shrink-[99] " : ""}overflow-hidden text-ellipsis` : "flex-none"} whitespace-nowrap type-meta text-ink2">${event.conflict && !word ? `<span class="conflict-mark is-icon">${OVERLAP_ICON}</span> ` : ""}${repeatPartial(event) ? `${repeatSign(event)} ` : ""}${undecided ? `<span class="font-semibold text-rub">${tight || crowded ? "¶" : `${t("À décider")} ·`} </span>` : ""}${esc(startOnly ? timeLabel(occStart(event)) : eventTime(event, day))}</span>`;
      const dot = tight || crowded ? "" : '<span class="dot"></span>'; // the edge already has the colour
      const clamp = roomy ? (height >= 110 ? "line-clamp-3 wrap-anywhere" : "line-clamp-2 wrap-anywhere") : "truncate";
      const title = `<span class="day-event-title min-w-0 ${clamp} ${low ? "type-small" : "type-title leading-5"} group-hover:underline ${past || event.hidden ? "text-ink2" : "font-semibold"}">${esc(event.title)}</span>`;
      return `<li class="absolute px-0.5 py-px" style="${place(block)}"><button type="button" class="day-event cal-rail group flex size-full min-w-0 overflow-hidden rounded-event ps-3 pe-2 text-start text-ink ${past || event.hidden ? "tint-past" : "tint"} ${height < 56 ? "py-0.5" : "py-1"} ${low ? "items-center gap-2" : "flex-col items-stretch gap-0"} ${event.hidden ? "border border-dashed border-ink2" : "border-0"} ${event.conflict ? "is-conflict" : ""} ${crowded ? "focus-visible:-outline-offset-3" : ""}" ${calendarMark(eventHue(event))} title="${esc(label)}" aria-label="${esc(label)}" data-event-id="${Number(event.id)}" onclick="HelvyxUI.openEventDialog(${Number(event.id)})">
        ${low ? `${dot}${title}${time}` : `<span class="flex min-w-0 items-center gap-2">${dot}${calHtml}${time}</span>${title}${word ? `<span class="min-w-0 overflow-hidden">${conflictMark()}</span>` : ""}${event.location && height >= 104 ? `<span class="min-w-0 overflow-hidden text-ellipsis whitespace-nowrap type-meta text-ink2">${esc(event.location)}</span>` : ""}`}
      </button></li>`;
    }).join("");
    const dues = tasks.filter((task) => task.due_all_day && sameDay(task.due_at, day));
    const next = isToday && !PHONE.matches ? timed.flatMap(({ event }) => event || []).filter((event) => new Date(occStart(event)) > now) : [];
    const part = (title, list) => (list.length ? `<section class="grid grid-cols-[minmax(0,1fr)] gap-2"><h3 class="m-0 mb-0.5 type-h3">${title}</h3>${list.join("")}</section>` : "");
    const card = (event) => eventCard(event, linkedItems, day);
    const side = part(t("Toute la journée"), whole.map(card)) + part(t("À rendre ce jour"), dues.map((task) => agendaTask(task))) + part(t("Ensuite"), next.map(card));
    // The line is drawn before the blocks, so under them: it never crosses a title.
    const nowAt = y(minutes(now) * HOUR / 60);
    return `<div class="grid grid-cols-[minmax(0,1fr)] items-start gap-4 ${side ? "tablet:grid-cols-[minmax(0,1fr)_var(--day-side,300px)] wide:grid-cols-[minmax(0,1fr)_360px]" : ""}">
      <div class="rounded-card bg-card p-4 max-tablet:px-2">
        ${timed.length || side ? "" : `<p class="m-0 mb-3 type-small text-ink2">${t("Rien de prévu.")}</p>`}
        <section class="relative" data-hours="${isoDate(day)}" data-from="${first}" style="height:${(last - first) * HOUR}px" aria-label="${t("Heure par heure")}">
          <div aria-hidden="true">${[...Array(last - first)].map((_, index) => `<div class="absolute inset-x-0 border-t border-soft" style="top:${index * HOUR}px">${isToday && Math.abs(nowAt - index * HOUR - 13) < 18 ? "" : `<span class="type-meta block w-12 pt-1 text-ink2">${String(first + index).padStart(2, "0")}:00</span>`}</div>`).join("")}</div>
          ${isToday ? `<div class="day-now pointer-events-none absolute end-0 start-12 h-0.5 rounded-small bg-rub" style="top:${nowAt}px"><span class="absolute -start-1 -top-1 size-2.5 rounded-small bg-rub"></span><span class="type-meta absolute end-full -top-2 me-2 bg-card font-semibold text-rub"><span class="visually-hidden">Maintenant, </span>${timeLabel(now)}</span></div>` : ""}
          <ul class="absolute inset-y-0 end-0 start-14 m-0 list-none p-0"${crowded ? ' style="overflow:auto hidden"' : ""}>${blocks}</ul>
        </section>
      </div>
      ${side ? `<aside class="day-whole grid grid-cols-[minmax(0,1fr)] gap-5 rounded-card bg-card p-4 max-tablet:order-first" aria-label="${t("Le jour en bref")}">${side}</aside>` : ""}
    </div>`;
  }

  // An empty hour of Jour, or the empty part of a day in Semaine (which shows no hours), starts an event there.
  // The browser sends no click for a scroll or a slide of the finger. By keyboard: "n".
  document.addEventListener("click", ({ target, clientY, detail }) => {
    const place = target.closest?.("#pageView :is([data-hours], [data-new-on])");
    if (!place || detail > 1 || target.closest("li, h2 > *, .event-card, .agenda-task")) return;
    const { hours, from, newOn } = place.dataset;
    const hour = Number(from) + Math.floor((clientY - place.getBoundingClientRect().top) / HOUR);
    openEditor({ at: hours ? { date: hours, time: `${String(hour).padStart(2, "0")}:00` } : { date: newOn } });
  });

  const setAgendaDay = (day) => { state.agendaDay = sameDay(day, new Date()) ? null : startOfLocalDay(day).toISOString(); };
  const focusMonthDay = (value) => document.querySelector(`#pageView [data-day="${value}"]`)?.focus();

  // A day opens at its date; today goes down to the present hour when that is out of sight.
  function placeDay() {
    const main = root.querySelector(".app-main");
    if (!main || state.agendaMode !== "day") return;
    main.scrollTop = 0;
    const now = document.querySelector("#pageView .day-now");
    const top = now ? now.getBoundingClientRect().top - main.getBoundingClientRect().top : 0;
    if (top > main.clientHeight * 0.75) main.scrollTop = top - main.clientHeight / 3;
  }

  // A day of the month opens in the Jour view. The view kept on the device stays Mois: Back returns to it.
  async function openAgendaDay(value) {
    setAgendaDay(new Date(`${value}T12:00:00`));
    state.agendaMode = "day";
    state.agendaFrom = "month";
    await refresh();
    placeDay();
    document.querySelector("#pageView .agenda-title")?.focus({ preventScroll: true });
  }

  async function backToMonth() {
    const value = isoDate(agendaDay());
    state.agendaMode = "month";
    state.agendaFrom = null;
    await refresh();
    focusMonthDay(value);
  }

  // Arrows move between days, Home and End to the ends of the week, Page Up and Page Down by month.
  async function agendaMonthKey(event) {
    const from = event.target.closest?.("[data-day]");
    if (!from || event.ctrlKey || event.metaKey || event.altKey) return;
    const day = new Date(`${from.dataset.day}T12:00:00`);
    const weekday = (day.getDay() + 6) % 7;
    const step = { ArrowLeft: -1, ArrowRight: 1, ArrowUp: -7, ArrowDown: 7, Home: -weekday, End: 6 - weekday }[event.key];
    const month = { PageUp: -1, PageDown: 1 }[event.key];
    if (step === undefined && !month) return;
    event.preventDefault();
    const last = month ? new Date(day.getFullYear(), day.getMonth() + month + 1, 0).getDate() : 0;
    const target = isoDate(month ? new Date(day.getFullYear(), day.getMonth() + month, Math.min(day.getDate(), last), 12) : addDays(day, step));
    const button = document.querySelector(`#pageView [data-day="${target}"]`);
    if (!button || month) {
      setAgendaDay(new Date(`${target}T12:00:00`));
      await refresh({ quiet: true });
      return focusMonthDay(target);
    }
    from.tabIndex = -1;
    button.tabIndex = 0;
    button.focus();
  }

  function setAgendaMode(mode) {
    state.agendaMode = mode;
    state.agendaFrom = null;
    writePref("agenda-mode", mode);
    refresh().then(placeDay);
  }

  function toggleHiddenEvents(show) {
    state.agendaShowHidden = show;
    refresh({ quiet: true });
  }

