  async function openMoreMenu() {
    const dialog = document.getElementById("moreDialog");
    const tile = (view, label, icon, extra = "", cls = "more-tile") => `<button class="${cls}" type="button" data-view="${view}" aria-current="${state.view === view ? "page" : "false"}">${icons[icon]}<span>${label}</span>${extra}</button>`;
    const action = (key, label, icon) => `<button class="more-action" type="button" data-more-action="${key}">${icons[icon]}<span>${label}</span>${icons.chevronRight}</button>`;
    dialog.innerHTML = `<header class="dialog-head"><div><h2>${t("Autres espaces")}</h2><p>${t("Documents, notes, statistiques et réglages.")}</p></div><button class="btn btn-icon btn-quiet" type="button" aria-label="${t("Fermer")}" data-more-close>${icons.close}<span>${t("Fermer")}</span></button></header>
      <section class="more-section"><h3 class="more-section-title">${t("Espaces")}</h3><div class="more-grid">
        ${tile("notes", t("Notes"), "notes")}
        ${tile("documents", t("Documents"), "documents")}
        ${tile("stats", t("Statistiques"), "stats")}
        ${tile("trash", t("Corbeille"), "trash", badgeHtml("trash"))}
        ${tile("settings", t("Réglages"), "settings", healthDotHtml(), "more-tile more-tile-wide")}
      </div></section>
      <section class="more-section"><h3 class="more-section-title">${t("Actions rapides")}</h3><div class="more-actions">
        ${action("installer", t("Assistant & sources"), "add")}
        ${action("sync", t("Synchroniser"), "sync")}
        ${action("shutdown", t("Clore la journée"), "check")}
      </div></section>
      <section class="more-section"><h3 class="more-section-title">${t("Style et thème")}</h3>${lookMenu("more")}</section>
      <div class="more-foot"><button class="logout-button" type="button" data-more-logout>${t("Se déconnecter")}</button>${versionPill()}</div>`;
    // Fresh badge and dot copies start hidden: fill them from the last known values.
    setBadge("trash", state.counts.trash);
    if (state.healthProblems && state.lastHealth) setHealthDot(state.lastHealth);
    const run = { installer: () => openInstallerWizard(), sync: () => syncAll(), shutdown: () => openShutdown() };
    dialog.onclick = (event) => {
      const button = event.target.closest?.("button");
      if (!button || !dialog.contains(button)) return;
      if (button.matches("[data-more-close]")) return dialog.close();
      if (button.matches("[data-more-logout]")) { dialog.close(); return logout(); }
      const next = button.dataset.view ? () => navigate(button.dataset.view, { filter: button.dataset.view }) : run[button.dataset.moreAction];
      if (!next) return;
      dialog.close();
      next();
    };
    dialog.showModal();
  }

  async function logout() {
    await flushNoteSave();
    try {
      await api("/api/logout", { method: "POST" });
    } finally {
      state.user = null;
      showLogin();
    }
  }

  function renderError(failure) {
    const page = document.getElementById("pageView");
    if (!page) return toast(failure.message);
    if (failure.offline) {
      page.innerHTML = `<section class="offline-inline">
        <div class="brand-mark" aria-hidden="true"></div>
        <h1>${t("Connexion interrompue")}</h1>
        <p>${t("Le serveur Helvyx n’est plus joignable. Tes données restent sur l’hôte et ne sont pas remplacées par des copies périmées.")}</p>
        <p class="offline-note">${t("Si tu passes par Tailscale ou un VPN, vérifie qu’il est connecté sur cet appareil.")} ${t("Vérifie que l’ordinateur qui héberge Helvyx est allumé.")}</p>
        <button class="btn btn-primary" type="button" onclick="HelvyxUI.retryConnection(this)">${t("Réessayer")}</button>
      </section>`;
      return;
    }
    page.innerHTML = `<div class="error-state" role="alert"><strong>${t("Cette page n’a pas pu se charger.")}</strong><p>${esc(failure.message)}</p><button class="btn" type="button" onclick="HelvyxUI.refresh()">${t("Réessayer")}</button></div>`;
  }

  // Deep links from ntfy and the app shortcuts: /?task=<id> highlights a task on Today, /?view=<name> opens a view,
  // /?action=new-task opens the task form (after the login, if there is one).
  function readDeepLink() {
    const params = new URLSearchParams(location.search);
    if (!["task", "view", "event", "action"].some((name) => params.has(name))) return;
    state.openComposer = params.get("action") === "new-task";
    const view = params.get("view");
    const task = Number(params.get("task"));
    const event = Number(params.get("event"));
    if (Number.isInteger(event) && event > 0) {
      state.view = "calendar";
      state.focusEvent = event;
    } else if (Number.isInteger(task) && task > 0) {
      state.view = "today";
      state.focusTask = task;
    } else if (VIEWS.includes(view)) {
      state.view = view;
    } else if (!params.has("action")) {
      state.view = "today";
    }
    history.replaceState(null, "", location.pathname + location.hash);
  }

  // The chosen start page; a deep link read right after wins over it.
  function applyStartPage() {
    state.view = START_PREF();
  }

  // Deep link /?task=<id> lands on Today; a task that is not on Today opens in Tâches.
  function focusTaskRow() {
    const id = state.focusTask;
    if (!id || state.view !== "today") return;
    const row = document.querySelector(`#pageView [data-task-id="${id}"]`);
    if (!row) return openTask(id, { replace: true });
    state.focusTask = null;
    highlightRow(row);
  }

  async function boot() {
    applyDisplayPrefs();
    applyStartPage();
    readDeepLink();
    try {
      state.user = await api("/api/me");
      await showApp();
    } catch (failure) {
      if (failure.unauthorized) showLogin();
      else showOffline(failure.message);
    }
  }

