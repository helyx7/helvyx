  // ---------- Knowledge workspace: notes and documents in one list, one reader ----------
  const knowledgeTabs = () => [["all", t("Tout")], ["notes", t("Notes")], ["documents", t("Documents")], ["linked", t("Liés"), t("Liés à un événement")]];
  const docPath = (doc) => (doc.folder ? `${doc.folder}/${doc.title}` : doc.title);
  const docCategory = (doc) => doc.category || doc.module_label || "";
  // shortcut: the documents list carries no links of its own on an older server; then only documents named by an event-linked note count.
  const docLinked = (doc) => Boolean(doc.event_ids?.length) || notesUI.notes.some((note) => note.event_id && note.document_id === doc.id);

  // Documents the server finds for the search, by title or by text (value true: only by its text). When it cannot answer,
  // the page still compares the titles itself.
  async function loadDocMatches() {
    const query = notesUI.q.trim();
    const found = query ? await api(`/api/documents?q=${encodeURIComponent(query)}`).catch(() => []) : [];
    if (query === notesUI.q.trim()) notesUI.docMatches = new Map(found.map((doc) => [doc.id, Boolean(doc.in_text)]));
  }

  // The passage of each note and document found, by "kind:id". Without an answer, the rows keep their usual excerpt.
  async function loadPassages() {
    const query = notesUI.q.trim();
    const ask = (kind) => api(`/api/search?${new URLSearchParams({ q: query, kind, limit: 50 })}`).then((answer) => answer.results, () => []);
    const found = query ? (await Promise.all([ask("notes"), ask("documents")])).flat() : [];
    if (query === notesUI.q.trim()) notesUI.passages = new Map(found.map((hit) => [`${hit.kind}:${hit.id}`, passageOf(hit.snippet, query)]));
  }

  // Where the words of a search stand in a text, as [start, end]. Folding goes letter by letter, so the positions stay true.
  function wordRanges(text, query) {
    const folded = Array.from(text, (letter) => { const plain = fold(letter); return plain.length === letter.length ? plain : letter; }).join("");
    const whole = "(?![\\p{L}\\p{N}])";
    const words = fold(query).split(/[\s_]+/).filter(Boolean).sort((a, b) => b.length - a.length).map((word) => {
      const exact = (part) => part.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
      if (word.length === 1) return exact(word) + whole;
      // The server also finds the singular: only as a whole word, or « cours » would mark « courrier ».
      return word.length > 3 && /[sx]$/.test(word) ? `${exact(word)}|${exact(word.slice(0, -1))}${whole}` : exact(word);
    });
    return words.length ? [...folded.matchAll(new RegExp(`(?<![\\p{L}\\p{N}])(?:${words.join("|")})`, "gu"))].map((found) => [found.index, found.index + found[0].length]) : [];
  }

  // One line of text that starts shortly before the first word found.
  function passageOf(snippet, query) {
    const text = stripMarkdown(snippet).normalize("NFC");
    const at = wordRanges(text, query)[0]?.[0] ?? 0;
    const start = at > 40 ? Math.min(text.indexOf(" ", at - 30) + 1 || at, at) : 0;
    return `${start ? "… " : ""}${text.slice(start, start + 200)}`;
  }

  // Wraps the words found in <mark>. Only text nodes are written: what looks like HTML stays text.
  function markWords(node, query) {
    const text = node.textContent.normalize("NFC");
    const parts = [];
    let end = 0;
    for (const [from, to] of wordRanges(text, query)) {
      const mark = document.createElement("mark");
      mark.textContent = text.slice(from, to);
      parts.push(text.slice(end, from), mark);
      end = to;
    }
    if (parts.length) node.replaceChildren(...parts, text.slice(end));
  }

  const resultCount = (count) => (count ? plural(count, "résultat") : t("Aucun résultat."));

  // What the list shows for the current tab, category, search and sort. Pinned notes stay first.
  function knowledgeEntries() {
    const { filter, category, tag } = notesUI;
    const sort = notesSort();
    const query = fold(notesUI.q.trim());
    const words = query.split(/\s+/);
    const inTitle = ({ title, item }) => { const text = fold(`${title} ${item.title}`); return words.every((word) => text.includes(word)); };
    const notes = filter === "documents" ? [] : notesUI.notes
      .filter((note) => filter !== "linked" || note.event_id)
      .map((note) => ({ type: "note", item: note, title: note.title, category: note.category || "", date: note.updated_at, pinned: Boolean(note.pinned) }));
    // Tags exist only on notes, so a tag filter hides documents. The server already searched the notes.
    const docs = filter === "notes" || tag ? [] : notesUI.docs
      .filter((doc) => filter !== "linked" || docLinked(doc))
      .filter((doc) => !query || notesUI.docMatches.has(doc.id) || fold(`${doc.title} ${docTitle(doc.title)} ${doc.folder || ""} ${doc.description || ""} ${doc.module || ""} ${doc.module_label || ""}`).includes(query))
      .map((doc) => ({ type: "doc", item: doc, title: docTitle(doc.title), category: docCategory(doc), date: doc.created_at, pinned: false }));
    return [...notes, ...docs]
      .filter((entry) => !category || entry.category === category)
      .sort((a, b) => Number(b.pinned) - Number(a.pinned)
        // Best match: the words in the title, then the rest. Within each, the server's order: notes by rank, then the newest documents.
        || (sort === "rank" ? Number(inTitle(b)) - Number(inTitle(a)) : sort === "title" ? a.title.localeCompare(b.title, "fr") : String(b.date).localeCompare(String(a.date))));
  }

  function knowledgeRowHtml({ type, item, title, category, date, pinned }) {
    const note = type === "note";
    const passage = notesUI.q.trim() && notesUI.passages?.get(`${note ? "note" : "document"}:${item.id}`);
    const excerpt = passage || (note ? noteExcerpt(item.body_md) || t("Note vide") : item.description);
    const folder = note ? "" : String(item.folder || "").split("/").pop();
    const current = note ? item.id === notesUI.active : item.id === notesUI.doc;
    return `<button class="note-row" type="button" data-type="${type}" data-id="${Number(item.id)}" data-pattern="${categoryPattern(type, category)}" aria-current="${current}">
      <span class="note-row-title"${note ? "" : ` title="${esc(docPath(item))}"`}>${pinned ? `<span class="note-pin" role="img" aria-label="${t("Épinglée")}">${icons.pushpin}</span>` : ""}<span class="note-row-name">${esc(title)}</span></span>
      ${excerpt ? `<span class="note-row-excerpt${passage ? " is-passage" : ""}">${esc(excerpt)}</span>` : ""}
      <span class="note-row-meta">${notesUI.filter === "notes" ? "" : `<span class="doc-kind">${note ? t("Note") : docKindLabel(item)}</span>`}${!note && notesUI.docMatches.get(item.id) ? `<span>${t("Trouvé dans le texte")}</span>` : ""}${folder ? `<span class="note-row-folder">${esc(folder)}</span>` : ""}${category ? `<span class="tag">${esc(category)}</span>` : ""}${note ? noteTags(item).map((t) => `<span class="tag">${esc(t)}</span>`).join("") : ""}${note ? "" : `<span>${formatBytes(item.size)}</span>`}<span>${esc(formatDate(date, { dateOnly: true }))}</span></span>
    </button>`;
  }

  function knowledgeListHtml() {
    const entries = knowledgeEntries();
    if (entries.length) return entries.map(knowledgeRowHtml).join("");
    return notesUI.q || notesUI.tag || notesUI.category || notesUI.filter === "linked"
      ? emptyHtml(t("Rien ne correspond"), t("Essaie un autre mot ou retire un filtre."))
      : emptyHtml(t("Rien ici pour l’instant"), t("Crée une note, ou ajoute un dossier de documents."), t("Ajouter une source"), () => openInstallerWizard("fichiers"), vignette("book"));
  }

  function eventOptions(note) {
    const events = [...notesUI.events].sort((a, b) => String(a.start_at).localeCompare(String(b.start_at)));
    if (note.event_id && !events.some((event) => event.id === note.event_id)) events.push({ id: note.event_id, title: note.event_title || t("Événement lié"), start_at: null });
    return `<option value="">${t("Aucun")}</option>${events.map((event) => `<option value="${Number(event.id)}" ${event.id === note.event_id ? "selected" : ""}>${esc(event.title)}${event.start_at ? ` · ${esc(formatDate(event.start_at, { dateOnly: true }))}` : ""}</option>`).join("")}`;
  }

  function noteChipsHtml(note) {
    return `${note.event_id ? linkChip("event", note.event_id, note.event_title || t("Événement lié")) : ""}${note.document_id ? linkChip("doc", note.document_id, docTitle(note.document_title) || t("Document lié")) : ""}`;
  }
  function paintNoteChips(note) {
    const box = document.getElementById("noteChips");
    if (box && note && document.querySelector(`.note-editor[data-id="${note.id}"]`)) box.innerHTML = noteChipsHtml(note);
  }

  function noteEditorHtml(note) {
    if (!note) return emptyHtml(t("Choisis une note ou un document"), t("Ou crée une note avec « Nouvelle note »."), t("Nouvelle note"), () => document.getElementById("noteNew")?.click(), "", "note-empty");
    return `<div class="note-editor" data-id="${Number(note.id)}" data-pattern="${categoryPattern("note", note.category)}">
      <div class="note-editor-bar">
        <button class="btn btn-quiet note-back" type="button" id="noteBack">${t("← Liste")}</button>
        <span class="note-status" id="noteStatus" role="status" aria-live="polite">${t("Enregistré")}</span>
      </div>
      <div id="noteConflict"></div>
      <div id="noteWaiting"></div>
      <label class="visually-hidden" for="noteTitle">${t("Titre")}</label>
      <input id="noteTitle" class="note-title-input" maxlength="160" value="${note.title === "Sans titre" ? "" : esc(note.title)}" placeholder="${t("Sans titre")}">
      <div class="form-grid note-meta-fields">
        <label class="form-field note-tags-field">${t("Étiquettes")}<input id="noteTags" class="note-tags-input" maxlength="840" value="${esc(noteTags(note).join(", "))}" placeholder="${t("Étiquettes, séparées par des virgules")}"></label>
        <label class="form-field">${t("Catégorie")}<select id="noteCategory"><option value="">${t("Aucune")}</option>${allCategories(note.category).map((name) => `<option value="${esc(name)}" ${name === note.category ? "selected" : ""}>${esc(name)}</option>`).join("")}</select></label>
        <label class="form-field">${t("Événement lié")}<select id="noteEvent">${eventOptions(note)}</select></label>
      </div>
      <div class="link-chips" id="noteChips">${noteChipsHtml(note)}</div>
      <div class="note-tools">
        <div class="note-tabs" role="tablist" aria-label="${t("Lire ou modifier")}">
          <button type="button" role="tab" id="noteTabPreview" data-note-tab="preview" aria-controls="notePreview" aria-selected="${notesUI.tab === "preview"}" tabindex="${notesUI.tab === "preview" ? 0 : -1}">${t("Lire")}</button>
          <button type="button" role="tab" id="noteTabWrite" data-note-tab="write" aria-controls="noteWrite" aria-selected="${notesUI.tab === "write"}" tabindex="${notesUI.tab === "write" ? 0 : -1}">${t("Modifier")}</button>
        </div>
        <button class="btn btn-small btn-quiet note-pin-toggle" type="button" id="notePin" aria-pressed="${note.pinned ? "true" : "false"}">${icons.pushpin}<span>${note.pinned ? t("Épinglée") : t("Épingler")}</span></button>
        <button class="btn btn-small btn-quiet source-remove" type="button" id="noteDelete">${t("Supprimer")}</button>
      </div>
      <div class="note-panes" data-tab="${notesUI.tab}">
        <div id="noteWrite" class="note-write" role="tabpanel" aria-labelledby="noteTabWrite"><textarea id="noteBody" class="note-body-input" spellcheck="true" aria-label="${t("Contenu en Markdown")}" placeholder="${t("Écris en Markdown. [[Titre]] relie une autre note.")}">${esc(note.body_md)}</textarea></div>
        <div id="notePreview" class="note-preview obsidian-doc doc-rendered" role="tabpanel" aria-labelledby="noteTabPreview"></div>
      </div>
      <section class="note-backlinks" id="noteBacklinks" aria-label="${t("Mentionné dans")}"></section>
    </div>`;
  }

  // Reader for one document, inside the workspace. .md and other previews come sanitized from the server.
  async function openDocReader(main, doc) {
    const kind = documentKind(doc);
    const title = docTitle(doc.title);
    const fileUrl = `/api/documents/${Number(doc.id)}/file`;
    const category = docCategory(doc);
    const related = (doc.related || []).map((item) => `<li><strong>${esc(item.title)}</strong><span>${esc(item.excerpt || "")}</span></li>`).join("");
    const chips = [
      ...(doc.event_ids || []).map((id) => linkChip("event", id, notesUI.events.find((event) => event.id === id)?.title || t("Événement lié"))),
      ...notesUI.notes.filter((note) => note.document_id === doc.id).map((note) => linkChip("note", note.id, note.title)),
    ].join("");
    main.innerHTML = `<article class="knowledge-doc" data-doc="${Number(doc.id)}" data-pattern="${categoryPattern("doc", category)}">
      <div class="note-editor-bar"><button class="btn btn-quiet note-back" type="button" data-back>${t("← Liste")}</button></div>
      <header class="doc-viewer-head">
        <h2 title="${esc(docPath(doc))}">${esc(title)}</h2>
        <p class="doc-facts"><span class="doc-kind">${docKindLabel(doc)}</span><span>${formatBytes(doc.size)}</span><span>${formatDate(doc.created_at, { dateOnly: true, year: "numeric" })}</span>${category ? `<span>${esc(category)}</span>` : ""}${doc.folder ? `<span>${esc(doc.folder.split("/").join(" › "))}</span>` : ""}</p>
        ${title === doc.title ? "" : `<p class="doc-file"><span class="visually-hidden">${t("Fichier")} : </span>${esc(doc.title)}</p>`}
        <div class="doc-viewer-actions">
          <a class="btn btn-small" href="${fileUrl}" target="_blank" rel="noopener noreferrer">${t("Ouvrir le fichier")}</a>
          <a class="btn btn-small" href="${fileUrl}?download=1" rel="noreferrer">${t("Télécharger")}</a>
          <button class="btn btn-small btn-quiet" type="button" data-doc-task>${t("Créer une tâche")}</button>
        </div>
      </header>
      ${chips ? docFold(t("Liens"), `<div class="link-chips">${chips}</div>`) : ""}
      <div class="doc-viewer-body"><p class="doc-preview-loading">${t("Chargement de l’aperçu…")}</p></div>
      ${related ? `<footer class="doc-viewer-foot"><h3 class="panel-title">${t("Références")}</h3><ul class="doc-related">${related}</ul></footer>` : ""}
    </article>`;
    main.querySelector("[data-doc-task]").addEventListener("click", () => {
      if (doc.item_id) createTaskFromItem(doc.item_id);
      else openTaskComposer({ title, due_at: "", category });
    });
    const body = main.querySelector(".doc-viewer-body");
    if (kind === "pdf" || kind === "image") return renderDocBody(body, doc, { kind }, fileUrl);
    try {
      const view = await api(`/api/documents/${Number(doc.id)}/view`);
      if (body.isConnected) renderDocBody(body, doc, view, fileUrl);
    } catch (failure) {
      if (body.isConnected) body.innerHTML = `<p class="doc-note">${t("Aperçu indisponible : {0}", [esc(failure.message)])}</p>`;
    }
  }

  async function viewKnowledge(seq = state.refreshSeq) {
    const page = document.getElementById("pageView");
    showSkeleton(page, t("Chargement de tes notes et documents"));
    await flushNoteSave();
    const settings = await optionalApi("/api/notes/settings");
    if (settings) { notesUI.settings = settings; if (!notesUI.sortTouched) notesUI.sort = settings.sort; }
    const [docs, events] = await Promise.all([api("/api/documents"), api("/api/events").catch(() => []), loadNotesList(), loadCategories(), loadDocMatches(), loadPassages()]);
    if (seq !== state.refreshSeq) return; // a newer refresh owns the page
    state.documents = notesUI.docs = docs;
    notesUI.events = events;
    if (!notesUI.notes.some((n) => n.id === notesUI.active)) notesUI.active = null;
    if (!docs.some((doc) => doc.id === notesUI.doc)) notesUI.doc = null;
    const hasActive = () => notesUI.active != null || notesUI.doc != null;
    page.innerHTML = `${pageHeader(t("Notes &amp; Docs"), `${plural(notesUI.notes.length, "note")} · ${plural(docs.length, "document")}`)}
      <div class="knowledge-shell notes-layout${hasActive() ? " has-active" : ""}" id="knowledgeView">
        <section class="notes-side" aria-label="${t("Liste des notes et documents")}">
          <div class="search-bar">${icons.search}<label class="visually-hidden" for="noteSearch">${t("Rechercher")}</label><input id="noteSearch" type="search" value="${esc(notesUI.q)}" placeholder="${t("Rechercher…")}"></div>
          <div class="docs-filters knowledge-tabs" role="group" aria-label="${t("Type de contenu")}" id="knowledgeTabs"></div>
          <div class="notes-filters">
            <div class="docs-filters knowledge-categories" role="group" aria-label="${t("Filtrer par catégorie")}" id="knowledgeCategories"></div>
            <label class="docs-sort"><span>${t("Trier")}</span><select id="noteSort"><option value="rank">${t("Pertinence")}</option><option value="updated">${t("Récents")}</option><option value="title">${t("Titre A–Z")}</option></select></label>
            <div class="docs-filters" role="group" aria-label="${t("Filtrer par étiquette")}" id="noteTagFilters"></div>
          </div>
          <button type="button" id="noteNew" hidden></button><!-- pressed by « Nouveau » in the header (primaryAction) -->
          <p class="visually-hidden" id="noteCount" role="status" aria-live="polite"></p>
          <div class="note-list" id="noteList"></div>
          ${rollmenu("note-settings", t("Réglages des notes"), `
            <label class="form-field">${t("Tri par défaut")}<select id="noteDefaultSort"><option value="updated"${notesUI.settings.sort === "updated" ? " selected" : ""}>${t("Récentes")}</option><option value="title"${notesUI.settings.sort === "title" ? " selected" : ""}>${t("Titre A–Z")}</option></select></label>
            <label class="form-field">${t("Modèle d’une nouvelle note")}<textarea id="noteTemplate" rows="5" placeholder="${t("## Contexte&#10;&#10;## Idées")}">${esc(notesUI.settings.template)}</textarea></label>
            <button class="btn" type="button" id="noteSettingsSave">${t("Enregistrer")}</button>`)}
        </section>
        <section class="notes-main" id="noteMain" aria-label="${t("Élément ouvert")}"></section>
      </div>`;
    const list = document.getElementById("noteList");
    const main = document.getElementById("noteMain");
    const layout = document.getElementById("knowledgeView");
    const paintList = () => {
      if (!list || !list.isConnected) return; // the page was left while the search was running
      list.innerHTML = knowledgeListHtml();
      const query = notesUI.q.trim();
      if (query) list.querySelectorAll(".note-row-name, .note-row-excerpt").forEach((node) => markWords(node, query));
      document.getElementById("noteCount").textContent = query ? resultCount(list.querySelectorAll(".note-row").length) : "";
      const sort = document.getElementById("noteSort");
      sort.options[0].hidden = sort.options[0].disabled = !notesUI.q.trim(); // only a search has a best match
      sort.value = notesSort();
      const tab = (attr, value, label, pressed, full = "") => `<button class="filter-tab" type="button"${full ? ` aria-label="${full}" title="${full}"` : ""} data-${attr}="${esc(value)}" aria-pressed="${pressed}">${label}</button>`;
      document.getElementById("knowledgeTabs").innerHTML = knowledgeTabs().map(([key, label, full]) => tab("kfilter", key, label, key === notesUI.filter, full)).join("");
      const categories = [...new Set([notesUI.category, ...(notesUI.filter === "documents" ? [] : notesUI.notes.map((note) => note.category)), ...(notesUI.filter === "notes" ? [] : notesUI.docs.map(docCategory))].filter(Boolean))].sort((a, b) => a.localeCompare(b, "fr"));
      document.getElementById("knowledgeCategories").innerHTML = categories.map((name) => tab("category", name, esc(name), name === notesUI.category)).join("");
      document.getElementById("noteTagFilters").innerHTML = (notesUI.filter === "documents" && !notesUI.tag ? [] : notesUI.tags).map(({ tag, count }) => tab("tag", tag, `${esc(tag)} <span>${count}</span>`, tag === notesUI.tag)).join("");
    };
    const reload = async () => { await Promise.all([loadNotesList(), loadDocMatches(), loadPassages()]); paintList(); };
    const markCurrent = () => list.querySelectorAll(".note-row").forEach((row) => row.setAttribute("aria-current", String(Number(row.dataset.id) === (row.dataset.type === "note" ? notesUI.active : notesUI.doc))));
    const close = () => {
      notesUI.active = null;
      notesUI.doc = null;
      main.innerHTML = noteEditorHtml(null);
      layout.classList.remove("has-active");
      markCurrent();
    };
    const open = async (id) => { await flushNoteSave(); paint(id); };
    const paint = (id) => {
      const held = notesUI.notes.find((n) => n.id === id);
      if (!held) return close();
      // The page may have taken a waiting draft since the list was read: what is shown is what a key press adds to.
      const note = withDraft(held);
      notesUI.active = id;
      notesUI.doc = null;
      notesUI.tagError = "";
      const draft = notesUI.drafts.get(id);
      notesUI.base = draft?.base ?? notesUI.server.get(id);
      main.innerHTML = noteEditorHtml(note);
      layout.classList.add("has-active");
      markCurrent();
      wireEditor(note);
      paintNoteWaiting();
      if (draft?.conflict) paintNoteConflict(draft);
      else if (draft) setNoteStatus(id, t("Non enregistré"));
    };
    notesUI.reload = reload;
    notesUI.paint = paint;
    notesUI.show = async (id) => { await reload(); await open(id); };
    const openDoc = async (id) => {
      await flushNoteSave();
      const doc = notesUI.docs.find((entry) => entry.id === id);
      if (!doc) return close();
      notesUI.doc = id;
      notesUI.active = null;
      layout.classList.add("has-active");
      markCurrent();
      await openDocReader(main, doc);
    };
    const wireEditor = (note) => {
      const body = document.getElementById("noteBody");
      const title = document.getElementById("noteTitle");
      const tags = document.getElementById("noteTags");
      const refreshPreview = () => { clearTimeout(notesUI.previewTimer); notesUI.previewTimer = setTimeout(() => renderNotePreview(body.value), 250); };
      title.addEventListener("input", () => queueNoteSave(note.id, { title: title.value }));
      body.addEventListener("input", () => { queueNoteSave(note.id, { body_md: body.value }); refreshPreview(); });
      tags.addEventListener("input", () => {
        const parsed = parseNoteTags(tags.value);
        notesUI.tagError = parsed.error || "";
        if (parsed.error) {
          const status = document.getElementById("noteStatus");
          if (status) status.textContent = t("Étiquettes non enregistrées : {0}", [parsed.error]);
          return;
        }
        queueNoteSave(note.id, { tags: parsed.tags });
      });
      tags.addEventListener("change", async () => { await flushNoteSave(); await reload(); });
      const saveChoice = async (patch) => { queueNoteSave(note.id, patch); await flushNoteSave(); paintList(); };
      document.getElementById("noteCategory").addEventListener("change", (event) => {
        main.querySelector(".note-editor").dataset.pattern = categoryPattern("note", event.target.value);
        saveChoice({ category: event.target.value });
      });
      document.getElementById("noteEvent").addEventListener("change", (event) => saveChoice({ event_id: Number(event.target.value) || null }));
      document.getElementById("notePin").addEventListener("click", async () => {
        const pinned = !notesUI.notes.find((n) => n.id === note.id)?.pinned;
        queueNoteSave(note.id, { pinned });
        await flushNoteSave();
        await reload();
        await open(note.id);
      });
      document.getElementById("noteBack").addEventListener("click", async () => { await flushNoteSave(); await reload(); close(); keepNoteDrafts(); });
      document.getElementById("noteDelete").addEventListener("click", async () => {
        const ok = await confirmDialog({ title: t("Supprimer « {0} » ?", [title.value || t("Sans titre")]), message: t("La note sera supprimée définitivement."), confirmLabel: t("Supprimer") });
        if (!ok) return;
        try {
          clearTimeout(notesUI.saveTimer);
          await api(`/api/notes/${note.id}`, { method: "DELETE" });
          dropDraft(note.id);
          toast(t("Note supprimée."));
          close();
          await reload();
        } catch (failure) { toast(failure.message); }
      });
      bindNoteTabs(main, (tab) => {
        notesUI.tab = tab;
        document.querySelector(".note-panes").dataset.tab = tab;
        if (tab === "preview") renderNotePreview(body.value);
      });
      renderNotePreview(body.value);
      loadBacklinks(note.id);
    };
    // Notes that link to this one. Loaded when the note opens; a late answer for another note is dropped.
    const loadBacklinks = async (id) => {
      try {
        const { notes: found } = await api(`/api/notes/${id}/backlinks`);
        const panel = document.getElementById("noteBacklinks");
        if (!panel || notesUI.active !== id) return;
        if (!found.length) return; // an empty panel is not shown
        panel.innerHTML = `<h3 class="panel-title">${t("Mentionné dans")}</h3>
          <ul class="note-backlink-list">${found.map((n) => `<li><button class="note-backlink" type="button" data-id="${Number(n.id)}">${esc(n.title)}</button></li>`).join("")}</ul>`;
        panel.addEventListener("click", (event) => {
          const button = event.target.closest("[data-id]");
          if (button) open(Number(button.dataset.id));
        });
      } catch { /* the panel stays empty */ }
    };
    paintList();
    main.addEventListener("click", (event) => { if (event.target.closest("[data-back]")) close(); });
    if (notesUI.active != null) await open(notesUI.active);
    else if (notesUI.doc != null) await openDoc(notesUI.doc);
    else main.innerHTML = noteEditorHtml(null);
    let newTimer;
    list.addEventListener("click", (event) => {
      const row = event.target.closest(".note-row");
      if (!row) return;
      notesUI.tab = "preview";
      main.classList.add("is-new");
      clearTimeout(newTimer); // the row before must not end the motion of this one
      newTimer = setTimeout(() => main.classList.remove("is-new"), 600);
      (row.dataset.type === "doc" ? openDoc : open)(Number(row.dataset.id));
    });
    document.getElementById("knowledgeTabs").addEventListener("click", (event) => {
      const button = event.target.closest("[data-kfilter]");
      if (!button) return;
      notesUI.filter = button.dataset.kfilter;
      // Documents have no tags: a tag chosen before would leave an empty list.
      if (notesUI.filter === "documents" && notesUI.tag) { notesUI.tag = ""; return reload(); }
      paintList();
    });
    document.getElementById("knowledgeCategories").addEventListener("click", (event) => {
      const button = event.target.closest("[data-category]");
      if (!button) return;
      notesUI.category = notesUI.category === button.dataset.category ? "" : button.dataset.category;
      paintList();
    });
    document.getElementById("noteTagFilters").addEventListener("click", async (event) => {
      const button = event.target.closest("[data-tag]");
      if (!button) return;
      notesUI.tag = notesUI.tag === button.dataset.tag ? "" : button.dataset.tag;
      await reload();
    });
    let searchTimer;
    document.getElementById("noteSearch").addEventListener("input", (event) => {
      clearTimeout(searchTimer);
      searchTimer = setTimeout(async () => { notesUI.q = event.target.value; await reload(); }, 220);
    });
    document.getElementById("noteSort").addEventListener("change", async (event) => {
      if (notesUI.q.trim()) notesUI.searchSort = event.target.value;
      else { notesUI.sort = event.target.value; notesUI.sortTouched = true; }
      await reload();
    });
    document.getElementById("noteNew").addEventListener("click", async () => {
      try {
        await flushNoteSave();
        const note = await api("/api/notes", { method: "POST", body: JSON.stringify({ title: "", body_md: notesUI.settings.template || "", category: notesUI.category }) });
        notesUI.q = ""; notesUI.tag = "";
        if (notesUI.filter !== "all") notesUI.filter = "notes";
        document.getElementById("noteSearch").value = "";
        await reload();
        notesUI.tab = "write";
        await open(note.id);
        document.getElementById("noteTitle")?.focus();
      } catch (failure) { toast(failure.message); }
    });
    document.getElementById("noteSettingsSave").addEventListener("click", async () => {
      try {
        notesUI.settings = await api("/api/notes/settings", { method: "PUT", body: JSON.stringify({ sort: document.getElementById("noteDefaultSort").value, template: document.getElementById("noteTemplate").value }) });
        toast(t("Réglages enregistrés."));
      } catch (failure) { toast(failure.message); }
    });
  }

