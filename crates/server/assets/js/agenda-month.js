  // ---------- Agenda: Mois ----------
  // One week of the month: seven lists of slots. An event of several days keeps the same slot on each of them, so its rule
  // runs across the week; the other events fill what is left, and the tasks come after them. An empty slot is undefined.
  function monthWeek(days, events, tasks) {
    const cells = days.map(() => []);
    const singles = days.map(() => []);
    const covered = events.map((event) => ({ event, on: days.flatMap((day, index) => (eventOnDay(event, day) ? [index] : [])) })).filter(({ on }) => on.length);
    const isLong = ({ event, on }) => on.length > 1 || eventOnDay(event, addDays(days[0], -1)) || eventOnDay(event, addDays(days[6], 1));
    for (const { event, on } of covered.filter(isLong).sort((a, b) => a.on[0] - b.on[0] || b.on.length - a.on.length)) {
      let slot = 0;
      while (on.some((index) => cells[index][slot])) slot += 1;
      for (const index of on) {
        cells[index][slot] = { event, day: days[index], title: index === on[0], first: !eventOnDay(event, addDays(days[index], -1)), last: !eventOnDay(event, addDays(days[index], 1)) };
      }
    }
    for (const { event, on } of covered.filter((entry) => !isLong(entry))) singles[on[0]].push({ event });
    days.forEach((day, index) => {
      for (const item of singles[index]) {
        let slot = 0;
        while (cells[index][slot]) slot += 1;
        cells[index][slot] = item;
      }
      for (const task of tasks.filter((entry) => sameDay(entry.due_at, day))) cells[index].push({ task });
    });
    return cells;
  }

  function monthSlot(slot) {
    const line = "h-6 w-full min-w-0 items-center gap-2 rounded-small border-0 px-2 py-0 text-start type-meta";
    if (!slot) return '<li class="h-6" aria-hidden="true"></li>';
    const name = "min-w-0 flex-1 truncate group-hover:underline";
    if (slot.task) return `<li>${agendaTask(slot.task, { line: true })}</li>`;
    const { event } = slot;
    const long = "first" in slot;
    const until = long && !event.all_day && slot.last && !slot.first ? eventTime(event, slot.day) : "";
    const time = event.all_day || (long && !slot.first) ? "" : timeLabel(occStart(event));
    const label = `${time ? `${time} ` : event.all_day && !long ? t("Journée : ") : ""}${event.title}${long ? `${slot.first ? t(", premier jour") : slot.last ? `${t(", dernier jour")}${until ? `, ${until}` : ""}` : t(", suite")}` : ""}${event.recurring ? t(", répété") : ""}${repeatSaid(event)}`;
    // One bar: a part runs over the padding of its cell and into the gap, up to the edge of the grid.
    const bar = long ? `flex-1 ${slot.first ? "" : `rounded-s-none ${slot.day.getDay() === 1 ? "-ms-2" : "-ms-3"}`} ${slot.last ? "" : `rounded-e-none ${slot.day.getDay() === 0 ? "-me-2" : "-me-3"}`}` : "";
    return `<li class="${long ? "flex" : ""}"><button type="button" class="month-event group flex ${line} tint ${bar}" ${calendarMark(eventHue(event))} title="${esc(event.title + repeatSaid(event))}" aria-label="${esc(label)}" onclick="HelvyxUI.openEventDialog(${Number(event.id)})">${long && !slot.title ? "" : `<span class="dot"></span>${repeatSign(event)}${time ? `<time class="flex-none text-ink2 max-wide:hidden">${time}</time>` : ""}<span class="${name} font-semibold">${esc(event.title)}</span>`}${until ? `<span class="flex-none text-ink2 ${slot.title ? "max-wide:hidden" : ""}">${until}</span>` : ""}</button></li>`;
  }

  // PC: titles in the grid. Phone: one dot per entry. A day opens in the Jour view.
  function monthGrid(days, chosen, events, tasks) {
    const fmt = (date, options) => dateText(date, options);
    const now = new Date();
    const weeks = [];
    for (let index = 0; index < days.length; index += 7) weeks.push(days.slice(index, index + 7));
    // The weeks share the height of the window: a tall screen shows more lines before « et N autres ».
    const row = Math.max(120, Math.floor((window.innerHeight - 470) / weeks.length));
    const lines = Math.floor((row - 36) / 28) + 1;
    const cell = (day, slots) => {
      const items = slots.filter(Boolean);
      const visible = slots.length > lines ? slots.slice(0, lines - 1) : slots;
      const more = items.length - visible.filter(Boolean).length;
      const isToday = sameDay(day, now);
      const eventCount = items.filter((item) => item.event).length;
      const late = items.filter((item) => item.task && isOverdue(item.task)).length;
      const partial = items.filter((item) => item.event && repeatPartial(item.event)).length;
      const facts = [eventCount ? plural(eventCount, "événement") : "", items.length - eventCount ? plural(items.length - eventCount, "échéance") : "", late ? t("{0} à décider", [late]) : "", partial ? plural(partial, "répétition lue en partie", "répétitions lues en partie") : ""].filter(Boolean).join(", ");
      const outside = day.getMonth() !== chosen.getMonth();
      // Four dots of 8 px are wider than a day of 36 px (a phone of 320 px).
      const small = items.length > 3 ? "width:6px;height:6px" : "";
      return `<td class="rounded-ctl p-0 align-top ${isToday ? "bg-up" : outside ? "" : "bg-card"}">
        <button type="button" class="month-day group flex focus-visible:-outline-offset-3 min-h-8 w-full items-center gap-2 rounded-ctl border-0 bg-transparent px-2 pt-2 pb-1 text-start max-tablet:min-h-14 max-tablet:flex-col max-tablet:gap-1 max-tablet:px-0" data-day="${isoDate(day)}" tabindex="${sameDay(day, chosen) ? 0 : -1}" ${isToday ? 'aria-current="date"' : ""} aria-label="${esc(`${capitalize(formatDay(day))}${isToday ? t(", aujourd’hui") : ""} : ${facts || t("rien de prévu")}`)}" onclick="HelvyxUI.openAgendaDay('${isoDate(day)}')">
          <span class="min-w-7 px-1 text-center font-display text-[18px]/6 normal-nums group-hover:underline font-medium ${isToday ? "rounded-small bg-fill text-fill-ink" : outside ? "text-ink2" : ""}">${day.getDate()}</span>${day.getDate() === 1 ? `<span class="type-meta text-ink2 max-tablet:hidden">${esc(fmt(day, { month: "long" }))}</span>` : ""}
          <span class="flex h-2 items-center ${small ? "gap-0.5" : "gap-1"} tablet:hidden">${items.slice(0, 4).map((item) => (item.event ? `<i class="dot" ${calendarMark(eventHue(item.event), small)}></i>` : isOverdue(item.task) ? '<b class="type-meta leading-2 font-semibold text-rub">!</b>' : `<i class="ring-dot" style="${small}"></i>`)).join("")}</span>
        </button>
        <ul class="m-0 grid list-none grid-cols-[minmax(0,1fr)] gap-1 p-0 px-2 pb-2 max-tablet:hidden">${Array.from(visible, monthSlot).join("")}${more > 0 ? `<li><button type="button" class="type-meta h-6 border-0 bg-transparent px-2 py-0 text-ink2 underline underline-offset-3 hover:text-ink" aria-label="${t("et {0}", [plural(more, "autre")])}, ${esc(formatDay(day))}" onclick="HelvyxUI.openAgendaDay('${isoDate(day)}')">${t("et {0}", [plural(more, "autre")])}</button></li>` : ""}</ul>
      </td>`;
    };
    return `<table class="-mx-2 w-[calc(100%+16px)] table-fixed border-separate border-spacing-2 max-tablet:-mx-1 max-tablet:w-[calc(100%+8px)] max-tablet:border-spacing-1" onkeydown="HelvyxUI.agendaMonthKey(event)">
        <caption class="visually-hidden">${esc(capitalize(fmt(chosen, { month: "long", year: "numeric" })))}. ${t("Flèches : jour. Entrée : ouvrir le jour. Page précédente et Page suivante : mois.")}</caption>
        <thead><tr>${days.slice(0, 7).map((day) => `<th scope="col" class="type-meta px-2 py-1 text-start text-ink2 max-tablet:px-0 max-tablet:text-center" abbr="${esc(fmt(day, { weekday: "long" }))}">${esc(capitalize(fmt(day, { weekday: "short" }).replace(".", "")))}</th>`).join("")}</tr></thead>
        <tbody>${weeks.map((week) => `<tr class="max-tablet:h-auto!" style="height:${row}px">${monthWeek(week, events, tasks).map((slots, index) => cell(week[index], slots)).join("")}</tr>`).join("")}</tbody>
      </table>`;
  }

