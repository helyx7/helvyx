  // Beside the forms without a session, on a wide screen: the date as a picture.
  function loginDate() {
    const now = new Date();
    return `<div class="login-date" aria-hidden="true"><span class="login-day">${dateDigits(now)}</span><span class="login-month">${capitalize(dateText(now, { weekday: "long" }))}<br>${dateText(now, { month: "long", year: "numeric" })}</span><i class="art" data-art="hero"></i></div>`;
  }

  function showLogin(message = "") {
    if (state.timer) clearInterval(state.timer);
    if (state.offlineTimer) clearInterval(state.offlineTimer);
    if (state.stream) state.stream.close();
    state.user = null;
    backLayers.length = 0;
    sectionLayer = null;
    wantedPage = null;
    root.innerHTML = `
      <main class="login-shell">
        ${loginDate()}
        <form class="login-panel" id="loginForm" aria-labelledby="loginTitle">
          <div class="brand">
            <span class="brand-mark"></span>
            <span><span class="brand-name">Helvyx</span><span class="brand-caption">${t("Ton espace de travail personnel")}</span></span>
          </div>
          <h1 id="loginTitle">${t("Connexion")}</h1>
          <label class="login-field">${t("Nom d’utilisateur")}
            <input name="username" autocomplete="username" required autofocus>
          </label>
          <label class="login-field">${t("Mot de passe")}
            <input name="password" type="password" autocomplete="current-password" required>
          </label>
          <div class="login-error" id="loginError" role="alert">${esc(message)}</div>
          <button class="btn btn-primary" type="submit">${t("Ouvrir Helvyx")}</button>
          <div class="login-field">${t("Langue")}${languageSwitch()}</div>
        </form>
      </main>`;
    const form = document.getElementById("loginForm");
    form.addEventListener("submit", async (event) => {
      event.preventDefault();
      const button = form.querySelector("button[type=submit]");
      const error = document.getElementById("loginError");
      button.disabled = true;
      button.textContent = t("Connexion…");
      error.textContent = "";
      const values = new FormData(form);
      try {
        const result = await api("/api/login", {
          method: "POST",
          body: JSON.stringify({
            username: values.get("username"),
            password: values.get("password"),
          }),
        });
        state.user = { username: result.user };
        await showApp();
      } catch (failure) {
        if (failure.offline) {
          showOffline(failure.message);
          return;
        }
        error.textContent = failure.status === 400
          ? t("Nom d’utilisateur ou mot de passe incorrect.")
          : failure.message;
        button.disabled = false;
        button.textContent = t("Ouvrir Helvyx");
      }
    });
  }

  function setServerOnline(online) {
    state.serverOnline = online;
    if (!online && state.stream) {
      state.stream.close();
      state.stream = null;
    }
    const banner = document.getElementById("offlineBanner");
    if (banner) banner.hidden = online;
  }

  function showOffline(message) {
    if (state.timer) clearInterval(state.timer);
    if (state.stream) state.stream.close();
    state.stream = null;
    state.user = null;
    setServerOnline(false);
    root.innerHTML = `
      <main class="offline-shell">
        ${loginDate()}
        <section class="offline-panel" aria-labelledby="offlineTitle">
          <div class="brand-mark" aria-hidden="true"></div>
          <h1 id="offlineTitle">${t("Helvyx est hors ligne")}</h1>
          <p class="offline-lead">${t("Le serveur ne répond pas. Tes données y restent : rien n’a été supprimé.")}</p>
          <div class="offline-reason" id="offlineReason">${esc(message || t("L’app ne peut pas joindre le serveur pour le moment."))}</div>
          <div class="offline-steps">
            <strong>${t("À vérifier")}</strong>
            <ol>
              <li>${t("Si tu passes par Tailscale ou un VPN, vérifie qu’il est connecté sur cet appareil.")}</li>
              <li>${t("Vérifie que l’ordinateur qui héberge Helvyx est allumé.")}</li>
              <li>${t("Réessaie. Ensuite, l’écran Helvyx reviendra.")}</li>
            </ol>
          </div>
          <button class="btn btn-primary offline-retry" type="button" onclick="HelvyxUI.retryConnection(this)">${t("Réessayer")}</button>
          <p class="offline-note">${t("L’app garde son écran installable hors ligne, mais ne montre pas de données périmées.")}</p>
        </section>
      </main>`;
    if (state.offlineTimer) clearInterval(state.offlineTimer);
    state.offlineTimer = setInterval(() => retryConnection(), 60000);
  }

  async function retryConnection(button) {
    const previous = button?.textContent;
    // The app is still on screen: building it again each minute would lose what is being typed, and load everything.
    const onScreen = !button && state.user && LIVE_VIEWS.includes(state.view);
    if (button) {
      button.disabled = true;
      button.textContent = t("Vérification…");
    }
    try {
      const healthOptions = { cache: "no-store" };
      if (typeof AbortSignal !== "undefined" && typeof AbortSignal.timeout === "function") {
        healthOptions.signal = AbortSignal.timeout(5000);
      }
      const health = await fetch("/healthz", healthOptions);
      if (!health.ok) throw new Error(t("Le serveur répond, mais Helvyx n’est pas prêt."));
      const user = await api("/api/me");
      state.user = user;
      if (state.offlineTimer) clearInterval(state.offlineTimer);
      state.offlineTimer = null;
      if (onScreen) { sendStoredDecisions(); freshenNotes(); freshenEvent(); await refresh({ quiet: true }); } else await showApp();
      toast(t("Helvyx est reconnecté."));
    } catch (failure) {
      if (failure.unauthorized) {
        showLogin(t("Ta session a expiré. Connecte-toi à nouveau."));
        return;
      }
      setServerOnline(false);
      const reason = document.getElementById("offlineReason");
      if (reason) reason.textContent = failure.message || t("Le serveur ne répond toujours pas.");
      if (button) {
        button.disabled = false;
        button.textContent = previous || t("Réessayer");
      }
    }
  }

  function navButton(view, label, icon, extra = "", withCount = false) {
    // withCount: true = the view's own count, or a badge name (e.g. "overdue" on the phone Tâches tab).
    const badge = view === "trash" || withCount ? badgeHtml(typeof withCount === "string" ? withCount : view) : view === "settings" ? healthDotHtml() : "";
    return `<button class="nav-link" type="button" data-view="${view}" aria-current="${state.view === view ? "page" : "false"}" title="${label}" ${extra}>${icons[icon]}<span>${label}</span>${badge}</button>`;
  }

  // Count badges (nav). Hidden while the count is 0; every element with data-badge gets the same number.
  function badgeHtml(name) {
    return `<span class="nav-badge" data-badge="${name}" role="img" hidden></span>`;
  }

  function setBadge(name, count) {
    const value = Number(count) || 0;
    state.counts[name] = value;
    document.querySelectorAll(`[data-badge="${name}"]`).forEach((node) => {
      node.textContent = String(value);
      node.hidden = value === 0;
      if (name === "overdue") node.setAttribute("aria-label", t("{0} en retard", [value]));
      else node.setAttribute("aria-label", name === "inbox" ? plural(value, "nouvel élément", "nouveaux éléments") : plural(value, "élément") + (name === "trash" ? t(" dans la corbeille") : ""));
    });
  }

  // Fire-and-forget: keeps the Corbeille badge honest after actions made elsewhere. A 404 just leaves it blank.
  async function loadTrashCount() {
    const dashboard = await optionalApi("/api/dashboard").catch(() => null);
    if (dashboard) {
      setBadge("trash", dashboard.trash ?? dashboard.totals?.trash ?? 0);
      if (dashboard.inbox != null) setBadge("inbox", dashboard.inbox);
    }
  }

  // Discreet dot on Réglages while the hub has problems (détail: Réglages → État du hub).
  function healthDotHtml() {
    return `<span class="health-dot" data-health-dot hidden><span class="visually-hidden" data-health-label></span></span>`;
  }

  function setHealthDot(health) {
    const problems = health?.problems || [];
    state.healthProblems = problems.length;
    state.lastHealth = health;
    const danger = problems.some((p) => p.level === "error");
    const label = danger ? t(", erreur dans l’état du hub") : t(", à vérifier dans l’état du hub");
    document.querySelectorAll("[data-health-dot]").forEach((node) => {
      node.hidden = problems.length === 0;
      node.classList.toggle("is-danger", danger);
      node.classList.toggle("is-warn", !danger);
      const text = node.querySelector("[data-health-label]");
      if (text) text.textContent = label;
    });
  }

  function loadHealthDot() {
    optionalApi("/api/health").then((health) => { if (health) setHealthDot(health); }).catch(() => {});
  }

  // Open-task count for the nav badge: shown on every view, not only Aujourd'hui.
  function setTaskBadge(tasks) {
    setBadge("tasks", tasks.filter((task) => task.status === "open" || task.status === "late").length);
    setBadge("overdue", tasks.filter(isOverdue).length);
  }
  function loadTaskCount() {
    optionalApi("/api/tasks?view=all&recent_done=true").then((tasks) => { if (Array.isArray(tasks)) setTaskBadge(tasks); }).catch(() => {});
  }

  // Version of the running binary. The server sends it, so a deploy changes it without touching the interface.
  function versionPill() {
    return `<span class="version-pill" data-app-version title="${t("Version de ce serveur Helvyx")}" ${state.version ? "" : "hidden"}>${state.version ? `v${esc(state.version)}` : ""}</span>`;
  }
  function setVersion(version) {
    if (!version) return;
    state.version = version;
    document.querySelectorAll("[data-app-version]").forEach((node) => {
      node.textContent = `v${version}`;
      node.hidden = false;
    });
  }
  function loadVersion() {
    optionalApi("/api/config").then((config) => setVersion(config?.version)).catch(() => {});
  }

  async function showApp() {
    if (state.offlineTimer) clearInterval(state.offlineTimer);
    state.offlineTimer = null;
    setServerOnline(true);
    loadTaskCount();
    loadHealthDot();
    loadVersion();
    root.innerHTML = `
      <div class="app-shell">
        <a class="skip-link" href="#pageView">${t("Aller au contenu")}</a>
        <div class="app-main">
          <div class="page-main">
            <header class="topbar">
              <div class="brand"><span class="brand-mark"></span><span class="brand-name">Helvyx</span></div>
              <i class="art" data-art="top" aria-hidden="true"></i>
              <button class="btn" id="lookBtn" data-stretch="left" type="button" popovertarget="lookMenu" aria-label="${t("Style et thème")}">${icons.look}<span>${t("Thème")}</span></button>
              <button class="btn find" id="mobileSearchBtn" type="button" onclick="HelvyxUI.openPalette()" aria-label="${t("Rechercher ou aller à une page (Ctrl K)")}">${icons.search}<span>${t("Rechercher")}</span><kbd>Ctrl K</kbd></button>
              <button class="btn" id="mobileSyncBtn" data-sync type="button" onclick="HelvyxUI.syncAll(this)" aria-label="${t("Synchroniser")}">${icons.sync}<span>${t("Synchroniser")}</span></button>
              <button class="btn btn-primary" id="mobileAddBtn" type="button" onclick="HelvyxUI.primaryAction()" aria-label="${t("Nouveau")}">${icons.add}<span>${t("Nouveau")}</span></button>
            </header>
            <nav class="index" aria-label="${t("Navigation principale")}">
              ${navButton("today", t("Aujourd’hui"), "today", "", true)}
              ${navButton("tasks", t("Tâches"), "tasks", "", true)}
              ${navButton("calendar", t("Agenda"), "calendar")}
              ${navButton("inbox", t("Boîte"), "inbox", "", true)}
              ${navButton("notes", t("Notes & Docs"), "notes")}
              ${navButton("stats", t("Statistiques"), "stats")}
              ${navButton("trash", t("Corbeille"), "trash")}
              ${navButton("settings", t("Réglages"), "settings")}
            </nav>
            <div class="offline-banner" id="offlineBanner" role="status" hidden>
              <span><strong>${t("Serveur inaccessible.")}</strong> ${t("Vérifie ta connexion ou l’ordinateur qui héberge Helvyx.")}</span>
              <button class="btn btn-small" type="button" onclick="HelvyxUI.retryConnection(this)">${t("Réessayer")}</button>
            </div>
            <main><div class="page-view" id="pageView" tabindex="-1"><div class="skeleton" role="status" aria-busy="true"><span class="visually-hidden">${t("Chargement de Helvyx…")}</span></div></div></main>
            <footer class="foot">${versionPill()}<span>${esc(state.user?.username || t("Compte Helvyx"))}</span><button type="button" onclick="HelvyxUI.logout()">${t("Se déconnecter")}</button></footer>
          </div>
        </div>
        <nav class="mobile-nav" aria-label="${t("Navigation mobile")}">
          ${navButton("today", t("Aujourd’hui"), "today")}
          ${navButton("tasks", t("Tâches"), "tasks", "", "overdue")}
          ${navButton("calendar", t("Agenda"), "calendar")}
          ${navButton("inbox", t("Boîte"), "inbox", "", true)}
          <button type="button" data-more aria-label="${t("Plus de pages")}">${icons.more}<span>${t("Plus")}</span>${badgeHtml("trash")}${healthDotHtml()}</button>
        </nav>
        <dialog id="taskComposer" aria-labelledby="taskComposerTitle"></dialog>
        <dialog id="moreDialog" class="more-options" aria-label="${t("Autres pages")}"></dialog>
        <div class="look-menu" id="lookMenu" popover role="group" aria-label="${t("Style et thème")}">${lookMenu("menu")}</div>
        <div class="ptr" id="ptr" aria-hidden="true">${icons.sync}</div>
        <div class="toast" id="helvyxToast" role="status" aria-live="polite" popover="manual"></div>
      </div>`;

    root.querySelectorAll("[data-view]").forEach((button) => {
      button.addEventListener("click", () => navigate(button.dataset.view));
    });
    root.querySelector("[data-more]").addEventListener("click", openMoreMenu);
    bindLookMenu();
    setupPullToRefresh(root.querySelector(".app-main"));
    sectionObserver.observe(document.getElementById("pageView"), { childList: true, subtree: true, attributes: true, attributeFilter: ["class"] });
    setupSheetDrag(document.getElementById("moreDialog"));
    setupSheetDrag(document.getElementById("taskComposer"));
    document.getElementById("taskComposer").addEventListener("cancel", () => {});
    if (!state.networkListeners) {
      bindShortcuts();
      setupKeyboardFit();
      setInterval(() => { if (document.visibilityState === "visible") tickClock(); }, 30000);
      document.addEventListener("focusout", flushPendingRefresh);
      // In a crowded day the browser takes a block 32 px in view for visible. By keyboard only: a click must not move its target.
      document.addEventListener("focusin", ({ target }) => {
        const list = target.closest("[data-hours] ul");
        if (!list || !target.matches(":focus-visible")) return;
        const box = target.closest("li").getBoundingClientRect(), room = list.getBoundingClientRect();
        list.scrollLeft += Math.min(0, box.left - room.left) || Math.max(0, box.right - room.right);
      });
      document.addEventListener("close", flushPendingRefresh, true); // <dialog> close does not bubble
      window.addEventListener("pagehide", () => { flushNoteSave({ keepalive: true }); releaseNoteDrafts(); });
      // A page the browser keeps for Back holds its stream open. After six of them no request leaves for a minute.
      window.addEventListener("pagehide", () => state.stream?.close());
      window.addEventListener("pageshow", (event) => {
        if (!event.persisted || !state.user) return;
        openStream();
        refresh({ quiet: true });
        freshenNotes();
        freshenEvent();
      });
      document.addEventListener("visibilitychange", () => {
        if (document.visibilityState === "hidden") { flushNoteSave({ keepalive: true }); state.stream?.close(); }
        else if (state.user) {
          sendStoredDecisions();
          // What changed while hidden was not announced to this tab.
          if (state.serverOnline) openStream();
          refresh({ quiet: true });
          freshenNotes();
          freshenEvent();
        }
      });
      window.addEventListener("offline", () => setServerOnline(false));
      window.addEventListener("online", () => retryConnection());
      setInterval(keepNoteDrafts, 20000);
      state.networkListeners = true;
    }
    if (adoptNoteDrafts()) flushNoteSave();

    delete root.dataset.currentView; // opening the app is not a view switch: no transition
    navigate(state.view || "today");
    if (state.openComposer) {
      state.openComposer = false;
      openTaskComposer();
    }
    sendStoredDecisions();
    if (state.timer) clearInterval(state.timer);
    state.timer = setInterval(() => {
      if (document.visibilityState === "visible") {
        if (state.serverOnline) {
          refresh({ quiet: true, background: true });
        } else {
          retryConnection();
        }
      }
    }, 60000);
    openStream();
  }

  function openStream() {
    if (state.stream) state.stream.close();
    state.stream = null;
    // Over plain HTTP a browser keeps six connections per server: only a visible tab holds one (#113).
    // The server sends the reminders itself (ntfy, desktop), so none waits on this stream.
    if (document.visibilityState === "hidden") return;
    const stream = new EventSource("/api/stream");
    state.stream = stream;
    stream.addEventListener("error", () => setServerOnline(false));
    stream.addEventListener("open", () => setTimeout(() => { if (state.stream === stream) state.reopenWait = 0; }, 10000), { once: true });
    state.stream.addEventListener("refresh", () => {
      refresh({ quiet: true, background: true });
      freshenNotes();
      freshenEvent();
    });
  }

  // After an outage: at once the first time, then after 2 s, then 4 s, while the stream keeps failing. An attempt that comes
  // too early is put off, not dropped: the page would look online without a stream.
  function reopenStream() {
    if (state.reopenTimer) return;
    const wait = state.reopenWait || 0;
    state.reopenWait = Math.min(4000, wait * 2 || 2000);
    state.reopenTimer = setTimeout(() => {
      state.reopenTimer = null;
      if (!state.user || state.stream) return;
      openStream();
      const stream = state.stream;
      // What changed meanwhile was not announced. Read at once, a stream that opens and ends would loop.
      stream?.addEventListener("open", () => setTimeout(() => { if (state.stream === stream) { refresh({ quiet: true }); freshenNotes(); freshenEvent(); } }, 1000), { once: true });
    }, wait);
  }

  // Pull down at the top of the page: sync, then refresh. Passive listeners, so normal scrolling is never blocked.
  function setupPullToRefresh(main) {
    const indicator = document.getElementById("ptr");
    const threshold = 48; // px of indicator travel; the finger moves twice as far
    let startX = null;
    let startY = null;
    let distance = 0;
    const show = (px) => {
      indicator.style.setProperty("--pull", `${px}px`);
      indicator.style.setProperty("--ratio", String(Math.min(1, px / threshold)));
      indicator.classList.toggle("is-ready", px >= threshold);
      paintCooldown();
    };
    // A scrollable element under the finger (textarea, code block, list) keeps its own gesture.
    const insideInnerScroller = (target) => {
      for (let el = target; el && el !== main; el = el.parentElement) {
        if (el.scrollHeight > el.clientHeight + 1 && /(auto|scroll)/.test(getComputedStyle(el).overflowY)) return true;
      }
      return false;
    };
    main.addEventListener("touchstart", (event) => {
      const blocked = state.ptrBusy || event.touches.length !== 1 || main.scrollTop > 0
        || document.querySelector("dialog[open]") || document.activeElement?.matches?.("input, textarea, select")
        || insideInnerScroller(event.target);
      startX = blocked ? null : event.touches[0].clientX;
      startY = blocked ? null : event.touches[0].clientY;
      distance = 0;
    }, { passive: true });
    main.addEventListener("touchmove", (event) => {
      if (startY === null) return;
      const dx = event.touches[0].clientX - startX;
      const dy = event.touches[0].clientY - startY;
      // Abandon on a sideways or upward gesture, or once the page has scrolled. Pull only when down beats sideways.
      if (main.scrollTop > 0 || dy <= 0 || Math.abs(dx) >= dy) {
        startY = null;
        show(0);
        return;
      }
      distance = Math.min(dy / 2, threshold * 2);
      show(distance);
    }, { passive: true });
    const end = () => {
      const ready = startY !== null && distance >= threshold;
      startY = null;
      if (ready) pullToRefresh(indicator);
      else show(0);
    };
    main.addEventListener("touchend", end, { passive: true });
    // The browser cancels a touch when it takes the gesture over: that is never a pull, so only reset.
    main.addEventListener("touchcancel", () => {
      startY = null;
      show(0);
    }, { passive: true });
  }

  async function pullToRefresh(indicator) {
    const wait = cooldownLeft();
    if (wait) {
      toast(cooldownMessage(wait));
      indicator.classList.remove("is-ready");
      indicator.style.setProperty("--pull", "0px");
      indicator.style.setProperty("--ratio", "0");
      return;
    }
    state.ptrBusy = true;
    indicator.classList.remove("is-ready");
    indicator.classList.add("is-loading");
    indicator.style.setProperty("--pull", "48px"); // parks the indicator where a completed pull left it
    indicator.style.setProperty("--ratio", "1");
    try {
      if (!state.serverOnline) throw new Error(t("Serveur inaccessible : impossible d’actualiser pour le moment."));
      startCooldown();
      try {
        await api("/api/sync", { method: "POST" });
      } catch (failure) {
        if (failure.status !== 409) clearCooldown(); // a failed reload can be retried at once
        if (failure.status !== 409) throw failure; // 409 : une synchro tourne déjà, on affiche ce qui est là
      }
      await refresh();
    } catch (failure) {
      toast(failure.message);
    } finally {
      state.ptrBusy = false;
      indicator.classList.remove("is-loading");
      indicator.style.setProperty("--pull", "0px");
      indicator.style.setProperty("--ratio", "0");
    }
  }

