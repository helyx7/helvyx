  // Statistiques: numbers computed by GET /api/stats. Charts are inline SVG (no library, no inline styles).
  // A series without any value shows a calm empty state instead of an empty chart.
  function statDay(iso) {
    const [, month = "", day = ""] = String(iso).split("-");
    return `${day}/${month}`;
  }

  function statNumber(value, digits = 0) {
    return Number(value || 0).toLocaleString(lang() === "en" ? "en-US" : "fr-FR", { minimumFractionDigits: 0, maximumFractionDigits: digits });
  }

  // bars: [{ label, title, value, current }]. Same ink bars as the seven days: the current one solid, the others
  // engraved, no figure on an empty one. Returns "" when every value is zero. `chart` is its data-chart name.
  function statBarChart(bars, { chart, name, unit = "", digits = 0 }) {
    const max = Math.max(0, ...bars.map((bar) => Number(bar.value) || 0));
    if (max <= 0) return "";
    const shown = (bar) => `${statNumber(bar.value, digits)}${unit}`;
    const summary = bars.map((bar) => `${bar.title} ${shown(bar)}`).join(", ");
    return `<div class="ink-days is-chart" data-chart="${chart}" role="img" aria-label="${esc(`${name} : ${summary}`)}">${bars.map((bar) => {
      const value = Number(bar.value) || 0;
      const ink = value ? `<b>${esc(shown(bar))}</b><i class="${bar.current ? "done" : "plan"}" style="height:${Math.max(2, (value / max) * 96).toFixed(1)}px"></i>` : "";
      return `<div class="ink-day ${bar.current ? "is-today" : ""}" title="${esc(`${bar.title} : ${shown(bar)}`)}"><span class="ink-bar">${ink}</span><span class="ink-name">${esc(bar.label)}</span></div>`;
    }).join("")}</div>`;
  }

  // A thin horizontal meter; `share` is 0 to 1 of the longest row.
  function statMeter(share) {
    const pct = Math.max(0, Math.min(100, share * 100));
    return `<svg class="meter" viewBox="0 0 100 8" preserveAspectRatio="none" aria-hidden="true"><rect class="meter-track" x="0" y="0" width="100" height="8"/><rect class="meter-fill" x="0" y="0" width="${pct.toFixed(2)}" height="8"/></svg>`;
  }

  function statPanel(title, body, count = "", countHint = "") {
    return `<section class="panel stats-panel">
      <header class="panel-header"><div><h2 class="panel-title">${title}</h2></div>${count !== "" ? `<span class="panel-count">${esc(String(count))}${countHint ? `<span class="sr-only"> ${countHint}</span>` : ""}</span>` : ""}</header>
      ${body}
    </section>`;
  }

  function statEmpty(title, text) {
    return `<div class="empty-state"><strong>${title}</strong><p>${text}</p></div>`;
  }

  function statDelay(days) {
    if (days === null || days === undefined) return "—";
    if (Math.abs(days) < 0.05) return t("À temps");
    return `${days > 0 ? "+" : ""}${t("{0} j", [statNumber(days, 1)])}`;
  }

  function statTasksPanel(tasks) {
    const weeks = tasks.done_per_week || [];
    const done = weeks.reduce((sum, week) => sum + (Number(week.count) || 0), 0);
    const bars = weeks.map((week, index) => ({
      label: statDay(week.week_start),
      title: t("Semaine du {0}", [statDay(week.week_start)]),
      value: week.count,
      current: index === weeks.length - 1,
    }));
    const chart = statBarChart(bars, { chart: "tasks", name: t("Tâches terminées par semaine") });
    const delay = tasks.avg_done_delay_days;
    const delayText = tasks.done_delay_sample
      ? `${delay > 0.05 ? t("En moyenne, tu termines {0} j après l’échéance", [statNumber(delay, 1)]) : delay < -0.05 ? t("En moyenne, tu termines {0} j avant l’échéance", [statNumber(-delay, 1)]) : t("Tu termines tes tâches le jour de l’échéance")} ${t("(90 derniers jours, {0}).", [plural(tasks.done_delay_sample, "tâche")])}`
      : t("Délai moyen : pas encore de tâche terminée avec une échéance.");
    const categories = tasks.by_category || [];
    const categoryList = categories.length
      ? `<h3 class="stats-subtitle">${t("Par catégorie")}</h3><ul class="stats-list">${categories.map((c) => `<li><span class="stats-name">${esc(categoryName(c.category))}</span><span class="stats-figures">${t("{0} ouverte{1} · {2} terminée{3}", [statNumber(c.open), c.open > 1 ? "s" : "", statNumber(c.done), c.done > 1 ? "s" : ""])}</span></li>`).join("")}</ul>`
      : statEmpty(t("Pas encore de tâches classées."), t("Ajoute une catégorie à une tâche pour la voir ici."));
    return statPanel(
      t("Tâches"),
      `${chart || statEmpty(t("Aucune tâche terminée sur 8 semaines."), t("Les tâches que tu termines apparaissent ici, semaine par semaine."))}
       <p class="stats-note">${delayText}</p>
       ${categoryList}`,
      done,
      t("8 dernières semaines"),
    );
  }

  function statCoursesPanel(courses) {
    const weeks = courses.weeks || [];
    const current = Math.floor(weeks.length / 2); // the server returns 4 weeks back, this one, 4 forward
    const total = weeks.reduce((sum, week) => sum + (Number(week.hours) || 0), 0);
    const chart = statBarChart(weeks.map((week, index) => ({
      label: statDay(week.week_start),
      title: t("Semaine du {0}", [statDay(week.week_start)]),
      value: week.hours,
      current: index === current,
    })), { chart: "courses", name: t("Heures planifiées par semaine"), unit: " h", digits: 1 });
    const modules = courses.modules || [];
    const max = Math.max(0, ...modules.map((m) => Number(m.hours) || 0));
    const moduleList = modules.length
      ? `<h3 class="stats-subtitle">${t("Par module")}</h3><ul class="stats-list">${modules.map((m) => `<li class="stats-meter"><div class="stats-meter-head"><span class="stats-name">${esc(m.module)}</span><span class="stats-figures">${statNumber(m.hours, 1)} h</span></div>${statMeter(max ? m.hours / max : 0)}</li>`).join("")}</ul>`
      : statEmpty(t("Rien de planifié sur ces 9 semaines."), t("Les événements avec une heure de début et de fin sont comptés. Les journées entières ne le sont pas."));
    const unparsed = Number(courses.unparsed_series) || 0;
    const unparsedNote = unparsed > 0
      ? `<p class="stats-note">${t("{0} série{1} d’événements n’a pas pu être lue (règle de répétition inconnue) : {2} une seule fois.", [unparsed, unparsed > 1 ? "s" : "", unparsed > 1 ? t("elles comptent") : t("elle compte")])}</p>`
      : "";
    return statPanel(
      t("Temps planifié"),
      `${chart || statEmpty(t("Aucune heure planifiée sur cette période."), t("Ajoute ou synchronise ton agenda pour voir la charge ici."))}
       ${moduleList}${unparsedNote}`,
      total ? `${statNumber(total, 1)} h` : "",
    );
  }

  function statImportsPanel(imports) {
    const days = imports.days || [];
    const imported = days.reduce((sum, day) => sum + (Number(day.count) || 0), 0);
    const chart = statBarChart(days.map((day, index) => ({
      label: String(day.day).split("-")[2] || "",
      title: statDay(day.day),
      value: day.count,
      current: index === days.length - 1,
    })), { chart: "imports", name: t("Éléments importés par jour") });
    const sources = imports.by_source || [];
    const sourceList = sources.length
      ? `<h3 class="stats-subtitle">${t("Par source")}</h3><ul class="stats-list">${sources.map((s) => `<li><span class="stats-name">${esc(s.source)}</span><span class="stats-figures">${statNumber(s.count)}</span></li>`).join("")}</ul>`
      : "";
    const errors = imports.errors || [];
    const errorBlock = errors.length
      ? `<h3 class="stats-subtitle">${t("Erreurs de synchro")}</h3><div class="stats-errors">${errors.map((e) => `<article class="stats-error"><strong>${esc(e.source)}</strong><time datetime="${esc(e.started_at)}">${esc(formatDate(e.started_at))}</time><div class="stats-error-text">${e.friendly ? `<strong class="stats-error-what">${esc(e.friendly.message)}</strong> ${esc(e.friendly.action)}<details class="error-detail"><summary>${t("Détail technique")}</summary><code>${esc(e.friendly.detail || e.error)}</code></details>` : esc(e.error || t("Erreur sans détail."))}</div></article>`).join("")}</div>`
      : `<p class="stats-ok">${t("Aucune erreur de synchro sur 14 jours.")}</p>`;
    return statPanel(
      t("Imports"),
      `${chart || statEmpty(t("Aucun élément importé sur 14 jours."), t("Les nouveaux éléments de tes sources apparaissent ici après une synchro."))}
       ${sourceList}
       ${errorBlock}`,
      imported ? plural(imported, "élément") : "",
    );
  }

  function statLibraryPanel(library) {
    const tiles = [
      [t("Documents"), library.documents, library.documents_added],
      [t("Notes"), library.notes, library.notes_added],
    ];
    const body = `<div class="stats-tiles">${tiles.map(([name, total, added]) => `<div class="stats-tile"><span class="stats-name">${esc(name)}</span><strong class="stat-value">${statNumber(total)}</strong><span class="stats-figures">${t("+{0} sur {1} jours", [statNumber(added), library.added_days])}</span></div>`).join("")}</div>`;
    return statPanel(t("Bibliothèque"), body);
  }

  // The server names the group without a category in French.
  const categoryName = (name) => (name === "Sans catégorie" ? t("Sans catégorie") : name);

  async function viewStats(seq = state.refreshSeq) {
    const page = document.getElementById("pageView");
    showSkeleton(page, t("Chargement des statistiques"), "cards");
    const stats = await api("/api/stats");
    if (seq !== state.refreshSeq) return; // a newer refresh owns the page
    const totals = stats.tasks;
    page.innerHTML = `${pageHeader(t("Statistiques"), "")}
      ${statsBand(stats)}
      <div class="stats-grid stats-page">
        ${dailyChartPanel(stats.days || [])}
        ${heatmapPanel(stats.heatmap || [])}
        ${categoryBarsPanel(totals.by_category || [])}
        ${statTasksPanel(totals)}
        ${statCoursesPanel(stats.courses)}
        ${statImportsPanel(stats.imports)}
        ${statLibraryPanel(stats.library)}
      </div>`;
  }

  // The key figures, once: the last 14 days, then the tasks as they are now. Red only when something is overdue.
  function statsBand(stats) {
    const w = stats.window || {};
    const totals = stats.tasks;
    const pct = w.with_due ? Math.round((w.on_time / w.with_due) * 100) : null;
    const streak = stats.streak || {};
    const since = streak.since ? dateText(new Date(`${streak.since}T12:00:00`), { day: "numeric", month: "short" }) : null;
    const cell = (label, hint, value, unit = "", cls = "") => `<div class="band-cell ${cls}"><strong>${label}</strong><span class="band-value">${esc(value)}${unit ? ` <small>${unit}</small>` : ""}</span><span class="band-hint">${hint}</span></div>`;
    return `<section class="stats-band" aria-label="${t("Chiffres clés")}">
      <div class="band-part" role="group" aria-label="${t("Chiffres clés de la période")}">
        ${cell(t("Faites"), t("tâches sur {0} jours", [(stats.days || []).length || 14]), statNumber(w.done))}
        ${cell(t("À temps"), t("{0} sur {1} avant l’échéance", [Number(w.on_time) || 0, Number(w.with_due) || 0]), pct === null ? "—" : String(pct), pct === null ? "" : "%")}
        ${cell(t("Série"), streak.days ? t("depuis le {0}", [since]) : t("aucune série en cours"), statNumber(streak.days), plural(streak.days, "jour").replace(/^\d+ /, ""))}
      </div>
      <div class="band-part" role="group" aria-label="${t("Tâches")}">
        ${cell(t("En retard"), t("Échéance dépassée"), statNumber(totals.overdue), "", totals.overdue ? "is-late" : "")}
        ${cell(t("Ouvertes"), t("À faire"), statNumber(totals.open))}
        ${cell(t("Délai moyen"), t("Par rapport à l’échéance"), statDelay(totals.avg_done_delay_days))}
      </div>
    </section>`;
  }

  // The lead chart: 14 days on a counted axis. The totals under it say in words what the textures show.
  function dailyChartPanel(days) {
    if (!days.length) return "";
    const rows = days.map((day) => {
      const done = Number(day.done) || 0;
      const late = Number(day.late) || 0;
      return { day: day.day, done, late, plan: Math.max((Number(day.planned) || 0) - done - late, 0) };
    });
    const sum = (part) => rows.reduce((total, row) => total + row[part], 0);
    const parts = [["done", t("faites")], ["plan", t("prévues")], ["late", t("en retard")]].map(([part, label]) => [part, label, sum(part)]);
    return `<section class="panel stats-panel stats-lead" aria-labelledby="dailyHeading">
      <header class="panel-header"><h2 class="panel-title" id="dailyHeading">${t("Tâches faites par jour")}</h2></header>
      ${parts.some(([, , total]) => total) ? `${leadChart(rows)}
      <p class="ink-key">${parts.map(([part, label, total]) => `<span><i class="${part}" aria-hidden="true"></i>${label} <b>${statNumber(total)}</b></span>`).join("")}</p>` : leadEmpty()}
    </section>`;
  }

  function leadChart(rows) {
    const today = isoDay(new Date());
    const step = Math.ceil(Math.max(4, ...rows.map((row) => row.done + row.late + row.plan)) / 4);
    const share = (count) => `${(count / (step * 4)) * 100}%`;
    const part = (name, count) => (count ? `<i class="${name}" style="height:${share(count)}"></i>` : "");
    return `<p class="sr-only">${t("Le nombre au-dessus de chaque barre compte les tâches faites.")}</p>
      <div class="ink-days is-lead" data-chart="days" role="group" aria-labelledby="dailyHeading">
        <div class="lead-axis" aria-hidden="true">${[0, 1, 2, 3, 4].map((n) => `<span style="bottom:${share(n * step)}">${n * step}</span>`).join("")}</div>
        ${rows.map((row) => {
          const date = new Date(`${row.day}T12:00:00`);
          const text = esc(t("{0} : {1}, {2}, {3} en retard", [capitalize(formatDay(date)), plural(row.done, "faite"), plural(row.plan, "prévue"), row.late]));
          return `<div class="ink-day ${row.day === today ? "is-today" : ""}" role="img" aria-label="${text}" title="${text}"><span class="ink-bar">${row.done ? `<b>${row.done}</b>` : ""}${part("late", row.late)}${part("plan", row.plan)}${part("done", row.done)}</span><span class="ink-name">${dateText(date, { weekday: "narrow" })}<br>${date.getDate()}</span></div>`;
        }).join("")}
      </div>`;
  }

  // The only picture of the page.
  function leadEmpty() {
    return `<div class="empty-state">${vignette("chart", {})}<strong>${t("Rien à afficher pour l’instant.")}</strong><p>${t("Calculées toutes seules à partir de tes tâches, agendas, imports et documents. Rien à saisir.")}</p>
      <button class="btn empty-action" type="button" onclick="HelvyxUI.openTaskComposer()">${icons.add}<span>${t("Nouvelle tâche")}</span></button></div>`;
  }

  // 12 weeks, one square per day, Monday on top. Five levels from the busiest day; every square has a label.
  function heatmapPanel(cells) {
    if (!cells.length) return "";
    const max = Math.max(1, ...cells.map((c) => Number(c.count) || 0));
    // Absolute levels: 0, 1, 2, 3, and 4 or more, matching the legend.
    const level = (n) => Math.max(0, Math.min(4, n));
    const first = new Date(`${cells[0].day}T12:00:00`);
    const pad = (first.getDay() + 6) % 7;
    const squares = [
      ...Array(pad).fill('<span class="hm-cell is-pad" aria-hidden="true"></span>'),
      ...cells.map((c) => {
        const d = new Date(`${c.day}T12:00:00`);
        const label = `${dateText(d, { weekday: "long", day: "numeric", month: "short" })} : ${plural(c.count, "faite")}`;
        return `<span class="hm-cell hm-${level(Number(c.count) || 0)}" tabindex="0" role="img" aria-label="${esc(label)}" title="${esc(label)}"></span>`;
      }),
    ].join("");
    return `<section class="panel stats-panel" aria-labelledby="heatmapHeading">
      <header class="panel-header"><div><h2 class="panel-title" id="heatmapHeading">${t("Régularité · 12 semaines")}</h2></div></header>
      <div class="hm-wrap">
        <div class="hm-days" aria-hidden="true">${[4, 5, 6, 7, 8, 9, 10].map((d) => `<span>${dateText(new Date(2027, 0, d), { weekday: "narrow" })}</span>`).join("")}</div>
        <div class="hm-grid" data-chart="heatmap" role="group" aria-labelledby="heatmapHeading">${squares}</div>
      </div>
      <p class="wg-legend hm-legend" role="group" aria-label="${t("Niveaux : nombre de tâches faites par jour")}">${["0", "1", "2", "3", t("4 et +")].map((label, i) => `<span class="hm-key"><i class="hm-cell hm-${i}" aria-hidden="true"></i><span class="heatmap-legend-value">${label}</span></span>`).join("")}</p>
    </section>`;
  }

  // Tasks per category as 20-segment bars, scaled to the largest category.
  function categoryBarsPanel(categories) {
    const rows = categories.map((c) => ({ ...c, total: (Number(c.open) || 0) + (Number(c.done) || 0) }));
    if (!rows.length) return "";
    const max = Math.max(1, ...rows.map((r) => r.total));
    const total = rows.reduce((sum, r) => sum + r.total, 0);
    const bars = rows.map((r) => {
      const lit = Math.round((r.total / max) * 20);
      const segs = Array.from({ length: 20 }, (_, i) => `<span class="cat-seg${i < lit ? " is-on" : ""}"></span>`).join("");
      return `<div class="cat-row"><span class="cat-name">${esc(categoryName(r.category))}</span><span class="cat-bar" aria-hidden="true">${segs}</span><span class="cat-count">${r.total}</span></div>`;
    }).join("");
    return `<section class="panel stats-panel" aria-labelledby="catHeading">
      <header class="panel-header"><div><h2 class="panel-title" id="catHeading">${t("Charge par catégorie")}</h2></div><span class="panel-count">${plural(total, "tâche")}</span></header>
      <div class="cat-list" data-chart="categories" role="group" aria-labelledby="catHeading">${bars}</div>
    </section>`;
  }

