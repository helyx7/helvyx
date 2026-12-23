  // ---------- Quick add: natural French input ----------
  const MONTHS = ["janvier", "fevrier", "mars", "avril", "mai", "juin", "juillet", "aout", "septembre", "octobre", "novembre", "decembre"];
  const WEEKDAYS = ["dimanche", "lundi", "mardi", "mercredi", "jeudi", "vendredi", "samedi"];
  // For comparing text: no accents, no capitals, and the typographic apostrophe is the straight one.
  const fold = (text) => text.normalize("NFD").replace(/[̀-ͯ]/g, "").replace(/[’‘ʼ]/g, "'").toLowerCase();

  // "rapport lundi 14h !2 #stage" -> { title: "rapport", due, priority: 2, tags: ["stage"] }
  function parseQuickTask(input, now = new Date()) {
    let text = ` ${String(input || "").normalize("NFC")} `; // NFC: fold() keeps the length, so its positions fit the text
    const result = { title: "", due: null, hasTime: false, priority: null, tags: [], impossible: null };
    const take = (regex, handler) => {
      text = text.replace(regex, (...match) => { handler(match); return " "; });
    };
    const urge = (level) => { result.priority = Math.max(result.priority ?? 0, level); };
    take(/\s!([1-3])[,;:?.]*(?=\s)/g, (m) => urge({ 1: 3, 2: 2, 3: 1 }[m[1]]));
    // "pas urgent", "non urgent", "pas très urgent", "pas du tout urgent" keep their words. One "!" alone is French punctuation: it stays too.
    take(/(?<!\s(?:(?:pas|non|peu)(?:\s+(?:très|trop|si|vraiment))?|pas\s+du\s+tout)\s*)\s(?:urgent!*|!{2,})[,;:?.]*(?=\s)/gi, () => urge(3));
    take(/\s#([\p{L}\p{N}_-]+)/gu, (m) => { result.tags.push(m[1]); });
    const startOfDay = (offsetDays) => {
      const date = startOfLocalDay(now);
      date.setDate(date.getDate() + offsetDays);
      return date;
    };
    let day = null;
    let hours = null;
    let minutes = 0;
    // The punctuation that ends a word counts as a space: "3 mars, 14h".
    const folded = () => fold(text).replace(/[,;:?.]+(?=\s)/g, (marks) => " ".repeat(marks.length));
    const takeFolded = (regex, handler) => {
      const match = folded().match(regex);
      if (!match || handler(match) === false) return; // false: the words stay
      // "de" or "vers" just before a date or an hour goes with it, as on the server.
      const before = text.slice(0, match.index).replace(/\s(?:de|vers)$/i, "");
      const after = text.slice(match.index + match[0].length).replace(/^[,;:?.]+/, "");
      text = before + " ".repeat(match[0].length) + after;
    };
    // "1er mars", "18/12/2027". Without a year: this year or the next, whichever has that day and is not over.
    const numericDate = /\s(?:le\s+)?(0?[1-9]|[12]\d|3[01])[/.](0?[1-9]|1[0-2])(?:[/.](\d{4}|\d{2}))?(?=\s)/;
    // Two digits are a year only when nothing but times, tags, priority or the end follows (#105).
    const clock = "(?:[01]?\\d|2[0-3])(?:\\s*h(?:\\s*[0-5]\\d)?|:[0-5]\\d)";
    const extras = `(?:\\s+(?:#[\\p{L}\\p{N}_-]+|![1-3]|!+|urgent!*|a|de|vers|[-–]|midi|${clock}(?:[-–]${clock})?))*\\s*$`;
    const writtenDate = new RegExp(`\\s(?:le\\s+)?(\\d{1,2})(?:er|eme|e)?\\s+(${MONTHS.join("|")})(?:\\s+(\\d{4}|\\d{2}(?=${extras})))?(?=\\s)`, "u");
    const dateOf = ([, dayOfMonth, month, year]) => {
      const index = MONTHS.includes(month) ? MONTHS.indexOf(month) : Number(month) - 1;
      const years = year ? [year.length === 2 ? 2000 + Number(year) : Number(year)] : [now.getFullYear(), now.getFullYear() + 1];
      return years.map((value) => new Date(value, index, Number(dayOfMonth)))
        .find((date) => date.getMonth() === index && date.getDate() === Number(dayOfMonth) && (year || date >= startOfLocalDay(now))) || null;
    };
    // A day that does not exist (31 février) never becomes another one: no date at all, and the form says so.
    const impossible = [numericDate, writtenDate].map((regex) => folded().match(regex)).find((match) => match && !dateOf(match));
    if (impossible) {
      result.impossible = text.slice(impossible.index, impossible.index + impossible[0].length).trim().replace(/^le\s+/i, "");
      result.title = text.replace(/\s+/g, " ").trim();
      return result;
    }
    // Répétitions : "tous les lundis", "chaque jour", "toutes les 2 semaines", "le 1er du mois".
    const WEEKDAY_ISO = { lundi: 1, mardi: 2, mercredi: 3, jeudi: 4, vendredi: 5, samedi: 6, dimanche: 7 };
    const every = "(?:tous\\s+les|toutes\\s+les|chaque)";
    let repeatWeekdays = null;
    let repeatMonthDay = null;
    // "N du mois" repeats only after "le", after an hour, or as "1er"; never "du mois dernier", "prochain", "de mars".
    const afterHour = "(?<=(?:[\\s–-](?:[01]?\\d|2[0-3])(?:\\s*h(?:\\s*[0-5]\\d)?|:[0-5]\\d)|\\smidi)\\s+)";
    const otherMonth = `(?!\\s+(?:dernier|prochain|de\\s+(?:${MONTHS.join("|")})|d['’](?:${MONTHS.join("|")}))(?=\\s))`;
    takeFolded(new RegExp(`\\s(?:(?:le\\s+)?(\\d{1,2})(?:er|e|eme)?\\s+de\\s+chaque|(?:le\\s+(\\d{1,2})(?:er|e|eme)?|(1)er|${afterHour}(\\d{1,2})(?:e|eme)?)\\s+du)\\s+mois${otherMonth}(?=\\s)`), (m) => {
      const monthDay = Number(m[1] || m[2] || m[3] || m[4]);
      if (monthDay < 1 || monthDay > 31) return false;
      repeatMonthDay = monthDay;
      result.recurrence = { freq: "monthly", interval: 1, month_day: monthDay };
    });
    takeFolded(new RegExp(`\\s${every}\\s+jours?\\s+(?:de\\s+la\\s+semaine|de\\s+semaine|ouvres?|ouvrables?)(?=\\s)`), () => {
      result.recurrence = { freq: "weekly", interval: 1, weekdays: [1, 2, 3, 4, 5] };
      repeatWeekdays = [1, 2, 3, 4, 5];
    });
    takeFolded(/\sdu\s+lundi\s+au\s+vendredi(?=\s)/, () => {
      result.recurrence = { freq: "weekly", interval: 1, weekdays: [1, 2, 3, 4, 5] };
      repeatWeekdays = [1, 2, 3, 4, 5];
    });
    takeFolded(new RegExp(`\\s${every}\\s+(\\d{1,2})\\s+(jours?|semaines?|mois)(?=\\s)`), (m) => {
      const freq = m[2].startsWith("jour") ? "daily" : m[2].startsWith("semaine") ? "weekly" : "monthly";
      result.recurrence = { freq, interval: Math.max(1, Number(m[1])) };
    });
    takeFolded(new RegExp(`\\s${every}\\s+(${Object.keys(WEEKDAY_ISO).join("|")})s?(?=\\s)`), (m) => {
      const iso = WEEKDAY_ISO[m[1]];
      result.recurrence = { freq: "weekly", interval: 1, weekdays: [iso] };
      repeatWeekdays = [iso];
    });
    takeFolded(new RegExp(`\\s${every}\\s+jours?(?=\\s)`), () => { result.recurrence = { freq: "daily", interval: 1 }; });
    takeFolded(new RegExp(`\\s${every}\\s+semaines?(?=\\s)`), () => { result.recurrence = { freq: "weekly", interval: 1 }; });
    takeFolded(new RegExp(`(?<!\\d(?:er|e|eme)?\\s+de)\\s${every}\\s+mois(?=\\s)`), () => { result.recurrence = { freq: "monthly", interval: 1 }; });
    // Only an hour that exists: "24h du Mans" stays in the title.
    // In "8h 12 mars" the 12 is the day, not the minutes.
    const hour = `([01]?\\d|2[0-3])(?:\\s*h(?:([0-5]\\d)|\\s+([0-5]\\d)(?!\\s+(?:${MONTHS.join("|")}|du\\s+mois|de\\s+chaque\\s+mois)\\s))?|:([0-5]\\d))`;
    const takeHour = (m) => { hours = Number(m[1]); minutes = Number(m[2] || m[3] || m[4] || 0); };
    // "14h - 16h", "de 14h à 16h": a task has one hour, the first. The title tells the other.
    let until = "";
    takeFolded(new RegExp(`\\s(?:(?:de|a)\\s+)?${hour}(?:\\s*[-–]\\s*|\\s+a\\s+)${hour}(?=\\s)`), (m) => {
      takeHour(m);
      const past = m[6] || m[7] || m[8] || "00";
      until = `${Number(m[5])} h${past === "00" ? "" : ` ${past}`}`;
    });
    if (hours === null) takeFolded(new RegExp(`\\s(?:a\\s+)?${hour}(?=\\s)`), takeHour);
    if (hours === null) takeFolded(/\s(?:a\s+)?midi(?=\s)/, () => { hours = 12; });
    takeFolded(/\sce\s+soir(?=\s)/, () => { day = startOfLocalDay(now); if (hours === null) hours = 19; });
    takeFolded(/\s(?:aujourd'?hui|auj)(?=\s)/, () => { day = startOfLocalDay(now); });
    takeFolded(/\sapres[-\s]demain(?=\s)/, () => { day = startOfDay(2); });
    takeFolded(/\sdemain(?=\s)/, () => { day = startOfDay(1); });
    takeFolded(/\sdans\s+(\d{1,2})\s+(jours?|semaines?)(?=\s)/, (m) => { day = startOfDay(Number(m[1]) * (m[2].startsWith("semaine") ? 7 : 1)); });
    // "le 5 de ce mois" is one date: the next month that has that day, today included.
    takeFolded(/\sle\s+(\d{1,2})(?:er|e|eme)?\s+de\s+ce\s+mois(?=\s)/, (m) => {
      const wanted = Number(m[1]);
      const today = startOfLocalDay(now);
      for (let k = 0; k <= 12 && wanted >= 1 && wanted <= 31; k += 1) {
        const date = new Date(today.getFullYear(), today.getMonth() + k, wanted);
        if (date.getDate() === wanted && date >= today) { day = date; return true; }
      }
      return false;
    });
    takeFolded(numericDate, (m) => { day = dateOf(m); });
    takeFolded(writtenDate, (m) => { day = dateOf(m); });
    takeFolded(new RegExp(`\\s(${WEEKDAYS.join("|")})(\\s+prochain)?(?=\\s)`), (m) => {
      if (day) return; // a written date, "demain"… wins over the name of a day
      const target = WEEKDAYS.indexOf(m[1]);
      const delta = ((target - now.getDay() + 7) % 7) || 7;
      day = startOfDay(delta);
    });
    const explicitDay = day !== null;
    if (!day && repeatWeekdays) day = nextRepeatDay(repeatWeekdays, startOfLocalDay(now));
    if (!day && repeatMonthDay !== null) day = monthDayFrom(repeatMonthDay, startOfLocalDay(now));
    if (!day && result.recurrence) day = startOfLocalDay(now);
    if (day || hours !== null) {
      let due = new Date(day || startOfLocalDay(now));
      due.setHours(hours ?? 18, hours === null ? 0 : minutes, 0, 0);
      // A repeat whose first occurrence has passed starts at the next one; a one-off just moves to tomorrow.
      if (!explicitDay && due <= now) {
        if (result.recurrence) {
          const next = repeatStep(result.recurrence, due);
          due.setFullYear(next.getFullYear(), next.getMonth(), next.getDate());
        } else {
          due.setDate(due.getDate() + 1);
        }
      }
      result.due = due;
      result.hasTime = hours !== null;
    }
    result.title = text.replace(/\s+/g, " ").trim()
      .replace(/(?:\s+(?:à|le|pour|avant|d'ici))+$/i, "")
      .replace(/^(?:(?:à|le|pour)\s+)+/i, "")
      .trim();
    if (until && result.title) result.title += ` (jusqu’à ${until})`;
    return result;
  }

  // First day on or after `from` that falls on one of these ISO weekdays (Mon = 1 … Sun = 7).
  function nextRepeatDay(weekdays, from) {
    for (let k = 0; k < 7; k += 1) {
      const day = new Date(from.getFullYear(), from.getMonth(), from.getDate() + k);
      if (weekdays.includes(day.getDay() || 7)) return day;
    }
    return from;
  }

  // "le 31 du mois" on or after `from`: the day, clamped to the month's last day (as the task rule does).
  function monthDayFrom(monthDay, from) {
    for (let k = 0; k < 2; k += 1) {
      const last = new Date(from.getFullYear(), from.getMonth() + k + 1, 0).getDate();
      const day = new Date(from.getFullYear(), from.getMonth() + k, Math.min(monthDay, last));
      if (day >= from) return day;
    }
    return from;
  }

  // The first occurrence strictly after the day of `due`.
  function repeatStep(rec, due) {
    const after = new Date(due.getFullYear(), due.getMonth(), due.getDate() + 1);
    if (rec.month_day) return monthDayFrom(rec.month_day, after);
    if (rec.weekdays?.length) return nextRepeatDay(rec.weekdays, after);
    const n = rec.interval || 1;
    if (rec.freq === "monthly") return new Date(due.getFullYear(), due.getMonth() + n, Math.min(due.getDate(), new Date(due.getFullYear(), due.getMonth() + n + 1, 0).getDate()));
    if (rec.freq === "daily") return new Date(due.getFullYear(), due.getMonth(), due.getDate() + n);
    return new Date(due.getFullYear(), due.getMonth(), due.getDate() + 7 * n);
  }

  // French label for a quick-add repeat, e.g. "tous les lundis"; t() gives the English.
  function repeatLabel(rec) {
    if (rec.month_day) return rec.month_day === 1 ? t("le 1er de chaque mois") : t("le {0} de chaque mois", [rec.month_day]);
    if (rec.freq === "weekly" && rec.weekdays?.length === 5) return t("du lundi au vendredi");
    // 4 January 2027 is a Monday, day 1.
    if (rec.freq === "weekly" && rec.weekdays?.length === 1) return t("tous les {0}s", [dateText(new Date(2027, 0, 3 + (rec.weekdays[0] % 7 || 7)), { weekday: "long" })]);
    if (rec.interval > 1) return { daily: t("tous les {0} jours", [rec.interval]), weekly: t("toutes les {0} semaines", [rec.interval]), monthly: t("tous les {0} mois", [rec.interval]) }[rec.freq];
    return { daily: t("tous les jours"), weekly: t("chaque semaine"), monthly: t("chaque mois") }[rec.freq];
  }

  function quickPreview(parsed, categoryFromTag) {
    const chips = [];
    chips.push(`<span class="preview-chip is-title"><strong>${parsed.title ? esc(parsed.title) : `<em>${t("Titre à écrire")}</em>`}</strong></span>`);
    if (parsed.due) chips.push(`<span class="preview-chip">${icons.clock}${esc(formatDate(parsed.due, parsed.hasTime ? { weekday: "long" } : { weekday: "long", dateOnly: true }))}${parsed.hasTime ? "" : ` · ${t("toute la journée")}`}</span>`);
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

