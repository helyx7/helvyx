  // ---------- Tasks: board + list, filters, cards ----------
  // Capabilities appear as the API grows: a control is shown only when its field exists.
  function taskCaps(tasks) {
    const any = (predicate) => tasks.some(predicate);
    return {
      tags: any((task) => Array.isArray(task.tags)),
      checklist: any((task) => Array.isArray(task.checklist) || typeof task.checklist_total === "number"),
      description: any((task) => "description" in task),
      recurrence: any((task) => "recurrence" in task),
      remove: any((task) => "deletable" in task),
    };
  }

  const PRIORITY_LABEL = { 3: t("Très importante"), 2: t("Importante"), 1: t("Basse"), 0: t("Normale") };
  const BOARD_COLUMNS = [
    ["overdue", t("À décider")],
    ["today", t("Aujourd’hui")],
    ["week", t("Cette semaine")],
    ["later", t("Plus tard")],
    ["done", t("Fait")],
  ];

  function readPref(key, fallback) {
    try { return localStorage.getItem(`helvyx-${key}`) || fallback; } catch { return fallback; }
  }

  function writePref(key, value) {
    try { localStorage.setItem(`helvyx-${key}`, value); } catch { /* per-viewer convenience only */ }
  }

  function startOfDay(offsetDays = 0) {
    const date = startOfLocalDay(new Date());
    date.setDate(date.getDate() + offsetDays);
    return date;
  }

  // All-day tasks (due_all_day) show only their date; timed ones show the time too.
  function dueLabel(task, options = {}) {
    if (!task.due_at) return "";
    return task.due_all_day
      ? formatDate(task.due_at, { ...options, dateOnly: true })
      : formatDate(task.due_at, options);
  }

  // Relative label for due chips: "dans 2 h", "demain 14:00", "lundi 09:00". Overdue dates and dates a week or more
  // away keep the absolute label (fallbackOptions), so red stays reserved for overdue.
  function dueChip(task, now = new Date(), fallbackOptions = {}) {
    if (!task.due_at) return "";
    const due = new Date(task.due_at);
    if (Number.isNaN(due.getTime())) return dueLabel(task, fallbackOptions);
    const days = Math.round((startOfLocalDay(due) - startOfLocalDay(now)) / 86400000);
    // An all-day task is due on its day, so it is only overdue from the next day on.
    if (task.due_all_day ? days < 0 : due.getTime() < now.getTime()) return dueLabel(task, fallbackOptions);
    const time = task.due_all_day ? "" : ` ${dateText(due, { hour: "2-digit", minute: "2-digit" })}`;
    if (days === 0 && !task.due_all_day) {
      const minutes = Math.round((due - now) / 60000);
      if (minutes < 60) return t("dans {0} min", [Math.max(1, minutes)]);
      if (minutes < 360) return t("dans {0} h", [Math.round(minutes / 60)]);
    }
    if (days === 0) return t("aujourd’hui{0}", [time]);
    if (days === 1) return t("demain{0}", [time]);
    if (days < 7) return `${dateText(due, { weekday: "long" })}${time}`;
    return dueLabel(task, fallbackOptions);
  }

  function isoDate(date) {
    return localDateTimeValue(date).slice(0, 10);
  }

  // Body for a due change: a date alone is an all-day due date.
  function duePatch(date, time) {
    if (!date) return { due_at: null };
    if (!time) return { due_date: date };
    return { due_at: combineDue(date, time) };
  }

  function taskBucket(task) {
    if (task.status === "done") return "done";
    if (task.status === "dismissed") return null;
    if (task.status === "late" || isOverdue(task)) return "overdue";
    if (!task.due_at) return "later";
    const due = new Date(task.due_at).getTime();
    if (due < startOfDay(1).getTime()) return "today";
    if (due < startOfDay(7).getTime()) return "week";
    return "later";
  }

  function taskTags(task) {
    return Array.isArray(task.tags) ? task.tags : [];
  }

  function checklistCount(task) {
    if (Array.isArray(task.checklist) && task.checklist.length) {
      return { done: task.checklist.filter((entry) => entry.done).length, total: task.checklist.length };
    }
    if (Number(task.checklist_total) > 0) return { done: Number(task.checklist_done) || 0, total: Number(task.checklist_total) };
    return null;
  }

  function checklistBadge(task) {
    const count = checklistCount(task);
    if (!count) return "";
    return `<span class="checklist-count ${count.done === count.total ? "is-complete" : ""}" title="${t("Liste de contrôle")}">${icons.tasks}<span>${count.done}/${count.total}</span><span class="visually-hidden"> ${t("éléments cochés")}</span></span>`;
  }

  // Days written in the Obsidian note: when to work on it. The due date stays the one that counts, so never red.
  const dayLabel = (day) => formatDate(`${day}T12:00`, { dateOnly: true }); // noon: no time zone moves the day
  const missingTag = (task) => (task.source_missing ? `<span class="tag is-quiet">${t("absente de la note")}</span>` : "");
  const plannedTag = (task) => missingTag(task) + (task.scheduled_date ? `<span class="tag is-quiet is-planned" title="${t("Jour prévu dans ta note Obsidian")}">${icons.calendar}${t("Prévue {0}", [dayLabel(task.scheduled_date)])}</span>` : "");

  // Cards: the same words as the list.
  function priorityMark(task) {
    const priority = Number(task.priority) || 0;
    return priority ? `<span class="prio-mark p${priority}">${PRIORITY_LABEL[priority]}</span>` : "";
  }

  function priorityTag(task) {
    const priority = Number(task.priority) || 0;
    if (priority === 3) return `<span class="tag is-error">${t("Très importante")}</span>`;
    if (priority === 2) return `<span class="tag is-pending">${t("Importante")}</span>`;
    if (priority === 1) return `<span class="tag is-quiet">${t("Basse")}</span>`;
    return "";
  }

  function taskPassesFilters(task) {
    const filters = state.taskFilters;
    const query = fold((state.taskQuery || "").trim());
    if (query && !fold(`${task.title} ${task.category || ""} ${taskTags(task).join(" ")} ${task.description || ""}`).includes(query)) return false;
    if (filters.priority !== "" && String(Number(task.priority) || 0) !== filters.priority) return false;
    if (filters.category && (task.category || "") !== filters.category) return false;
    if (filters.tag && !taskTags(task).includes(filters.tag)) return false;
    return true;
  }

  // The second line of a board card: the priority, then the first two labels and "+N" (its tooltip lists them all).
  function cardLabels(task) {
    const labels = [...(task.category ? [task.category] : []), ...taskTags(task).map((tag) => `#${tag}`)];
    if (!labels.length && !priorityMark(task)) return "";
    const rest = labels.length - 2;
    const chips = labels.slice(0, 2).map((label) => `<span class="tag" title="${esc(label)}">${esc(label)}</span>`).join("");
    const more = rest > 0 ? `<span class="tag is-more" title="${esc(labels.join(", "))}">+${rest}<span class="visually-hidden"> : ${esc(labels.slice(2).join(", "))}</span></span>` : "";
    return `<div class="task-card-labels">${priorityMark(task)}${chips}${more}</div>`;
  }

  function taskCard(task) {
    const id = Number(task.id);
    const bucket = taskBucket(task);
    const done = task.status === "done";
    const due = task.due_at
      ? `<time class="task-card-due ${isOverdue(task) ? "is-overdue" : bucket === "today" ? "is-today" : ""}" datetime="${esc(task.due_at)}">${icons.clock}${dueChip(task, new Date(), { weekday: "short" })}</time>`
      : `<span class="task-card-due is-none">${t("Sans date")}</span>`;
    const moveTargets = BOARD_COLUMNS.filter(([key]) => key !== bucket && key !== "overdue");
    return `<article class="task-card ${done ? "is-done" : ""} ${isOverdue(task) ? "is-overdue" : ""} ${task.status === "late" ? "is-late" : ""}" data-task-id="${id}" data-bucket="${bucket}">
      <div class="task-card-head">
        ${done
          ? `<button class="task-mark is-checked" type="button" aria-label="${t("Rouvrir « {0} »", [esc(task.title)])}" title="${t("Rouvrir")}" onclick="HelvyxUI.taskAction(${id},'reopen',this,'list')">${icons.check}</button>`
          : `<button class="task-mark" type="button" aria-label="${t("Marquer « {0} » comme terminée", [esc(task.title)])}" onclick="HelvyxUI.taskAction(${id},'complete',this,'list')">${icons.check}</button>`}
        <button class="task-card-title" type="button" onclick="HelvyxUI.openTaskDetail(${id})">${esc(task.title)}</button>
      </div>
      <div class="task-card-meta">${due}${isOverdue(task) ? `<span class="visually-hidden">${t("À décider")}</span>` : ""}${plannedTag(task)}${task.status === "late" ? `<span class="tag is-late">${t("Gardée en retard")}</span>` : ""}${checklistBadge(task)}${task.recurrence ? `<span class="tag is-quiet" title="${t("Tâche récurrente")}">${icons.sync}<span class="visually-hidden">${t("Récurrente")}</span></span>` : ""}</div>
      ${cardLabels(task)}
      ${done ? "" : `<details class="move-menu">
        <summary title="${t("Déplacer")}">${icons.more}<span class="visually-hidden">${t("Déplacer « {0} »", [esc(task.title)])}</span></summary>
        <div class="move-menu-list">${moveTargets.map(([key, label]) => `<button type="button" onclick="HelvyxUI.moveTask(${id},'${key}')">${label}</button>`).join("")}</div>
      </details>`}
    </article>`;
  }

  function taskToolbar(tasks, caps) {
    const categories = [...new Set(tasks.map((task) => task.category).filter(Boolean))].sort((a, b) => a.localeCompare(b, "fr"));
    const tags = caps.tags ? [...new Set(tasks.flatMap(taskTags))].sort((a, b) => a.localeCompare(b, "fr")) : [];
    const filters = state.taskFilters;
    const option = (value, label, current) => `<option value="${esc(value)}" ${current === value ? "selected" : ""}>${esc(label)}</option>`;
    const active = filters.priority !== "" || filters.category || filters.tag || state.taskQuery;
    const count = [filters.priority !== "", filters.category, filters.tag].filter(Boolean).length;
    const wide = !PHONE.matches;
    return `<div class="task-toolbar">
      <label class="search-bar">${icons.search}<span class="visually-hidden">${t("Rechercher dans les tâches")}</span><input id="taskSearch" type="search" placeholder="${t("Rechercher…")}" value="${esc(state.taskQuery)}"></label>
      <details class="filters-disclosure disclosure" ${wide || count ? "open" : ""}><summary>${t("Filtres{0}", [count ? ` (${count})` : ""])}</summary>
      <div class="task-toolbar-filters">
        <label class="form-field compact-field"><span class="field-name">${t("Priorité")}</span><select data-task-filter="priority">${option("", wide ? t("Priorité") : t("Toutes"), filters.priority)}${[3, 2, 0, 1].map((p) => option(String(p), PRIORITY_LABEL[p], filters.priority)).join("")}</select></label>
        <label class="form-field compact-field"><span class="field-name">${t("Catégorie")}</span><select data-task-filter="category">${option("", wide ? t("Catégorie") : t("Toutes"), filters.category)}${categories.map((name) => option(name, name, filters.category)).join("")}</select></label>
        ${caps.tags ? `<label class="form-field compact-field"><span class="field-name">${t("Étiquette")}</span><select data-task-filter="tag">${option("", wide ? t("Étiquette") : t("Toutes"), filters.tag)}${tags.map((name) => option(name, `#${name}`, filters.tag)).join("")}</select></label>` : ""}
        ${active ? `<button class="btn btn-small btn-quiet" type="button" onclick="HelvyxUI.clearTaskFilters()">${t("Effacer les filtres")}</button>` : ""}
      </div>
      </details>
    </div>`;
  }

  async function viewTasks(seq = state.refreshSeq) {
    const page = document.getElementById("pageView");
    showSkeleton(page, t("Chargement des tâches"));
    const [tasks, categories, events] = await Promise.all([
      recentTasks(),
      state.categories ? Promise.resolve(state.categories) : api("/api/categories"),
      cockpitEvents(),
    ]);
    if (await superseded(seq)) return; // a newer refresh owns the page
    state.categories = categories;
    state.allTasks = tasks;
    const caps = taskCaps(tasks);
    state.taskCaps = caps;
    const focusTarget = state.focusTask ? tasks.find((task) => Number(task.id) === state.focusTask) : null;
    if (focusTarget) {
      state.taskFilter = filterForTask(focusTarget);
      state.taskMode = "list";
      state.taskPick = state.focusTask;
    }
    const mode = state.taskMode || readPref("task-mode", "list");
    state.taskMode = mode;
    const actions = `<div class="segmented" role="group" aria-label="${t("Affichage")}">
        <button type="button" aria-pressed="${mode === "list"}" onclick="HelvyxUI.setTaskMode('list')">${icons.tasks}<span>${t("Liste")}</span></button>
        <button type="button" aria-pressed="${mode === "board"}" onclick="HelvyxUI.setTaskMode('board')">${icons.today}<span>${t("Tableau")}</span></button>
      </div>`;
    setTaskBadge(tasks);
    if (seq !== state.refreshSeq) return; // a newer refresh owns the page
    clearTimeout(skeletonTimer); // the page is here: a late skeleton must not replace it
    const steps = drawsInSteps();
    page.innerHTML = `${pageHeader(t("Tâches"), "", actions)}
      <div class="${mode === "list" ? "tasks-layout" : ""}">
      <section class="panel task-filters-panel">
        ${taskToolbar(tasks, caps)}
        ${mode === "list" ? `<div class="task-filters" role="group" aria-label="${t("Filtrer par état")}">
          ${[
            ["active", t("À faire")],
            ["today", t("Aujourd’hui")],
            ["review", t("À décider")],
            ["late", t("Gardées en retard")],
            ["done", t("Terminées")],
            ["dismissed", t("Retirées")],
          ].map(([key, label]) => `<button class="filter-tab" type="button" data-state="${key}" aria-pressed="${state.taskFilter === key}" onclick="HelvyxUI.setTaskFilter('${key}')">${label}<span> ${tasks.filter((task) => taskMatchesFilter(task, key) && taskPassesFilters(task)).length}</span></button>`).join("")}
        </div>` : ""}
      </section>
      ${mode === "board" ? '<div class="task-board" id="taskBoard"></div>' : `<section class="panel tasks-list"><div id="taskList" class="list"></div></section>
      <div class="tasks-side"><aside class="pane" id="taskInspector" aria-label="${t("Tâche choisie")}" tabindex="0"></aside>${dayPane(events)}</div>`}
      </div>`;
    document.getElementById("taskSearch").addEventListener("input", (event) => {
      state.taskQuery = event.target.value;
      renderTaskCollection();
    });
    page.querySelectorAll("[data-task-filter]").forEach((select) => select.addEventListener("change", () => {
      state.taskFilters[select.dataset.taskFilter] = select.value;
      refresh({ quiet: true });
    }));
    // From the tablet up a title fills the inspector; on the phone, and from "Modifier…", it opens the sheet.
    document.getElementById("taskList")?.addEventListener("click", (event) => {
      const row = event.target.closest(".task-title")?.closest(".task-row");
      if (!row || PHONE.matches) return;
      event.stopPropagation();
      state.taskPick = Number(row.dataset.taskId);
      paintInspector(true);
    }, true);
    if (steps) {
      const list = document.getElementById("taskList") || document.getElementById("taskBoard");
      list.setAttribute("aria-busy", "true");
      list.style.minHeight = "100dvh"; // the end of the page stays out of view while the rows arrive
      await nextPaint();
      if (!list.isConnected) return;
      if (list.id === "taskList") await renderTaskList(true);
      else renderTaskBoard();
      if (!list.isConnected) return;
      list.removeAttribute("aria-busy");
      list.style.minHeight = "";
    } else renderTaskCollection();
    // Phone: the filters scroll sideways, so bring the selected one back into view after a redraw.
    const filters = PHONE.matches ? page.querySelector(".task-filters") : null; // reading a size makes the browser lay the page out
    const selected = filters?.querySelector('[aria-pressed="true"]');
    if (selected) filters.scrollLeft = Math.max(0, selected.getBoundingClientRect().right - filters.getBoundingClientRect().right);
    if (state.focusTask) {
      const row = document.querySelector(`#pageView [data-task-id="${state.focusTask}"]`);
      state.focusTask = null;
      if (row) highlightRow(row);
    }
  }

  function renderTaskCollection() {
    if (document.getElementById("taskBoard")) renderTaskBoard();
    else renderTaskList();
    // A search changes what each filter holds.
    document.querySelectorAll(".task-filters [data-state] span").forEach((span) => {
      span.textContent = ` ${(state.allTasks || []).filter((task) => taskMatchesFilter(task, span.parentElement.dataset.state) && taskPassesFilters(task)).length}`;
    });
  }

  // The filters and their labels are drawn for one width: draw them again on the other side of it.
  PHONE.addEventListener("change", () => {
    if (state.view !== "tasks") return;
    if (!PHONE.matches) document.querySelector(".filters-disclosure")?.setAttribute("open", "");
    refresh({ quiet: true });
  });

  function renderTaskBoard() {
    const board = document.getElementById("taskBoard");
    if (!board) return;
    const tasks = (state.allTasks || []).filter(taskPassesFilters);
    const columns = BOARD_COLUMNS.map(([key, label]) => {
      let items = tasks.filter((task) => taskBucket(task) === key);
      if (key === "done") items = items.sort((a, b) => String(b.done_at || "").localeCompare(String(a.done_at || ""))).slice(0, 12);
      else items = items.sort((a, b) => (Number(b.priority) || 0) - (Number(a.priority) || 0) || String(a.due_at || "9999").localeCompare(String(b.due_at || "9999")));
      return `<section class="board-column" data-column="${key}" aria-labelledby="col-${key}">
        <header class="board-column-head"><h2 id="col-${key}">${label}</h2><span class="panel-count ${key === "overdue" && items.length ? "is-danger" : ""}">${items.length}</span></header>
        <div class="board-column-cards">${items.map(taskCard).join("") || `<p class="board-empty">${t("Aucune tâche.")}</p>`}</div>
      </section>`;
    }).join("");
    board.innerHTML = columns;
    bindBoardDrag(board);
    bindBoardFade(board);
    hidePendingRows();
  }

  // The right-edge fade means "more columns": it is dropped once the board is scrolled to its end.
  function syncBoardFade(board) {
    board.classList.toggle("is-scroll-end", board.scrollLeft + board.clientWidth >= board.scrollWidth - 2);
  }
  function bindBoardFade(board) {
    syncBoardFade(board);
    board.onscroll = () => syncBoardFade(board); // a property, not addEventListener: re-renders must not stack listeners
  }

  // Desktop drag & drop. Touch and keyboard use the "Déplacer" menu on each card.
  function bindBoardDrag(board) {
    if (!window.matchMedia("(pointer: fine)").matches) return;
    board.querySelectorAll(".task-card:not(.is-done)").forEach((card) => {
      card.draggable = true;
      card.addEventListener("dragstart", (event) => {
        event.dataTransfer.setData("text/plain", card.dataset.taskId);
        event.dataTransfer.effectAllowed = "move";
        card.classList.add("is-dragging");
        board.classList.add("is-dragging");
      });
      card.addEventListener("dragend", () => {
        card.classList.remove("is-dragging");
        board.classList.remove("is-dragging");
        board.querySelectorAll(".is-drop-target").forEach((column) => column.classList.remove("is-drop-target"));
      });
    });
    board.querySelectorAll(".board-column").forEach((column) => {
      if (column.dataset.column === "overdue") return;
      column.addEventListener("dragover", (event) => {
        event.preventDefault();
        column.classList.add("is-drop-target");
      });
      column.addEventListener("dragleave", (event) => {
        if (!column.contains(event.relatedTarget)) column.classList.remove("is-drop-target");
      });
      column.addEventListener("drop", (event) => {
        event.preventDefault();
        column.classList.remove("is-drop-target");
        const id = Number(event.dataTransfer.getData("text/plain"));
        if (id) moveTask(id, column.dataset.column);
      });
    });
  }

  function atTime(date, hours, minutes = 0) {
    const copy = new Date(date);
    copy.setHours(hours, minutes, 0, 0);
    return copy;
  }

  // Date a task gets when it is moved into a board column.
  function dueForColumn(task, column) {
    const now = new Date();
    const current = task.due_at ? new Date(task.due_at) : null;
    if (column === "today") {
      const keepTime = current && current.getHours() + current.getMinutes() > 0;
      let due = keepTime ? atTime(now, current.getHours(), current.getMinutes()) : atTime(now, 18);
      if (due <= now) due = new Date(Math.ceil((now.getTime() + 30 * 60000) / (15 * 60000)) * 15 * 60000);
      return due;
    }
    if (column === "week") {
      if (current && current >= startOfDay(1) && current < startOfDay(7)) return current;
      return atTime(startOfDay(1), current ? current.getHours() || 9 : 9, current ? current.getMinutes() : 0);
    }
    if (column === "later") return atTime(startOfDay(7), 9);
    return null;
  }

  async function moveTask(id, column) {
    const task = (state.allTasks || []).find((entry) => Number(entry.id) === Number(id));
    if (!task) return;
    document.querySelectorAll(".move-menu[open]").forEach((menu) => menu.removeAttribute("open"));
    if (column === "overdue") return toast(t("Une tâche passe en retard toute seule quand sa date est dépassée."));
    if (column === "done") return taskAction(id, "complete", null, "list");
    if (taskBucket(task) === column) return;
    const due = dueForColumn(task, column);
    const previous = task.due_at ? (task.due_all_day ? { due_date: isoDate(task.due_at) } : { due_at: task.due_at }) : { due_at: null };
    const body = task.due_all_day ? { due_date: isoDate(due) } : { due_at: due.toISOString() };
    try {
      await api(`/api/tasks/${id}`, { method: "PATCH", body: JSON.stringify(body) });
      await refresh({ quiet: true });
      toast(t("« {0} » : {1}.", [task.title, formatDate(due, task.due_all_day ? { weekday: "long", dateOnly: true } : { weekday: "long" })]), {
        label: t("Annuler|undo"),
        run: async () => {
          try {
            await api(`/api/tasks/${id}`, { method: "PATCH", body: JSON.stringify(previous) });
            await refresh({ quiet: true });
            toast(t("Déplacement annulé."));
          } catch (failure) {
            toast(failure.message);
          }
        },
      });
    } catch (failure) {
      toast(failure.message);
    }
  }

  function setTaskMode(mode) {
    state.taskMode = mode;
    writePref("task-mode", mode);
    refresh();
  }

  function clearTaskFilters() {
    state.taskFilters = { priority: "", category: "", tag: "" };
    state.taskQuery = "";
    refresh({ quiet: true });
  }

  function taskMatchesFilter(task, filter) {
    if (filter === "active") return task.status === "open" || task.status === "late";
    if (filter === "today") return task.status === "open" && task.due_at && sameDay(task.due_at, new Date()) && !isOverdue(task);
    if (filter === "review") return isOverdue(task);
    return task.status === filter;
  }

  const ROWS_PER_FRAME = 8; // the first frame takes half: the styles of a row are new to it
  let listDrawing = 0;
  // In steps, for a page that has just been opened: some rows for each frame. A later drawing takes over.
  async function renderTaskList(steps = false) {
    const drawing = ++listDrawing;
    const target = document.getElementById("taskList");
    if (!target) return;
    const tasks = (state.allTasks || []).filter((task) => taskMatchesFilter(task, state.taskFilter) && taskPassesFilters(task));
    if (!tasks.length) {
      const [title, hint, label, action] = {
        today: [t("Rien d’autre prévu aujourd’hui"), t("Les tâches avec une échéance aujourd’hui apparaissent ici."), t("Voir toutes les tâches"), () => setTaskFilter("active")],
        review: [t("Aucune échéance à décider"), t("Si une date passe, Helvyx te demandera quoi faire à la prochaine ouverture."), t("Voir les tâches actives"), () => setTaskFilter("active")],
        done: [t("Aucune tâche terminée pour l’instant"), t("Une tâche terminée reste ici un moment, puis tu la retrouves dans la Corbeille."), t("Ouvrir la Corbeille"), () => navigate("trash")],
        dismissed: [t("Aucune tâche retirée"), t("Retirer une tâche la masque seulement dans Helvyx ; la source reste intacte."), t("Ouvrir la Corbeille"), () => navigate("trash")],
      }[state.taskFilter] || [t("Ta liste est vide"), t("Ajoute une tâche, ou transforme un événement du calendrier en action concrète."), t("Créer une tâche"), () => openTaskComposer()];
      target.replaceChildren(emptyState(title, hint, label, action));
      target.firstElementChild.insertAdjacentHTML("afterbegin", EMPTY_ART);
      paintInspector();
      return;
    }
    // Open tasks first (by due date, no date last), then done ones; one group per moment.
    const ordered = [...tasks].sort((a, b) =>
      (a.status === "done") - (b.status === "done")
      || String(a.due_at || "9999").localeCompare(String(b.due_at || "9999")));
    const groupOf = (task) => (task.status === "late" ? "late" : taskBucket(task) || "dismissed");
    const groups = [["overdue", t("À décider")], ["late", t("Gardées en retard")], ["today", t("Aujourd’hui")], ["week", t("Cette semaine")], ["later", t("Plus tard")], ["done", t("Terminées")], ["dismissed", t("Retirées")]];
    const lines = groups.flatMap(([key, label]) => {
      const rows = ordered.filter((task) => groupOf(task) === key);
      return rows.map((task, index) => ({ key, task, head: index ? "" : `<h2 id="group-${key}">${label} <span>${rows.length}</span></h2>` }));
    });
    target.innerHTML = "";
    for (let from = 0, size = 0; from < lines.length; from += size) {
      size = !steps ? lines.length : from ? ROWS_PER_FRAME : ROWS_PER_FRAME / 2;
      if (from) await nextPaint();
      if (drawing !== listDrawing || !target.isConnected) return;
      const html = new Map();
      lines.slice(from, from + size).forEach(({ key, task, head }) => html.set(key, (html.get(key) || "") + head + taskRow(task)));
      html.forEach((rows, key) => {
        const group = target.querySelector(`[data-group="${key}"]`);
        if (group) group.insertAdjacentHTML("beforeend", rows);
        else target.insertAdjacentHTML("beforeend", `<section class="task-group" data-group="${key}" aria-labelledby="group-${key}">${rows}</section>`);
      });
      hydrateMarkdown(target);
      hideWaitingRows();
    }
    // The task beside the list has a frame of its own: refresh() paints it when the page is drawn.
    if (steps) await nextPaint();
    else paintInspector();
  }

  // The task beside the list: the chosen one. When it leaves the list: the one after it, or the one before at the end.
  let paneOrder = []; // the rows shown at the last drawing
  function paintInspector(chosen = false) {
    const pane = document.getElementById("taskInspector");
    if (!pane) return;
    const rows = [...document.querySelectorAll("#taskList .task-row:not([hidden])")];
    const byId = new Map(rows.map((entry) => [Number(entry.dataset.taskId), entry]));
    const at = paneOrder.indexOf(state.taskPick);
    const near = at < 0 ? [] : [...paneOrder.slice(at + 1), ...paneOrder.slice(0, at).reverse()];
    const row = byId.get([state.taskPick, ...near].find((id) => byId.has(id))) || rows[0];
    paneOrder = [...byId.keys()];
    rows.forEach((entry) => entry.querySelector(".task-title").setAttribute("aria-current", String(entry === row)));
    const task = row && state.taskIndex.get(Number(row.dataset.taskId));
    state.taskPick = task ? Number(task.id) : null;
    pane.classList.toggle("is-new", chosen);
    if (chosen) pane.parentElement.scrollTop = 0;
    if (!task) return void (pane.innerHTML = `<p class="pane-empty">${t("Choisis une tâche pour la lire ici.")}</p>`);
    const focused = pane.contains(document.activeElement) && document.activeElement.matches(":focus-visible") ? sameAction(document.activeElement) : "";
    const id = Number(task.id);
    if (pane.querySelector(`#reschedule-pane-${id}:not([hidden])`)) return; // the date being typed there stays
    const active = task.status === "open" || task.status === "late";
    const checks = Array.isArray(task.checklist) ? [...task.checklist].sort((a, b) => (a.position ?? 0) - (b.position ?? 0)) : [];
    const facts = [
      [t("Échéance"), task.due_at ? `<time class="${isOverdue(task) || task.status === "late" ? "rub" : ""}" datetime="${esc(task.due_at)}">${dueLabel(task, { weekday: "long" })}</time>` : t("Sans échéance")],
      [t("Prévue le"), task.scheduled_date ? dayLabel(task.scheduled_date) : ""],
      [t("Commence le"), task.start_date ? dayLabel(task.start_date) : ""],
      [t("Priorité"), PRIORITY_LABEL[Number(task.priority) || 0]],
      [t("Catégorie"), esc(task.category || "")],
      [t("Étiquettes"), taskTags(task).map((tag) => `#${esc(tag)}`).join(", ")],
      [t("Origine"), originChip(task, "task") + missingTag(task)],
    ].filter(([, value]) => value);
    pane.innerHTML = `<h2>${esc(task.title)}</h2>
      <dl class="pane-facts">${facts.map(([name, value]) => `<div><dt>${name}</dt><dd>${value}</dd></div>`).join("")}</dl>
      ${task.description ? `<div class="doc-rendered" data-md>${esc(task.description)}</div>` : ""}
      ${checks.length ? `<ul class="pane-checks" aria-label="${t("Liste de contrôle")}">${checks.map((check) => `<li class="${check.done ? "is-done" : ""}"><span>${esc(check.title ?? check.text ?? "")}${check.done ? `<span class="visually-hidden"> ${t("(fait)")}</span>` : ""}</span></li>`).join("")}</ul>` : ""}
      <div class="pane-actions">${active
        ? `<button class="btn btn-primary" type="button" onclick="HelvyxUI.taskAction(${id},'complete',this,'list')">${t("Terminée")}</button>
          <button class="btn" type="button" onclick="HelvyxUI.toggleReschedule(${id},'pane')">${t("Reporter")}</button>`
        : `<button class="btn" type="button" onclick="HelvyxUI.taskAction(${id},'reopen',this,'list')">${t("Rouvrir")}</button>`}
        <button class="btn" type="button" onclick="HelvyxUI.openTaskDetail(${id})">${active ? t("Modifier…") : t("Ouvrir la fiche")}</button></div>
      ${active ? `<div class="reschedule-form" id="reschedule-pane-${id}" hidden>
        <div class="snooze-row"><span class="agenda-tasks-label">${t("Me rappeler")}</span>${[["1h", t("Dans 1 h")], ["evening", t("Ce soir")], ["tomorrow", t("Demain 8 h")], ["monday", t("Lundi 8 h")]].map(([preset, label]) => `<button type="button" onclick="HelvyxUI.snoozeTask(${id},'${preset}',this,'pane')">${label}</button>`).join("")}</div>
        <label>${t("Ou une nouvelle échéance")}
        <input id="reschedule-date-pane-${id}" type="datetime-local" value="${rescheduleDateValue(task.due_at)}">
        </label>
        <button class="btn btn-primary btn-small" type="button" onclick="HelvyxUI.saveReschedule(${id},'pane',this)">${t("Enregistrer")}</button>
      </div>` : ""}`;
    if (focused) [...pane.querySelectorAll("button")].find((button) => sameAction(button) === focused)?.focus({ preventScroll: true });
    hydrateMarkdown(pane);
  }

  function setTaskFilter(filter) {
    state.taskFilter = filter;
    refresh();
  }

  const TASK_MESSAGES = {
    complete: t("Tâche terminée."),
    keep_overdue: t("Tâche gardée dans « En retard »."),
    reschedule: t("Nouvelle échéance enregistrée."),
    dismiss: t("Tâche retirée de Helvyx. La source n’a pas été modifiée."),
    reopen: t("Tâche rouverte."),
  };
  const UNDOABLE = ["complete", "keep_overdue", "dismiss"];

  function hidePendingRows() {
    hideWaitingRows();
    paintInspector();
  }
  function hideWaitingRows() {
    const waiting = new Set(storedDecisions().map((entry) => entry.id));
    state.pendingAction?.entries.forEach((entry) => waiting.add(entry.id));
    document.querySelectorAll("#pageView [data-task-id]").forEach((row) => {
      row.hidden = waiting.has(Number(row.dataset.taskId));
      row.classList.remove("is-completing");
      row.querySelector(".task-mark")?.classList.remove("is-popping");
    });
  }

  // Sends the waiting tasks now. The undo bar calls it (its `commit`): when its time ends, when another message takes its
  // place, or when the page is left.
  async function commitPendingAction({ keepalive = false } = {}) {
    const pending = state.pendingAction;
    if (!pending) return;
    state.pendingAction = null;
    // The computer slept past the delay: another window may have sent them, so the server is asked first.
    if (Date.now() >= pending.until + UNDO_MARGIN) { sendStoredDecisions(); return; }
    // From here "Annuler" is over: any start may send them again (sendStoredDecisions).
    storePending(pending, 0);
    const request = { method: "POST", body: JSON.stringify({ action: pending.action }) };
    if (keepalive) {
      // The page may die before the reply: a decision stays stored until the server has it.
      pending.entries.forEach(({ id }) => {
        fetch(`/api/tasks/${id}/action`, { ...request, credentials: "same-origin", keepalive: true, headers: { "Content-Type": "application/json" } })
          .then((response) => { if (response.ok) forgetDecision(id); })
          .catch(() => {});
      });
      return;
    }
    let sent = false;
    let kept = false;
    let refused = null;
    await Promise.all(pending.entries.map(async ({ id }) => {
      try {
        await api(`/api/tasks/${id}/action`, request);
        sent = true;
      } catch (failure) {
        if (canRetry(failure) && storedDecisions().some((entry) => entry.id === id)) { kept = true; return; }
        refused = failure;
      }
      forgetDecision(id);
    }));
    if (refused) {
      hidePendingRows();
      toast(t("L’action n’a pas pu être enregistrée : {0}", [refused.message]));
    } else if (kept) toast(t("Serveur injoignable : ton action est gardée sur cet appareil et partira dès son retour."));
    if (sent) refresh({ quiet: true, background: true });
  }

  // The bar tells the time it has left; the stored decision follows, so another window waits as long as the bar offers
  // "Annuler". While the bar stands still the end is moved again every second: if this page dies, the decision still goes.
  const UNDO_MARGIN = 500; // the bar always ends before its decision
  function holdPendingAction(left, paused) {
    const pending = state.pendingAction;
    if (!pending || Date.now() >= pending.until) return false;
    const until = Date.now() + left + UNDO_MARGIN + (paused ? 3000 : 0);
    if (Math.abs(until - pending.until) >= 1000) storePending(pending, until);
    return true;
  }
  function storePending(pending, until) {
    pending.until = until;
    pending.entries.forEach((entry) => storeDecision({ ...entry, until }));
  }

  // Decisions the server has not confirmed yet, kept on this device from the click on:
  // { id, action, until: end of the "Annuler" delay (0 once it is over), before: the task as it was seen }.
  const UNSENT_KEY = "helvyx-unsent-action";
  const ACTION_RESULT = { complete: "done", keep_overdue: "late", dismiss: "dismissed" };

  function storedDecisions() {
    try {
      // Up to v0.3.1.6 the key held one object.
      return [JSON.parse(localStorage.getItem(UNSENT_KEY) || "[]")].flat().filter((entry) => entry?.id);
    } catch { return []; }
  }

  function writeDecisions(list) {
    try {
      if (list.length) localStorage.setItem(UNSENT_KEY, JSON.stringify(list));
      else localStorage.removeItem(UNSENT_KEY);
    } catch { /* storage unavailable: the decision is only sent the normal way */ }
  }

  const forgetDecision = (id) => writeDecisions(storedDecisions().filter((entry) => entry.id !== id));
  const storeDecision = (decision) => writeDecisions([...storedDecisions().filter((entry) => entry.id !== decision.id), decision]);
  const taskStamp = (task) => JSON.stringify([task.status, task.due_at ?? null, task.updated_at ?? null]);
  const canRetry = (failure) => failure.offline || failure.unauthorized || failure.status >= 500;

  // At each start, reconnection and return to the app: sends what the server does not have. It reads the task first, so a
  // decision that arrived is never sent twice and a change made elsewhere since then wins.
  async function sendStoredDecisions() {
    if (state.sendingDecisions || !storedDecisions().length) return;
    state.sendingDecisions = true;
    clearTimeout(state.decisionTimer);
    let sent = false;
    try {
      for (const { id, action, until, before } of storedDecisions()) {
        if (until > Date.now()) continue; // another tab may still cancel it
        try {
          const task = await api(`/api/tasks/${id}`);
          if (task.status !== ACTION_RESULT[action]) {
            if (task.trashed_at || !before || taskStamp(task) !== before) {
              toast(t("« {0} » a changé entre-temps : ton action faite avant la fermeture n’a pas été appliquée.", [task.title]));
            } else {
              await api(`/api/tasks/${id}/action`, { method: "POST", body: JSON.stringify({ action }) });
              toast(TASK_MESSAGES[action]);
            }
          }
        } catch (failure) {
          if (canRetry(failure)) return; // kept for the next start
        }
        forgetDecision(id);
        sent = true;
      }
      const waiting = storedDecisions().filter((entry) => entry.until);
      const known = decisionsSeen;
      decisionsSeen = new Map(waiting.map((entry) => [decisionKey(entry), known.get(decisionKey(entry)) ?? performance.now()]));
      const next = Math.min(...waiting.map((entry) => entry.until));
      // A clock set back must not hold a decision for longer than the delay itself.
      if (Number.isFinite(next)) state.decisionTimer = setTimeout(releaseDecisions, Math.min(Math.max(next - Date.now(), 0), UNDO_DELAY) + 1000);
    } finally {
      state.sendingDecisions = false;
      if (sent) refresh({ quiet: true, background: true });
    }
  }

  // When this page first saw each waiting decision, on a clock that nobody sets.
  let decisionsSeen = new Map();
  const decisionKey = (entry) => `${entry.id}:${entry.until}`;
  const delayOver = (entry) => entry.until <= Date.now() || performance.now() - decisionsSeen.get(decisionKey(entry)) >= UNDO_DELAY;

  // The delay of a page that died (crash, battery) is over: its decision may go. A cancelled one is no longer stored, and
  // one whose own delay still runs waits for the next turn: another window may still cancel it.
  function releaseDecisions() {
    writeDecisions(storedDecisions().map((entry) => (state.pendingAction?.entries.some((held) => held.id === entry.id) || !delayOver(entry) ? entry : { ...entry, until: 0 })));
    sendStoredDecisions();
  }

  const TASKS_MESSAGES = {
    complete: (count) => t("{0} tâches terminées", [count]),
    keep_overdue: (count) => t("{0} tâches gardées dans « En retard »", [count]),
    dismiss: (count) => t("{0} tâches retirées de Helvyx", [count]),
  };

  // By keyboard, a decision leads to the same button of the next row, or of the one before at the end of the list. After a
  // click the focus does not move: Space would then decide a task instead of scrolling. In a "···" menu: the next menu.
  const sameAction = (button) => (button.getAttribute("onclick") || "").replace(/\d+/, "");
  const inView = (button) => button?.closest("details.row-more")?.querySelector("summary") || button;
  function nextDecision(button) {
    const [action, mark, row] = [sameAction(button), button.matches(".task-mark"), button.closest("[data-task-id], [data-past-event-id]")];
    const all = [...document.querySelectorAll("#pageView button[onclick]")].filter((other) => other === button || (sameAction(other) === action && other.matches(".task-mark") === mark && !row?.contains(other) && inView(other).checkVisibility() && !other.closest("[inert]")));
    const at = all.indexOf(button);
    return all[at + 1] || all[at - 1];
  }
  // For a decision that is sent at once: call it when the button is pressed, and what it returns when the server has answered.
  // It draws the page again, then moves the focus, unless the user has put it somewhere else since.
  function leadOn(button) {
    const form = button?.closest(".reschedule-form"); // its buttons lead to the "Reporter" of the next task
    const opener = form ? form.parentElement.querySelector('button[onclick*="toggleReschedule"]') : button;
    const keyboard = Boolean(button?.matches(":focus-visible"));
    const pane = Boolean(button?.closest("#taskInspector"));
    const next = keyboard && !pane ? nextDecision(opener)?.getAttribute("onclick") : null;
    return async () => {
      const free = [document.body, button].includes(document.activeElement);
      if (form && (free || !form.contains(document.activeElement))) form.hidden = true; // an open form holds the refresh back
      if (keyboard && free) button.blur(); // Firefox leaves the focus on a disabled button
      focusNext = keyboard ? () => {
        if (document.activeElement !== document.body) return;
        const found = [...document.querySelectorAll(pane ? "#taskInspector button" : "#pageView button[onclick]")]
          .find((other) => (pane ? sameAction(other) === sameAction(opener) : other.getAttribute("onclick") === next));
        inView(found)?.focus();
      } : null;
      await refresh({ quiet: true });
    };
  }
  // The focus moves on by itself: a key held down must not decide the whole list.
  document.addEventListener("keydown", (event) => {
    if (event.repeat && event.key === "Enter" && event.target.closest?.("#pageView :is([data-task-id], [data-past-event-id], #taskInspector) button")) event.preventDefault();
  });

  // Today and Tâches: hide the row, wait for the undo bar to end, then send. "Annuler" in the bar cancels. The same action
  // on another task joins the first one: one bar, one time, and "Annuler" brings them all back.
  function deferTaskAction(id, action, button) {
    const held = state.pendingAction?.action === action ? state.pendingAction.entries : [];
    // The row stays in view for a moment: a double click must not send the action at once and lose « Annuler ».
    if (held.some((entry) => entry.id === id)) return;
    if (!held.length) commitPendingUndo(); // another kind of action was waiting: it goes now
    if (button?.matches(":focus-visible")) inView(nextDecision(button))?.focus();
    const task = state.taskIndex.get(id);
    const entries = [...held, { id, action, before: task ? taskStamp(task) : null }];
    state.pendingAction = { id, action, entries, until: 0 }; // `id`: the last one, whose row moves
    storePending(state.pendingAction, Date.now() + UNDO_DELAY + UNDO_MARGIN);
    const label = entries.length > 1 ? TASKS_MESSAGES[action](entries.length)
      : action === "complete" && task?.title ? t("Terminée : {0}", [task.title]) : TASK_MESSAGES[action];
    const rows = action === "complete" ? document.querySelectorAll(`#pageView .task-row[data-task-id="${id}"]`) : [];
    rows.forEach((row) => {
      row.classList.add("is-completing");
      row.querySelector("button.task-mark")?.classList.add("is-popping");
    });
    if (rows.length) hidePendingRowsWithMotion(); // motion.js hides the row once row-leave ends
    else hidePendingRows();
    toast(label, {
      key: `task-${action}`,
      label: t("Annuler|undo"),
      commit: commitPendingAction,
      hold: holdPendingAction,
      run: (viaKeyboard = false) => {
        const pending = state.pendingAction;
        state.pendingAction = null;
        // The computer slept past the delay: another window may have sent it. It is asked once the message was read.
        if (!pending || Date.now() >= pending.until) {
          toast(t("Trop tard : l’action est déjà envoyée."));
          setTimeout(sendStoredDecisions, 2400);
          return;
        }
        pending.entries.forEach((entry) => forgetDecision(entry.id));
        hidePendingRows();
        const returned = pending.entries.map((entry) => document.querySelector(`#pageView .task-row[data-task-id="${entry.id}"]`)).filter(Boolean);
        returned.forEach((row) => row.classList.add("is-focused"));
        if (viaKeyboard) returned[0]?.querySelector("button, .task-title")?.focus({ preventScroll: true });
        setTimeout(() => returned.forEach((row) => row.classList.remove("is-focused")), 1000);
        toast(t("Action annulée. Rien n’a changé."));
      },
    });
  }

  async function taskAction(id, action, button, context = "list") {
    if (context !== "dialog" && UNDOABLE.includes(action)) {
      deferTaskAction(Number(id), action, button);
      return;
    }
    const previous = button?.innerHTML;
    const lead = leadOn(button);
    if (button) {
      button.disabled = true;
      button.textContent = "…";
    }
    try {
      let dueAt;
      if (action === "reschedule") {
        const input = document.getElementById(`reschedule-date-${context}-${id}`);
        dueAt = input?.value ? dateValueToIso(input.value) : null;
        if (!dueAt) throw new Error(t("Choisis une date et une heure."));
      }
      await api(`/api/tasks/${id}/action`, {
        method: "POST",
        body: JSON.stringify({ action, ...(dueAt ? { due_at: dueAt } : {}) }),
      });
      await lead();
      toast(TASK_MESSAGES[action] || t("Tâche mise à jour."));
    } catch (failure) {
      toast(failure.message);
      if (button) {
        button.disabled = false;
        button.innerHTML = previous;
      }
    }
  }

  function toggleReschedule(id, prefix) {
    const form = document.getElementById(`reschedule-${prefix}-${id}`);
    if (!form) return;
    form.hidden = !form.hidden;
    if (!form.hidden) document.getElementById(`reschedule-date-${prefix}-${id}`)?.focus();
    else flushPendingRefresh();
  }

  async function snoozeTask(id, preset, button, context) {
    const lead = leadOn(button);
    button.disabled = true;
    try {
      const updated = await api(`/api/tasks/${id}/action`, { method: "POST", body: JSON.stringify({ action: "snooze", preset }) });
      await lead();
      toast(t("Rappel : {0}.", [updated?.remind_at ? formatDate(updated.remind_at, { weekday: "long" }) : button.textContent]));
    } catch (failure) {
      button.disabled = false;
      toast(failure.message);
    }
  }

  async function saveReschedule(id, prefix, button) {
    return taskAction(id, "reschedule", button, prefix);
  }

