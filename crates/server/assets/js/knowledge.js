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
      .map((note) => ({ type: "note", item: note, title: noteTitle(note.title), category: note.category || "", date: note.updated_at, pinned: Boolean(note.pinned) }));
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

  async function showAllKnowledge() {
    Object.assign(notesUI, { filter: "all", category: "", tag: "", q: "" });
    const search = document.getElementById("noteSearch");
    search.value = "";
    search.focus({ preventScroll: true }); // the button that had the focus goes away
    await notesUI.reload().catch((failure) => toast(failure.message));
  }
  // The number of notes: a search or a tag shortens the list, not this number.
  const knowledgeCounts = () => `${plural(notesUI.total ?? notesUI.notes.length, "note")} · ${plural(notesUI.docs.length, "document")}`;

  function knowledgeListHtml() {
    const entries = knowledgeEntries();
    if (entries.length) return entries.map(knowledgeRowHtml).join("");
    return notesUI.q || notesUI.tag || notesUI.category || (notesUI.filter !== "all" && notesUI.notes.length + notesUI.docs.length)
      ? emptyHtml(t("Rien ne correspond"), t("Essaie un autre mot ou retire un filtre."), t("Tout afficher"), showAllKnowledge)
      : emptyHtml(t("Rien ici pour l’instant"), t("Crée une note, ou ajoute un dossier de documents."), t("Ajouter une source"), () => openInstallerWizard("fichiers"), EMPTY_ART);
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

  const BACK_TO_LIST = () => `<button class="btn btn-quiet note-back" type="button" id="noteBack">${t("← Liste")}</button>`;

  function noteBarHtml() {
    return `${BACK_TO_LIST()}
      <div class="note-tabs" role="tablist" aria-label="${t("Lire ou modifier")}">
        <button type="button" role="tab" id="noteTabPreview" data-note-tab="preview" aria-controls="notePreview" aria-selected="${notesUI.tab === "preview"}" tabindex="${notesUI.tab === "preview" ? 0 : -1}">${t("Lire")}</button>
        <button type="button" role="tab" id="noteTabWrite" data-note-tab="write" aria-controls="noteWrite" aria-selected="${notesUI.tab === "write"}" tabindex="${notesUI.tab === "write" ? 0 : -1}">${t("Modifier")}</button>
      </div>
      <span class="note-status" id="noteStatus" role="status" aria-live="polite">${t("Enregistré")}</span>`;
  }

  function noteEditorHtml(note) {
    if (!note) return emptyHtml(t("Choisis une note ou un document"), t("Ou crée une note avec « Nouvelle note »."), t("Nouvelle note"), () => document.getElementById("noteNew")?.click(), "", "note-empty");
    return `<div class="note-editor" data-id="${Number(note.id)}" data-pattern="${categoryPattern("note", note.category)}">
      <div id="noteConflict"></div>
      <div id="noteWaiting"></div>
      <label class="visually-hidden" for="noteTitle">${t("Titre")}</label>
      <input id="noteTitle" class="note-title-input" maxlength="160" value="${note.title === "Sans titre" ? "" : esc(note.title)}" placeholder="${t("Sans titre")}">
      <div class="note-panes" data-tab="${notesUI.tab}">
        <div id="noteWrite" class="note-write" role="tabpanel" aria-labelledby="noteTabWrite"><textarea id="noteBody" class="note-body-input" spellcheck="true" aria-label="${t("Contenu en Markdown")}" placeholder="${t("Écris en Markdown. [[Titre]] relie une autre note.")}">${esc(note.body_md)}</textarea></div>
        <div id="notePreview" class="note-preview obsidian-doc doc-rendered" role="tabpanel" aria-labelledby="noteTabPreview"></div>
      </div>
    </div>`;
  }

  const detailsHtml = (body) => `<h2 class="notes-details-title">${t("Détails")}</h2>${body}`;

  function noteDetailsHtml(note) {
    return detailsHtml(`
      <label class="form-field">${t("Étiquettes")}<input id="noteTags" class="note-tags-input" maxlength="840" value="${esc(noteTags(note).join(", "))}" placeholder="${t("Étiquettes, séparées par des virgules")}"></label>
      <label class="form-field">${t("Catégorie")}<select id="noteCategory"><option value="">${t("Aucune")}</option>${allCategories(note.category).map((name) => `<option value="${esc(name)}" ${name === note.category ? "selected" : ""}>${esc(name)}</option>`).join("")}</select></label>
      <label class="form-field">${t("Événement lié")}<select id="noteEvent">${eventOptions(note)}</select></label>
      <div class="link-chips" id="noteChips">${noteChipsHtml(note)}</div>
      <section class="note-backlinks" id="noteBacklinks" aria-label="${t("Mentionné dans")}"></section>
      <div class="notes-details-actions">
        <button class="btn btn-small btn-quiet note-pin-toggle" type="button" id="notePin"></button>
        <button class="btn btn-small btn-quiet" type="button" id="noteHistory" aria-haspopup="dialog">${t("Historique")}</button>
        <button class="btn btn-small btn-quiet source-remove" type="button" id="noteDelete">${t("Supprimer")}</button>
      </div>`);
  }
  function paintNotePin(note) {
    const button = document.getElementById("notePin");
    if (!button || !note) return;
    button.setAttribute("aria-pressed", String(Boolean(note.pinned)));
    button.innerHTML = `${icons.pushpin}<span>${note.pinned ? t("Épinglée") : t("Épingler")}</span>`;
  }

  function docDetailsHtml(doc) {
    const chips = [
      ...(doc.event_ids || []).map((id) => linkChip("event", id, notesUI.events.find((event) => event.id === id)?.title || t("Événement lié"))),
      ...notesUI.notes.filter((note) => note.document_id === doc.id).map((note) => linkChip("note", note.id, noteTitle(note.title))),
    ].join("");
    const related = (doc.related || []).map((item) => `<li><strong>${esc(item.title)}</strong><span>${esc(item.excerpt || "")}</span></li>`).join("");
    const facts = [
      [t("Type"), docKindLabel(doc)],
      [t("Taille"), formatBytes(doc.size)],
      [t("Date"), formatDate(doc.created_at, { dateOnly: true, year: "numeric" })],
      [t("Catégorie"), docCategory(doc)],
      [t("Dossier"), (doc.folder || "").split("/").join(" › ")],
      [t("Fichier"), docTitle(doc.title) === doc.title ? "" : doc.title],
    ];
    return detailsHtml(`
      <dl class="pane-facts">${facts.filter(([, value]) => value).map(([name, value]) => `<div><dt>${name}</dt><dd>${esc(value)}</dd></div>`).join("")}</dl>
      <div class="notes-details-actions"><button class="btn btn-small" type="button" data-doc-task>${t("Créer une tâche")}</button></div>
      ${chips ? `<section><h3>${t("Liens")}</h3><div class="link-chips">${chips}</div></section>` : ""}
      <div id="docContents"></div>
      ${related ? `<section><h3>${t("Références")}</h3><ul class="doc-related">${related}</ul></section>` : ""}`);
  }

  // Reader for one document, inside the workspace. .md and other previews come sanitized from the server.
  async function openDocReader(main, details, doc) {
    const kind = documentKind(doc);
    const title = docTitle(doc.title);
    const fileUrl = `/api/documents/${Number(doc.id)}/file`;
    const category = docCategory(doc);
    main.innerHTML = `<article class="knowledge-doc" data-doc="${Number(doc.id)}" data-pattern="${categoryPattern("doc", category)}">
      <header class="doc-viewer-head">
        <h2 title="${esc(docPath(doc))}">${esc(title)}</h2>
        <div class="doc-viewer-actions">
          <a class="btn btn-small" href="${fileUrl}" target="_blank" rel="noopener noreferrer">${t("Ouvrir le fichier")}</a>
          <a class="btn btn-small" href="${fileUrl}?download=1" rel="noreferrer">${t("Télécharger")}</a>
        </div>
      </header>
      <div class="doc-viewer-body"><p class="doc-preview-loading">${t("Chargement de l’aperçu…")}</p></div>
    </article>`;
    details.innerHTML = docDetailsHtml(doc);
    details.querySelector("[data-doc-task]").addEventListener("click", () => {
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
    page.innerHTML = `${pageHeader(t("Notes &amp; Docs"), knowledgeCounts())}
      <div class="notes-layout" id="knowledgeView">
        <section class="notes-list" id="notesList" aria-label="${t("Liste des notes et documents")}">
          <div class="notes-find">
            <div class="search-bar">${icons.search}<label class="visually-hidden" for="noteSearch">${t("Rechercher")}</label><input id="noteSearch" type="search" value="${esc(notesUI.q)}" placeholder="${t("Rechercher…")}"></div>
            <button class="btn" type="button" id="noteFiltersToggle" aria-controls="noteFilters"></button>
          </div>
          <div class="notes-active" id="noteActiveFilters" role="group" aria-label="${t("Filtres actifs")}"></div>
          <div class="notes-filter-panel" id="noteFilters" role="group" aria-label="${t("Filtres")}">
            <div><h3>${t("Type")}</h3><div class="docs-filters" role="group" aria-label="${t("Type de contenu")}" id="knowledgeTabs"></div></div>
            <div><h3>${t("Catégorie")}</h3><div class="docs-filters" role="group" aria-label="${t("Filtrer par catégorie")}" id="knowledgeCategories"></div></div>
            <div><h3>${t("Étiquette")}</h3><div class="docs-filters" role="group" aria-label="${t("Filtrer par étiquette")}" id="noteTagFilters"></div></div>
            <label class="docs-sort"><span>${t("Trier")}</span><select id="noteSort"><option value="rank">${t("Pertinence")}</option><option value="updated">${t("Récents")}</option><option value="title">${t("Titre A–Z")}</option></select></label>
            ${rollmenu("note-settings", t("Réglages des notes"), `
              <label class="form-field">${t("Tri par défaut")}<select id="noteDefaultSort"><option value="updated"${notesUI.settings.sort === "updated" ? " selected" : ""}>${t("Récentes")}</option><option value="title"${notesUI.settings.sort === "title" ? " selected" : ""}>${t("Titre A–Z")}</option></select></label>
              <label class="form-field">${t("Modèle d’une nouvelle note")}<textarea id="noteTemplate" rows="5" placeholder="${t("## Contexte&#10;&#10;## Idées")}">${esc(notesUI.settings.template)}</textarea></label>
              <button class="btn" type="button" id="noteSettingsSave">${t("Enregistrer")}</button>`)}
          </div>
          <button type="button" id="noteNew" hidden></button><!-- pressed by « Nouveau » in the header (primaryAction) -->
          <p class="visually-hidden" id="noteCount" role="status" aria-live="polite"></p>
          <div class="note-list" id="noteList"></div>
        </section>
        <div class="notes-center">
          <div class="notes-bar">
            <button class="btn btn-small panel-toggle" type="button" id="notesListToggle" aria-controls="notesList">${icons.chevronLeft}<span>${t("Liste")}</span></button>
            <div class="notes-bar-item" id="noteBar"></div>
            <button class="btn btn-small panel-toggle" type="button" id="noteDetailsToggle" aria-controls="noteDetails"><span>${t("Détails")}</span>${icons.chevronRight}</button>
          </div>
          <div class="notes-body">
            <section class="notes-main" id="noteMain" aria-label="${t("Élément ouvert")}"></section>
            <aside class="notes-details" id="noteDetails" tabindex="-1" aria-label="${t("Détails")}"></aside>
          </div>
        </div>
      </div>`;
    const list = document.getElementById("noteList");
    const main = document.getElementById("noteMain");
    const layout = document.getElementById("knowledgeView");
    const bar = document.getElementById("noteBar");
    const side = document.getElementById("notesList");
    const details = document.getElementById("noteDetails");
    const toggles = { list: document.getElementById("notesListToggle"), details: document.getElementById("noteDetailsToggle") };
    const setPanel = (name, open) => {
      layout.dataset[name] = open ? "open" : "closed";
      toggles[name].setAttribute("aria-expanded", String(open));
    };
    // Below the desktop width the details lie over the text (--slides-over in w12-notes.css): closed at first, never
    // remembered, and Escape, Back or a click beside them closes them. The editor itself is never drawn again.
    const slidesOver = () => getComputedStyle(details).getPropertyValue("--slides-over").trim() === "1";
    let dropLayer = null;
    const setDetails = (open) => {
      if (!open && details.contains(document.activeElement)) toggles.details.focus({ preventScroll: true }); // also saves the field being edited
      setPanel("details", open);
      const over = open && slidesOver();
      main.inert = side.inert = over;
      if (over && !dropLayer) dropLayer = pushBackLayer(() => { dropLayer = null; setDetails(false); });
      else if (!over && dropLayer) {
        const drop = dropLayer;
        dropLayer = null;
        drop();
      }
    };
    const setItem = (kind) => {
      layout.classList.toggle("has-active", Boolean(kind));
      layout.dataset.kind = kind;
      toggles.details.hidden = !kind;
    };
    const detailsWanted = () => readPref("notes-details", "open") !== "closed";
    let wasOver = slidesOver();
    // Also runs once the page is replaced: the panel then gives its history entry back.
    new ResizeObserver(() => {
      if (slidesOver() === wasOver) return;
      wasOver = !wasOver;
      setDetails(!wasOver && layout.isConnected && detailsWanted());
    }).observe(layout);
    setPanel("list", readPref("notes-list", "open") !== "closed");
    setDetails(!wasOver && detailsWanted());
    toggles.list.addEventListener("click", () => {
      const open = layout.dataset.list === "closed";
      layout.classList.add("is-rolling"); // a panel moves for a click, not for a page that is drawn
      writePref("notes-list", open ? "open" : "closed");
      setPanel("list", open);
    });
    toggles.details.addEventListener("click", () => {
      const open = layout.dataset.details === "closed";
      layout.classList.add("is-rolling");
      if (!slidesOver()) writePref("notes-details", open ? "open" : "closed");
      setDetails(open);
      if (dropLayer) details.focus({ preventScroll: true });
    });
    layout.addEventListener("click", (event) => {
      if (dropLayer && !event.composedPath().some((node) => node === details || node === toggles.details)) setDetails(false);
    });
    // Over the text, a line of the contents table closes the panel first: going back in history would undo the jump.
    details.addEventListener("click", (event) => {
      const link = dropLayer && event.target.closest(".doc-contents a");
      if (!link) return;
      event.preventDefault();
      setDetails(false);
      const heading = main.querySelector(link.hash);
      heading.tabIndex = -1;
      heading.focus({ preventScroll: true });
      heading.scrollIntoView();
    });
    layout.addEventListener("keydown", (event) => {
      if (event.key === "Escape" && dropLayer && !event.defaultPrevented) setDetails(false);
    });
    // The buttons are drawn again after each choice: the one that has the focus keeps it.
    const paintChoices = (id, html) => {
      const box = document.getElementById(id);
      const value = (button) => Object.values(button.dataset)[0];
      const held = box.contains(document.activeElement) ? value(document.activeElement) : null;
      box.innerHTML = html;
      if (held !== null) [...box.children].find((button) => value(button) === held)?.focus({ preventScroll: true });
    };
    const filtersToggle = document.getElementById("noteFiltersToggle");
    const paintFilters = () => {
      const type = notesUI.filter !== "all" && knowledgeTabs().find(([key]) => key === notesUI.filter);
      const active = [type && ["filter", type[1]], notesUI.category && ["category", notesUI.category], notesUI.tag && ["tag", notesUI.tag]].filter(Boolean);
      const open = Boolean(notesUI.filtersOpen);
      filtersToggle.setAttribute("aria-expanded", String(open));
      filtersToggle.innerHTML = `${t("Filtres")}${active.length ? ` <span class="notes-filter-count">${active.length}</span>` : ""}`;
      document.getElementById("noteFilters").hidden = !open;
      const labels = document.getElementById("noteActiveFilters");
      labels.hidden = open || !active.length;
      labels.innerHTML = active.map(([key, label]) => `<button class="btn btn-small" type="button" data-clear="${key}" aria-label="${t("Retirer le filtre : {0}", [esc(label)])}"><span>${esc(label)}</span>${icons.close}</button>`).join("");
    };
    const paintList = () => {
      if (!list || !list.isConnected) return; // the page was left while the search was running
      list.innerHTML = knowledgeListHtml();
      page.querySelector(".page-subtitle").textContent = knowledgeCounts();
      const query = notesUI.q.trim();
      if (query) list.querySelectorAll(".note-row-name, .note-row-excerpt").forEach((node) => markWords(node, query));
      document.getElementById("noteCount").textContent = query ? resultCount(list.querySelectorAll(".note-row").length) : "";
      const sort = document.getElementById("noteSort");
      sort.options[0].hidden = sort.options[0].disabled = !notesUI.q.trim(); // only a search has a best match
      sort.value = notesSort();
      const tab = (attr, value, label, pressed, full = "") => `<button class="filter-tab" type="button"${full ? ` aria-label="${full}" title="${full}"` : ""} data-${attr}="${esc(value)}" aria-pressed="${pressed}">${label}</button>`;
      paintChoices("knowledgeTabs", knowledgeTabs().map(([key, label, full]) => tab("kfilter", key, label, key === notesUI.filter, full)).join(""));
      const categories = [...new Set([notesUI.category, ...(notesUI.filter === "documents" ? [] : notesUI.notes.map((note) => note.category)), ...(notesUI.filter === "notes" ? [] : notesUI.docs.map(docCategory))].filter(Boolean))].sort((a, b) => a.localeCompare(b, "fr"));
      paintChoices("knowledgeCategories", categories.map((name) => tab("category", name, esc(name), name === notesUI.category)).join(""));
      paintChoices("noteTagFilters", (notesUI.filter === "documents" && !notesUI.tag ? [] : notesUI.tags).map(({ tag, count }) => tab("tag", tag, `${esc(tag)} <span>${count}</span>`, tag === notesUI.tag)).join(""));
      paintFilters();
    };
    const reload = async () => { await Promise.all([loadNotesList(), loadDocMatches(), loadPassages()]); paintList(); };
    const markCurrent = () => list.querySelectorAll(".note-row").forEach((row) => row.setAttribute("aria-current", String(Number(row.dataset.id) === (row.dataset.type === "note" ? notesUI.active : notesUI.doc))));
    const close = () => {
      notesUI.active = null;
      notesUI.doc = null;
      if (dropLayer) setDetails(false);
      main.innerHTML = noteEditorHtml(null);
      bar.innerHTML = details.innerHTML = "";
      setItem("");
      markCurrent();
    };
    const open = async (id) => {
      await flushNoteSave();
      if (dropLayer) setDetails(false); // a link of the panel shows what it opens
      paint(id);
    };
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
      bar.innerHTML = noteBarHtml();
      details.innerHTML = noteDetailsHtml(note);
      setItem("note");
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
      if (dropLayer) setDetails(false);
      bar.innerHTML = BACK_TO_LIST();
      bar.firstElementChild.addEventListener("click", close);
      setItem(documentKind(doc));
      markCurrent();
      await openDocReader(main, details, doc);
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
      paintNotePin(note);
      document.getElementById("notePin").addEventListener("click", async () => {
        const held = () => notesUI.notes.find((n) => n.id === note.id);
        queueNoteSave(note.id, { pinned: !held()?.pinned });
        await flushNoteSave();
        await reload();
        if (notesUI.active === note.id) paintNotePin(held()); // the editor stays: the user may be typing again
      });
      document.getElementById("noteBack").addEventListener("click", async () => { await flushNoteSave(); await reload(); close(); keepNoteDrafts(); });
      document.getElementById("noteHistory").addEventListener("click", () => openNoteHistory(note.id));
      document.getElementById("noteDelete").addEventListener("click", async () => {
        const ok = await confirmDialog({ title: t("Supprimer « {0} » ?", [title.value || t("Sans titre")]), message: t("Tu la retrouveras dans la corbeille pendant {0} jours.", [NOTE_KEPT_DAYS]), confirmLabel: t("Supprimer") });
        if (!ok) return;
        try {
          await flushNoteSave(); // the last words come back with the note
          if (notesUI.drafts.has(note.id)) throw new Error(t("La note est gardée : ce que tu as écrit n’est pas encore enregistré."));
          // Words typed during this request stay a draft: its save finds no note and makes a new one.
          await api(`/api/notes/${note.id}`, { method: "DELETE" });
          if (notesUI.total) notesUI.total -= 1; // a filtered list does not tell the new number
          toast(t("Note supprimée."));
          close();
          await reload();
        } catch (failure) { toast(failure.message); }
      });
      bindNoteTabs(bar, (tab) => {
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
          <ul class="note-backlink-list">${found.map((n) => `<li><button class="note-backlink" type="button" data-id="${Number(n.id)}">${esc(noteTitle(n.title))}</button></li>`).join("")}</ul>`;
        panel.addEventListener("click", (event) => {
          const button = event.target.closest("[data-id]");
          if (button) open(Number(button.dataset.id));
        });
      } catch { /* the panel stays empty */ }
    };
    paintList();
    if (notesUI.active != null) await open(notesUI.active);
    else if (notesUI.doc != null) await openDoc(notesUI.doc);
    else close();
    let motion = 0;
    list.addEventListener("click", async (event) => {
      const row = event.target.closest(".note-row");
      if (!row) return;
      notesUI.tab = "preview";
      main.classList.add("is-new");
      const own = ++motion; // the row before must not end the motion of this one
      try {
        await (row.dataset.type === "doc" ? openDoc : open)(Number(row.dataset.id));
        await Promise.allSettled(main.getAnimations({ subtree: true }).map((animation) => animation.finished));
      } finally { if (own === motion) main.classList.remove("is-new"); }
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
    filtersToggle.addEventListener("click", () => { notesUI.filtersOpen = !notesUI.filtersOpen; paintFilters(); });
    document.getElementById("noteActiveFilters").addEventListener("click", async (event) => {
      const key = event.target.closest("[data-clear]")?.dataset.clear;
      if (!key) return;
      notesUI[key] = key === "filter" ? "all" : "";
      if (key === "tag") await reload();
      else paintList();
      (document.querySelector("#noteActiveFilters [data-clear]") || filtersToggle).focus({ preventScroll: true });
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

