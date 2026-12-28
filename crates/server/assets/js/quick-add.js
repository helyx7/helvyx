  // ---------- Quick add: one sentence, French or English, read by the server (quick_add.rs) ----------
  // For comparing text: no accents, no capitals, and the typographic apostrophe is the straight one.
  const fold = (text) => text.normalize("NFD").replace(/[̀-ͯ]/g, "").replace(/[’‘ʼ]/g, "'").toLowerCase();

  const UNREAD = { kind: "task", words: [], date: null, day_named: false, time: null, end_time: null, rejected_end: null, recurrence: null, priority: null, tags: [], impossible: null };

  // The typed words that no field says: those read into nothing, and those of a field that says something else by now (`changed`).
  const wordsLeft = (said, changed) => said.words.filter(([, fields]) => !fields.length || fields.some((name) => changed[name])).map(([word]) => word).join(" ");

  // A range of hours kept as a task: a task has one hour, its title says the other.
  function taskTitle(said, changed) {
    const title = wordsLeft(said, changed);
    const end = said.end_time || said.rejected_end;
    if (!title || !end || changed.time) return title;
    const [hour, minutes] = end.split(":");
    return `${title} ${t("(jusqu’à {0})", [lang() === "en" ? end : `${Number(hour)} h${minutes === "00" ? "" : ` ${minutes}`}`])}`;
  }

  // Drawn once: a screen reader does not hear it again at each key.
  function showUnread(box, message) {
    if (box.querySelector('[role="alert"]')?.textContent !== message) box.innerHTML = `<span class="form-error" role="alert">${esc(message)}</span>`;
  }

  // Asks how the title reads, after a short pause in the typing. `show` runs at each new reading, and when there
  // is none: `failed` then says why, until a reading succeeds.
  // An answer about words that changed since is dropped, so an older one never replaces a newer one.
  function titleReader(field, show) {
    let said = { ...UNREAD, text: "" };
    let asked = null; // the question under way
    let timer = 0;
    const ask = () => {
      clearTimeout(timer);
      const text = field.value;
      if (asked?.text === text) return asked.answer;
      const mine = asked = { text };
      mine.answer = (async () => {
        try {
          const read = text.trim() ? await api("/api/quick-add/preview", { method: "POST", body: JSON.stringify({ text }) }) : UNREAD;
          if (field.value !== text) return;
          said = { ...read, text };
          show();
        } catch (failure) {
          if (field.value !== text) return;
          said = { ...said, failed: failure.message };
          show();
          throw failure;
        } finally {
          if (asked === mine) asked = null;
        }
      })();
      return mine.answer;
    };
    field.addEventListener("input", () => {
      clearTimeout(timer);
      timer = setTimeout(() => ask().catch(() => {}), 150);
    });
    return {
      said: () => said,
      // Once the words of now are read; fails when the server cannot be reached.
      ready: async () => { while (said.text !== field.value) await ask(); },
    };
  }

  // French label for a quick-add repeat, e.g. "tous les lundis"; t() gives the English.
  function repeatLabel(rec) {
    if (rec.month_day) return rec.month_day === 1 ? t("le 1er de chaque mois") : t("le {0} de chaque mois", [rec.month_day]);
    // 4 January 2027 is a Monday, day 1.
    const dayName = (iso) => dateText(new Date(2027, 0, 3 + (iso % 7 || 7)), { weekday: "long" });
    if (rec.freq === "weekly" && rec.weekdays?.length > 1) return t("du {0} au {1}", [dayName(rec.weekdays[0]), dayName(rec.weekdays.at(-1))]);
    if (rec.freq === "weekly" && rec.weekdays?.length === 1) return t("tous les {0}s", [dayName(rec.weekdays[0])]);
    if (rec.interval > 1) return { daily: t("tous les {0} jours", [rec.interval]), weekly: t("toutes les {0} semaines", [rec.interval]), monthly: t("tous les {0} mois", [rec.interval]) }[rec.freq];
    return { daily: t("tous les jours"), weekly: t("chaque semaine"), monthly: t("chaque mois") }[rec.freq];
  }

  function quickPreview(parsed, categoryFromTag) {
    const chips = [];
    chips.push(`<span class="preview-chip is-title"><strong>${parsed.title ? esc(parsed.title) : `<em>${t("Titre à écrire")}</em>`}</strong></span>`);
    if (parsed.date) chips.push(`<span class="preview-chip">${icons.clock}${esc(formatDate(`${parsed.date}T${parsed.time || "12:00"}`, parsed.time ? { weekday: "long" } : { weekday: "long", dateOnly: true }))}${parsed.time ? parsed.until ? ` – ${parsed.until}` : "" : ` · ${t("toute la journée")}`}</span>`);
    if (parsed.recurrence) chips.push(`<span class="preview-chip">${icons.sync}${esc(repeatLabel(parsed.recurrence))}</span>`);
    if (parsed.priority !== null) chips.push(`<span class="preview-chip">${esc(PRIORITY_LABEL[parsed.priority])}</span>`);
    if (categoryFromTag) chips.push(`<span class="preview-chip">${t("Catégorie : {0}", [esc(categoryFromTag)])}</span>`);
    parsed.tags.filter((tag) => tag !== categoryFromTag).forEach((tag) => chips.push(`<span class="preview-chip">#${esc(tag)}</span>`));
    return chips.join("");
  }

  // A new task opens the panel shared with events (event-dialog.js), on its task side.
  function openTaskComposer(seed = {}) {
    return openEditor({ kind: "task", seed });
  }

  // Older links and buttons: editing now lives in the task sheet.
  function openTaskEditor(id) {
    openTaskDetail(Number(id));
  }

  async function createTaskFromEvent(eventId) {
    const event = state.events.find((item) => item.id === eventId);
    if (!event) return toast(t("Événement introuvable. Actualise le calendrier."));
    await openTaskComposer({
      title: event.title,
      due_at: event.start_at,
      item_id: event.item_id,
      category: event.category,
    });
  }

  async function createTaskFromItem(itemId) {
    try {
      const detail = await api(`/api/items/${itemId}`);
      const item = detail.item;
      if (detail.tasks?.length) {
        navigate("tasks");
        return toast(t("Une tâche existe déjà pour cet élément."));
      }
      await openTaskComposer({
        title: item.title,
        due_at: item.due_at || item.start_at || "",
        item_id: item.id,
        category: item.category,
      });
    } catch (failure) {
      toast(failure.message);
    }
  }

