  async function openItem(id) {
    try {
      const detail = await api(`/api/items/${id}`);
      const item = detail.item;
      const dialog = document.createElement("dialog");
      dialog.className = "item-dialog";
      dialog.innerHTML = `<div class="dialog-panel">
        <header class="dialog-head"><div><h2>${esc(item.title)}</h2><p>${esc(item.category || t("À trier"))} · ${esc(kindLabel(item.kind))}${item.author ? ` · ${esc(item.author)}` : ""}</p></div><button class="btn btn-icon btn-quiet" type="button" aria-label="${t("Fermer")}" onclick="this.closest('dialog').close();this.closest('dialog').remove()">${icons.close}<span>${t("Fermer")}</span></button></header>
        <div class="dialog-body">
          <div class="prose doc-rendered" data-md>${esc(item.body_md || item.summary || t("Pas de contenu détaillé."))}</div>
          ${item.url ? `<p>${sourceLink(item.url)}</p>` : ""}
          ${detail.documents?.length ? `<h3 class="panel-title">${t("Documents")}</h3>${detail.documents.map((document) => `<p><a href="/api/documents/${Number(document.id)}/file" target="_blank" rel="noreferrer" title="${esc(document.title)}">${esc(docTitle(document.title))}</a> · ${docKindLabel(document)} ${t("· {0} Ko", [Math.round(document.size / 1024)])}</p>`).join("")}` : ""}
          ${detail.tasks?.length ? `<p class="panel-description">${t("Une tâche est déjà liée à cet élément.")}</p>` : `<button class="btn btn-primary" type="button" onclick="HelvyxUI.createTaskFromItem(${Number(item.id)});this.closest('dialog').close();this.closest('dialog').remove()">${icons.add}<span>${t("Créer une tâche depuis cet élément")}</span></button>`}
          <button class="btn btn-quiet" type="button" onclick="HelvyxUI.markRead(${Number(item.id)},this)">${t("Marquer comme lu")}</button>
          <button class="btn btn-quiet" type="button" onclick="HelvyxUI.addNote(${Number(item.id)})">${t("Ajouter une note")}</button>
        </div>
      </div>`;
      document.body.appendChild(dialog);
      hydrateMarkdown(dialog);
      dialog.addEventListener("click", (event) => {
        if (event.target === dialog) dialog.close();
      });
      removeDialogOnClose(dialog);
      dialog.showModal();
    } catch (failure) {
      toast(failure.message);
    }
  }

  async function markRead(id, button) {
    try {
      await api(`/api/items/${id}`, { method: "PATCH", body: JSON.stringify({ status: "read" }) });
      button.innerHTML = `${icons.check}<span>${t("Lu")}</span>`;
      button.disabled = true;
      toast(t("Élément marqué comme lu."));
      refresh();
    } catch (failure) {
      toast(failure.message);
    }
  }

  async function addNote(itemId) {
    const content = window.prompt(t("Note à associer à cet élément :"));
    if (!content?.trim()) return;
    try {
      await api("/api/notes", {
        method: "POST",
        body: JSON.stringify({ title: "Note", body_md: content.trim(), item_id: itemId }),
      });
      toast(t("Note enregistrée."));
    } catch (failure) {
      toast(failure.message);
    }
  }

