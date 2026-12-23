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

  const PALETTE_FILTERS = [["all", t("Tout")], ["tasks", t("Tâches")], ["notes", t("Notes & Docs")], ["events", t("Agenda")], ["views", t("Pages & Actions")]];
  // What each kind of result opens. A record is also what "Récents" stores.
  const PALETTE_KINDS = {
    view: { hint: t("Aller à"), icon: (record) => record.view, open: (record) => navigate(record.view) },
    task: { hint: t("Tâche"), icon: () => "tasks", open: (record) => openTaskDetail(record.id) },
    note: { hint: t("Note"), icon: () => "notes", open: (record) => openKnowledge("note", record.id) },
    doc: { hint: t("Document"), icon: () => "documents", open: (record) => openKnowledge("doc", record.id) },
    event: {
      hint: t("Événement"), icon: () => "calendar",
      // The week of this occurrence: the event alone only knows the start of its series.
      open: async (record) => {
        state.agendaDay = startOfLocalDay(new Date(record.start)).toISOString();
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
      <div class="palette-filters" role="tablist" aria-label="${t("Filtrer la recherche")}">${PALETTE_FILTERS.map(([key, label]) => `<button type="button" role="tab" aria-controls="paletteList" aria-selected="${key === "all"}" data-palette-filter="${key}">${esc(label)}</button>`).join("")}</div>
      <ul class="palette-list" id="paletteList" role="listbox" aria-label="${t("Résultats")}"></ul>
      <p class="palette-hint"><kbd>↑</kbd><kbd>↓</kbd> ${t("choisir ·")} <kbd>${t("Entrée")}</kbd> ${t("ouvrir ·")} <kbd>${t("Échap")}</kbd> ${t("fermer ·")} <kbd>?</kbd> ${t("raccourcis")}</p>
    </div>`;
    document.body.appendChild(dialog);
    const input = dialog.querySelector("input");
    const list = dialog.querySelector("#paletteList");
    const clear = dialog.querySelector(".palette-clear");
    const filters = dialog.querySelector(".palette-filters");
    // What is already in memory shows at once; the fresh lists replace it when they arrive.
    const data = { tasks: state.allTasks || [], notes: notesUI.notes, docs: state.documents, events: state.events };
    let loading = 4;
    let filter = "all";
    let items = [];
    let index = 0;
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
      const limit = filter === "all" ? 5 : 30;
      const matches = (...parts) => fold(parts.filter(Boolean).join(" ")).includes(query);
      // With nothing typed, "Tout" stays on recents, pages and actions; a chosen filter lists its items.
      const pick = (name, build) => (shows(name) && (query || filter === name) ? build() : []);
      const recents = !query && filter === "all" ? readRecent().map((record) => recordItem(t("Récents"), record)) : [];
      const found = [
        ...pick("tasks", () => data.tasks.filter((task) => task.status !== "dismissed" && matches(task.title, task.category, ...taskTags(task)))
          .sort((a, b) => Number(a.status === "done") - Number(b.status === "done")).slice(0, limit)
          .map((task) => recordItem(t("Tâches"), { kind: "task", id: task.id, label: task.title }, {
            hint: `${task.status === "done" ? t("Terminée") : task.status === "late" ? t("En retard") : t("Tâche")}${task.due_at ? ` · ${dueLabel(task, { weekday: "short" })}` : ""}`,
            icon: task.status === "done" ? "check" : "tasks",
          }))),
        ...pick("notes", () => data.notes.filter((note) => matches(note.title, note.category, ...noteTags(note))).slice(0, limit)
          .map((note) => recordItem(t("Notes"), { kind: "note", id: note.id, label: note.title || t("Sans titre") }))),
        ...pick("notes", () => data.docs.filter((doc) => matches(doc.title, docTitle(doc.title), docCategory(doc))).slice(0, limit)
          .map((doc) => recordItem(t("Documents"), { kind: "doc", id: doc.id, label: doc.title }, { hint: docKindLabel(doc) }))),
        ...pick("events", () => paletteEvents(data.events.filter((event) => matches(event.title, event.category, event.location))).slice(0, limit)
          .map((event) => recordItem(t("Agenda"), { kind: "event", id: event.id, label: event.title, start: occStart(event) }, { hint: formatDate(occStart(event), { weekday: "short", dateOnly: Boolean(event.all_day) }) }))),
      ];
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
      let group = "";
      list.innerHTML = items.map((item, i) => {
        const heading = item.group !== group ? `<li class="palette-group" role="presentation">${esc(item.group)}</li>` : "";
        group = item.group;
        return `${heading}<li id="palette-${i}" role="option" aria-selected="${i === index}" data-index="${i}">${icons[item.icon] || ""}<span class="palette-label"${item.tip ? ` title="${esc(item.tip)}"` : ""}>${esc(item.label)}</span><span class="palette-kind">${esc(item.hint)}</span></li>`;
      }).join("")
        || `<li class="palette-empty" role="option" aria-disabled="true">${loading ? t("Recherche…") : t("Aucun résultat.")}</li>`;
      input.setAttribute("aria-activedescendant", items.length ? `palette-${index}` : "");
      list.querySelector('[aria-selected="true"]')?.scrollIntoView({ block: "nearest" });
    };
    // A list that arrives late must not move the row the user has already reached with the arrows.
    const load = (name, request) => request.catch(() => data[name]).then((list) => {
      loading -= 1;
      data[name] = list;
      const chosen = index ? items[index] : null;
      render();
      const at = chosen ? items.findIndex((item) => item.group === chosen.group && item.label === chosen.label && item.record?.id === chosen.record?.id) : -1;
      if (at >= 0 && at !== index) { index = at; render(); }
    });
    input.addEventListener("input", () => { index = 0; render(); });
    clear.addEventListener("click", () => { input.value = ""; index = 0; render(); input.focus(); });
    filters.addEventListener("mousedown", (event) => event.preventDefault()); // focus stays in the field: the arrows keep working
    filters.addEventListener("click", (event) => {
      const tab = event.target.closest("[data-palette-filter]");
      if (!tab) return;
      filter = tab.dataset.paletteFilter;
      filters.querySelectorAll("[data-palette-filter]").forEach((button) => button.setAttribute("aria-selected", String(button === tab)));
      tab.scrollIntoView({ block: "nearest", inline: "nearest" });
      index = 0;
      render();
      if (document.activeElement === tab) input.focus(); // chosen with the keyboard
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
    removeDialogOnClose(dialog);
    render();
    dialog.showModal();
    input.focus();
    load("tasks", recentTasks());
    load("notes", api("/api/notes").then((result) => result.notes));
    load("docs", api("/api/documents"));
    load("events", api("/api/events"));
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

