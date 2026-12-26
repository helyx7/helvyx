  // ---------- Command palette (Ctrl+K, "/") and shortcuts ----------
  const PALETTE_VIEWS = [
    ["today", t("Aujourd’hui")], ["tasks", t("Tâches")], ["calendar", t("Agenda")],
    ["inbox", t("Boîte de réception")], ["documents", t("Documents")], ["notes", t("Notes")], ["stats", t("Statistiques")], ["trash", t("Corbeille")], ["settings", t("Réglages")],
  ];

  function typingTarget(target) {
    // A checkbox or a radio button takes no letters: the shortcuts stay alive on it.
    return target && (target.isContentEditable || target.matches?.("input:not([type=checkbox], [type=radio]), textarea, select"));
  }

  const PALETTE_RECENT_KEY = "helvyx-palette-recent";
  const GO_KEYS = { j: "today", t: "tasks", a: "calendar", b: "inbox", d: "documents", n: "notes", s: "stats", c: "trash", r: "settings" };
  const GO_LABELS = [["j", t("Aujourd’hui")], ["t", t("Tâches")], ["a", t("Agenda")], ["b", t("Boîte de réception")], ["d", t("Documents")], ["n", t("Notes")], ["s", t("Statistiques")], ["c", t("Corbeille")], ["r", t("Réglages")]];
  let chordDeadline = 0; // "g" was pressed: the next key picks a page within 1.5 s

  const PALETTE_FILTERS = [["all", t("Tout")], ["tasks", t("Tâches")], ["notes", t("Notes & Docs")], ["events", t("Agenda")], ["inbox", t("Boîte de réception")], ["views", t("Pages & Actions")]];
  // What each filter asks of GET /api/search: notes and documents are two kinds there.
  const PALETTE_SEARCHES = { all: ["all"], tasks: ["tasks"], notes: ["notes", "documents"], events: ["events"], inbox: ["inbox"], views: [] };
  const SEARCH_FAILED = t("La recherche n’a pas abouti : seuls les titres déjà chargés sont lus.");
  const HIT_GROUPS = { task: t("Tâches"), note: t("Notes"), document: t("Documents"), event: t("Agenda"), inbox: t("Boîte de réception") };
  // What each kind of result opens. A record is also what "Récents" stores.
  const PALETTE_KINDS = {
    view: { hint: t("Aller à"), icon: (record) => record.view, open: (record) => navigate(record.view) },
    task: { hint: t("Tâche"), icon: () => "tasks", open: (record) => openTaskDetail(record.id) },
    note: { hint: t("Note"), icon: () => "notes", open: (record) => openKnowledge("note", record.id) },
    doc: { hint: t("Document"), icon: () => "documents", open: (record) => openKnowledge("doc", record.id) },
    inbox: { hint: t("Boîte"), icon: () => "inbox", open: (record) => openItem(record.id) },
    event: {
      hint: t("Événement"), icon: () => "calendar",
      // The week of its next occurrence: the search only knows the start of a series.
      open: async (record) => {
        let { start } = record;
        if (start && new Date(start).getTime() < Date.now()) {
          const listed = await api(`/api/events?q=${encodeURIComponent(record.label)}`).catch(() => []);
          const next = paletteEvents(listed.filter((event) => event.id === record.id))[0];
          if (next) start = occStart(next);
        }
        if (start && Number.isFinite(new Date(start).getTime())) state.agendaDay = startOfLocalDay(new Date(start)).toISOString();
        await navigate("calendar");
        openEventDialog(record.id);
      },
    },
  };

  // Recents: the last five places or items opened from the palette, kept on this device.
  const recordKey = (record) => `${record.kind}:${record.view ?? record.id}`;
  function readRecent() {
    try { return JSON.parse(localStorage.getItem(PALETTE_RECENT_KEY) || "[]").slice(0, 5); } catch { return []; }
  }
  function rememberRecent(record) {
    const next = [record, ...readRecent().filter((item) => recordKey(item) !== recordKey(record))].slice(0, 5);
    try { localStorage.setItem(PALETTE_RECENT_KEY, JSON.stringify(next)); } catch { /* private mode: recents are optional */ }
  }
  // A record keeps the exact file name: only what is shown is cleaned, so recents saved before are clean too.
  const recordItem = (group, record, extra) => ({ group, label: record.kind === "doc" ? docTitle(record.label) : record.label, tip: record.kind === "doc" ? record.label : "", hint: record.kind === "doc" ? docKindLabel({ title: record.label }) : PALETTE_KINDS[record.kind].hint, icon: PALETTE_KINDS[record.kind].icon(record), record, run: () => PALETTE_KINDS[record.kind].open(record), ...extra });

  // One row per event: its next occurrence, or the last one when all are past.
  function paletteEvents(list) {
    const now = Date.now();
    const byId = new Map();
    [...visibleEvents(list)].filter((event) => !event.hidden && !event.archived)
      .sort((a, b) => new Date(occStart(a)) - new Date(occStart(b)))
      .forEach((event) => {
        const kept = byId.get(event.id);
        if (!kept || new Date(occStart(kept)).getTime() < now) byId.set(event.id, event);
      });
    const isPast = (event) => new Date(event.occurrence_end || event.end_at || occStart(event)).getTime() < now;
    return [...byId.values()].sort((a, b) => Number(isPast(a)) - Number(isPast(b)) || (isPast(a) ? -1 : 1) * (new Date(occStart(a)) - new Date(occStart(b))));
  }

  // The titles this page already holds, in the shape of the server's results: shown while it answers, or when it cannot.
  function heldHits(filter, matches) {
    const limit = filter === "all" ? 5 : 30;
    const take = (name, build) => (filter === name || filter === "all" ? build().slice(0, limit) : []);
    return [
      ...take("tasks", () => (state.allTasks || []).filter((task) => task.status !== "dismissed" && matches(task.title, task.category, ...taskTags(task)))
        .sort((a, b) => Number(a.status === "done") - Number(b.status === "done")).map((task) => ({ kind: "task", id: task.id, title: task.title, due_at: task.due_at }))),
      ...take("notes", () => notesUI.notes.filter((note) => matches(note.title, note.category, ...noteTags(note))).map((note) => ({ kind: "note", id: note.id, title: note.title }))),
      ...take("notes", () => state.documents.filter((doc) => matches(doc.title, docTitle(doc.title), docCategory(doc))).map((doc) => ({ kind: "document", id: doc.id, title: doc.title }))),
      ...take("events", () => paletteEvents(state.events.filter((event) => matches(event.title, event.category, event.location))).map((event) => ({ kind: "event", id: event.id, title: event.title, start_at: occStart(event), all_day: event.all_day }))),
      ...take("inbox", () => inbox.items.filter((item) => matches(item.title, item.category)).map((item) => ({ kind: "inbox", id: item.id, title: item.title }))),
    ];
  }

  function hitItem(hit, query) {
    const record = { kind: hit.kind === "document" ? "doc" : hit.kind, id: hit.id, label: hit.title || t("Sans titre") };
    const extra = { snippet: passageOf(hit.snippet, query) };
    if (hit.kind === "task") {
      const task = (state.allTasks || []).find((entry) => entry.id === hit.id) || { ...hit, due_all_day: true }; // the search gives neither the status nor if there is an hour
      extra.hint = `${task.status === "done" ? t("Terminée") : task.status === "late" ? t("En retard") : t("Tâche")}${task.due_at ? ` · ${dueLabel(task, { weekday: "short" })}` : ""}`;
      extra.icon = task.status === "done" ? "check" : "tasks";
    } else if (hit.kind === "document") {
      extra.hint = docKindLabel(state.documents.find((doc) => doc.id === hit.id) || { title: hit.title });
    } else if (hit.kind === "event") {
      const event = paletteEvents(state.events.filter((entry) => entry.id === hit.id))[0] || hit;
      record.start = event === hit ? hit.start_at : occStart(event);
      extra.hint = formatDate(record.start, { weekday: "short", dateOnly: event === hit || Boolean(event.all_day) });
    }
    return recordItem(HIT_GROUPS[hit.kind], record, extra);
  }

  function openPalette() {
    const previous = document.getElementById("palette");
    if (previous?.open) return;
    previous?.remove(); // still playing its exit motion
    const dialog = document.createElement("dialog");
    dialog.id = "palette";
    dialog.className = "palette";
    dialog.setAttribute("aria-label", t("Commandes et recherche"));
    dialog.innerHTML = `<div class="palette-panel">
      <div class="palette-search">${icons.search}
        <input type="text" role="combobox" aria-label="${t("Rechercher")}" aria-expanded="true" aria-controls="paletteList" aria-autocomplete="list" placeholder="${t("Rechercher une tâche, une note, un événement, une page…")}" autocomplete="off" enterkeyhint="go">
        <button class="palette-clear" type="button" aria-label="${t("Effacer")}" hidden>${icons.close}</button></div>
      <div class="palette-filters" role="tablist" aria-label="${t("Filtrer la recherche")}">${PALETTE_FILTERS.map(([key, label]) => `<button type="button" role="tab" aria-controls="paletteList" aria-selected="${key === "all"}" tabindex="${key === "all" ? 0 : -1}" data-palette-filter="${key}">${esc(label)}</button>`).join("")}</div>
      <p class="visually-hidden" id="paletteCount" role="status" aria-live="polite"></p>
      <ul class="palette-list" id="paletteList" role="listbox" aria-label="${t("Résultats")}"></ul>
      <p class="palette-hint"><kbd>↑</kbd><kbd>↓</kbd> ${t("choisir ·")} <kbd>${t("Entrée")}</kbd> ${t("ouvrir ·")} <kbd>${t("Échap")}</kbd> ${t("fermer ·")} <kbd>?</kbd> ${t("raccourcis")}</p>
    </div>`;
    document.body.appendChild(dialog);
    const input = dialog.querySelector("input");
    const list = dialog.querySelector("#paletteList");
    const clear = dialog.querySelector(".palette-clear");
    const filters = dialog.querySelector(".palette-filters");
    const count = dialog.querySelector("#paletteCount");
    let filter = "all";
    let items = [];
    let index = 0;
    let hits = null; // the last answer of the server; null: none, the titles in memory are shown
    let approximate = false;
    let loading = false;
    let failed = false;
    let timer = null;
    let request = null;
    const run = (item) => {
      if (item.record) rememberRecent(item.record);
      dialog.close();
      item.run();
    };
    const render = () => {
      const typed = input.value.trim();
      const query = fold(typed);
      clear.hidden = !input.value;
      const shows = (name) => filter === name || filter === "all";
      const matches = (...parts) => fold(parts.filter(Boolean).join(" ")).includes(query);
      // With nothing typed, "Tout" stays on recents, pages and actions; a chosen filter lists its items.
      const recents = !query && filter === "all" ? readRecent().map((record) => recordItem(t("Récents"), record)) : [];
      // While the server answers, its last results that still fit stay in place.
      const kept = loading ? (hits || []).filter((hit) => matches(hit.title, hit.snippet)) : hits;
      const shown = !query && filter === "all" ? [] : kept?.length || (kept && !loading) ? kept : heldHits(filter, matches);
      // One group per kind, the kind of the best result first.
      const found = [...new Set(shown.map((hit) => hit.kind))].filter((kind) => HIT_GROUPS[kind])
        .flatMap((kind) => shown.filter((hit) => hit.kind === kind).map((hit) => hitItem(hit, typed)));
      const views = !shows("views") ? [] : PALETTE_VIEWS.filter(([, label]) => matches(label))
        .map(([view, label]) => recordItem(t("Aller à"), { kind: "view", view, label }));
      const newTask = { group: t("Actions"), label: typed ? t("Nouvelle tâche : « {0} »", [typed]) : t("Nouvelle tâche"), hint: "Action", icon: "add", run: () => openTaskComposer({ title: typed }) };
      const otherActions = [
        { group: t("Actions"), label: t("Nouvelle note"), hint: "Action", icon: "notes", run: async () => { await navigate("notes"); document.getElementById("noteNew")?.click(); } },
        { group: t("Actions"), label: t("Nouvel événement"), hint: "Action", icon: "calendar", run: async () => { await navigate("calendar"); openEventDialog(); } },
        { group: t("Actions"), label: t("Guide d’installation"), hint: "Action", icon: "settings", run: () => openInstallerWizard() },
        { group: t("Actions"), label: t("Clore la journée"), hint: "Action", icon: "check", run: () => openShutdown() },
        { group: t("Actions"), label: t("Synchroniser maintenant"), hint: "Action", icon: "sync", run: () => syncAll() },
      ].filter((action) => matches(action.label));
      // Typed text can always become a task, but after the actions it names ("synchro" + Entrée synchronises).
      const actions = !shows("views") ? [] : query ? [...otherActions, newTask] : [newTask, ...otherActions];
      items = [...recents, ...found, ...views, ...actions];
      index = Math.min(index, Math.max(items.length - 1, 0));
      const line = (tag, className, text) => {
        const node = document.createElement(tag);
        node.className = className;
        node.textContent = text; // titles and snippets are never read as HTML
        return node;
      };
      const quiet = (className, text) => { const node = line("li", className, text); node.setAttribute("role", "presentation"); return node; };
      const rows = [];
      if (query && failed) rows.push(quiet("palette-note", SEARCH_FAILED));
      if (!loading && approximate && found.length) {
        const note = quiet("palette-note", "");
        note.append(line("span", "badge", t("Approximatif")));
        rows.push(note);
      }
      items.forEach((item, i) => {
        if (item.group !== items[i - 1]?.group) rows.push(quiet("palette-group", item.group));
        const row = document.createElement("li");
        row.id = `palette-${i}`;
        row.dataset.index = i;
        row.setAttribute("role", "option");
        row.setAttribute("aria-selected", String(i === index));
        row.innerHTML = icons[item.icon] || "";
        const label = line("span", "palette-label", item.label);
        if (item.tip) label.title = item.tip;
        row.append(label, line("span", "palette-kind", item.hint));
        if (item.snippet) row.append(line("span", "palette-snippet", item.snippet));
        rows.push(row);
      });
      if (!items.length) {
        const empty = line("li", "palette-empty", loading ? t("Recherche…") : !query ? t("Tape un mot pour chercher.") : t("Aucun résultat."));
        empty.setAttribute("role", "option");
        empty.setAttribute("aria-disabled", "true");
        rows.push(empty);
      }
      list.replaceChildren(...rows);
      if (!query || filter === "views") count.textContent = "";
      else if (!loading) count.textContent = [failed && SEARCH_FAILED, resultCount(found.length), approximate && found.length && t("Approximatif")].filter(Boolean).join(" · ");
      input.setAttribute("aria-activedescendant", items.length ? `palette-${index}` : "");
      list.querySelector('[aria-selected="true"]')?.scrollIntoView({ block: "nearest" });
    };
    // An answer that arrives late must not move the row the user has already reached with the arrows.
    const renderKeepingRow = () => {
      const chosen = index ? items[index] : null;
      render();
      const at = chosen ? items.findIndex((item) => item.group === chosen.group && item.label === chosen.label && item.record?.id === chosen.record?.id) : -1;
      if (at >= 0 && at !== index) { index = at; render(); }
    };
    const cancel = () => { clearTimeout(timer); request?.abort(); };
    // Asks the server for what is typed. The request before is dropped, so an old answer never replaces a newer one.
    const search = (delay = 0) => {
      cancel();
      const query = input.value.trim();
      const kinds = PALETTE_SEARCHES[filter];
      index = 0;
      failed = false;
      loading = Boolean(query && kinds.length);
      if (!loading) { hits = null; approximate = false; }
      render();
      if (!loading) return;
      timer = setTimeout(async () => {
        const mine = request = new AbortController();
        try {
          const answers = await Promise.all(kinds.map((kind) => api(`/api/search?${new URLSearchParams({ q: query, kind, limit: 20 })}`, { signal: mine.signal })));
          if (mine.signal.aborted) return;
          hits = answers.flatMap((answer) => answer.results);
          if (answers.length > 1) hits = hits.sort((a, b) => b.rank - a.rank || b.id - a.id).slice(0, 20); // two kinds, one order
          approximate = answers.some((answer) => answer.approximate === true);
        } catch {
          if (mine.signal.aborted) return;
          hits = null;
          approximate = false;
          failed = true;
        }
        loading = false;
        renderKeepingRow();
      }, delay);
    };
    input.addEventListener("input", () => search(180));
    clear.addEventListener("click", () => { input.value = ""; search(); input.focus(); });
    filters.addEventListener("mousedown", (event) => event.preventDefault()); // focus stays in the field: the arrows keep working
    const tabs = [...filters.querySelectorAll("[data-palette-filter]")];
    const pickTab = (tab) => {
      filter = tab.dataset.paletteFilter;
      tabs.forEach((button) => { button.setAttribute("aria-selected", String(button === tab)); button.tabIndex = button === tab ? 0 : -1; });
      tab.scrollIntoView({ block: "nearest", inline: "nearest" });
      hits = null;
      search();
    };
    filters.addEventListener("click", (event) => {
      const tab = event.target.closest("[data-palette-filter]");
      if (!tab) return;
      pickTab(tab);
      if (document.activeElement === tab) input.focus(); // chosen with the keyboard
    });
    filters.addEventListener("keydown", (event) => {
      if (event.altKey || event.ctrlKey || event.metaKey || event.shiftKey) return; // Alt+Left is « Retour »
      const at = tabs.indexOf(event.target);
      const next = { ArrowLeft: at - 1, ArrowRight: at + 1, Home: 0, End: -1 }[event.key];
      if (at < 0 || next === undefined) return;
      event.preventDefault();
      const tab = tabs.at(next % tabs.length);
      tab.focus();
      pickTab(tab);
    });
    input.addEventListener("keydown", (event) => {
      if (event.key === "ArrowDown") { event.preventDefault(); index = (index + 1) % Math.max(items.length, 1); render(); }
      else if (event.key === "ArrowUp") { event.preventDefault(); index = (index - 1 + items.length) % Math.max(items.length, 1); render(); }
      else if (event.key === "Enter" && items[index]) { event.preventDefault(); run(items[index]); }
    });
    list.addEventListener("click", (event) => {
      const option = event.target.closest("[data-index]");
      if (option) run(items[Number(option.dataset.index)]);
    });
    dialog.addEventListener("click", (event) => { if (event.target === dialog) dialog.close(); });
    dialog.addEventListener("close", cancel);
    removeDialogOnClose(dialog);
    render();
    dialog.showModal();
    input.focus();
  }

  // "?" opens this sheet; the same keys are listed for the user, so keep them in sync with bindShortcuts.
  function showShortcuts() {
    if (document.querySelector("dialog.shortcut-sheet[open]")) return;
    const dialog = document.createElement("dialog");
    dialog.className = "shortcut-sheet";
    dialog.setAttribute("aria-labelledby", "shortcutTitle");
    dialog.innerHTML = `<div class="dialog-panel">
      <header class="dialog-head"><div><h2 id="shortcutTitle">${t("Raccourcis clavier")}</h2><p>${t("Valables partout, sauf quand tu écris dans un champ.")}</p></div><button class="btn btn-icon btn-quiet" type="button" data-close aria-label="${t("Fermer")}">${icons.close}<span>${t("Fermer")}</span></button></header>
      <div class="dialog-body shortcut-body">
        <section class="shortcut-group"><h3>${t("Partout")}</h3>
          <dl class="shortcut-list">
            <div><dt><kbd>Ctrl</kbd> <kbd>K</kbd></dt><dd>${t("Rechercher ou aller à une page")}</dd></div>
            <div><dt><kbd>/</kbd></dt><dd>${t("Rechercher")}</dd></div>
            <div><dt><kbd>n</kbd></dt><dd>${t("Nouvelle tâche")}</dd></div>
            <div><dt><kbd>Ctrl</kbd> <kbd>R</kbd> ${t("ou")} <kbd>F5</kbd></dt><dd>${t("Synchroniser les sources")}</dd></div>
            <div><dt><kbd>?</kbd></dt><dd>${t("Afficher cette aide")}</dd></div>
            <div><dt><kbd>${t("Échap")}</kbd></dt><dd>${t("Fermer la fenêtre en cours")}</dd></div>
          </dl>
        </section>
        <section class="shortcut-group"><h3>${t("Aller à une page")}</h3>
          <p class="shortcut-hint">${t("Tape")} <kbd>g</kbd>${t(", puis une lettre dans la seconde qui suit.")}</p>
          <dl class="shortcut-list">
            ${GO_LABELS.map(([key, label]) => `<div><dt><kbd>g</kbd> <kbd>${key}</kbd></dt><dd>${esc(label)}</dd></div>`).join("")}
          </dl>
        </section>
      </div>
    </div>`;
    document.body.appendChild(dialog);
    dialog.addEventListener("click", (event) => { if (event.target === dialog) dialog.close(); });
    dialog.querySelector("[data-close]").addEventListener("click", () => dialog.close());
    removeDialogOnClose(dialog);
    dialog.showModal();
    dialog.querySelector("[data-close]").focus();
  }

