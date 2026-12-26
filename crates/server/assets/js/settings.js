  // Réglages: a section menu beside one open section (phone: the menu, then one screen per section).
  // Every section stays in the DOM, so the forms keep their handlers and their typed values.
  const SETTINGS_SECTIONS = [
    ["general", t("Général")], ["notifications", t("Notifications")], ["sync", t("Synchronisation et sources")],
    ["agenda", t("Agenda et tâches")], ["appearance", t("Apparence")], ["account", t("Compte")], ["status", t("État du hub")],
    ["about", t("À propos")],
  ];
  const SETTINGS_ICONS = { general: "settings", notifications: "bell", sync: "sync", agenda: "calendar", appearance: "moon", account: "logout", status: "stats", about: "helvyx" };

  // Cleanup delays (/api/defaults, #54): [key, label, help, max]. Every field saves when it changes.
  const CLEANUP_FIELDS = [
    ["past_event_days", t("Événements passés"), t("Un événement passé sans décision part en archive après ce délai."), 30],
    ["done_task_days", t("Tâches terminées"), t("Une tâche terminée reste barrée dans les listes pendant ce délai."), 30],
    ["retired_task_days", t("Tâches retirées"), t("Une tâche retirée part à la corbeille après ce délai."), 30],
    ["read_item_days", t("Éléments lus de la boîte"), t("Un élément de la boîte de réception marqué « Lu » est archivé après ce délai."), 365],
    ["trash_days", t("Corbeille"), t("Ce qui est à la corbeille est effacé pour de bon après ce délai."), 365],
  ];

  // Per-device display options (kept in this browser, like the task view mode).
  const START_VIEWS = [["today", t("Aujourd’hui")], ["tasks", t("Tâches")], ["calendar", t("Agenda")], ["inbox", t("Boîte de réception")]];

  const LIGHT = window.matchMedia("(prefers-color-scheme: light)");
  const THEMES = [["noir", t("Noir")], ["blanc", t("Blanc")], ["auto", t("Automatique")]];
  // Older versions saved "dark" or "light"; anything unknown is Noir.
  function themePref() {
    const saved = { dark: "noir", light: "blanc" }[readPref("theme", "noir")] || readPref("theme", "noir");
    return THEMES.some(([id]) => id === saved) ? saved : "noir";
  }
  function applyTheme() {
    const pref = themePref();
    document.documentElement.dataset.theme = pref === "auto" ? (LIGHT.matches ? "blanc" : "noir") : pref;
    document.querySelector('meta[name="theme-color"]')?.setAttribute("content", getComputedStyle(document.documentElement).getPropertyValue("--bg").trim());
    paintEngraving();
  }
  // The user picked a theme: the new ink rolls over the page. Without view transitions the change is instant.
  function rollTheme() {
    const still = document.documentElement.classList.contains("reduce-motion") || matchMedia("(prefers-reduced-motion: reduce)").matches;
    if (still || !document.startViewTransition) applyTheme();
    else document.startViewTransition(applyTheme);
  }
  LIGHT.addEventListener("change", applyTheme);

  // One engraved picture per page: decoration, drawn again when the ink changes.
  function paintEngraving() {
    const now = new Date();
    document.querySelectorAll("[data-engraving]").forEach((box) => {
      box.innerHTML = window.HelvyxEngrave ? window.HelvyxEngrave.engrave({
        date: now, hour: now.getHours() + now.getMinutes() / 60, H: PHONE.matches ? (innerHeight <= 800 ? 104 : 124) : 148, sky: box.dataset.engraving || "sun",
        mode: getComputedStyle(document.documentElement).getPropertyValue("--en").trim(),
      }) : "";
    });
  }

  function applyDisplayPrefs() {
    applyTheme();
    document.documentElement.classList.toggle("reduce-motion", readPref("reduce-motion", "0") === "1");
  }

  function saveLine(id, text, isError = false) {
    const line = document.getElementById(id);
    if (!line) return;
    line.textContent = text;
    line.classList.toggle("is-error", isError);
  }

  function cleanupBlock(cleanup, morningHour) {
    if (!cleanup) return "";
    const rows = CLEANUP_FIELDS.map(([key, label, help, max]) => settingsRow(label, t("{0} (1 à {1} jours)", [help, max]),
      `<span class="pick-chips">${(max <= 30 ? [1, 3, 7, 14, 30] : [7, 30, 90, 180, 365]).map((days) => `<button type="button" class="pick-chip" data-days="${days}" aria-pressed="${Number(cleanup[key]) === days}">${t("{0} j", [days])}</button>`).join("")}</span><input id="cleanup-${key}" type="number" min="1" max="${max}" inputmode="numeric" data-cleanup="${key}" data-good="${Number(cleanup[key]) || 1}" value="${Number(cleanup[key]) || 1}"> <span class="settings-value">${t("jours")}</span>`,
      { forId: `cleanup-${key}`, attrs: "data-wide" })).join("");
    const hour = typeof morningHour === "number"
      ? settingsRow(t("Rappel du matin"), t("Heure du rappel des échéances « toute la journée »."),
        `<select id="morningHour" aria-label="${t("Heure du rappel du matin")}">${Array.from({ length: 24 }, (_, h) => `<option value="${h}" ${h === morningHour ? "selected" : ""}>${String(h).padStart(2, "0")}:00</option>`).join("")}</select>`,
        { forId: "morningHour" })
      : "";
    return `<div class="settings-block settings-group" id="cleanupBlock">
      <h3 class="settings-block-title settings-group-title">${t("Rangement automatique")}</h3>
      <p class="settings-intro">${t("Chaque réglage s’enregistre dès que tu le modifies.")}</p>
      ${rows}${hour}
      ${settingsRow(t("Corbeille"), t("Retrouve ou supprime ce qui a été rangé."), `<button class="btn" type="button" onclick="HelvyxUI.navigate('trash')">${t("Ouvrir la corbeille")}</button>`)}
      <p class="save-status" id="cleanupSaveStatus" role="status" aria-live="polite"></p>
    </div>`;
  }

  function bindCleanup() {
    const block = document.getElementById("cleanupBlock");
    if (!block) return;
    const paintDays = (field) => field.closest(".settings-control").querySelectorAll("[data-days]").forEach((chip) => chip.setAttribute("aria-pressed", String(chip.dataset.days === field.value)));
    block.addEventListener("click", (event) => {
      const chip = event.target.closest("[data-days]");
      if (!chip) return;
      const field = chip.closest(".settings-control").querySelector("[data-cleanup]");
      field.value = chip.dataset.days;
      field.dispatchEvent(new Event("change", { bubbles: true }));
    });
    block.addEventListener("change", async (event) => {
      const field = event.target;
      try {
        saveLine("cleanupSaveStatus", t("Enregistrement…"));
        if (field.dataset.cleanup) {
          const saved = await api("/api/defaults", { method: "PUT", body: JSON.stringify({ [field.dataset.cleanup]: Number(field.value) }) });
          field.value = saved[field.dataset.cleanup];
          field.dataset.good = field.value;
          paintDays(field);
        } else if (field.id === "morningHour") {
          await api("/api/notifications/settings", { method: "PUT", body: JSON.stringify({ morning_hour: Number(field.value) }) });
        } else return;
        saveLine("cleanupSaveStatus", t("Enregistré."));
      } catch (failure) {
        // Rejected (empty, 0, 1.5, out of range): put the last saved value back.
        if (field.dataset.good) field.value = field.dataset.good;
        saveLine("cleanupSaveStatus", failure.message, true);
      }
    });
  }

  function appearancePane() {
    const start = readPref("start", "today");
    return `<p class="settings-intro">${t("Ces choix valent pour cet appareil. Chaque réglage s’enregistre dès que tu le modifies.")}</p>
      <div class="settings-block settings-group" id="appearanceBlock">
        <fieldset class="theme-choice"><legend class="settings-label">${t("Thème")}</legend>${THEMES.map(([id, label]) => `<label><input type="radio" name="theme" value="${id}" ${id === themePref() ? "checked" : ""}>${id === "auto"
          ? `<span class="theme-halves" aria-hidden="true"><span class="theme-sample" data-theme="noir">${new Date().getDate()}</span><span class="theme-sample" data-theme="blanc"><i></i></span></span>`
          : `<span class="theme-sample" data-theme="${id}" aria-hidden="true">${new Date().getDate()}<i></i></span>`}<span class="theme-name">${label}</span></label>`).join("")}</fieldset>
        ${settingsRow(t("Langue"), t("Les messages du serveur et l’ajout rapide restent en français."), pickOne("lang", t("Langue"), LANGS, lang()), { attrs: "data-wide" })}
        ${settingsRow(t("Page de départ"), t("La page qui s’ouvre quand tu lances Helvyx."), pickOne("startView", t("Page de départ"), START_VIEWS, start), { attrs: "data-wide" })}
        ${settingsRow(t("Réduire les animations"), t("Supprime les glissements et fondus. Déjà actif si ton appareil le demande."), `<label class="switch"><input id="reduceMotion" type="checkbox" ${readPref("reduce-motion", "0") === "1" ? "checked" : ""}><span class="visually-hidden">${t("Réduire les animations")}</span></label>`)}
        <p class="save-status" id="appearanceSaveStatus" role="status" aria-live="polite"></p>
      </div>`;
  }

  function bindAppearance() {
    const block = document.getElementById("appearanceBlock");
    if (!block) return;
    block.addEventListener("change", (event) => {
      // Labels are read once, when the page loads: a new language loads it again.
      if (event.target.name === "lang") { writePref("lang", event.target.value); location.assign("/?view=settings"); return; }
      if (event.target.name === "theme") { writePref("theme", event.target.value); rollTheme(); }
      else if (event.target.name === "startView") writePref("start", event.target.value);
      else if (event.target.id === "reduceMotion") { writePref("reduce-motion", event.target.checked ? "1" : "0"); applyDisplayPrefs(); }
      else return;
      saveLine("appearanceSaveStatus", t("Enregistré."));
    });
  }

  const UPDATE_RESULTS = { ok: t("Mise à jour installée"), uptodate: t("À jour"), no_tag: t("Aucune version publiée"), refused: t("Mise à jour refusée"), failed: t("Échec de la mise à jour") };

  function aboutPane(config) {
    const update = config.update;
    const docs = [[t("Installer et mettre à jour le serveur"), "docs/exploitation/SERVER.md"], [t("Notifications ntfy"), "docs/exploitation/NTFY.md"], [t("Utiliser Helvyx sur Android"), "docs/guides/ANDROID.md"], [t("Accès à distance"), "docs/exploitation/REMOTE-ACCESS.md"]];
    return `${settingsGroup(t("Version"), [
      settingsRow("Helvyx", t("La version de ce serveur."), config.version ? versionPill() : `<span class="settings-value">${t("inconnue")}</span>`),
      settingsRow(t("Dernière vérification de mise à jour"), update ? esc(update.message || "") : t("Le serveur n’a pas encore vérifié les mises à jour."),
        update ? `<span class="settings-value">${esc(UPDATE_RESULTS[update.result] || update.result)} · ${esc(formatDate(update.at, { weekday: "short" }))}${update.version ? ` · ${esc(update.version)}` : ""}</span>` : `<span class="settings-value">${t("Jamais")}</span>`),
    ].join(""))}
    ${settingsGroup(t("Documentation (GitHub, compte requis)"), `<ul class="about-links">${docs.map(([label, path]) => `<li><a href="https://github.com/helyx7/helvyx/blob/main/${path}" target="_blank" rel="noopener noreferrer">${label}</a></li>`).join("")}</ul>`)}`;
  }

  // One setting: name and short help on the left, its control on the right.
  function settingsRow(label, help, control, { forId = "", helpId = "", attrs = "" } = {}) {
    const name = forId ? `<label class="settings-label" for="${forId}">${label}</label>` : `<span class="settings-label">${label}</span>`;
    return `<div class="settings-row" ${attrs}><div class="settings-copy">${name}${help ? `<span class="settings-help"${helpId ? ` id="${helpId}"` : ""}>${help}</span>` : ""}</div>${control ? `<div class="settings-control">${control}</div>` : ""}</div>`;
  }

  // One choice among a few, all on screen. Arrows move between them, as in any group of radios.
  function pickOne(name, label, options, current) {
    return `<div class="pick-chips" role="radiogroup" aria-label="${label}">${options.map(([value, text]) => `<label class="pick-chip"><input class="visually-hidden" type="radio" name="${name}" value="${value}" ${String(value) === String(current) ? "checked" : ""}><span>${text}</span></label>`).join("")}</div>`;
  }

  function settingsGroup(title, rows) {
    return `<div class="settings-block settings-group">${title ? `<h3 class="settings-block-title settings-group-title">${title}</h3>` : ""}${rows}</div>`;
  }

  function showSettingsSection(id) {
    const layout = document.querySelector(".settings-layout");
    if (!layout) return;
    const previous = state.settingsSection;
    state.settingsSection = id;
    const shown = id || "general";
    layout.classList.toggle("is-open", Boolean(id));
    layout.querySelectorAll("[data-settings-open]").forEach((button) => button.setAttribute("aria-current", button.dataset.settingsOpen === shown ? "true" : "false"));
    layout.querySelectorAll(".settings-pane").forEach((pane) => { pane.hidden = pane.dataset.section !== shown; });
    if (!PHONE.matches) return;
    const reduce = document.documentElement.classList.contains("reduce-motion") || matchMedia("(prefers-reduced-motion: reduce)").matches;
    layout.querySelector('.settings-nav [aria-current="true"]')?.scrollIntoView({ inline: "center", block: "nearest", behavior: reduce ? "auto" : "smooth" });
    const main = root.querySelector(".app-main");
    if (main) main.scrollTop = 0;
    const target = id ? layout.querySelector(`[data-section="${id}"] h2`) : layout.querySelector(`[data-settings-open="${previous}"]`);
    target?.focus({ preventScroll: true });
  }

  function openSettings(section) {
    navigate("settings");
    state.settingsSection = section; // read when the view renders
  }

  // Réglages → État du hub: one summary, each problem with its next step, then the facts behind them.
  function healthPane(health, settings) {
    const f = health.facts;
    const problems = health.problems;
    const ok = health.status === "ok";
    const hasError = problems.some((p) => p.level === "error");
    const problemRow = (p) => `<article class="health-problem is-${p.level === "error" ? "error" : "warning"}">
        <div class="health-problem-head"><span class="health-level">${p.level === "error" ? t("Erreur") : t("À vérifier")}</span><strong>${esc(p.title)}</strong></div>
        <p class="health-problem-detail">${esc(p.detail)}</p>
        <p class="health-problem-action"><span>${t("À faire :")}</span> ${esc(p.action)}</p>
        ${p.technical ? `<details class="error-detail"><summary>${t("Détail technique")}</summary><code>${esc(p.technical)}</code></details>` : ""}
      </article>`;
    const when = (value) => (value ? formatDate(value) : t("jamais"));
    const kindLabel = { ics: t("Calendrier ICS"), rss: t("Flux RSS / Atom"), caldav: "CalDAV", webdav: "WebDAV", github: "GitHub", gitlab: "GitLab", local: t("Dossier") };
    const sourceRows = f.sources.length
      ? f.sources.map((source) => settingsRow(esc(source.name), `${esc(kindLabel[source.kind] || source.kind)}${source.enabled ? "" : t(" · désactivée")}`,
        `<span class="settings-value">${t("Dernière synchro réussie : {0}", [esc(when(source.last_success_at))])}</span>`)).join("")
      : settingsRow(t("Aucune source"), t("Ajoute un calendrier ou un dossier dans Sources."), "");
    const disk = f.disk_free_gb === null || f.disk_free_gb === undefined ? t("inconnu") : t("{0} Go libres", [f.disk_free_gb]);
    const backup = f.backup_age_days === null || f.backup_age_days === undefined ? t("aucune") : t("il y a {0} j", [Math.floor(f.backup_age_days)]);
    const update = f.update ? `${esc(UPDATE_RESULTS[f.update.result] || f.update.result)} · ${esc(formatDate(f.update.at))}` : t("aucune trace");
    const dbSize = f.db_bytes ? formatBytes(f.db_bytes) : t("inconnue");
    return `<div class="health-state ${ok ? "is-ok" : hasError ? "is-error" : "is-warning"}">
        <span class="health-state-mark" aria-hidden="true">${ok ? icons.check : icons.alert}</span>
        <div><strong class="health-state-title">${esc(health.summary)}</strong>
        <p class="health-state-copy">${ok ? t("Sources, notifications, serveur et base sont en ordre.") : t("Chaque point ci-dessous dit quoi faire.")}</p></div>
      </div>
      <div class="health-problems" id="healthProblems">${problems.map(problemRow).join("") || `<div class="empty-state"><strong>${t("Rien à régler")}</strong><p>${t("Aucun problème détecté sur le hub.")}</p></div>`}</div>
      <div class="settings-group">
      ${health.passing?.length ? rollmenu("health-passing", t("Configuration : {0}{1}", [plural(health.passing.filter((c) => !c.unset).length, "vérification réussie", "vérifications réussies"), health.passing.some((c) => c.unset) ? ` · ${plural(health.passing.filter((c) => c.unset).length, "non configurée", "non configurées")}` : ""]), `<div class="settings-block">${health.passing.map((c) => settingsRow(esc(c.label), esc(c.detail), "")).join("")}</div>`) : ""}
      ${settingsGroup(t("Sources"), sourceRows)}
      ${settingsGroup(t("Notifications"), [
        settingsRow(t("Échecs sur 24 h"), t("Envois ntfy échoués."), `<span class="settings-value">${f.failed_sends}</span>`),
        settingsRow(t("En attente"), t("Notifications pas encore envoyées."), `<span class="settings-value">${f.pending}</span>`),
        settingsRow(t("Dernier envoi réussi"), t("Dernière notification envoyée."), `<span class="settings-value">${esc(when(f.last_sent_at))}</span>`),
      ].join(""))}
      ${settingsGroup(t("Serveur"), [
        settingsRow(t("Disque des données"), t("Espace libre."), `<span class="settings-value">${esc(disk)}</span>`),
        settingsRow(t("Dernière sauvegarde"), t("Sauvegarde locale."), `<span class="settings-value">${esc(backup)}</span>`),
        settingsRow(t("Mise à jour automatique"), t("Dernier passage du service."), `<span class="settings-value">${update}</span>`),
        settingsRow(t("Version en service"), t("Version du programme qui tourne."), `<span class="settings-value">${esc(f.running_version)}</span>`),
        settingsRow(t("Version déployée"), t("Dernière version installée par la mise à jour automatique."), `<span class="settings-value">${esc(f.update?.version || t("inconnue"))}</span>`),
      ].join(""))}
      ${settingsGroup(t("Base"), [
        settingsRow(t("Migrations"), t("Schéma appliqué sur la base."), `<span class="settings-value">${t("{0} sur {1}{2}", [f.migrations_applied, f.migrations_expected, f.migrations_latest ? ` ${t("· dernière {0}", [String(f.migrations_latest).padStart(4, "0")])}` : ""])}</span>`),
        settingsRow(t("Taille"), t("Place prise par la base PostgreSQL."), `<span class="settings-value">${esc(dbSize)}</span>`),
        settingsRow(t("Intégrité"), t("Vérification de la base."), `<span class="settings-value">${f.integrity_ok === null ? t("Non vérifiée") : f.integrity_ok ? "OK" : t("Échec")}</span>`),
      ].join(""))}
      ${rollmenu("health-diagnostic", t("Diagnostic technique"), `<p class="settings-source-detail">${t("Le serveur lance une synchro au démarrage puis selon la fréquence configurée.")}</p><pre class="item-summary settings-dump">${esc(JSON.stringify(settings, null, 2))}</pre>`)}
      </div>`;
  }

  async function viewSettings(seq = state.refreshSeq) {
    const page = document.getElementById("pageView");
    showSkeleton(page, t("Chargement des réglages"));
    const [config, sources, settings, health, notices, notifyStatus, syncSettings, cleanup] = await Promise.all([
      api("/api/config"),
      api("/api/sources"),
      api("/api/settings"),
      api("/api/health?refresh=1"),
      optionalApi("/api/notifications?limit=30"),
      loadNotifyStatus(),
      optionalApi("/api/sync/settings"),
      optionalApi("/api/defaults"),
    ]);
    setVersion(config.version);
    const sourceErrors = sources.filter((source) => source.enabled && source.last_status === "error").length;
    const failedNotices = (notices || []).filter((notice) => notice.status === "failed").length;
    // Menu summaries: [text, is it a problem].
    const summaries = {
      general: [config.timezone],
      notifications: failedNotices ? [plural(failedNotices, "envoi en échec", "envois en échec"), true]
        : [!notifyStatus?.ntfy_configured ? t("ntfy non configuré") : notifyStatus.ntfy_enabled === false ? t("ntfy en pause") : t("ntfy actif")],
      sync: sourceErrors ? [plural(sourceErrors, "source en erreur", "sources en erreur"), true] : [plural(sources.length, "source")],
      agenda: [t("Flux ICS, rangement")],
      appearance: [t("Cet appareil")],
      about: [config.version ? `${t("Version")} ${config.version}` : t("Version")],
      account: [state.user?.username || ""],
      status: health.problems.length ? [t("{0} à régler", [plural(health.problems.length, "problème")]), true] : [t("Tout va bien")],
    };
    const panes = {
      general: settingsGroup("", [
        settingsRow(t("Fuseau horaire"), `${t("Utilisé pour le résumé quotidien et les heures calmes. Se change dans")} <code>config.toml</code>.`, `<span class="settings-value">${esc(config.timezone)}</span>`),
        settingsRow(t("Adresse du hub"), t("L’adresse utilisée dans les liens des notifications."), `<span class="settings-value">${esc(config.base_url || location.origin)}</span>`),
      ].join("")),
      notifications: settingsNotifications(notices || [], notifyStatus),
      sync: renderSourcesPanel(sources, syncSettings),
      agenda: settingsGroup(t("Abonnement au calendrier"), `
          <div class="settings-row is-stacked"><div class="settings-copy"><label class="settings-label" for="calendarUrl">${t("Lien du calendrier (ICS)")}</label><span class="settings-help" id="calendarHint">${t("En lecture seule. Lien privé : il donne accès à ton agenda, ne le partage pas.")}</span></div>
            <div class="settings-control"><input id="calendarUrl" readonly value="${esc(config.calendar_url)}" aria-describedby="calendarHint"><button class="btn" type="button" onclick="HelvyxUI.copyCalendarUrl()">${t("Copier le lien ICS")}</button></div></div>`)
        + settingsGroup(t("Agendas"), settingsRow(t("Couleur des agendas"), t("Choisie source par source."), `<button class="btn" type="button" onclick="HelvyxUI.showSettingsSection('sync')">${t("Voir les sources")}</button>`))
        + cleanupBlock(cleanup, typeof notifyStatus?.morning_hour === "number" ? notifyStatus.morning_hour : null),
      appearance: appearancePane(),
      about: aboutPane(config),
      account: settingsGroup("", [
        settingsRow(t("Utilisateur"), t("Le compte connecté sur cet appareil."), `<span class="settings-value">${esc(state.user?.username || t("Compte Helvyx"))}</span>`),
        settingsRow(t("Session"), t("Ferme la session sur cet appareil."), `<button class="btn" type="button" onclick="HelvyxUI.logout()">${t("Se déconnecter")}</button>`),
      ].join("")),
      status: healthPane(health, settings),
    };
    setHealthDot(health);
    if (seq !== state.refreshSeq) return; // a newer refresh owns the page
    const shown = state.settingsSection || "general";
    // A save triggers a background re-render: carry the "Enregistré" lines over it.
    const saveLines = state.quietRefresh ? ["notifySaveStatus", "syncScheduleStatus", "cleanupSaveStatus", "appearanceSaveStatus"].map((id) => [id, document.getElementById(id)?.textContent]) : [];
    page.innerHTML = `<div class="settings-view">${pageHeader(t("Réglages"), "", versionPill())}
      <div class="settings-layout${state.settingsSection ? " is-open" : ""}">
        <nav class="settings-nav" aria-label="${t("Sections des réglages")}">${SETTINGS_SECTIONS.map(([id, label]) => {
          const [summary, alert] = summaries[id];
          // On the phone the section list is the menu: no section is current until one is open.
          const current = id === shown && (Boolean(state.settingsSection) || !PHONE.matches);
          return `<button type="button" class="settings-nav-item${alert ? " is-alert" : ""}" data-settings-open="${id}" aria-current="${current}" onclick="HelvyxUI.showSettingsSection('${id}')" title="${label}">${icons[SETTINGS_ICONS[id]]}<span class="settings-nav-label">${label}</span><span class="settings-nav-summary">${esc(summary)}</span></button>`;
        }).join("")}</nav>
        <div class="settings-content">${SETTINGS_SECTIONS.map(([id, label]) => `
          <section class="settings-pane" data-section="${id}" aria-labelledby="settings-title-${id}" ${id === shown ? "" : "hidden"}>
            <button type="button" class="btn btn-quiet settings-back" onclick="HelvyxUI.showSettingsSection(null)">${t("Réglages")}</button>
            <h2 class="settings-title" id="settings-title-${id}" tabindex="-1">${label}</h2>
            ${panes[id]}
          </section>`).join("")}</div>
      </div></div>`;
    saveLines.forEach(([id, text]) => { const line = document.getElementById(id); if (line && text) line.textContent = text; });
    bindNotifyForm();
    bindSyncSchedule();
    bindCleanup();
    bindAppearance();
    // Phone strip: start with the open section (and its pill) on screen.
    const nav = page.querySelector(".settings-nav");
    if (nav && getComputedStyle(nav).flexDirection === "row") {
      nav.querySelector('.settings-nav-item[aria-current="true"]')?.scrollIntoView({ inline: "center", block: "nearest", behavior: "instant" });
    }
  }

  const SYNC_INTERVALS = [[15, "15 min"], [30, "30 min"], [60, "1 h"], [120, "2 h"], [360, "6 h"], [720, "12 h"], [1440, "24 h"]];

  function syncSchedule(sync) {
    if (!sync || !sync.settings) return "";
    const { mode, interval_minutes: minutes, daily_time: daily } = sync.settings;
    const status = sync.status || {};
    const intervals = SYNC_INTERVALS.some(([value]) => value === Number(minutes)) ? SYNC_INTERVALS : [...SYNC_INTERVALS, [Number(minutes), `${minutes} min`]];
    return `<form class="settings-block settings-group" id="syncSchedule" novalidate>
      <h3 class="settings-block-title settings-group-title">${t("Synchronisation automatique")}</h3>
      ${settingsRow(t("Rythme"), t("À intervalle régulier, ou une seule fois par jour."), `<div class="segmented" role="radiogroup" aria-label="${t("Rythme")}">
        <label><input type="radio" name="mode" value="interval" ${mode !== "daily" ? "checked" : ""}><span>${t("Régulière")}</span></label>
        <label><input type="radio" name="mode" value="daily" ${mode === "daily" ? "checked" : ""}><span>${t("Une fois par jour")}</span></label>
      </div>`)}
      ${settingsRow(t("Toutes les"), t("Délai entre deux synchros."), pickOne("interval_minutes", t("Délai entre deux synchros"), intervals, Number(minutes)), { attrs: `data-wide ${mode === "daily" ? "hidden" : ""}` })}
      ${settingsRow(t("À"), t("Heure de la synchro quotidienne."), `<input id="syncDaily" name="daily_time" type="time" value="${esc(daily || "06:00")}">`, { forId: "syncDaily", attrs: mode === "daily" ? "" : "hidden" })}
      <p class="sync-times">${status.running ? `<span class="tag is-pending">${t("Synchronisation en cours")}</span>` : ""}<span>${t("Dernière :")} <strong>${status.last_full_sync_at ? esc(formatDate(status.last_full_sync_at, { weekday: "short" })) : t("jamais")}</strong></span><span>${t("Prochaine :")} <strong>${status.next_sync_at ? esc(formatDate(status.next_sync_at, { weekday: "short" })) : "—"}</strong></span></p>
      <p class="form-error" id="syncScheduleError" role="alert"></p>
      <p class="save-status" id="syncScheduleStatus" role="status" aria-live="polite"></p>
    </form>`;
  }

  function bindSyncSchedule() {
    const form = document.getElementById("syncSchedule");
    if (!form) return;
    form.addEventListener("submit", (event) => event.preventDefault());
    const names = ["mode", "interval_minutes", "daily_time"];
    const read = () => names.map((name) => form.elements[name].value);
    const rows = (mode) => {
      form.querySelector('[name="interval_minutes"]').closest(".settings-row").hidden = mode === "daily";
      form.querySelector('[name="daily_time"]').closest(".settings-row").hidden = mode !== "daily";
    };
    let saved = read(); // what the server holds: a refused change goes back to it
    form.addEventListener("change", async (event) => {
      const field = event.target;
      const body = field.name === "interval_minutes" ? { interval_minutes: Number(field.value) } : { [field.name]: field.value };
      if (field.name === "mode") {
        rows(field.value);
        if (field.value === "daily") body.daily_time = form.elements.daily_time.value || "06:00";
      }
      const status = document.getElementById("syncScheduleStatus");
      const error = document.getElementById("syncScheduleError");
      error.textContent = "";
      status.textContent = t("Enregistrement…");
      try {
        const result = await api("/api/sync/settings", { method: "PUT", body: JSON.stringify(body) });
        saved = read();
        const next = result?.status?.next_sync_at;
        document.getElementById("syncScheduleStatus").textContent = next ? t("Enregistré. Prochaine synchro : {0}.", [formatDate(next, { weekday: "short" })]) : t("Enregistré.");
      } catch (failure) {
        names.forEach((name, index) => { form.elements[name].value = saved[index]; });
        rows(saved[0]);
        document.getElementById("syncScheduleStatus").textContent = "";
        document.getElementById("syncScheduleError").textContent = failure.message;
      }
    });
  }

  function renderSourcesPanel(sources, sync = null) {
    state.sources = sources;
    return `${syncSchedule(sync)}
    <div class="settings-block settings-group" id="sourcesPanel">
      <h3 class="settings-block-title settings-group-title">${t("Sources de données")}</h3>
      <p class="settings-intro">${t("Les liens et mots de passe ne sont jamais réaffichés.")}</p>
      <div class="activity-list">${sources.map(sourceRow).join("") || sourcesEmptyState()}</div>
      <div class="settings-actions">
        <button class="btn" type="button" onclick="HelvyxUI.openInstallerWizard()">${icons.add}<span>${t("Ajouter une source")}</span></button>
        <button class="btn btn-quiet" type="button" onclick="HelvyxUI.openInstallerWizard('rapide')">${t("Assistant d’installation &amp; sources")}</button>
        ${sources.length ? `<button class="btn" type="button" data-sync onclick="HelvyxUI.syncAll(this)">${icons.sync}<span>${t("Synchroniser toutes les sources")}</span></button>` : ""}
      </div>
    </div>`;
  }

  function copyCalendarUrl() {
    const input = document.getElementById("calendarUrl");
    if (!input) return;
    input.select();
    navigator.clipboard?.writeText(input.value)
      .then(() => toast(t("Lien du calendrier copié.")))
      .catch(() => toast(t("Sélectionne le lien puis copie-le.")));
  }

  function copyNtfyUrl() {
    const target = [...document.querySelectorAll("#pageView .settings-source-detail")]
      .find((node) => node.textContent.includes("ntfy"));
    if (!target) return;
    navigator.clipboard?.writeText(target.textContent)
      .then(() => toast(t("URL copiée.")))
      .catch(() => toast(t("Sélectionne le texte puis copie-le.")));
  }

  async function autoSetupNtfy(button) {
    const old = button.textContent;
    button.disabled = true;
    button.textContent = t("Enregistrement…");
    try {
      const result = await api("/api/config/ntfy", { method: "POST", body: JSON.stringify({}) });
      toast(t("Sujet ntfy enregistré. Abonne-toi à {0}.", [result.url]));
      setTimeout(() => viewSettings(), 1500);
    } catch (failure) {
      toast(failure.message);
    } finally {
      button.disabled = false;
      button.textContent = old;
    }
  }

  async function syncOne(id, button) {
    const old = button.textContent;
    button.disabled = true;
    button.textContent = t("Synchro…");
    try {
      const result = await api(`/api/sources/${id}/sync`, { method: "POST" });
      toast(sourceSyncText(result.source?.name || t("Source"), result.sync));
      await refresh({ quiet: true });
    } catch (failure) {
      toast(failure.message);
    } finally {
      button.disabled = false;
      button.textContent = old;
    }
  }

  // button is optional: Ctrl+R / F5 call it without one (the toast carries the progress).
  async function syncAll(button = null) {
    const wait = cooldownLeft();
    if (wait) return toast(cooldownMessage(wait));
    startCooldown();
    button?.querySelector(".sync-cooldown")?.remove();
    const old = button?.innerHTML;
    const mobile = document.getElementById("mobileSyncBtn");
    mobile?.classList.add("is-syncing");
    if (button) {
      button.disabled = true;
      if (button !== mobile) button.textContent = t("Synchronisation…"); // the header button keeps its icon, which turns
    } else {
      toast(t("Synchronisation lancée…"));
    }
    try {
      const result = await api("/api/sync", { method: "POST" });
      if (!result.sources) {
        toast(t("Aucune source active à synchroniser."));
      } else if (result.status === "running") {
        toast(t("Synchronisation en cours. Helvyx actualisera les données à la fin."));
      } else {
        const totals = result.totals || {};
        toast(t("{0} source{1} : {2} nouveau{3}, {4} mis à jour{5}.", [result.sources, result.sources === 1 ? "" : "s", totals.new || 0, totals.new === 1 ? "" : "x", totals.updated || 0, totals.errors ? t(", {0} en erreur", [totals.errors]) : ""]));
      }
      await refresh({ quiet: true });
    } catch (failure) {
      if (failure.status === 409) return toast(t("Une synchronisation tourne déjà. Helvyx actualisera les données à la fin."));
      clearCooldown();
      toast(t("La synchronisation a échoué : {0}", [failure.message]));
    } finally {
      mobile?.classList.remove("is-syncing");
      if (button) {
        button.disabled = false;
        button.innerHTML = old;
      }
      paintCooldown();
    }
  }


