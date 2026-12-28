  // ---------- Notes: Markdown editor, preview, tags, pin, search (#26) ----------
  // Three panels: the list, the text, the details of the note (phone: the list, or the note). Edits save by themselves.
  const notesUI = { notes: [], tags: [], active: null, q: "", tag: "", sort: "updated", searchSort: "", settings: { sort: "updated", template: "" }, saveTimer: null, previewTimer: null, drafts: new Map(), server: new Map(), saves: new Map(), clock: 0, listed: 0, base: null, retries: 0, tagError: "", tab: "preview", filter: "all", category: "", doc: null, docs: [], docMatches: new Map(), events: [] };

  const noteTags = (note) => { try { return JSON.parse(note.tags || "[]"); } catch { return []; } };

  // Title and body go in one request, tags and pin in another: a rejected tag never blocks the text.
  const NOTE_FIELD_GROUPS = [["title", "body_md"], ["tags", "pinned"], ["category", "event_id"]];
  const NOTE_RETRY_MS = [2000, 5000, 10000];

  // What is typed and not confirmed by the server, one draft per note: { id, patch, base, sent }.
  // base: the note this page started from (version, title, text). sent: texts the server may have taken without an answer.
  // Each draft is also kept on the device, under a key of this page only, so two tabs never write over each other.
  const DRAFT_KEY = "helvyx-note-draft:";
  const PAGE_ID = Math.random().toString(36).slice(2);
  const DRAFT_ABANDONED_MS = 90000; // a background tab may run its timers only once a minute
  const noteBase = ({ version, title, body_md }) => ({ version, title, body_md });
  const sameText = (a, b) => a.title === b.title && a.body_md === b.body_md;
  const draftHasText = (draft) => "title" in draft.patch || "body_md" in draft.patch;
  // As the server will store it: a title is trimmed, and never empty.
  const draftText = ({ base, patch }) => ({ title: "title" in patch ? patch.title.trim() || "Sans titre" : base.title, body_md: patch.body_md ?? base.body_md });

  function storeDraft(draft, at = Date.now()) {
    try {
      const { id, patch, base, sent } = draft;
      localStorage.setItem(`${DRAFT_KEY}${PAGE_ID}:${id}`, JSON.stringify({ id, patch, base, sent, at }));
    } catch { /* storage full or unavailable: the draft lives in this page only */ }
  }

  function dropDraft(id) {
    notesUI.drafts.delete(id);
    try { localStorage.removeItem(`${DRAFT_KEY}${PAGE_ID}:${id}`); } catch { /* nothing was stored */ }
  }

  // The page is going away: any page may take its drafts at once.
  const releaseNoteDrafts = () => notesUI.drafts.forEach((draft) => storeDraft(draft, 0));

  // Takes the drafts of pages that are gone. One draft per note at a time; the others wait their turn. The draft of the
  // open note waits until it is closed: the editor shows another text, and the next key would replace the draft.
  function adoptNoteDrafts() {
    let taken = 0;
    const opened = document.getElementById("knowledgeView") ? notesUI.active : null;
    try {
      for (const key of Object.keys(localStorage).filter((name) => name.startsWith(DRAFT_KEY) && !name.startsWith(`${DRAFT_KEY}${PAGE_ID}:`))) {
        const { at, ...draft } = JSON.parse(localStorage.getItem(key));
        if (draft.id === opened || notesUI.drafts.has(draft.id) || Math.abs(Date.now() - at) < DRAFT_ABANDONED_MS) continue;
        notesUI.drafts.set(draft.id, { ...draft, adopted: true });
        storeDraft(draft);
        localStorage.removeItem(key);
        taken += 1;
      }
    } catch { /* storage unavailable: nothing to take */ }
    return taken;
  }

  // #108: a draft of the open note from a page that is gone cannot be taken while the editor shows another text.
  // One line says it waits, and shows it on demand; closing the note takes it, with the usual choice.
  function paintNoteWaiting() {
    const box = document.getElementById("noteWaiting");
    if (!box) return;
    let waiting = null;
    try {
      const held = notesUI.notes.find((note) => note.id === notesUI.active);
      for (const key of Object.keys(localStorage).filter((name) => name.startsWith(DRAFT_KEY) && !name.startsWith(`${DRAFT_KEY}${PAGE_ID}:`))) {
        const draft = JSON.parse(localStorage.getItem(key));
        if (!held || draft.id !== held.id || !draftHasText(draft) || Math.abs(Date.now() - draft.at) < DRAFT_ABANDONED_MS) continue;
        const text = draftText(draft);
        if (!sameText(text, held)) { waiting = text; break; }
      }
    } catch { /* storage unavailable: nothing waits */ }
    const shown = waiting ? JSON.stringify(waiting) : "";
    if ((box.dataset.shown ?? "") === shown) return; // an opened text stays open
    box.dataset.shown = shown;
    box.innerHTML = waiting ? `<div class="grid gap-1 border border-solid border-line p-4" role="status">
      <p class="m-0"><strong>${t("Un autre texte non enregistré de cette note attend.")}</strong></p>
      <details><summary class="min-h-11 content-center underline">${t("Le voir")}</summary><h3 class="m-0">${esc(noteTitle(waiting.title))}</h3><p class="m-0 max-h-60 overflow-auto whitespace-pre-wrap" tabindex="0">${esc(waiting.body_md || t("Note vide"))}</p><p class="field-hint">${t("Il sera repris quand tu fermeras cette note.")}</p></details>
    </div>` : "";
  }

  // Shows the other tabs that this page still holds its drafts, and looks for abandoned ones.
  function keepNoteDrafts() {
    if (!state.user) return;
    notesUI.drafts.forEach((draft) => storeDraft(draft));
    if (adoptNoteDrafts()) flushNoteSave();
    paintNoteWaiting();
  }

  const withDraft = (note) => {
    const patch = notesUI.drafts.get(note.id)?.patch;
    return patch ? { ...note, ...patch, ...(patch.tags ? { tags: JSON.stringify(patch.tags) } : {}) } : note;
  };

  // Fields the user edited while a request was running keep their newer value.
  function applySavedNote(id, saved, patch) {
    const newer = notesUI.drafts.get(id)?.patch ?? {};
    const fresh = Object.fromEntries(Object.entries(saved).filter(([key]) => !(key in newer)));
    const at = notesUI.notes.findIndex((n) => n.id === id);
    if (at >= 0) notesUI.notes[at] = { ...notesUI.notes[at], ...fresh };
    if ("title" in patch) {
      const name = document.querySelector(`.note-row[data-type="note"][data-id="${id}"] .note-row-name`);
      if (name) name.textContent = noteTitle(saved.title);
    }
    if ("event_id" in patch) paintNoteChips(notesUI.notes[at]);
    if ("body_md" in patch) {
      // Same excerpt as the list render, from the body now held (a newer typed body wins).
      const row = document.querySelector(`.note-row[data-type="note"][data-id="${id}"] .note-row-excerpt`);
      const body = notesUI.notes[at >= 0 ? at : -1]?.body_md ?? saved.body_md ?? "";
      if (row) row.textContent = noteExcerpt(body) || t("Note vide");
    }
  }

  function noteExcerpt(body) {
    return stripMarkdown((body || "").slice(0, 1000)).slice(0, 110);
  }

  // A request that is not worth repeating: the server understood and refused (400, 404...).
  const noteRefused = (failure) => failure.status >= 400 && failure.status < 500 && ![401, 408, 429].includes(failure.status);

  // keepalive lets a small request finish while the page is being hidden or closed. Large bodies
  // (the browser caps keepalive at 64 KiB) and any keepalive failure go through the normal path, which
  // alone decides whether the server is offline.
  async function sendNotePatch(id, patch, keepalive) {
    const body = JSON.stringify(patch);
    if (keepalive && new TextEncoder().encode(body).length < 60000) {
      try {
        const response = await fetch(`/api/notes/${id}`, { method: "PATCH", credentials: "same-origin", keepalive: true, headers: { "Content-Type": "application/json" }, body });
        if (response.ok) return await response.json();
      } catch { /* retried below without keepalive */ }
    }
    return api(`/api/notes/${id}`, { method: "PATCH", body });
  }

  // Saves run one after the other, so two saves of the same fields cannot arrive out of order.
  notesUI.inflight = Promise.resolve();
  function flushNoteSave(options = {}) {
    clearTimeout(notesUI.saveTimer);
    notesUI.inflight = notesUI.inflight.then(() => runNoteSave(options));
    return notesUI.inflight;
  }

  // The server's note is not the one the draft started from. Our own text: "saved". Only tags, pin or links changed, or
  // nothing typed here: "again", on the new version. Two different texts: "conflict", the user chooses.
  function judgeDraft(draft, note) {
    if (!draftHasText(draft)) return "again";
    if (sameText(draftText(draft), note)) return "saved";
    return [draft.base, ...draft.sent].some((text) => sameText(text, note)) ? "again" : "conflict";
  }

  async function sendDraftPart(draft, patch, keepalive) {
    // An older server gives no version and refuses nothing: a draft from another page is compared here instead.
    if (draft.adopted && draft.base.version === undefined) {
      const note = (await api("/api/notes")).notes.find((entry) => entry.id === draft.id);
      if (!note) throw Object.assign(new Error(t("Cette note n’existe plus.")), { status: 404 });
      const verdict = judgeDraft(draft, note);
      if (verdict === "saved") return note;
      if (verdict === "conflict") throw Object.assign(new Error(t("La note a changé ailleurs.")), { status: 409, conflict: note });
      draft.base = noteBase(note);
      draft.adopted = false;
    }
    for (let attempt = 1; ; attempt += 1) {
      if ("title" in patch || "body_md" in patch) {
        draft.sent = [...draft.sent, draftText({ base: draft.base, patch })].slice(-3);
        storeDraft(draft, keepalive ? 0 : Date.now());
      }
      try {
        return await sendNotePatch(draft.id, draft.base.version === undefined ? patch : { ...patch, base_version: draft.base.version }, keepalive);
      } catch (failure) {
        const note = failure.status === 409 && failure.payload?.note;
        if (!note || attempt === 4) throw failure;
        const verdict = judgeDraft(draft, note);
        if (verdict === "saved") return note;
        if (verdict === "conflict") throw Object.assign(failure, { conflict: note });
        draft.stale = draft.stale || ![draft.base, ...draft.sent].some((text) => sameText(text, note));
        draft.base = noteBase(note);
      }
    }
  }

  // Sends one draft. Returns the failure to retry later, if any.
  async function saveDraft(draft, keepalive) {
    const { id } = draft;
    let retry = null;
    for (const keys of NOTE_FIELD_GROUPS) {
      const patch = Object.fromEntries(keys.filter((key) => key in draft.patch).map((key) => [key, draft.patch[key]]));
      if (!Object.keys(patch).length) continue;
      try {
        const saved = await sendDraftPart(draft, patch, keepalive);
        if (notesUI.drafts.get(id) !== draft) return null; // the note was deleted meanwhile
        draft.base = noteBase(saved);
        draft.sent = [];
        // A field typed again while the request ran keeps its newer value.
        for (const key of keys) if (key in patch && draft.patch[key] === patch[key]) delete draft.patch[key];
        notesUI.server.set(id, draft.base);
        notesUI.saves.set(id, { at: ++notesUI.clock, note: saved });
        if (notesUI.active === id && !draft.stale) notesUI.base = draft.base;
        applySavedNote(id, saved, patch);
        if (Object.keys(draft.patch).length) storeDraft(draft);
        else dropDraft(id);
      } catch (failure) {
        if (notesUI.drafts.get(id) !== draft) return null;
        if (failure.conflict) {
          draft.conflict = failure.conflict;
          paintNoteConflict(draft);
          return null;
        }
        if (failure.status === 404 && draftHasText(draft)) {
          try {
            await draftToNewNote(draft, draftText(draft).title);
            toast(t("Cette note avait été supprimée ailleurs : ton texte est dans une nouvelle note."));
            return null;
          } catch (cause) { return cause; }
        }
        if (!noteRefused(failure) || failure.status === 409) { retry = retry || failure; continue; }
        // Say it once and keep the text on screen and on the device; repeating the same request cannot succeed.
        if ("title" in patch || "body_md" in patch) draft.refused = true;
        else for (const key of keys) delete draft.patch[key];
        if (Object.keys(draft.patch).length) storeDraft(draft);
        else dropDraft(id);
        setNoteStatus(id, t("Non enregistré"));
        notesUI.lastRefused = id;
        toast(failure.message);
      }
    }
    if (draft.stale && !notesUI.drafts.has(id)) showNewestNote();
    return retry;
  }

  function setNoteStatus(id, text) {
    const status = document.getElementById("noteStatus");
    if (status && notesUI.active === id) status.textContent = text;
  }

  async function runNoteSave({ keepalive = false } = {}) {
    clearTimeout(notesUI.saveTimer);
    if (!state.user) return; // the drafts wait for the next login
    let retry = null;
    for (const draft of [...notesUI.drafts.values()]) {
      if (draft.conflict || draft.refused) continue;
      setNoteStatus(draft.id, t("Enregistrement…"));
      notesUI.lastRefused = null;
      const failure = await saveDraft(draft, keepalive);
      if (failure) {
        retry = retry || failure;
        setNoteStatus(draft.id, t("Non enregistré, nouvel essai bientôt"));
        if (failure.offline || failure.unauthorized) break; // the others would fail the same way
      } else if (!notesUI.drafts.has(draft.id) && notesUI.lastRefused !== draft.id) {
        setNoteStatus(draft.id, notesUI.tagError ? t("Étiquettes non enregistrées : {0}", [notesUI.tagError]) : t("Enregistré"));
      }
    }
    if (!retry) {
      notesUI.retries = 0;
      return;
    }
    notesUI.retries = Math.min(notesUI.retries + 1, NOTE_RETRY_MS.length);
    if (notesUI.retries === 1) toast(retry.message);
    clearTimeout(notesUI.saveTimer);
    notesUI.saveTimer = setTimeout(flushNoteSave, NOTE_RETRY_MS[notesUI.retries - 1]);
  }

  function queueNoteSave(id, patch) {
    const at = notesUI.notes.findIndex((n) => n.id === id);
    const draft = notesUI.drafts.get(id) || { id, patch: {}, base: notesUI.base, sent: [] };
    Object.assign(draft.patch, patch);
    delete draft.refused;
    notesUI.drafts.set(id, draft);
    storeDraft(draft);
    if (at >= 0) notesUI.notes[at] = withDraft(notesUI.notes[at]);
    if (draft.conflict) return; // kept on the device until the user has chosen
    setNoteStatus(id, t("Modifications…"));
    clearTimeout(notesUI.saveTimer);
    notesUI.saveTimer = setTimeout(flushNoteSave, 800);
  }

  // ---------- The same note changed here and elsewhere ----------
  function paintNoteConflict(draft) {
    const box = document.getElementById("noteConflict");
    if (!box || notesUI.active !== draft.id) {
      toast(t("« {0} » a été modifiée ailleurs. Ton texte est gardé : ouvre la note pour choisir.", [noteTitle(draft.conflict.title)]));
      return;
    }
    setNoteStatus(draft.id, t("Non enregistré"));
    box.innerHTML = `<div class="grid gap-3 border border-solid border-rub p-4" role="alert">
      <p class="m-0"><strong class="rub">${t("Cette note a été modifiée ailleurs.")}</strong> ${t("Ton texte n’est pas enregistré : il reste ici et sur cet appareil. Choisis quoi faire.")}</p>
      <details><summary class="min-h-11 content-center underline">${t("Lire l’autre version")}</summary><h3 class="m-0">${esc(noteTitle(draft.conflict.title))}</h3><p class="m-0 max-h-60 overflow-auto whitespace-pre-wrap" tabindex="0">${esc(draft.conflict.body_md || t("Note vide"))}</p></details>
      <div class="flex flex-wrap gap-2"><button class="btn btn-primary" type="button" data-keep-both>${t("Garder les deux")}</button><button class="btn" type="button" data-take-other>${t("Prendre l’autre version")}</button></div>
      <p class="field-hint">${t("« Garder les deux » met ton texte dans une nouvelle note.")}</p>
    </div>`;
    box.querySelector("[data-keep-both]").addEventListener("click", async () => {
      const buttons = box.querySelectorAll("button");
      buttons.forEach((button) => { button.disabled = true; });
      try {
        await draftToNewNote(draft, t("{0} (ma version)", [draftText(draft).title.slice(0, 145)]));
        toast(t("Les deux textes sont gardés. Le tien est dans cette nouvelle note."));
      } catch (failure) {
        buttons.forEach((button) => { button.disabled = false; });
        toast(failure.message);
      }
    });
    box.querySelector("[data-take-other]").addEventListener("click", async () => {
      if (!await confirmDialog({ title: t("Prendre l’autre version ?"), message: t("Le texte que tu as écrit ici sera effacé de cet appareil."), confirmLabel: t("Effacer mon texte") })) return;
      dropDraft(draft.id);
      await notesUI.show?.(draft.id);
    });
  }

  // The draft becomes a note of its own; the stored copy goes only once the server has it. What is typed while the server
  // answers goes on in the new note, which takes the place of the old one in the editor at once.
  async function draftToNewNote(draft, title) {
    const entry = notesUI.notes.find((note) => note.id === draft.id);
    const sent = { ...draft.patch };
    const note = await api("/api/notes", { method: "POST", body: JSON.stringify({ title, body_md: draftText(draft).body_md, tags: draft.patch.tags || (entry ? noteTags(entry) : []), category: draft.patch.category ?? entry?.category ?? "" }) });
    if (notesUI.drafts.get(draft.id) !== draft) return; // deleted or given up meanwhile
    const patch = Object.fromEntries(Object.entries(draft.patch).filter(([key, value]) => value !== sent[key]));
    if (Object.keys(patch).length) {
      const rest = { id: note.id, patch, base: noteBase(note), sent: [] };
      notesUI.drafts.set(note.id, rest);
      storeDraft(rest);
      clearTimeout(notesUI.saveTimer);
      notesUI.saveTimer = setTimeout(flushNoteSave, 800);
    }
    dropDraft(draft.id);
    notesUI.server.set(note.id, noteBase(note));
    notesUI.notes = [withDraft(note), ...notesUI.notes.filter((other) => other.id !== note.id)];
    if (!document.getElementById("knowledgeView") || notesUI.active !== draft.id) return;
    keepCursor(() => notesUI.paint(note.id));
    notesUI.reload().catch(() => {}); // the banner says when the server is away
  }

  // Loads the notes again after a change elsewhere. Our own saves announce themselves too, hence the short wait.
  function freshenNotes() {
    if (document.hidden || !document.getElementById("knowledgeView")) return;
    clearTimeout(notesUI.freshTimer);
    notesUI.freshTimer = setTimeout(() => {
      if (document.getElementById("knowledgeView")) notesUI.reload?.().then(showNewestNote).catch(() => {}); // the banner says when the server is away
    }, 400);
  }

  // Nothing typed here and the open note is newer on the server: show it, cursor and scroll kept.
  async function showNewestNote() {
    const id = notesUI.active;
    const fresh = notesUI.server.get(id);
    if (!fresh || !notesUI.base || notesUI.drafts.has(id) || notesUI.tagError || document.querySelector("dialog[open]")) return;
    if (fresh.version === notesUI.base.version && sameText(fresh, notesUI.base)) return;
    await flushNoteSave();
    if (notesUI.active === id) keepCursor(() => notesUI.paint(id));
  }

  // Paints the editor again without moving the cursor or the scroll.
  function keepCursor(paint) {
    const field = document.activeElement?.closest?.(".note-editor, #noteDetails") ? document.activeElement : null;
    const { id: name, selectionStart, selectionEnd } = field || {};
    const top = document.getElementById("noteBody")?.scrollTop;
    paint();
    const again = name && document.getElementById(name);
    if (again) {
      again.focus({ preventScroll: true });
      if (selectionStart != null) again.setSelectionRange(selectionStart, selectionEnd);
    }
    const body = document.getElementById("noteBody");
    if (body && top) body.scrollTop = top;
  }

  // Up to 20 tags, each 1 to 40 characters once trimmed; the server enforces the same limits.
  function parseNoteTags(value) {
    const tags = [];
    for (const raw of value.split(",")) {
      const tag = raw.trim().replace(/^#+/, "").trim().toLocaleLowerCase("fr");
      if (!tag || tags.includes(tag)) continue;
      if (tag.length > 40) return { error: t("Une étiquette fait 40 caractères au maximum.") };
      tags.push(tag);
    }
    if (tags.length > 20) return { error: t("20 étiquettes au maximum par note.") };
    return { tags };
  }

  // ---------- History of a note (#181) ----------
  const NOTE_KEPT_DAYS = 180; // NOTE_VERSION_DAYS and NOTE_VERSIONS_MAX in crates/core/src/trash.rs
  const NOTE_KEPT_MAX = 50;

  // Takes its turn in the queue of the saves: what is typed goes first, and no save of this page runs meanwhile. The server
  // makes a version of the text it replaces. Words typed during the request get a 409 at their save, with the usual choice.
  // Answers whether the note changed: the server makes no version of a note that is already like the one asked for.
  function restoreNoteVersion(id, versionId) {
    const restored = notesUI.inflight.then(async () => {
      await runNoteSave();
      if (notesUI.drafts.has(id) || notesUI.tagError) throw new Error(t("Rien n’a été remplacé : ce que tu as écrit n’est pas encore enregistré."));
      const before = notesUI.notes.find((entry) => entry.id === id);
      const note = await api(`/api/notes/versions/${versionId}/restore`, { method: "POST" });
      notesUI.server.set(id, noteBase(note));
      notesUI.saves.set(id, { at: ++notesUI.clock, note });
      notesUI.notes = notesUI.notes.map((entry) => (entry.id === id ? withDraft({ ...entry, ...note }) : entry));
      return !before || ["title", "body_md", "tags", "category"].some((key) => before[key] !== note[key]);
    });
    notesUI.inflight = restored.catch(() => {}); // the caller says why; the next save runs
    return restored;
  }

  // A wait and a failure have their sentence; « Réessayer » starts again.
  async function fillHistory(box, run) {
    box.innerHTML = `<p class="panel-description" role="status">${t("Chargement de l’historique…")}</p>`;
    try {
      await run();
    } catch (failure) {
      box.innerHTML = `<p class="m-0" role="alert">${t("L’historique ne peut pas être lu : {0}", [esc(failure.message)])}</p><button class="btn btn-small" type="button">${t("Réessayer")}</button>`;
      box.querySelector("button").addEventListener("click", () => { box.focus({ preventScroll: true }); fillHistory(box, run); });
    }
  }

  function noteVersionHtml(version, length) {
    const more = version.chars - length;
    const size = plural(Math.abs(more), "caractère");
    const when = esc(formatDate(version.saved_at));
    return `<details class="disclosure note-version" data-version="${Number(version.id)}">
      <summary><time datetime="${esc(version.saved_at)}">${version.deleted ? t("Supprimé le {0}", [when]) : t("Remplacé le {0}", [when])}</time><span>${more ? (more > 0 ? t("{0} de plus", [size]) : t("{0} de moins", [size])) : t("Même longueur")}</span></summary>
      <div class="note-version-text" tabindex="-1"></div>
    </details>`;
  }

  const oldNoteHtml = (version) => `<p class="m-0"><span class="badge">${t("Ancien texte, lecture seule")}</span></p>
    <h3>${esc(noteTitle(version.title))}</h3>
    <p class="note-old" tabindex="0" role="group" aria-label="${t("Ancien texte, lecture seule")}">${esc(version.body_md || t("Note vide"))}</p>
    ${version.category || version.tags !== "[]" ? `<p class="note-version-tags">${[version.category, ...noteTags(version)].filter(Boolean).map((name) => `<span class="tag">${esc(name)}</span>`).join("")}</p>` : ""}
    <p class="field-hint">${t("Le texte actuel ne se perd pas : il devient une version.")}</p>
    <div class="notes-details-actions"><button class="btn btn-small" type="button" data-restore>${t("Restaurer|note")}</button><button class="btn btn-small btn-danger" type="button" data-purge>${t("Supprimer définitivement")}</button></div>`;

  function openNoteHistory(id) {
    const held = () => notesUI.notes.find((note) => note.id === id);
    const name = noteTitle(held()?.title);
    const dialog = document.createElement("dialog");
    dialog.className = "note-history";
    dialog.setAttribute("aria-labelledby", "noteHistoryTitle");
    dialog.innerHTML = `<div class="dialog-panel">
      <header class="dialog-head"><div><h2 id="noteHistoryTitle">${t("Historique de « {0} »", [esc(name)])}</h2><p>${t("Les anciens textes restent {0} jours, {1} au plus. Leur longueur est comparée au texte actuel.", [NOTE_KEPT_DAYS, NOTE_KEPT_MAX])}</p></div>
        <button class="btn btn-icon btn-quiet" type="button" data-close aria-label="${t("Fermer")}">${icons.close}<span>${t("Fermer")}</span></button></header>
      <div class="dialog-body" tabindex="-1"></div>
      <footer class="dialog-footer" hidden><button class="btn btn-small btn-danger" type="button" data-purge-all>${t("Supprimer tout l’historique")}</button></footer>
    </div>`;
    const body = dialog.querySelector(".dialog-body");
    const footer = dialog.querySelector(".dialog-footer");
    let versions = [];
    const load = () => fillHistory(body, async () => {
      footer.hidden = true;
      await flushNoteSave();
      versions = await api(`/api/notes/${id}/versions`);
      const length = [...(held()?.body_md || "")].length; // the server counts characters, not UTF-16 units
      body.innerHTML = versions.map((version) => noteVersionHtml(version, length)).join("")
        || emptyHtml(t("Pas encore d’ancien texte"), t("Quand tu modifies cette note, le texte d’avant arrive ici."));
      footer.hidden = !versions.length;
    });
    // One action at a time; the button keeps the focus while the server answers.
    let busy = false;
    const act = async (run) => {
      if (busy) return;
      busy = true;
      try {
        await run();
      } catch (failure) {
        const gone = failure.status === 404; // meanwhile, from another tab
        toast(gone ? t("Cet ancien texte n’existe plus.") : failure.message);
        if (gone) await load();
      } finally { busy = false; }
    };
    const show = () => {
      if (!dialog.isConnected) document.body.appendChild(dialog);
      removeDialogOnClose(dialog);
      dialog.showModal();
    };
    let asking = false;
    const purge = (button, path, question) => act(async () => {
      asking = true; // one dialog at a time (motion.js): the question closes the history, which then comes back as it was
      const yes = await confirmDialog({ ...question, confirmLabel: t("Supprimer définitivement") });
      asking = false;
      show();
      button.focus();
      if (!yes) return;
      await api(path, { method: "DELETE" });
      toast(t("Supprimé définitivement."));
      await load();
      (body.querySelector("summary") || dialog.querySelector("[data-close]")).focus();
    });
    body.addEventListener("toggle", ({ target }) => {
      if (!target.open || target.dataset.read) return;
      target.dataset.read = "true";
      const box = target.querySelector(".note-version-text");
      fillHistory(box, async () => { box.innerHTML = oldNoteHtml(await api(`/api/notes/versions/${target.dataset.version}`)); });
    }, true); // this event does not bubble
    dialog.addEventListener("click", ({ target }) => {
      if (target === dialog || target.closest("[data-close]")) return dialog.close();
      const version = versions.find((entry) => entry.id === Number(target.closest("[data-version]")?.dataset.version));
      if (target.closest("[data-restore]")) act(async () => {
        const changed = await restoreNoteVersion(id, version.id);
        toast(changed ? t("L’ancien texte est de retour. Celui d’avant est devenu une version.") : t("Rien à changer : la note a déjà ce texte."));
        dialog.close();
        if (!document.getElementById("knowledgeView")) return;
        if (notesUI.active === id && !notesUI.drafts.has(id)) notesUI.paint(id);
        notesUI.reload().catch(() => {}); // the banner says when the server is away
      });
      else if (target.closest("[data-purge]")) purge(target, `/api/notes/versions/${version.id}`, {
        title: t("Supprimer définitivement cet ancien texte ?"),
        message: t("« {0} », {1}. La note et ses autres versions restent.", [noteTitle(version.title), formatDate(version.saved_at)]),
      });
      else if (target.closest("[data-purge-all]")) purge(target, `/api/notes/${id}/versions`, {
        title: t("Supprimer définitivement l’historique de « {0} » ?", [name]),
        message: t("Ce qui part : {0}. La note garde son texte actuel.", [plural(versions.length, "ancien texte", "anciens textes")]),
      });
    });
    dialog.addEventListener("close", () => {
      if (asking) return;
      // By name: after a restore or a question, the button that opened this is no longer the one the browser remembers.
      if (!document.querySelector("dialog[open]")) document.getElementById("noteHistory")?.focus({ preventScroll: true });
      freshenNotes(); // an open dialog holds back what other tabs changed
    });
    show();
    load();
  }

  async function renderNotePreview(body) {
    const target = document.getElementById("notePreview");
    if (!target) return;
    if (!body.trim()) {
      target.innerHTML = `<p class="panel-description">${t("Rien à afficher pour l’instant.")}</p>`;
      return;
    }
    try {
      const { html } = await api("/api/notes/render", { method: "POST", body: JSON.stringify({ body_md: body }) });
      if (document.getElementById("noteBody")?.value === body) target.innerHTML = html;
    } catch (failure) {
      target.textContent = failure.message;
    }
  }

  // Every search starts with the best match ("rank"). A sort picked during a search ends with it; one picked without a search is for the list alone.
  const notesSort = () => (notesUI.q.trim() ? notesUI.searchSort || "rank" : notesUI.sort);

  async function loadNotesList() {
    const params = new URLSearchParams();
    if (notesUI.q.trim()) params.set("q", notesUI.q.trim());
    else notesUI.searchSort = "";
    if (notesUI.tag) params.set("tag", notesUI.tag);
    if (notesSort() !== "rank") params.set("sort", notesSort()); // without a sort, the server ranks
    const asked = ++notesUI.clock;
    const data = await api(`/api/notes?${params}`);
    if (asked < notesUI.listed) return; // a list asked later is already here
    notesUI.listed = asked;
    // A version does not say which of two is newer: a save answered after this list was asked for wins over the list.
    data.notes = data.notes.map((note) => {
      const save = notesUI.saves.get(note.id);
      if (!(save?.at > asked)) return note;
      if (save.note.version !== note.version) freshenNotes(); // the list may be the newer one: ask again
      return { ...note, ...save.note };
    });
    notesUI.server = new Map(data.notes.map((note) => [note.id, noteBase(note)]));
    notesUI.notes = data.notes.map(withDraft);
    notesUI.tags = data.tags;
    if (!params.has("q") && !params.has("tag")) notesUI.total = data.notes.length;
  }

