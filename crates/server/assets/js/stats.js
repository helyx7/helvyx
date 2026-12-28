  // Statistiques: three questions, one period, answered by GET /api/stats. What each figure means: docs/domain/statistics.md.
  // `data-figure` names each figure of the API that is on the page: scripts/test-stats-ui.mjs reads them.
  const STAT_PERIODS = [["7d", t("7 jours")], ["30d", t("30 jours")], ["12w", t("12 semaines")]];
  const STAT_ROWS = 8; // rows of a list before « Autres »

  function statPeriod() {
    const saved = readPref("stats-period", "30d");
    return STAT_PERIODS.some(([key]) => key === saved) ? saved : "30d";
  }

  function statNumber(value, digits = 0) {
    return Number(value || 0).toLocaleString(lang() === "en" ? "en-US" : "fr-FR", { minimumFractionDigits: 0, maximumFractionDigits: digits });
  }
  const statHours = (value) => `${statNumber(value, 1)} h`;
  const statDate = (iso, options = { day: "numeric", month: "short" }) => dateText(new Date(`${iso}T12:00:00`), options);

  // A thin horizontal meter; `share` is 0 to 1 of the longest row. The figure is written beside it.
  function statMeter(share) {
    const pct = Math.max(0, Math.min(100, share * 100));
    return `<svg class="meter" viewBox="0 0 100 8" preserveAspectRatio="none" aria-hidden="true"><rect class="meter-track" x="0" y="0" width="100" height="8"/><rect class="meter-fill" x="0" y="0" width="${pct.toFixed(2)}" height="8"/></svg>`;
  }

  async function viewStats(seq = state.refreshSeq) {
    const page = document.getElementById("pageView");
    showSkeleton(page, t("Chargement des statistiques"), "cards");
    const stats = await api(`/api/stats?period=${statPeriod()}`);
    if (seq !== state.refreshSeq) return; // a newer refresh owns the page
    const dates = t("Du {0} au {1}", [stats.from, stats.to].map((day) => statDate(day, { day: "numeric", month: "long" })));
    const periods = `<div class="segmented stats-periods" role="group" aria-label="${t("Période")}">${STAT_PERIODS.map(([key, label]) => `<button type="button" data-period="${key}" aria-pressed="${key === stats.period}">${label}</button>`).join("")}</div>`;
    const drawn = await drawInSteps(page, `${pageHeader(t("Statistiques"), dates, periods)}<div class="stats-content"></div>`, ".stats-content", () => `<div class="stats-grid stats-questions">
        ${statPunctuality(stats)}
        ${statComing(stats.coming)}
        ${statTime(stats)}
      </div>
      ${statSources(stats.sources)}`);
    if (!drawn) return;
    drawCharts(page);
    bindDoneRead(page);
    page.querySelectorAll("[data-period]").forEach((button) => button.addEventListener("click", async () => {
      writePref("stats-period", button.dataset.period);
      await refresh();
      document.querySelector(`#pageView [data-period="${button.dataset.period}"]`)?.focus();
    }));
  }

  const statSection = (id, title, body) => `<section class="panel stats-question" id="${id}" aria-labelledby="${id}Heading"><header class="panel-header"><h2 class="panel-title" id="${id}Heading">${title}</h2></header>${body}</section>`;
  const statCell = (figure, label, value, unit, hint, cls = "") => `<div class="stats-fact ${cls}"><dt>${label}</dt><dd><span class="stats-value"><b data-figure="${figure}">${value}</b>${unit ? ` ${unit}` : ""}</span><span class="stats-hint">${hint}</span></dd></div>`;
  const statEmpty = (title, text) => `<div class="empty-state"><strong>${title}</strong><p>${text}</p></div>`;

  function statPunctuality(stats) {
    const p = stats.punctuality;
    const title = t("Est-ce que je suis à l’heure ?");
    if (!p.finished.value) {
      return statSection("statPunctuality", title, `<div class="empty-state">${EMPTY_ART}<strong>${t("Aucune tâche terminée sur cette période")}</strong><p>${t("Coche une tâche quand elle est faite : elle est comptée ici.")}</p>
        <button class="btn empty-action" type="button" onclick="HelvyxUI.openTaskComposer()">${icons.add}<span>${t("Nouvelle tâche")}</span></button></div>`);
    }
    const delay = p.average_delay_days.value;
    const dated = p.on_time.value + p.late.value;
    const timing = p.on_time_rate.value === null
      ? `<div class="stats-fact is-missing"><dt>${t("À l’heure et délai moyen")}</dt><dd><span class="stats-hint">${t("Pas assez de données : il faut {0} tâches terminées avec une échéance, tu en as {1}.", [stats.min_sample, dated])}</span></dd></div>`
      : statCell("on_time_rate", t("À l’heure"), statNumber(p.on_time_rate.value), "%", t("des tâches avec une échéance"))
        + statCell("average_delay_days", t("Délai moyen"), statNumber(Math.abs(delay), 1), t("j"), delay > 0 ? t("après l’échéance") : delay < 0 ? t("avant l’échéance") : t("le jour de l’échéance"));
    return statSection("statPunctuality", title, `<dl class="stats-facts">
        ${statCell("finished", t("Terminées"), statNumber(p.finished.value), "", t("tâches sur la période"))}
        ${timing}
        ${statCell("active_days", t("Régularité"), statNumber(p.active_days.value), plural(p.active_days.value, "jour sur {0}", "jours sur {0}").replace(/^\d+ /, "").replace("{0}", p.days.value.length), t("avec une tâche terminée"))}
      </dl>
      ${statDoneChart(p)}`);
  }

  // One bar per day; over 12 weeks, one per seven days, the last one ends today.
  function statDoneChart(p) {
    const days = p.days.value;
    const size = days.length > 30 ? 7 : 1;
    const bars = [];
    for (let i = 0; i < days.length; i += size) {
      const part = days.slice(i, i + size);
      const sum = (key) => part.reduce((total, day) => total + day[key], 0);
      bars.push({ from: part[0].day, to: part.at(-1).day, on_time: sum("on_time"), late: sum("late"), no_due: sum("no_due") });
    }
    // Two to four whole steps, the last one just above the highest bar.
    const most = Math.max(2, ...bars.map(doneTotal));
    const step = Math.ceil(most / 4);
    const ticks = [...Array(Math.ceil(most / step) + 1).keys()].map((n) => n * step);
    const share = (count) => `${(count / ticks.at(-1)) * 100}%`;
    const every = bars.length > 12 ? 7 : 1; // 30 days: one date a week
    const heading = size > 1 ? t("Tâches terminées par semaine") : t("Tâches terminées par jour");
    return `<h3 class="stats-subtitle" id="doneHeading">${heading}</h3>
      <p class="stats-note" data-bar-read aria-hidden="true"></p>
      <div class="ink-days is-lead is-done ${every > 1 ? "is-dense" : ""}" data-chart="days" role="group" aria-labelledby="doneHeading" style="touch-action:pan-y">
        <div class="lead-axis" aria-hidden="true">${ticks.map((n) => `<span style="bottom:${share(n)}">${n}</span>`).join("")}</div>
        ${bars.map((bar, i) => {
          const back = bars.length - 1 - i;
          const when = size > 1 ? t("Du {0} au {1}", [statDate(bar.from), statDate(bar.to)]) : capitalize(statDate(bar.from, { weekday: "long", day: "numeric", month: "long" }));
          const name = back % every ? "" : size > 1 || every > 1 ? statDate(bar.from, { day: "2-digit", month: "2-digit" }) : `${statDate(bar.from, { weekday: "short" }).replace(".", "")} ${Number(bar.from.slice(8))}`;
          const total = doneTotal(bar);
          const text = esc(doneText(when, bar));
          return `<div class="ink-day ${back ? "" : "is-today"} ${back % 2 ? "is-minor" : ""}" role="img" aria-label="${text}" title="${text}"><span class="ink-bar">${total && every === 1 ? `<b>${total}</b>` : ""}${doneParts(bar, share)}</span><span class="ink-name">${name}</span></div>`;
        }).join("")}
      </div>
      ${doneKey(p)}`;
  }

  // One bar in words, the last one at first. A mouse, or a finger that slides over the chart, reads the nearest one: at
  // 390 px a bar is too thin to be tapped. A screen reader has the same words on each bar.
  function bindDoneRead(page) {
    const chart = page.querySelector('[data-chart="days"]');
    if (!chart) return;
    const line = page.querySelector("[data-bar-read]");
    const bars = [...chart.querySelectorAll(".ink-day")];
    const read = (bar) => { line.textContent = bar.getAttribute("aria-label"); };
    // Room for the longest one: the chart under the finger must not move.
    read(bars.reduce((longest, bar) => (bar.getAttribute("aria-label").length > longest.getAttribute("aria-label").length ? bar : longest)));
    line.style.minHeight = `${line.offsetHeight}px`;
    const follow = (event) => {
      const [first, last] = [bars[0].getBoundingClientRect().left, bars.at(-1).getBoundingClientRect().right];
      const at = Math.floor(((event.clientX - first) / (last - first)) * bars.length);
      read(bars[Math.max(0, Math.min(bars.length - 1, at))]);
    };
    chart.addEventListener("pointerdown", follow);
    chart.addEventListener("pointermove", follow);
    read(bars.at(-1));
  }

  function statComing(coming) {
    const title = t("Qu’est-ce qui arrive ?");
    if (!coming.open.value && !coming.hours.value) return statSection("statComing", title, statEmpty(t("Rien en vue"), t("Tes tâches à faire et les heures de ton agenda apparaissent ici.")));
    const days = coming.days.value;
    const most = (key) => Math.max(...days.map((day) => day[key])) || 1;
    const [due, hours] = [most("due"), most("hours")];
    const cell = (share, text) => `<td><span class="stats-cell"><span>${text}</span>${statMeter(share)}</span></td>`;
    return statSection("statComing", title, `<dl class="stats-facts">
        ${statCell("overdue", t("En retard"), statNumber(coming.overdue.value), "", t("en ce moment, même avec un rappel reporté"), coming.overdue.value ? "is-late" : "")}
        ${statCell("open", t("À faire"), statNumber(coming.open.value), "", t("en ce moment, tous les retards compris"))}
      </dl>
      <table class="stats-days" data-chart="coming">
        <caption>${t("Les 7 prochains jours, aujourd’hui compris")}</caption>
        <thead><tr><th scope="col">${t("Jour")}</th><th scope="col">${t("Échéances")}</th><th scope="col">${t("Heures prévues")}</th></tr></thead>
        <tbody>${days.map((day, i) => `<tr><th scope="row">${i ? capitalize(statDate(day.day, { weekday: "short", day: "numeric" })) : t("Aujourd’hui")}</th>${cell(day.due / due, statNumber(day.due))}${cell(day.hours / hours, statHours(day.hours))}</tr>`).join("")}</tbody>
        <tfoot><tr><th scope="row">${t("En tout")}</th><td data-figure="due">${statNumber(coming.due.value)}</td><td data-figure="hours">${statHours(coming.hours.value)}</td></tr></tfoot>
      </table>`);
  }

  function statTime(stats) {
    const modules = statList("modules", t("Heures prévues par module"), stats.time.modules.value.map((m) => [m.name ?? t("Sans module"), m.hours]), statHours,
      t("Aucune heure dans l’agenda sur cette période. Les journées entières ne comptent pas."));
    const categories = statList("categories", t("Tâches terminées par catégorie"), stats.time.categories.value.map((c) => [c.name ?? t("Sans catégorie"), c.finished]), statNumber,
      t("Aucune tâche terminée sur cette période."));
    const unread = stats.unread_series ? `<p class="stats-note">${t("Répétitions impossibles à lire en entier : {0}. Il manque une partie de leurs heures.", [stats.unread_series])}</p>` : "";
    return statSection("statTime", t("Où passe mon temps ?"), `${modules}${unread}${categories}`);
  }

  // The largest rows, then the sum of the others, without a bar: it is not one row.
  function statList(figure, title, rows, format, empty) {
    const cut = rows.length > STAT_ROWS + 1 ? STAT_ROWS : rows.length;
    const rest = rows.slice(cut);
    const shown = rows.slice(0, cut);
    const max = Math.max(...rows.map(([, value]) => value));
    if (rest.length) shown.push([t("{0} autres", [rest.length]), rest.reduce((sum, [, value]) => sum + value, 0), "sum"]);
    return `<h3 class="stats-subtitle">${title}</h3>${rows.length ? `<ul class="stats-list" data-chart="${figure}">${shown.map(([name, value, sum]) => `<li class="stats-meter"><div class="stats-meter-head"><span class="stats-name">${esc(name)}</span><span class="stats-figures">${format(value)}</span></div>${sum ? "" : statMeter(value / max)}</li>`).join("")}</ul>` : `<p class="stats-note">${empty}</p>`}`;
  }

  // One line: the figures above are only as fresh as the sources.
  function statSources({ enabled, in_error }) {
    const text = !enabled.value ? t("Aucune source active.")
      : in_error.value ? t("Sources en erreur : {0} sur {1}. Des chiffres peuvent manquer.", [in_error.value, enabled.value])
      : t("Aucune source en erreur.");
    return `<p class="stats-sources">${in_error.value ? icons.alert : ""}<span>${text}</span><button class="btn btn-quiet" type="button" onclick="HelvyxUI.openSettings('sync')">${t("Voir dans Réglages")}</button></p>`;
  }
