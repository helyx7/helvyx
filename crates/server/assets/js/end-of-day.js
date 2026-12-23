  // ---------- Fin de journée: what got done, what moves to tomorrow, then a short close ----------
  // Tomorrow keeps the task's clock time (09:00 for all-day tasks). Uses the existing reschedule action.
  function tomorrowDueAt(task, now) {
    const due = task.due_at && !task.due_all_day ? new Date(task.due_at) : null;
    const when = addDays(now, 1);
    when.setHours(due ? due.getHours() : 9, due ? due.getMinutes() : 0, 0, 0);
    return when.toISOString();
  }

  function moveToTomorrow(task) {
    return api(`/api/tasks/${task.id}/action`, {
      method: "POST",
      body: JSON.stringify({ action: "reschedule", due_at: tomorrowDueAt(task, new Date()) }),
    });
  }

  async function openShutdown() {
    if (document.querySelector("dialog.shutdown-sheet[open]")) return;
    const dialog = document.createElement("dialog");
    dialog.className = "shutdown-sheet";
    dialog.setAttribute("aria-labelledby", "shutdownTitle");
    dialog.innerHTML = `<div class="dialog-panel"><p class="visually-hidden" role="status">${t("Chargement de la fin de journée…")}</p></div>`;
    document.body.appendChild(dialog);
    let moved = false;
    let busy = false;
    removeDialogOnClose(dialog);
    dialog.addEventListener("close", () => { if (moved) refresh({ quiet: true }); }, { once: true });
    dialog.showModal();

    let tasks;
    try { tasks = await recentTasks(); } catch (failure) { dialog.close(); toast(failure.message); return; }
    const now = new Date();
    const dayStart = startOfLocalDay(now).getTime();
    const pending = (task) => (task.status === "open" || task.status === "late") && task.due_at;
    const done = tasks.filter((task) => task.status === "done" && task.done_at && sameDay(task.done_at, now));
    // Still open today (overdue earlier today included); and overdue from earlier days, in their own group.
    let open = tasks.filter((task) => pending(task) && sameDay(task.due_at, now));
    let overdue = tasks.filter((task) => pending(task) && new Date(task.due_at).getTime() < dayStart);

    const pendingRow = (task) => `<li class="shutdown-row"><span class="shutdown-title">${esc(task.title)}</span><span class="shutdown-meta">${task.due_all_day ? t("Toute la journée") : sameDay(task.due_at, now) ? timeLabel(task.due_at) : dueLabel(task, { weekday: "short", day: "numeric", month: "short" })}</span><button class="btn btn-small" type="button" data-tomorrow="${Number(task.id)}" aria-label="${t("Reporter « {0} » à demain", [esc(task.title)])}">${t("→ demain")}</button></li>`;
    const section = (id, title, list, body) => `<section class="shutdown-group" aria-labelledby="${id}">
        <h3 id="${id}">${title} <span class="panel-count">${list.length}</span></h3>
        ${body}
      </section>`;
    const paint = () => {
      const left = open.length + overdue.length;
      const closing = left
        ? t("{0} ouvertes pour demain{1}. Bonne soirée.", [plural(left, "tâche reste", "tâches restent"), overdue.length ? t(" (dont {0} en retard)", [overdue.length]) : ""])
        : done.length
          ? t("Journée close : {0}. Bonne soirée.", [plural(done.length, "tâche faite", "tâches faites")])
          : t("Rien d’ouvert pour aujourd’hui. Bonne soirée.");
      const list = (items) => `<ul class="shutdown-list">${items.map(pendingRow).join("")}</ul>`;
      dialog.innerHTML = `<div class="dialog-panel">
        <header class="dialog-head"><div><h2 id="shutdownTitle">${t("Fin de journée")}</h2><p>${esc(capitalize(formatDay(now)))}</p></div><button class="btn btn-icon btn-quiet" type="button" data-close aria-label="${t("Fermer")}">${icons.close}<span>${t("Fermer")}</span></button></header>
        <div class="dialog-body shutdown-body">
          ${section("shutdownDoneHeading", t("Faites aujourd’hui"), done, done.length
            ? `<ul class="shutdown-list">${done.map((task) => `<li class="shutdown-row"><span class="shutdown-title">${esc(task.title)}</span><time class="shutdown-meta" datetime="${esc(task.done_at)}">${timeLabel(task.done_at)}</time></li>`).join("")}</ul>`
            : `<p class="shutdown-empty">${t("Rien de coché aujourd’hui pour l’instant.")}</p>`)}
          ${section("shutdownOpenHeading", t("Encore ouvertes"), open, open.length ? list(open) : `<p class="shutdown-empty">${t("Aucune tâche ouverte pour aujourd’hui.")}</p>`)}
          ${overdue.length ? section("shutdownOverdueHeading", t("En retard"), overdue, list(overdue)) : ""}
          ${left ? `<button class="btn" type="button" data-all-tomorrow>${t("Tout reporter à demain")}</button>` : ""}
          <p class="shutdown-close" role="status">${closing}</p>
        </div>
      </div>`;
    };

    const moveOne = async (task) => {
      await moveToTomorrow(task);
      moved = true;
      open = open.filter((entry) => entry.id !== task.id);
      overdue = overdue.filter((entry) => entry.id !== task.id);
    };
    dialog.addEventListener("click", async (event) => {
      if (event.target === dialog || event.target.closest("[data-close]")) { dialog.close(); return; }
      if (busy) return;
      const one = event.target.closest("[data-tomorrow]");
      const all = event.target.closest("[data-all-tomorrow]");
      if (!one && !all) return;
      busy = true;
      try {
        if (one) {
          const task = [...open, ...overdue].find((entry) => String(entry.id) === one.dataset.tomorrow);
          if (task) await moveOne(task);
        } else {
          const batch = open.length + overdue.length;
          const failures = [];
          for (const task of [...open, ...overdue]) {
            try { await moveOne(task); } catch (failure) { failures.push(failure.message); }
          }
          if (failures.length) toast(t("{0} pas pu être reportée : {1}", [plural(failures.length, "tâche n’a", "tâches n’ont"), failures[0]]));
          else toast(t("{0} à demain.", [plural(batch, "tâche reportée", "tâches reportées")]));
        }
      } catch (failure) {
        toast(failure.message);
      } finally {
        busy = false;
        paint();
      }
    });
    paint();
  }

