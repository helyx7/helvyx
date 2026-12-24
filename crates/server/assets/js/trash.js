  // ---------- Corbeille: deleted tasks/events, archived past events, done tasks ----------
  // Everything here can be taken back, except "Supprimer définitivement" and "Vider la corbeille" (both confirmed).
  async function viewTrash(seq = state.refreshSeq) {
    const page = document.getElementById("pageView");
    showSkeleton(page, t("Chargement de la corbeille"));
    // An older server has no trash route: show a plain note instead of an error page.
    const data = await optionalApi("/api/trash");
    if (seq !== state.refreshSeq) return; // a newer refresh owns the page
    if (!data) {
      page.innerHTML = `${pageHeader(t("Corbeille"), t("Retrouve ce que tu as supprimé, archivé ou terminé."))}
        <section class="panel"><div class="empty-state"><strong>${t("La corbeille n’est pas disponible.")}</strong><p>${t("Mets Helvyx à jour sur le serveur pour l’utiliser.")}</p></div></section>`;
      return;
    }
    const deleted = [
      ...(data.tasks || []).map((task) => ({ kind: "task", item: task })),
      ...(data.events || []).map((event) => ({ kind: "event", item: event })),
      ...(data.items || []).map((item) => ({ kind: "item", item })),
    ];
    const archived = data.archived || [];
    const done = data.done || [];
    const days = Number(data.purge_days) || 30;
    setBadge("trash", deleted.length);
    const trashRow = ({ kind, item }) => `<article class="trash-row" data-trash-kind="${kind}" data-trash-id="${Number(item.id)}">
      <div class="trash-copy">
        <div class="trash-title">${esc(item.title)}</div>
        <div class="trash-meta"><span class="tag">${kind === "task" ? t("Tâche") : kind === "item" ? t("Boîte de réception") : t("Événement")}</span>${item.trashed_at ? `<time datetime="${esc(item.trashed_at)}">${t("Supprimé le {0}", [esc(formatDate(item.trashed_at))])}</time>` : ""}</div>
      </div>
      <div class="trash-actions">
        <button class="btn btn-small" type="button" data-trash-action="restore">${t("Restaurer")}</button>
        <button class="btn btn-small btn-quiet source-remove" type="button" data-trash-action="purge">${t("Supprimer définitivement")}</button>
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
        <div class="trash-title is-done">${esc(task.title)}</div>
        <div class="trash-meta"><span class="tag is-done">${t("Terminée")}</span>${task.done_at ? `<time datetime="${esc(task.done_at)}">${t("Le {0}", [esc(formatDate(task.done_at))])}</time>` : ""}</div>
      </div>
      <div class="trash-actions"><button class="btn btn-small" type="button" data-trash-action="reopen">${t("Rouvrir")}</button></div>
    </article>`;
    const section = (id, title, description, count, body, empty, action) => `<section class="panel" aria-labelledby="${id}">
      <header class="panel-header"><div><h2 class="panel-title" id="${id}">${title}</h2><p class="panel-description">${description}</p></div><span class="panel-count">${count}</span></header>
      ${count ? `<div class="list">${body}</div>` : emptyHtml(empty[0], empty[1], action[0], action[1])}
    </section>`;
    const actions = deleted.length
      ? `<button class="btn btn-quiet source-remove" type="button" data-trash-empty>${t("Vider la corbeille")}</button>`
      : "";
    page.innerHTML = `${pageHeader(t("Corbeille"), t("Retrouve ce que tu as supprimé, archivé ou terminé."), actions)}
      <p class="trash-note">${t("Les éléments supprimés partent définitivement après {0} jours.", [days])}</p>
      <div class="trash-sections">
        ${section("trashDeletedHeading", t("Supprimés"), t("Restaure-les, ou supprime-les pour de bon."), deleted.length,
          deleted.map(trashRow).join(""),
          [t("Rien dans la corbeille."), t("Les tâches et événements que tu supprimes arrivent ici.")], [t("Voir les tâches"), () => navigate("tasks")])}
        ${section("trashArchivedHeading", t("Événements archivés"), t("Passés et mis de côté. Ils ne sont plus dans l’agenda."), archived.length,
          archived.map(archivedRow).join(""),
          [t("Aucun événement archivé."), t("Un événement passé que tu archives reste ici.")], [t("Ouvrir l’agenda"), () => navigate("calendar")])}
        ${section("trashDoneHeading", t("Terminées"), t("Tâches terminées qui ne sont plus dans les listes."), done.length,
          done.map(doneRow).join(""),
          [t("Aucune tâche terminée ici."), t("Une tâche terminée quitte les listes après le délai réglé, puis reste visible ici.")], [t("Voir les tâches"), () => navigate("tasks")])}
      </div>`;
    page.querySelectorAll("[data-trash-action]").forEach((button) => button.addEventListener("click", () => {
      const row = button.closest("[data-trash-id]");
      const kind = row.dataset.trashKind;
      const id = Number(row.dataset.trashId);
      const title = row.querySelector(".trash-title")?.textContent || "";
      const action = button.dataset.trashAction;
      if (action === "restore") restoreTrashItem(kind, id);
      else if (action === "reopen") reopenDoneTask(id);
      else if (action === "purge") purgeTrashItem(kind, id, title);
    }));
    page.querySelector("[data-trash-empty]")?.addEventListener("click", () => emptyTrash(deleted.length));
  }

  async function restoreTrashItem(kind, id) {
    try {
      await api(`/api/trash/${kind}/${id}/restore`, { method: "POST" });
      toast(kind === "task" ? t("Tâche restaurée.") : t("Élément restauré."));
      await refresh();
    } catch (failure) {
      toast(failure.message);
    }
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
      message: t("Cette action est définitive : rien ne pourra être restauré."),
      confirmLabel: t("Supprimer définitivement"),
    });
    if (!ok) return;
    try {
      await api(`/api/trash/${kind}/${id}`, { method: "DELETE" });
      toast(t("Supprimé définitivement."));
      await refresh();
    } catch (failure) {
      toast(failure.message);
    }
  }

  async function emptyTrash(count) {
    const ok = await confirmDialog({
      title: t("Vider la corbeille ?"),
      message: t("{0} partira{1} définitivement. Les événements archivés et les tâches terminées restent.", [plural(count, "élément supprimé", "éléments supprimés"), count > 1 ? "nt" : ""]),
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

