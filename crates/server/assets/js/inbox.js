  // ---------- Boîte de réception: tri jusqu'à zéro (#24) ----------
  // Only what is new or read and not sorted yet. Each item leaves through Lu / Tâche / Planifier / Archiver / Corbeille.
  // Keys (no input focused): e archive, t task, # trash, j/k move, x select.
  const inbox = { items: [], selected: new Set(), active: null, index: 0 };
  const inboxWide = () => !PHONE.matches;

  const INBOX_ACTIONS = {
    read: { label: t("Lu"), done: t("Marqué comme lu.") },
    task: { label: t("Créer une tâche"), done: t("Tâche créée.") },
    plan: { label: t("Planifier"), done: t("Tâche planifiée.") },
    archive: { label: t("Archiver"), done: t("Archivé."), undo: true },
    trash: { label: t("Corbeille"), done: t("Mis à la corbeille."), undo: true },
  };

  function inboxTargets() {
    if (inbox.selected.size) return [...inbox.selected];
    return inbox.active != null ? [inbox.active] : [];
  }

  async function inboxAct(action, extra = {}, ids = inboxTargets()) {
    if (!ids.length) return toast(t("Choisis d’abord un élément."));
    const meta = INBOX_ACTIONS[action];
    // On screen the rows are grouped by source, so "next" is read from the page: the first row left after the last one treated.
    const rows = [...document.querySelectorAll(".inbox-row")].map((row) => Number(row.dataset.id));
    const last = rows.findLastIndex((id) => ids.includes(id));
    const next = rows.slice(last + 1)[0] ?? rows.filter((id) => !ids.includes(id)).at(-1);
    try {
      await api("/api/inbox/action", { method: "POST", body: JSON.stringify({ ids, action, ...extra }) });
      // Keep the cursor where it was: the next item slides into place.
      ids.forEach((id) => inbox.selected.delete(id));
      inbox.active = inboxWide() ? next ?? null : null;
      document.querySelector("dialog.inbox-sheet")?.close();
      const undo = meta.undo ? { label: t("Annuler|undo"), run: async () => {
        try { await api("/api/inbox/action", { method: "POST", body: JSON.stringify({ ids, action: "restore" }) }); await refresh(); } catch (failure) { toast(failure.message); }
      } } : null;
      toast(ids.length > 1 ? `${meta.done.replace(/\.$/, "")} (${ids.length}).` : meta.done, undo);
      await refresh();
      // The list was drawn again: the keyboard goes on from the next row, or from the page when nothing is left.
      if (state.view === "inbox" && !document.querySelector("dialog[open]")) (document.querySelector(`.inbox-row[data-id="${next}"] .inbox-open`) || document.getElementById("pageView"))?.focus();
    } catch (failure) {
      toast(failure.message);
    }
  }

  function inboxPlan(ids = inboxTargets()) {
    if (!ids.length) return toast(t("Choisis d’abord un élément."));
    const tomorrow = new Date();
    tomorrow.setDate(tomorrow.getDate() + 1);
    const iso = (d) => `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, "0")}-${String(d.getDate()).padStart(2, "0")}`;
    const dialog = document.createElement("dialog");
    dialog.className = "item-dialog inbox-plan";
    dialog.setAttribute("aria-label", t("Planifier"));
    dialog.innerHTML = `<form method="dialog" class="dialog-panel">
      <header class="dialog-head"><div><h2>${t("Planifier")}</h2><p>${t("{0} → tâche avec échéance", [plural(ids.length, "élément")])}</p></div></header>
      <div class="dialog-body">
        <label class="form-field">${t("Pour le jour")}<input type="date" name="day" value="${iso(tomorrow)}" required></label>
        <div class="inbox-quick">
          <button class="btn btn-small" type="button" data-days="0">${t("Aujourd’hui")}</button>
          <button class="btn btn-small" type="button" data-days="1">${t("Demain")}</button>
          <button class="btn btn-small" type="button" data-days="7">${t("Dans 7 jours")}</button>
        </div>
        <div class="inbox-plan-foot"><button class="btn btn-quiet" type="button" data-cancel>${t("Annuler")}</button><button class="btn btn-primary" type="submit">${t("Planifier")}</button></div>
      </div></form>`;
    document.body.appendChild(dialog);
    const input = dialog.querySelector("input");
    dialog.querySelectorAll("[data-days]").forEach((b) => b.addEventListener("click", () => {
      const d = new Date();
      d.setDate(d.getDate() + Number(b.dataset.days));
      input.value = iso(d);
    }));
    dialog.querySelector("[data-cancel]").addEventListener("click", () => dialog.close());
    dialog.addEventListener("submit", () => { if (input.value) inboxAct("plan", { due_date: input.value }, ids); });
    removeDialogOnClose(dialog);
    dialog.showModal();
    input.focus();
  }

  function inboxPreview(item) {
    const body = item.body_md || item.summary || t("Pas de contenu détaillé.");
    const unread = item.status === "new";
    return `<article class="inbox-preview" data-preview="${Number(item.id)}">
      <header><h2 class="inbox-preview-title">${esc(item.title)}</h2>
        <p class="inbox-preview-meta">${esc(item.source_name || t("Autres"))} · ${esc(kindLabel(item.kind))}${item.author ? ` · ${esc(item.author)}` : ""} · ${esc(formatDate(item.fetched_at))}${item.due_at ? ` ${t("· échéance {0}", [esc(formatDate(item.due_at))])}` : ""}</p></header>
      <div class="prose doc-rendered inbox-preview-body" data-md>${esc(body)}</div>
      ${item.url ? `<p>${sourceLink(item.url)}</p>` : ""}
      <div class="inbox-actions pane-actions">
        ${unread ? `<button class="btn" type="button" data-act="read">${t("Lu")}</button>` : ""}
        <button class="btn" type="button" data-act="task">${t("Créer une tâche")}</button>
        <button class="btn" type="button" data-act="plan">${t("Planifier")}</button>
        <button class="btn" type="button" data-act="archive">${t("Archiver")}</button>
        <button class="btn btn-quiet" type="button" data-act="trash">${t("Corbeille")}</button></div>
    </article>`;
  }

  async function viewInbox(seq = state.refreshSeq) {
    const page = document.getElementById("pageView");
    showSkeleton(page, t("Chargement de la boîte de réception"));
    const [data, events] = await Promise.all([api("/api/inbox"), cockpitEvents()]);
    if (seq !== state.refreshSeq) return; // a newer refresh owns the page
    // In the order of the screen: the rows are grouped by source, so the first one and j/k follow what is seen.
    const place = new Map(data.sources.map((src, index) => [src.id, index]));
    inbox.items = [...data.items].sort((a, b) => (place.get(a.source_id ?? null) ?? 0) - (place.get(b.source_id ?? null) ?? 0));
    setBadge("inbox", data.counts.new);
    const ids = new Set(inbox.items.map((i) => i.id));
    inbox.selected = new Set([...inbox.selected].filter((id) => ids.has(id)));
    if (!ids.has(inbox.active)) inbox.active = inbox.items.length && inboxWide() ? inbox.items[Math.min(inbox.index, inbox.items.length - 1)].id : null;
    const sub = data.counts.total
      ? t("{0} · {1} à trier", [plural(data.counts.new, "nouveau", "nouveaux"), plural(data.counts.total, "élément")])
      : "";
    if (!data.counts.total) {
      page.innerHTML = `${pageHeader(t("Boîte de réception"), sub)}
        <section class="panel">${emptyHtml(t("Tout est trié"), t("Ce qui arrive de tes sources apparaîtra ici."), t("Voir les sources"), () => navigate("settings"), vignette("inbox"), "inbox-zero")}</section>`;
      return;
    }
    const groups = data.sources.map((src) => ({ src, rows: inbox.items.filter((i) => (i.source_id ?? null) === src.id) })).filter((g) => g.rows.length);
    const row = (item) => `<div class="inbox-row${item.status === "new" ? " is-new" : ""}" data-id="${Number(item.id)}">
        <label class="inbox-check"><input type="checkbox" ${inbox.selected.has(item.id) ? "checked" : ""} aria-label="${t("Choisir « {0} »", [esc(item.title)])}"></label>
        <button class="inbox-open" type="button" aria-current="${item.id === inbox.active}"><span class="inbox-title">${esc(item.title)}</span>
          <span class="inbox-meta">${item.status === "new" ? `<span class="tag is-new">${t("Nouveau")}</span>` : ""}<span class="tag">${esc(kindLabel(item.kind))}</span>${item.due_at ? `<span class="tag">${esc(formatDate(item.due_at, { dateOnly: true }))}</span>` : ""}<span>${esc(formatDate(item.fetched_at, { dateOnly: true }))}</span></span></button>
      </div>`;
    page.innerHTML = `${pageHeader(t("Boîte de réception"), sub)}
      <div class="inbox-bar" role="toolbar" aria-label="${t("Actions sur la sélection")}">
        <label class="inbox-all"><input type="checkbox" id="inboxAll" aria-label="${t("Tout choisir")}"><span id="inboxSel">${t("Tout choisir")}</span></label>
        <div class="inbox-actions">
          <button class="btn" type="button" data-act="read">${t("Lu")}</button>
          <button class="btn" type="button" data-act="task">${t("Créer une tâche")}</button>
          <button class="btn" type="button" data-act="plan">${t("Planifier")}</button>
          <button class="btn" type="button" data-act="archive">${t("Archiver")} <kbd>e</kbd></button>
          <button class="btn btn-quiet" type="button" data-act="trash">${t("Corbeille")} <kbd>#</kbd></button>
        </div>
      </div>
      <div class="inbox-layout">
        <div class="inbox-list">${groups.map((g) => `<section class="inbox-group" aria-label="${esc(g.src.name)}">
          <h3 class="inbox-group-title">${esc(g.src.name)} <span>${g.src.count}</span></h3>${g.rows.map(row).join("")}</section>`).join("")}</div>
        <aside class="inbox-side" aria-label="${t("Aperçu")}"><div class="pane" id="inboxSide" tabindex="0"></div></aside>
        ${dayPane(events)}
      </div>`;
    const side = document.getElementById("inboxSide");
    const find = (id) => inbox.items.find((i) => i.id === id);
    const sync = () => {
      page.querySelectorAll(".inbox-row").forEach((r) => {
        const id = Number(r.dataset.id);
        r.querySelector(".inbox-open").setAttribute("aria-current", String(id === inbox.active));
        r.querySelector("input").checked = inbox.selected.has(id);
      });
      const n = inbox.selected.size;
      document.getElementById("inboxSel").textContent = n ? plural(n, "choisi") : t("Tout choisir");
      document.getElementById("inboxAll").checked = n === inbox.items.length;
      const item = find(inbox.active);
      if (inboxWide()) { side.innerHTML = item ? inboxPreview(item) : `<p class="panel-description">${t("Choisis un élément pour le lire.")}</p>`; hydrateMarkdown(side); }
      inbox.index = Math.max(0, inbox.items.findIndex((i) => i.id === inbox.active));
    };
    // The buttons under an item that is read act on this item, whatever is ticked in the list.
    const previewAct = (event) => {
      const button = event.target.closest("[data-act]");
      if (!button) return;
      const id = Number(button.closest("[data-preview]").dataset.preview);
      button.closest("dialog")?.close();
      if (button.dataset.act === "plan") inboxPlan([id]); else inboxAct(button.dataset.act, {}, [id]);
    };
    side.addEventListener("click", previewAct);
    const openSheet = (item) => {
      document.querySelector("dialog.inbox-sheet")?.remove();
      const dialog = document.createElement("dialog");
      dialog.className = "sheet inbox-sheet";
      dialog.setAttribute("aria-label", item.title);
      dialog.innerHTML = `<div class="sheet-panel"><div class="sheet-body">${inboxPreview(item)}</div>
        <div class="inbox-sheet-foot"><button class="btn btn-quiet" type="button" data-close>${t("Fermer")}</button></div></div>`;
      document.body.appendChild(dialog);
      setupSheetDrag(dialog);
      hydrateMarkdown(dialog);
      dialog.querySelector("[data-close]").addEventListener("click", () => dialog.close());
      dialog.addEventListener("click", previewAct);
      removeDialogOnClose(dialog);
      dialog.showModal();
      if (item.status === "new") api("/api/inbox/action", { method: "POST", body: JSON.stringify({ ids: [item.id], action: "read" }) }).then(() => loadInboxCount()).catch(() => {});
    };
    page.querySelectorAll(".inbox-row").forEach((r) => {
      const id = Number(r.dataset.id);
      r.querySelector(".inbox-open").addEventListener("click", () => {
        inbox.active = id;
        sync();
        if (!inboxWide()) openSheet(find(id));
      });
      r.querySelector("input").addEventListener("change", (e) => {
        if (e.target.checked) inbox.selected.add(id); else inbox.selected.delete(id);
        sync();
      });
    });
    document.getElementById("inboxAll").addEventListener("change", (e) => {
      inbox.selected = e.target.checked ? new Set(inbox.items.map((i) => i.id)) : new Set();
      sync();
    });
    page.querySelectorAll(".inbox-bar [data-act]").forEach((b) => b.addEventListener("click", () => {
      if (b.dataset.act === "plan") inboxPlan(); else inboxAct(b.dataset.act);
    }));
    sync();
  }

  async function loadInboxCount() {
    const dashboard = await optionalApi("/api/dashboard").catch(() => null);
    if (dashboard && dashboard.inbox != null) setBadge("inbox", dashboard.inbox);
  }

  // Inbox keys; true when the key was used.
  function inboxKey(event) {
    if (event.key === "e") inboxAct("archive");
    else if (event.key === "t") inboxAct("task");
    else if (event.key === "#") inboxAct("trash");
    else if (event.key === "j" || event.key === "k") {
      if (!inbox.items.length) return false;
      const at = inbox.items.findIndex((i) => i.id === inbox.active);
      const next = Math.min(inbox.items.length - 1, Math.max(0, at + (event.key === "j" ? 1 : -1)));
      inbox.active = inbox.items[next].id;
      document.querySelectorAll(".inbox-row").forEach((r) => r.querySelector(".inbox-open").setAttribute("aria-current", String(Number(r.dataset.id) === inbox.active)));
      document.querySelector(`.inbox-row[data-id="${inbox.active}"]`)?.scrollIntoView({ block: "nearest" });
      const side = document.getElementById("inboxSide");
      if (side && inboxWide()) { side.innerHTML = inboxPreview(inbox.items[next]); hydrateMarkdown(side); }
      inbox.index = next;
    } else if (event.key === "x") {
      if (inbox.active == null) return false;
      if (inbox.selected.has(inbox.active)) inbox.selected.delete(inbox.active); else inbox.selected.add(inbox.active);
      const box = document.querySelector(`.inbox-row[data-id="${inbox.active}"] input`);
      if (box) box.checked = inbox.selected.has(inbox.active);
    } else return false;
    return true;
  }

