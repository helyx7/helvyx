  // One panel to create an event or a task, and to edit an event. Manual events (editable) are fully editable;
  // synced ones keep the source as reference: hide, note, reminders and colour only.
  const EVENT_COLORS = ["#ff5268", "#ff7a4d", "#e09a4a", "#e0b44a", "#d6589c", "#9d6bd6"];
  const EVENT_REPEAT = [["", t("Ne se répète pas")], ["FREQ=DAILY", t("Chaque jour")], ["FREQ=WEEKLY", t("Chaque semaine")], ["FREQ=MONTHLY", t("Chaque mois")], ["FREQ=YEARLY", t("Chaque année")]];
  // The clock of the browser, which its hour fields follow, not the one of the page's language.
  // shortcut: Chrome on macOS and Windows may follow the system instead; measure the field if AM/PM is cut there.
  const TWELVE_HOURS = new Intl.DateTimeFormat(undefined, { hour: "numeric" }).resolvedOptions().hour12;
  const webLink = (value) => (/^https?:\/\/[^\s/]/i.test(String(value || "")) ? String(value) : "");

  // ---------- Reminders: one chip each ----------
  const DAY_MINUTES = 1440;
  function reminderLabel(minutes, allDay = false) {
    if (!minutes) return allDay ? t("Le jour même") : t("À l’heure");
    if (minutes % DAY_MINUTES === 0) return t("{0} avant", [plural(minutes / DAY_MINUTES, "jour")]);
    const text = minutes % 60 === 0 ? `${minutes / 60} h` : `${minutes} min`;
    return allDay ? t("{0} avant minuit", [text]) : t("{0} avant", [text]);
  }

  // `values`: minutes, or days with `days`. null: the setting shared by every event, offered when `shared` says it in words.
  // Chips to tap on or off: the usual delays, and the user's own. The hidden input holds the list as JSON
  // and sends "input" and "change" like any field.
  function reminderField({ name, label, values, days = false, min = 0, max, count = 5, allDay = false, shared = "", none = t("Aucun rappel") }) {
    const unit = (value, text, checked = "") => `<label><input type="radio" name="${name}_unit" value="${value}" ${checked}><span>${text}</span></label>`;
    return `<div class="reminder-field" role="group" aria-label="${esc(label)}" data-reminders data-min="${min}" data-max="${max}" data-count="${count}" ${days ? "data-days" : ""} ${allDay ? "data-all-day" : ""} data-shared="${esc(shared)}" data-none="${esc(none)}">
      <input type="hidden" name="${name}" value="${esc(JSON.stringify(values))}">
      <div class="pick-chips"></div>
      <details class="reminder-other"><summary>${icons.add}<span>${t("Autre délai")}</span></summary>
        <div class="reminder-add">
          <input type="number" min="${min}" max="${max}" step="1" inputmode="numeric" value="${days ? 2 : 45}" aria-label="${t("Combien de temps avant")}" data-reminder-size>
          ${days ? `<span>${t("jours avant")}</span>` : `<div class="segmented" role="radiogroup" aria-label="${t("Unité")}">${unit(1, "min", "checked")}${unit(60, "h")}${unit(DAY_MINUTES, t("jours"))}</div>`}
          <button class="btn" type="button" data-reminder-add>${t("Ajouter")}</button>
        </div>
      </details>
      <p class="form-error" role="alert"></p>
    </div>`;
  }

  function bindReminders(scope) {
    scope.querySelectorAll("[data-reminders]").forEach((box) => {
      const input = box.querySelector('input[type="hidden"]');
      const size = box.querySelector("[data-reminder-size]");
      const error = box.querySelector(".form-error");
      const [min, max, count] = ["min", "max", "count"].map((key) => Number(box.dataset[key]));
      const inDays = "days" in box.dataset;
      const scale = inDays ? DAY_MINUTES : 1;
      const read = () => JSON.parse(input.value);
      const paint = () => {
        const values = read();
        const allDay = "allDay" in box.dataset;
        const usual = inDays ? [0, 1, 3, 7] : allDay ? [0, DAY_MINUTES, 2 * DAY_MINUTES, 7 * DAY_MINUTES] : [0, 10, 30, 60, DAY_MINUTES];
        const all = [...new Set([...usual.filter((value) => value >= min && value <= max), ...(values || [])])].sort((a, b) => a - b);
        const chip = (key, on, text) => `<button type="button" class="pick-chip" data-reminder="${key}" aria-pressed="${on}">${on ? icons.check : ""}<span>${esc(text)}</span></button>`;
        box.querySelector(".pick-chips").innerHTML = (box.dataset.shared ? chip("shared", values === null, t("Réglage commun : {0}", [box.dataset.shared])) : "")
          + chip("none", values?.length === 0, box.dataset.none)
          + all.map((value) => chip(value, Boolean(values?.includes(value)), reminderLabel(value * scale, allDay || inDays))).join("");
      };
      const set = (values) => {
        input.value = JSON.stringify(values);
        error.textContent = "";
        paint();
        for (const type of ["input", "change"]) input.dispatchEvent(new Event(type, { bubbles: true }));
      };
      const add = (value) => {
        const values = read() || [];
        if (!Number.isInteger(value) || value < min || value > max) return void (error.textContent = t("Choisis entre {0} et {1}.", [reminderLabel(min * scale, inDays).toLowerCase(), reminderLabel(max * scale)]));
        if (values.includes(value)) return void (error.textContent = t("Ce rappel est déjà choisi."));
        if (values.length >= count) return void (error.textContent = t("{0} rappels au maximum.", [count]));
        set([...values, value].sort((a, b) => b - a));
      };
      const addOther = () => add(size.valueAsNumber * Number(box.querySelector(".reminder-add :checked")?.value || 1));
      // The delay being typed is not a value of the form yet.
      for (const type of ["input", "change"]) box.querySelector(".reminder-add").addEventListener(type, (event) => event.stopPropagation());
      size.addEventListener("keydown", (event) => { if (event.key === "Enter" && !event.ctrlKey && !event.metaKey) { event.preventDefault(); addOther(); } });
      box.addEventListener("click", (event) => {
        if (event.target.closest("[data-reminder-add]")) return addOther();
        const key = event.target.closest("[data-reminder]")?.dataset.reminder;
        if (!key) return;
        const values = read();
        if (key === "none") set([]);
        else if (key === "shared") set(null);
        else if (values?.includes(Number(key))) set(values.filter((value) => value !== Number(key)));
        else add(Number(key));
        // The chips were drawn again: the focus stays on the same one.
        (box.querySelector(`[data-reminder="${key}"]`) || box.querySelector('[data-reminder="none"]')).focus({ preventScroll: true });
      });
      box.addEventListener("reminders-repaint", paint);
      paint();
    });
  }

  function openEventDialog(id) {
    return id ? openEditor({ id }) : openEditor();
  }

  // What the form of an event holds, one line for each thing that can also change elsewhere. Its days and hours are one.
  const EVENT_PARTS = [["title", t("Titre")], ["when", t("Quand")], ["rrule", t("Répétition")], ["reminders", t("Rappels")], ["location", t("Lieu")], ["url", t("Lien")],
    ["category", t("Catégorie")], ["description", t("Description")], ["color", t("Couleur")], ["note", t("Note personnelle")]];
  const WHEN_FIELDS = ["date", "start", "end_date", "end"];
  // A year being typed begins with zeros: 0002, 0020.
  const isHalf = (field) => field.validity.badInput || (field.type === "date" && field.value.startsWith("0"));
  const DAY_OR_HOUR = '[type="date"], [type="time"]';
  // One that is on screen: the hours of a whole day, or the fields of the other type, do not count.
  const halfTyped = (form) => [...form.querySelectorAll(DAY_OR_HOUR)].some((field) => isHalf(field) && !field.closest("[hidden]"));
  // The last whole value of each date and hour: it stands for one that is left half typed. An empty one counts only once it was left so.
  const keepWhole = (field) => { if (field.value && !isHalf(field)) field.dataset.whole = field.value; };
  function rememberWhole(form) {
    form.querySelectorAll(DAY_OR_HOUR).forEach(keepWhole);
    form.addEventListener("input", ({ target }) => { if (target.matches(DAY_OR_HOUR)) keepWhole(target); });
    form.addEventListener("focusin", ({ target }) => { if (target.matches(DAY_OR_HOUR) && !isHalf(target)) target.dataset.whole = target.value; });
  }
  // { part: text }
  function readParts(form) {
    const { elements } = form;
    const whole = (field) => (isHalf(field) ? field.dataset.whole ?? "" : field.value);
    const when = () => [...WHEN_FIELDS.map((name) => whole(elements[name])), elements.all_day.checked].join("|");
    return Object.fromEntries(EVENT_PARTS.filter(([part]) => elements[part === "when" ? "date" : part]).map(([part]) => [part, part === "when" ? when() : elements[part].value]));
  }
  function writePart(form, part, text) {
    const { elements } = form;
    if (part === "rrule" && ![...elements.rrule].some((radio) => radio.value === text)) form.querySelector(".pick-field .pick-chips").insertAdjacentHTML("beforeend", repeatChip(text, t("Personnalisée"), false));
    if (elements[part] instanceof RadioNodeList) return elements[part].forEach((radio) => { radio.checked = radio.value === text; });
    if (part !== "when") return void (elements[part].value = text);
    const [whole, ...values] = text.split("|").reverse();
    values.reverse().forEach((value, index) => { elements[WHEN_FIELDS[index]].value = value; });
    elements.all_day.checked = whole === "true";
  }

  const repeatChip = (value, label, checked) => `<label class="pick-chip"><input class="visually-hidden" type="radio" name="rrule" value="${esc(value)}" ${checked ? "checked" : ""}><span>${label}</span></label>`;
  // The days and hours of an event, as its four fields say them.
  function whenValues({ start_at: start, end_at: end, all_day: whole }) {
    // The last day, as said by a person: the end of a whole day is stored at the next midnight.
    const lastDay = end ? dateInputValue(whole ? addDays(new Date(end), -1) : end) : dateInputValue(start);
    return [dateInputValue(start), whole ? "09:00" : timeInputValue(start), lastDay, whole ? "10:00" : end ? timeInputValue(end) : ""];
  }
  // What the form would hold of this event: written in a copy, so that each field reads it in its own way.
  function partsOf(event, form) {
    const copy = form.cloneNode(true);
    const text = (part) => (part === "when" ? [...whenValues(event), Boolean(event.all_day)].join("|") : part === "reminders" ? JSON.stringify(event.reminders ?? null) : event[part] || "");
    Object.keys(readParts(form)).forEach((part) => writePart(copy, part, text(part)));
    return readParts(copy);
  }

  // Asks the open panel of an event to read it again; shell.js calls it when something changed on the server.
  let freshenEvent = () => {};

  // Panels closed with words in them, the last one last. A new one: the panel itself is kept, with all that was picked in it.
  // An event that exists: what was in its form (`typed`), the parts that differ from the server (`mine`) and what it had before (`was`), shown again over what it has by then.
  // One of an event, or made from an item or a past event (`tied`), comes back only there; the others come back with the next "Nouveau" too.
  // shortcut: they live in this page only, a reload empties them; keep them on the device (as note drafts) if that is missed.
  const keptPanels = new Set(); // { from, tied, reopen, typed, mine, was }
  let keptFor = null; // the user they belong to

  // `kind` is the type shown first when creating; `seed` fills a new task (title, due_at, category, item_id, decide_event), `typed` when its title was typed by hand; `saved` runs once it is created.
  // `at`: { date, time } picked in the Agenda, for an event of one hour; without a time, the usual one. `fresh`: no kept panel.
  // One opening at a time: a second click while the server answers opens nothing more.
  let opening = null;
  function openEditor(asked) {
    return opening ||= openPanel(asked).finally(() => { opening = null; });
  }

  async function openPanel({ id = null, kind = "event", seed = {}, at = null, fresh = false } = {}) {
    if (keptFor !== state.user?.username) { keptPanels.clear(); keptFor = state.user?.username; }
    const tied = Boolean(id || seed.item_id || seed.decide_event);
    // The title, date and category of an item or a past event may change while the words wait.
    const from = id ? `event ${Number(id)}` : JSON.stringify(tied ? [seed.item_id, seed.decide_event] : seed);
    const kept = !fresh && [...keptPanels].reverse().find((panel) => panel.from === from || (!panel.tied && !tied && !seed.title));
    if (kept && !id) return kept.reopen({ kind, seed, at });
    let event = id ? (state.events || []).find((entry) => Number(entry.id) === Number(id)) : null;
    if (id) {
      const series = await optionalApi(`/api/events/${Number(id)}`);
      if (series && series.id) event = { ...series, occurrence_start: event?.occurrence_start || series.occurrence_start };
    }
    if (id && !event) return toast(t("Événement introuvable. Actualise l’agenda."));
    const [, shared] = await Promise.all([loadCategories(), optionalApi("/api/notifications/settings").catch(() => null)]);
    const creating = !event;
    // A task made from an item or a past event stays a task.
    const switchable = creating && !tied;
    const editable = creating || event.editable === true;
    const linked = event && event.item_id && (state.allTasks || []).some((task) => task.item_id === event.item_id);
    const base = at ? new Date(`${at.date}T00:00`) : state.agendaDay && creating ? new Date(state.agendaDay) : startOfDay(0);
    const start = event ? event.start_at : combineDue(isoDate(base), at?.time || "10:00");
    const end = event?.end_at || (event ? null : new Date(new Date(start).getTime() + 3600000).toISOString());
    const [firstDay, startHour, lastDay, endHour] = whenValues({ start_at: start, end_at: end, all_day: event?.all_day });
    const field = (label, html, wide = false) => `<label class="form-field${wide ? " is-wide" : ""}">${label}${html}</label>`;
    const only = (type) => (creating ? `data-only="${type}"` : "");
    const color = (event?.color || "").toLowerCase();
    const colors = [...new Set([...EVENT_COLORS, color].filter(Boolean))]; // the event may have a colour of its own
    const says = (values, allDay) => (values?.length ? values.map((value) => reminderLabel(value, allDay)).join(", ").toLowerCase() : t("aucun rappel"));
    const settings = shared?.settings || {};
    const sharedWords = (allDay) => (settings.events_enabled === false ? t("rappels d’événements en pause")
      : allDay ? says((settings.event_all_day_lead_days || [0]).map((days) => days * DAY_MINUTES), true) : says(settings.event_lead_minutes || [30], false));
    const status = event
      ? `${originChip(event, "event")}${editable ? "" : `<span class="tag is-quiet">${t("Synchronisé")}</span>`}${event.recurring ? `<span class="tag is-quiet">${t("Répété")}</span>` : ""}${event.hidden ? `<span class="tag is-quiet">${t("Masqué")}</span>` : ""}`
      : `<span class="tag">${seed.decide_event ? t("Tâche depuis un événement passé") : seed.item_id ? t("Tâche depuis cet élément") : t("Nouveau")}</span>`;
    const typeSwitch = switchable ? `<div class="segmented kind-switch" role="radiogroup" aria-label="${t("Type")}">
        ${[["event", t("Événement"), "calendar", "1"], ["task", t("Tâche"), "check", "2"]].map(([value, label, icon, key]) => `<label title="Alt+${key}"><input type="radio" name="kind" value="${value}" ${kind === value ? "checked" : ""}>${icons[icon]}<span>${label}</span></label>`).join("")}
      </div>` : "";
    const dialog = editorSheet({
      id: "eventDialog",
      kind: creating ? kind : "event",
      status,
      title: editable
        ? `<label class="visually-hidden" for="eventDialogTitle">${t("Titre")}</label><textarea id="eventDialogTitle" name="title" rows="1" maxlength="240" required class="sheet-title">${esc(event?.title || seed.title || "")}</textarea>`
        : `<h2 class="sheet-title" id="eventDialogTitle">${esc(event.title)}</h2>`,
      body: `
        ${typeSwitch}
        ${editable ? "" : `<p class="field-hint">${t("Synchronisé ({0}) : la source reste la référence. Tu peux le masquer, l’annoter, choisir des rappels et une couleur.", [esc(event.category || t("calendrier"))])}</p>`}
        ${creating ? `<section class="sheet-section">
          <div class="quick-preview" id="quickPreview"></div>
          <p class="field-hint" data-only="event">${t("Écris librement dans le titre : « demain », « lundi de 14h à 16h ».")}</p>
          <p class="field-hint" data-only="task">${t("Écris librement dans le titre : « demain », « lundi 14h »,")} <strong>!1</strong> ${t("très importante,")} <strong>#${t("mot")}</strong> ${t("pour une étiquette.")}</p>
        </section>
        <section class="sheet-section" data-only="task">
          <div class="form-grid">
            ${field(t("Échéance"), `<input name="due_date" type="date" value="${dateInputValue(seed.due_at)}">`)}
            ${field(t("Heure (facultative)"), `<input name="due_time" type="time" value="${timeInputValue(seed.due_at)}">`)}
          </div>
          ${dueShortcuts("composer")}
          <span class="form-field">${t("Priorité")}</span>${priorityControl("priority", 0)}
        </section>` : ""}
        <section class="sheet-section" ${only("event")}>
          <h3>${t("Quand")}</h3>
          ${event && repeatPartial(event) ? `<p class="repeat-partial is-note" tabindex="-1">${icons.alert}<span>${t("Helvyx ne lit pas toute la répétition de cet événement. Des dates peuvent manquer. Vérifie-les dans l’agenda d’origine.")}</span></p>` : ""}
          ${editable ? `<label class="switch-field is-inline"><span>${t("Journée entière")}</span><span class="switch"><input type="checkbox" role="switch" name="all_day" ${event?.all_day ? "checked" : ""}><span class="visually-hidden">${t("Journée entière")}</span></span></label>
          <div class="event-span${TWELVE_HOURS ? " is-12h" : ""}">
            ${field(t("Début"), `<input name="date" type="date" value="${firstDay}">`)}
            ${field(t("Heure de début"), `<input name="start" type="time" value="${startHour}">`)}
            ${field(t("Fin"), `<input name="end_date" type="date" aria-describedby="eventEndDay" value="${lastDay}">`)}
            ${field(t("Heure de fin"), `<input name="end" type="time" aria-describedby="eventEndDay" value="${endHour}">`)}
          </div>
          <p class="field-hint" id="eventEndDay" aria-live="polite"></p>
          ${dueShortcuts("event", { none: false })}
          <div class="due-shortcuts" aria-label="${t("Durée")}" data-hours>${[[30, "30 min"], [60, "1 h"], [90, "1 h 30"], [120, "2 h"]].map(([minutes, label]) => `<button type="button" data-duration="${minutes}">${label}</button>`).join("")}</div>
          <fieldset class="form-field pick-field"><legend>${t("Répétition")}</legend><div class="pick-chips">
            ${[...EVENT_REPEAT, ...(event?.rrule && !EVENT_REPEAT.some(([value]) => value === event.rrule) ? [[event.rrule, t("Personnalisée")]] : [])].map(([value, label]) => repeatChip(value, label, (event?.rrule || "") === value)).join("")}
            ${creating ? `<label class="pick-chip" data-other-repeat hidden><input class="visually-hidden" type="radio" name="rrule" value="other"><span>${t("Personnalisée")}</span></label>` : ""}
          </div></fieldset>`
          : `<p class="event-summary">${icons.clock}${esc(relativeWhen({ ...event, start_at: occStart(event), end_at: occEnd(event) }, new Date()))}${event.location ? ` · ${icons.pin}${esc(event.location)}` : ""}</p>`}
        </section>
        <section class="sheet-section" ${only("event")}>
          <h3>${t("Rappels")}</h3>
          ${reminderField({ name: "reminders", label: t("Rappels de l’événement"), values: event?.reminders ?? null, max: 7 * DAY_MINUTES, allDay: Boolean(event?.all_day), shared: sharedWords(Boolean(event?.all_day)) })}
        </section>
        ${editable ? `<section class="sheet-section" ${only("event")}>
          <div class="form-grid">
            ${field(t("Lieu"), `<input name="location" maxlength="200" value="${esc(event?.location || "")}">`)}
            ${field(t("Lien"), `<input name="url" type="url" inputmode="url" maxlength="2000" value="${esc(event?.url || "")}" placeholder="https://…" autocomplete="off">`)}
          </div>
          ${webLink(event?.url) ? `<a class="btn btn-small event-join" href="${esc(webLink(event.url))}" target="_blank" rel="noopener noreferrer">${t("Rejoindre")}</a>` : ""}
        </section>
        <section class="sheet-section">
          ${field(t("Catégorie"), `<input name="category" maxlength="40" value="${esc(event?.category || seed.category || "")}" placeholder="${t("Sans catégorie")}" autocomplete="off">`)}
          <div class="pick-chips is-row" role="group" aria-label="${t("Catégories")}">${allCategories(event?.category || seed.category || "").map((name) => `<button type="button" class="pick-chip" data-category="${esc(name)}">${esc(name)}</button>`).join("")}</div>
          ${field(t("Description"), `<textarea name="description" rows="3" maxlength="20000" placeholder="${t("Markdown accepté")}">${esc(event?.description || "")}</textarea>`)}
        </section>` : ""}
        <section class="sheet-section" ${only("event")}>
          <fieldset class="form-field color-field"><legend>${t("Couleur")}</legend><div class="color-swatches">
            <label title="${t("Celle de l’agenda")}"><input type="radio" name="color" value="" ${color ? "" : "checked"}><span class="swatch is-auto">A</span></label>
            ${colors.map(esc).map((hex) => `<label title="${hex}"><input type="radio" name="color" value="${hex}" ${color === hex ? "checked" : ""}><span class="swatch" style="--swatch:${hex}"></span></label>`).join("")}
          </div></fieldset>
        </section>
        <section class="sheet-section event-note-field" ${only("event")}>
          <div class="sheet-md-head"><h3>${t("Note personnelle")}</h3>
            <div class="note-tabs" role="tablist" aria-label="${t("Lire ou modifier la note")}"><button type="button" role="tab" id="eventNoteTabPreview" aria-controls="eventNotePreview" data-note-tab="preview">${t("Lire")}</button><button type="button" role="tab" id="eventNoteTabWrite" aria-controls="eventNoteWrite" data-note-tab="write">${t("Modifier")}</button></div></div>
          <div id="eventNoteWrite" class="note-write" role="tabpanel" aria-labelledby="eventNoteTabWrite"><textarea name="note" rows="3" maxlength="5000" aria-label="${t("Note personnelle")}" placeholder="${t("Matériel, à préparer… (Markdown)")}">${esc(event?.note || "")}</textarea></div>
          <div class="obsidian-doc doc-rendered sheet-md-preview" id="eventNotePreview" role="tabpanel" aria-labelledby="eventNoteTabPreview" data-note-preview></div>
        </section>
        ${seed.decide_event ? "" : `<section class="sheet-section event-links" data-links aria-label="${t("Documents et notes liés")}"></section>`}
        <p class="form-error" role="alert" id="editorError"></p>`,
      foot: `
        <div class="sheet-foot-main">
          <button class="btn btn-primary" type="submit" title="${t("Ctrl+Entrée")}">${icons.check}<span data-submit-label>${creating ? t("Ajouter") : t("Enregistrer")}</span></button>
          <button class="btn btn-quiet" type="button" data-empty hidden>${creating ? t("Vider le formulaire") : t("Abandonner mes changements")}</button>
          ${event && !linked ? `<button class="btn" type="button" data-event-task>${icons.add}<span>${t("Créer une tâche")}</span></button>` : ""}
        </div>
        ${editorDanger(event ? `${editable ? "" : `<button type="button" class="task-dismiss" data-event-hide>${event.hidden ? t("Ne plus masquer") : t("Masquer")}<small>${t("Reste dans la source, caché dans Helvyx.")}</small></button>`}
          ${editable ? `<button type="button" class="source-remove" data-event-delete>${t("Mettre à la corbeille")}<small>${t("Restaurable pendant 30 jours.")}</small></button>` : ""}` : "")}`,
    });
    // The end of the double click that opened the panel, beside it, does not close it.
    if (creating) dialog.addEventListener("click", (click) => { if (click.target === dialog && click.detail > 1) click.stopImmediatePropagation(); }, true);
    const form = dialog.querySelector("form");
    const errorBox = form.querySelector("#editorError");
    // An error is said where the user looks, also when the form is longer than the screen.
    new MutationObserver(() => { if (errorBox.textContent) errorBox.scrollIntoView({ block: "center" }); }).observe(errorBox, { childList: true });
    rememberWhole(form);
    let known = creating ? null : readParts(form); // what the server has: what differs from it is kept
    let was = known; // the same, or what it had before a change made on both sides: what the user is told
    let version = event?.version; // the one that `known` was read in
    const taken = new Set(); // the parts that took a value from elsewhere
    let warned = ""; // the changes made on both sides, whole: the panel cuts a long text
    let unread = false; // they were not on screen yet: "Enregistrer" shows them first
    const onScreen = new IntersectionObserver((entries) => { if (entries.at(-1).isIntersecting) unread = false; }, { threshold: 0.5 });
    // The server has `now`. The parts in `mine` keep what is typed, the others take the new value; the panel says both. Returns the parts written.
    const merge = (now, typed, mine) => {
      const theirs = EVENT_PARTS.filter(([part]) => part in now && now[part] !== was[part] && now[part] !== typed[part]);
      const both = theirs.filter(([part]) => mine.includes(part));
      theirs.forEach(([part]) => taken.add(part));
      both.forEach(([part]) => taken.delete(part));
      const words = (part) => {
        if (part === "color") return "";
        if (part === "reminders") return JSON.parse(now.reminders) ? says(JSON.parse(now.reminders), now.when ? now.when.endsWith("true") : Boolean(event.all_day)) : t("réglage commun");
        if (part === "rrule") return EVENT_REPEAT.find(([value]) => value === now.rrule)?.[1] ?? t("Personnalisée");
        if (part !== "when") return now[part].trim().slice(0, 120) || t("vide");
        const [date, hour, last, end, whole] = now.when.split("|");
        const dateOnly = whole === "true";
        return [[date, hour], [last, end]].filter(([day]) => day).map(([day, time]) => formatDate(`${day}T${(!dateOnly && time) || "12:00"}`, { weekday: "long", dateOnly })).join(" – ");
      };
      const listed = (parts) => parts.map(([part, label]) => { const text = words(part); return text ? t("{0} « {1} »", [label, esc(text)]) : label; }).join(", ");
      const warning = both.length ? t("Changé ailleurs entre-temps : {0}. « Enregistrer » y remet ta version.", [listed(both)]) : "";
      const text = [kept ? t("Tes changements non enregistrés sont de retour.") : "", warning,
        taken.size ? t("Repris d’ailleurs : {0}.", [listed(EVENT_PARTS.filter(([part]) => taken.has(part)))]) : ""].filter(Boolean).join(" ");
      form.querySelector("#eventKept")?.remove();
      onScreen.disconnect();
      if (text) {
        form.querySelector(".sheet-body").insertAdjacentHTML("afterbegin", `<p class="repeat-partial is-note" id="eventKept" role="status" tabindex="-1">${icons.alert}<span>${text}</span></p>`);
        onScreen.observe(form.querySelector("#eventKept"));
      }
      const change = both.length ? JSON.stringify(both.map(([part]) => [part, now[part]])) : "";
      unread = Boolean(change) && (unread || change !== warned);
      warned = change;
      was = { ...now, ...Object.fromEntries(both.map(([part]) => [part, was[part]])) };
      known = now;
      const shown = readParts(form);
      const written = Object.keys(now).filter((part) => shown[part] !== (mine.includes(part) ? typed : now)[part]);
      written.forEach((part) => writePart(form, part, (mine.includes(part) ? typed : now)[part]));
      return written;
    };
    if (kept) {
      was = kept.was;
      merge(known, kept.typed, kept.mine);
      form.dataset.dirty = "1";
      keptPanels.delete(kept);
    }
    bindReminders(form);
    if (editable) bindCategoryChips(form);
    const noteTab = bindEventNote(form);
    const span = editable ? bindEventSpan(form, sharedWords) : null;
    if (kept && editable) form.elements.all_day.dispatchEvent(new Event("change")); // the reminders of a whole day have other words
    const links = event ? void bindEventLinks(dialog, event) : seed.decide_event ? { notes: [], docs: [] } : bindNewLinks(dialog);
    const said = () => reader.said();
    const task = creating ? bindTaskFields(form, seed, said) : null;
    const timed = creating ? bindEventTitle(form, span, said) : null;
    // A range of hours is an event, until the type (also the one already shown) or another field is picked by hand. A task made from an event has its day already.
    const opened = kind;
    let settled = !switchable || Boolean(seed.due_at);
    const settle = (picked) => { if (picked.target !== form.elements.title && (picked.type !== "click" || picked.target.closest('[name="kind"], [data-due-target] button, [data-duration]'))) settled = true; };
    if (switchable) for (const type of ["input", "change", "click"]) form.addEventListener(type, settle);
    const reader = creating ? titleReader(form.elements.title, () => {
      if (!settled) kind = said().kind === "event" ? "event" : opened;
      showKind();
    }) : null;
    // Enter in the title saves. While an input method composes, Enter belongs to it; held down since the quick line, it is not a second one.
    if (creating) form.addEventListener("keydown", (key) => {
      if (key.key !== "Enter" || key.target !== form.elements.title || key.ctrlKey || key.metaKey) return;
      key.stopPropagation();
      if (key.isComposing || key.keyCode === 229) return;
      key.preventDefault();
      if (!key.repeat) form.requestSubmit();
    }, true);
    form.addEventListener("input", () => { form.dataset.dirty = "1"; });
    form.addEventListener("keydown", (key) => {
      if (key.key === "Enter" && (key.ctrlKey || key.metaKey)) { key.preventDefault(); form.requestSubmit(); }
      const other = switchable && key.altKey && { Digit1: "event", Digit2: "task" }[key.code];
      if (other) { key.preventDefault(); form.querySelector(`[name="kind"][value="${other}"]`).click(); }
    });
    // Both types stay in the form: what one of them hides keeps its value until the panel closes.
    const showKind = () => {
      dialog.dataset.kind = kind;
      form.querySelectorAll('[name="kind"]').forEach((radio) => { radio.checked = radio.value === kind; });
      form.querySelectorAll("[data-only]").forEach((part) => { part.hidden = part.dataset.only !== kind; });
      form.elements.title.placeholder = kind === "task" ? t("Ex. rapport lundi 14h !2 #stage") : t("Ex. Révision avec Léa");
      form.querySelector("[data-submit-label]").textContent = kind === "task" ? t("Ajouter la tâche") : t("Ajouter l’événement");
      task.update();
      timed.update();
    };
    if (creating) { showKind(); reader.ready().catch(() => {}); }
    form.querySelectorAll('[name="kind"]').forEach((radio) => radio.addEventListener("change", () => {
      errorBox.textContent = "";
      // Only what was picked by hand crosses over: each type reads the rest in the title.
      if (radio.value === "task") { if (span.byHand()) task.setDue(span.get()); } else if (task.byHand() && form.elements.due_date.value) span.set(form.elements.due_date.value, form.elements.due_time.value);
      kind = radio.value;
      showKind();
    }));
    // `sent`: what was saved of an event; the words typed since then are kept.
    const saved = (message, sent) => {
      if (sent) { known = { ...known, ...sent }; was = { ...was, ...sent }; } else delete form.dataset.dirty;
      dialog.close();
      // The quick line is emptied only while it still says what this panel was opened with.
      if (document.getElementById("quickLineText")?.value.trim() === seed.title) seed.saved?.();
      toast(message);
      refresh({ quiet: true });
    };
    const offerEmpty = (asked) => {
      form.querySelector("[data-empty]").hidden = false;
      form.querySelector("[data-empty]").onclick = () => {
        delete form.dataset.dirty;
        dropped = true;
        dialog.close();
        openEditor({ ...asked, fresh: true });
      };
    };
    if (kept) offerEmpty({ id });
    let busy = false;
    let asked = 0;
    // Takes the event as the server has it now.
    const freshen = async () => {
      const turn = ++asked;
      const fresh = await optionalApi(`/api/events/${Number(id)}`);
      if (turn !== asked || !fresh?.version || fresh.version === version) return;
      version = fresh.version;
      const typed = readParts(form);
      const mine = Object.keys(typed).filter((part) => typed[part] !== known[part] || (part === "when" && halfTyped(form)));
      const written = merge(partsOf(fresh, form), typed, mine);
      if (warned) offerEmpty({ id });
      // What each field paints beside itself.
      if (written.includes("when")) span.taken();
      for (const part of ["title", "category"]) if (written.includes(part)) form.elements[part].dispatchEvent(new Event("input"));
      if (written.includes("reminders")) form.querySelector("[data-reminders]").dispatchEvent(new Event("reminders-repaint"));
      if (written.includes("note")) noteTab(form.querySelector('[data-note-tab][aria-selected="true"]').dataset.noteTab);
    };
    // Not during a save: its own change comes back too.
    if (id) freshenEvent = () => { if (dialog.open && !busy) freshen().catch(() => {}); };
    const reopen = (asked) => {
      Object.assign(seed, asked.seed);
      offerEmpty(asked);
      document.body.append(dialog);
      removeDialogOnClose(dialog);
      dialog.showModal();
      dialog.dispatchEvent(new Event("editor-shown"));
      if (asked.at) { // the hour just picked wins over the one read or chosen before
        settled = true;
        kind = "event";
        showKind();
        span.set(asked.at.date, asked.at.time || span.get().time);
      }
      const title = form.elements.title;
      title.dispatchEvent(new Event("input", { bubbles: true })); // read again: "demain" may be another day by now
      title.focus();
      title.setSelectionRange(title.value.length, title.value.length);
    };
    if (seed.typed) form.dataset.dirty = "1";
    let dropped = false; // by "Abandonner mes changements" or the deletion
    let left = false; // closed since the last "Ajouter"
    const panel = { from, tied, reopen };
    const keep = () => {
      keptPanels.delete(panel);
      const typed = creating ? null : readParts(form);
      const mine = typed && Object.keys(typed).filter((part) => typed[part] !== known[part]);
      Object.assign(panel, { typed, mine, was });
      const written = typed ? mine.length > 0 : ["title", "description", "location", "url", "category", "note"].some((name) => form.elements[name].value.trim());
      // On its way to the server, it is not offered again: the answer would close it on newer words.
      if (!busy && form.dataset.dirty && written) keptPanels.add(panel);
    };
    dialog.addEventListener("close", () => {
      left = true;
      if (form.contains(document.activeElement)) document.activeElement.blur(); // Firefox may still be in the field, and tells half a value only after it
      keep();
      if (!creating && !dropped && halfTyped(form) && !toastState?.action) toast(t("Date ou heure incomplète : elle n’est pas enregistrée.")); // never in the place of an "Annuler"
    });
    const answered = () => {
      busy = false;
      if (dialog.open) return;
      keep();
      if (errorBox.textContent) toast(errorBox.textContent); // refused after the panel was closed
    };
    const showWarning = () => { const box = form.querySelector("#eventKept"); box.scrollIntoView({ block: "center" }); box.focus({ preventScroll: true }); };
    // `body`: a function, read again for each try.
    const send = async (path, method, body, message, sent) => {
      if (busy) return;
      busy = true;
      errorBox.textContent = "";
      const attempt = () => {
        const read = version;
        return api(path, { method, body: JSON.stringify(body()) }).catch(async (failure) => {
          if (failure.status !== 409) throw failure;
          // Changed elsewhere since it was read: saved over the new version, unless the panel has something to say first.
          // The news may have come during the request: `version` is then newer already.
          await freshen();
          if (version === read || unread) throw failure;
          return attempt();
        });
      };
      try {
        await attempt();
        saved(message, sent);
      } catch (failure) {
        if (failure.status === 409 && unread && dialog.open) showWarning();
        else errorBox.textContent = failure.message;
      } finally {
        answered();
      }
    };
    form.querySelector("[data-event-task]")?.addEventListener("click", () => { dialog.close(); createTaskFromEvent(event.id); });
    form.querySelector("[data-event-hide]")?.addEventListener("click", () =>
      send(`/api/events/${event.id}`, "PATCH", () => ({ hidden: !event.hidden }), event.hidden ? t("Événement de nouveau visible.") : t("Événement masqué. Tu peux le réafficher depuis l’agenda."), {}));
    form.querySelector("[data-event-delete]")?.addEventListener("click", async () => {
      // Reversible: the event goes to the Corbeille, and "Annuler" in the toast restores it.
      try {
        await api(`/api/events/${event.id}`, { method: "DELETE" });
        delete form.dataset.dirty;
        dropped = true;
        dialog.close();
        toast(t("Mis à la corbeille."), { label: t("Annuler|undo"), run: () => restoreTrashItem("event", event.id) });
        refresh({ quiet: true });
        loadTrashCount();
      } catch (failure) {
        errorBox.textContent = failure.message;
      }
    });
    let waiting = false;
    form.addEventListener("submit", async (submitEvent) => {
      submitEvent.preventDefault();
      const field = document.activeElement;
      if (field.matches(DAY_OR_HOUR)) { field.blur(); field.focus(); } // Firefox tells a value that is half typed only when the field is left
      errorBox.textContent = "";
      if (unread) return showWarning();
      if (halfTyped(form)) { errorBox.textContent = t("Date ou heure incomplète : elle n’est pas enregistrée."); return; }
      if (creating) {
        // Never saved half read: the answer about the words of now comes first.
        if (waiting) return;
        waiting = true;
        left = false;
        errorBox.textContent = "";
        try { await reader.ready(); } catch (failure) { errorBox.textContent = failure.message; return; } finally { waiting = false; }
        if (left || !dialog.open) return; // closed in the meantime, even if opened again
      }
      const text = (name) => String(form.elements[name]?.value || "").trim() || null;
      if (kind === "task") {
        const body = task.body(links);
        if (!body.title) { errorBox.textContent = t("Écris le nom de la tâche (la date seule ne suffit pas)."); return; }
        const day = body.due_date ? formatDate(`${body.due_date}T12:00`, { weekday: "long", dateOnly: true }) : body.due_at ? formatDate(body.due_at, { weekday: "long" }) : "";
        const message = day ? t("Tâche ajoutée : {0}.", [day]) : t("Tâche ajoutée.");
        if (!seed.decide_event) return send("/api/tasks", "POST", () => body, message);
        if (busy) return;
        busy = true;
        return decideWithTask(seed.decide_event, body, errorBox, () => saved(message)).finally(answered);
      }
      const own = {
        note: text("note"),
        reminders: JSON.parse(form.elements.reminders.value),
        color: String(new FormData(form).get("color") || "") || null,
      };
      // Of an event that exists, only the parts that were changed here.
      const patch = (body, when = {}) => {
        const typed = readParts(form);
        const mine = Object.keys(typed).filter((part) => typed[part] !== known[part]);
        const changes = Object.assign({}, ...mine.map((part) => (part === "when" ? when : { [part]: body[part] })));
        return send(`/api/events/${event.id}`, "PATCH", () => ({ ...changes, base_version: version }), t("Événement enregistré."), Object.fromEntries(mine.map((part) => [part, typed[part]])));
      };
      if (!editable) return patch(own);
      const title = creating ? (timed.update(), timed.title()) : text("title");
      if (!title) { errorBox.textContent = t("Donne un titre à l’événement."); return; }
      if (text("url") && !webLink(text("url"))) { errorBox.textContent = t("Le lien doit commencer par https:// ou http://."); return; }
      const when = span.body();
      if (when.error) { errorBox.textContent = when.error; return; }
      const body = { ...own, title, location: text("location"), url: text("url"), category: text("category"), description: text("description"), rrule: String(form.elements.rrule.value || "") || null };
      if (creating) return send("/api/events", "POST", () => ({ ...body, ...when, note_ids: links.notes.map((note) => note.id), document_ids: links.docs.map((doc) => doc.id) }), t("Événement ajouté."));
      patch(body, when);
    });
    dialog.showModal();
    dialog.dispatchEvent(new Event("editor-shown"));
    noteTab(form.elements.note.value.trim() ? "preview" : "write");
    if (kept && editable) form.elements.title.setAttribute("aria-describedby", "eventKept");
    // The warning is above the note: the focus on the note would scroll it out of view on a phone.
    (editable ? form.elements.title : form.querySelector(".repeat-partial") || form.querySelector('[data-note-tab][aria-selected="true"]')).focus();
  }

  // The known categories, one tap each; the field stays free. A second tap empties it.
  function bindCategoryChips(form) {
    const field = form.elements.category;
    const chips = [...form.querySelectorAll("[data-category]")];
    const paint = () => chips.forEach((chip) => chip.setAttribute("aria-pressed", String(chip.dataset.category === field.value.trim())));
    chips.forEach((chip) => chip.addEventListener("click", () => {
      field.value = chip.dataset.category === field.value.trim() ? "" : chip.dataset.category;
      field.dispatchEvent(new Event("input", { bubbles: true }));
    }));
    field.addEventListener("input", paint);
    paint();
  }

  // Start and end of an event. The last day follows the first one, and the next one when the end is an earlier hour,
  // until the user picks a last day: then only a move of the first day moves it.
  function bindEventSpan(form, sharedWords) {
    const { date, start, end, end_date: last, all_day: allDay } = form.elements;
    const box = form.querySelector("[data-reminders]");
    const noon = (value) => new Date(`${value}T12:00:00`);
    const shift = (value, days) => isoDate(addDays(noon(value), days));
    const gap = () => Math.round((noon(last.value) - noon(date.value)) / 86400000);
    const overnight = () => (!allDay.checked && end.value && end.value < (start.value || "09:00") ? 1 : 0);
    let follows = !last.value || gap() === overnight();
    let first = date.value;
    const initial = { date: date.value, start: start.value };
    const picked = new Set(); // by hand: "day", "start", "end", "whole"
    let length = null; // minutes, once a duration is picked
    // Being typed, or left half typed. Firefox tells half a value only when the field is left: until then it is just empty.
    const unsure = (field) => isHalf(field) || (!field.value && document.activeElement === field);
    const paint = () => {
      const waits = unsure(date) || document.activeElement === last || (!allDay.checked && (unsure(start) || unsure(end)));
      if (date.value && follows && !waits) last.value = shift(date.value, overnight());
      if (!isHalf(date) && last.min !== date.value) last.min = date.value; // written again, even the same, it empties a half-typed field in Chromium
      [date, start, last, end].forEach(keepWhole); // also what this script has written
      for (const field of [start, end]) field.closest(".form-field").hidden = allDay.checked;
      form.querySelector("[data-hours]").hidden = allDay.checked;
      const days = date.value && last.value && !isHalf(date) && !isHalf(last) ? gap() : 0;
      const text = days > 0 && !allDay.checked ? days === 1 ? t("Finit le lendemain, {0}.", [formatDay(noon(last.value))]) : t("Finit le {0}.", [formatDay(noon(last.value))]) : days > 0 ? `${plural(days + 1, "jour")}.` : "";
      const hint = form.querySelector("#eventEndDay");
      if (hint.textContent !== text) hint.textContent = text;
    };
    const moved = () => {
      if (date.value && !isHalf(date)) {
        const from = isHalf(last) ? last.dataset.whole : last.value;
        if (!follows && first && from) last.value = shift(from, Math.round((noon(date.value) - noon(first)) / 86400000));
        first = date.value;
      }
      paint();
    };
    date.addEventListener("input", () => { picked.add("day"); moved(); });
    last.addEventListener("input", () => { picked.add("end"); if (last.value) follows = false; paint(); });
    // Left empty, the last day follows the first one again.
    last.addEventListener("focusout", () => { if (!last.value && !isHalf(last)) follows = true; setTimeout(paint, 0); });
    for (const field of [start, end]) field.addEventListener("focusout", () => setTimeout(paint, 0)); // once it is no longer the active one
    start.addEventListener("input", () => { picked.add("start"); paint(); });
    end.addEventListener("input", () => { picked.add("end"); paint(); });
    const wholeChanged = () => {
      box.toggleAttribute("data-all-day", allDay.checked);
      box.dataset.shared = sharedWords(allDay.checked);
      box.dispatchEvent(new Event("reminders-repaint"));
      paint();
    };
    const setWhole = (whole) => { if (allDay.checked !== whole) { allDay.checked = whole; wholeChanged(); } };
    allDay.addEventListener("change", () => { picked.add("whole"); wholeChanged(); });
    form.querySelectorAll('[data-due-target="event"] button').forEach((button) => button.addEventListener("click", () => {
      date.value = button.dataset.date;
      picked.add("day");
      form.dataset.dirty = "1";
      moved();
    }));
    const lasting = (minutes) => {
      start.value ||= "09:00";
      const [hours, rest] = start.value.split(":").map(Number);
      const until = (hours * 60 + rest + minutes) % DAY_MINUTES;
      end.value = `${String(Math.floor(until / 60)).padStart(2, "0")}:${String(until % 60).padStart(2, "0")}`;
      follows = true;
    };
    form.querySelectorAll("[data-duration]").forEach((button) => button.addEventListener("click", () => {
      length = Number(button.dataset.duration);
      picked.delete("end");
      lasting(length);
      form.dataset.dirty = "1";
      paint();
    }));
    paint();
    return {
      // The fields were written with the days and hours of a change made elsewhere.
      taken: () => { follows = !last.value || gap() === overnight(); first = date.value; wholeChanged(); },
      byHand: () => ["day", "start", "whole"].some((name) => picked.has(name)),
      get: () => ({ date: date.value, time: allDay.checked ? "" : start.value, end: allDay.checked || last.value !== date.value ? "" : end.value }),
      // From the task: a date without an hour is a whole day. The same start keeps the end chosen before.
      set: (day, time) => {
        for (const name of ["day", "whole", ...(time ? ["start"] : [])]) picked.add(name);
        date.value = day;
        if (time && start.value !== time) { start.value = time; lasting(length || 60); }
        setWhole(!time);
        moved();
      },
      // What the title says, for all that was not picked by hand; back to the first values once the title says nothing.
      read: (said) => {
        const time = said.time || "";
        // An hour alone keeps the day shown in the calendar; today, a past hour is tomorrow's, as for a task.
        if (!picked.has("day")) date.value = said.date && (said.day_named || initial.date === isoDate(new Date())) ? said.date : initial.date;
        if (!picked.size && !length) setWhole(Boolean(said.date) && !time);
        else if (!picked.has("whole") && time) setWhole(false);
        if (!picked.has("start")) start.value = time || initial.start;
        if (!picked.has("end")) {
          const until = said.end_time || said.rejected_end;
          if (until && start.value === time && !length) { end.value = until; follows = true; }
          else if (!picked.has("start")) lasting(length || 60);
        }
        moved();
      },
      body: () => {
        if (!date.value) return { error: t("Choisis une date.") };
        if (last.value && last.value < date.value) return { error: t("Le dernier jour doit être après le premier.") };
        if (allDay.checked) return { all_day: true, start_at: date.value, end_at: last.value && last.value !== date.value ? last.value : null };
        if (!end.value && last.value && last.value !== date.value) return { error: t("Choisis l’heure de fin.") };
        const from = combineDue(date.value, start.value || "09:00");
        const to = end.value ? combineDue(last.value || shift(date.value, overnight()), end.value) : null;
        if (to && new Date(to) <= new Date(from)) return { error: t("La fin doit être après le début.") };
        return { all_day: false, start_at: from, end_at: to };
      },
    };
  }

  // The task side of the panel: the title is read as a sentence, and what the user picks by hand wins over it.
  function bindTaskFields(form, seed, said) {
    const { due_date: date, due_time: time, category } = form.elements;
    const touched = new Set(seed.due_at ? ["day", "time"] : []);
    const preview = form.querySelector("#quickPreview");
    const level = () => Number(form.querySelector('[name="priority"]:checked')?.value || 0);
    // An hour without a day is not saved.
    const title = (parsed) => taskTitle(parsed, { day: date.value !== (parsed.date || ""), time: (date.value && time.value) !== (parsed.time || ""), level: level() !== (parsed.priority ?? 0) });
    const update = () => {
      const parsed = said();
      if (form.closest("dialog").dataset.kind !== "task") return parsed;
      if (!touched.has("day")) date.value = parsed.date || "";
      if (!touched.has("time")) time.value = parsed.time || "";
      if (!touched.has("priority")) form.querySelector(`[name="priority"][value="${parsed.priority ?? 0}"]`).checked = true;
      if (parsed.failed) showUnread(preview, parsed.failed);
      else preview.innerHTML = `${parsed.text.trim() ? quickPreview({ ...parsed, title: title(parsed), date: date.value, time: time.value, priority: level() || null }, null) : ""}${parsed.impossible && !touched.has("day") ? `<span class="form-error">${t("« {0} » n’existe pas. La tâche sera ajoutée sans date.", [esc(parsed.impossible)])}</span>` : ""}`;
      return parsed;
    };
    for (const [name, field] of [["day", date], ["time", time]]) field.addEventListener("input", () => { touched.add(name); update(); });
    form.querySelectorAll('[name="priority"]').forEach((radio) => radio.addEventListener("change", () => { touched.add("priority"); update(); }));
    form.querySelectorAll('[data-due-target="composer"] button').forEach((button) => button.addEventListener("click", () => {
      touched.add("day");
      form.dataset.dirty = "1";
      date.value = button.dataset.date;
      if (!button.dataset.date) { touched.add("time"); time.value = ""; }
      update();
    }));
    return {
      update,
      byHand: () => touched.has("day") || touched.has("time"),
      setDue: (when) => { touched.add("day").add("time"); date.value = when.date; time.value = when.time; },
      body: ({ notes, docs }) => {
        const parsed = update();
        // A task has no list of links: they are written as [[links]] at the end of its description.
        const names = [...notes, ...docs].map((entry) => `[[${entry.title}]]`).join("\n");
        const description = [form.elements.description.value.trim(), names].filter(Boolean).join("\n\n");
        return {
          title: title(parsed),
          ...duePatch(date.value, time.value),
          category: category.value.trim() || null,
          priority: level(),
          ...(description ? { description } : {}),
          ...(parsed.tags.length ? { tags: parsed.tags } : {}),
          ...(parsed.recurrence ? { recurrence: parsed.recurrence } : {}),
          ...(seed.item_id ? { item_id: Number(seed.item_id) } : {}),
        };
      },
    };
  }

  // The event side of the same title: day, hours and repeat; an event has no level and no tag, so those words stay in it. What the user picks by hand wins over it.
  function bindEventTitle(form, span, reading) {
    const preview = form.querySelector("#quickPreview");
    const other = form.querySelector("[data-other-repeat]");
    const repeats = [...form.querySelectorAll('[name="rrule"]')];
    let repeatPicked = false;
    let said = null;
    const shown = () => form.closest("dialog").dataset.kind === "event";
    // The rule that the title says, null when the first day saved is not one of its days: then nothing repeats by itself.
    const ruleRead = () => (said.recurrence ? eventRule(said.recurrence, new Date(`${span.get().date}T12:00`)) : null);
    const repeatSaved = () => form.elements.rrule.value === ruleRead();
    const title = () => {
      const { date, time } = span.get();
      return wordsLeft(said, { tag: true, level: true, day: date !== said.date, time: time !== said.time, end: form.elements.end.value !== (said.end_time || said.rejected_end), repeat: !repeatSaved() });
    };
    const paint = () => {
      if (!said || !shown()) return;
      if (said.failed) return showUnread(preview, said.failed);
      if (!repeatPicked) {
        const rule = ruleRead() || "";
        const known = repeats.find((radio) => radio.value === rule && !other.contains(radio));
        other.hidden = Boolean(known);
        if (!known) other.control.value = rule;
        (known || other.control).checked = true;
      }
      const { date, time, end } = span.get();
      const chips = quickPreview({ ...said, title: title(), priority: null, tags: [], date, time, until: end && timeLabel(`${date}T${end}`), recurrence: repeatSaved() ? said.recurrence : null }, null);
      preview.innerHTML = `${said.text.trim() ? chips : ""}${said.impossible ? `<span class="form-error">${t("« {0} » n’existe pas. Choisis la date plus bas.", [esc(said.impossible)])}</span>` : ""}`;
    };
    const update = () => {
      said = reading();
      if (!shown()) return said;
      span.read(said);
      paint();
      return said;
    };
    // On click, which comes before "change" and also with the arrow keys: the paint of that click must not undo the pick.
    repeats.forEach((radio) => radio.addEventListener("click", () => { repeatPicked = true; }));
    for (const type of ["input", "change", "click"]) form.addEventListener(type, paint); // after a pick by hand
    return { update, title };
  }

  // The rule of a repeat read in the title, null when it does not fall on the first day. One weekday is that of the first day: "FREQ=WEEKLY".
  function eventRule({ freq, interval, weekdays = [], month_day }, first) {
    if ((weekdays.length && !weekdays.includes(first.getDay() || 7)) || (month_day && month_day !== first.getDate())) return null;
    const days = weekdays.length === 1 ? [] : weekdays;
    return [`FREQ=${freq.toUpperCase()}`, interval > 1 ? `INTERVAL=${interval}` : "", days.length ? `BYDAY=${days.map((day) => ["MO", "TU", "WE", "TH", "FR", "SA", "SU"][day - 1]).join()}` : ""].filter(Boolean).join(";");
  }

  // Through the event's decide route (creates the linked task), then the other fields of the panel.
  async function decideWithTask(eventId, body, errorBox, done) {
    errorBox.textContent = "";
    try {
      const { title, due_at, due_date, ...extra } = body;
      const at = due_at || (due_date ? combineDue(due_date, "09:00") : null);
      const decided = await api(`/api/events/${Number(eventId)}/decide`, { method: "POST", body: JSON.stringify({ action: "task", title, ...(at ? { due_at: at } : {}) }) });
      if (decided?.task?.id && (extra.category || extra.priority || extra.tags || extra.description || extra.recurrence)) await api(`/api/tasks/${decided.task.id}`, { method: "PATCH", body: JSON.stringify(extra) });
      done();
    } catch (failure) {
      errorBox.textContent = failure.message;
    }
  }

  // Notes and documents picked while creating: nothing is linked before the panel is saved.
  // A search field and its list: arrows move, Enter or a tap picks, Escape closes the list only.
  function bindNewLinks(dialog) {
    const box = dialog.querySelector("[data-links]");
    const picked = { notes: [], docs: [] };
    let all = [];
    let shown = [];
    let active = 0;
    box.innerHTML = `<h3>${t("Notes et documents liés")}</h3><div class="link-chips"></div>
      <div class="pick-search">
        <input type="search" role="combobox" aria-expanded="false" aria-controls="linkOptions" aria-autocomplete="list" autocomplete="off" placeholder="${t("Chercher une note ou un document…")}" aria-label="${t("Lier une note ou un document")}">
        <div class="pick-list" id="linkOptions" role="listbox" aria-label="${t("Notes et documents")}" hidden></div>
      </div>`;
    const search = box.querySelector("input");
    const list = box.querySelector(".pick-list");
    const plain = (text) => text.normalize("NFD").replace(/\p{M}/gu, "").toLowerCase();
    const close = () => { list.hidden = true; search.setAttribute("aria-expanded", "false"); search.removeAttribute("aria-activedescendant"); };
    const mark = () => {
      list.querySelectorAll("[role=option]").forEach((option, index) => option.setAttribute("aria-selected", String(index === active)));
      const current = list.querySelector('[aria-selected="true"]');
      current?.scrollIntoView({ block: "nearest" });
      if (current) search.setAttribute("aria-activedescendant", current.id); else search.removeAttribute("aria-activedescendant");
    };
    const open = () => {
      const free = all.filter((entry) => !picked[entry.type].includes(entry) && plain(`${entry.title} ${entry.label}`).includes(plain(search.value.trim())));
      shown = free.slice(0, 50);
      active = 0;
      list.innerHTML = shown.map((entry, index) => `<div role="option" id="linkOption${index}" data-index="${index}">${icons[entry.type === "notes" ? "notes" : "documents"]}<span title="${esc(entry.title)}">${esc(entry.label)}</span><small>${entry.kind}</small></div>`).join("")
        + (free.length > shown.length ? `<p class="field-hint">${t("Écris quelques lettres pour voir les autres.")}</p>` : shown.length ? "" : `<p class="field-hint">${t("Aucun résultat.")}</p>`);
      list.hidden = false;
      search.setAttribute("aria-expanded", "true");
      mark();
    };
    const paint = () => {
      box.querySelector(".link-chips").innerHTML = Object.values(picked).flat().map((entry) => `<span class="link-chip">${icons[entry.type === "notes" ? "notes" : "documents"]}<span title="${esc(entry.title)}">${esc(entry.label)}</span><button type="button" data-unpick="${entry.type}:${entry.id}" aria-label="${t("Retirer « {0} »", [esc(entry.label)])}">${icons.close}</button></span>`).join("");
    };
    const pick = (entry) => {
      if (!entry) return;
      picked[entry.type].push(entry);
      search.value = "";
      search.dispatchEvent(new Event("change", { bubbles: true }));
      dialog.querySelector("form").dataset.dirty = "1";
      paint();
      close();
    };
    search.addEventListener("input", (event) => { event.stopPropagation(); open(); });
    search.addEventListener("click", open);
    search.addEventListener("blur", close);
    search.addEventListener("keydown", (event) => {
      if (event.ctrlKey || event.metaKey || event.altKey) return;
      if (event.key === "ArrowDown" || event.key === "ArrowUp") {
        event.preventDefault();
        if (list.hidden) return open();
        active = (active + (event.key === "ArrowDown" ? 1 : -1) + shown.length) % (shown.length || 1);
        mark();
      } else if (event.key === "Enter") {
        event.preventDefault();
        if (list.hidden) open(); else pick(shown[active]);
      } else if (event.key === "Escape" && !list.hidden) {
        event.preventDefault();
        event.stopPropagation();
        close();
      }
    });
    list.addEventListener("pointerdown", (event) => { if (event.pointerType === "mouse") event.preventDefault(); }); // keeps the focus in the field
    list.addEventListener("mousedown", (event) => event.preventDefault());
    list.addEventListener("click", (event) => { const option = event.target.closest("[data-index]"); if (option) pick(shown[Number(option.dataset.index)]); });
    box.addEventListener("click", (event) => {
      const button = event.target.closest("[data-unpick]");
      if (!button) return;
      const [type, id] = button.dataset.unpick.split(":");
      picked[type] = picked[type].filter((entry) => entry.id !== Number(id));
      paint();
      search.focus();
    });
    Promise.all([api("/api/notes?sort=updated"), api("/api/documents")]).then(([notes, docs]) => {
      // `title` stays exact: a task writes it as a [[link]]. `label` is what the panel shows.
      const named = (type, entries, clean, kind) => entries.map((entry) => ({ type, id: Number(entry.id), title: entry.title || t("Sans titre"), label: clean(entry.title), kind: kind(entry) }));
      all = [...named("notes", (notes.notes || []).filter((note) => !note.event_id), noteTitle, () => t("Note")), ...named("docs", docs, (title) => docTitle(title) || t("Sans titre"), docKindLabel)];
      if (!all.length) box.textContent = "";
      else if (!list.hidden) open();
    }).catch(() => { box.textContent = t("Les notes et documents n’ont pas pu être chargés."); });
    return picked;
  }

  // Note of an event: rendered (Lire) or raw (Modifier). Returns the tab switcher.
  function bindEventNote(form) {
    const area = form.elements.note;
    const preview = form.querySelector("[data-note-preview]");
    return bindNoteTabs(form, async (tab) => {
      area.parentElement.hidden = tab !== "write";
      preview.hidden = tab !== "preview";
      if (tab !== "preview") return;
      const source = area.value;
      if (!source.trim()) return void (preview.innerHTML = `<p class="panel-description">${t("Pas encore de note.")}</p>`);
      preview.textContent = source;
      try {
        const { html } = await api("/api/notes/render", { method: "POST", body: JSON.stringify({ body_md: source }) });
        if (area.value === source) preview.innerHTML = html;
      } catch { /* the plain text stays */ }
    });
  }

  // Linked notes and documents of one event, with attach, detach and "new linked note".
  // Only this section is repainted, so unsent edits in the rest of the form are kept.
  async function bindEventLinks(dialog, event) {
    const box = dialog.querySelector("[data-links]");
    const id = Number(event.id);
    let docs = [];
    const paint = (detail) => {
      // An older server has no links: the section stays empty.
      if (!detail?.linked_notes || !box.isConnected) return;
      const linked = detail.linked_documents || [];
      const free = docs.filter((doc) => !linked.some((other) => other.id === doc.id));
      box.innerHTML = `<h3 class="panel-title">${t("Documents &amp; Notes liés")}</h3>
        <div class="link-chips">${detail.linked_notes.map((note) => linkChip("note", note.id, noteTitle(note.title))).join("")}${linked.map((doc) => {
          const file = doc.filename || doc.title;
          const name = docTitle(file);
          return `<span class="link-chip">${icons.documents}<span role="link" tabindex="0" data-chip="doc:${Number(doc.id)}" title="${esc(file)}">${esc(name)}</span><button type="button" data-detach="${Number(doc.id)}" aria-label="${t("Détacher « {0} »", [esc(name)])}" title="${t("Détacher")}">${icons.close}</button></span>`;
        }).join("")}${detail.linked_notes.length || linked.length ? "" : `<span class="panel-description">${t("Rien de lié pour l’instant.")}</span>`}</div>
        <div class="settings-actions">
          ${free.length ? `<select data-pick aria-label="${t("Document à lier")}"><option value="">${t("Choisir un document…")}</option>${free.map((doc) => `<option value="${Number(doc.id)}" title="${esc(doc.title)}">${esc(docTitle(doc.title))} · ${docKindLabel(doc)}</option>`).join("")}</select>
          <button type="button" class="btn btn-small" data-attach>${t("Lier un document")}</button>` : ""}
          <button type="button" class="btn btn-small" data-new-note>${icons.add}<span>${t("Créer une note liée")}</span></button>
        </div>`;
    };
    const reload = async () => paint(await api(`/api/events/${id}`));
    box.addEventListener("click", async (click) => {
      const detach = click.target.closest("[data-detach]");
      try {
        if (detach) {
          await api(`/api/events/${id}/documents/${detach.dataset.detach}`, { method: "DELETE" });
          await reload();
        } else if (click.target.closest("[data-attach]")) {
          const picked = Number(box.querySelector("[data-pick]").value);
          if (!picked) return toast(t("Choisis d’abord un document."));
          await api(`/api/events/${id}/documents`, { method: "POST", body: JSON.stringify({ document_id: picked }) });
          await reload();
        } else if (click.target.closest("[data-new-note]")) {
          const note = await api("/api/notes", { method: "POST", body: JSON.stringify({ title: String(event.title || "").slice(0, 160), body_md: "", event_id: id, category: event.category || "" }) });
          dialog.close();
          openKnowledge("note", note.id);
          notesUI.tab = "write"; // read when the view paints
        }
      } catch (failure) {
        toast(failure.message);
      }
    });
    try {
      docs = await api("/api/documents");
      await reload();
    } catch (failure) {
      box.textContent = failure.message;
    }
  }

