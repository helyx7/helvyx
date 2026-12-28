  // ---------- Corbeille: deleted tasks/events, deleted notes, archived past events, done and removed tasks ----------
  // Everything here can be taken back, except "Supprimer définitivement" and "Vider la corbeille" (both confirmed).
  async function viewTrash(seq = state.refreshSeq) {
    const page = document.getElementById("pageView");
    showSkeleton(page, t("Chargement de la corbeille"));
    // An older server has no trash route: show a plain note instead of an error page.
    // The trash route gives the tasks that have left the lists; the ones finished or removed since then are in the task list.
    const [data, recent, notes] = await Promise.all([optionalApi("/api/trash"), recentTasks(), optionalApi("/api/notes/deleted")]);
    if (seq !== state.refreshSeq) return; // a newer refresh owns the page
    if (!data) {
      page.innerHTML = `${pageHeader(t("Corbeille"), "")}
        <section class="panel"><div class="empty-state"><strong>${t("La corbeille n’est pas disponible")}</strong><p>${t("Mets Helvyx à jour sur le serveur pour l’utiliser.")}</p></div></section>`;
      return;
    }
    const deleted = [
      ...(data.tasks || []).map((task) => ({ kind: "task", item: task })),
      ...(data.events || []).map((event) => ({ kind: "event", item: event })),
      ...(data.items || []).map((item) => ({ kind: "item", item })),
    ];
    const archived = data.archived || [];
    const past = (status, older) => [...recent.filter((task) => task.status === status), ...(older || [])];
    const done = past("done", data.done);
    const removed = past("dismissed", data.dismissed);
    const days = Number(data.purge_days) || 30;
    setBadge("trash", deleted.length);
    const trashRow = ({ kind, item }) => `<article class="trash-row" data-trash-kind="${kind}" data-trash-id="${Number(item.id)}">
      <div class="trash-copy">
        <div class="trash-title">${esc(item.title)}</div>
        <div class="trash-meta"><span class="tag">${kind === "task" ? t("Tâche") : kind === "item" ? t("Boîte de réception") : t("Événement")}</span>${item.trashed_at ? `<time datetime="${esc(item.trashed_at)}">${t("Supprimé le {0}", [esc(formatDate(item.trashed_at))])}</time>` : ""}</div>
      </div>
      <div class="trash-actions">
        <button class="btn btn-small" type="button" data-trash-action="restore">${t("Restaurer")}</button>
        <button class="btn btn-small btn-danger" type="button" data-trash-action="purge">${t("Supprimer définitivement")}</button>
      </div>
    </article>`;
    const archivedRow = (event) => `<article class="trash-row" data-trash-kind="event" data-trash-id="${Number(event.id)}">
      <div class="trash-copy">
        <div class="trash-title">${esc(event.title)}</div>
        <div class="trash-meta"><span class="tag">${t("Événement archivé")}</span><time datetime="${esc(occStart(event))}">${esc(formatDate(occStart(event), event.all_day ? { dateOnly: true } : {}))}</time></div>
      </div>
      <div class="trash-actions"><button class="btn btn-small" type="button" data-trash-action="restore">${t("Restaurer")}</button></div>
    </article>`;
    const doneRow = (task) => `<article class="trash-row" data-trash-kind="task" data-trash-id="${Number(task.id)}">
      <div class="trash-copy">
        <div class="trash-title ${task.status === "done" ? "is-done" : ""}">${esc(task.title)}</div>
        <div class="trash-meta"><span class="tag is-done">${task.status === "done" ? t("Terminée") : t("Retirée")}</span>${task.done_at ? `<time datetime="${esc(task.done_at)}">${t("Le {0}", [esc(formatDate(task.done_at))])}</time>` : ""}</div>
      </div>
      <div class="trash-actions"><button class="btn btn-small" type="button" data-trash-action="reopen">${t("Rouvrir")}</button></div>
    </article>`;
    // A deleted note comes back from its history: its newest version, kept for its own number of days.
    const noteRow = (version) => `<article class="trash-row" data-trash-kind="note" data-trash-id="${Number(version.note_id)}" data-version="${Number(version.id)}">
      <div class="trash-copy">
        <div class="trash-title">${esc(noteTitle(version.title))}</div>
        <div class="trash-meta"><span class="tag">${t("Note")}</span><time datetime="${esc(version.saved_at)}">${t("Supprimée le {0}", [esc(formatDate(version.saved_at))])}</time><span>${t("Gardée jusqu’au {0}", [esc(formatDate(new Date(version.saved_at).getTime() + NOTE_KEPT_DAYS * 864e5, { dateOnly: true }))])}</span></div>
      </div>
      <div class="trash-actions">
        <button class="btn btn-small" type="button" data-trash-action="restore">${t("Restaurer|note")}</button>
        <button class="btn btn-small btn-danger" type="button" data-trash-action="purge">${t("Supprimer définitivement")}</button>
      </div>
    </article>`;
    // Only what holds something is shown; when nothing does, one message says so.
    const section = (id, title, items, row) => (items.length ? `<section class="panel" aria-labelledby="${id}">
      <header class="panel-header"><h2 class="panel-title" id="${id}">${title}</h2><span class="panel-count">${items.length}</span></header>
      <div class="list">${items.map(row).join("")}</div>
    </section>` : "");
    const sections = section("trashDeletedHeading", t("Supprimés"), deleted, trashRow)
      + section("trashNotesHeading", t("Notes supprimées"), notes || [], noteRow)
      + section("trashArchivedHeading", t("Événements archivés"), archived, archivedRow)
      + section("trashDoneHeading", t("Terminées"), done, doneRow)
      + section("trashRemovedHeading", t("Retirées"), removed, doneRow);
    const facts = deleted.length ? t("{0} · effacement après {1}", [plural(deleted.length, "élément supprimé", "éléments supprimés"), plural(days, "jour")]) : "";
    const actions = deleted.length
      ? `<button class="btn btn-danger" type="button" data-trash-empty>${t("Vider la corbeille")}</button>`
      : "";
    page.innerHTML = `${pageHeader(t("Corbeille"), facts, actions)}
      ${sections ? `<div class="trash-sections">${sections}</div>`
        : `<section class="panel">${emptyHtml(t("Rien dans la corbeille"), t("Les tâches et les événements que tu supprimes, archives ou termines arrivent ici. Une note supprimée y reste {0} jours.", [NOTE_KEPT_DAYS]), t("Voir les tâches"), () => navigate("tasks"), EMPTY_ART)}</section>`}`;
    page.querySelectorAll("[data-trash-action]").forEach((button) => button.addEventListener("click", () => {
      const row = button.closest("[data-trash-id]");
      const kind = row.dataset.trashKind;
      const id = Number(row.dataset.trashId);
      const title = row.querySelector(".trash-title")?.textContent || "";
      const action = button.dataset.trashAction;
      if (action === "restore") restoreTrashItem(kind, id, row.dataset.version);
      else if (action === "reopen") reopenDoneTask(id);
      else if (action === "purge") purgeTrashItem(kind, id, title);
    }));
    page.querySelector("[data-trash-empty]")?.addEventListener("click", () => emptyTrash(deleted.length));
  }

  async function restoreTrashItem(kind, id, version) {
    try {
      await api(kind === "note" ? `/api/notes/versions/${version}/restore` : `/api/trash/${kind}/${id}/restore`, { method: "POST" });
      toast(kind === "task" ? t("Tâche restaurée.") : kind === "note" ? t("La note est de retour dans Notes & Docs.") : t("Élément restauré."));
      await refresh();
      if (kind === "note") focusTrashNotes();
    } catch (failure) {
      toast(failure.message);
    }
  }

  // The row of the button pressed is gone: the next note takes the focus, or the title of the page.
  function focusTrashNotes() {
    const next = document.querySelector('[data-trash-kind="note"] button') || document.querySelector("#pageView h1");
    if (next?.tagName === "H1") next.tabIndex = -1;
    next?.focus({ preventScroll: true });
  }

  async function reopenDoneTask(id) {
    try {
      await api(`/api/tasks/${id}/action`, { method: "POST", body: JSON.stringify({ action: "reopen" }) });
      toast(t("Tâche rouverte."));
      await refresh();
    } catch (failure) {
      toast(failure.message);
    }
  }

  async function purgeTrashItem(kind, id, title) {
    const ok = await confirmDialog({
      title: t("Supprimer définitivement « {0} » ?", [title]),
      message: kind === "note" ? t("La note et tous ses anciens textes partent. Rien ne pourra être restauré.") : t("Cette action est définitive : rien ne pourra être restauré."),
      confirmLabel: t("Supprimer définitivement"),
    });
    if (!ok) return;
    try {
      await api(kind === "note" ? `/api/notes/${id}/versions` : `/api/trash/${kind}/${id}`, { method: "DELETE" });
      toast(t("Supprimé définitivement."));
      await refresh();
      if (kind === "note") focusTrashNotes();
    } catch (failure) {
      toast(failure.message);
    }
  }

  async function emptyTrash(count) {
    const ok = await confirmDialog({
      title: t("Vider la corbeille ?"),
      message: t("{0} partira{1} définitivement. Les notes supprimées, les événements archivés et les tâches terminées ou retirées restent.", [plural(count, "élément supprimé", "éléments supprimés"), count > 1 ? "nt" : ""]),
      confirmLabel: t("Vider la corbeille"),
    });
    if (!ok) return;
    try {
      const result = await api("/api/trash", { method: "DELETE" });
      toast(t("{0} supprimé{1} définitivement.", [plural(result.count ?? count, "élément"), (result.count ?? count) > 1 ? "s" : ""]));
      await refresh();
    } catch (failure) {
      toast(failure.message);
    }
  }

