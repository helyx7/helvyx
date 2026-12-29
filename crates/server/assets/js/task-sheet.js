  // ---------- Task detail sheet (auto-save, like Réglages) ----------
  function dateInputValue(value) {
    const local = localDateTimeValue(value);
    return local ? local.slice(0, 10) : "";
  }

  function timeInputValue(value) {
    const local = localDateTimeValue(value);
    return local ? local.slice(11, 16) : "";
  }

  // Date + optional time -> ISO. A date without time means end of the working day.
  function combineDue(date, time) {
    if (!date) return null;
    const [hours, minutes] = (time || "18:00").split(":").map(Number);
    const due = new Date(`${date}T00:00`);
    due.setHours(hours, minutes, 0, 0);
    return Number.isNaN(due.getTime()) ? null : due.toISOString();
  }

  function priorityControl(name, value) {
    return `<div class="segmented priority-picker" role="radiogroup" aria-label="${t("Priorité")}">
      ${[1, 0, 2, 3].map((p) => `<label><input type="radio" name="${name}" value="${p}" ${Number(value) === p ? "checked" : ""}><span>${PRIORITY_LABEL[p]}</span></label>`).join("")}
    </div>`;
  }

  function dueShortcuts(target, { none = true } = {}) {
    const monday = startOfDay((8 - new Date().getDay()) % 7 || 7);
    return `<div class="due-shortcuts" data-due-target="${target}">
      <button type="button" data-date="${localDateTimeValue(startOfDay(0)).slice(0, 10)}">${t("Aujourd’hui")}</button>
      <button type="button" data-date="${localDateTimeValue(startOfDay(1)).slice(0, 10)}">${t("Demain")}</button>
      <button type="button" data-date="${localDateTimeValue(monday).slice(0, 10)}">${t("Lundi")}</button>
      <button type="button" data-date="${localDateTimeValue(startOfDay(7)).slice(0, 10)}">${t("+1 semaine")}</button>
      ${none ? `<button type="button" data-date="">${t("Sans date")}</button>` : ""}
    </div>`;
  }

  function checklistEditor(task, removing = new Map()) {
    const items = Array.isArray(task.checklist) ? [...task.checklist].filter((item) => !removing.has(item.id)).sort((a, b) => (a.position ?? 0) - (b.position ?? 0)) : [];
    return `<section class="sheet-section" aria-labelledby="checklistHeading">
      <h3 id="checklistHeading">${t("Liste de contrôle {0}", [items.length ? `<span class="checklist-count">${items.filter((i) => i.done).length}/${items.length}</span>` : ""])}</h3>
      <ul class="checklist" id="checklistItems">${items.map((item, index) => `<li data-check-id="${Number(item.id)}">
        <label class="check"><input type="checkbox" ${item.done ? "checked" : ""} data-check-toggle="${Number(item.id)}"><span>${esc(item.text)}</span></label>
        <span class="checklist-tools">
          ${iconButton("chevronUp", t("Monter"), { ariaLabel: t("Monter « {0} »", [item.text]), attrs: `data-check-move="${Number(item.id)}" data-dir="-1"${index === 0 ? " disabled" : ""}` })}
          ${iconButton("chevronDown", t("Descendre"), { ariaLabel: t("Descendre « {0} »", [item.text]), attrs: `data-check-move="${Number(item.id)}" data-dir="1"${index === items.length - 1 ? " disabled" : ""}` })}
          ${iconButton("close", t("Supprimer"), { ariaLabel: t("Supprimer « {0} »", [item.text]), attrs: `data-check-remove="${Number(item.id)}"` })}
        </span>
      </li>`).join("")}</ul>
      <div class="checklist-add" id="checklistAdd"><label class="visually-hidden" for="checklistNew">${t("Nouvel élément")}</label><input id="checklistNew" maxlength="200" placeholder="${t("Ajouter un élément…")}" autocomplete="off" enterkeyhint="done"><button class="btn btn-small" type="button" data-check-add>${icons.add}<span>${t("Ajouter")}</span></button></div>
    </section>`;
  }

  // One editor for tasks and events: same sheet, head, sections and foot (same CSS classes); each type
  // brings its own fields. `data-kind` on the dialog says which one is open.
  function editorSheet({ id, kind, status, title, body, foot }) {
    document.getElementById(id)?.remove();
    const sheet = document.createElement("dialog");
    sheet.id = id;
    sheet.className = "sheet editor-sheet";
    sheet.dataset.kind = kind;
    sheet.setAttribute("aria-labelledby", `${id}Title`);
    sheet.innerHTML = `<form class="sheet-panel editor-form" novalidate>
      <header class="sheet-head">
        <div class="sheet-head-copy"><p class="sheet-status">${status}</p>${title}</div>
        ${iconButton("close", t("Fermer"), { attrs: "data-close" })}
      </header>
      <div class="sheet-body">${body}</div>
      <footer class="sheet-foot">${foot}</footer>
    </form>`;
    document.body.appendChild(sheet);
    setupSheetDrag(sheet);
    sheet.querySelectorAll("[data-close]").forEach((button) => button.addEventListener("click", () => sheet.close()));
    sheet.addEventListener("click", (event) => { if (event.target === sheet) sheet.close(); });
    removeDialogOnClose(sheet);
    const field = sheet.querySelector("textarea.sheet-title");
    if (field) {
      const autoHeight = () => { field.style.height = "auto"; field.style.height = `${field.scrollHeight}px`; };
      field.addEventListener("input", autoHeight);
      field.addEventListener("keydown", (event) => { if (event.key === "Enter") { event.preventDefault(); field.blur(); } });
      sheet.addEventListener("editor-shown", autoHeight);
    }
    return sheet;
  }
  // The sheet's danger menu (« Retirer ou supprimer »), shared by both types.
  const editorDanger = (buttons) => (buttons ? `<details class="row-more sheet-danger"><summary>${icons.more}<span>${t("Retirer ou supprimer")}</span></summary><div class="move-menu-list">${buttons}</div></details>` : "");

  async function openTaskDetail(id) {
    const removing = new Map(); // checklist items hidden until their undo window ends
    let task = (state.allTasks || []).find((entry) => Number(entry.id) === Number(id));
    try {
      const fresh = await optionalApi(`/api/tasks/${Number(id)}`);
      if (fresh && fresh.id) task = fresh.task || fresh;
      if (!task) task = (await api("/api/tasks?view=all&recent_done=true")).find((entry) => Number(entry.id) === Number(id));
    } catch (failure) {
      if (!task) return toast(failure.message);
    }
    if (!task) return toast(t("Tâche introuvable. Actualise la liste."));
    if (!state.categories) state.categories = await api("/api/categories").catch(() => []);
    state.tagList = await optionalApi("/api/tasks/tags").catch(() => state.tagList || []) || [];
    const caps = state.taskCaps || taskCaps([task]);
    const editable = task.status === "open" || task.status === "late";
    const sheet = editorSheet({
      id: "taskSheet",
      kind: "task",
      status: `${originChip(task, "task")}${taskTag(task)}${task.managed_by_source ? `<span class="tag is-quiet">${t("Importée d’une source")}</span>` : ""}`,
      title: `<label class="visually-hidden" for="taskSheetTitle">${t("Titre")}</label>
          <textarea id="taskSheetTitle" name="title" rows="1" maxlength="240" class="sheet-title" ${editable ? "" : "readonly"}>${esc(task.title)}</textarea>`,
      body: `
        ${editable ? "" : `<p class="field-hint">${t("Cette tâche est terminée ou retirée : ses détails sont en lecture seule.")}</p>`}
        <section class="sheet-section">
          <h3>${t("Échéance")}</h3>
          <div class="form-grid">
            <label class="form-field">${t("Date")}<input name="due_date" type="date" value="${dateInputValue(task.due_at)}" ${editable ? "" : "disabled"}></label>
            <label class="form-field">${t("Heure (facultative)")}<input name="due_time" type="time" value="${task.due_all_day ? "" : timeInputValue(task.due_at)}" ${editable ? "" : "disabled"}></label>
          </div>
          ${editable ? dueShortcuts("sheet") : ""}
          ${task.source_missing ? `<p class="field-hint">${t("Sa ligne est absente de la note Obsidian.")}</p>` : ""}
          ${task.scheduled_date || task.start_date ? `<p class="field-hint">${[task.scheduled_date ? t("Prévue le {0}.", [dayLabel(task.scheduled_date)]) : "", task.start_date ? t("Commence le {0}.", [dayLabel(task.start_date)]) : "", t("Vient de ta note Obsidian.")].filter(Boolean).join(" ")}</p>` : ""}
          ${editable ? `<div class="snooze-row" aria-label="${t("Me rappeler plus tard")}"><span class="agenda-tasks-label">${t("Me rappeler")}</span>${[["1h", t("Dans 1 h")], ["evening", t("Ce soir 18:00")], ["tomorrow", t("Demain 08:00")], ["monday", t("Lundi 08:00")]].map(([preset, label]) => `<button type="button" data-snooze="${preset}">${label}</button>`).join("")}</div>` : ""}
        </section>
        <section class="sheet-section">
          <h3>${t("Priorité")}</h3>
          ${priorityControl("priority", task.priority)}
        </section>
        <section class="sheet-section">
          <label class="form-field">${t("Catégorie")}<input name="category" list="sheetCategories" maxlength="40" value="${esc(task.category || "")}" placeholder="${t("Sans catégorie")}" autocomplete="off" ${editable ? "" : "disabled"}></label>
          <datalist id="sheetCategories">${(state.categories || []).map((category) => `<option value="${esc(category.name)}">`).join("")}</datalist>
        </section>
        ${caps.tags ? `<section class="sheet-section"><label class="form-field">${t("Étiquettes")}<input name="tags" maxlength="200" value="${esc(taskTags(task).join(", "))}" placeholder="${t("stage, oral")}" autocomplete="off" ${editable ? "" : "disabled"}></label>
          ${editable && (state.tagList || []).length ? `<div class="tag-suggestions" aria-label="${t("Étiquettes fréquentes")}">${state.tagList.slice(0, 8).map((entry) => `<button type="button" data-add-tag="${esc(entry.tag)}">#${esc(entry.tag)}</button>`).join("")}</div>` : ""}
          <p class="field-hint">${t("Sépare les étiquettes par des virgules.")}</p></section>` : ""}
        ${caps.description ? `<section class="sheet-section">
          <div class="sheet-md-head"><h3>${t("Notes")}</h3><div class="segmented" role="group" aria-label="${t("Lire ou modifier")}">
            <button type="button" data-desc-tab="read" aria-pressed="${Boolean(task.description?.trim())}">${t("Lire")}</button>
            <button type="button" data-desc-tab="write" aria-pressed="${!task.description?.trim()}">${t("Modifier")}</button>
          </div></div>
          <div class="doc-rendered sheet-md-preview" data-md ${task.description?.trim() ? "" : "hidden"}>${esc(task.description || "")}</div>
          <textarea name="description" rows="4" maxlength="4000" aria-label="${t("Notes")}" placeholder="${t("Détails, liens, étapes…")}" ${task.description?.trim() ? "hidden" : ""}>${esc(task.description || "")}</textarea></section>` : ""}
        ${caps.checklist ? checklistEditor(task, removing) : ""}
        ${caps.recurrence ? `<section class="sheet-section"><label class="form-field">${t("Répétition")}<select name="recurrence" ${editable ? "" : "disabled"}>
          ${recurrenceOptions(task.recurrence)}
        </select></label>
          ${task.recurrence ? `<label class="form-field">${t("Compter à partir de")}<select name="recurrence_from" ${editable ? "" : "disabled"}><option value="due" ${task.recurrence.from !== "completion" ? "selected" : ""}>${t("La date prévue (calendrier fixe)")}</option><option value="completion" ${task.recurrence.from === "completion" ? "selected" : ""}>${t("Le jour où je la termine")}</option></select></label>` : ""}
          <p class="field-hint">${t("Quand tu termines une tâche répétée, la suivante est créée avec la prochaine date.")}</p></section>` : ""}
        <p class="form-error" id="taskSheetError" role="alert"></p>
        <p class="save-status" id="taskSheetStatus" role="status" aria-live="polite">${t("Chaque modification s’enregistre automatiquement.")}</p>
      `,
      foot: `
        <div class="sheet-foot-main">
          ${editable ? `<button class="btn" type="button" data-sheet-action="complete">${icons.check}<span>${t("Terminée")}</span></button>` : `<button class="btn" type="button" data-sheet-action="reopen">${icons.sync}<span>${t("Rouvrir")}</span></button>`}
          ${editable && isOverdue(task) ? `<button class="btn" type="button" data-sheet-action="keep_overdue">${t("Garder en retard")}</button><button class="btn btn-quiet" type="button" data-sheet-reschedule>${t("Reporter")}</button>` : ""}
        </div>
        ${editorDanger(`${editable ? `<button type="button" class="task-dismiss" data-sheet-action="dismiss">${t("Retirer de Helvyx")}<small>${t("La source reste intacte.")}</small></button>` : ""}
          <button type="button" class="source-remove" data-sheet-action="delete">${t("Mettre à la corbeille")}<small>${t("Restaurable pendant 30 jours.")}</small></button>`)}
      `,
    });
    const form = sheet.querySelector("form");
    const status = sheet.querySelector("#taskSheetStatus");
    const error = sheet.querySelector("#taskSheetError");
    let saving = Promise.resolve();
    let pending = 0;
    let changed = false;
    const refuse = (message) => { if (sheet.open) error.textContent = message; else toast(message); };
    // Returns why it was not saved, or nothing.
    const patch = (body, { label = t("Enregistré."), keepalive = false } = {}) => {
      error.textContent = "";
      status.textContent = t("Enregistrement…");
      pending += 1;
      const send = async () => {
        try {
          const updated = await api(`/api/tasks/${task.id}`, { method: "PATCH", body: JSON.stringify(body), keepalive });
          if (updated && updated.id) Object.assign(task, updated);
          changed = true;
          if (pending === 1) status.textContent = label;
          return "";
        } catch (failure) {
          status.textContent = "";
          refuse(failure.message);
          return failure.message;
        } finally {
          pending -= 1;
        }
      };
      const sent = keepalive ? send() : saving.then(send); // a page that goes away cannot wait its turn
      saving = Promise.all([saving, sent]);
      return sent;
    };
    // The browser sends "change" at each digit of a typed date: year 0002, 0020… A typed date or hour is saved when the field
    // is left, on Enter, or when the sheet or the page closes; a picked one at once, unless the field was typed in before.
    const { due_date: dueDate, due_time: dueTime } = form.elements;
    const kept = new Map([dueDate, dueTime].map((field) => [field, field.value]));
    let typing = null; // the field being typed in
    let typed = false; // it holds a change that is not saved yet
    let digits = 0; // typed one after the other
    let notSaved = ""; // why the last date was not saved
    let unsaved = 0; // requests that the end of the page would stop
    const saveDue = ({ keepalive = false } = {}) => {
      if (!typing) typed = false;
      notSaved = "";
      [dueDate, dueTime].forEach((field) => { if (field !== typing) kept.set(field, field.value); });
      if (!keepalive) unsaved += 1;
      patch(duePatch(kept.get(dueDate), kept.get(dueTime)), { keepalive }).then((reason) => {
        notSaved = reason;
        if (!keepalive) unsaved -= 1;
        if (typing && typing.value === kept.get(typing)) typed = false;
      });
    };
    const dueReady = (field) => !field.validity.badInput && (field !== dueDate || !field.value || /^2[01]\d\d-/.test(field.value));
    const settleDue = () => {
      const field = typing;
      if (!field || (sheet.open && document.activeElement === field)) return; // another window came in front: the user may go on
      if (!dueReady(field)) {
        notSaved = error.textContent = t("Date ou heure incomplète : elle n’est pas enregistrée.");
        field.value = ""; // half a date shows an empty value: without this, the same value again changes nothing
        field.value = kept.get(field);
        typed = false;
      }
      typing = null;
      if (typed) saveDue();
    };
    // A hidden page may never come back. Day and month typed before the old year make a whole date too, and an hour may still
    // get its minutes: only a date typed in one go, all 8 digits, is known to be finished. Else what was kept before stays.
    // It counts as typed until the answer: Firefox may stop this script, or drop its request, when the page goes, and the next
    // event (pagehide, then visibilitychange) sends it again.
    const leaving = () => {
      const finished = typed && typing === dueDate && digits === 8 && dueReady(dueDate);
      if (finished) kept.set(dueDate, dueDate.value);
      if (finished || unsaved) saveDue({ keepalive: true });
    };
    const hidden = () => { if (document.hidden) leaving(); };
    window.addEventListener("pagehide", leaving);
    document.addEventListener("visibilitychange", hidden);
    for (const field of [dueDate, dueTime]) {
      const restart = () => { digits = 0; }; // another part of the field, or a correction
      field.addEventListener("focus", restart);
      field.addEventListener("pointerdown", restart);
      field.addEventListener("keydown", (event) => {
        const shortcut = event.ctrlKey || event.altKey || event.metaKey || event.key === "Shift"; // they type nothing: Ctrl+1 is another tab
        if (!shortcut) digits = /^\d$/.test(event.key) ? digits + 1 : 0;
        if (event.key === "Enter" && typing) {
          field.blur(); // Firefox tells a year that is half typed only when the field is left
          field.focus();
        } else if (!["Enter", "Tab", "Escape", "Shift", "Alt", " ", "F4"].includes(event.key) && !event.altKey) typing = field; // Space, F4, Alt+Down: the calendar
      });
      field.addEventListener("focusout", settleDue);
    }
    const title = form.elements.title;
    form.addEventListener("change", (event) => {
      const field = event.target;
      if (field.name === "title") {
        const value = field.value.trim();
        if (!value) { error.textContent = t("Le titre ne peut pas être vide."); field.value = task.title; return; }
        if (value !== task.title) patch({ title: value });
      } else if (field.name === "due_date" || field.name === "due_time") {
        if (typing === field) typed = true;
        else if (dueReady(field)) saveDue();
      } else if (field.name === "priority") {
        patch({ priority: Number(field.value) });
      } else if (field.name === "category") {
        patch({ category: field.value.trim() || null });
      } else if (field.name === "tags") {
        patch({ tags: field.value.split(",").map((tag) => tag.trim().replace(/^#/, "")).filter(Boolean) });
      } else if (field.name === "description") {
        patch({ description: field.value.trim() || null });
      } else if (field.name === "recurrence") {
        patch({ recurrence: recurrenceFromChoice(field.value, task) });
      } else if (field.name === "recurrence_from" && task.recurrence) {
        patch({ recurrence: { ...task.recurrence, from: field.value } });
      }
    });
    form.addEventListener("submit", (event) => event.preventDefault());
    hydrateMarkdown(sheet);
    sheet.querySelectorAll("[data-desc-tab]").forEach((button) => button.addEventListener("click", () => {
      const read = button.dataset.descTab === "read";
      const field = form.elements.description;
      const preview = sheet.querySelector(".sheet-md-preview");
      sheet.querySelectorAll("[data-desc-tab]").forEach((tab) => tab.setAttribute("aria-pressed", String(tab === button)));
      preview.hidden = !read;
      field.hidden = read;
      if (!read) return field.focus();
      preview.textContent = field.value.trim() || t("Rien à afficher pour l’instant.");
      preview.toggleAttribute("data-md", Boolean(field.value.trim()));
      hydrateMarkdown(sheet);
    }));
    sheet.querySelectorAll("[data-add-tag]").forEach((button) => button.addEventListener("click", () => {
      const field = form.elements.tags;
      const tags = field.value.split(",").map((tag) => tag.trim()).filter(Boolean);
      if (!tags.some((tag) => fold(tag) === fold(button.dataset.addTag))) tags.push(button.dataset.addTag);
      field.value = tags.join(", ");
      field.dispatchEvent(new Event("change", { bubbles: true }));
    }));
    sheet.querySelectorAll(".due-shortcuts button").forEach((button) => button.addEventListener("click", () => {
      form.elements.due_date.value = button.dataset.date;
      if (!button.dataset.date) form.elements.due_time.value = "";
      saveDue();
    }));
    // Checklist: each action is its own request, sent after the one before. Rows that stay are kept, not drawn again: a tick
    // pressed while an answer arrives still counts, and the words being typed for the next item stay.
    const paintChecklist = () => {
      const list = sheet.querySelector("#checklistItems");
      if (!list || !sheet.isConnected) return;
      const fresh = document.createElement("div");
      fresh.innerHTML = checklistEditor(task, removing);
      sheet.querySelector("#checklistHeading").innerHTML = fresh.querySelector("#checklistHeading").innerHTML;
      const rows = [...fresh.querySelectorAll("[data-check-id]")];
      const key = (row) => `${row.dataset.checkId} ${row.querySelector("label").textContent}`;
      const shown = new Map([...list.children].map((row) => [key(row), row]));
      const kept = new Set(rows.map(key));
      const focused = document.activeElement;
      shown.forEach((row, name) => { if (!kept.has(name)) row.remove(); });
      rows.forEach((row, index) => {
        const own = shown.get(key(row)) || row;
        own.querySelector("[data-check-toggle]").checked = row.querySelector("[data-check-toggle]").checked;
        const moves = row.querySelectorAll("[data-check-move]");
        own.querySelectorAll("[data-check-move]").forEach((button, at) => { button.disabled = moves[at].disabled; });
        if (list.children[index] !== own) list.insertBefore(own, list.children[index] || null);
      });
      if (list.contains(focused)) focused.focus({ preventScroll: true }); // a row that moved lost it
    };
    let asked = 0;
    const checklistCall = (path, options, label) => {
      error.textContent = "";
      asked += 1;
      const call = saving.then(async () => {
        try {
          const updated = await api(`/api/tasks/${task.id}/checklist${path}`, options);
          if (updated && updated.id) Object.assign(task, updated);
          changed = true;
          status.textContent = label;
          return true;
        } catch (failure) {
          error.textContent = failure.message;
          return false;
        } finally {
          asked -= 1;
          if (!asked) paintChecklist(); // an older answer does not know the ticks made since
        }
      });
      saving = call;
      return call;
    };
    // Removal is deferred: the row hides at once, DELETE is sent when the undo bar closes (or on another toast or page leave).
    const undoRemovals = () => { removing.clear(); paintChecklist(); status.textContent = t("Rétabli."); };
    const commitRemovals = async ({ keepalive = false } = {}) => {
      const ids = [...removing.keys()];
      if (!ids.length) return;
      for (const id of ids) {
        try {
          Object.assign(task, await api(`/api/tasks/${task.id}/checklist/${id}`, { method: "DELETE", keepalive }));
        } catch (failure) {
          toast(failure.message);
        }
      }
      ids.forEach((id) => removing.delete(id));
      changed = true;
      if (sheet.open) { paintChecklist(); status.textContent = t("Élément supprimé."); } else refresh({ quiet: true });
    };
    const checklist = sheet.querySelector("#checklistItems");
    checklist?.addEventListener("change", (event) => {
      event.stopPropagation();
      const box = event.target;
      checklistCall(`/${box.dataset.checkToggle}`, { method: "PATCH", body: JSON.stringify({ done: box.checked }) }, box.checked ? t("Coché.") : t("Décoché."));
    });
    checklist?.addEventListener("click", (event) => {
      const button = event.target.closest("[data-check-remove], [data-check-move]");
      if (!button) return;
      if (button.dataset.checkRemove) {
        const id = Number(button.dataset.checkRemove);
        const item = (task.checklist || []).find((entry) => entry.id === id);
        if (!item || removing.has(id)) return; // already hidden: a second click does nothing
        removing.set(id, item);
        paintChecklist();
        const count = removing.size;
        const label = count === 1 ? t("« {0} »", [item.text]) : plural(count, "élément");
        toast(t("{0} supprimé{1}.", [label, count > 1 ? "s" : ""]), { key: `checklist-${task.id}`, label: t("Annuler|undo"), run: undoRemovals, commit: commitRemovals });
        return;
      }
      const ids = [...checklist.children].map((li) => Number(li.dataset.checkId));
      const from = ids.indexOf(Number(button.dataset.checkMove));
      const to = from + Number(button.dataset.dir);
      if (to < 0 || to >= ids.length) return;
      [ids[from], ids[to]] = [ids[to], ids[from]];
      checklistCall("/order", { method: "PUT", body: JSON.stringify({ ids }) }, t("Ordre enregistré."));
    });
    // A div, not a nested <form>: the sheet is already a form and HTML drops nested forms.
    const newItem = sheet.querySelector("#checklistNew");
    const addItem = async () => {
      const text = newItem.value.trim();
      newItem.focus();
      if (!text) return;
      newItem.value = ""; // free for the next one while this one is sent
      if (!await checklistCall("", { method: "POST", body: JSON.stringify({ text }) }, t("Élément ajouté."))) newItem.value = [text, newItem.value].filter(Boolean).join(" ");
    };
    sheet.querySelector("[data-check-add]")?.addEventListener("click", addItem);
    newItem?.addEventListener("keydown", (event) => {
      if (event.key === "Enter") { event.preventDefault(); addItem(); }
    });
    sheet.querySelectorAll("[data-snooze]").forEach((button) => button.addEventListener("click", async () => {
      error.textContent = "";
      await saving; // a date that is saved after the reminder erases it
      if (notSaved) { // said once: the next press sets the reminder without that date
        refuse(notSaved);
        notSaved = "";
        return;
      }
      try {
        const updated = await api(`/api/tasks/${task.id}/action`, { method: "POST", body: JSON.stringify({ action: "snooze", preset: button.dataset.snooze }) });
        sheet.close();
        toast(t("Rappel : {0}.", [updated?.remind_at ? formatDate(updated.remind_at, { weekday: "long" }) : button.textContent]));
        refresh({ quiet: true });
      } catch (failure) {
        error.textContent = failure.message;
      }
    }));
    sheet.querySelector("[data-sheet-reschedule]")?.addEventListener("click", () => {
      const date = form.elements.due_date;
      date.scrollIntoView({ block: "center" });
      date.focus();
      date.showPicker?.();
    });
    sheet.querySelectorAll("[data-sheet-action]").forEach((button) => button.addEventListener("click", async () => {
      const action = button.dataset.sheetAction;
      if (action === "delete") {
        try {
          await api(`/api/tasks/${task.id}`, { method: "DELETE" });
          sheet.close();
          toast(t("Mis à la corbeille."), { label: t("Annuler|undo"), run: () => restoreTrashItem("task", task.id) });
          refresh({ quiet: true });
          loadTrashCount();
        } catch (failure) {
          error.textContent = failure.message;
        }
        return;
      }
      if (action === "reopen") {
        try {
          await api(`/api/tasks/${task.id}/action`, { method: "POST", body: JSON.stringify({ action: "reopen" }) });
          sheet.addEventListener("close", () => onMotionEnd(sheet, () => openTaskDetail(task.id)), { once: true });
          sheet.close();
          toast(t("Tâche rouverte."));
          refresh({ quiet: true });
        } catch (failure) {
          error.textContent = failure.message;
        }
        return;
      }
      sheet.close();
      taskAction(task.id, action, null, "list");
    }));
    sheet.addEventListener("close", async () => {
      settleDue();
      if (notSaved && !toastState?.action) toast(notSaved); // never in the place of an "Annuler"
      await saving;
      window.removeEventListener("pagehide", leaving);
      document.removeEventListener("visibilitychange", hidden);
      if (changed) refresh({ quiet: true });
    }, { once: true });
    sheet.showModal();
    sheet.dispatchEvent(new Event("editor-shown"));
    title.focus();
    title.setSelectionRange(title.value.length, title.value.length);
  }

  // Recurrence as the API sends it: {freq, interval, weekdays (Mon=1), until}.
  function recurrenceChoice(rec) {
    if (!rec) return "";
    const days = (rec.weekdays || []).join(",");
    if (Number(rec.interval || 1) === 1 && !rec.until) {
      if (rec.freq === "daily") return "daily";
      if (rec.freq === "monthly") return "monthly";
      if (rec.freq === "weekly" && days === "1,2,3,4,5") return "weekdays";
      if (rec.freq === "weekly" && (rec.weekdays || []).length <= 1) return "weekly";
    }
    return "custom";
  }

  function recurrenceOptions(rec) {
    const current = recurrenceChoice(rec);
    const options = [["", t("Aucune")], ["daily", t("Chaque jour")], ["weekdays", t("Chaque jour de semaine")], ["weekly", t("Chaque semaine")], ["monthly", t("Chaque mois")]];
    if (current === "custom") options.push(["custom", t("Personnalisée (tous les {0} {1})", [Number(rec.interval) || 1, { daily: t("jours"), weekly: t("semaines"), monthly: t("mois") }[rec.freq] || ""])]);
    return options.map(([value, label]) => `<option value="${value}" ${current === value ? "selected" : ""}>${esc(label)}</option>`).join("");
  }

  function recurrenceFromChoice(choice, task) {
    if (!choice) return null;
    if (choice === "custom") return task.recurrence;
    if (choice === "weekdays") return { freq: "weekly", interval: 1, weekdays: [1, 2, 3, 4, 5] };
    if (choice === "weekly") {
      const day = task.due_at ? new Date(task.due_at).getDay() : new Date().getDay();
      return { freq: "weekly", interval: 1, weekdays: [day === 0 ? 7 : day] };
    }
    return { freq: choice, interval: 1 };
  }

