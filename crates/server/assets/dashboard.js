(() => {
  "use strict";

  const root = document.getElementById("root");
  const state = {
    user: null,
    view: "today",
    timer: null,
    stream: null,
    offlineTimer: null,
    toastTimer: null,
    networkListeners: false,
    serverOnline: true,
    categories: null,
    events: [],
    documents: [],
    documentKind: "all",
    taskFilter: "active",
    taskQuery: "",
    pastEvents: null, // inbox of past events (null: endpoint missing on this server)
    pastEventIds: new Set(),
    focusTask: null,
    openComposer: false, // /?action=new-task: open the task form once the app is shown
    quietRefresh: false,
    pendingAction: null,
    refreshSeq: 0,
    taskFilters: { priority: "", category: "", tag: "" },
    taskMode: null,
    agendaWeek: null,
    agendaMode: null,
    agendaShowHidden: false,
    focusEvent: null,
    settingsSection: null, // Réglages: open section (null: the menu on phone, "Général" on desktop)
    tagList: [],
    apiCaps: {},
    refreshPending: false,
    healthProblems: 0, // count from /api/health, drives where Réglages opens
    taskIndex: new Map(), // tasks as last rendered, read by the edit form
    ptrBusy: false,
    counts: { trash: 0, inbox: 0 },
    version: "", // version of the running binary, from /api/config
  };
  const UNDO_DELAY = 5000;
  const LIVE_VIEWS = ["today", "tasks", "calendar", "settings", "trash"];
  const START_PREF = () => (["today", "tasks", "calendar", "inbox"].includes(readPref("start", "today")) ? readPref("start", "today") : "today");
  const VIEWS = ["today", "tasks", "calendar", "inbox", "documents", "notes", "stats", "trash", "settings"];
  const PWA_CACHE_VERSION = "helvyx-shell-v22";

  const icons = {
    helvyx: '<svg viewBox="8 8 48 48" aria-hidden="true"><path fill="#f2f2f2" d="M12 12H20V24A4 4 0 0 0 24 28H40A12 12 0 0 1 52 40V52H44V40A4 4 0 0 0 40 36H24A12 12 0 0 1 12 24Z"/><path fill="#ff5268" d="M44 12H52V29.42A16 16 0 0 0 44 24.51ZM20 52H12V34.58A16 16 0 0 0 20 39.49Z"/></svg>',
    today: '<svg viewBox="0 0 24 24" fill="none" aria-hidden="true"><rect x="3.5" y="4.5" width="17" height="16" rx="2.5" stroke="currentColor" stroke-width="1.7"/><path d="M7.5 2.8v3.4M16.5 2.8v3.4M3.8 9h16.4M8 13h3M8 16.5h6" stroke="currentColor" stroke-width="1.7" stroke-linecap="round"/></svg>',
    tasks: '<svg viewBox="0 0 24 24" fill="none" aria-hidden="true"><path d="m4 6.5 1.7 1.7L8.5 5M11 6.5h9M4 13l1.7 1.7 2.8-3.2M11 13h9M4 19l1.7 1.7 2.8-3.2M11 19h9" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"/></svg>',
    calendar: '<svg viewBox="0 0 24 24" fill="none" aria-hidden="true"><rect x="3.5" y="4.5" width="17" height="16" rx="2.5" stroke="currentColor" stroke-width="1.7"/><path d="M7.5 2.8v3.4M16.5 2.8v3.4M3.8 9h16.4M8 12.5h2M14 12.5h2M8 16h2" stroke="currentColor" stroke-width="1.7" stroke-linecap="round"/></svg>',
    inbox: '<svg viewBox="0 0 24 24" fill="none" aria-hidden="true"><path d="M4.2 5.5h15.6v13H4.2z" stroke="currentColor" stroke-width="1.7" stroke-linejoin="round"/><path d="M4.5 13h4l1.2 2h4.6l1.2-2h4" stroke="currentColor" stroke-width="1.7" stroke-linejoin="round"/></svg>',
    documents: '<svg viewBox="0 0 24 24" fill="none" aria-hidden="true"><path d="M6 3.5h8l4 4v13H6z" stroke="currentColor" stroke-width="1.7" stroke-linejoin="round"/><path d="M14 3.8v4h4M9 12h6M9 15.5h6" stroke="currentColor" stroke-width="1.7" stroke-linecap="round"/></svg>',
    notes: '<svg viewBox="0 0 24 24" fill="none" aria-hidden="true"><path d="M5 4h14v16H5zM8 8h8M8 11.5h8M8 15h5" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"/><path d="m15.2 18.5 4.1-4.1" stroke="currentColor" stroke-width="1.7" stroke-linecap="round"/></svg>',
    settings: '<svg viewBox="0 0 24 24" fill="none" aria-hidden="true"><path d="M12 8.5a3.5 3.5 0 1 0 0 7 3.5 3.5 0 0 0 0-7Z" stroke="currentColor" stroke-width="1.7"/><path d="m19.4 13.5 1.1.8-1.4 2.4-1.3-.5a7.5 7.5 0 0 1-1.7 1l-.2 1.4h-2.8l-.2-1.4a7.5 7.5 0 0 1-1.7-1l-1.3.5-1.4-2.4 1.1-.8a7 7 0 0 1 0-2l-1.1-.8 1.4-2.4 1.3.5a7.5 7.5 0 0 1 1.7-1l.2-1.4h2.8l.2 1.4a7.5 7.5 0 0 1 1.7 1l1.3-.5 1.4 2.4-1.1.8a7 7 0 0 1 0 2Z" transform="translate(-1.7 -1.5)" stroke="currentColor" stroke-width="1.4" stroke-linejoin="round"/></svg>',
    stats: '<svg viewBox="0 0 24 24" fill="none" aria-hidden="true"><path d="M4 20V4.5M4 20h16" stroke="currentColor" stroke-width="1.7" stroke-linecap="round"/><path d="M8.5 16v-4M12.5 16V8M16.5 16v-6" stroke="currentColor" stroke-width="1.9" stroke-linecap="round"/></svg>',
    more: '<svg viewBox="0 0 24 24" fill="none" aria-hidden="true"><circle cx="5" cy="12" r="1.2" fill="currentColor"/><circle cx="12" cy="12" r="1.2" fill="currentColor"/><circle cx="19" cy="12" r="1.2" fill="currentColor"/></svg>',
    add: '<svg viewBox="0 0 24 24" fill="none" aria-hidden="true"><path d="M12 5v14M5 12h14" stroke="currentColor" stroke-width="1.9" stroke-linecap="round"/></svg>',
    sync: '<svg viewBox="0 0 24 24" fill="none" aria-hidden="true"><path d="M20 7v5h-5M4 17v-5h5" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"/><path d="M6.2 9a6.5 6.5 0 0 1 10.9-2L20 9M4 15l2.9 2a6.5 6.5 0 0 0 10.9-2" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"/></svg>',
    check: '<svg viewBox="0 0 24 24" fill="none" aria-hidden="true"><path d="m5 12.5 4.3 4L19 7" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"/></svg>',
    search: '<svg viewBox="0 0 24 24" fill="none" aria-hidden="true"><circle cx="10.8" cy="10.8" r="6.8" stroke="currentColor" stroke-width="1.7"/><path d="m16 16 4.5 4.5" stroke="currentColor" stroke-width="1.7" stroke-linecap="round"/></svg>',
    close: '<svg viewBox="0 0 24 24" fill="none" aria-hidden="true"><path d="m6 6 12 12M18 6 6 18" stroke="currentColor" stroke-width="1.8" stroke-linecap="round"/></svg>',
    chevronUp: '<svg viewBox="0 0 24 24" fill="none" aria-hidden="true"><path d="m6 15 6-6 6 6" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"/></svg>',
    chevronDown: '<svg viewBox="0 0 24 24" fill="none" aria-hidden="true"><path d="m6 9 6 6 6-6" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"/></svg>',
    chevronLeft: '<svg viewBox="0 0 24 24" fill="none" aria-hidden="true"><path d="m15 6-6 6 6 6" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"/></svg>',
    chevronRight: '<svg viewBox="0 0 24 24" fill="none" aria-hidden="true"><path d="m9 6 6 6-6 6" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"/></svg>',
    pin: '<svg viewBox="0 0 24 24" fill="none" aria-hidden="true"><path d="M12 21s-6.5-5.6-6.5-11a6.5 6.5 0 0 1 13 0c0 5.4-6.5 11-6.5 11Z" stroke="currentColor" stroke-width="1.7" stroke-linejoin="round"/><circle cx="12" cy="10" r="2.2" stroke="currentColor" stroke-width="1.7"/></svg>',
    bell: '<svg viewBox="0 0 24 24" fill="none" aria-hidden="true"><path d="M6.5 16.5V11a5.5 5.5 0 0 1 11 0v5.5l1.5 1.8H5z" stroke="currentColor" stroke-width="1.7" stroke-linejoin="round"/><path d="M10 20.5a2.2 2.2 0 0 0 4 0" stroke="currentColor" stroke-width="1.7" stroke-linecap="round"/></svg>',
    bellOff: '<svg viewBox="0 0 24 24" fill="none" aria-hidden="true"><path d="M8 7.2A5.5 5.5 0 0 1 17.5 11v4.2M17 18.3H5l1.5-1.8V11c0-.6.1-1.2.3-1.8" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"/><path d="M10 20.5a2.2 2.2 0 0 0 4 0M4 4l16 16" stroke="currentColor" stroke-width="1.7" stroke-linecap="round"/></svg>',
    clock: '<svg viewBox="0 0 24 24" fill="none" aria-hidden="true"><circle cx="12" cy="12" r="8.2" stroke="currentColor" stroke-width="1.7"/><path d="M12 7.5V12l3 2" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"/></svg>',
    alert: '<svg viewBox="0 0 24 24" fill="none" aria-hidden="true"><path d="M12 4 21 19.5H3z" stroke="currentColor" stroke-width="1.7" stroke-linejoin="round"/><path d="M12 10v4.2" stroke="currentColor" stroke-width="1.8" stroke-linecap="round"/><circle cx="12" cy="17" r="1" fill="currentColor"/></svg>',
    trash: '<svg viewBox="0 0 24 24" fill="none" aria-hidden="true"><path d="M4.5 6.5h15M9.5 6.5V4.8h5v1.7M6.5 6.5l.9 13h9.2l.9-13M10 10.5v6M14 10.5v6" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"/></svg>',
    logout: '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M9 4H6a2 2 0 0 0-2 2v12a2 2 0 0 0 2 2h3"/><path d="M16 8l4 4-4 4"/><path d="M20 12H9"/></svg>',
    moon: '<svg viewBox="0 0 24 24" fill="none" aria-hidden="true"><path d="M19.5 14.6A7.8 7.8 0 0 1 9.4 4.5a7.8 7.8 0 1 0 10.1 10.1Z" stroke="currentColor" stroke-width="1.7" stroke-linejoin="round"/></svg>',
  };

  const esc = (value) =>
    String(value ?? "").replace(/[&<>"']/g, (character) => ({
      "&": "&amp;",
      "<": "&lt;",
      ">": "&gt;",
      '"': "&quot;",
      "'": "&#39;",
    })[character]);

  // Only web links become <a>: javascript:, file: or data: URLs from a source are shown as text.
  const sourceLink = (url) => /^https?:\/\//i.test(String(url ?? ""))
    ? `<a href="${esc(url)}" target="_blank" rel="noreferrer">Ouvrir la source</a>`
    : `<span>${esc(url)}</span>`;
  const ITEM_KIND_LABELS = { task: "Tâche", event: "Événement", assignment: "Devoir", note: "Note", document: "Document", mail: "Mail", message: "Message" };
  const kindLabel = (kind) => ITEM_KIND_LABELS[kind] || kind || "";

  // Like api(), but a missing endpoint (older server) returns null instead of failing the page.
  // Only a 404 is swallowed; any other error is rethrown so the page shows its error state.
  async function optionalApi(path) {
    try {
      return await api(path);
    } catch (failure) {
      // Missing route on an older server: 404 (no resource), 405 (method not routed yet), 501.
      if ([404, 405, 501].includes(failure.status)) return null;
      throw failure;
    }
  }

  async function api(path, options = {}) {
    const headers = { ...(options.headers || {}) };
    if (options.body !== undefined) headers["Content-Type"] = "application/json";
    let response;
    try {
      response = await fetch(path, {
        credentials: "same-origin",
        ...options,
        headers,
      });
    } catch (cause) {
      const failure = new Error("Le serveur Helvyx ne répond pas. Vérifie Tailscale et que l’hôte est allumé.");
      failure.offline = true;
      failure.cause = cause;
      setServerOnline(false);
      throw failure;
    }
    if ([502, 503, 504].includes(response.status)) {
      const failure = new Error("Le serveur Helvyx ne répond pas. Vérifie Tailscale et que l’hôte est allumé.");
      failure.offline = true;
      setServerOnline(false);
      throw failure;
    }
    setServerOnline(true);
    if (response.status === 401) {
      const failure = new Error("La session a expiré. Connecte-toi à nouveau.");
      failure.unauthorized = true;
      if (state.user) showLogin(failure.message);
      throw failure;
    }
    const contentType = response.headers.get("content-type") || "";
    const payload = contentType.includes("json")
      ? await response.json()
      : await response.text();
    if (!response.ok) {
      const failure = new Error(
        typeof payload === "object" && payload?.error
          ? payload.error
          : `La demande a échoué (${response.status}). Réessaie.`,
      );
      failure.status = response.status;
      throw failure;
    }
    return payload;
  }

  // One pending undo at a time. A toast with the same key (another removal in the same list) merges into it;
  // any other toast commits the pending action first, so its change is kept, not silently lost.
  let pendingUndo = null;
  function commitPendingUndo() {
    const pending = pendingUndo;
    if (!pending) return;
    pendingUndo = null;
    pending.commit?.();
  }
  // The toast is a manual popover, so it sits in the top layer above an open <dialog> (the task sheet). Without popover support it stays a normal fixed element.
  const toastOpen = (node) => Boolean(node.showPopover) && node.matches(":popover-open");
  function hideToastNode(node) {
    node.classList.remove("is-visible");
    setTimeout(() => {
      if (!node.classList.contains("is-visible") && toastOpen(node)) node.hidePopover();
    }, 200); // after the fade
  }
  function toast(message, action = null) {
    const node = document.getElementById("helvyxToast");
    if (!node) return;
    const merge = Boolean(action?.key) && pendingUndo?.key === action.key;
    if (!merge) commitPendingUndo();
    node.textContent = "";
    const text = document.createElement("span");
    text.textContent = message;
    node.append(text);
    node.classList.toggle("has-action", Boolean(action));
    let pending = null;
    if (action) {
      pending = { key: action.key ?? null, commit: action.commit ?? null };
      pendingUndo = pending;
      const button = document.createElement("button");
      button.type = "button";
      button.className = "toast-action";
      button.textContent = action.label;
      button.addEventListener("click", () => {
        hideToastNode(node);
        if (pendingUndo === pending) pendingUndo = null;
        action.run();
      }, { once: true });
      node.append(button);
    }
    node.classList.add("is-visible");
    if (node.showPopover && !toastOpen(node)) node.showPopover();
    node.classList.remove("is-counting");
    if (action) {
      node.style.setProperty("--toast-ms", `${UNDO_DELAY}ms`);
      void node.offsetWidth; // restarts the countdown when one undo toast replaces another
      node.classList.add("is-counting");
    }
    clearTimeout(state.toastTimer);
    state.toastTimer = setTimeout(() => {
      hideToastNode(node);
      // Expired: the action button leaves the DOM, so it cannot be reached by keyboard while hidden.
      if (action) {
        node.querySelector(".toast-action")?.remove();
        node.classList.remove("has-action", "is-counting");
        if (pendingUndo === pending) commitPendingUndo();
      }
    }, action ? UNDO_DELAY : 3400);
  }
  // Leaving the page must not drop a removal that is still inside its undo window.
  document.addEventListener("visibilitychange", () => { if (document.hidden) commitPendingUndo(); });
  window.addEventListener("pagehide", commitPendingUndo);

  // One empty state: a title, a hint, and at most one action. Returns an element so callers can append it.
  // Use it instead of hand-written markup, so every empty view says what to do next.
  function emptyState(title, hint, actionLabel = "", onAction = null) {
    const box = document.createElement("div");
    box.className = "empty-state";
    const heading = document.createElement("strong");
    heading.textContent = title;
    const text = document.createElement("p");
    text.textContent = hint;
    box.append(heading, text);
    if (actionLabel && onAction) {
      const button = document.createElement("button");
      button.type = "button";
      button.className = "btn btn-small empty-action";
      button.textContent = actionLabel;
      button.addEventListener("click", onAction);
      box.append(button);
    }
    return box;
  }

  // String-template variant of emptyState: the handler waits in a bounded map and a delegated click runs it.
  const emptyActions = new Map();
  function emptyHtml(title, hint, actionLabel = "", onAction = null, icon = "", extraClass = "") {
    let key = "";
    if (actionLabel && onAction) {
      key = `e${Date.now().toString(36)}${Math.random().toString(36).slice(2, 8)}`;
      emptyActions.set(key, onAction);
      if (emptyActions.size > 50) emptyActions.delete(emptyActions.keys().next().value);
    }
    return `<div class="empty-state${extraClass ? ` ${extraClass}` : ""}">${icon}<strong>${esc(title)}</strong><p>${esc(hint)}</p>${key ? `<button class="btn btn-small empty-action" type="button" data-empty-action="${key}">${esc(actionLabel)}</button>` : ""}</div>`;
  }
  document.addEventListener("click", (event) => {
    const button = event.target.closest?.("[data-empty-action]");
    if (!button) return;
    const run = emptyActions.get(button.dataset.emptyAction);
    emptyActions.delete(button.dataset.emptyAction);
    run?.();
  });

  // French plural: plural(1, "élément") -> "1 élément", plural(3, "élément") -> "3 éléments".
  function plural(count, singular, pluralForm = `${singular}s`) {
    const n = Number(count) || 0;
    return `${n} ${n <= 1 ? singular : pluralForm}`;
  }

  // Skeleton only when a view opens, and only if loading takes over 200 ms: a fast render never flashes it.
  // Callers run inside refresh(), whose finally clears the timer, so if it fires the view is still loading.
  // Background refreshes re-render in place.
  let skeletonTimer = null;
  // Shapes match the view they stand in for: rows (lists), cards (documents, stats), today (three cells then rows).
  const SKELETON_BLOCKS = {
    rows: '<span class="skeleton-row"></span>'.repeat(5),
    cards: '<div class="skeleton-grid"><span class="skeleton-card"></span><span class="skeleton-card"></span><span class="skeleton-card"></span></div>',
    today: '<div class="skeleton-grid is-today"><span class="skeleton-cell"></span><span class="skeleton-cell"></span><span class="skeleton-cell"></span></div><span class="skeleton-row"></span><span class="skeleton-row"></span><span class="skeleton-row"></span>',
  };
  function showSkeleton(page, label, shape = "rows") {
    if (state.quietRefresh) return;
    clearTimeout(skeletonTimer);
    skeletonTimer = setTimeout(() => {
      skeletonTimer = null;
      if (page.isConnected) {
        page.innerHTML = `<div class="skeleton-shape" role="status" aria-busy="true"><span class="visually-hidden">${label}…</span>${SKELETON_BLOCKS[shape] || SKELETON_BLOCKS.rows}</div>`;
      }
    }, 200);
  }

  const TEXT_FIELDS = 'input:not([type="checkbox"]):not([type="radio"]):not([type="button"]):not([type="submit"]), textarea, select';

  // True while the user is in the middle of something a re-render would destroy.
  function userIsEditing() {
    const view = document.getElementById("pageView");
    if (!view) return false;
    const active = document.activeElement;
    // A field hidden with its form keeps focus for a moment: only a visible field counts.
    if (active && view.contains(active) && active.matches(TEXT_FIELDS) && active.getClientRects().length) return true;
    if (view.querySelector(".reschedule-form:not([hidden]), form[data-dirty]")) return true;
    return Boolean(document.querySelector("dialog[open]"));
  }

  function showLogin(message = "") {
    if (state.timer) clearInterval(state.timer);
    if (state.offlineTimer) clearInterval(state.offlineTimer);
    if (state.stream) state.stream.close();
    state.user = null;
    root.innerHTML = `
      <main class="login-shell">
        <form class="login-panel" id="loginForm" aria-labelledby="loginTitle">
          <div class="brand">
            <span class="brand-mark">${icons.helvyx}</span>
            <span><span class="brand-name">Helvyx</span><span class="brand-caption">Ton espace de travail personnel</span></span>
          </div>
          <h1 id="loginTitle">Heureux de te revoir.</h1>
          <p>Connecte-toi pour retrouver tes cours, tâches et documents.</p>
          <label class="login-field">Nom d'utilisateur
            <input name="username" autocomplete="username" required autofocus>
          </label>
          <label class="login-field">Mot de passe
            <input name="password" type="password" autocomplete="current-password" required>
          </label>
          <div class="login-error" id="loginError" role="alert">${esc(message)}</div>
          <button class="btn btn-primary" type="submit">Ouvrir Helvyx</button>
        </form>
      </main>`;
    const form = document.getElementById("loginForm");
    form.addEventListener("submit", async (event) => {
      event.preventDefault();
      const button = form.querySelector("button[type=submit]");
      const error = document.getElementById("loginError");
      button.disabled = true;
      button.textContent = "Connexion…";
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
        error.textContent = failure.message.includes("identifiants")
          ? "Nom d'utilisateur ou mot de passe incorrect."
          : failure.message;
        button.disabled = false;
        button.textContent = "Ouvrir Helvyx";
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
        <section class="offline-panel" aria-labelledby="offlineTitle">
          <div class="offline-mark" aria-hidden="true">${icons.helvyx}</div>
          <p class="offline-kicker">Connexion à la maison</p>
          <h1 id="offlineTitle">Helvyx est hors ligne</h1>
          <p class="offline-lead">Le serveur ne répond pas. Tes données restent sur le serveur à la maison; rien n’a été supprimé.</p>
          <div class="offline-reason" id="offlineReason">${esc(message || "L’app ne peut pas joindre le serveur pour le moment.")}</div>
          <div class="offline-steps">
            <strong>À vérifier sur ton Android</strong>
            <ol>
              <li>Ouvre <b>Tailscale</b> sur ton téléphone et vérifie « Connected ».</li>
              <li>Vérifie que l’ordinateur ou le Raspberry Pi qui héberge Helvyx est allumé.</li>
              <li>Réessaie. Ensuite, l’écran Helvyx reviendra.</li>
            </ol>
          </div>
          <button class="btn btn-primary offline-retry" type="button" onclick="HelvyxUI.retryConnection(this)">Réessayer</button>
          <p class="offline-note">L’app garde son écran installable hors ligne, mais ne montre pas de données périmées.</p>
        </section>
      </main>`;
    if (state.offlineTimer) clearInterval(state.offlineTimer);
    state.offlineTimer = setInterval(() => retryConnection(), 60000);
  }

  async function retryConnection(button) {
    const previous = button?.textContent;
    if (button) {
      button.disabled = true;
      button.textContent = "Vérification…";
    }
    try {
      const healthOptions = { cache: "no-store" };
      if (typeof AbortSignal !== "undefined" && typeof AbortSignal.timeout === "function") {
        healthOptions.signal = AbortSignal.timeout(5000);
      }
      const health = await fetch("/healthz", healthOptions);
      if (!health.ok) throw new Error("Le serveur répond, mais Helvyx n’est pas prêt.");
      const user = await api("/api/me");
      state.user = user;
      if (state.offlineTimer) clearInterval(state.offlineTimer);
      state.offlineTimer = null;
      await showApp();
      toast("Helvyx est reconnecté.");
    } catch (failure) {
      if (failure.unauthorized) {
        showLogin("Ta session a expiré. Connecte-toi à nouveau.");
        return;
      }
      setServerOnline(false);
      const reason = document.getElementById("offlineReason");
      if (reason) reason.textContent = failure.message || "Le serveur ne répond toujours pas.";
      if (button) {
        button.disabled = false;
        button.textContent = previous || "Réessayer";
      }
    }
  }

  function navButton(view, label, icon, extra = "", withCount = false) {
    // withCount: true = the view's own count, or a badge name (e.g. "overdue" on the phone Tâches tab).
    const badge = view === "trash" || withCount ? badgeHtml(typeof withCount === "string" ? withCount : view) : view === "settings" ? healthDotHtml() : "";
    return `<button class="nav-link" type="button" data-view="${view}" aria-current="${state.view === view ? "page" : "false"}" ${extra}>${icons[icon]}<span>${label}</span>${badge}</button>`;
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
      if (name === "overdue") node.setAttribute("aria-label", `${value} en retard`);
      else node.setAttribute("aria-label", name === "inbox" ? plural(value, "nouvel élément", "nouveaux éléments") : plural(value, "élément") + (name === "trash" ? " dans la corbeille" : ""));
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
    const danger = problems.some((p) => p.level === "error");
    const label = danger ? ", erreur dans l’état du hub" : ", à vérifier dans l’état du hub";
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
    return `<span class="version-pill" data-app-version title="Version de ce serveur Helvyx" ${state.version ? "" : "hidden"}>${state.version ? `v${esc(state.version)}` : ""}</span>`;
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
        <a class="skip-link" href="#pageView">Aller au contenu</a>
        <aside class="side-rail" aria-label="Navigation principale">
          <div class="brand">
            <span class="brand-mark">${icons.helvyx}</span>
            <span class="brand-name">Helvyx</span>
          </div>
          <div class="nav-section">
            <div class="nav-label">Organiser</div>
            ${navButton("today", "Aujourd'hui", "today", "", true)}
            ${navButton("tasks", "Tâches", "tasks", "", true)}
            ${navButton("calendar", "Agenda", "calendar")}
            ${navButton("inbox", "Boîte de réception", "inbox", "", true)}
          </div>
          <div class="nav-section">
            <div class="nav-label">Retrouver</div>
            ${navButton("documents", "Documents", "documents")}
            ${navButton("notes", "Notes", "notes")}
            ${navButton("stats", "Statistiques", "stats")}
            ${navButton("trash", "Corbeille", "trash")}
            ${navButton("settings", "Réglages", "settings")}
          </div>
          <button class="palette-trigger" type="button" onclick="HelvyxUI.openPalette()" aria-label="Rechercher ou aller à une page (Ctrl K)">${icons.search}<span class="palette-trigger-label">Rechercher…</span><kbd>Ctrl K</kbd></button>
          <div class="nav-spacer"></div>
          <div class="sidebar-foot">
            <div class="account-line">
              <span class="account-avatar" aria-hidden="true">${esc((state.user?.username || "H").slice(0, 1).toUpperCase())}</span>
              <span class="account-copy">
                <span class="account-name">${esc(state.user?.username || "Compte Helvyx")}</span>
                <span class="account-status">Données synchronisées chez toi</span>
              </span>
              <button class="logout-button" type="button" aria-label="Se déconnecter" title="Se déconnecter" onclick="HelvyxUI.logout()">${icons.logout}</button>
            </div>
            ${versionPill()}
          </div>
        </aside>
        <header class="mobile-topbar">
          <div class="brand">
            <span class="brand-mark">${icons.helvyx}</span>
            <span class="brand-name">Helvyx</span>
          </div>
          <span class="topbar-actions">
            <button class="btn btn-icon btn-quiet" type="button" onclick="HelvyxUI.openPalette()" aria-label="Rechercher">${icons.search}<span>Rechercher</span></button>
            <button class="btn btn-icon btn-quiet mobile-sync-btn" id="mobileSyncBtn" type="button" onclick="HelvyxUI.syncAll(this)" aria-label="Synchroniser">${icons.sync}<span>Synchroniser</span></button>
            <button class="btn btn-primary btn-small" id="topbarPrimary" type="button" onclick="HelvyxUI.primaryAction()">${icons.add}<span>Nouvelle tâche</span></button>
          </span>
        </header>
        <main class="app-main">
          <div class="offline-banner" id="offlineBanner" role="status" hidden>
            <span><strong>Serveur inaccessible.</strong> Vérifie Tailscale ou l’ordinateur qui héberge Helvyx.</span>
            <button class="btn btn-small" type="button" onclick="HelvyxUI.retryConnection(this)">Réessayer</button>
          </div>
          <div class="page-main"><div class="page-view" id="pageView" tabindex="-1"><div class="skeleton" role="status" aria-busy="true"><span class="visually-hidden">Chargement de Helvyx…</span></div></div></div>
        </main>
        <button class="quick-fab" type="button" onclick="HelvyxUI.openTaskComposer()" aria-label="Nouvelle tâche" title="Nouvelle tâche">${icons.add}</button>
        <nav class="mobile-nav" aria-label="Navigation mobile">
          ${navButton("today", "Aujourd'hui", "today")}
          ${navButton("tasks", "Tâches", "tasks", "", "overdue")}
          ${navButton("calendar", "Agenda", "calendar")}
          ${navButton("inbox", "Boîte", "inbox", "", true)}
          <button type="button" data-more aria-label="Plus de pages">${icons.more}<span>Plus</span>${badgeHtml("trash")}${healthDotHtml()}</button>
        </nav>
        <dialog id="taskComposer" aria-labelledby="taskComposerTitle"></dialog>
        <dialog id="moreDialog" class="more-options" aria-label="Autres pages"></dialog>
        <div class="ptr" id="ptr" aria-hidden="true">${icons.sync}</div>
        <div class="toast" id="helvyxToast" role="status" aria-live="polite" popover="manual"></div>
      </div>`;

    root.querySelectorAll("[data-view]").forEach((button) => {
      button.addEventListener("click", () => navigate(button.dataset.view));
    });
    root.querySelector("[data-more]").addEventListener("click", openMoreMenu);
    setupPullToRefresh(root.querySelector(".app-main"));
    setupFabTuck(root.querySelector(".app-main"), root.querySelector(".quick-fab"));
    setupSheetDrag(document.getElementById("moreDialog"));
    document.getElementById("pageView").addEventListener("animationend", (event) => {
      if (event.target === event.currentTarget) event.target.classList.remove(...VIEW_ENTER);
    });
    document.getElementById("taskComposer").addEventListener("cancel", () => {});
    if (!state.networkListeners) {
      bindShortcuts();
      setupKeyboardFit();
      setInterval(() => { if (document.visibilityState === "visible") tickClock(); }, 30000);
      document.addEventListener("focusout", flushPendingRefresh);
      document.addEventListener("close", flushPendingRefresh, true); // <dialog> close does not bubble
      // Never lose a decision that is still inside its "Annuler" window.
      window.addEventListener("pagehide", () => { commitPendingAction({ keepalive: true }); flushNoteSave({ keepalive: true }); });
      document.addEventListener("visibilitychange", () => {
        if (document.visibilityState === "hidden") { commitPendingAction({ keepalive: true }); flushNoteSave({ keepalive: true }); }
      });
      window.addEventListener("offline", () => setServerOnline(false));
      window.addEventListener("online", () => retryConnection());
      state.networkListeners = true;
    }

    delete root.dataset.currentView; // opening the app is not a view switch: no transition
    navigate(state.view || "today");
    if (state.openComposer) {
      state.openComposer = false;
      openTaskComposer();
    }
    checkUnsentAction();
    if (state.timer) clearInterval(state.timer);
    state.timer = setInterval(() => {
      if (document.visibilityState === "visible") {
        if (state.serverOnline) {
          refresh({ quiet: true });
        } else {
          retryConnection();
        }
      }
    }, 60000);
    if (state.stream) state.stream.close();
    state.stream = new EventSource("/api/stream");
    state.stream.addEventListener("error", () => setServerOnline(false));
    state.stream.addEventListener("refresh", () => {
      refresh({ quiet: true });
    });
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
    state.ptrBusy = true;
    indicator.classList.remove("is-ready");
    indicator.classList.add("is-loading");
    indicator.style.setProperty("--pull", "48px"); // parks the indicator where a completed pull left it
    indicator.style.setProperty("--ratio", "1");
    try {
      if (!state.serverOnline) throw new Error("Serveur inaccessible : impossible d’actualiser pour le moment.");
      try {
        await api("/api/sync", { method: "POST" });
      } catch (failure) {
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

  // A dialog built on demand leaves the DOM once its CSS exit motion is over (220 ms at most).
  function removeDialogOnClose(dialog) {
    dialog.addEventListener("close", async () => {
      await Promise.race([
        Promise.allSettled(dialog.getAnimations().map((animation) => animation.finished)),
        new Promise((resolve) => setTimeout(resolve, 220)),
      ]);
      if (!dialog.open) dialog.remove();
    }, { once: true });
  }

  // Phone add button: out of the way while reading down, back on the first scroll up.
  function setupFabTuck(main, fab) {
    let last = 0;
    main.addEventListener("scroll", () => {
      const top = main.scrollTop;
      if (top < 24 || top < last) fab.classList.remove("is-tucked");
      else if (top > last && top > 48) fab.classList.add("is-tucked");
      last = top;
    }, { passive: true });
  }

  const PHONE = window.matchMedia("(max-width: 800px)");

  // Phone bottom sheets: pull the top of the sheet down to close it.
  function setupSheetDrag(sheet) {
    let startX = null;
    let startY = null;
    let drag = 0;
    const reset = () => {
      startY = null;
      drag = 0;
      sheet.classList.remove("is-dragging");
      sheet.style.removeProperty("--sheet-drag");
    };
    sheet.addEventListener("touchstart", (event) => {
      reset();
      const touch = event.touches[0];
      const onHandle = touch.clientY - sheet.getBoundingClientRect().top <= 48 || event.target.closest(".sheet-head, .dialog-head");
      const scrolled = sheet.scrollTop > 0 || sheet.querySelector(".sheet-body")?.scrollTop > 0;
      if (!PHONE.matches || event.touches.length !== 1 || !onHandle || scrolled) return;
      startX = touch.clientX;
      startY = touch.clientY;
    }, { passive: true });
    // Not passive: while the sheet follows the finger, the page must not scroll or bounce.
    sheet.addEventListener("touchmove", (event) => {
      if (startY === null) return;
      if (event.touches.length !== 1) return reset();
      const dx = event.touches[0].clientX - startX;
      const dy = event.touches[0].clientY - startY;
      if (!sheet.classList.contains("is-dragging")) {
        if (Math.hypot(dx, dy) < 6) return; // still a tap
        if (dy <= Math.abs(dx)) return reset(); // sideways or upward: not ours
        sheet.classList.add("is-dragging");
      }
      if (event.cancelable) event.preventDefault();
      drag = Math.max(0, dy);
      sheet.style.setProperty("--sheet-drag", `${drag}px`);
    }, { passive: false });
    sheet.addEventListener("touchend", () => {
      const dismiss = drag > 90;
      if (dismiss) {
        if (sheet.contains(document.activeElement)) document.activeElement.blur(); // fires "change", so a field being edited is saved
        sheet.close();
      }
      reset();
    }, { passive: true });
    sheet.addEventListener("touchcancel", reset, { passive: true });
  }

  // Phone: --kb-offset is the height the on-screen keyboard covers while a bottom sheet is open, 0 otherwise.
  function setupKeyboardFit() {
    const viewport = window.visualViewport;
    if (!viewport) return;
    const update = () => {
      const open = PHONE.matches && document.querySelector("dialog.sheet[open], dialog.more-options[open]");
      const covered = open ? Math.max(0, Math.round(window.innerHeight - viewport.height * viewport.scale)) : 0;
      document.documentElement.style.setProperty("--kb-offset", `${covered}px`);
    };
    viewport.addEventListener("resize", update);
    document.addEventListener("focusin", update); // a sheet can open with the keyboard already up: no resize then
    document.addEventListener("close", update, true); // <dialog> close does not bubble
  }

  // View switch asked by the user: the class goes on with the new content, not on the old view while it loads.
  // Background refreshes never come here, so they never animate.
  const VIEW_ENTER = ["view-enter", "view-enter-left", "view-enter-right"];
  let viewEnterObserver = null;
  function animateViewSwitch(from, to) {
    const page = document.getElementById("pageView");
    viewEnterObserver?.disconnect();
    page.classList.remove(...VIEW_ENTER);
    const step = Math.sign(VIEWS.indexOf(to) - VIEWS.indexOf(from));
    viewEnterObserver = new MutationObserver((_, observer) => {
      observer.disconnect();
      page.classList.add(step > 0 ? "view-enter-right" : step < 0 ? "view-enter-left" : "view-enter");
    });
    viewEnterObserver.observe(page, { childList: true });
  }

  function navigate(view) {
    if (view === "more") return openMoreMenu();
    commitPendingAction();
    closeDocument(); // the document viewer belongs to the Documents view
    if (root.dataset.currentView) animateViewSwitch(root.dataset.currentView, view);
    state.view = view;
    root.dataset.currentView = view;
    // With problems pending, Réglages opens on État du hub (the dot's target).
    if (view === "settings") state.settingsSection = state.healthProblems ? "status" : null;
    root.querySelectorAll("[data-view]").forEach((button) => {
      const active = button.dataset.view === view;
      button.setAttribute("aria-current", active ? "page" : "false");
    });
    // The phone tab bar has no tab for these views: mark "Plus" as the current place.
    root.querySelector("[data-more]")?.setAttribute("aria-current", ["documents", "notes", "stats", "trash", "settings"].includes(view) ? "page" : "false");
    const main = root.querySelector(".app-main");
    if (main) main.scrollTop = 0;
    const primary = root.querySelector("#topbarPrimary span");
    if (primary) primary.textContent = view === "calendar" ? "Nouvel événement" : "Nouvelle tâche";
    refresh();
  }

  function primaryAction() {
    if (state.view === "calendar") openEventDialog();
    else openTaskComposer();
  }

  // quiet: background refresh (timer, SSE, after an action). No skeleton, scroll kept,
  // and skipped entirely while the user is typing or has a form open.
  async function refresh({ quiet = false } = {}) {
    if (quiet && !LIVE_VIEWS.includes(state.view)) return;
    if (quiet && userIsEditing()) {
      state.refreshPending = true; // run once the user is done (see flushPendingRefresh)
      return;
    }
    state.refreshPending = false;
    const seq = ++state.refreshSeq;
    const main = root.querySelector(".app-main");
    const scrollTop = main ? main.scrollTop : 0;
    // The render replaces every row: remember which descriptions the user opened, and reopen them.
    const openDescriptions = quiet
      ? new Set([...root.querySelectorAll("details.desc[open][data-desc-key]")].map((el) => el.dataset.descKey))
      : null;
    const focusKey = quiet ? focusSignature(document.activeElement) : null;
    state.quietRefresh = quiet;
    const loaders = {
      today: viewToday,
      tasks: viewTasks,
      calendar: viewCalendar,
      inbox: viewInbox,
      documents: viewDocuments,
      notes: viewNotes,
      stats: viewStats,
      trash: viewTrash,
      settings: viewSettings,
    };
    try {
      await (loaders[state.view] || viewToday)(seq);
      if (seq !== state.refreshSeq) return;
      if (!quiet && state.view !== "today" && state.view !== "trash") loadTrashCount();
      hidePendingRows();
      if (openDescriptions?.size) {
        root.querySelectorAll("details.desc[data-desc-key]").forEach((el) => { el.open = openDescriptions.has(el.dataset.descKey); });
      }
      if (quiet && main) main.scrollTop = scrollTop;
      if (focusKey) restoreFocus(focusKey);
    } catch (failure) {
      if (seq !== state.refreshSeq) return;
      // A failed background update keeps what is on screen; only a view the user opened shows the error page.
      if (quiet) {
        if (!failure.offline && !failure.unauthorized) toast(`Mise à jour impossible : ${failure.message}`);
      } else {
        renderError(failure);
      }
    } finally {
      if (seq === state.refreshSeq) {
        state.quietRefresh = false;
        clearTimeout(skeletonTimer);
        skeletonTimer = null;
      }
    }
  }

  // A re-render replaces the DOM: remember which control had focus (by its row and
  // its handler or name) so a keyboard user stays on the same switch or button.
  function focusSignature(element) {
    const view = document.getElementById("pageView");
    if (!element || !view || !view.contains(element) || element === view) return null;
    const row = element.closest("[data-source-id], [data-task-id], [data-event-id], section[id]");
    return {
      row: row ? `[${row.dataset.sourceId ? "data-source-id" : row.dataset.taskId ? "data-task-id" : row.dataset.eventId ? "data-event-id" : "id"}="${row.dataset.sourceId || row.dataset.taskId || row.dataset.eventId || row.id}"]` : null,
      tag: element.tagName,
      name: element.getAttribute("name"),
      handler: element.getAttribute("onchange") || element.getAttribute("onclick"),
      text: element.textContent.trim().slice(0, 40),
    };
  }

  function restoreFocus(key) {
    const view = document.getElementById("pageView");
    if (!view || (document.activeElement && document.activeElement !== document.body && view.contains(document.activeElement))) return;
    const scope = key.row ? view.querySelector(key.row) : view;
    if (!scope) return;
    const candidates = [...scope.querySelectorAll(key.tag)];
    const match = candidates.find((el) => key.handler && (el.getAttribute("onchange") || el.getAttribute("onclick")) === key.handler)
      || candidates.find((el) => key.name && el.getAttribute("name") === key.name)
      || candidates.find((el) => key.text && el.textContent.trim().slice(0, 40) === key.text);
    match?.focus({ preventScroll: true });
  }

  // Runs a background refresh that was skipped while the user was editing.
  function flushPendingRefresh() {
    setTimeout(() => {
      if (state.refreshPending && !userIsEditing()) refresh({ quiet: true });
    }, 0);
  }

  function pageHeader(title, description, actions = "") {
    return `<header class="page-head">
      <div><h1>${title}</h1><p class="page-subtitle">${description}</p></div>
      ${actions ? `<div class="page-actions">${actions}</div>` : ""}
    </header>`;
  }

  function isOverdue(task) {
    return task.status === "open" && task.due_at && new Date(task.due_at).getTime() < Date.now();
  }

  // The API keeps only done tasks finished in the last 24 h (older ones live in the Corbeille).
  function recentTasks() {
    return api("/api/tasks?view=all&recent_done=true");
  }

  function sameDay(a, b) {
    if (!a || !b) return false;
    const left = new Date(a);
    const right = new Date(b);
    return left.getFullYear() === right.getFullYear()
      && left.getMonth() === right.getMonth()
      && left.getDate() === right.getDate();
  }

  function startOfLocalDay(date) {
    return new Date(date.getFullYear(), date.getMonth(), date.getDate());
  }

  function formatDate(value, options = {}) {
    if (!value) return "";
    const date = new Date(value);
    if (Number.isNaN(date.getTime())) return String(value);
    const formatOptions = {
      day: "numeric",
      month: "short",
      hour: "2-digit",
      minute: "2-digit",
      ...options,
    };
    if (formatOptions.dateOnly) {
      delete formatOptions.dateOnly;
      delete formatOptions.hour;
      delete formatOptions.minute;
    }
    return new Intl.DateTimeFormat("fr-CH", formatOptions).format(date);
  }

  // "dimanche 29 novembre" -> "Dimanche 29 novembre" (French keeps month names lowercase).
  function capitalize(text) {
    const value = String(text || "");
    return value.charAt(0).toLocaleUpperCase("fr") + value.slice(1);
  }

  function formatDay(value) {
    if (!value) return "";
    const date = new Date(value);
    if (Number.isNaN(date.getTime())) return String(value);
    return new Intl.DateTimeFormat("fr-CH", {
      weekday: "long",
      day: "numeric",
      month: "long",
    }).format(date);
  }

  function localDateTimeValue(value) {
    if (!value) return "";
    const date = new Date(value);
    if (Number.isNaN(date.getTime())) return "";
    const local = new Date(date.getTime() - date.getTimezoneOffset() * 60000);
    return local.toISOString().slice(0, 16);
  }

  function rescheduleDateValue(value) {
    const existing = value ? new Date(value) : null;
    if (existing && existing.getTime() > Date.now()) return localDateTimeValue(existing);
    const tomorrow = new Date();
    tomorrow.setDate(tomorrow.getDate() + 1);
    tomorrow.setHours(9, 0, 0, 0);
    return localDateTimeValue(tomorrow);
  }

  function dateValueToIso(value) {
    const date = new Date(value);
    return Number.isNaN(date.getTime()) ? null : date.toISOString();
  }

  function taskTag(task) {
    if (task.status === "done") return '<span class="tag is-done">Terminée</span>';
    if (task.status === "dismissed") return '<span class="tag">Retirée</span>';
    if (task.status === "late") return '<span class="tag is-late">En retard · gardée</span>';
    if (isOverdue(task)) return '<span class="tag">À décider</span>';
    if (task.due_at && sameDay(task.due_at, new Date())) return '<span class="tag">Aujourd’hui</span>';
    return '<span class="tag">À faire</span>';
  }

  // One line of plain text for collapsed previews: the Markdown markers go, the words stay.
  function stripMarkdown(text) {
    return String(text ?? "")
      .replace(/^[ \t]*(```|~~~).*$/gm, "")
      .replace(/^[ \t]*([-*_][ \t]*){3,}$/gm, "")
      .replace(/^[ \t]*(>[ \t]?)+/gm, "")
      .replace(/(>[ \t]*)?\[![\w-]+\][+-]?[ \t]*/g, "")
      .replace(/^[ \t]*(#{1,6}|([-*+]|\d+[.)])([ \t]+\[[ xX]\])?)[ \t]+/gm, "")
      .replace(/!?\[\[([^\]|]*)(?:\|([^\]]*))?\]\]/g, (_, target, alias) => alias || target)
      .replace(/!?\[([^\]]*)\]\([^)]*\)/g, "$1")
      .replace(/(__|~~|==)(?=\S)(.+?)\1/g, "$2")
      .replace(/\*\*|`+/g, "")
      .replace(/(^|[^\w*])([*_])(?=\S)([^*_\n]+?)\2(?![\w*])/gm, "$1$3")
      .replace(/\s+/g, " ")
      .trim();
  }

  // Markdown from items and descriptions shows as plain text until it is opened; then the server renders it
  // (same sanitizer as the notes preview). A long description nobody opens costs no request.
  // Last rendered HTML per source text, so a live refresh that leaves the body unchanged sends no request.
  const markdownCache = new Map();
  async function hydrateMarkdown(root) {
    for (const el of root.querySelectorAll("[data-md]")) {
      if (el.closest("details.desc:not([open])")) continue;
      el.removeAttribute("data-md");
      const source = el.textContent;
      try {
        let html = markdownCache.get(source);
        if (html === undefined) {
          ({ html } = await api("/api/notes/render", { method: "POST", body: JSON.stringify({ body_md: source }) }));
          if (markdownCache.size >= 100) markdownCache.delete(markdownCache.keys().next().value);
          markdownCache.set(source, html);
        }
        if (el.textContent === source) el.innerHTML = html; // the text may have changed while the server rendered it
      } catch { /* keep the plain text */ }
    }
  }
  document.addEventListener("toggle", (event) => {
    if (event.target.matches?.("details.desc")) hydrateMarkdown(event.target);
  }, true);

  // Description of a task or event. Blank runs are collapsed; long text is clamped to 2 lines behind a native
  // <details> until expanded. Short Markdown is rendered in place (hydrateMarkdown). With no text, a quiet one-line fallback built from fields the row already has.
  // key ("task-3", "event-7") lets an opened description stay open across live refreshes.
  function descriptionBlock(text, fallback = "", key = "") {
    const value = String(text ?? "").replace(/[ \t]+\n/g, "\n").replace(/\n{3,}/g, "\n\n").trim();
    if (!value) return fallback ? `<p class="desc is-fallback">${esc(fallback)}</p>` : "";
    const preview = stripMarkdown(value);
    if (value.length <= 140) {
      // "prose" gives the rendered HTML normal white-space
      if (preview !== value.replace(/\s+/g, " ")) return `<div class="desc prose doc-rendered" data-md>${esc(value)}</div>`;
      if (!value.includes("\n")) return `<p class="desc">${esc(value)}</p>`;
    }
    return `<details class="desc" data-desc-key="${esc(key)}"><summary><span class="desc-preview">${esc(preview)}</span><span class="desc-toggle is-more">Lire la suite</span><span class="desc-toggle is-less">Réduire</span></summary><div class="doc-rendered" data-md>${esc(value)}</div></details>`;
  }

  // Fallback for an event: built from its own fields only (time, location, module, linked note).
  function eventFallback(event, time) {
    const parts = [event.all_day ? "Journée entière" : `Dès ${time}`];
    if (event.location) parts.push(`à ${event.location}`);
    if (event.module) parts.push(`module ${event.module}`);
    if (event.note_title) parts.push(`note liée : ${event.note_title}`);
    return parts.join(" · ");
  }

  function taskRow(task, context = "list", rank = 0) {
    const id = Number(task.id);
    // "dialog" rows live in the overdue dialog while the same task is also on Today:
    // each context needs its own element ids.
    const review = context === "review";
    const prefix = review ? "review" : "list";
    const active = task.status === "open" || task.status === "late";
    const done = task.status === "done";
    state.taskIndex.set(id, task);
    const due = task.due_at
      ? `<time class="${isOverdue(task) ? "is-overdue" : ""}" datetime="${esc(task.due_at)}">${dueLabel(task)}</time>`
      : '<span>Sans échéance</span>';
    const actions = active ? `
      <div class="task-actions">
        <button class="btn btn-small btn-complete" type="button" onclick="HelvyxUI.taskAction(${id},'complete',this,'${prefix}')">${icons.check}<span>Terminée</span></button>
        ${review ? `<button class="btn btn-small" type="button" onclick="HelvyxUI.taskAction(${id},'keep_overdue',this,'${prefix}')">Garder en retard</button>` : ""}
        <button class="btn btn-small btn-quiet" type="button" onclick="HelvyxUI.toggleReschedule(${id},'${prefix}')">Reporter</button>
        <details class="row-more"><summary aria-label="Plus d’actions pour « ${esc(task.title)} »">${icons.more}<span>Plus</span></summary>
          <div class="move-menu-list">
            <button type="button" onclick="HelvyxUI.openTaskDetail(${id})">Modifier…</button>
            <button type="button" class="task-dismiss" onclick="HelvyxUI.taskAction(${id},'dismiss',this,'${prefix}')" title="Retirer de Helvyx, sans supprimer l’élément source">Retirer de Helvyx</button>
          </div>
        </details>
      </div>
      <div class="reschedule-form" id="reschedule-${prefix}-${id}" hidden>
        <div class="snooze-row">${[["1h", "Dans 1 h"], ["evening", "Ce soir"], ["tomorrow", "Demain 8 h"], ["monday", "Lundi 8 h"]].map(([preset, label]) => `<button type="button" onclick="HelvyxUI.snoozeTask(${id},'${preset}',this,'${prefix}')">${label}</button>`).join("")}</div>
        <label>Ou une date précise
        <input id="reschedule-date-${prefix}-${id}" type="datetime-local" value="${rescheduleDateValue(task.due_at)}">
        </label>
        <button class="btn btn-primary btn-small" type="button" onclick="HelvyxUI.saveReschedule(${id},'${prefix}',this)">Enregistrer</button>
      </div>` : "";
    return `<article class="task-row ${isOverdue(task) ? "is-overdue" : ""} ${done ? "is-done" : ""} ${review ? "review-row" : ""} ${rank ? "is-ranked" : ""}" data-task-id="${id}">
      ${rank ? `<span class="task-rank" aria-hidden="true">${String(rank).padStart(2, "0")}</span>` : ""}
      ${review
        ? `<span class="task-mark is-decide" aria-hidden="true">${icons.clock}</span>`
        : active
          ? `<button class="task-mark" type="button" aria-label="Marquer « ${esc(task.title)} » comme terminée" onclick="HelvyxUI.taskAction(${id},'complete',this,'${prefix}')">${icons.check}</button>`
          : `<button class="task-mark is-checked" type="button" aria-label="Rouvrir « ${esc(task.title)} »" title="Rouvrir" onclick="HelvyxUI.taskAction(${id},'reopen',this,'${prefix}')">${icons.check}</button>`}
      <div class="task-copy">
        <button class="task-title" type="button" onclick="HelvyxUI.openTaskDetail(${id})">${esc(task.title)}</button>
        ${descriptionBlock(task.description, "", `task-${id}`)}
        <div class="task-meta">${taskTag(task)}${priorityTag(task)}${due}${task.category ? `<span>${esc(task.category)}</span>` : ""}${checklistBadge(task)}</div>
        ${actions}
      </div>
    </article>`;
  }

  function eventRow(event, linkedItems = new Set()) {
    const time = event.all_day
      ? "Journée"
      : new Intl.DateTimeFormat("fr-CH", { hour: "2-digit", minute: "2-digit" }).format(new Date(occStart(event)));
    const linked = event.item_id && linkedItems.has(event.item_id);
    return `<div class="event-row">
      <time class="event-time" datetime="${esc(occStart(event))}">${time}</time>
      <div class="event-copy">
        <div class="event-title">${esc(event.title)}</div>
        ${descriptionBlock(event.description, eventFallback(event, time), `event-${Number(event.id)}`)}
        <div class="event-meta">${event.location ? `${esc(event.location)} · ` : ""}${esc(event.category || "Calendrier")}${event.module ? ` · Module ${esc(event.module)}` : ""}</div>
        ${event.note_excerpt ? `<div class="event-note"><span class="event-note-label">${esc(event.note_title || "Note liée")}</span><span>${esc(event.note_excerpt)}</span></div>` : ""}
      </div>
      <button class="btn btn-small ${linked ? "btn-quiet" : ""}" type="button" ${linked ? "disabled" : `onclick="HelvyxUI.createTaskFromEvent(${Number(event.id)})"`}>${linked ? "Tâche liée" : "Créer une tâche"}</button>
    </div>`;
  }

  function itemRow(item, compact = false) {
    return `<article class="item-row" role="button" tabindex="0" onclick="HelvyxUI.openItem(${Number(item.id)})" onkeydown="if(event.key==='Enter'||event.key===' '){event.preventDefault();HelvyxUI.openItem(${Number(item.id)})}">
      <div class="item-copy">
        <div class="item-title">${esc(item.title)}</div>
        ${compact ? "" : `<div class="item-summary">${esc(stripMarkdown((item.summary || item.body_md || "").slice(0, 1000)).slice(0, 170) || "Aucun aperçu disponible.")}</div>`}
        <div class="item-meta">
          <span class="tag">${esc(item.category || "À trier")}</span>
          <span class="tag">${esc(kindLabel(item.kind))}</span>
          ${item.due_at ? `<span class="tag ${isOverdue({status:"open",due_at:item.due_at}) ? "is-overdue" : ""}">${formatDate(item.due_at)}</span>` : ""}
        </div>
      </div>
    </article>`;
  }

  // Phrase de synchro pour Aujourd'hui : du texte, en plus de la couleur (PRODUCT: statut honnête).
  function relativeAgo(value) {
    const minutes = Math.round((Date.now() - new Date(value).getTime()) / 60000);
    if (!Number.isFinite(minutes)) return "";
    if (!(minutes >= 1)) return "à l’instant";
    if (minutes < 60) return `il y a ${minutes} min`;
    const hours = Math.round(minutes / 60);
    return hours < 24 ? `il y a ${hours} h` : `il y a ${Math.round(hours / 24)} j`;
  }

  function syncStatusLine(errorCount, warningCount, latestSync) {
    if (errorCount) {
      return { cls: "is-danger", html: `${plural(errorCount, "source en erreur", "sources en erreur")} · <button class="btn btn-small btn-quiet" type="button" onclick="HelvyxUI.navigate('settings')">Voir dans Réglages</button>` };
    }
    if (!latestSync) return { cls: "", html: "Pas encore de synchronisation" };
    if (warningCount) return { cls: "is-warn", html: `Synchro OK, avec avertissement · ${relativeAgo(latestSync)}` };
    return { cls: "is-good", html: `Synchro OK · ${relativeAgo(latestSync)}` };
  }

  async function viewToday(seq = state.refreshSeq) {
    const page = document.getElementById("pageView");
    showSkeleton(page, "Chargement de la vue du jour", "today");
    const [dashboard, tasks, allEvents, sources, notices, notifyStatus, allPastEvents, stats] = await Promise.all([
      api("/api/dashboard"),
      api("/api/tasks?view=active&recent_done=true"),
      api("/api/events"),
      api("/api/sources"),
      optionalApi("/api/notifications?limit=20"),
      loadNotifyStatus(),
      optionalApi("/api/events/past"),
      optionalApi("/api/stats"),
    ]);
    pruneCalendars(sources);
    const events = visibleEvents(allEvents);
    state.events = events;
    const pastEvents = setPastEvents(allPastEvents);
    setBadge("trash", dashboard.trash ?? dashboard.totals?.trash ?? 0);
    if (dashboard.inbox != null) setBadge("inbox", dashboard.inbox);
    const now = new Date();
    const todayStart = startOfLocalDay(now);
    const tomorrow = new Date(todayStart);
    tomorrow.setDate(tomorrow.getDate() + 1);
    const weekEnd = new Date(todayStart);
    weekEnd.setDate(weekEnd.getDate() + 7);
    const needsDecision = tasks.filter(isOverdue);
    const decideTotal = needsDecision.length + (pastEvents?.length || 0);
    const late = tasks.filter((task) => task.status === "late");
    const dueToday = tasks.filter((task) =>
      task.status === "open" && task.due_at && sameDay(task.due_at, now) && !isOverdue(task),
    );
    setBadge("today", dueToday.length);
    setTaskBadge(tasks);
    const dueWeek = tasks.filter((task) => {
      if (task.status !== "open" || !task.due_at || isOverdue(task) || sameDay(task.due_at, now)) return false;
      const time = new Date(task.due_at).getTime();
      return time >= tomorrow.getTime() && time < weekEnd.getTime();
    });
    const unscheduled = tasks.filter((task) => task.status === "open" && !task.due_at);
    // Done today = finished today (done_at). The API keeps tasks finished in the last 24 h, which covers the whole
    // local day (local midnight is never more than 24 h ago), so none is missing.
    const doneTodayRows = tasks.filter((task) => task.status === "done" && task.done_at && sameDay(task.done_at, now));
    const doneCount = doneTodayRows.length;
    // Restantes = due today + overdue open tasks (the overdue ones are also counted on their own, "dont N en retard").
    const remainingCount = dueToday.length + needsDecision.length;
    const planned = doneCount + remainingCount;
    // Struck through in the day timeline at the time it was finished; then leaves the list.
    const doneToday = doneTodayRows.map((task) => ({ ...task, due_at: task.done_at }));
    // Recurring events come expanded: each occurrence carries its own occurrence_start.
    const todayEvents = events.filter((event) => !event.hidden && eventOnDay(event, now));
    const nextEvent = events
      .filter((event) => !event.hidden && new Date(occEnd(event) || occStart(event)).getTime() >= now.getTime())
      .sort((a, b) => String(occStart(a)).localeCompare(String(occStart(b))))[0];
    const sourceErrors = sources.filter((source) => source.enabled && source.last_status === "error");
    // Sync succeeded but some events could not be read: a quiet warning, never an error.
    const sourceWarnings = sources.filter((source) => source.enabled && source.unreadable_note);
    const sourceSummary = sourceErrors.length
      ? `${sourceErrors.length} source${sourceErrors.length === 1 ? "" : "s"} à vérifier`
      : `${sources.filter((source) => source.enabled).length} source${sources.filter((source) => source.enabled).length === 1 ? "" : "s"} connectée${sources.filter((source) => source.enabled).length === 1 ? "" : "s"}`;
    const latestSync = sources.map((source) => source.last_sync_at).filter(Boolean).sort().at(-1);
    const syncLine = syncStatusLine(sourceErrors.length, sourceWarnings.length, latestSync);
    const recent = dashboard.recent.slice(0, 5);
    const linkedItemIds = new Set(tasks.map((task) => task.item_id).filter(Boolean));
    const todayRows = [
      ...dueToday.map((task) => ({ type: "task", date: new Date(task.due_at), task })),
      ...todayEvents.map((event) => ({ type: "event", date: new Date(occStart(event)), event })),
    ].sort((a, b) => a.date - b.date);

    if (seq !== state.refreshSeq) return; // a newer refresh owns the page
    page.innerHTML = `
      <header class="today-intro">
        <div class="today-intro-copy">
          <h1>Bonjour ${esc(state.user?.username ? capitalize(state.user.username) : "toi")}</h1>
          <p><span class="today-date">${capitalize(formatDay(now))}</span> · Voici ce qui mérite ton attention.</p>
        </div>
        <div class="page-actions">
          <button class="btn btn-primary new-task-action" type="button" onclick="HelvyxUI.openTaskComposer()">${icons.add}<span>Nouvelle tâche</span></button>
          <button class="btn" type="button" onclick="HelvyxUI.syncAll(this)">${icons.sync}<span>Synchroniser</span></button>
          <button class="btn btn-quiet" type="button" onclick="HelvyxUI.openShutdown()">${icons.check}<span>Clore la journée</span></button>
        </div>
      </header>
      <nav class="overview-strip ${decideTotal + dueToday.length + todayEvents.length === 0 ? "is-empty" : ""}" aria-label="Résumé du jour">
        <button class="overview-cell" type="button" onclick="document.getElementById('reviewHeading')?.scrollIntoView({ block: 'start' })">
          <span class="overview-label"><strong>À décider</strong><span>Dates passées</span></span>
          <span class="overview-value">${decideTotal}</span>
        </button>
        <button class="overview-cell" type="button" onclick="HelvyxUI.openTasks('today')">
          <span class="overview-label"><strong>Faites</strong><span>Aujourd’hui</span></span>
          <span class="overview-value">${doneCount}/${planned}</span>
        </button>
        <button class="overview-cell" type="button" onclick="HelvyxUI.navigate('calendar')">
          <span class="overview-label"><strong>Agenda</strong><span>Événements du jour</span></span>
          <span class="overview-value">${todayEvents.length}</span>
        </button>
      </nav>

      ${planned ? `<div class="today-progress">
        <p class="today-progress-text"><strong class="is-done">${plural(doneCount, "faite", "faites")}</strong> · ${plural(remainingCount, "restante", "restantes")}${needsDecision.length ? ` · dont ${needsDecision.length} en retard` : ""}</p>
        <div class="today-progress-track" role="progressbar" aria-label="Tâches faites aujourd’hui" aria-valuemin="0" aria-valuemax="${planned}" aria-valuenow="${doneCount}" aria-valuetext="${doneCount} sur ${planned} faites"><span style="width: ${Math.round((doneCount / planned) * 100)}%"></span></div>
      </div>` : ""}

      ${nextEvent ? nextEventPanel(nextEvent, now, { band: true }) : ""}

      <div class="today-grid">
        <div class="today-primary">
          ${towerPanel([...needsDecision, ...[...dueToday].sort((a, b) => new Date(a.due_at) - new Date(b.due_at)), ...doneToday], now)}
          <section class="panel is-clear decide-block" aria-labelledby="reviewHeading">
            <header class="panel-header">
              <div><h2 class="panel-title" id="reviewHeading">À décider</h2><p class="panel-description">Choisis quoi faire des éléments dont la date est passée. Rien ne bloque l’écran.</p></div>
              <span class="panel-count ${decideTotal ? "is-danger" : ""}">${decideTotal}</span>
            </header>
            ${needsDecision.length ? `<div class="list">${needsDecision.map((task) => taskRow(task, "review")).join("")}</div>` : ""}
            ${pastEventsBlock(pastEvents)}
            ${decideTotal ? "" : `<div class="empty-state all-clear"><span class="all-clear-mark" aria-hidden="true">${icons.check}</span><strong>Rien à rattraper.</strong><p>Toutes tes échéances passées ont une suite. Profites-en.</p></div>`}
          </section>
          ${weekGraphPanel(stats?.days || [], now, "wg-mobile")}

          ${dayTimeline(todayEvents, [...dueToday, ...doneToday], linkedItemIds, now)}

          <section class="panel" aria-labelledby="weekHeading">
            <header class="panel-header">
              <div><h2 class="panel-title" id="weekHeading">Les prochains jours</h2><p class="panel-description">Échéances des 7 prochains jours.</p></div>
              <span class="panel-count">${dueWeek.length}</span>
            </header>
            <div class="list">${dueWeek.map((task) => `<div class="week-row" data-task-id="${Number(task.id)}"><time class="week-date" datetime="${esc(task.due_at)}">${dueChip(task, now, { weekday: "short", day: "numeric", month: "short" })}</time><div class="week-copy"><strong>${esc(task.title)}</strong><span>${esc(task.category || "Sans catégorie")}</span></div>${taskRowAction(task)}</div>`).join("") || '<div class="empty-state"><strong>Aucune échéance cette semaine.</strong><p>Tu peux planifier une tâche sans date et la compléter plus tard.</p></div>'}</div>
          </section>
        </div>

        <aside class="today-secondary">
          ${weekGraphPanel(stats?.days || [], now, "wg-desktop")}
          ${hiddenCalendars().size ? `<p class="calendar-hidden-note">${plural(hiddenCalendars().size, "agenda masqué", "agendas masqués")} <button class="btn btn-small btn-quiet" type="button" onclick="HelvyxUI.navigate('calendar')">Voir l’agenda</button></p>` : ""}
          <section class="panel" aria-labelledby="sourceHealthHeading">
            <header class="panel-header">
              <div><h2 class="panel-title" id="sourceHealthHeading">Synchronisation</h2><p class="panel-description sync-line ${syncLine.cls}">${syncLine.html}</p></div>
              <span class="status-pill ${sourceErrors.length ? "is-error" : sourceWarnings.length ? "is-warn" : "is-good"}"><span class="source-dot ${sourceErrors.length ? "is-error" : sourceWarnings.length ? "is-warn" : ""}" aria-hidden="true"></span>${sourceErrors.length ? "À vérifier" : sourceWarnings.length ? "Avertissement" : "À jour"}</span>
            </header>
            ${sources.length ? `<div class="source-row"><div class="source-copy"><div class="source-name">${esc(sourceSummary)}</div><div class="source-status">${sourceErrors.length ? "Ouvre Réglages pour voir les erreurs." : dashboard.sync?.next_sync_at ? `Prochaine synchro : ${formatDate(dashboard.sync.next_sync_at, { weekday: "short" })}.` : "Prochaine mise à jour automatique selon le planning."}</div></div><button class="btn btn-small" type="button" onclick="HelvyxUI.navigate('settings')">Détails</button></div>` : sourcesEmptyState()}
            ${sourceErrors.slice(0, 2).map((source) => `<div class="source-row"><span class="source-copy"><span class="source-name">${esc(source.name)}</span><span class="source-status is-error">${esc(source.last_error_info?.message || source.last_error || "Échec de synchronisation")}</span></span></div>`).join("")}
            ${sourceWarnings.slice(0, 2).map((source) => `<div class="source-row"><span class="source-copy"><span class="source-name">${esc(source.name)}</span><span class="source-status is-warn">${esc(source.unreadable_note)}</span></span></div>`).join("")}
          </section>

          ${notificationsPanel(notices || [], notifyStatus, { limit: 4, compact: true, exclude: new Set(needsDecision.map((task) => Number(task.id))) })}

          ${late.length ? `<section class="panel" aria-labelledby="lateHeading">
            <header class="panel-header">
              <div><h2 class="panel-title" id="lateHeading">En retard · conservées</h2><p class="panel-description">Tu as choisi de les garder dans ta liste.</p></div>
              <span class="panel-count is-alert">${late.length}</span>
            </header>
            <div class="list">${late.map((task) => taskRow(task)).join("")}</div>
          </section>` : ""}

          ${unscheduled.length ? `<section class="panel" aria-labelledby="unscheduledHeading">
            <header class="panel-header"><div><h2 class="panel-title" id="unscheduledHeading">Sans échéance</h2><p class="panel-description">À placer quand tu auras choisi le bon moment.</p></div><span class="panel-count">${unscheduled.length}</span></header>
            <div class="list">${unscheduled.slice(0, 4).map((task) => taskRow(task)).join("")}</div>
          </section>` : ""}

          ${(() => {
            const quiet = [!late.length && "aucune tâche gardée en retard", !unscheduled.length && "rien sans échéance"].filter(Boolean);
            return quiet.length ? `<p class="quiet-line"><span class="all-clear-mark" aria-hidden="true">${icons.check}</span><span>Tout est en ordre : ${quiet.join(", ")}.</span></p>` : "";
          })()}

          <section class="panel" aria-labelledby="recentHeading">
            <header class="panel-header"><div><h2 class="panel-title" id="recentHeading">Récemment reçu</h2><p class="panel-description">${plural(dashboard.totals.items, "élément")} dans ton hub.</p></div><button class="btn btn-small btn-quiet" type="button" onclick="HelvyxUI.navigate('inbox')">Tout voir</button></header>
            <div class="activity-list">${recent.map((item) => itemRow(item, true)).join("") || emptyHtml("Rien de reçu pour l’instant.", "Les éléments de tes sources arrivent ici après une synchro.", "Voir les sources", () => navigate("settings"))}</div>
            <div class="stats-line"><span><strong>${Number(dashboard.totals.documents) || 0}</strong> ${Number(dashboard.totals.documents) > 1 ? "documents" : "document"}</span><span><strong>${Number(dashboard.totals.unread) || 0}</strong> ${Number(dashboard.totals.unread) > 1 ? "non lus" : "non lu"}</span></div>
          </section>
        </aside>
      </div>`;
    hydrateMarkdown(page);
    focusTaskRow();
  }

  // ---------- À décider: past events (inbox) ----------
  // The inbox is a section on Today, never a blocking dialog. null = endpoint missing (older server): hidden.
  function setPastEvents(list) {
    state.pastEvents = Array.isArray(list) ? list : null;
    state.pastEventIds = new Set((state.pastEvents || []).map((event) => Number(event.id)));
    return state.pastEvents;
  }

  function pastEventsBlock(list) {
    if (!Array.isArray(list) || !list.length) return "";
    return `<div class="decide-sub">
      <div class="decide-sub-head">
        <h3 class="decide-sub-title">Événements passés <span class="panel-count is-danger">${list.length}</span></h3>
        ${list.length > 1 ? '<button class="btn btn-small btn-quiet" type="button" onclick="HelvyxUI.archiveAllPastEvents(this)">Tout archiver</button>' : ""}
      </div>
      <div class="list">${list.map(pastEventRow).join("")}</div>
    </div>`;
  }

  // All-day events end at the next midnight (exclusive): show their last day, without a time.
  function pastEventWhen(event) {
    const ended = occEnd(event) || occStart(event);
    if (!event.all_day) return formatDate(ended);
    const last = new Date(new Date(ended).getTime() - 60000);
    return formatDate(Number.isNaN(last.getTime()) ? ended : last, { dateOnly: true });
  }

  function pastEventRow(event) {
    const id = Number(event.id);
    const ended = occEnd(event) || occStart(event);
    const title = esc(event.title);
    return `<article class="event-decide-row" data-past-event-id="${id}">
      <span class="task-mark is-decide" aria-hidden="true">${icons.clock}</span>
      <div class="event-decide-copy">
        <div class="event-title">${title}</div>
        <div class="event-meta"><time class="is-overdue" datetime="${esc(ended)}">Passé · ${esc(pastEventWhen(event))}</time>${event.location ? ` · ${esc(event.location)}` : ""}</div>
      </div>
      <div class="task-actions event-decide-actions">
        <button class="btn btn-small" type="button" onclick="HelvyxUI.createTaskFromPastEvent(${id})">${icons.add}<span>Créer une tâche</span></button>
        <button class="btn btn-small btn-quiet" type="button" onclick="HelvyxUI.decideEvent(${id},'archive',this)">Archiver</button>
        <button class="btn btn-small btn-quiet source-remove" type="button" onclick="HelvyxUI.decideEvent(${id},'trash',this)">Supprimer</button>
      </div>
    </article>`;
  }

  // Archive or trash one past event now; "Annuler" in the toast restores it (5 s).
  async function decideEvent(id, action, button) {
    const event = (state.pastEvents || []).find((entry) => Number(entry.id) === Number(id));
    const title = event?.title || "L’événement";
    if (button) button.disabled = true;
    try {
      await api(`/api/events/${id}/decide`, { method: "POST", body: JSON.stringify({ action }) });
      await refresh({ quiet: true });
      const undo = { label: "Annuler", run: () => restoreEvents([id]) };
      if (action === "trash") toast("Mis à la corbeille.", undo);
      else toast(`« ${title} » archivé.`, undo);
    } catch (failure) {
      if (button) button.disabled = false;
      toast(failure.message);
    }
  }

  async function archiveAllPastEvents(button) {
    const ids = (state.pastEvents || []).map((event) => Number(event.id));
    if (!ids.length) return;
    if (button) button.disabled = true;
    try {
      const result = await api("/api/events/past/decide-all", { method: "POST", body: JSON.stringify({ action: "archive" }) });
      await refresh({ quiet: true });
      const count = Number(result?.count ?? ids.length);
      toast(`${plural(count, "événement")} archivé${count > 1 ? "s" : ""}.`, { label: "Annuler", run: () => restoreEvents(ids) });
    } catch (failure) {
      if (button) button.disabled = false;
      toast(failure.message);
    }
  }

  async function restoreEvents(ids) {
    try {
      for (const id of ids) await api(`/api/trash/event/${id}/restore`, { method: "POST" });
      await refresh({ quiet: true });
      toast("Restauré.");
    } catch (failure) {
      toast(failure.message);
    }
  }

  // "Créer une tâche": the composer opens prefilled; on save it goes through the event's decide route,
  // so the task is linked to the event and the event leaves the inbox.
  function createTaskFromPastEvent(eventId) {
    const event = (state.pastEvents || []).find((entry) => Number(entry.id) === Number(eventId));
    if (!event) return toast("Événement introuvable. Actualise la page.");
    return openTaskComposer({ title: event.title, category: event.category || "", decide_event: Number(eventId) });
  }

  // "dans 35 min", "en cours", "demain à 10:00", "jeudi à 08:15"
  function relativeWhen(event, now) {
    const start = new Date(event.start_at);
    const end = event.end_at ? new Date(event.end_at) : null;
    if (start <= now && end && end > now) return "En cours";
    const minutes = Math.round((start - now) / 60000);
    if (minutes >= 0 && minutes < 60) return minutes <= 1 ? "Maintenant" : `Dans ${minutes} min`;
    if (event.all_day) return sameDay(start, now) ? "Aujourd’hui" : capitalize(formatDay(start));
    if (sameDay(start, now)) return `Aujourd’hui à ${timeLabel(start)}`;
    if (sameDay(start, addDays(now, 1))) return `Demain à ${timeLabel(start)}`;
    return `${capitalize(new Intl.DateTimeFormat("fr-CH", { weekday: "long", day: "numeric", month: "short" }).format(start))} à ${timeLabel(start)}`;
  }

  // Running now, or starting within 3 hours: the next class leads Today.
  function isSoon(event, now) {
    const start = new Date(occStart(event)).getTime();
    return !event.all_day && start - now.getTime() < 3 * 3600000;
  }

  // Live label for the next event, refreshed by the clock tick without a re-render.
  function countdownText(event, now = new Date()) {
    const start = new Date(occStart(event));
    const end = occEnd(event) ? new Date(occEnd(event)) : null;
    if (!event.all_day && start <= now && end && end > now) return `En cours · finit à ${timeLabel(end)}`;
    return relativeWhen({ ...event, start_at: occStart(event), end_at: occEnd(event) }, now);
  }

  // hh:mm until the start, for the LED band. Null when there is no countdown to show.
  function ledCountdown(event, now) {
    if (event.all_day) return null;
    const minutes = Math.round((new Date(occStart(event)) - now) / 60000);
    if (minutes < 0) return null;
    return `${String(Math.floor(minutes / 60)).padStart(2, "0")}:${String(minutes % 60).padStart(2, "0")}`;
  }

  // One ranked row of the tower (shared with Tâches). Late rows get a red bar, done rows a check and strike-through.
  function towerRow(task, rank, now) {
    const done = task.status === "done";
    const late = !done && isOverdue(task);
    const leader = rank === 1 && !done && !late;
    const tag = done ? "" : late ? "En retard" : sameDay(task.due_at, now) ? "Aujourd’hui" : dueChipLabel(task, now);
    const time = task.due_all_day || !task.due_at ? "" : timeLabel(task.due_at);
    const cls = ["tower-row", done ? "is-done" : "", late ? "is-late" : "", leader ? "is-leader" : ""].filter(Boolean).join(" ");
    return `<div class="${cls}" data-task-id="${Number(task.id)}">
      <span class="tower-rank" aria-hidden="true">${done ? icons.check : String(rank).padStart(2, "0")}</span>
      <button class="tower-name" type="button" onclick="HelvyxUI.openTask(${Number(task.id)})">${esc(task.title)}</button>
      <span class="tower-course">${esc(task.category || "Sans catégorie")}</span>
      <span class="tower-time">${esc(time)}</span>
      <span class="tower-tag ${late ? "is-late" : ""}">${esc(tag)}</span>
    </div>`;
  }

  // Ranked list of the day's tasks above the timeline. Empty rows are not shown.
  function towerPanel(tasks, now) {
    const rows = tasks.filter((task, index, all) => all.findIndex((t) => t.id === task.id) === index);
    const open = rows.filter((task) => task.status !== "done").length;
    return `<section class="panel tower-panel" aria-labelledby="towerHeading">
      <header class="panel-header"><div><h2 class="panel-title" id="towerHeading">Aujourd’hui</h2><p class="panel-description">Tâches du jour, dans l’ordre.</p></div><span class="panel-count">${open}</span></header>
      <div class="tower">${rows.map((task, i) => towerRow(task, i + 1, now)).join("") || '<div class="empty-state"><strong>Rien de prévu aujourd’hui.</strong></div>'}</div>
    </section>`;
  }

  // Short French label for a future due date (weekday, or day and month).
  function dueChipLabel(task, now) {
    if (!task.due_at) return "";
    if (sameDay(task.due_at, addDays(now, 1))) return "Demain";
    const days = Math.round((startOfLocalDay(new Date(task.due_at)) - startOfLocalDay(now)) / 86400000);
    return days <= 7 ? "Cette semaine" : "Plus tard";
  }

  // LED digits when numerals.js is loaded, plain text otherwise.
  function ledHtml(text) {
    return window.HelvyxNumerals ? window.HelvyxNumerals.ledDigits(text, { height: 32 }) : esc(text);
  }

  // One day as a dot column: done (filled), late (red), planned (outlined). Cap 10 dots, then "+n".
  function dayDotColumn(day, todayIso, { cap = 10, weekday = true } = {}) {
    const done = Number(day.done) || 0;
    const late = Number(day.late) || 0;
    const planned = Math.max((Number(day.planned) || 0) - done - late, 0);
    const dots = [
      ...Array(done).fill('<span class="wg-dot done"></span>'),
      ...Array(late).fill('<span class="wg-dot late"></span>'),
      ...Array(planned).fill('<span class="wg-dot plan"></span>'),
    ];
    const shown = dots.slice(0, cap).join("");
    const more = dots.length > cap ? `<span class="wg-more">+${dots.length - cap}</span>` : "";
    const d = new Date(`${day.day}T12:00:00`);
    const name = weekday ? `<span class="wg-day">${esc(new Intl.DateTimeFormat("fr-CH", { weekday: "short" }).format(d).replace(".", ""))}</span>` : "";
    return `<div class="wg-col ${day.day === todayIso ? "is-today" : ""}" title="${done} faites, ${planned} prévues, ${late} en retard">
      <div class="wg-dots">${shown}${more}</div>
      <div class="wg-label">${name}<span class="wg-date">${d.getDate()}</span></div>
    </div>`;
  }

  function isoDay(date) {
    return `${date.getFullYear()}-${String(date.getMonth() + 1).padStart(2, "0")}-${String(date.getDate()).padStart(2, "0")}`;
  }

  // Seven dot columns from /api/stats days, today in red.
  function weekGraphPanel(days, now, extraClass = "") {
    const week = days.slice(-7);
    if (!week.length) return "";
    const today = isoDay(now);
    const cols = week.map((day) => dayDotColumn(day, today)).join("");
    return `<section class="panel wg-panel ${extraClass}" aria-labelledby="weekGraphHeading">
      <header class="panel-header"><div><h2 class="panel-title" id="weekGraphHeading">7 derniers jours</h2><p class="panel-description">Faites et prévues par jour.</p></div></header>
      <div class="wg-cols">${cols}</div>
      <p class="wg-legend"><span><i class="wg-dot done"></i>faites</span><span><i class="wg-dot plan"></i>prévues</span><span><i class="wg-dot late"></i>en retard</span></p>
    </section>`;
  }

  function nextEventPanel(event, now, { band = false } = {}) {
    if (!event) return "";
    const running = countdownText(event, now).startsWith("En cours");
    const led = running ? null : ledCountdown(event, now);
    const whenText = countdownText(event, now);
    const when = led
      ? `<span class="next-event-when next-event-led" data-countdown="${esc(occStart(event))}" data-countdown-end="${esc(occEnd(event) || "")}" data-all-day="0" data-led="1" aria-live="polite"><span class="visually-hidden">${esc(whenText)}</span>${ledHtml(led)}</span>`
      : `<span class="next-event-when" data-countdown="${esc(occStart(event))}" data-countdown-end="${esc(occEnd(event) || "")}" data-all-day="${event.all_day ? 1 : 0}" aria-live="polite">${esc(whenText)}</span>`;
    // "Prochain cours" when the event looks like a class, otherwise "Prochain événement".
    const course = /\b(cours|course|class|lesson|module)\b/i.test(`${event.category || ""} ${event.title || ""}`);
    return `<section class="panel next-event ${band ? "is-band" : ""} ${running ? "is-running" : ""}" style="--hue:${eventHue(event)}" aria-labelledby="nextEventHeading">
      <header class="panel-header"><div><h2 class="panel-title" id="nextEventHeading">${icons.calendar}${running ? "En ce moment" : course ? "Prochain cours" : "Prochain événement"}</h2></div>
        ${when}</header>
      <p class="next-event-title">${esc(event.title)}</p>
      ${event.location ? `<p class="next-event-place">${icons.pin}<span>${esc(event.location)}</span></p>` : ""}
      <p class="next-event-meta"><span class="category-dot" aria-hidden="true"></span>${esc(event.category || "Calendrier")} · ${event.all_day ? "toute la journée" : `${timeLabel(occStart(event))}${occEnd(event) ? `–${timeLabel(occEnd(event))}` : ""}`}</p>
      <div class="settings-actions"><button class="btn btn-small" type="button" onclick="HelvyxUI.openEventDialog(${Number(event.id)})">Détails</button><button class="btn btn-small btn-quiet" type="button" onclick="HelvyxUI.navigate('calendar')">Voir l’agenda</button></div>
    </section>`;
  }

  // ---------- Today timeline ----------
  // Events as blocks on an hour axis, timed tasks at their hour, untimed tasks in
  // an "À caser" tray, and a red "now" line (the only red in this panel).
  const HOUR_PX = 56;
  function dayTimeline(events, tasks, linkedItems, now) {
    const timedEvents = events.filter((event) => !event.all_day);
    const allDay = events.filter((event) => event.all_day);
    const timedTasks = tasks.filter((task) => !task.due_all_day);
    const tray = tasks.filter((task) => task.due_all_day);
    const day = startOfLocalDay(now);
    const minutesOf = (value) => Math.max(0, Math.round((new Date(value) - day) / 60000));
    const starts = [...timedEvents.map((e) => minutesOf(occStart(e))), ...timedTasks.map((t) => minutesOf(t.due_at)), now.getHours() * 60];
    const ends = [...timedEvents.map((e) => minutesOf(occEnd(e) || occStart(e)) + 30), ...timedTasks.map((t) => minutesOf(t.due_at) + 30), now.getHours() * 60 + 60];
    const first = Math.min(8, Math.floor(Math.min(...starts) / 60));
    const last = Math.min(24, Math.max(18, Math.ceil(Math.max(...ends) / 60)));
    const top = (minutes) => ((minutes - first * 60) / 60) * HOUR_PX;
    // Overlapping events share the width in lanes.
    const placed = timedEvents
      .map((event) => ({ event, start: minutesOf(occStart(event)), end: Math.max(minutesOf(occEnd(event) || occStart(event)), minutesOf(occStart(event)) + 30) }))
      .sort((a, b) => a.start - b.start);
    const lanes = [];
    placed.forEach((item) => {
      let lane = lanes.findIndex((laneEnd) => laneEnd <= item.start);
      if (lane === -1) { lane = lanes.length; lanes.push(0); }
      lanes[lane] = item.end;
      item.lane = lane;
    });
    const laneCount = Math.max(1, lanes.length);
    const count = timedEvents.length + allDay.length + tasks.length;
    const hours = [];
    for (let h = first; h <= last; h += 1) hours.push(`<span class="tl-hour" style="top:${top(h * 60)}px">${String(h).padStart(2, "0")}:00</span>`);
    const nowMinutes = now.getHours() * 60 + now.getMinutes();
    const nowLine = nowMinutes >= first * 60 && nowMinutes <= last * 60
      ? `<div class="tl-now" data-now-line data-first="${first}" style="top:${top(nowMinutes)}px"><span>${timeLabel(now)}</span></div>` : "";
    const eventBlocks = placed.map(({ event, start, end, lane }) => `<button class="tl-event ${new Date(occEnd(event) || occStart(event)) < now ? "is-past" : ""}" type="button" style="--hue:${eventHue(event)};top:${top(start)}px;height:${Math.max(((end - start) / 60) * HOUR_PX - 4, 40)}px;left:calc(${(lane / laneCount) * 100}% + 2px);width:calc(${100 / laneCount}% - 4px)" onclick="HelvyxUI.openEventDialog(${Number(event.id)})">
        <span class="tl-event-time">${timeLabel(occStart(event))}${occEnd(event) ? `–${timeLabel(occEnd(event))}` : ""}</span>
        <span class="tl-event-title">${esc(event.title)}</span>
        ${event.location ? `<span class="tl-event-place">${esc(event.location)}</span>` : ""}
      </button>`).join("");
    const taskMarks = timedTasks.map((task) => `<button class="tl-task" type="button" style="top:${top(minutesOf(task.due_at)) - 14}px" onclick="HelvyxUI.openTaskDetail(${Number(task.id)})">${icons.check}<span>${esc(task.title)}</span><time datetime="${esc(task.due_at)}">${timeLabel(task.due_at)}</time></button>`).join("");
    // Phone: the same day as a vertical list, with the "now" marker between items.
    const rows = [
      ...timedEvents.map((event) => ({ at: new Date(occStart(event)), html: eventRow(event, linkedItems) })),
      ...timedTasks.map((task) => ({ at: new Date(task.due_at), html: taskRow(task) })),
    ].sort((a, b) => a.at - b.at);
    let nowPlaced = false;
    const list = rows.map((row) => {
      let html = "";
      if (!nowPlaced && row.at > now) { html += `<div class="tl-now-row" aria-label="Maintenant, ${timeLabel(now)}"><span>${timeLabel(now)}</span></div>`; nowPlaced = true; }
      return html + row.html;
    }).join("") + (!nowPlaced && rows.length ? `<div class="tl-now-row"><span>${timeLabel(now)}</span></div>` : "");
    return `<section class="panel day-panel" aria-labelledby="todayHeading">
      <header class="panel-header">
        <div><h2 class="panel-title" id="todayHeading">Ma journée</h2><p class="panel-description">${count ? `${plural(timedEvents.length + allDay.length, "événement")} · ${plural(tasks.length, "tâche")} aujourd’hui.` : "Rien de prévu aujourd’hui."}</p></div>
        <span class="panel-count">${count}</span>
      </header>
      ${allDay.length ? `<div class="tl-allday">${allDay.map((event) => eventCard(event, linkedItems)).join("")}</div>` : ""}
      ${tray.length ? `<div class="tl-tray" aria-label="À caser aujourd’hui"><span class="agenda-tasks-label">À caser</span>${tray.map(agendaTaskChip).join("")}</div>` : ""}
      ${timedEvents.length || timedTasks.length
        ? `<div class="tl-grid" style="height:${(last - first) * HOUR_PX + 8}px">${hours.join("")}<div class="tl-track">${eventBlocks}${taskMarks}${nowLine}</div></div>
          <div class="tl-list list">${list}</div>`
        : emptyHtml("La journée est dégagée.", "Ajoute une tâche ou un événement pour la remplir.", "Ajouter une tâche", () => openTaskComposer())}
    </section>`;
  }

  // Moves the "now" line and countdowns every 30 s without re-rendering the page.
  function tickClock() {
    const now = new Date();
    document.querySelectorAll("[data-now-line]").forEach((line) => {
      const first = Number(line.dataset.first);
      line.style.top = `${((now.getHours() * 60 + now.getMinutes() - first * 60) / 60) * HOUR_PX}px`;
      line.querySelector("span").textContent = timeLabel(now);
    });
    document.querySelectorAll("[data-countdown]").forEach((node) => {
      const event = { occurrence_start: node.dataset.countdown, occurrence_end: node.dataset.countdownEnd || null, all_day: node.dataset.allDay === "1" };
      const text = countdownText(event, now);
      if (!node.dataset.led) {
        node.textContent = text;
        return;
      }
      const led = ledCountdown(event, now);
      node.innerHTML = led ? `<span class="visually-hidden">${esc(text)}</span>${ledHtml(led)}` : esc(text);
    });
  }

  function taskRowAction(task) {
    return `<button class="btn btn-small btn-quiet" type="button" aria-label="Voir « ${esc(task.title)} » dans Tâches" onclick="HelvyxUI.openTask(${Number(task.id)})">Voir</button>`;
  }

  function openTasks(filter) {
    state.taskFilter = filter;
    state.taskQuery = "";
    navigate("tasks");
  }

  // ---------- Tasks: board + list, filters, cards ----------
  // Capabilities appear as the API grows: a control is shown only when its field exists.
  function taskCaps(tasks) {
    const any = (predicate) => tasks.some(predicate);
    return {
      tags: any((task) => Array.isArray(task.tags)),
      checklist: any((task) => Array.isArray(task.checklist) || typeof task.checklist_total === "number"),
      description: any((task) => "description" in task),
      recurrence: any((task) => "recurrence" in task),
      remove: any((task) => "deletable" in task),
    };
  }

  const PRIORITY_LABEL = { 3: "Très importante", 2: "Importante", 1: "Basse", 0: "Normale" };
  const BOARD_COLUMNS = [
    ["overdue", "À décider", "Date passée : termine, reporte ou garde en retard."],
    ["today", "Aujourd’hui", "À terminer aujourd’hui."],
    ["week", "Cette semaine", "Les 7 prochains jours."],
    ["later", "Plus tard", "Plus loin, ou sans date."],
    ["done", "Fait", "Terminées récemment."],
  ];

  function readPref(key, fallback) {
    try { return localStorage.getItem(`helvyx-${key}`) || fallback; } catch { return fallback; }
  }

  function writePref(key, value) {
    try { localStorage.setItem(`helvyx-${key}`, value); } catch { /* per-viewer convenience only */ }
  }

  function startOfDay(offsetDays = 0) {
    const date = startOfLocalDay(new Date());
    date.setDate(date.getDate() + offsetDays);
    return date;
  }

  // All-day tasks (due_all_day) show only their date; timed ones show the time too.
  function dueLabel(task, options = {}) {
    if (!task.due_at) return "";
    return task.due_all_day
      ? formatDate(task.due_at, { ...options, dateOnly: true })
      : formatDate(task.due_at, options);
  }

  // Relative label for due chips: "dans 2 h", "demain 14:00", "lundi 09:00". Overdue dates and dates a week or more
  // away keep the absolute label (fallbackOptions), so red stays reserved for overdue.
  function dueChip(task, now = new Date(), fallbackOptions = {}) {
    if (!task.due_at) return "";
    const due = new Date(task.due_at);
    if (Number.isNaN(due.getTime())) return dueLabel(task, fallbackOptions);
    const days = Math.round((startOfLocalDay(due) - startOfLocalDay(now)) / 86400000);
    // An all-day task is due on its day, so it is only overdue from the next day on.
    if (task.due_all_day ? days < 0 : due.getTime() < now.getTime()) return dueLabel(task, fallbackOptions);
    const time = task.due_all_day ? "" : ` ${due.toLocaleTimeString("fr-CH", { hour: "2-digit", minute: "2-digit" })}`;
    if (days === 0 && !task.due_all_day) {
      const minutes = Math.round((due - now) / 60000);
      if (minutes < 60) return `dans ${Math.max(1, minutes)} min`;
      if (minutes < 360) return `dans ${Math.round(minutes / 60)} h`;
    }
    if (days === 0) return `aujourd’hui${time}`;
    if (days === 1) return `demain${time}`;
    if (days < 7) return `${new Intl.DateTimeFormat("fr-CH", { weekday: "long" }).format(due)}${time}`;
    return dueLabel(task, fallbackOptions);
  }

  function isoDate(date) {
    return localDateTimeValue(date).slice(0, 10);
  }

  // Body for a due change: a date alone is an all-day due date.
  function duePatch(date, time) {
    if (!date) return { due_at: null };
    if (!time) return { due_date: date };
    return { due_at: combineDue(date, time) };
  }

  function taskBucket(task) {
    if (task.status === "done") return "done";
    if (task.status === "dismissed") return null;
    if (task.status === "late" || isOverdue(task)) return "overdue";
    if (!task.due_at) return "later";
    const due = new Date(task.due_at).getTime();
    if (due < startOfDay(1).getTime()) return "today";
    if (due < startOfDay(7).getTime()) return "week";
    return "later";
  }

  function taskTags(task) {
    return Array.isArray(task.tags) ? task.tags : [];
  }

  function checklistCount(task) {
    if (Array.isArray(task.checklist) && task.checklist.length) {
      return { done: task.checklist.filter((entry) => entry.done).length, total: task.checklist.length };
    }
    if (Number(task.checklist_total) > 0) return { done: Number(task.checklist_done) || 0, total: Number(task.checklist_total) };
    return null;
  }

  function checklistBadge(task) {
    const count = checklistCount(task);
    if (!count) return "";
    return `<span class="checklist-count ${count.done === count.total ? "is-complete" : ""}" title="Liste de contrôle">${icons.tasks}<span>${count.done}/${count.total}</span><span class="visually-hidden"> éléments cochés</span></span>`;
  }

  // Cards: priority as 1–3 marks plus a hidden label (shape, not colour alone).
  function priorityMark(task) {
    const priority = Number(task.priority) || 0;
    if (priority < 2 && priority !== 1) return "";
    const marks = { 3: "!!!", 2: "!!", 1: "↓" }[priority];
    return `<span class="prio-mark p${priority}" title="${PRIORITY_LABEL[priority]}" aria-label="Priorité ${PRIORITY_LABEL[priority].toLowerCase()}">${marks}</span>`;
  }

  function priorityTag(task) {
    const priority = Number(task.priority) || 0;
    if (priority === 3) return '<span class="tag is-error">Très importante</span>';
    if (priority === 2) return '<span class="tag is-pending">Importante</span>';
    if (priority === 1) return '<span class="tag is-quiet">Basse</span>';
    return "";
  }

  function taskPassesFilters(task) {
    const filters = state.taskFilters;
    const query = (state.taskQuery || "").trim().toLocaleLowerCase("fr");
    if (query && !`${task.title} ${task.category || ""} ${taskTags(task).join(" ")} ${task.description || ""}`.toLocaleLowerCase("fr").includes(query)) return false;
    if (filters.priority !== "" && String(Number(task.priority) || 0) !== filters.priority) return false;
    if (filters.category && (task.category || "") !== filters.category) return false;
    if (filters.tag && !taskTags(task).includes(filters.tag)) return false;
    return true;
  }

  // One line of labels on a board card: the first two, then "+N" (its tooltip lists them all).
  function cardLabels(task) {
    const labels = [...(task.category ? [task.category] : []), ...taskTags(task).map((tag) => `#${tag}`)];
    if (!labels.length) return "";
    const rest = labels.length - 2;
    const chips = labels.slice(0, 2).map((label) => `<span class="tag" title="${esc(label)}">${esc(label)}</span>`).join("");
    const more = rest > 0 ? `<span class="tag is-more" title="${esc(labels.join(", "))}">+${rest}<span class="visually-hidden"> : ${esc(labels.slice(2).join(", "))}</span></span>` : "";
    return `<div class="task-card-labels">${chips}${more}</div>`;
  }

  function taskCard(task) {
    const id = Number(task.id);
    const bucket = taskBucket(task);
    const done = task.status === "done";
    const due = task.due_at
      ? `<time class="task-card-due ${isOverdue(task) ? "is-overdue" : bucket === "today" ? "is-today" : ""}" datetime="${esc(task.due_at)}">${icons.clock}${dueChip(task, new Date(), { weekday: "short" })}</time>`
      : '<span class="task-card-due is-none">Sans date</span>';
    const moveTargets = BOARD_COLUMNS.filter(([key]) => key !== bucket && key !== "overdue");
    return `<article class="task-card ${done ? "is-done" : ""} ${isOverdue(task) ? "is-overdue" : ""} ${task.status === "late" ? "is-late" : ""}" data-task-id="${id}" data-bucket="${bucket}">
      <div class="task-card-head">
        ${done
          ? `<button class="task-mark is-checked" type="button" aria-label="Rouvrir « ${esc(task.title)} »" title="Rouvrir" onclick="HelvyxUI.taskAction(${id},'reopen',this,'list')">${icons.check}</button>`
          : `<button class="task-mark" type="button" aria-label="Marquer « ${esc(task.title)} » comme terminée" onclick="HelvyxUI.taskAction(${id},'complete',this,'list')">${icons.check}</button>`}
        <button class="task-card-title" type="button" onclick="HelvyxUI.openTaskDetail(${id})">${esc(task.title)}</button>
      </div>
      <div class="task-card-meta">${priorityMark(task)}${due}${isOverdue(task) ? '<span class="tag is-overdue">À décider</span>' : ""}${task.status === "late" ? '<span class="tag is-late">Gardée en retard</span>' : ""}${checklistBadge(task)}${task.recurrence ? `<span class="tag is-quiet" title="Tâche récurrente">${icons.sync}<span class="visually-hidden">Récurrente</span></span>` : ""}</div>
      ${cardLabels(task)}
      ${done ? "" : `<details class="move-menu">
        <summary title="Déplacer">${icons.more}<span class="visually-hidden">Déplacer « ${esc(task.title)} »</span></summary>
        <div class="move-menu-list">${moveTargets.map(([key, label]) => `<button type="button" onclick="HelvyxUI.moveTask(${id},'${key}')">${label}</button>`).join("")}</div>
      </details>`}
    </article>`;
  }

  function taskToolbar(tasks, caps) {
    const categories = [...new Set(tasks.map((task) => task.category).filter(Boolean))].sort((a, b) => a.localeCompare(b, "fr"));
    const tags = caps.tags ? [...new Set(tasks.flatMap(taskTags))].sort((a, b) => a.localeCompare(b, "fr")) : [];
    const filters = state.taskFilters;
    const option = (value, label, current) => `<option value="${esc(value)}" ${current === value ? "selected" : ""}>${esc(label)}</option>`;
    const active = filters.priority !== "" || filters.category || filters.tag || state.taskQuery;
    const count = [filters.priority !== "", filters.category, filters.tag].filter(Boolean).length;
    const wide = window.matchMedia("(min-width: 801px)").matches;
    return `<div class="task-toolbar">
      <label class="search-bar">${icons.search}<span class="visually-hidden">Rechercher dans les tâches</span><input id="taskSearch" type="search" placeholder="Rechercher…" value="${esc(state.taskQuery)}"></label>
      <details class="filters-disclosure disclosure" ${wide || count ? "open" : ""}><summary>Filtres${count ? ` (${count})` : ""}</summary>
      <div class="task-toolbar-filters">
        <label class="form-field compact-field"><span class="field-name">Priorité</span><select data-task-filter="priority">${option("", "Priorité", filters.priority)}${[3, 2, 0, 1].map((p) => option(String(p), PRIORITY_LABEL[p], filters.priority)).join("")}</select></label>
        <label class="form-field compact-field"><span class="field-name">Catégorie</span><select data-task-filter="category">${option("", "Catégorie", filters.category)}${categories.map((name) => option(name, name, filters.category)).join("")}</select></label>
        ${caps.tags ? `<label class="form-field compact-field"><span class="field-name">Étiquette</span><select data-task-filter="tag">${option("", "Étiquette", filters.tag)}${tags.map((name) => option(name, `#${name}`, filters.tag)).join("")}</select></label>` : ""}
        ${active ? '<button class="btn btn-small btn-quiet" type="button" onclick="HelvyxUI.clearTaskFilters()">Effacer les filtres</button>' : ""}
      </div>
      </details>
    </div>`;
  }

  async function viewTasks(seq = state.refreshSeq) {
    const page = document.getElementById("pageView");
    showSkeleton(page, "Chargement des tâches");
    const [tasks, categories] = await Promise.all([
      recentTasks(),
      state.categories ? Promise.resolve(state.categories) : api("/api/categories"),
    ]);
    if (seq !== state.refreshSeq) return; // a newer refresh owns the page
    state.categories = categories;
    state.allTasks = tasks;
    const caps = taskCaps(tasks);
    state.taskCaps = caps;
    const focusTarget = state.focusTask ? tasks.find((task) => Number(task.id) === state.focusTask) : null;
    if (focusTarget) {
      state.taskFilter = filterForTask(focusTarget);
      state.taskMode = "list";
    }
    const mode = state.taskMode || readPref("task-mode", "list");
    state.taskMode = mode;
    const actions = `<div class="segmented" role="group" aria-label="Affichage">
        <button type="button" aria-pressed="${mode === "list"}" onclick="HelvyxUI.setTaskMode('list')">${icons.tasks}<span>Liste</span></button>
        <button type="button" aria-pressed="${mode === "board"}" onclick="HelvyxUI.setTaskMode('board')">${icons.today}<span>Tableau</span></button>
      </div>
      <button class="btn btn-primary new-task-action" type="button" onclick="HelvyxUI.openTaskComposer()">${icons.add}<span>Nouvelle tâche</span></button>`;
    setTaskBadge(tasks);
    if (seq !== state.refreshSeq) return; // a newer refresh owns the page
    page.innerHTML = `${pageHeader("Tâches", "Organise, priorise et déplace tes tâches. Une décision explicite quand une échéance est dépassée.", actions)}
      <section class="panel task-filters-panel">
        ${taskToolbar(tasks, caps)}
        ${mode === "list" ? `<div class="task-filters" role="group" aria-label="Filtrer par état">
          ${[
            ["active", "À faire"],
            ["today", "Aujourd’hui"],
            ["review", "À décider"],
            ["late", "Gardées en retard"],
            ["done", "Terminées"],
            ["dismissed", "Retirées"],
          ].map(([key, label]) => `<button class="filter-tab" type="button" aria-pressed="${state.taskFilter === key}" onclick="HelvyxUI.setTaskFilter('${key}')">${label}<span> ${tasks.filter((task) => taskMatchesFilter(task, key) && taskPassesFilters(task)).length}</span></button>`).join("")}
        </div>` : ""}
      </section>
      ${mode === "board" ? '<div class="task-board" id="taskBoard"></div>' : '<section class="panel"><div id="taskList" class="list"></div></section>'}`;
    document.getElementById("taskSearch").addEventListener("input", (event) => {
      state.taskQuery = event.target.value;
      renderTaskCollection();
    });
    page.querySelectorAll("[data-task-filter]").forEach((select) => select.addEventListener("change", () => {
      state.taskFilters[select.dataset.taskFilter] = select.value;
      refresh({ quiet: true });
    }));
    renderTaskCollection();
    // Phone: the filters scroll sideways, so bring the selected one back into view after a redraw.
    const filters = page.querySelector(".task-filters");
    const selected = filters?.querySelector('[aria-pressed="true"]');
    if (selected) filters.scrollLeft = Math.max(0, selected.getBoundingClientRect().right - filters.getBoundingClientRect().right);
    if (state.focusTask) {
      const row = document.querySelector(`#pageView [data-task-id="${state.focusTask}"]`);
      state.focusTask = null;
      if (row) highlightRow(row);
    }
  }

  function renderTaskCollection() {
    if (document.getElementById("taskBoard")) renderTaskBoard();
    else renderTaskList();
  }

  function renderTaskBoard() {
    const board = document.getElementById("taskBoard");
    if (!board) return;
    const tasks = (state.allTasks || []).filter(taskPassesFilters);
    const columns = BOARD_COLUMNS.map(([key, label, hint]) => {
      let items = tasks.filter((task) => taskBucket(task) === key);
      if (key === "done") items = items.sort((a, b) => String(b.done_at || "").localeCompare(String(a.done_at || ""))).slice(0, 12);
      else items = items.sort((a, b) => (Number(b.priority) || 0) - (Number(a.priority) || 0) || String(a.due_at || "9999").localeCompare(String(b.due_at || "9999")));
      return `<section class="board-column" data-column="${key}" aria-labelledby="col-${key}">
        <header class="board-column-head"><h2 id="col-${key}">${label}</h2><span class="panel-count ${key === "overdue" && items.length ? "is-danger" : ""}">${items.length}</span></header>
        <p class="board-column-hint">${hint}</p>
        <div class="board-column-cards">${items.map(taskCard).join("") || '<p class="board-empty">Aucune tâche.</p>'}</div>
      </section>`;
    }).join("");
    board.innerHTML = columns;
    bindBoardDrag(board);
    bindBoardFade(board);
    hidePendingRows();
  }

  // The right-edge fade means "more columns": it is dropped once the board is scrolled to its end.
  function syncBoardFade(board) {
    board.classList.toggle("is-scroll-end", board.scrollLeft + board.clientWidth >= board.scrollWidth - 2);
  }
  function bindBoardFade(board) {
    syncBoardFade(board);
    board.onscroll = () => syncBoardFade(board); // a property, not addEventListener: re-renders must not stack listeners
  }

  // Desktop drag & drop. Touch and keyboard use the "Déplacer" menu on each card.
  function bindBoardDrag(board) {
    if (!window.matchMedia("(pointer: fine)").matches) return;
    board.querySelectorAll(".task-card:not(.is-done)").forEach((card) => {
      card.draggable = true;
      card.addEventListener("dragstart", (event) => {
        event.dataTransfer.setData("text/plain", card.dataset.taskId);
        event.dataTransfer.effectAllowed = "move";
        card.classList.add("is-dragging");
        board.classList.add("is-dragging");
      });
      card.addEventListener("dragend", () => {
        card.classList.remove("is-dragging");
        board.classList.remove("is-dragging");
        board.querySelectorAll(".is-drop-target").forEach((column) => column.classList.remove("is-drop-target"));
      });
    });
    board.querySelectorAll(".board-column").forEach((column) => {
      if (column.dataset.column === "overdue") return;
      column.addEventListener("dragover", (event) => {
        event.preventDefault();
        column.classList.add("is-drop-target");
      });
      column.addEventListener("dragleave", (event) => {
        if (!column.contains(event.relatedTarget)) column.classList.remove("is-drop-target");
      });
      column.addEventListener("drop", (event) => {
        event.preventDefault();
        column.classList.remove("is-drop-target");
        const id = Number(event.dataTransfer.getData("text/plain"));
        if (id) moveTask(id, column.dataset.column);
      });
    });
  }

  function atTime(date, hours, minutes = 0) {
    const copy = new Date(date);
    copy.setHours(hours, minutes, 0, 0);
    return copy;
  }

  // Date a task gets when it is moved into a board column.
  function dueForColumn(task, column) {
    const now = new Date();
    const current = task.due_at ? new Date(task.due_at) : null;
    if (column === "today") {
      const keepTime = current && current.getHours() + current.getMinutes() > 0;
      let due = keepTime ? atTime(now, current.getHours(), current.getMinutes()) : atTime(now, 18);
      if (due <= now) due = new Date(Math.ceil((now.getTime() + 30 * 60000) / (15 * 60000)) * 15 * 60000);
      return due;
    }
    if (column === "week") {
      if (current && current >= startOfDay(1) && current < startOfDay(7)) return current;
      return atTime(startOfDay(1), current ? current.getHours() || 9 : 9, current ? current.getMinutes() : 0);
    }
    if (column === "later") return atTime(startOfDay(7), 9);
    return null;
  }

  async function moveTask(id, column) {
    const task = (state.allTasks || []).find((entry) => Number(entry.id) === Number(id));
    if (!task) return;
    document.querySelectorAll(".move-menu[open]").forEach((menu) => menu.removeAttribute("open"));
    if (column === "overdue") return toast("Une tâche passe en retard toute seule quand sa date est dépassée.");
    if (column === "done") return taskAction(id, "complete", null, "list");
    if (taskBucket(task) === column) return;
    const due = dueForColumn(task, column);
    const previous = task.due_at ? (task.due_all_day ? { due_date: isoDate(task.due_at) } : { due_at: task.due_at }) : { due_at: null };
    const body = task.due_all_day ? { due_date: isoDate(due) } : { due_at: due.toISOString() };
    try {
      await api(`/api/tasks/${id}`, { method: "PATCH", body: JSON.stringify(body) });
      await refresh({ quiet: true });
      toast(`« ${task.title} » : ${formatDate(due, task.due_all_day ? { weekday: "long", dateOnly: true } : { weekday: "long" })}.`, {
        label: "Annuler",
        run: async () => {
          try {
            await api(`/api/tasks/${id}`, { method: "PATCH", body: JSON.stringify(previous) });
            await refresh({ quiet: true });
            toast("Déplacement annulé.");
          } catch (failure) {
            toast(failure.message);
          }
        },
      });
    } catch (failure) {
      toast(failure.message);
    }
  }

  function setTaskMode(mode) {
    state.taskMode = mode;
    writePref("task-mode", mode);
    refresh();
  }

  function clearTaskFilters() {
    state.taskFilters = { priority: "", category: "", tag: "" };
    state.taskQuery = "";
    refresh({ quiet: true });
  }

  function taskMatchesFilter(task, filter) {
    if (filter === "active") return task.status === "open" || task.status === "late";
    if (filter === "today") return task.status === "open" && task.due_at && sameDay(task.due_at, new Date()) && !isOverdue(task);
    if (filter === "review") return isOverdue(task);
    return task.status === filter;
  }

  function renderTaskList() {
    const target = document.getElementById("taskList");
    if (!target) return;
    const tasks = (state.allTasks || []).filter((task) => taskMatchesFilter(task, state.taskFilter) && taskPassesFilters(task));
    if (!tasks.length) {
      const [title, hint, label, action] = {
        today: ["Rien d’autre prévu aujourd’hui.", "Les tâches avec une échéance aujourd’hui apparaissent ici.", "Voir toutes les tâches", () => setTaskFilter("active")],
        review: ["Aucune échéance à décider.", "Si une date passe, Helvyx te demandera quoi faire à la prochaine ouverture.", "Voir les tâches actives", () => setTaskFilter("active")],
        done: ["Aucune tâche terminée pour l’instant.", "Une tâche terminée reste ici 24 h, puis tu la retrouves dans la Corbeille.", "Ouvrir la Corbeille", () => navigate("trash")],
        dismissed: ["Aucune tâche retirée.", "Retirer une tâche la masque seulement dans Helvyx ; la source reste intacte.", "Ouvrir la Corbeille", () => navigate("trash")],
      }[state.taskFilter] || ["Ta liste est vide.", "Ajoute une tâche, ou transforme un événement du calendrier en action concrète.", "Créer une tâche", () => openTaskComposer()];
      target.replaceChildren(emptyState(title, hint, label, action));
      return;
    }
    // Open tasks first (overdue, then by due date, no date last), then done ones: the tower order.
    const ordered = [...tasks].sort((a, b) =>
      (a.status === "done") - (b.status === "done")
      || String(a.due_at || "9999").localeCompare(String(b.due_at || "9999")));
    target.innerHTML = ordered.map((task, i) => taskRow(task, "list", i + 1)).join("");
    hydrateMarkdown(target);
    hidePendingRows();
  }

  function setTaskFilter(filter) {
    state.taskFilter = filter;
    refresh();
  }

  const TASK_MESSAGES = {
    complete: "Tâche terminée.",
    keep_overdue: "Tâche gardée dans « En retard ».",
    reschedule: "Nouvelle échéance enregistrée.",
    dismiss: "Tâche retirée de Helvyx. La source n’a pas été modifiée.",
    reopen: "Tâche rouverte.",
  };
  const UNDOABLE = ["complete", "keep_overdue", "dismiss"];

  function hidePendingRows() {
    const pending = state.pendingAction;
    document.querySelectorAll("#pageView [data-task-id]").forEach((row) => {
      row.hidden = Boolean(pending && Number(row.dataset.taskId) === pending.id);
      row.classList.remove("is-completing");
    });
  }

  // Sends a delayed action now (navigation, a second action, the app going to background).
  function commitPendingAction({ keepalive = false } = {}) {
    const pending = state.pendingAction;
    if (!pending) return null;
    clearTimeout(pending.timer);
    state.pendingAction = null;
    const body = JSON.stringify({ action: pending.action });
    if (keepalive) {
      // The page may die before the reply: remember the action, clear it on success,
      // and check it against the server on the next start (checkUnsentAction).
      storeUnsentAction(pending);
      fetch(`/api/tasks/${pending.id}/action`, { method: "POST", credentials: "same-origin", keepalive: true, headers: { "Content-Type": "application/json" }, body })
        .then((response) => { if (response.ok) storeUnsentAction(null); })
        .catch(() => {});
      return null;
    }
    return api(`/api/tasks/${pending.id}/action`, { method: "POST", body })
      .then(() => refresh({ quiet: true }))
      .catch((failure) => {
        hidePendingRows();
        toast(`L’action n’a pas pu être enregistrée : ${failure.message}`);
      });
  }

  const UNSENT_KEY = "helvyx-unsent-action";
  const ACTION_RESULT = { complete: "done", keep_overdue: "late", dismiss: "dismissed" };

  function storeUnsentAction(pending) {
    try {
      if (pending) localStorage.setItem(UNSENT_KEY, JSON.stringify({ id: pending.id, action: pending.action }));
      else localStorage.removeItem(UNSENT_KEY);
    } catch { /* storage unavailable: nothing to remember */ }
  }

  // After boot: if a decision sent while the app was closing never reached the server, say so.
  async function checkUnsentAction() {
    let unsent = null;
    try { unsent = JSON.parse(localStorage.getItem(UNSENT_KEY) || "null"); } catch { return; }
    if (!unsent) return;
    try {
      const tasks = await api("/api/tasks?view=all&recent_done=true");
      const task = tasks.find((item) => Number(item.id) === Number(unsent.id));
      storeUnsentAction(null);
      if (task && task.status !== ACTION_RESULT[unsent.action]) {
        toast(`Une action sur « ${task.title} » n’a pas été enregistrée à la fermeture. Refais-la si besoin.`);
      }
    } catch { /* offline: keep the flag for the next start */ }
  }

  // Today and Tâches: hide the row, wait UNDO_DELAY, then send. "Annuler" in the toast cancels.
  function deferTaskAction(id, action) {
    commitPendingAction();
    state.pendingAction = { id, action, timer: setTimeout(() => commitPendingAction(), UNDO_DELAY) };
    const rows = action === "complete" ? document.querySelectorAll(`#pageView .task-row[data-task-id="${id}"]`) : [];
    rows.forEach((row) => row.classList.add("is-completing"));
    if (rows.length) setTimeout(hidePendingRows, 150); // lets the row fade (--duration-fast) before it goes
    else hidePendingRows();
    toast(TASK_MESSAGES[action], {
      label: "Annuler",
      run: () => {
        if (state.pendingAction?.id !== id) {
          toast("Trop tard : l’action est déjà envoyée.");
          return;
        }
        clearTimeout(state.pendingAction.timer);
        state.pendingAction = null;
        hidePendingRows();
        toast("Action annulée. Rien n’a changé.");
      },
    });
  }

  async function taskAction(id, action, button, context = "list") {
    if (context !== "dialog" && UNDOABLE.includes(action)) {
      deferTaskAction(Number(id), action);
      return;
    }
    const previous = button?.innerHTML;
    if (button) {
      button.disabled = true;
      button.textContent = "…";
    }
    try {
      let dueAt;
      if (action === "reschedule") {
        const input = document.getElementById(`reschedule-date-${context}-${id}`);
        dueAt = input?.value ? dateValueToIso(input.value) : null;
        if (!dueAt) throw new Error("Choisis une date et une heure.");
      }
      await api(`/api/tasks/${id}/action`, {
        method: "POST",
        body: JSON.stringify({ action, ...(dueAt ? { due_at: dueAt } : {}) }),
      });
      await refresh({ quiet: true });
      toast(TASK_MESSAGES[action] || "Tâche mise à jour.");
    } catch (failure) {
      toast(failure.message);
      if (button) {
        button.disabled = false;
        button.innerHTML = previous;
      }
    }
  }

  function toggleReschedule(id, prefix) {
    const form = document.getElementById(`reschedule-${prefix}-${id}`);
    if (!form) return;
    form.hidden = !form.hidden;
    if (!form.hidden) document.getElementById(`reschedule-date-${prefix}-${id}`)?.focus();
    else flushPendingRefresh();
  }

  async function snoozeTask(id, preset, button, context) {
    button.disabled = true;
    try {
      const updated = await api(`/api/tasks/${id}/action`, { method: "POST", body: JSON.stringify({ action: "snooze", preset }) });
      await refresh({ quiet: true });
      toast(`Reportée : ${updated?.remind_at ? formatDate(updated.remind_at, { weekday: "long" }) : button.textContent}.`);
    } catch (failure) {
      button.disabled = false;
      toast(failure.message);
    }
  }

  async function saveReschedule(id, prefix, button) {
    return taskAction(id, "reschedule", button, prefix);
  }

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
    return `<div class="segmented priority-picker" role="radiogroup" aria-label="Priorité">
      ${[1, 0, 2, 3].map((p) => `<label><input type="radio" name="${name}" value="${p}" ${Number(value) === p ? "checked" : ""}><span>${PRIORITY_LABEL[p]}</span></label>`).join("")}
    </div>`;
  }

  function dueShortcuts(target) {
    const monday = startOfDay((8 - new Date().getDay()) % 7 || 7);
    return `<div class="due-shortcuts" data-due-target="${target}">
      <button type="button" data-date="${localDateTimeValue(startOfDay(0)).slice(0, 10)}">Aujourd’hui</button>
      <button type="button" data-date="${localDateTimeValue(startOfDay(1)).slice(0, 10)}">Demain</button>
      <button type="button" data-date="${localDateTimeValue(monday).slice(0, 10)}">Lundi</button>
      <button type="button" data-date="${localDateTimeValue(startOfDay(7)).slice(0, 10)}">+1 semaine</button>
      <button type="button" data-date="">Sans date</button>
    </div>`;
  }

  function checklistEditor(task, removing = new Map()) {
    const items = Array.isArray(task.checklist) ? [...task.checklist].filter((item) => !removing.has(item.id)).sort((a, b) => (a.position ?? 0) - (b.position ?? 0)) : [];
    return `<section class="sheet-section" aria-labelledby="checklistHeading">
      <h3 id="checklistHeading">Liste de contrôle ${items.length ? `<span class="checklist-count">${items.filter((i) => i.done).length}/${items.length}</span>` : ""}</h3>
      <ul class="checklist" id="checklistItems">${items.map((item, index) => `<li data-check-id="${Number(item.id)}">
        <label class="check"><input type="checkbox" ${item.done ? "checked" : ""} data-check-toggle="${Number(item.id)}"><span>${esc(item.text)}</span></label>
        <span class="checklist-tools">
          <button class="btn btn-icon btn-quiet" type="button" data-check-move="${Number(item.id)}" data-dir="-1" ${index === 0 ? "disabled" : ""} aria-label="Monter « ${esc(item.text)} »">${icons.chevronUp}<span>Monter</span></button>
          <button class="btn btn-icon btn-quiet" type="button" data-check-move="${Number(item.id)}" data-dir="1" ${index === items.length - 1 ? "disabled" : ""} aria-label="Descendre « ${esc(item.text)} »">${icons.chevronDown}<span>Descendre</span></button>
          <button class="btn btn-icon btn-quiet" type="button" data-check-remove="${Number(item.id)}" aria-label="Supprimer « ${esc(item.text)} »">${icons.close}<span>Supprimer</span></button>
        </span>
      </li>`).join("")}</ul>
      <div class="checklist-add" id="checklistAdd"><label class="visually-hidden" for="checklistNew">Nouvel élément</label><input id="checklistNew" maxlength="200" placeholder="Ajouter un élément…" autocomplete="off" enterkeyhint="done"><button class="btn btn-small" type="button" data-check-add>${icons.add}<span>Ajouter</span></button></div>
    </section>`;
  }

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
    if (!task) return toast("Tâche introuvable. Actualise la liste.");
    if (!state.categories) state.categories = await api("/api/categories").catch(() => []);
    state.tagList = await optionalApi("/api/tasks/tags").catch(() => state.tagList || []) || [];
    const caps = state.taskCaps || taskCaps([task]);
    const editable = task.status === "open" || task.status === "late";
    document.getElementById("taskSheet")?.remove();
    const sheet = document.createElement("dialog");
    sheet.id = "taskSheet";
    sheet.className = "sheet";
    sheet.setAttribute("aria-labelledby", "taskSheetTitle");
    sheet.innerHTML = `<form class="sheet-panel" id="taskSheetForm" novalidate>
      <header class="sheet-head">
        <div class="sheet-head-copy">
          <p class="sheet-status">${taskTag(task)}${task.managed_by_source ? '<span class="tag is-quiet">Importée d’une source</span>' : ""}</p>
          <label class="visually-hidden" for="taskSheetTitle">Titre</label>
          <textarea id="taskSheetTitle" name="title" rows="1" maxlength="240" class="sheet-title" ${editable ? "" : "readonly"}>${esc(task.title)}</textarea>
        </div>
        <button class="btn btn-icon btn-quiet" type="button" data-close aria-label="Fermer">${icons.close}<span>Fermer</span></button>
      </header>
      <div class="sheet-body">
        ${editable ? "" : '<p class="field-hint">Cette tâche est terminée ou retirée : ses détails sont en lecture seule.</p>'}
        <section class="sheet-section">
          <h3>Échéance</h3>
          <div class="form-grid">
            <label class="form-field">Date<input name="due_date" type="date" value="${dateInputValue(task.due_at)}" ${editable ? "" : "disabled"}></label>
            <label class="form-field">Heure (facultative)<input name="due_time" type="time" value="${task.due_all_day ? "" : timeInputValue(task.due_at)}" ${editable ? "" : "disabled"}></label>
          </div>
          ${editable ? dueShortcuts("sheet") : ""}
          ${editable ? `<div class="snooze-row" aria-label="Reporter rapidement"><span class="agenda-tasks-label">Reporter</span>${[["1h", "Dans 1 h"], ["evening", "Ce soir 18:00"], ["tomorrow", "Demain 08:00"], ["monday", "Lundi 08:00"]].map(([preset, label]) => `<button type="button" data-snooze="${preset}">${label}</button>`).join("")}</div>` : ""}
        </section>
        <section class="sheet-section">
          <h3>Priorité</h3>
          ${priorityControl("priority", task.priority)}
        </section>
        <section class="sheet-section">
          <label class="form-field">Catégorie<input name="category" list="sheetCategories" maxlength="40" value="${esc(task.category || "")}" placeholder="Sans catégorie" autocomplete="off" ${editable ? "" : "disabled"}></label>
          <datalist id="sheetCategories">${(state.categories || []).map((category) => `<option value="${esc(category.name)}">`).join("")}</datalist>
        </section>
        ${caps.tags ? `<section class="sheet-section"><label class="form-field">Étiquettes<input name="tags" maxlength="200" value="${esc(taskTags(task).join(", "))}" placeholder="stage, oral" autocomplete="off" ${editable ? "" : "disabled"}></label>
          ${editable && (state.tagList || []).length ? `<div class="tag-suggestions" aria-label="Étiquettes fréquentes">${state.tagList.slice(0, 8).map((entry) => `<button type="button" data-add-tag="${esc(entry.tag)}">#${esc(entry.tag)}</button>`).join("")}</div>` : ""}
          <p class="field-hint">Sépare les étiquettes par des virgules.</p></section>` : ""}
        ${caps.description ? `<section class="sheet-section">
          <div class="sheet-md-head"><h3>Notes</h3><div class="segmented" role="group" aria-label="Lire ou modifier">
            <button type="button" data-desc-tab="read" aria-pressed="${Boolean(task.description?.trim())}">Lire</button>
            <button type="button" data-desc-tab="write" aria-pressed="${!task.description?.trim()}">Modifier</button>
          </div></div>
          <div class="doc-rendered sheet-md-preview" data-md ${task.description?.trim() ? "" : "hidden"}>${esc(task.description || "")}</div>
          <textarea name="description" rows="4" maxlength="4000" aria-label="Notes" placeholder="Détails, liens, étapes…" ${task.description?.trim() ? "hidden" : ""}>${esc(task.description || "")}</textarea></section>` : ""}
        ${caps.checklist ? checklistEditor(task, removing) : ""}
        ${caps.recurrence ? `<section class="sheet-section"><label class="form-field">Répétition<select name="recurrence" ${editable ? "" : "disabled"}>
          ${recurrenceOptions(task.recurrence)}
        </select></label>
          ${task.recurrence ? `<label class="form-field">Compter à partir de<select name="recurrence_from" ${editable ? "" : "disabled"}><option value="due" ${task.recurrence.from !== "completion" ? "selected" : ""}>La date prévue (calendrier fixe)</option><option value="completion" ${task.recurrence.from === "completion" ? "selected" : ""}>Le jour où je la termine</option></select></label>` : ""}
          <p class="field-hint">Quand tu termines une tâche répétée, la suivante est créée avec la prochaine date.</p></section>` : ""}
        <p class="form-error" id="taskSheetError" role="alert"></p>
        <p class="save-status" id="taskSheetStatus" role="status" aria-live="polite">Chaque modification s’enregistre automatiquement.</p>
      </div>
      <footer class="sheet-foot">
        <div class="sheet-foot-main">
          ${editable ? `<button class="btn" type="button" data-sheet-action="complete">${icons.check}<span>Terminée</span></button>` : `<button class="btn" type="button" data-sheet-action="reopen">${icons.sync}<span>Rouvrir</span></button>`}
          ${editable && isOverdue(task) ? '<button class="btn" type="button" data-sheet-action="keep_overdue">Garder en retard</button><button class="btn btn-quiet" type="button" data-sheet-reschedule>Reporter</button>' : ""}
        </div>
        <details class="row-more sheet-danger"><summary>${icons.more}<span>Retirer ou supprimer</span></summary><div class="move-menu-list">
          ${editable ? '<button type="button" class="task-dismiss" data-sheet-action="dismiss">Retirer de Helvyx<small>La source reste intacte.</small></button>' : ""}
          <button type="button" class="source-remove" data-sheet-action="delete">Mettre à la corbeille<small>Restaurable pendant 30 jours.</small></button>
        </div></details>
      </footer>
    </form>`;
    document.body.appendChild(sheet);
    setupSheetDrag(sheet);
    const form = sheet.querySelector("form");
    const status = sheet.querySelector("#taskSheetStatus");
    const error = sheet.querySelector("#taskSheetError");
    let saving = Promise.resolve();
    let pending = 0;
    let changed = false;
    const patch = (body, label = "Enregistré.") => {
      error.textContent = "";
      status.textContent = "Enregistrement…";
      pending += 1;
      saving = saving.then(async () => {
        try {
          const updated = await api(`/api/tasks/${task.id}`, { method: "PATCH", body: JSON.stringify(body) });
          if (updated && updated.id) Object.assign(task, updated);
          changed = true;
          if (pending === 1) status.textContent = label;
        } catch (failure) {
          status.textContent = "";
          error.textContent = failure.message;
        } finally {
          pending -= 1;
        }
      });
      return saving;
    };
    const saveDue = () => patch(duePatch(form.elements.due_date.value, form.elements.due_time.value));
    const title = form.elements.title;
    const autoHeight = () => { title.style.height = "auto"; title.style.height = `${title.scrollHeight}px`; };
    title.addEventListener("input", autoHeight);
    title.addEventListener("keydown", (event) => { if (event.key === "Enter") { event.preventDefault(); title.blur(); } });
    form.addEventListener("change", (event) => {
      const field = event.target;
      if (field.name === "title") {
        const value = field.value.trim();
        if (!value) { error.textContent = "Le titre ne peut pas être vide."; field.value = task.title; return; }
        if (value !== task.title) patch({ title: value });
      } else if (field.name === "due_date" || field.name === "due_time") {
        saveDue();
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
      preview.textContent = field.value.trim() || "Rien à afficher pour l’instant.";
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
    // Checklist: each action is its own request; the list re-renders from the server's answer.
    const checklistCall = async (path, options, label) => {
      error.textContent = "";
      try {
        const updated = await api(`/api/tasks/${task.id}/checklist${path}`, options);
        if (updated && updated.id) Object.assign(task, updated);
        const section = sheet.querySelector("#checklistItems")?.closest(".sheet-section");
        if (section) section.outerHTML = checklistEditor(task, removing);
        bindChecklist();
        changed = true;
        status.textContent = label;
        return true;
      } catch (failure) {
        error.textContent = failure.message;
        return false;
      }
    };
    // Removal is deferred: the row hides at once, DELETE is sent when the 5 s undo window ends (or on another toast or page leave).
    const rerenderChecklist = () => {
      if (!sheet.isConnected) return;
      const section = sheet.querySelector("#checklistItems")?.closest(".sheet-section");
      if (section) section.outerHTML = checklistEditor(task, removing);
      bindChecklist();
    };
    const undoRemovals = () => { removing.clear(); rerenderChecklist(); status.textContent = "Rétabli."; };
    const commitRemovals = async () => {
      const ids = [...removing.keys()];
      if (!ids.length) return;
      for (const id of ids) {
        try {
          Object.assign(task, await api(`/api/tasks/${task.id}/checklist/${id}`, { method: "DELETE" }));
        } catch (failure) {
          toast(failure.message);
        }
      }
      ids.forEach((id) => removing.delete(id));
      changed = true;
      if (sheet.open) { rerenderChecklist(); status.textContent = "Élément supprimé."; } else refresh();
    };
    const bindChecklist = () => {
      const list = sheet.querySelector("#checklistItems");
      if (!list) return;
      list.querySelectorAll("[data-check-toggle]").forEach((box) => box.addEventListener("change", (event) => {
        event.stopPropagation();
        checklistCall(`/${box.dataset.checkToggle}`, { method: "PATCH", body: JSON.stringify({ done: box.checked }) }, box.checked ? "Coché." : "Décoché.");
      }));
      list.querySelectorAll("[data-check-remove]").forEach((button) => button.addEventListener("click", () => {
        const id = Number(button.dataset.checkRemove);
        const item = (task.checklist || []).find((entry) => entry.id === id);
        if (!item || removing.has(id)) return; // already hidden: a second click does nothing
        removing.set(id, item);
        rerenderChecklist();
        const count = removing.size;
        const label = count === 1 ? `« ${item.text} »` : plural(count, "élément");
        toast(`${label} supprimé${count > 1 ? "s" : ""}.`, { key: `checklist-${task.id}`, label: "Annuler", run: undoRemovals, commit: commitRemovals });
      }));
      list.querySelectorAll("[data-check-move]").forEach((button) => button.addEventListener("click", () => {
        const ids = [...list.querySelectorAll("[data-check-id]")].map((li) => Number(li.dataset.checkId));
        const from = ids.indexOf(Number(button.dataset.checkMove));
        const to = from + Number(button.dataset.dir);
        if (to < 0 || to >= ids.length) return;
        [ids[from], ids[to]] = [ids[to], ids[from]];
        checklistCall("/order", { method: "PUT", body: JSON.stringify({ ids }) }, "Ordre enregistré.");
      }));
      // A div, not a nested <form>: the sheet is already a form and HTML drops nested forms.
      const addItem = () => {
        const input = sheet.querySelector("#checklistNew");
        const text = input.value.trim();
        if (!text) return;
        checklistCall("", { method: "POST", body: JSON.stringify({ text }) }, "Élément ajouté.").then(() => sheet.querySelector("#checklistNew")?.focus());
      };
      sheet.querySelector("[data-check-add]")?.addEventListener("click", addItem);
      sheet.querySelector("#checklistNew")?.addEventListener("keydown", (event) => {
        if (event.key === "Enter") { event.preventDefault(); addItem(); }
      });
    };
    bindChecklist();
    sheet.querySelectorAll("[data-snooze]").forEach((button) => button.addEventListener("click", async () => {
      error.textContent = "";
      try {
        const updated = await api(`/api/tasks/${task.id}/action`, { method: "POST", body: JSON.stringify({ action: "snooze", preset: button.dataset.snooze }) });
        sheet.close();
        toast(`Reportée : ${updated?.remind_at ? formatDate(updated.remind_at, { weekday: "long" }) : button.textContent}.`);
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
          toast("Mis à la corbeille.", { label: "Annuler", run: () => restoreTrashItem("task", task.id) });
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
          sheet.close();
          toast("Tâche rouverte.");
          refresh({ quiet: true });
          setTimeout(() => openTaskDetail(task.id), 300);
        } catch (failure) {
          error.textContent = failure.message;
        }
        return;
      }
      sheet.close();
      taskAction(task.id, action, null, "list");
    }));
    sheet.querySelectorAll("[data-close]").forEach((button) => button.addEventListener("click", () => sheet.close()));
    sheet.addEventListener("click", (event) => { if (event.target === sheet) sheet.close(); });
    removeDialogOnClose(sheet);
    sheet.addEventListener("close", async () => {
      await saving;
      if (changed) refresh({ quiet: true });
    }, { once: true });
    sheet.showModal();
    autoHeight();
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
    const options = [["", "Aucune"], ["daily", "Chaque jour"], ["weekdays", "Chaque jour de semaine"], ["weekly", "Chaque semaine"], ["monthly", "Chaque mois"]];
    if (current === "custom") options.push(["custom", `Personnalisée (tous les ${Number(rec.interval) || 1} ${{ daily: "jours", weekly: "semaines", monthly: "mois" }[rec.freq] || ""})`]);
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

  // ---------- Quick add: natural French input ----------
  const MONTHS = ["janvier", "fevrier", "mars", "avril", "mai", "juin", "juillet", "aout", "septembre", "octobre", "novembre", "decembre"];
  const WEEKDAYS = ["dimanche", "lundi", "mardi", "mercredi", "jeudi", "vendredi", "samedi"];
  const fold = (text) => text.normalize("NFD").replace(/[̀-ͯ]/g, "").toLowerCase();

  // "rapport lundi 14h !2 #stage" -> { title: "rapport", due, priority: 2, tags: ["stage"] }
  function parseQuickTask(input, now = new Date()) {
    let text = ` ${String(input || "")} `;
    const result = { title: "", due: null, hasTime: false, priority: null, tags: [] };
    const take = (regex, handler) => {
      text = text.replace(regex, (...match) => { handler(match); return " "; });
    };
    take(/\s!([1-3])(?=\s)/g, (m) => { result.priority = { 1: 3, 2: 2, 3: 1 }[m[1]]; });
    take(/\s#([\p{L}\p{N}_-]+)/gu, (m) => { result.tags.push(m[1]); });
    let day = null;
    let hours = null;
    let minutes = 0;
    const folded = () => fold(text);
    const takeFolded = (regex, handler) => {
      const match = folded().match(regex);
      if (!match) return;
      handler(match);
      text = text.slice(0, match.index) + " ".repeat(match[0].length) + text.slice(match.index + match[0].length);
    };
    // Répétitions : "tous les lundis", "chaque jour", "toutes les 2 semaines", "le 1er du mois".
    const WEEKDAY_ISO = { lundi: 1, mardi: 2, mercredi: 3, jeudi: 4, vendredi: 5, samedi: 6, dimanche: 7 };
    const every = "(?:tous\\s+les|toutes\\s+les|chaque)";
    let repeatWeekdays = null;
    let repeatMonthDay = null;
    takeFolded(/\s(?:le\s+)?(\d{1,2})(?:er|e|eme)?\s+(?:de\s+chaque|du|de\s+ce)\s+mois(?=\s)/, (m) => {
      const monthDay = Number(m[1]);
      if (monthDay < 1 || monthDay > 31) return;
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
    takeFolded(new RegExp(`\\s${every}\\s+mois(?=\\s)`), () => { result.recurrence = { freq: "monthly", interval: 1 }; });
    takeFolded(/\s(?:a\s+)?(\d{1,2})\s*h\s*(\d{2})?(?=\s)/, (m) => { hours = Number(m[1]); minutes = Number(m[2] || 0); });
    if (hours === null) takeFolded(/\s(?:a\s+)?(\d{1,2}):(\d{2})(?=\s)/, (m) => { hours = Number(m[1]); minutes = Number(m[2]); });
    if (hours === null) takeFolded(/\s(?:a\s+)?midi(?=\s)/, () => { hours = 12; });
    takeFolded(/\sce\s+soir(?=\s)/, () => { day = startOfLocalDay(now); if (hours === null) hours = 19; });
    takeFolded(/\s(?:aujourd'?hui|auj)(?=\s)/, () => { day = startOfLocalDay(now); });
    takeFolded(/\sapres[-\s]demain(?=\s)/, () => { day = startOfDay(2); });
    takeFolded(/\sdemain(?=\s)/, () => { day = startOfDay(1); });
    takeFolded(/\sdans\s+(\d{1,2})\s+(jours?|semaines?)(?=\s)/, (m) => { day = startOfDay(Number(m[1]) * (m[2].startsWith("semaine") ? 7 : 1)); });
    takeFolded(/\s(?:le\s+)?(\d{1,2})[/.](\d{1,2})(?:[/.](\d{2,4}))?(?=\s)/, (m) => {
      const year = m[3] ? (m[3].length === 2 ? 2000 + Number(m[3]) : Number(m[3])) : now.getFullYear();
      day = new Date(year, Number(m[2]) - 1, Number(m[1]));
      if (!m[3] && day < startOfLocalDay(now)) day.setFullYear(year + 1);
    });
    takeFolded(new RegExp(`\\s(?:le\\s+)?(\\d{1,2})\\s+(${MONTHS.join("|")})(?=\\s)`), (m) => {
      day = new Date(now.getFullYear(), MONTHS.indexOf(m[2]), Number(m[1]));
      if (day < startOfLocalDay(now)) day.setFullYear(now.getFullYear() + 1);
    });
    takeFolded(new RegExp(`\\s(${WEEKDAYS.join("|")})(\\s+prochain)?(?=\\s)`), (m) => {
      const target = WEEKDAYS.indexOf(m[1]);
      const delta = ((target - now.getDay() + 7) % 7) || 7;
      day = startOfDay(delta);
    });
    const explicitDay = day !== null;
    if (!day && repeatWeekdays) day = nextRepeatDay(repeatWeekdays, startOfLocalDay(now));
    if (!day && repeatMonthDay !== null) day = monthDayFrom(repeatMonthDay, startOfLocalDay(now));
    if (!day && result.recurrence) day = startOfLocalDay(now);
    if (hours !== null && hours > 23) hours = null;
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
      .replace(/(?:\s+(?:à|a|le|pour|avant|pour le|d'ici))+$/i, "")
      .replace(/^(?:(?:à|a|le|pour)\s+)+/i, "")
      .trim();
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

  // French label for a quick-add repeat, e.g. "tous les lundis".
  function repeatLabel(rec) {
    if (rec.month_day) return `le ${rec.month_day === 1 ? "1er" : rec.month_day} de chaque mois`;
    if (rec.freq === "weekly" && rec.weekdays?.length === 5) return "du lundi au vendredi";
    if (rec.freq === "weekly" && rec.weekdays?.length === 1) return `tous les ${WEEKDAYS[rec.weekdays[0] % 7]}s`;
    const unit = { daily: "jour", weekly: "semaine", monthly: "mois" }[rec.freq];
    if (rec.interval > 1) return `toutes les ${rec.interval} ${unit}s`;
    return { daily: "tous les jours", weekly: "chaque semaine", monthly: "chaque mois" }[rec.freq];
  }

  function quickPreview(parsed, categoryFromTag) {
    const chips = [];
    chips.push(`<span class="preview-chip is-title"><strong>${parsed.title ? esc(parsed.title) : "<em>Titre à écrire</em>"}</strong></span>`);
    if (parsed.due) chips.push(`<span class="preview-chip">${icons.clock}${esc(formatDate(parsed.due, parsed.hasTime ? { weekday: "long" } : { weekday: "long", dateOnly: true }))}${parsed.hasTime ? "" : " · toute la journée"}</span>`);
    if (parsed.recurrence) chips.push(`<span class="preview-chip">${icons.sync}${esc(repeatLabel(parsed.recurrence))}</span>`);
    if (parsed.priority !== null) chips.push(`<span class="preview-chip">${esc(PRIORITY_LABEL[parsed.priority])}</span>`);
    if (categoryFromTag) chips.push(`<span class="preview-chip">Catégorie : ${esc(categoryFromTag)}</span>`);
    parsed.tags.filter((tag) => tag !== categoryFromTag).forEach((tag) => chips.push(`<span class="preview-chip">#${esc(tag)}</span>`));
    return chips.join("");
  }

  async function openTaskComposer(seed = {}) {
    const dialog = document.getElementById("taskComposer");
    if (!dialog) return;
    try {
      if (!state.categories) state.categories = await api("/api/categories");
    } catch (failure) {
      state.categories = [];
    }
    const categories = state.categories || [];
    const tagList = await optionalApi("/api/tasks/tags").catch(() => null);
    if (Array.isArray(tagList)) state.tagList = tagList;
    const tagsSupported = Array.isArray(tagList) || Boolean(state.taskCaps?.tags);
    const seedText = seed.title || "";
    dialog.innerHTML = `<form class="task-form quick-add" id="taskForm" novalidate>
      <header class="task-form-head"><div><h2 id="taskComposerTitle">${seed.decide_event ? "Tâche depuis un événement passé" : seed.item_id ? "Créer une tâche depuis cet élément" : "Nouvelle tâche"}</h2><p>Écris librement : la date, la priorité et les étiquettes sont reconnues.</p></div><button class="btn btn-icon btn-quiet" type="button" aria-label="Fermer" data-close>${icons.close}<span>Fermer</span></button></header>
      <label class="form-field">Tâche
        <input name="quick" maxlength="300" autocomplete="off" value="${esc(seedText)}" placeholder="Ex. rapport lundi 14h !2 #stage" aria-describedby="quickHelp">
      </label>
      <div class="quick-preview" id="quickPreview"></div>
      <p class="field-hint" id="quickHelp">« demain », « lundi », « 12/12 », « 14h » · <strong>!1</strong> très importante, <strong>!2</strong> importante, <strong>!3</strong> basse · <strong>#mot</strong> ${tagsSupported ? "pour une étiquette" : "pour une catégorie"}</p>
      <details class="disclosure quick-options" ${seed.due_at || seed.category ? "open" : ""}><summary>Plus d’options</summary>
        <div class="form-grid">
          <label class="form-field">Date<input name="due_date" type="date" value="${dateInputValue(seed.due_at)}"></label>
          <label class="form-field">Heure (facultative)<input name="due_time" type="time" value="${timeInputValue(seed.due_at)}"></label>
        </div>
        ${dueShortcuts("composer")}
        <div class="sheet-section"><span class="form-field">Priorité</span>${priorityControl("priority", 0)}</div>
        <label class="form-field">Catégorie<input name="category" list="composerCategories" maxlength="40" value="${esc(seed.category || "")}" placeholder="Sans catégorie (ou nouvelle)" autocomplete="off"></label>
        <datalist id="composerCategories">${categories.map((category) => `<option value="${esc(category.name)}">`).join("")}</datalist>
      </details>
      <input name="item_id" type="hidden" value="${seed.item_id ? Number(seed.item_id) : ""}">
      <input name="decide_event" type="hidden" value="${seed.decide_event ? Number(seed.decide_event) : ""}">
      <p class="form-error" id="taskFormError" role="alert"></p>
      <div class="form-actions"><button class="btn" type="button" data-close>Annuler</button><button class="btn btn-primary" type="submit">${icons.check}<span>Ajouter la tâche</span></button></div>
    </form>`;
    dialog.showModal();
    const form = dialog.querySelector("form");
    const quick = form.elements.quick;
    const preview = form.querySelector("#quickPreview");
    const errorBox = form.querySelector("#taskFormError");
    const touched = new Set(seed.due_at ? ["due"] : []);
    if (seed.category) touched.add("category");
    const categoryFor = (tag) => categories.find((category) => fold(category.name) === fold(tag))?.name || tag;
    const update = () => {
      const parsed = parseQuickTask(quick.value);
      const categoryFromTag = !tagsSupported && parsed.tags.length && !touched.has("category") ? categoryFor(parsed.tags[0]) : null;
      if (!touched.has("due")) {
        form.elements.due_date.value = parsed.due ? dateInputValue(parsed.due) : "";
        form.elements.due_time.value = parsed.due && parsed.hasTime ? timeInputValue(parsed.due) : "";
      }
      if (!touched.has("priority")) form.querySelector(`[name="priority"][value="${parsed.priority ?? 0}"]`).checked = true;
      if (!touched.has("category")) form.elements.category.value = categoryFromTag || "";
      preview.innerHTML = quick.value.trim() ? quickPreview(parsed, categoryFromTag) : "";
      return parsed;
    };
    quick.addEventListener("input", () => { errorBox.textContent = ""; update(); });
    form.querySelectorAll('[name="due_date"], [name="due_time"]').forEach((field) => field.addEventListener("input", () => touched.add("due")));
    form.querySelectorAll('[name="priority"]').forEach((field) => field.addEventListener("change", () => touched.add("priority")));
    form.elements.category.addEventListener("input", () => touched.add("category"));
    form.querySelectorAll(".due-shortcuts button").forEach((button) => button.addEventListener("click", () => {
      touched.add("due");
      form.elements.due_date.value = button.dataset.date;
      if (!button.dataset.date) form.elements.due_time.value = "";
    }));
    form.querySelectorAll("[data-close]").forEach((button) => button.addEventListener("click", () => dialog.close()));
    update();
    quick.focus();
    form.addEventListener("submit", async (event) => {
      event.preventDefault();
      const parsed = update();
      const title = (parsed.title || "").trim();
      if (!title) {
        errorBox.textContent = "Écris le nom de la tâche (la date seule ne suffit pas).";
        quick.focus();
        return;
      }
      const priority = Number(form.querySelector('[name="priority"]:checked')?.value || 0);
      const body = {
        title,
        ...duePatch(form.elements.due_date.value, form.elements.due_time.value),
        category: form.elements.category.value.trim() || null,
        priority,
        ...(tagsSupported && parsed.tags.length ? { tags: parsed.tags } : {}),
        ...(parsed.recurrence ? { recurrence: parsed.recurrence } : {}),
        ...(form.elements.item_id.value ? { item_id: Number(form.elements.item_id.value) } : {}),
      };
      const submit = form.querySelector('[type="submit"]');
      submit.disabled = true;
      submit.textContent = "Ajout…";
      try {
        const decideId = form.elements.decide_event?.value;
        if (decideId) {
          // Through the event's decide route (creates the linked task), then the composer's other fields.
          const decided = await api(`/api/events/${decideId}/decide`, {
            method: "POST",
            body: JSON.stringify({ action: "task", title, ...(body.due_at ? { due_at: body.due_at } : body.due_date ? { due_at: combineDue(body.due_date, "09:00") } : {}) }),
          });
          const extra = {};
          if (body.category) extra.category = body.category;
          if (body.priority) extra.priority = body.priority;
          if (body.tags) extra.tags = body.tags;
          if (decided?.task?.id && Object.keys(extra).length) {
            await api(`/api/tasks/${decided.task.id}`, { method: "PATCH", body: JSON.stringify(extra) });
          }
        } else {
          await api("/api/tasks", { method: "POST", body: JSON.stringify(body) });
        }
        dialog.close();
        await refresh({ quiet: true });
        const created = body.due_date ? formatDate(`${body.due_date}T12:00`, { weekday: "long", dateOnly: true }) : body.due_at ? formatDate(body.due_at, { weekday: "long" }) : "";
        toast(`Tâche ajoutée${created ? ` : ${created}` : ""}.`);
      } catch (failure) {
        errorBox.textContent = failure.message;
        submit.disabled = false;
        submit.innerHTML = `${icons.check}<span>Ajouter la tâche</span>`;
      }
    });
  }

  // Older links and buttons: editing now lives in the task sheet.
  function openTaskEditor(id) {
    openTaskDetail(Number(id));
  }

  async function createTaskFromEvent(eventId) {
    const event = state.events.find((item) => item.id === eventId);
    if (!event) return toast("Événement introuvable. Actualise le calendrier.");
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
        return toast("Une tâche existe déjà pour cet élément.");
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

  // ---------- Agenda: week grid (desktop) and day list (phone) ----------
  // Category colours are data, not decoration: a small fixed palette, hashed by name.
  const CATEGORY_HUES = [350, 12, 28, 42, 318, 285];
  function hexHue(hex) {
    const match = /^#?([0-9a-f]{6})$/i.exec(String(hex || ""));
    if (!match) return null;
    const [r, g, b] = [0, 2, 4].map((i) => parseInt(match[1].slice(i, i + 2), 16) / 255);
    const max = Math.max(r, g, b);
    const min = Math.min(r, g, b);
    if (max === min) return 0;
    const d = max - min;
    const h = max === r ? ((g - b) / d) % 6 : max === g ? (b - r) / d + 2 : (r - g) / d + 4;
    return Math.round(h * 60 + 360) % 360;
  }

  // DESIGN.md data palette: one hue per calendar (source), manual events keep their category hue.
  const CALENDAR_HUES = [185, 22, 42, 285, 205, 150];
  // The calendar's chosen colour (Réglages) wins over its automatic one; a manual event colour wins over both.
  function eventHue(event) {
    if (event.source_id == null) return hexHue(event.color) ?? categoryHue(event.category);
    return hexHue(event.color) ?? nearestCalendarHue(event.source_color) ?? CALENDAR_HUES[Number(event.source_id) % CALENDAR_HUES.length];
  }

  // Colours saved before the palette changed (e.g. 350) map to the nearest swatch on the hue circle.
  function nearestCalendarHue(hue) {
    if (hue == null) return null;
    return CALENDAR_HUES.reduce((best, candidate) => {
      const gap = (a, b) => Math.min(Math.abs(a - b), 360 - Math.abs(a - b));
      return gap(candidate, hue) < gap(best, hue) ? candidate : best;
    });
  }

  function calendarHue(key, color = null) {
    if (key === "manual") return categoryHue(null);
    return nearestCalendarHue(color) ?? CALENDAR_HUES[Number(key) % CALENDAR_HUES.length];
  }

  function calendarNames() {
    try { return JSON.parse(readPref("calendar-names", "{}")) || {}; } catch { return {}; }
  }

  // Calendars: one per source, manual events (no source) under "Manuels". Hidden ones are kept locally.
  function calendarKey(event) {
    return event.source_id == null ? "manual" : String(event.source_id);
  }

  function hiddenCalendars() {
    try { return new Set(JSON.parse(readPref("hidden-calendars", "[]"))); } catch { return new Set(); }
  }

  function visibleEvents(list) {
    const hidden = hiddenCalendars();
    return list.filter((event) => !hidden.has(calendarKey(event)));
  }

  function calendarFilters(events) {
    const names = calendarNames();
    const seen = new Map(); // key -> { name, color } from this week's events
    for (const event of events) {
      const key = calendarKey(event);
      if (!seen.has(key)) seen.set(key, { name: event.source_name || null, color: event.source_color ?? null });
    }
    for (const [key, info] of seen) {
      if (key !== "manual") names[key] = { name: info.name || names[key]?.name || null, color: info.color };
    }
    writePref("calendar-names", JSON.stringify(names));
    // A hidden key without a known name is a deleted source: keep it out of the filters (pruneCalendars drops it).
    const keys = new Set([...seen.keys(), ...[...hiddenCalendars()].filter((key) => key === "manual" || names[key]?.name)]);
    const calendars = [...keys].map((key) => {
      if (key === "manual") return { key, name: "Manuels", hue: calendarHue(key) };
      const known = names[key] || {};
      return { key, name: known.name || "Agenda sans nom", hue: calendarHue(key, known.color ?? null) };
    });
    return calendars.sort((a, b) => a.name.localeCompare(b.name, "fr"));
  }

  // Forget hidden calendars whose source was deleted. Only called with the complete source list.
  function pruneCalendars(sourceList) {
    const known = new Set(sourceList.map((source) => String(source.id)));
    // Store each source's name and colour so idle or renamed calendars show their real name.
    const names = calendarNames();
    for (const key of Object.keys(names)) if (key !== "manual" && !known.has(key)) delete names[key];
    for (const source of sourceList) {
      const key = String(source.id);
      names[key] = { name: source.name || names[key]?.name || null, color: source.color ?? null };
    }
    writePref("calendar-names", JSON.stringify(names));
    const hidden = hiddenCalendars();
    const kept = [...hidden].filter((key) => key === "manual" || known.has(key));
    if (kept.length !== hidden.size) writePref("hidden-calendars", JSON.stringify(kept));
  }

  function calendarFilterBar(calendars) {
    if (!calendars.length) return "";
    const hidden = hiddenCalendars();
    return `<fieldset class="calendar-filters"><legend class="visually-hidden">Agendas affichés</legend>
      <div class="calendar-filter-list"><span class="agenda-tasks-label" aria-hidden="true">Agendas</span>${calendars.map((calendar) => `<label class="calendar-filter" style="--hue:${calendar.hue}"><input type="checkbox" value="${esc(calendar.key)}" ${hidden.has(calendar.key) ? "" : "checked"} onchange="HelvyxUI.toggleCalendar(this)"><span class="category-dot" aria-hidden="true"></span><span>${esc(calendar.name)}</span></label>`).join("")}</div>
    </fieldset>`;
  }

  // Saves the choice, redraws the agenda and puts focus back on the same checkbox.
  async function toggleCalendar(input) {
    const hidden = hiddenCalendars();
    if (input.checked) hidden.delete(input.value);
    else hidden.add(input.value);
    writePref("hidden-calendars", JSON.stringify([...hidden]));
    try {
      await refresh({ quiet: true });
    } catch (failure) {
      toast(failure.message);
    }
    document.querySelector(`.calendar-filter input[value="${CSS.escape(input.value)}"]`)?.focus();
  }

  // Shows every calendar again (used by the "all hidden" empty state).
  async function showAllCalendars() {
    writePref("hidden-calendars", "[]");
    try {
      await refresh({ quiet: true });
    } catch (failure) {
      toast(failure.message);
    }
  }

  const occStart = (event) => event.occurrence_start || event.start_at;
  const occEnd = (event) => event.occurrence_end || event.end_at;

  // Does the event touch this local day? All-day ends are exclusive (next midnight).
  function eventOnDay(event, day) {
    const dayStart = startOfLocalDay(day).getTime();
    const dayEnd = addDays(startOfLocalDay(day), 1).getTime();
    const start = new Date(occStart(event)).getTime();
    if (!event.all_day) return start >= dayStart && start < dayEnd;
    const end = occEnd(event) ? new Date(occEnd(event)).getTime() : start + 86400000;
    return start < dayEnd && end > dayStart;
  }

  function categoryHue(name) {
    const text = String(name || "Calendrier");
    let hash = 0;
    for (const character of text) hash = (hash * 31 + character.codePointAt(0)) >>> 0;
    return CATEGORY_HUES[hash % CATEGORY_HUES.length];
  }

  function mondayOf(date) {
    const day = startOfLocalDay(date);
    day.setDate(day.getDate() - ((day.getDay() + 6) % 7));
    return day;
  }

  function addDays(date, days) {
    const copy = new Date(date);
    copy.setDate(copy.getDate() + days);
    return copy;
  }

  function timeLabel(value) {
    return new Intl.DateTimeFormat("fr-CH", { hour: "2-digit", minute: "2-digit" }).format(new Date(value));
  }

  function eventCard(event, linkedItems) {
    const hue = eventHue(event);
    const lastDay = event.all_day && occEnd(event) ? addDays(new Date(occEnd(event)), -1) : null;
    const time = event.all_day
      ? (lastDay && !sameDay(lastDay, occStart(event)) ? `Jusqu’au ${new Intl.DateTimeFormat("fr-CH", { weekday: "short", day: "numeric", month: "short" }).format(lastDay)}` : "Journée")
      : `${timeLabel(occStart(event))}${occEnd(event) ? `–${timeLabel(occEnd(event))}` : ""}`;
    const linked = event.item_id && linkedItems.has(event.item_id);
    const manual = event.editable === true || event.manual === true;
    const undecided = state.pastEventIds.has(Number(event.id));
    return `<article class="event-card ${event.hidden ? "is-hidden" : ""} ${undecided ? "is-overdue" : ""}" style="--hue:${hue}" data-event-id="${Number(event.id)}">
      <button class="event-card-main" type="button" onclick="HelvyxUI.openEventDialog(${Number(event.id)})">
        <span class="event-card-time ${undecided ? "is-overdue" : ""}"><time datetime="${esc(occStart(event))}">${time}</time>${event.recurring ? `<span class="visually-hidden"> (répété)</span>${icons.sync}` : ""}${event.reminder_minutes != null ? `<span class="visually-hidden"> (rappel)</span>${icons.bell}` : ""}</span>
        <span class="event-card-title">${esc(event.title)}</span>
        <span class="event-card-meta"><span class="category-dot" aria-hidden="true"></span>${esc(event.category || "Calendrier")}${event.location ? ` · ${esc(event.location)}` : ""}</span>
        ${event.note ? `<span class="event-card-note">${esc(event.note)}</span>` : ""}
      </button>
      <span class="event-card-flags">${undecided ? '<span class="tag is-overdue">À décider</span>' : ""}${manual ? '<span class="tag is-quiet">Manuel</span>' : ""}${event.hidden ? '<span class="tag is-quiet">Masqué</span>' : ""}${linked ? '<span class="tag is-done">Tâche liée</span>' : ""}</span>
    </article>`;
  }

  function agendaTaskChip(task) {
    return `<button class="agenda-task ${isOverdue(task) ? "is-overdue" : ""} ${task.status === "done" ? "is-done" : ""}" type="button" onclick="HelvyxUI.openTaskDetail(${Number(task.id)})">
      ${icons.check}<span>${esc(task.title)}</span>${isOverdue(task) ? '<span class="visually-hidden"> (à décider)</span>' : ""}${task.due_at && !task.due_all_day ? `<time datetime="${esc(task.due_at)}">${timeLabel(task.due_at)}</time>` : ""}
    </button>`;
  }

  async function viewCalendar(seq = state.refreshSeq) {
    const page = document.getElementById("pageView");
    showSkeleton(page, "Chargement de l’agenda");
    if (state.focusEvent) {
      const target = await optionalApi(`/api/events/${state.focusEvent}`);
      if (target && target.id) state.agendaWeek = mondayOf(new Date(occStart(target))).toISOString();
    }
    const weekStart = state.agendaWeek ? new Date(state.agendaWeek) : mondayOf(new Date());
    const weekEnd = addDays(weekStart, 7);
    const range = `from=${encodeURIComponent(weekStart.toISOString())}&to=${encodeURIComponent(weekEnd.toISOString())}`;
    const [events, tasks, pastEvents] = await Promise.all([
      api(`/api/events?${range}&include_hidden=true`),
      recentTasks(),
      optionalApi("/api/events/past"),
    ]);
    if (seq !== state.refreshSeq) return; // a newer refresh owns the page
    state.events = events;
    setPastEvents(pastEvents);
    state.allTasks = tasks;
    const caps = { write: true };
    state.eventCaps = caps;
    const linkedItems = new Set(tasks.map((task) => task.item_id).filter(Boolean));
    const showHidden = state.agendaShowHidden;
    const inWeek = (value) => { const time = new Date(value).getTime(); return time >= weekStart.getTime() && time < weekEnd.getTime(); };
    const weekEvents = visibleEvents(events).filter((event) => !event.archived && (showHidden || !event.hidden))
      .sort((a, b) => (Number(b.all_day) - Number(a.all_day)) || String(occStart(a)).localeCompare(String(occStart(b))));
    const hiddenCount = events.filter((event) => event.hidden && inWeek(occStart(event))).length;
    const weekTasks = tasks.filter((task) => (task.status === "open" || task.status === "late" || task.status === "done") && task.due_at && inWeek(task.due_at));
    const mode = state.agendaMode || readPref("agenda-mode", window.matchMedia("(min-width: 1100px)").matches ? "week" : "list");
    state.agendaMode = mode;
    const days = [...Array(7)].map((_, index) => addDays(weekStart, index));
    const today = startOfLocalDay(new Date()).getTime();
    const dayHtml = (day) => {
      const dayEvents = weekEvents.filter((event) => eventOnDay(event, day));
      const dayTasks = weekTasks.filter((task) => sameDay(task.due_at, day));
      const isToday = day.getTime() === today;
      const weekday = new Intl.DateTimeFormat("fr-CH", { weekday: mode === "week" ? "short" : "long" }).format(day).replace(".", "");
      const dayLabel = new Intl.DateTimeFormat("fr-CH", { day: "numeric", month: mode === "week" ? undefined : "long" }).format(day);
      if (mode === "list" && !dayEvents.length && !dayTasks.length && !isToday) return "";
      return `<section class="agenda-day ${isToday ? "is-today" : ""}" id="agenda-day-${day.getDay() || 7}" aria-label="${esc(formatDay(day))}">
        <h2 class="agenda-day-head"><span class="agenda-day-name">${esc(capitalize(weekday))}</span><span class="agenda-day-num">${esc(dayLabel)}</span>${isToday ? '<span class="tag is-label">Aujourd’hui</span>' : ""}</h2>
        <div class="agenda-day-items">
          ${dayEvents.map((event) => eventCard(event, linkedItems)).join("")}
          ${dayTasks.length ? `<div class="agenda-tasks"><span class="agenda-tasks-label">Échéances</span>${dayTasks.map(agendaTaskChip).join("")}</div>` : ""}
          ${!dayEvents.length && !dayTasks.length ? '<p class="board-empty">Rien de prévu.</p>' : ""}
        </div>
      </section>`;
    };
    const fmt = (date, options) => new Intl.DateTimeFormat("fr-CH", options).format(date);
    const title = `Semaine du ${fmt(weekStart, { day: "numeric", month: "short" })} au ${fmt(addDays(weekStart, 6), { day: "numeric", month: "short" })}`;
    const actions = `<div class="segmented" role="group" aria-label="Affichage">
        <button type="button" aria-pressed="${mode === "week"}" onclick="HelvyxUI.setAgendaMode('week')">${icons.calendar}<span>Semaine</span></button>
        <button type="button" aria-pressed="${mode === "list"}" onclick="HelvyxUI.setAgendaMode('list')">${icons.tasks}<span>Liste</span></button>
      </div>
      ${caps.write ? `<button class="btn btn-primary new-task-action" type="button" onclick="HelvyxUI.openEventDialog()">${icons.add}<span>Nouvel événement</span></button>` : ""}`;
    const body = days.map(dayHtml).join("");
    const chips = `<nav class="agenda-chips" aria-label="Jours de la semaine">${days.map((day, index) => {
      const isToday = day.getTime() === today;
      const name = new Intl.DateTimeFormat("fr-CH", { weekday: "short" }).format(day).replace(".", "");
      return `<button type="button" class="agenda-chip ${isToday ? "is-today" : ""}" aria-label="${esc(capitalize(name))} ${day.getDate()}" onclick="document.getElementById('agenda-day-${day.getDay() || 7}')?.scrollIntoView({ block: 'start', behavior: 'smooth' })"><span>${esc(name)}</span><strong>${day.getDate()}</strong></button>`;
    }).join("")}</nav>`;
    const weekInRange = events.filter((event) => inWeek(occStart(event)));
    const allCalendarsHidden = hiddenCalendars().size > 0 && weekInRange.length > 0 && !visibleEvents(weekInRange).length && !weekTasks.length;
    if (seq !== state.refreshSeq) return; // a newer refresh owns the page
    page.innerHTML = `${pageHeader("Agenda", "Cours, rendez-vous et échéances de la semaine. Transforme un événement en tâche quand une action est nécessaire.", actions)}
      <div class="agenda-toolbar">
        <div class="agenda-nav">
          <button class="btn btn-icon" type="button" onclick="HelvyxUI.shiftAgenda(-1)" aria-label="Semaine précédente">${icons.chevronLeft}<span>Semaine précédente</span></button>
          <button class="btn btn-small" type="button" onclick="HelvyxUI.shiftAgenda(0)">Cette semaine</button>
          <button class="btn btn-icon" type="button" onclick="HelvyxUI.shiftAgenda(1)" aria-label="Semaine suivante">${icons.chevronRight}<span>Semaine suivante</span></button>
        </div>
        <h2 class="agenda-title">${esc(title)}</h2>
        ${hiddenCount ? `<label class="switch"><input type="checkbox" role="switch" ${showHidden ? "checked" : ""} onchange="HelvyxUI.toggleHiddenEvents(this.checked)"><span>Montrer ${plural(hiddenCount, "événement masqué", "événements masqués")}</span></label>` : ""}
      </div>
      ${calendarFilterBar(calendarFilters(events))}
      ${chips}
      <div class="agenda agenda-${mode}">${allCalendarsHidden ? `<section class="panel">${emptyHtml("Tous les agendas sont masqués.", "Affiche un agenda depuis le filtre ci-dessus pour voir ses événements.", "Tout afficher", () => showAllCalendars())}</section>` : body || `<section class="panel">${emptyHtml("Rien de prévu cette semaine.", "Les calendriers Moodle et Outlook apparaissent après leur synchronisation.", "Ajouter une tâche", () => openTaskComposer())}</section>`}</div>`;
    hydrateMarkdown(page);
    bindAgendaSwipe(page);
    if (state.focusEvent) {
      const id = state.focusEvent;
      state.focusEvent = null;
      const card = document.querySelector(`#pageView [data-event-id="${id}"]`);
      if (card) highlightRow(card);
      openEventDialog(id);
    }
  }

  // Phone agenda: a horizontal swipe moves one week, like the arrows. Mostly-vertical moves still scroll the page.
  function bindAgendaSwipe(page) {
    const agenda = page.querySelector(".agenda");
    if (!agenda || !window.matchMedia("(max-width: 800px)").matches) return;
    let start = null;
    agenda.addEventListener("touchstart", (event) => {
      const touch = event.touches.length === 1 ? event.touches[0] : null;
      start = touch && !event.target.closest(".calendar-filter-list, .task-board, .chart-scroll, .doc-sheet-wrap, pre, table") ? { x: touch.clientX, y: touch.clientY } : null;
    }, { passive: true });
    agenda.addEventListener("touchcancel", () => { start = null; }, { passive: true });
    agenda.addEventListener("touchend", (event) => {
      if (!start) return;
      const touch = event.changedTouches[0];
      const dx = touch.clientX - start.x;
      const dy = touch.clientY - start.y;
      start = null;
      if (Math.abs(dx) < 60 || Math.abs(dx) < Math.abs(dy) * 2) return;
      shiftAgenda(dx < 0 ? 1 : -1);
    }, { passive: true });
  }

  function shiftAgenda(direction) {
    const current = state.agendaWeek ? new Date(state.agendaWeek) : mondayOf(new Date());
    state.agendaWeek = direction === 0 ? null : addDays(current, direction * 7).toISOString();
    refresh();
  }

  function setAgendaMode(mode) {
    state.agendaMode = mode;
    writePref("agenda-mode", mode);
    refresh();
  }

  function toggleHiddenEvents(show) {
    state.agendaShowHidden = show;
    refresh({ quiet: true });
  }

  // One dialog for every event. Manual events (editable) are fully editable;
  // synced ones keep the source as reference: hide, note, reminder and colour only.
  const EVENT_COLORS = ["#ff5268", "#ff7a4d", "#e09a4a", "#e0b44a", "#d6589c", "#9d6bd6"];
  const REMINDERS = [["", "Aucun rappel"], ["0", "À l’heure"], ["10", "10 min avant"], ["30", "30 min avant"], ["60", "1 h avant"], ["1440", "La veille"]];
  const EVENT_REPEAT = [["", "Ne se répète pas"], ["FREQ=DAILY", "Chaque jour"], ["FREQ=WEEKLY", "Chaque semaine"], ["FREQ=MONTHLY", "Chaque mois"]];

  async function openEventDialog(id) {
    let event = id ? (state.events || []).find((entry) => Number(entry.id) === Number(id)) : null;
    if (id) {
      const series = await optionalApi(`/api/events/${Number(id)}`);
      if (series && series.id) event = { ...series, occurrence_start: event?.occurrence_start || series.occurrence_start };
    }
    if (id && !event) return toast("Événement introuvable. Actualise l’agenda.");
    const creating = !event;
    const editable = creating || event.editable === true;
    const linked = event && event.item_id && (state.allTasks || []).some((task) => task.item_id === event.item_id);
    document.getElementById("eventDialog")?.remove();
    const dialog = document.createElement("dialog");
    dialog.id = "eventDialog";
    dialog.setAttribute("aria-labelledby", "eventDialogTitle");
    const base = state.agendaWeek && creating ? new Date(state.agendaWeek) : startOfDay(0);
    const start = event ? event.start_at : combineDue(isoDate(base), "10:00");
    const end = event?.end_at || (event ? null : combineDue(isoDate(base), "11:00"));
    const lastAllDay = event?.all_day && end ? isoDate(addDays(new Date(end), -1)) : "";
    const ro = editable ? "" : "disabled";
    const field = (label, html, wide = false) => `<label class="form-field${wide ? " is-wide" : ""}">${label}${html}</label>`;
    const color = event?.color || "";
    dialog.innerHTML = `<form class="task-form event-form" novalidate>
      <header class="task-form-head"><div><h2 id="eventDialogTitle">${creating ? "Nouvel événement" : esc(event.title)}</h2>
        <p>${creating ? "Ajouté à la main, modifiable à tout moment." : editable ? "Ajouté à la main." : `Synchronisé (${esc(event.category || "calendrier")}) : la source reste la référence. Tu peux le masquer, l’annoter, choisir un rappel et une couleur.`}</p></div>
        <button class="btn btn-icon btn-quiet" type="button" data-close aria-label="Fermer">${icons.close}<span>Fermer</span></button></header>
      ${editable ? field("Titre", `<input name="title" maxlength="200" required value="${esc(event?.title || "")}" placeholder="Ex. Révision avec Léa">`) : `<p class="event-summary">${icons.clock}${esc(relativeWhen({ ...event, start_at: occStart(event), end_at: occEnd(event) }, new Date()))}${event.location ? ` · ${icons.pin}${esc(event.location)}` : ""}</p>`}
      ${editable ? `<div class="form-grid">
        ${field("Date", `<input name="date" type="date" value="${dateInputValue(start)}">`)}
        <label class="form-field switch-field"><span>Journée entière</span><span class="switch"><input type="checkbox" role="switch" name="all_day" ${event?.all_day ? "checked" : ""}><span class="visually-hidden">Journée entière</span></span></label>
        ${field("Début", `<input name="start" type="time" value="${event?.all_day ? "09:00" : timeInputValue(start)}">`)}
        ${field("Fin", `<input name="end" type="time" value="${end && !event?.all_day ? timeInputValue(end) : ""}">`)}
      </div>
      <label class="form-field all-day-end" ${event?.all_day ? "" : "hidden"}>Dernier jour<input name="last_day" type="date" value="${lastAllDay}"></label>
      <div class="form-grid">
        ${field("Lieu", `<input name="location" maxlength="120" value="${esc(event?.location || "")}">`)}
        ${field("Catégorie", `<input name="category" maxlength="40" list="eventCategories" value="${esc(event?.category || "")}">`)}
      </div>
      <datalist id="eventCategories">${(state.categories || []).map((category) => `<option value="${esc(category.name)}">`).join("")}</datalist>
      ${field("Répétition", `<select name="rrule">${EVENT_REPEAT.map(([value, label]) => `<option value="${value}" ${String(event?.rrule || "").split(";").slice(0, 1).join("") === value ? "selected" : ""}>${label}</option>`).join("")}${event?.rrule && !EVENT_REPEAT.some(([value]) => value === event.rrule) ? `<option value="${esc(event.rrule)}" selected>Personnalisée</option>` : ""}</select>`)}
      ${field("Description", `<textarea name="description" rows="2" maxlength="2000">${esc(event?.description || "")}</textarea>`)}` : ""}
      <div class="form-grid">
        ${field("Rappel", `<select name="reminder_minutes">${REMINDERS.map(([value, label]) => `<option value="${value}" ${String(event?.reminder_minutes ?? "") === value ? "selected" : ""}>${label}</option>`).join("")}</select>`)}
        <fieldset class="form-field color-field"><legend>Couleur</legend><div class="color-swatches">
          <label title="Automatique (catégorie)"><input type="radio" name="color" value="" ${color ? "" : "checked"}><span class="swatch is-auto">A</span></label>
          ${EVENT_COLORS.map((hex) => `<label title="${hex}"><input type="radio" name="color" value="${hex}" ${color.toLowerCase() === hex ? "checked" : ""}><span class="swatch" style="--swatch:${hex}"></span></label>`).join("")}
        </div></fieldset>
      </div>
      ${field("Note personnelle", `<textarea name="note" rows="2" maxlength="1000" placeholder="Salle, matériel, à préparer…">${esc(event?.note || "")}</textarea>`)}
      <p class="form-error" role="alert"></p>
      <div class="form-actions event-actions">
        ${event && !linked ? `<button class="btn" type="button" data-event-task>${icons.add}<span>Créer une tâche</span></button>` : ""}
        ${event && !editable ? `<button class="btn btn-quiet" type="button" data-event-hide>${event.hidden ? "Ne plus masquer" : "Masquer"}</button>` : ""}
        ${event && editable ? '<button class="btn btn-quiet source-remove" type="button" data-event-delete>Mettre à la corbeille</button>' : ""}
        <button class="btn btn-primary" type="submit">${icons.check}<span>${creating ? "Ajouter" : "Enregistrer"}</span></button>
      </div>
    </form>`;
    document.body.appendChild(dialog);
    const form = dialog.querySelector("form");
    const errorBox = form.querySelector(".form-error");
    const allDay = form.elements.all_day;
    const syncAllDay = () => {
      if (!allDay) return;
      form.elements.start.disabled = allDay.checked;
      form.elements.end.disabled = allDay.checked;
      form.querySelector(".all-day-end").hidden = !allDay.checked;
    };
    allDay?.addEventListener("change", syncAllDay);
    syncAllDay();
    form.addEventListener("input", () => { form.dataset.dirty = "1"; });
    dialog.querySelectorAll("[data-close]").forEach((button) => button.addEventListener("click", () => dialog.close()));
    dialog.addEventListener("click", (click) => { if (click.target === dialog) dialog.close(); });
    removeDialogOnClose(dialog);
    const send = async (path, options, message) => {
      errorBox.textContent = "";
      try {
        await api(path, options);
        delete form.dataset.dirty;
        dialog.close();
        toast(message);
        refresh({ quiet: true });
      } catch (failure) {
        errorBox.textContent = failure.message;
      }
    };
    form.querySelector("[data-event-task]")?.addEventListener("click", () => { dialog.close(); createTaskFromEvent(event.id); });
    form.querySelector("[data-event-hide]")?.addEventListener("click", () =>
      send(`/api/events/${event.id}`, { method: "PATCH", body: JSON.stringify({ hidden: !event.hidden }) }, event.hidden ? "Événement de nouveau visible." : "Événement masqué. Tu peux le réafficher depuis l’agenda."));
    form.querySelector("[data-event-delete]")?.addEventListener("click", async () => {
      // Reversible: the event goes to the Corbeille, and "Annuler" in the toast restores it.
      try {
        await api(`/api/events/${event.id}`, { method: "DELETE" });
        delete form.dataset.dirty;
        dialog.close();
        toast("Mis à la corbeille.", { label: "Annuler", run: () => restoreTrashItem("event", event.id) });
        refresh({ quiet: true });
        loadTrashCount();
      } catch (failure) {
        errorBox.textContent = failure.message;
      }
    });
    form.addEventListener("submit", (submitEvent) => {
      submitEvent.preventDefault();
      const values = new FormData(form);
      const shared = {
        note: String(values.get("note") || "").trim() || null,
        reminder_minutes: values.get("reminder_minutes") === "" ? null : Number(values.get("reminder_minutes")),
        color: String(values.get("color") || "") || null,
      };
      if (!editable) return send(`/api/events/${event.id}`, { method: "PATCH", body: JSON.stringify(shared) }, "Événement enregistré.");
      const title = String(values.get("title") || "").trim();
      const date = String(values.get("date") || "");
      if (!title) { errorBox.textContent = "Donne un titre à l’événement."; return; }
      if (!date) { errorBox.textContent = "Choisis une date."; return; }
      const isAllDay = allDay.checked;
      let startAt;
      let endAt = null;
      if (isAllDay) {
        startAt = date;
        const last = String(values.get("last_day") || "");
        if (last && last < date) { errorBox.textContent = "Le dernier jour doit être après le premier."; return; }
        endAt = last && last !== date ? last : null;
      } else {
        startAt = combineDue(date, values.get("start") || "09:00");
        endAt = values.get("end") ? combineDue(date, values.get("end")) : null;
        if (endAt && new Date(endAt) <= new Date(startAt)) { errorBox.textContent = "La fin doit être après le début."; return; }
      }
      const body = {
        ...shared,
        title,
        start_at: startAt,
        end_at: endAt,
        all_day: isAllDay,
        location: String(values.get("location") || "").trim() || null,
        category: String(values.get("category") || "").trim() || null,
        description: String(values.get("description") || "").trim() || null,
        rrule: String(values.get("rrule") || "") || null,
      };
      if (creating) {
        const { note, ...createBody } = body;
        errorBox.textContent = "";
        api("/api/events", { method: "POST", body: JSON.stringify(createBody) })
          .then((created) => (note && created?.id ? api(`/api/events/${created.id}`, { method: "PATCH", body: JSON.stringify({ note }) }) : null))
          .then(() => {
            delete form.dataset.dirty;
            dialog.close();
            toast("Événement ajouté.");
            refresh({ quiet: true });
          })
          .catch((failure) => { errorBox.textContent = failure.message; });
        return;
      }
      send(`/api/events/${event.id}`, { method: "PATCH", body: JSON.stringify(body) }, "Événement enregistré.");
    });
    dialog.showModal();
    (form.elements.title || form.elements.note)?.focus();
  }

  async function openItem(id) {
    try {
      const detail = await api(`/api/items/${id}`);
      const item = detail.item;
      const dialog = document.createElement("dialog");
      dialog.className = "item-dialog";
      dialog.innerHTML = `<div class="dialog-panel">
        <header class="dialog-head"><div><h2>${esc(item.title)}</h2><p>${esc(item.category || "À trier")} · ${esc(kindLabel(item.kind))}${item.author ? ` · ${esc(item.author)}` : ""}</p></div><button class="btn btn-icon btn-quiet" type="button" aria-label="Fermer" onclick="this.closest('dialog').close();this.closest('dialog').remove()">${icons.close}<span>Fermer</span></button></header>
        <div class="dialog-body">
          <div class="prose doc-rendered" data-md>${esc(item.body_md || item.summary || "Pas de contenu détaillé.")}</div>
          ${item.url ? `<p>${sourceLink(item.url)}</p>` : ""}
          ${detail.documents?.length ? `<h3 class="panel-title">Documents</h3>${detail.documents.map((document) => `<p><a href="/api/documents/${Number(document.id)}/file" target="_blank" rel="noreferrer">${esc(document.title)}</a> · ${Math.round(document.size / 1024)} Ko</p>`).join("")}` : ""}
          ${detail.tasks?.length ? `<p class="panel-description">Une tâche est déjà liée à cet élément.</p>` : `<button class="btn btn-primary" type="button" onclick="HelvyxUI.createTaskFromItem(${Number(item.id)});this.closest('dialog').close();this.closest('dialog').remove()">${icons.add}<span>Créer une tâche depuis cet élément</span></button>`}
          <button class="btn btn-quiet" type="button" onclick="HelvyxUI.markRead(${Number(item.id)},this)">Marquer comme lu</button>
          <button class="btn btn-quiet" type="button" onclick="HelvyxUI.addNote(${Number(item.id)})">Ajouter une note</button>
        </div>
      </div>`;
      document.body.appendChild(dialog);
      hydrateMarkdown(dialog);
      dialog.addEventListener("click", (event) => {
        if (event.target === dialog) dialog.close();
      });
      removeDialogOnClose(dialog);
      dialog.showModal();
    } catch (failure) {
      toast(failure.message);
    }
  }

  async function markRead(id, button) {
    try {
      await api(`/api/items/${id}`, { method: "PATCH", body: JSON.stringify({ status: "read" }) });
      button.innerHTML = `${icons.check}<span>Lu</span>`;
      button.disabled = true;
      toast("Élément marqué comme lu.");
      refresh();
    } catch (failure) {
      toast(failure.message);
    }
  }

  async function addNote(itemId) {
    const content = window.prompt("Note à associer à cet élément :");
    if (!content?.trim()) return;
    try {
      await api("/api/notes", {
        method: "POST",
        body: JSON.stringify({ title: "Note", body_md: content.trim(), item_id: itemId }),
      });
      toast("Note enregistrée.");
    } catch (failure) {
      toast(failure.message);
    }
  }

  // ---------- Corbeille: deleted tasks/events, archived past events, done tasks ----------
  // Everything here can be taken back, except "Supprimer définitivement" and "Vider la corbeille" (both confirmed).
  async function viewTrash(seq = state.refreshSeq) {
    const page = document.getElementById("pageView");
    showSkeleton(page, "Chargement de la corbeille");
    // An older server has no trash route: show a plain note instead of an error page.
    const data = await optionalApi("/api/trash");
    if (seq !== state.refreshSeq) return; // a newer refresh owns the page
    if (!data) {
      page.innerHTML = `${pageHeader("Corbeille", "Retrouve ce que tu as supprimé, archivé ou terminé.")}
        <section class="panel"><div class="empty-state"><strong>La corbeille n’est pas disponible.</strong><p>Mets Helvyx à jour sur le serveur pour l’utiliser.</p></div></section>`;
      return;
    }
    const deleted = [
      ...(data.tasks || []).map((task) => ({ kind: "task", item: task })),
      ...(data.events || []).map((event) => ({ kind: "event", item: event })),
      ...(data.items || []).map((item) => ({ kind: "item", item })),
    ];
    const archived = data.archived || [];
    const done = data.done || [];
    const days = Number(data.purge_days) || 30;
    setBadge("trash", deleted.length);
    const trashRow = ({ kind, item }) => `<article class="trash-row" data-trash-kind="${kind}" data-trash-id="${Number(item.id)}">
      <div class="trash-copy">
        <div class="trash-title">${esc(item.title)}</div>
        <div class="trash-meta"><span class="tag">${kind === "task" ? "Tâche" : kind === "item" ? "Boîte de réception" : "Événement"}</span>${item.trashed_at ? `<time datetime="${esc(item.trashed_at)}">Supprimé le ${esc(formatDate(item.trashed_at))}</time>` : ""}</div>
      </div>
      <div class="trash-actions">
        <button class="btn btn-small" type="button" data-trash-action="restore">Restaurer</button>
        <button class="btn btn-small btn-quiet source-remove" type="button" data-trash-action="purge">Supprimer définitivement</button>
      </div>
    </article>`;
    const archivedRow = (event) => `<article class="trash-row" data-trash-kind="event" data-trash-id="${Number(event.id)}">
      <div class="trash-copy">
        <div class="trash-title">${esc(event.title)}</div>
        <div class="trash-meta"><span class="tag">Événement archivé</span><time datetime="${esc(occStart(event))}">${esc(formatDate(occStart(event), event.all_day ? { dateOnly: true } : {}))}</time></div>
      </div>
      <div class="trash-actions"><button class="btn btn-small" type="button" data-trash-action="restore">Restaurer</button></div>
    </article>`;
    const doneRow = (task) => `<article class="trash-row" data-trash-kind="task" data-trash-id="${Number(task.id)}">
      <div class="trash-copy">
        <div class="trash-title is-done">${esc(task.title)}</div>
        <div class="trash-meta"><span class="tag is-done">Terminée</span>${task.done_at ? `<time datetime="${esc(task.done_at)}">Le ${esc(formatDate(task.done_at))}</time>` : ""}</div>
      </div>
      <div class="trash-actions"><button class="btn btn-small" type="button" data-trash-action="reopen">Rouvrir</button></div>
    </article>`;
    const section = (id, title, description, count, body, empty, action) => `<section class="panel" aria-labelledby="${id}">
      <header class="panel-header"><div><h2 class="panel-title" id="${id}">${title}</h2><p class="panel-description">${description}</p></div><span class="panel-count">${count}</span></header>
      ${count ? `<div class="list">${body}</div>` : emptyHtml(empty[0], empty[1], action[0], action[1])}
    </section>`;
    const actions = deleted.length
      ? '<button class="btn btn-quiet source-remove" type="button" data-trash-empty>Vider la corbeille</button>'
      : "";
    page.innerHTML = `${pageHeader("Corbeille", "Retrouve ce que tu as supprimé, archivé ou terminé.", actions)}
      <p class="trash-note">Les éléments supprimés partent définitivement après ${days} jours.</p>
      <div class="trash-sections">
        ${section("trashDeletedHeading", "Supprimés", "Restaure-les, ou supprime-les pour de bon.", deleted.length,
          deleted.map(trashRow).join(""),
          ["Rien dans la corbeille.", "Les tâches et événements que tu supprimes arrivent ici."], ["Voir les tâches", () => navigate("tasks")])}
        ${section("trashArchivedHeading", "Événements archivés", "Passés et mis de côté. Ils ne sont plus dans l’agenda.", archived.length,
          archived.map(archivedRow).join(""),
          ["Aucun événement archivé.", "Un événement passé que tu archives reste ici."], ["Ouvrir l’agenda", () => navigate("calendar")])}
        ${section("trashDoneHeading", "Terminées", "Tâches terminées il y a plus de 24 h.", done.length,
          done.map(doneRow).join(""),
          ["Aucune tâche terminée ici.", "Une tâche terminée disparaît des listes après 24 h et reste visible ici."], ["Voir les tâches", () => navigate("tasks")])}
      </div>`;
    page.querySelectorAll("[data-trash-action]").forEach((button) => button.addEventListener("click", () => {
      const row = button.closest("[data-trash-id]");
      const kind = row.dataset.trashKind;
      const id = Number(row.dataset.trashId);
      const title = row.querySelector(".trash-title")?.textContent || "";
      const action = button.dataset.trashAction;
      if (action === "restore") restoreTrashItem(kind, id);
      else if (action === "reopen") reopenDoneTask(id);
      else if (action === "purge") purgeTrashItem(kind, id, title);
    }));
    page.querySelector("[data-trash-empty]")?.addEventListener("click", () => emptyTrash(deleted.length));
  }

  async function restoreTrashItem(kind, id) {
    try {
      await api(`/api/trash/${kind}/${id}/restore`, { method: "POST" });
      toast(kind === "task" ? "Tâche restaurée." : "Élément restauré.");
      await refresh();
    } catch (failure) {
      toast(failure.message);
    }
  }

  async function reopenDoneTask(id) {
    try {
      await api(`/api/tasks/${id}/action`, { method: "POST", body: JSON.stringify({ action: "reopen" }) });
      toast("Tâche rouverte.");
      await refresh();
    } catch (failure) {
      toast(failure.message);
    }
  }

  async function purgeTrashItem(kind, id, title) {
    const ok = await confirmDialog({
      title: `Supprimer définitivement « ${title} » ?`,
      message: "Cette action est définitive : rien ne pourra être restauré.",
      confirmLabel: "Supprimer définitivement",
    });
    if (!ok) return;
    try {
      await api(`/api/trash/${kind}/${id}`, { method: "DELETE" });
      toast("Supprimé définitivement.");
      await refresh();
    } catch (failure) {
      toast(failure.message);
    }
  }

  async function emptyTrash(count) {
    const ok = await confirmDialog({
      title: "Vider la corbeille ?",
      message: `${plural(count, "élément supprimé", "éléments supprimés")} partira${count > 1 ? "nt" : ""} définitivement. Les événements archivés et les tâches terminées restent.`,
      confirmLabel: "Vider la corbeille",
    });
    if (!ok) return;
    try {
      const result = await api("/api/trash", { method: "DELETE" });
      toast(`${plural(result.count ?? count, "élément")} supprimé${(result.count ?? count) > 1 ? "s" : ""} définitivement.`);
      await refresh();
    } catch (failure) {
      toast(failure.message);
    }
  }

  // ---------- Boîte de réception: tri jusqu'à zéro (#24) ----------
  // Only what is new or read and not sorted yet. Each item leaves through Lu / Tâche / Planifier / Archiver / Corbeille.
  // Keys (no input focused): e archive, t task, # trash, j/k move, x select.
  const inbox = { items: [], selected: new Set(), active: null, index: 0 };
  const inboxWide = () => window.matchMedia("(min-width: 900px)").matches;

  const INBOX_ACTIONS = {
    read: { label: "Lu", done: "Marqué comme lu." },
    task: { label: "Créer une tâche", done: "Tâche créée." },
    plan: { label: "Planifier", done: "Tâche planifiée." },
    archive: { label: "Archiver", done: "Archivé.", undo: true },
    trash: { label: "Corbeille", done: "Mis à la corbeille.", undo: true },
  };

  function inboxTargets() {
    if (inbox.selected.size) return [...inbox.selected];
    return inbox.active != null ? [inbox.active] : [];
  }

  async function inboxAct(action, extra = {}, ids = inboxTargets()) {
    if (!ids.length) return toast("Choisis d’abord un élément.");
    const meta = INBOX_ACTIONS[action];
    try {
      await api("/api/inbox/action", { method: "POST", body: JSON.stringify({ ids, action, ...extra }) });
      // Keep the cursor where it was: the next item slides into place.
      inbox.selected.clear();
      inbox.active = null;
      document.querySelector("dialog.inbox-sheet")?.remove();
      const undo = meta.undo ? { label: "Annuler", run: async () => {
        try { await api("/api/inbox/action", { method: "POST", body: JSON.stringify({ ids, action: "restore" }) }); await refresh(); } catch (failure) { toast(failure.message); }
      } } : null;
      toast(ids.length > 1 ? `${meta.done.replace(/\.$/, "")} (${ids.length}).` : meta.done, undo);
      await refresh();
    } catch (failure) {
      toast(failure.message);
    }
  }

  function inboxPlan(ids = inboxTargets()) {
    if (!ids.length) return toast("Choisis d’abord un élément.");
    const tomorrow = new Date();
    tomorrow.setDate(tomorrow.getDate() + 1);
    const iso = (d) => `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, "0")}-${String(d.getDate()).padStart(2, "0")}`;
    const dialog = document.createElement("dialog");
    dialog.className = "item-dialog inbox-plan";
    dialog.setAttribute("aria-label", "Planifier");
    dialog.innerHTML = `<form method="dialog" class="dialog-panel">
      <header class="dialog-head"><div><h2>Planifier</h2><p>${plural(ids.length, "élément")} → tâche avec échéance</p></div></header>
      <div class="dialog-body">
        <label class="form-field">Pour le jour<input type="date" name="day" value="${iso(tomorrow)}" required></label>
        <div class="inbox-quick">
          <button class="btn btn-small" type="button" data-days="0">Aujourd’hui</button>
          <button class="btn btn-small" type="button" data-days="1">Demain</button>
          <button class="btn btn-small" type="button" data-days="7">Dans 7 jours</button>
        </div>
        <div class="inbox-plan-foot"><button class="btn btn-quiet" type="button" data-cancel>Annuler</button><button class="btn btn-primary" type="submit">Planifier</button></div>
      </div></form>`;
    document.body.appendChild(dialog);
    const input = dialog.querySelector("input");
    dialog.querySelectorAll("[data-days]").forEach((b) => b.addEventListener("click", () => {
      const d = new Date();
      d.setDate(d.getDate() + Number(b.dataset.days));
      input.value = iso(d);
    }));
    dialog.querySelector("[data-cancel]").addEventListener("click", () => dialog.close());
    dialog.addEventListener("submit", () => { if (input.value) inboxAct("plan", { due_date: input.value }, ids); });
    removeDialogOnClose(dialog);
    dialog.showModal();
    input.focus();
  }

  function inboxPreview(item, sheet = false) {
    const body = item.body_md || item.summary || "Pas de contenu détaillé.";
    const unread = item.status === "new";
    return `<article class="inbox-preview" data-preview="${Number(item.id)}">
      <header><h2 class="inbox-preview-title">${esc(item.title)}</h2>
        <p class="inbox-preview-meta">${esc(item.source_name || "Autres")} · ${esc(kindLabel(item.kind))}${item.author ? ` · ${esc(item.author)}` : ""} · ${esc(formatDate(item.fetched_at))}${item.due_at ? ` · échéance ${esc(formatDate(item.due_at))}` : ""}</p></header>
      <div class="prose doc-rendered inbox-preview-body" data-md>${esc(body)}</div>
      ${item.url ? `<p>${sourceLink(item.url)}</p>` : ""}
      ${sheet ? `<div class="inbox-actions is-sheet" data-id="${Number(item.id)}">
        ${unread ? '<button class="btn" type="button" data-act="read">Lu</button>' : ""}
        <button class="btn btn-primary" type="button" data-act="task">Créer une tâche</button>
        <button class="btn" type="button" data-act="plan">Planifier</button>
        <button class="btn" type="button" data-act="archive">Archiver</button>
        <button class="btn btn-quiet" type="button" data-act="trash">Corbeille</button></div>` : ""}
    </article>`;
  }

  async function viewInbox(seq = state.refreshSeq) {
    const page = document.getElementById("pageView");
    showSkeleton(page, "Chargement de la boîte de réception");
    const data = await api("/api/inbox");
    if (seq !== state.refreshSeq) return; // a newer refresh owns the page
    inbox.items = data.items;
    setBadge("inbox", data.counts.new);
    const ids = new Set(inbox.items.map((i) => i.id));
    inbox.selected = new Set([...inbox.selected].filter((id) => ids.has(id)));
    if (!ids.has(inbox.active)) inbox.active = inbox.items.length && inboxWide() ? inbox.items[Math.min(inbox.index, inbox.items.length - 1)].id : null;
    const sub = data.counts.total
      ? `${plural(data.counts.new, "nouveau", "nouveaux")} · ${plural(data.counts.total, "élément")} à trier. Les lus partent en archive après ${plural(data.read_item_days, "jour")}.`
      : "Rien à trier.";
    if (!data.counts.total) {
      page.innerHTML = `${pageHeader("Boîte de réception", sub)}
        <section class="panel">${emptyHtml("Tout est trié", "Ce qui arrive de tes sources apparaîtra ici.", "Voir les sources", () => navigate("settings"), icons.check, "inbox-zero")}</section>`;
      return;
    }
    const groups = data.sources.map((src) => ({ src, rows: inbox.items.filter((i) => (i.source_id ?? null) === src.id) })).filter((g) => g.rows.length);
    const row = (item) => `<div class="inbox-row${item.status === "new" ? " is-new" : ""}" data-id="${Number(item.id)}" aria-current="${item.id === inbox.active}">
        <label class="inbox-check"><input type="checkbox" ${inbox.selected.has(item.id) ? "checked" : ""} aria-label="Choisir « ${esc(item.title)} »"></label>
        <button class="inbox-open" type="button"><span class="inbox-title">${esc(item.title)}</span>
          <span class="inbox-meta">${item.status === "new" ? '<span class="tag is-new">Nouveau</span>' : ""}<span class="tag">${esc(kindLabel(item.kind))}</span>${item.due_at ? `<span class="tag">${esc(formatDate(item.due_at, { dateOnly: true }))}</span>` : ""}<span>${esc(formatDate(item.fetched_at, { dateOnly: true }))}</span></span></button>
      </div>`;
    page.innerHTML = `${pageHeader("Boîte de réception", sub)}
      <div class="inbox-bar" role="toolbar" aria-label="Actions sur la sélection">
        <label class="inbox-all"><input type="checkbox" id="inboxAll" aria-label="Tout choisir"><span id="inboxSel">Tout choisir</span></label>
        <div class="inbox-actions">
          <button class="btn" type="button" data-act="read">Lu</button>
          <button class="btn btn-primary" type="button" data-act="task">Créer une tâche</button>
          <button class="btn" type="button" data-act="plan">Planifier</button>
          <button class="btn" type="button" data-act="archive">Archiver <kbd>e</kbd></button>
          <button class="btn btn-quiet" type="button" data-act="trash">Corbeille <kbd>#</kbd></button>
        </div>
      </div>
      <div class="inbox-layout">
        <div class="inbox-list">${groups.map((g) => `<section class="inbox-group" aria-label="${esc(g.src.name)}">
          <h3 class="inbox-group-title">${esc(g.src.name)} <span>${g.src.new ? `${g.src.new} nouveau${g.src.new > 1 ? "x" : ""} · ` : ""}${g.src.count}</span></h3>${g.rows.map(row).join("")}</section>`).join("")}</div>
        <aside class="inbox-side" id="inboxSide" aria-label="Aperçu"></aside>
      </div>`;
    const side = document.getElementById("inboxSide");
    const find = (id) => inbox.items.find((i) => i.id === id);
    const sync = () => {
      page.querySelectorAll(".inbox-row").forEach((r) => {
        const id = Number(r.dataset.id);
        r.setAttribute("aria-current", String(id === inbox.active));
        r.querySelector("input").checked = inbox.selected.has(id);
      });
      const n = inbox.selected.size;
      document.getElementById("inboxSel").textContent = n ? plural(n, "choisi") : "Tout choisir";
      document.getElementById("inboxAll").checked = n === inbox.items.length;
      const item = find(inbox.active);
      if (inboxWide()) { side.innerHTML = item ? inboxPreview(item) : '<p class="panel-description">Choisis un élément pour le lire.</p>'; hydrateMarkdown(side); }
      inbox.index = Math.max(0, inbox.items.findIndex((i) => i.id === inbox.active));
    };
    const openSheet = (item) => {
      document.querySelector("dialog.inbox-sheet")?.remove();
      const dialog = document.createElement("dialog");
      dialog.className = "sheet inbox-sheet";
      dialog.setAttribute("aria-label", item.title);
      dialog.innerHTML = `<div class="sheet-panel"><div class="sheet-body">${inboxPreview(item, true)}</div>
        <div class="inbox-sheet-foot"><button class="btn btn-quiet" type="button" data-close>Fermer</button></div></div>`;
      document.body.appendChild(dialog);
      setupSheetDrag(dialog);
      hydrateMarkdown(dialog);
      dialog.querySelector("[data-close]").addEventListener("click", () => dialog.close());
      dialog.querySelectorAll("[data-act]").forEach((b) => b.addEventListener("click", () => {
        const id = Number(b.closest("[data-id]").dataset.id);
        dialog.close();
        if (b.dataset.act === "plan") inboxPlan([id]); else inboxAct(b.dataset.act, {}, [id]);
      }));
      removeDialogOnClose(dialog);
      dialog.showModal();
      if (item.status === "new") api("/api/inbox/action", { method: "POST", body: JSON.stringify({ ids: [item.id], action: "read" }) }).then(() => loadInboxCount()).catch(() => {});
    };
    page.querySelectorAll(".inbox-row").forEach((r) => {
      const id = Number(r.dataset.id);
      r.querySelector(".inbox-open").addEventListener("click", () => {
        inbox.active = id;
        sync();
        if (!inboxWide()) openSheet(find(id));
      });
      r.querySelector("input").addEventListener("change", (e) => {
        if (e.target.checked) inbox.selected.add(id); else inbox.selected.delete(id);
        sync();
      });
    });
    document.getElementById("inboxAll").addEventListener("change", (e) => {
      inbox.selected = e.target.checked ? new Set(inbox.items.map((i) => i.id)) : new Set();
      sync();
    });
    page.querySelectorAll(".inbox-bar [data-act]").forEach((b) => b.addEventListener("click", () => {
      if (b.dataset.act === "plan") inboxPlan(); else inboxAct(b.dataset.act);
    }));
    sync();
  }

  async function loadInboxCount() {
    const dashboard = await optionalApi("/api/dashboard").catch(() => null);
    if (dashboard && dashboard.inbox != null) setBadge("inbox", dashboard.inbox);
  }

  // Inbox keys; true when the key was used.
  function inboxKey(event) {
    if (event.key === "e") inboxAct("archive");
    else if (event.key === "t") inboxAct("task");
    else if (event.key === "#") inboxAct("trash");
    else if (event.key === "j" || event.key === "k") {
      if (!inbox.items.length) return false;
      const at = inbox.items.findIndex((i) => i.id === inbox.active);
      const next = Math.min(inbox.items.length - 1, Math.max(0, at + (event.key === "j" ? 1 : -1)));
      inbox.active = inbox.items[next].id;
      document.querySelectorAll(".inbox-row").forEach((r) => r.setAttribute("aria-current", String(Number(r.dataset.id) === inbox.active)));
      document.querySelector(`.inbox-row[data-id="${inbox.active}"]`)?.scrollIntoView({ block: "nearest" });
      const side = document.getElementById("inboxSide");
      if (side && inboxWide()) { side.innerHTML = inboxPreview(inbox.items[next]); hydrateMarkdown(side); }
      inbox.index = next;
    } else if (event.key === "x") {
      if (inbox.active == null) return false;
      if (inbox.selected.has(inbox.active)) inbox.selected.delete(inbox.active); else inbox.selected.add(inbox.active);
      const box = document.querySelector(`.inbox-row[data-id="${inbox.active}"] input`);
      if (box) box.checked = inbox.selected.has(inbox.active);
    } else return false;
    return true;
  }

  const DOCUMENT_KINDS = {
    pdf: { label: "PDF", className: "is-pdf" },
    markdown: { label: "Markdown", className: "is-markdown" },
    image: { label: "Image", className: "is-image" },
    word: { label: "Word", className: "is-word" },
    excel: { label: "Excel", className: "is-other" },
    sheet: { label: "Tableur", className: "is-other" },
    csv: { label: "CSV", className: "is-other" },
    other: { label: "Fichier", className: "is-other" },
  };

  function documentKind(doc) {
    const mime = String(doc.mime || "").toLowerCase();
    const name = String(doc.title || "").toLowerCase();
    if (mime.includes("pdf") || name.endsWith(".pdf")) return "pdf";
    if (mime.includes("markdown") || name.endsWith(".md")) return "markdown";
    if (mime.startsWith("image/") || /\.(png|jpe?g|gif|webp|svg)$/.test(name)) return "image";
    if (mime.includes("word") || name.endsWith(".docx")) return "word";
    if (/\.(xls|xlsb|ods)$/.test(name) || mime.includes("opendocument.spreadsheet") || mime.includes("ms-excel")) return "sheet";
    if (mime.includes("spreadsheet") || /\.(xlsx|xlsm)$/.test(name)) return "excel";
    if (mime.includes("csv") || /\.(csv|tsv)$/.test(name)) return "csv";
    return "other";
  }

  function formatBytes(size) {
    const value = Number(size) || 0;
    if (value < 1024) return `${value} o`;
    if (value < 1024 * 1024) return `${Math.round(value / 1024)} Ko`;
    return `${(value / (1024 * 1024)).toFixed(1).replace(".", ",")} Mo`;
  }

  function documentCard(doc) {
    const kind = documentKind(doc);
    const meta = DOCUMENT_KINDS[kind];
    const description = doc.description
      || "Pas encore de description liée. Ouvre le fichier pour le parcourir.";
    const moduleTag = doc.module
      ? `<span class="tag doc-module">${esc(doc.module_label ? `Module ${doc.module} · ${doc.module_label}` : `Module ${doc.module}`)}</span>`
      : "";
    const relatedTag = doc.related?.length
      ? `<span class="tag">${doc.related.length} référence${doc.related.length > 1 ? "s" : ""}</span>`
      : "";
    return `<article class="doc-card">
      <div class="doc-card-top"><span class="doc-kind ${meta.className}">${meta.label}</span><span class="doc-size">${formatBytes(doc.size)}</span></div>
      <button class="doc-title-button" type="button" onclick="HelvyxUI.openDocument(${Number(doc.id)})">${esc(doc.title)}</button>
      <p class="doc-desc">${esc(description)}</p>
      <div class="doc-tags">${moduleTag}${relatedTag}</div>
      <footer class="doc-card-foot"><span class="doc-date">${formatDate(doc.created_at, { dateOnly: true })}</span><a class="btn btn-small" href="/api/documents/${Number(doc.id)}/file" target="_blank" rel="noreferrer">${icons.documents}<span>Ouvrir</span></a></footer>
    </article>`;
  }

  async function viewDocuments(seq = state.refreshSeq) {
    const page = document.getElementById("pageView");
    showSkeleton(page, "Chargement des documents", "cards");
    const docs = await api("/api/documents");
    if (seq !== state.refreshSeq) return; // a newer refresh owns the page
    state.documents = docs;
    // Spreadsheets (xlsx, ods, csv) share one "Tableurs" filter.
    const filterKey = (doc) => (["excel", "sheet", "csv"].includes(documentKind(doc)) ? "sheet" : documentKind(doc));
    const counts = { all: docs.length, pdf: 0, markdown: 0, image: 0, word: 0, sheet: 0, other: 0 };
    for (const doc of docs) counts[filterKey(doc)] += 1;
    if (state.documentKind !== "all" && !counts[state.documentKind]) state.documentKind = "all";
    const filters = [
      ["all", "Tous"],
      ["pdf", "PDF"],
      ["markdown", "Markdown"],
      ["image", "Images"],
      ["word", "Word"],
      ["sheet", "Tableurs"],
      ["other", "Autres"],
    ].filter(([key]) => key === "all" || counts[key] > 0);
    const withDescription = docs.filter((doc) => doc.description).length;
    const modules = new Set(docs.map((doc) => doc.module).filter(Boolean)).size;
    const totalSize = docs.reduce((sum, doc) => sum + (Number(doc.size) || 0), 0);

    page.innerHTML = `${pageHeader(
      "Documents",
      [plural(docs.length, "document"), plural(withDescription, "description liée", "descriptions liées"), plural(modules, "module"), formatBytes(totalSize)].join(" · "),
      '<span class="docs-count" id="documentCount"></span>',
    )}
      <div class="docs-toolbar">
        <label class="search-bar docs-search">${icons.search}<span class="visually-hidden">Rechercher des documents</span><input id="documentSearch" type="search" placeholder="Nom, description, module…"></label>
        <div class="docs-filters" role="group" aria-label="Filtrer par type">${filters.map(([key, label]) => `<button class="filter-tab" type="button" data-doc-filter="${key}" aria-pressed="${key === state.documentKind}">${label} <span>${counts[key]}</span></button>`).join("")}</div>
        <label class="docs-sort"><span>Trier</span><select id="documentSort"><option value="recent">Récents</option><option value="name">Nom A–Z</option><option value="size">Taille</option></select></label>
      </div>
      <div id="documentList" class="docs-grid" aria-live="polite"></div>`;

    const render = () => {
      const query = document.getElementById("documentSearch").value.toLocaleLowerCase("fr").trim();
      const sort = document.getElementById("documentSort").value;
      let found = docs.filter((doc) => {
        if (state.documentKind !== "all" && filterKey(doc) !== state.documentKind) return false;
        if (!query) return true;
        const haystack = `${doc.title} ${doc.description || ""} ${doc.module || ""} ${doc.module_label || ""} ${doc.mime || ""}`;
        return haystack.toLocaleLowerCase("fr").includes(query);
      });
      if (sort === "name") found = [...found].sort((a, b) => a.title.localeCompare(b.title, "fr"));
      else if (sort === "size") found = [...found].sort((a, b) => (Number(b.size) || 0) - (Number(a.size) || 0));
      else found = [...found].sort((a, b) => String(b.created_at).localeCompare(String(a.created_at)));
      document.getElementById("documentCount").textContent = found.length === docs.length ? "" : `${plural(found.length, "résultat")} sur ${docs.length}`; // the total is in the subtitle
      document.querySelectorAll("[data-doc-filter]").forEach((button) => {
        button.setAttribute("aria-pressed", String(button.dataset.docFilter === state.documentKind));
      });
      document.getElementById("documentList").innerHTML = found.map(documentCard).join("")
        || emptyHtml("Aucun document ne correspond.", "Essaie un autre mot ou retire le filtre de type.", "Tout afficher", () => { document.getElementById("documentSearch").value = ""; setDocumentFilter("all"); }, "", "docs-empty");
    };

    document.getElementById("documentSearch").addEventListener("input", render);
    document.getElementById("documentSort").addEventListener("change", render);
    document.querySelectorAll("[data-doc-filter]").forEach((button) => {
      button.addEventListener("click", () => {
        state.documentKind = button.dataset.docFilter;
        render();
      });
    });
    render();
  }

  function setDocumentFilter(kind) {
    state.documentKind = kind;
    const search = document.getElementById("documentSearch");
    if (search) search.value = "";
    const page = document.getElementById("pageView");
    if (page && state.documents?.length) {
      // Re-render without another network round-trip.
      page.querySelectorAll("[data-doc-filter]").forEach((button) => {
        button.setAttribute("aria-pressed", String(button.dataset.docFilter === kind));
      });
      const event = new Event("input");
      search?.dispatchEvent(event);
    }
  }

  // Document viewer: a side panel on wide screens, full screen on phones.
  // Previews come from /api/documents/{id}/view (sanitized on the server).
  let docViewerKeys = null;
  let docViewerOpener = null; // the element that opened the viewer: focus goes back there on close

  function closeDocument() {
    const panel = document.querySelector(".doc-viewer");
    if (!panel) return;
    // Focus inside the viewer would be lost with it: hand it to the page instead.
    const hadFocus = panel.contains(document.activeElement);
    panel.remove();
    if (hadFocus) {
      const opener = docViewerOpener;
      if (opener?.isConnected) { opener.focus({ preventScroll: true }); }
      else {
        const main = document.querySelector(".app-main");
        if (main) { main.tabIndex = -1; main.focus({ preventScroll: true }); }
      }
    }
    if (docViewerKeys) document.removeEventListener("keydown", docViewerKeys);
    docViewerKeys = null;
    docViewerOpener = null;
  }

  function docSheet(sheet) {
    const table = document.createElement("table");
    table.className = "doc-table";
    sheet.rows.forEach((row, index) => {
      const tr = document.createElement("tr");
      row.forEach((cell) => {
        const el = document.createElement(index === 0 ? "th" : "td");
        el.textContent = cell;
        tr.appendChild(el);
      });
      table.appendChild(tr);
    });
    return table;
  }

  function renderDocBody(body, doc, view, fileUrl) {
    const kind = view.kind;
    const note = view.note ? `<p class="doc-note">${esc(view.note)}</p>` : "";
    const fallback = `<div class="doc-preview-fallback">${icons.documents}<p>Aperçu indisponible pour ce format. Télécharge le fichier pour le lire.</p>${note}</div>`;
    if (kind === "pdf") {
      body.innerHTML = `<iframe class="doc-frame" src="${fileUrl}#view=FitH" title="Aperçu de ${esc(doc.title)}"></iframe>`;
    } else if (kind === "image") {
      body.innerHTML = `<button class="doc-zoom" type="button" aria-label="Agrandir ou réduire l’image" aria-pressed="false"><img class="doc-image" src="${fileUrl}" alt="Aperçu de ${esc(doc.title)}"></button>`;
      const zoom = body.querySelector(".doc-zoom");
      zoom.addEventListener("click", () => {
        const on = zoom.getAttribute("aria-pressed") !== "true";
        zoom.setAttribute("aria-pressed", String(on));
        zoom.classList.toggle("is-zoomed", on);
      });
    } else if (kind === "markdown" || kind === "docx") {
      if (!view.html && !view.note) return void (body.innerHTML = fallback);
      body.innerHTML = `${note}<div class="doc-rendered">${view.html || ""}</div>`;
      if (kind === "markdown") wireDocMarkdown(body);
      if (view.truncated) body.insertAdjacentHTML("beforeend", '<p class="doc-note">Document coupé : seule la première partie est affichée.</p>');
    } else if (kind === "xlsx" || kind === "csv") {
      const sheets = view.sheets || [];
      if (!sheets.length) return void (body.innerHTML = fallback);
      body.innerHTML = `${note}<div class="doc-sheet-tabs"></div><div class="doc-sheet-wrap"></div>`;
      const tabs = body.querySelector(".doc-sheet-tabs");
      const wrap = body.querySelector(".doc-sheet-wrap");
      const show = (index) => {
        const sheet = sheets[index];
        wrap.replaceChildren(docSheet(sheet));
        if (sheet.truncated) {
          const info = document.createElement("p");
          info.className = "doc-note";
          info.textContent = `Affichage limité à ${sheet.rows.length} lignes. Télécharge le fichier pour tout voir.`;
          wrap.appendChild(info);
        }
        tabs.querySelectorAll("button").forEach((button, i) => button.setAttribute("aria-pressed", String(i === index)));
      };
      sheets.forEach((sheet, index) => {
        const button = document.createElement("button");
        button.type = "button";
        button.className = "doc-sheet-tab";
        button.textContent = sheet.name;
        button.addEventListener("click", () => show(index));
        tabs.appendChild(button);
      });
      if (sheets.length < 2) tabs.remove();
      show(0);
    } else if (kind === "text") {
      // `html` is the server-sanitized, colored copy (known languages); `text` is the plain fallback.
      if (view.html) {
        body.innerHTML = `${note}<div class="doc-code doc-code-colored">${view.html}</div>`;
      } else {
        body.innerHTML = `${note}<pre class="doc-code"></pre>`;
        body.querySelector(".doc-code").textContent = view.text || "";
      }
      if (view.truncated) body.insertAdjacentHTML("beforeend", '<p class="doc-note">Fichier coupé : seule la première partie est affichée.</p>');
    } else {
      body.innerHTML = fallback;
    }
  }

  // [[name]] in a note or a document: the server resolves it (note first, then document, file name without extension,
  // case-insensitive) and the reader opens it. Unknown names get a short message.
  async function openWikilink(name) {
    const { match } = await api(`/api/links/resolve?name=${encodeURIComponent(name)}`);
    if (!match) return toast(`Pas de note ni de document « ${name} ».`);
    if (match.kind === "note") {
      notesUI.active = match.id;
      notesUI.tab = "preview";
      return navigate("notes");
    }
    const docs = state.documents || await api("/api/documents");
    state.documents = docs;
    if (state.view === "documents") return openDocument(match.id);
    navigate("documents");
    setTimeout(() => openDocument(match.id), 300);
  }

  // Table of contents from h1–h3; [[wikilinks]] open the note or document they name.
  function wireDocMarkdown(body) {
    const rendered = body.querySelector(".doc-rendered");
    const headings = [...rendered.querySelectorAll("h1, h2, h3")];
    if (headings.length > 1) {
      const nav = document.createElement("nav");
      nav.className = "doc-toc";
      nav.setAttribute("aria-label", "Sommaire du document");
      headings.forEach((heading, index) => {
        heading.id = `doc-h-${index}`;
        const link = document.createElement("a");
        link.href = `#doc-h-${index}`;
        link.className = `doc-toc-${heading.tagName.toLowerCase()}`;
        link.textContent = heading.textContent;
        nav.appendChild(link);
      });
      rendered.before(nav);
    }
    rendered.addEventListener("click", (event) => {
      const link = event.target.closest(".doc-wikilink");
      if (!link) return;
      event.preventDefault();
      openWikilink(link.dataset.wikilink.trim()).catch((failure) => toast(failure.message));
    });
  }

  async function openDocument(id) {
    const doc = (state.documents || []).find((item) => Number(item.id) === Number(id));
    if (!doc) return toast("Document introuvable. Actualise la page.");
    const kind = documentKind(doc);
    const meta = DOCUMENT_KINDS[kind];
    const fileUrl = `/api/documents/${Number(doc.id)}/file`;
    // Remember the opener from the first open; switching between documents keeps the same opener.
    const opener = document.querySelector(".doc-viewer") ? docViewerOpener : document.activeElement;
    closeDocument();
    docViewerOpener = opener;
    const panel = document.createElement("aside");
    panel.className = "doc-viewer";
    panel.setAttribute("role", "dialog");
    panel.setAttribute("aria-modal", "false");
    panel.setAttribute("aria-labelledby", "docViewerTitle");
    const related = (doc.related || []).map((item) =>
      `<li><strong>${esc(item.title)}</strong><span>${esc(item.excerpt || "")}</span></li>`,
    ).join("");
    panel.innerHTML = `<header class="doc-viewer-head">
        <div class="doc-viewer-title"><span class="doc-kind ${meta.className}">${meta.label}</span><h2 id="docViewerTitle">${esc(doc.title)}</h2><p>${formatBytes(doc.size)}${doc.module ? ` · Module ${esc(doc.module)}${doc.module_label ? ` — ${esc(doc.module_label)}` : ""}` : ""} · ${formatDate(doc.created_at, { dateOnly: true })}</p></div>
        <button class="btn btn-icon btn-quiet" type="button" aria-label="Fermer l’aperçu" data-doc-close>${icons.close}<span>Fermer</span></button>
      </header>
      <div class="doc-viewer-actions">
        <a class="btn btn-small" href="${fileUrl}?download=1" rel="noreferrer">${icons.documents}<span>Télécharger</span></a>
        <a class="btn btn-small" href="${fileUrl}" target="_blank" rel="noopener noreferrer">${icons.documents}<span>Ouvrir la source</span></a>
        <button class="btn btn-small" type="button" data-doc-task>${icons.add}<span>Créer une tâche</span></button>
      </div>
      <div class="doc-viewer-body"><p class="doc-preview-loading">Chargement de l’aperçu…</p></div>
      ${related ? `<footer class="doc-viewer-foot"><h3 class="panel-title">Références</h3><ul class="doc-related">${related}</ul></footer>` : ""}`;
    document.body.appendChild(panel);
    panel.querySelector("[data-doc-close]").addEventListener("click", closeDocument);
    panel.querySelector("[data-doc-task]").addEventListener("click", () => {
      closeDocument();
      if (doc.item_id) createTaskFromItem(doc.item_id);
      else openTaskComposer({ title: doc.title, due_at: "", category: doc.module_label || "" });
    });
    docViewerKeys = (event) => { if (event.key === "Escape") closeDocument(); };
    document.addEventListener("keydown", docViewerKeys);
    panel.querySelector("[data-doc-close]").focus();

    const body = panel.querySelector(".doc-viewer-body");
    if (kind === "pdf" || kind === "image") {
      renderDocBody(body, doc, { kind }, fileUrl);
      return;
    }
    try {
      const view = await api(`/api/documents/${Number(doc.id)}/view`);
      if (!panel.isConnected) return; // closed while loading
      renderDocBody(body, doc, view, fileUrl);
    } catch (failure) {
      if (panel.isConnected) body.innerHTML = `<p class="doc-note">Aperçu indisponible : ${esc(failure.message)}</p>`;
    }
  }

  // ---------- Notes: Markdown editor, preview, tags, pin, search (#26) ----------
  // The list is on the left; the open note on the right (phone: one or the other). Edits save by themselves.
  const notesUI = { notes: [], tags: [], active: null, q: "", tag: "", sort: "updated", settings: { sort: "updated", template: "" }, saveTimer: null, previewTimer: null, pending: null, retries: 0, tagError: "", tab: "preview" };

  const noteTags = (note) => { try { return JSON.parse(note.tags || "[]"); } catch { return []; } };

  // Title and body go in one request, tags and pin in another: a rejected tag never blocks the text.
  const NOTE_FIELD_GROUPS = [["title", "body_md"], ["tags", "pinned"]];
  const NOTE_RETRY_MS = [2000, 5000, 10000];

  // Fields the user edited while a request was running keep their newer value.
  function applySavedNote(id, saved, patch) {
    const newer = notesUI.pending?.id === id ? notesUI.pending.patch : {};
    const fresh = Object.fromEntries(Object.entries(saved).filter(([key]) => !(key in newer)));
    const at = notesUI.notes.findIndex((n) => n.id === id);
    if (at >= 0) notesUI.notes[at] = { ...notesUI.notes[at], ...fresh };
    if ("title" in patch) {
      const name = document.querySelector(`.note-row[data-id="${id}"] .note-row-name`);
      if (name) name.textContent = saved.title;
    }
    if ("body_md" in patch) {
      // Same excerpt as the list render, from the body now held (a newer typed body wins).
      const row = document.querySelector(`.note-row[data-id="${id}"] .note-row-excerpt`);
      const body = notesUI.notes[at >= 0 ? at : -1]?.body_md ?? saved.body_md ?? "";
      if (row) row.textContent = noteExcerpt(body) || "Note vide";
    }
  }

  function noteExcerpt(body) {
    return stripMarkdown((body || "").slice(0, 1000)).slice(0, 110);
  }

  function requeueNoteFields(id, patch) {
    const newer = notesUI.pending?.id === id ? notesUI.pending.patch : {};
    notesUI.pending = { id, patch: { ...patch, ...newer } };
  }

  // A request that is not worth repeating: the server understood and refused (400, 404...).
  const noteRefused = (failure) => failure.status >= 400 && failure.status < 500 && ![408, 429].includes(failure.status);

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

  async function runNoteSave({ keepalive = false } = {}) {
    clearTimeout(notesUI.saveTimer);
    const job = notesUI.pending;
    if (!job) return;
    notesUI.pending = null;
    document.getElementById("noteStatus")?.replaceChildren(document.createTextNode("Enregistrement…"));
    let failure = null;
    let refused = null;
    for (const keys of NOTE_FIELD_GROUPS) {
      const patch = Object.fromEntries(keys.filter((key) => key in job.patch).map((key) => [key, job.patch[key]]));
      if (!Object.keys(patch).length) continue;
      try {
        const saved = await sendNotePatch(job.id, patch, keepalive);
        applySavedNote(job.id, saved, patch);
      } catch (cause) {
        if (noteRefused(cause)) {
          // Say it once and keep the text on screen; repeating the same request cannot succeed.
          refused = refused || cause;
        } else {
          failure = failure || cause;
          requeueNoteFields(job.id, patch);
        }
      }
    }
    if (refused) {
      const status = document.getElementById("noteStatus");
      if (status) status.textContent = "Non enregistré";
      toast(refused.message);
    }
    if (failure) {
      notesUI.retries = Math.min(notesUI.retries + 1, NOTE_RETRY_MS.length);
      const status = document.getElementById("noteStatus");
      if (status) status.textContent = "Non enregistré, nouvel essai bientôt";
      if (notesUI.retries === 1) toast(failure.message);
      notesUI.saveTimer = setTimeout(flushNoteSave, NOTE_RETRY_MS[notesUI.retries - 1]);
      return;
    }
    notesUI.retries = 0;
    if (!refused && notesUI.active === job.id && !notesUI.pending) {
      const el = document.getElementById("noteStatus");
      if (el) el.textContent = notesUI.tagError ? `Étiquettes non enregistrées : ${notesUI.tagError}` : "Enregistré";
    }
  }

  function queueNoteSave(id, patch) {
    const at = notesUI.notes.findIndex((n) => n.id === id);
    if (at >= 0) notesUI.notes[at] = { ...notesUI.notes[at], ...patch };
    notesUI.pending = { id, patch: { ...(notesUI.pending?.id === id ? notesUI.pending.patch : {}), ...patch } };
    const status = document.getElementById("noteStatus");
    if (status) status.textContent = "Modifications…";
    clearTimeout(notesUI.saveTimer);
    notesUI.saveTimer = setTimeout(flushNoteSave, 800);
  }

  // Up to 20 tags, each 1 to 40 characters once trimmed; the server enforces the same limits.
  function parseNoteTags(value) {
    const tags = [];
    for (const raw of value.split(",")) {
      const tag = raw.trim().replace(/^#+/, "").trim().toLocaleLowerCase("fr");
      if (!tag || tags.includes(tag)) continue;
      if (tag.length > 40) return { error: "Une étiquette fait 40 caractères au maximum." };
      tags.push(tag);
    }
    if (tags.length > 20) return { error: "20 étiquettes au maximum par note." };
    return { tags };
  }

  async function renderNotePreview(body) {
    const target = document.getElementById("notePreview");
    if (!target) return;
    if (!body.trim()) {
      target.innerHTML = '<p class="panel-description">Rien à afficher pour l’instant.</p>';
      return;
    }
    try {
      const { html } = await api("/api/notes/render", { method: "POST", body: JSON.stringify({ body_md: body }) });
      if (document.getElementById("noteBody")?.value === body) target.innerHTML = html;
    } catch (failure) {
      target.textContent = failure.message;
    }
  }

  async function loadNotesList() {
    const params = new URLSearchParams();
    if (notesUI.q.trim()) params.set("q", notesUI.q.trim());
    if (notesUI.tag) params.set("tag", notesUI.tag);
    params.set("sort", notesUI.sort);
    const data = await api(`/api/notes?${params}`);
    notesUI.notes = data.notes;
    notesUI.tags = data.tags;
    return data;
  }

  function noteListHtml() {
    if (!notesUI.notes.length) {
      return notesUI.q || notesUI.tag
        ? emptyHtml("Aucune note trouvée.", "Essaie un autre mot ou retire le filtre.", "Nouvelle note", () => document.getElementById("noteNew")?.click())
        : emptyHtml("Pas encore de notes.", "Crée une note pour garder une décision ou une idée importante.", "Nouvelle note", () => document.getElementById("noteNew")?.click());
    }
    return notesUI.notes.map((note) => {
      const excerpt = noteExcerpt(note.body_md);
      return `<button class="note-row" type="button" data-id="${Number(note.id)}" aria-current="${note.id === notesUI.active}">
        <span class="note-row-title">${note.pinned ? `<span class="note-pin" role="img" aria-label="Épinglée">${icons.pin}</span>` : ""}<span class="note-row-name">${esc(note.title)}</span></span>
        <span class="note-row-excerpt">${esc(excerpt) || "Note vide"}</span>
        <span class="note-row-meta">${noteTags(note).map((t) => `<span class="tag">${esc(t)}</span>`).join("")}<span>${esc(formatDate(note.updated_at, { dateOnly: true }))}</span></span>
      </button>`;
    }).join("");
  }

  function noteEditorHtml(note) {
    if (!note) return emptyHtml("Choisis une note", "Ou crée-en une avec « Nouvelle note ».", "Nouvelle note", () => document.getElementById("noteNew")?.click(), "", "note-empty");
    return `<div class="note-editor" data-id="${Number(note.id)}">
      <div class="note-editor-bar">
        <button class="btn btn-quiet note-back" type="button" id="noteBack">← Notes</button>
        <span class="note-status" id="noteStatus" role="status" aria-live="polite">Enregistré</span>
        <button class="btn btn-small btn-quiet note-pin-toggle" type="button" id="notePin" aria-pressed="${note.pinned ? "true" : "false"}">${icons.pin}<span>${note.pinned ? "Épinglée" : "Épingler"}</span></button>
        <button class="btn btn-small btn-quiet source-remove" type="button" id="noteDelete">Supprimer</button>
      </div>
      <label class="visually-hidden" for="noteTitle">Titre</label>
      <input id="noteTitle" class="note-title-input" maxlength="160" value="${esc(note.title)}" placeholder="Titre de la note">
      <label class="visually-hidden" for="noteTags">Étiquettes</label>
      <input id="noteTags" class="note-tags-input" maxlength="840" value="${esc(noteTags(note).join(", "))}" placeholder="Étiquettes, séparées par des virgules">
      <div class="note-tabs" role="tablist" aria-label="Lire ou modifier">
        <button type="button" role="tab" id="noteTabPreview" aria-selected="${notesUI.tab === "preview"}">Lire</button>
        <button type="button" role="tab" id="noteTabWrite" aria-selected="${notesUI.tab === "write"}">Modifier</button>
      </div>
      <div class="note-panes" data-tab="${notesUI.tab}">
        <textarea id="noteBody" class="note-body-input" spellcheck="true" aria-label="Contenu en Markdown" placeholder="Écris en Markdown. [[Titre]] relie une autre note.">${esc(note.body_md)}</textarea>
        <div id="notePreview" class="note-preview doc-rendered" aria-label="Aperçu"></div>
      </div>
      <section class="note-backlinks" id="noteBacklinks" aria-label="Mentionné dans"></section>
    </div>`;
  }

  async function viewNotes(seq = state.refreshSeq) {
    const page = document.getElementById("pageView");
    showSkeleton(page, "Chargement des notes");
    await flushNoteSave();
    const settings = await optionalApi("/api/notes/settings");
    if (settings) { notesUI.settings = settings; if (!notesUI.sortTouched) notesUI.sort = settings.sort; }
    await loadNotesList();
    if (seq !== state.refreshSeq) return; // a newer refresh owns the page
    if (!notesUI.notes.some((n) => n.id === notesUI.active)) notesUI.active = null;
    page.innerHTML = `${pageHeader("Notes", "Écris en Markdown, étiquette, épingle et retrouve tout en un instant.", '<button class="btn btn-primary" type="button" id="noteNew">Nouvelle note</button>')}
      <div class="notes-layout${notesUI.active != null ? " has-active" : ""}" id="notesLayout">
        <section class="notes-side" aria-label="Liste des notes">
          <div class="search-bar">${icons.search}<label class="visually-hidden" for="noteSearch">Rechercher</label><input id="noteSearch" type="search" value="${esc(notesUI.q)}" placeholder="Rechercher dans les notes…"></div>
          <div class="notes-filters">
            <label class="docs-sort"><span>Trier</span><select id="noteSort"><option value="updated"${notesUI.sort === "updated" ? " selected" : ""}>Récentes</option><option value="title"${notesUI.sort === "title" ? " selected" : ""}>Titre A–Z</option></select></label>
            <div class="docs-filters" role="group" aria-label="Filtrer par étiquette" id="noteTagFilters"></div>
          </div>
          <div class="note-list" id="noteList"></div>
          <details class="disclosure note-settings"><summary>Réglages des notes</summary>
            <label class="form-field">Tri par défaut<select id="noteDefaultSort"><option value="updated"${notesUI.settings.sort === "updated" ? " selected" : ""}>Récentes</option><option value="title"${notesUI.settings.sort === "title" ? " selected" : ""}>Titre A–Z</option></select></label>
            <label class="form-field">Modèle d’une nouvelle note<textarea id="noteTemplate" rows="5" placeholder="## Contexte&#10;&#10;## Idées">${esc(notesUI.settings.template)}</textarea></label>
            <button class="btn" type="button" id="noteSettingsSave">Enregistrer</button>
          </details>
        </section>
        <section class="notes-main" id="noteMain" aria-label="Note ouverte"></section>
      </div>`;
    const list = document.getElementById("noteList");
    const main = document.getElementById("noteMain");
    const layout = document.getElementById("notesLayout");
    const paintList = () => {
      list.innerHTML = noteListHtml();
      document.getElementById("noteTagFilters").innerHTML = notesUI.tags.map(({ tag, count }) => `<button class="filter-tab" type="button" data-tag="${esc(tag)}" aria-pressed="${tag === notesUI.tag}">${esc(tag)} <span>${count}</span></button>`).join("");
    };
    const reload = async () => { await loadNotesList(); paintList(); };
    const open = async (id) => {
      await flushNoteSave();
      notesUI.active = id;
      notesUI.tagError = "";
      const note = notesUI.notes.find((n) => n.id === id);
      main.innerHTML = noteEditorHtml(note);
      layout.classList.toggle("has-active", note != null);
      list.querySelectorAll(".note-row").forEach((r) => r.setAttribute("aria-current", String(Number(r.dataset.id) === id)));
      if (note) wireEditor(note);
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
          if (status) status.textContent = `Étiquettes non enregistrées : ${parsed.error}`;
          return;
        }
        queueNoteSave(note.id, { tags: parsed.tags });
      });
      tags.addEventListener("change", async () => { await flushNoteSave(); await reload(); });
      document.getElementById("notePin").addEventListener("click", async () => {
        const pinned = !notesUI.notes.find((n) => n.id === note.id)?.pinned;
        queueNoteSave(note.id, { pinned });
        await flushNoteSave();
        await reload();
        await open(note.id);
      });
      document.getElementById("noteBack").addEventListener("click", async () => { await flushNoteSave(); await reload(); notesUI.active = null; layout.classList.remove("has-active"); });
      document.getElementById("noteDelete").addEventListener("click", async () => {
        const ok = await confirmDialog({ title: `Supprimer « ${title.value || "Sans titre"} » ?`, message: "La note sera supprimée définitivement.", confirmLabel: "Supprimer" });
        if (!ok) return;
        try {
          notesUI.pending = null;
          clearTimeout(notesUI.saveTimer);
          await api(`/api/notes/${note.id}`, { method: "DELETE" });
          toast("Note supprimée.");
          notesUI.active = null;
          await reload();
          main.innerHTML = noteEditorHtml(null);
          layout.classList.remove("has-active");
        } catch (failure) { toast(failure.message); }
      });
      const setTab = (tab) => {
        notesUI.tab = tab;
        document.querySelector(".note-panes").dataset.tab = tab;
        document.getElementById("noteTabWrite").setAttribute("aria-selected", String(tab === "write"));
        document.getElementById("noteTabPreview").setAttribute("aria-selected", String(tab === "preview"));
        if (tab === "preview") renderNotePreview(body.value);
      };
      document.getElementById("noteTabWrite").addEventListener("click", () => setTab("write"));
      document.getElementById("noteTabPreview").addEventListener("click", () => setTab("preview"));
      document.getElementById("notePreview").addEventListener("click", async (event) => {
        const link = event.target.closest(".doc-wikilink");
        if (!link) return;
        event.preventDefault();
        openWikilink(link.dataset.wikilink.trim()).catch((failure) => toast(failure.message));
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
        panel.innerHTML = `<h3 class="panel-title">Mentionné dans</h3>${found.length
          ? `<ul class="note-backlink-list">${found.map((n) => `<li><button class="note-backlink" type="button" data-id="${Number(n.id)}">${esc(n.title)}</button></li>`).join("")}</ul>`
          : '<p class="panel-description">Aucune autre note ne renvoie ici.</p>'}`;
        panel.addEventListener("click", (event) => {
          const button = event.target.closest("[data-id]");
          if (button) open(Number(button.dataset.id));
        });
      } catch { /* the panel stays empty */ }
    };
    paintList();
    if (notesUI.active != null) await open(notesUI.active); else main.innerHTML = noteEditorHtml(null);
    list.addEventListener("click", (event) => {
      const row = event.target.closest(".note-row");
      if (row) { notesUI.tab = "preview"; open(Number(row.dataset.id)); }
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
    document.getElementById("noteSort").addEventListener("change", async (event) => { notesUI.sort = event.target.value; notesUI.sortTouched = true; await reload(); });
    document.getElementById("noteNew").addEventListener("click", async () => {
      try {
        await flushNoteSave();
        const note = await api("/api/notes", { method: "POST", body: JSON.stringify({ title: "", body_md: notesUI.settings.template || "" }) });
        notesUI.q = ""; notesUI.tag = "";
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
        toast("Réglages enregistrés.");
      } catch (failure) { toast(failure.message); }
    });
  }

  // Statistiques: numbers computed by GET /api/stats. Charts are inline SVG (no library, no inline styles).
  // A series without any value shows a calm empty state instead of an empty chart.
  function statDay(iso) {
    const [, month = "", day = ""] = String(iso).split("-");
    return `${day}/${month}`;
  }

  function statNumber(value, digits = 0) {
    return Number(value || 0).toLocaleString("fr-FR", { minimumFractionDigits: 0, maximumFractionDigits: digits });
  }

  // bars: [{ label, title, value, current }]. Returns "" when every value is zero.
  function statBarChart(bars, { name, unit = "", digits = 0 }) {
    const max = Math.max(0, ...bars.map((bar) => Number(bar.value) || 0));
    if (max <= 0) return "";
    const width = 320;
    const height = 168;
    const top = 26;
    const bottom = 26;
    const plot = height - top - bottom;
    const baseline = top + plot;
    const slot = width / bars.length;
    const barWidth = Math.min(26, slot * 0.62);
    const body = bars.map((bar, index) => {
      const value = Number(bar.value) || 0;
      const x = index * slot + (slot - barWidth) / 2;
      const center = index * slot + slot / 2;
      const h = value > 0 ? Math.max(2, (value / max) * plot) : 0;
      const shown = `${statNumber(value, digits)}${unit}`;
      const rect = h
        ? `<rect class="chart-bar${bar.current ? " is-current" : ""}" x="${x.toFixed(1)}" y="${(baseline - h).toFixed(1)}" width="${barWidth.toFixed(1)}" height="${h.toFixed(1)}" rx="3"><title>${esc(bar.title)} : ${esc(shown)}</title></rect>`
        : "";
      return `${rect}<text class="chart-value" x="${center.toFixed(1)}" y="${(baseline - h - 6).toFixed(1)}" text-anchor="middle">${esc(value ? shown : "0")}</text><text class="chart-label" x="${center.toFixed(1)}" y="${height - 6}" text-anchor="middle">${esc(bar.label)}</text>`;
    }).join("");
    const summary = bars.map((bar) => `${bar.title} ${statNumber(bar.value, digits)}${unit}`).join(", ");
    // Scrolls sideways on narrow screens: the svg never shrinks below 320px, so its text stays 12px.
    return `<div class="chart-scroll"><svg class="chart" viewBox="0 0 ${width} ${height}" role="img" aria-label="${esc(`${name} : ${summary}`)}"><line class="chart-base" x1="0" x2="${width}" y1="${baseline}" y2="${baseline}"/>${body}</svg></div>`;
  }

  // A thin horizontal meter; `share` is 0 to 1 of the longest row.
  function statMeter(share) {
    const pct = Math.max(0, Math.min(100, share * 100));
    return `<svg class="meter" viewBox="0 0 100 8" preserveAspectRatio="none" aria-hidden="true"><rect class="meter-track" x="0" y="0" width="100" height="8"/><rect class="meter-fill" x="0" y="0" width="${pct.toFixed(2)}" height="8"/></svg>`;
  }

  function statPanel(title, description, body, count = "", countClass = "") {
    return `<section class="panel stats-panel">
      <header class="panel-header"><div><h2 class="panel-title">${title}</h2><p class="panel-description">${description}</p></div>${count !== "" ? `<span class="panel-count ${countClass}">${esc(String(count))}</span>` : ""}</header>
      ${body}
    </section>`;
  }

  function statEmpty(title, text) {
    return `<div class="empty-state"><strong>${title}</strong><p>${text}</p></div>`;
  }

  function statDelay(days) {
    if (days === null || days === undefined) return "—";
    if (Math.abs(days) < 0.05) return "À l’heure";
    return `${days > 0 ? "+" : ""}${statNumber(days, 1)} j`;
  }

  function statTasksPanel(tasks) {
    const weeks = tasks.done_per_week || [];
    const done = weeks.reduce((sum, week) => sum + (Number(week.count) || 0), 0);
    const bars = weeks.map((week, index) => ({
      label: statDay(week.week_start),
      title: `Semaine du ${statDay(week.week_start)}`,
      value: week.count,
      current: index === weeks.length - 1,
    }));
    const chart = statBarChart(bars, { name: "Tâches terminées par semaine" });
    const delay = tasks.avg_done_delay_days;
    const delayText = tasks.done_delay_sample
      ? `${delay > 0.05 ? "En moyenne, tu termines " + statNumber(delay, 1) + " j après l’échéance" : delay < -0.05 ? "En moyenne, tu termines " + statNumber(-delay, 1) + " j avant l’échéance" : "Tu termines tes tâches le jour de l’échéance"} (90 derniers jours, ${plural(tasks.done_delay_sample, "tâche")}).`
      : "Délai moyen : pas encore de tâche terminée avec une échéance.";
    const categories = tasks.by_category || [];
    const categoryList = categories.length
      ? `<h3 class="stats-subtitle">Par catégorie</h3><ul class="stats-list">${categories.map((c) => `<li><span class="stats-name">${esc(c.category)}</span><span class="stats-figures">${statNumber(c.open)} ouverte${c.open > 1 ? "s" : ""} · ${statNumber(c.done)} terminée${c.done > 1 ? "s" : ""}</span></li>`).join("")}</ul>`
      : statEmpty("Pas encore de tâches classées.", "Ajoute une catégorie à une tâche pour la voir ici.");
    return statPanel(
      "Tâches",
      "Terminées par semaine, sur 8 semaines.",
      `${chart || statEmpty("Aucune tâche terminée sur 8 semaines.", "Les tâches que tu termines apparaissent ici, semaine par semaine.")}
       <p class="stats-note">${delayText}</p>
       ${categoryList}`,
      done,
    );
  }

  function statCoursesPanel(courses) {
    const weeks = courses.weeks || [];
    const current = Math.floor(weeks.length / 2); // the server returns 4 weeks back, this one, 4 forward
    const total = weeks.reduce((sum, week) => sum + (Number(week.hours) || 0), 0);
    const chart = statBarChart(weeks.map((week, index) => ({
      label: statDay(week.week_start),
      title: `Semaine du ${statDay(week.week_start)}`,
      value: week.hours,
      current: index === current,
    })), { name: "Heures de cours par semaine", unit: " h", digits: 1 });
    const modules = courses.modules || [];
    const max = Math.max(0, ...modules.map((m) => Number(m.hours) || 0));
    const moduleList = modules.length
      ? `<h3 class="stats-subtitle">Par module</h3><ul class="stats-list">${modules.map((m) => `<li class="stats-meter"><div class="stats-meter-head"><span class="stats-name">${esc(m.module)}</span><span class="stats-figures">${statNumber(m.hours, 1)} h</span></div>${statMeter(max ? m.hours / max : 0)}</li>`).join("")}</ul>`
      : statEmpty("Aucun cours planifié sur ces 9 semaines.", "Les événements avec une heure de début et de fin sont comptés. Les journées entières ne le sont pas.");
    const unparsed = Number(courses.unparsed_series) || 0;
    const unparsedNote = unparsed > 0
      ? `<p class="stats-note">${unparsed} série${unparsed > 1 ? "s" : ""} de cours n’a pas pu être lue (règle de répétition inconnue) : ${unparsed > 1 ? "elles comptent" : "elle compte"} une seule fois.</p>`
      : "";
    return statPanel(
      "Cours",
      "Heures planifiées, 4 semaines avant et 4 semaines après.",
      `${chart || statEmpty("Aucune heure de cours sur cette période.", "Ajoute ou synchronise ton agenda pour voir la charge ici.")}
       ${moduleList}${unparsedNote}`,
      total ? `${statNumber(total, 1)} h` : "",
    );
  }

  function statImportsPanel(imports) {
    const days = imports.days || [];
    const imported = days.reduce((sum, day) => sum + (Number(day.count) || 0), 0);
    const chart = statBarChart(days.map((day, index) => ({
      label: String(day.day).split("-")[2] || "",
      title: statDay(day.day),
      value: day.count,
      current: index === days.length - 1,
    })), { name: "Éléments importés par jour" });
    const sources = imports.by_source || [];
    const sourceList = sources.length
      ? `<h3 class="stats-subtitle">Par source</h3><ul class="stats-list">${sources.map((s) => `<li><span class="stats-name">${esc(s.source)}</span><span class="stats-figures">${statNumber(s.count)}</span></li>`).join("")}</ul>`
      : "";
    const errors = imports.errors || [];
    const errorBlock = errors.length
      ? `<h3 class="stats-subtitle">Erreurs de synchro</h3><div class="stats-errors">${errors.map((e) => `<article class="stats-error"><strong>${esc(e.source)}</strong><time datetime="${esc(e.started_at)}">${esc(formatDate(e.started_at))}</time><div class="stats-error-text">${e.friendly ? `<strong class="stats-error-what">${esc(e.friendly.message)}</strong> ${esc(e.friendly.action)}<details class="error-detail"><summary>Détail technique</summary><code>${esc(e.friendly.detail || e.error)}</code></details>` : esc(e.error || "Erreur sans détail.")}</div></article>`).join("")}</div>`
      : `<p class="stats-ok">Aucune erreur de synchro sur 14 jours.</p>`;
    return statPanel(
      "Imports",
      "Éléments reçus par jour, sur 14 jours, et état des synchros.",
      `${chart || statEmpty("Aucun élément importé sur 14 jours.", "Les nouveaux éléments de tes sources apparaissent ici après une synchro.")}
       ${sourceList}
       ${errorBlock}`,
      imported ? plural(imported, "élément") : "",
      errors.length ? "is-danger" : "",
    );
  }

  function statLibraryPanel(library) {
    const tiles = [
      ["Documents", library.documents, library.documents_added],
      ["Notes", library.notes, library.notes_added],
    ];
    const body = `<div class="stats-tiles">${tiles.map(([name, total, added]) => `<div class="stats-tile"><span class="stats-name">${esc(name)}</span><strong class="stat-value">${statNumber(total)}</strong><span class="stats-figures">+${statNumber(added)} sur ${library.added_days} jours</span></div>`).join("")}</div>`;
    return statPanel("Bibliothèque", "Documents et notes, avec leur croissance récente.", body);
  }

  async function viewStats(seq = state.refreshSeq) {
    const page = document.getElementById("pageView");
    showSkeleton(page, "Chargement des statistiques", "cards");
    const stats = await api("/api/stats");
    if (seq !== state.refreshSeq) return; // a newer refresh owns the page
    const t = stats.tasks;
    const doneTotal = (t.done_per_week || []).reduce((sum, week) => sum + (Number(week.count) || 0), 0);
    const strip = `<nav class="overview-strip stats-strip" aria-label="Chiffres clés">
        <div class="overview-cell"><span class="overview-label"><strong>Terminées</strong><span>8 dernières semaines</span></span><span class="overview-value">${statNumber(doneTotal)}</span></div>
        <div class="overview-cell ${t.overdue ? "is-danger" : ""}"><span class="overview-label"><strong>En retard</strong><span>Échéance dépassée</span></span><span class="overview-value">${statNumber(t.overdue)}</span></div>
        <div class="overview-cell"><span class="overview-label"><strong>Ouvertes</strong><span>À faire</span></span><span class="overview-value">${statNumber(t.open)}</span></div>
        <div class="overview-cell"><span class="overview-label"><strong>Délai moyen</strong><span>Par rapport à l’échéance</span></span><span class="overview-value">${esc(statDelay(t.avg_done_delay_days))}</span></div>
      </nav>`;
    page.innerHTML = `${pageHeader("Statistiques", "Calculées toutes seules à partir de tes tâches, agendas, imports et documents. Rien à saisir.")}
      ${statsKpis(stats)}
      <div class="stats-grid stats-charts">
        ${dailyChartPanel(stats.days || [])}
        ${heatmapPanel(stats.heatmap || [])}
        ${categoryBarsPanel(t.by_category || [])}
      </div>
      ${strip}
      <div class="stats-grid">
        ${statTasksPanel(t)}
        ${statCoursesPanel(stats.courses)}
        ${statImportsPanel(stats.imports)}
        ${statLibraryPanel(stats.library)}
      </div>`;
  }

  // Three LED figures: done in the window, on-time share, streak.
  function statsKpis(stats) {
    const w = stats.window || {};
    const pct = w.with_due ? Math.round((w.on_time / w.with_due) * 100) : null;
    const streak = stats.streak || {};
    const since = streak.since ? new Intl.DateTimeFormat("fr-CH", { day: "numeric", month: "short" }).format(new Date(`${streak.since}T12:00:00`)) : null;
    const kpi = (label, hint, value, unit) => `<div class="stat-kpi"><span class="overview-label"><strong>${label}</strong><span>${hint}</span></span><span class="stat-kpi-value">${value}${unit ? `<span class="stat-kpi-unit">${unit}</span>` : ""}</span></div>`;
    return `<nav class="stats-kpis" aria-label="Chiffres clés de la période">
      ${kpi("Faites", `tâches sur ${(stats.days || []).length || 14} jours`, ledHtml(String(Number(w.done) || 0)), "")}
      ${kpi("À temps", `${Number(w.on_time) || 0} sur ${Number(w.with_due) || 0} avant l’échéance`, pct === null ? "—" : ledHtml(String(pct)), pct === null ? "" : "%")}
      ${kpi("Série", streak.days ? `depuis le ${since}` : "aucune série en cours", ledHtml(String(Number(streak.days) || 0)), Number(streak.days) > 1 ? "jours" : "jour")}
    </nav>`;
  }

  // 14 days as dot columns, with the first, middle and last date under the chart.
  function dailyChartPanel(days) {
    if (!days.length) return "";
    const today = isoDay(new Date());
    const cols = days.map((day) => dayDotColumn(day, today, { weekday: false })).join("");
    const first = new Intl.DateTimeFormat("fr-CH", { day: "numeric", month: "short" }).format(new Date(`${days[0].day}T12:00:00`));
    const last = new Intl.DateTimeFormat("fr-CH", { day: "numeric", month: "short" }).format(new Date(`${days.at(-1).day}T12:00:00`));
    return `<section class="panel stats-panel wg-panel" aria-labelledby="dailyHeading">
      <header class="panel-header"><div><h2 class="panel-title" id="dailyHeading">Tâches faites par jour</h2><p class="panel-description">Points pleins : faites. Rouge : en retard. Contour : prévues.</p></div></header>
      <div class="wg-cols wg-cols-14">${cols}</div>
      <p class="wg-axis"><span>${esc(first)}</span><span>${esc(last)}</span></p>
      <p class="wg-legend"><span><i class="wg-dot done"></i>faites</span><span><i class="wg-dot plan"></i>prévues</span><span><i class="wg-dot late"></i>en retard</span></p>
    </section>`;
  }

  // 12 weeks, one square per day, Monday on top. Five levels from the busiest day; every square has a label.
  function heatmapPanel(cells) {
    if (!cells.length) return "";
    const max = Math.max(1, ...cells.map((c) => Number(c.count) || 0));
    // Absolute levels: 0, 1, 2, 3, and 4 or more, matching the legend.
    const level = (n) => Math.max(0, Math.min(4, n));
    const first = new Date(`${cells[0].day}T12:00:00`);
    const pad = (first.getDay() + 6) % 7;
    const squares = [
      ...Array(pad).fill('<span class="hm-cell is-pad" aria-hidden="true"></span>'),
      ...cells.map((c) => {
        const d = new Date(`${c.day}T12:00:00`);
        const label = `${new Intl.DateTimeFormat("fr-CH", { weekday: "long", day: "numeric", month: "short" }).format(d)} : ${Number(c.count) || 0} faite${Number(c.count) === 1 ? "" : "s"}`;
        return `<span class="hm-cell hm-${level(Number(c.count) || 0)}" tabindex="0" role="img" aria-label="${esc(label)}" title="${esc(label)}"></span>`;
      }),
    ].join("");
    return `<section class="panel stats-panel" aria-labelledby="heatmapHeading">
      <header class="panel-header"><div><h2 class="panel-title" id="heatmapHeading">Régularité · 12 semaines</h2><p class="panel-description">Une case par jour, lundi en haut.</p></div></header>
      <div class="hm-wrap">
        <div class="hm-days" aria-hidden="true"><span>L</span><span>M</span><span>M</span><span>J</span><span>V</span><span>S</span><span>D</span></div>
        <div class="hm-grid">${squares}</div>
      </div>
      <p class="wg-legend hm-legend" aria-label="Niveaux : nombre de tâches faites par jour">${["0", "1", "2", "3", "4 et +"].map((label, i) => `<span class="hm-key"><i class="hm-cell hm-${i}"></i><span class="heatmap-legend-value">${label}</span></span>`).join("")}</p>
    </section>`;
  }

  // Tasks per category as 20-segment bars, scaled to the largest category.
  function categoryBarsPanel(categories) {
    const rows = categories.map((c) => ({ ...c, total: (Number(c.open) || 0) + (Number(c.done) || 0) }));
    if (!rows.length) return "";
    const max = Math.max(1, ...rows.map((r) => r.total));
    const total = rows.reduce((sum, r) => sum + r.total, 0);
    const bars = rows.map((r) => {
      const lit = Math.round((r.total / max) * 20);
      const segs = Array.from({ length: 20 }, (_, i) => `<span class="cat-seg${i < lit ? " is-on" : ""}"></span>`).join("");
      return `<div class="cat-row"><span class="cat-name">${esc(r.category)}</span><span class="cat-bar" aria-hidden="true">${segs}</span><span class="cat-count">${r.total}</span></div>`;
    }).join("");
    return `<section class="panel stats-panel" aria-labelledby="catHeading">
      <header class="panel-header"><div><h2 class="panel-title" id="catHeading">Charge par catégorie</h2></div><span class="panel-count">${total} tâches</span></header>
      <div class="cat-list">${bars}</div>
    </section>`;
  }

  // Réglages: a section menu beside one open section (phone: the menu, then one screen per section).
  // Every section stays in the DOM, so the forms keep their handlers and their typed values.
  const SETTINGS_SECTIONS = [
    ["general", "Général"], ["notifications", "Notifications"], ["sync", "Synchronisation et sources"],
    ["agenda", "Agenda et tâches"], ["appearance", "Apparence"], ["account", "Compte"], ["status", "État du hub"],
    ["about", "À propos"],
  ];

  // Cleanup delays (/api/defaults, #54): [key, label, help, max]. Every field saves when it changes.
  const CLEANUP_FIELDS = [
    ["past_event_days", "Événements passés", "Un événement passé sans décision part en archive après ce délai.", 30],
    ["done_task_days", "Tâches terminées", "Une tâche terminée reste barrée dans les listes pendant ce délai.", 30],
    ["retired_task_days", "Tâches retirées", "Une tâche retirée part à la corbeille après ce délai.", 30],
    ["read_item_days", "Éléments lus de la boîte", "Un élément de la boîte de réception marqué « Lu » est archivé après ce délai.", 365],
    ["trash_days", "Corbeille", "Ce qui est à la corbeille est effacé pour de bon après ce délai.", 365],
  ];

  // Per-device display options (kept in this browser, like the task view mode).
  const START_VIEWS = [["today", "Aujourd’hui"], ["tasks", "Tâches"], ["calendar", "Agenda"], ["inbox", "Boîte de réception"]];

  function applyDisplayPrefs() {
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
    const rows = CLEANUP_FIELDS.map(([key, label, help, max]) => settingsRow(label, `${help} (1 à ${max} jours)`,
      `<input id="cleanup-${key}" type="number" min="1" max="${max}" inputmode="numeric" data-cleanup="${key}" data-good="${Number(cleanup[key]) || 1}" value="${Number(cleanup[key]) || 1}"> <span class="settings-value">jours</span>`,
      { forId: `cleanup-${key}` })).join("");
    const hour = typeof morningHour === "number"
      ? settingsRow("Rappel du matin", "Heure du rappel des échéances « toute la journée ».",
        `<select id="morningHour" aria-label="Heure du rappel du matin">${Array.from({ length: 24 }, (_, h) => `<option value="${h}" ${h === morningHour ? "selected" : ""}>${String(h).padStart(2, "0")}:00</option>`).join("")}</select>`,
        { forId: "morningHour" })
      : "";
    return `<div class="settings-block" id="cleanupBlock">
      <h3 class="settings-block-title">Rangement automatique</h3>
      <p class="settings-intro">Chaque réglage s’enregistre dès que tu le modifies.</p>
      ${rows}${hour}
      ${settingsRow("Corbeille", "Retrouve ou supprime ce qui a été rangé.", `<button class="btn" type="button" onclick="HelvyxUI.navigate('trash')">Ouvrir la corbeille</button>`)}
      <p class="save-status" id="cleanupSaveStatus" role="status" aria-live="polite"></p>
    </div>`;
  }

  function bindCleanup() {
    const block = document.getElementById("cleanupBlock");
    if (!block) return;
    block.addEventListener("change", async (event) => {
      const field = event.target;
      try {
        saveLine("cleanupSaveStatus", "Enregistrement…");
        if (field.dataset.cleanup) {
          const saved = await api("/api/defaults", { method: "PUT", body: JSON.stringify({ [field.dataset.cleanup]: Number(field.value) }) });
          field.value = saved[field.dataset.cleanup];
          field.dataset.good = field.value;
        } else if (field.id === "morningHour") {
          await api("/api/notifications/settings", { method: "PUT", body: JSON.stringify({ morning_hour: Number(field.value) }) });
        } else return;
        saveLine("cleanupSaveStatus", "Enregistré.");
      } catch (failure) {
        // Rejected (empty, 0, 1.5, out of range): put the last saved value back.
        if (field.dataset.good) field.value = field.dataset.good;
        saveLine("cleanupSaveStatus", failure.message, true);
      }
    });
  }

  function appearancePane() {
    const start = readPref("start", "today");
    return `<p class="settings-intro">Ces choix valent pour cet appareil. Chaque réglage s’enregistre dès que tu le modifies.</p>
      <div class="settings-block" id="appearanceBlock">
        ${settingsRow("Page de départ", "La page qui s’ouvre quand tu lances Helvyx.", `<select id="startView">${START_VIEWS.map(([id, label]) => `<option value="${id}" ${id === start ? "selected" : ""}>${label}</option>`).join("")}</select>`, { forId: "startView" })}
        ${settingsRow("Réduire les animations", "Supprime les glissements et fondus. Déjà actif si ton appareil le demande.", `<label class="switch"><input id="reduceMotion" type="checkbox" ${readPref("reduce-motion", "0") === "1" ? "checked" : ""}><span class="visually-hidden">Réduire les animations</span></label>`)}
        <p class="save-status" id="appearanceSaveStatus" role="status" aria-live="polite"></p>
      </div>`;
  }

  function bindAppearance() {
    const block = document.getElementById("appearanceBlock");
    if (!block) return;
    block.addEventListener("change", (event) => {
      if (event.target.id === "startView") writePref("start", event.target.value);
      else if (event.target.id === "reduceMotion") { writePref("reduce-motion", event.target.checked ? "1" : "0"); applyDisplayPrefs(); }
      else return;
      saveLine("appearanceSaveStatus", "Enregistré.");
    });
  }

  const UPDATE_RESULTS = { ok: "Mise à jour installée", uptodate: "À jour", no_tag: "Aucune version publiée", refused: "Mise à jour refusée", failed: "Échec de la mise à jour" };

  function aboutPane(config) {
    const update = config.update;
    const docs = [["Installer et mettre à jour le serveur", "docs/exploitation/SERVER.md"], ["Notifications ntfy", "docs/exploitation/NTFY.md"], ["Utiliser Helvyx sur Android", "docs/guides/ANDROID.md"], ["Accès à distance", "docs/exploitation/REMOTE-ACCESS.md"]];
    return `${settingsGroup("Version", [
      settingsRow("Helvyx", "La version de ce serveur.", config.version ? versionPill() : `<span class="settings-value">inconnue</span>`),
      settingsRow("Dernière vérification de mise à jour", update ? esc(update.message || "") : "Le serveur n’a pas encore vérifié les mises à jour.",
        update ? `<span class="settings-value">${esc(UPDATE_RESULTS[update.result] || update.result)} · ${esc(formatDate(update.at, { weekday: "short" }))}${update.version ? ` · ${esc(update.version)}` : ""}</span>` : `<span class="settings-value">Jamais</span>`),
    ].join(""))}
    ${settingsGroup("Documentation (GitHub, compte requis)", `<ul class="about-links">${docs.map(([label, path]) => `<li><a href="https://github.com/helyx7/helvyx/blob/main/${path}" target="_blank" rel="noopener noreferrer">${label}</a></li>`).join("")}</ul>`)}`;
  }

  // One setting: name and short help on the left, its control on the right.
  function settingsRow(label, help, control, { forId = "", helpId = "", attrs = "" } = {}) {
    const name = forId ? `<label class="settings-label" for="${forId}">${label}</label>` : `<span class="settings-label">${label}</span>`;
    return `<div class="settings-row" ${attrs}><div class="settings-copy">${name}${help ? `<span class="settings-help"${helpId ? ` id="${helpId}"` : ""}>${help}</span>` : ""}</div>${control ? `<div class="settings-control">${control}</div>` : ""}</div>`;
  }

  function settingsGroup(title, rows) {
    return `<div class="settings-block">${title ? `<h3 class="settings-block-title">${title}</h3>` : ""}${rows}</div>`;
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
    if (!window.matchMedia("(max-width: 800px)").matches) return;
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
        <div class="health-problem-head"><span class="health-level">${p.level === "error" ? "Erreur" : "À vérifier"}</span><strong>${esc(p.title)}</strong></div>
        <p class="health-problem-detail">${esc(p.detail)}</p>
        <p class="health-problem-action"><span>À faire :</span> ${esc(p.action)}</p>
        ${p.technical ? `<details class="error-detail"><summary>Détail technique</summary><code>${esc(p.technical)}</code></details>` : ""}
      </article>`;
    const when = (value) => (value ? formatDate(value) : "jamais");
    const kindLabel = { ics: "Calendrier ICS", local: "Dossier" };
    const sourceRows = f.sources.length
      ? f.sources.map((source) => settingsRow(esc(source.name), `${esc(kindLabel[source.kind] || source.kind)}${source.enabled ? "" : " · désactivée"}`,
        `<span class="settings-value">Dernière synchro réussie : ${esc(when(source.last_success_at))}</span>`)).join("")
      : settingsRow("Aucune source", "Ajoute un calendrier ou un dossier dans Sources.", "");
    const disk = f.disk_free_gb === null || f.disk_free_gb === undefined ? "inconnu" : `${f.disk_free_gb} Go libres`;
    const backup = f.backup_age_days === null || f.backup_age_days === undefined ? "aucune" : `il y a ${Math.floor(f.backup_age_days)} j`;
    const update = f.update ? `${esc(f.update.result)} · ${esc(formatDate(f.update.at))}` : "aucune trace";
    const dbSize = f.db_bytes ? formatBytes(f.db_bytes) : "inconnue";
    return `<div class="health-state ${ok ? "is-ok" : hasError ? "is-error" : "is-warning"}">
        <span class="health-state-mark" aria-hidden="true">${ok ? icons.check : icons.alert}</span>
        <div><strong class="health-state-title">${esc(health.summary)}</strong>
        <p class="health-state-copy">${ok ? "Sources, notifications, serveur et base sont en ordre." : "Chaque point ci-dessous dit quoi faire."}</p></div>
      </div>
      <div class="health-problems" id="healthProblems">${problems.map(problemRow).join("") || '<div class="empty-state"><strong>Rien à régler.</strong><p>Aucun problème détecté sur le hub.</p></div>'}</div>
      ${health.passing?.length ? `<details class="disclosure"><summary>Configuration : ${plural(health.passing.filter((c) => !c.unset).length, "vérification réussie", "vérifications réussies")}${health.passing.some((c) => c.unset) ? ` · ${plural(health.passing.filter((c) => c.unset).length, "non configurée", "non configurées")}` : ""}</summary><div class="settings-block">${health.passing.map((c) => settingsRow(esc(c.label), esc(c.detail), "")).join("")}</div></details>` : ""}
      ${settingsGroup("Sources", sourceRows)}
      ${settingsGroup("Notifications", [
        settingsRow("Échecs sur 24 h", "Envois ntfy échoués.", `<span class="settings-value">${f.failed_sends}</span>`),
        settingsRow("En attente", "Notifications pas encore envoyées.", `<span class="settings-value">${f.pending}</span>`),
        settingsRow("Dernier envoi réussi", "Dernière notification envoyée.", `<span class="settings-value">${esc(when(f.last_sent_at))}</span>`),
      ].join(""))}
      ${settingsGroup("Serveur", [
        settingsRow("Disque des données", "Espace libre.", `<span class="settings-value">${esc(disk)}</span>`),
        settingsRow("Dernière sauvegarde", "Sauvegarde locale.", `<span class="settings-value">${esc(backup)}</span>`),
        settingsRow("Mise à jour automatique", "Dernier passage du service.", `<span class="settings-value">${update}</span>`),
        settingsRow("Version en service", "Version du programme qui tourne.", `<span class="settings-value">${esc(f.running_version)}</span>`),
        settingsRow("Version déployée", "Dernière version installée par la mise à jour automatique.", `<span class="settings-value">${esc(f.update?.version || "inconnue")}</span>`),
      ].join(""))}
      ${settingsGroup("Base", [
        settingsRow("Migrations", "Schéma appliqué sur la base.", `<span class="settings-value">${f.migrations_applied} sur ${f.migrations_expected}${f.migrations_latest ? ` · dernière ${String(f.migrations_latest).padStart(4, "0")}` : ""}</span>`),
        settingsRow("Taille", "Fichier de la base SQLite.", `<span class="settings-value">${esc(dbSize)}</span>`),
        settingsRow("Intégrité", "Vérification SQLite.", `<span class="settings-value">${f.integrity_ok ? "OK" : "Échec"}</span>`),
      ].join(""))}
      <details class="disclosure"><summary>Diagnostic technique</summary><p class="settings-source-detail">Le serveur lance une synchro au démarrage puis selon la fréquence configurée.</p><pre class="item-summary settings-dump">${esc(JSON.stringify(settings, null, 2))}</pre></details>`;
  }

  async function viewSettings(seq = state.refreshSeq) {
    const page = document.getElementById("pageView");
    showSkeleton(page, "Chargement des réglages");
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
        : [!notifyStatus?.ntfy_configured ? "ntfy non configuré" : notifyStatus.ntfy_enabled === false ? "ntfy en pause" : "ntfy actif"],
      sync: sourceErrors ? [plural(sourceErrors, "source en erreur", "sources en erreur"), true] : [plural(sources.length, "source")],
      agenda: ["Flux ICS, rangement"],
      appearance: ["Cet appareil"],
      about: [config.version ? `Version ${config.version}` : "Version"],
      account: [state.user?.username || ""],
      status: health.problems.length ? [`${plural(health.problems.length, "problème")} à régler`, true] : ["Tout va bien"],
    };
    const panes = {
      general: settingsGroup("", [
        settingsRow("Fuseau horaire", "Utilisé pour le résumé quotidien et les heures calmes. Se change dans <code>config.toml</code>.", `<span class="settings-value">${esc(config.timezone)}</span>`),
        settingsRow("Adresse du hub", "L’adresse utilisée dans les liens des notifications.", `<span class="settings-value">${esc(config.base_url || location.origin)}</span>`),
      ].join("")),
      notifications: settingsNotifications(notices || [], notifyStatus),
      sync: renderSourcesPanel(sources, syncSettings),
      agenda: settingsGroup("Abonnement au calendrier", `
          <div class="settings-row is-stacked"><div class="settings-copy"><label class="settings-label" for="calendarUrl">Lien du calendrier (ICS)</label><span class="settings-help" id="calendarHint">En lecture seule. Lien privé : il donne accès à ton agenda, ne le partage pas.</span></div>
            <div class="settings-control"><input id="calendarUrl" readonly value="${esc(config.calendar_url)}" aria-describedby="calendarHint"><button class="btn" type="button" onclick="HelvyxUI.copyCalendarUrl()">Copier le lien ICS</button></div></div>`)
        + settingsGroup("Agendas", settingsRow("Couleur des agendas", "Choisie source par source.", `<button class="btn" type="button" onclick="HelvyxUI.showSettingsSection('sync')">Voir les sources</button>`))
        + cleanupBlock(cleanup, typeof notifyStatus?.morning_hour === "number" ? notifyStatus.morning_hour : null),
      appearance: appearancePane(),
      about: aboutPane(config),
      account: settingsGroup("", [
        settingsRow("Utilisateur", "Le compte connecté sur cet appareil.", `<span class="settings-value">${esc(state.user?.username || "Compte Helvyx")}</span>`),
        settingsRow("Session", "Ferme la session sur cet appareil.", `<button class="btn" type="button" onclick="HelvyxUI.logout()">Se déconnecter</button>`),
      ].join("")),
      status: healthPane(health, settings),
    };
    setHealthDot(health);
    if (seq !== state.refreshSeq) return; // a newer refresh owns the page
    const shown = state.settingsSection || "general";
    // A save triggers a background re-render: carry the "Enregistré" lines over it.
    const saveLines = state.quietRefresh ? ["notifySaveStatus", "syncScheduleStatus", "cleanupSaveStatus", "appearanceSaveStatus"].map((id) => [id, document.getElementById(id)?.textContent]) : [];
    page.innerHTML = `<div class="settings-view">${pageHeader("Réglages", "Notifications, sources, rangement, apparence et compte.", versionPill())}
      <div class="settings-layout${state.settingsSection ? " is-open" : ""}">
        <nav class="settings-nav" aria-label="Sections des réglages">${SETTINGS_SECTIONS.map(([id, label]) => {
          const [summary, alert] = summaries[id];
          // On the phone the section list is the menu: no section is current until one is open.
          const current = id === shown && (Boolean(state.settingsSection) || window.matchMedia("(min-width: 801px)").matches);
          return `<button type="button" class="settings-nav-item${alert ? " is-alert" : ""}" data-settings-open="${id}" aria-current="${current}" onclick="HelvyxUI.showSettingsSection('${id}')"><span class="settings-nav-label">${label}</span><span class="settings-nav-summary">${esc(summary)}</span></button>`;
        }).join("")}</nav>
        <div class="settings-content">${SETTINGS_SECTIONS.map(([id, label]) => `
          <section class="settings-pane" data-section="${id}" aria-labelledby="settings-title-${id}" ${id === shown ? "" : "hidden"}>
            <button type="button" class="btn btn-quiet settings-back" onclick="HelvyxUI.showSettingsSection(null)">Réglages</button>
            <h2 class="settings-title" id="settings-title-${id}" tabindex="-1">${label}</h2>
            ${panes[id]}
          </section>`).join("")}</div>
      </div></div>`;
    saveLines.forEach(([id, text]) => { const line = document.getElementById(id); if (line && text) line.textContent = text; });
    bindNotifyForm();
    bindSyncSchedule();
    bindCleanup();
    bindAppearance();
  }

  const SYNC_INTERVALS = [[15, "15 min"], [30, "30 min"], [60, "1 h"], [120, "2 h"], [360, "6 h"], [720, "12 h"], [1440, "24 h"]];

  function syncSchedule(sync) {
    if (!sync || !sync.settings) return "";
    const { mode, interval_minutes: minutes, daily_time: daily } = sync.settings;
    const status = sync.status || {};
    const intervals = SYNC_INTERVALS.some(([value]) => value === Number(minutes)) ? SYNC_INTERVALS : [...SYNC_INTERVALS, [Number(minutes), `${minutes} min`]];
    return `<form class="settings-block" id="syncSchedule" novalidate>
      <h3 class="settings-block-title">Synchronisation automatique</h3>
      ${settingsRow("Rythme", "À intervalle régulier, ou une seule fois par jour.", `<div class="segmented" role="radiogroup" aria-label="Rythme">
        <label><input type="radio" name="mode" value="interval" ${mode !== "daily" ? "checked" : ""}><span>Régulière</span></label>
        <label><input type="radio" name="mode" value="daily" ${mode === "daily" ? "checked" : ""}><span>Une fois par jour</span></label>
      </div>`)}
      ${settingsRow("Toutes les", "Délai entre deux synchros.", `<select id="syncInterval" name="interval_minutes">${intervals.map(([value, label]) => `<option value="${value}" ${Number(minutes) === value ? "selected" : ""}>${label}</option>`).join("")}</select>`, { forId: "syncInterval", attrs: mode === "daily" ? "hidden" : "" })}
      ${settingsRow("À", "Heure de la synchro quotidienne.", `<input id="syncDaily" name="daily_time" type="time" value="${esc(daily || "06:00")}">`, { forId: "syncDaily", attrs: mode === "daily" ? "" : "hidden" })}
      <p class="sync-times">${status.running ? '<span class="tag is-pending">Synchronisation en cours</span>' : ""}<span>Dernière : <strong>${status.last_full_sync_at ? esc(formatDate(status.last_full_sync_at, { weekday: "short" })) : "jamais"}</strong></span><span>Prochaine : <strong>${status.next_sync_at ? esc(formatDate(status.next_sync_at, { weekday: "short" })) : "—"}</strong></span></p>
      <p class="form-error" id="syncScheduleError" role="alert"></p>
      <p class="save-status" id="syncScheduleStatus" role="status" aria-live="polite"></p>
    </form>`;
  }

  function bindSyncSchedule() {
    const form = document.getElementById("syncSchedule");
    if (!form) return;
    form.addEventListener("submit", (event) => event.preventDefault());
    form.addEventListener("change", async (event) => {
      const field = event.target;
      const body = field.name === "interval_minutes" ? { interval_minutes: Number(field.value) } : { [field.name]: field.value };
      if (field.name === "mode") {
        form.querySelector('[name="interval_minutes"]').closest(".settings-row").hidden = field.value === "daily";
        form.querySelector('[name="daily_time"]').closest(".settings-row").hidden = field.value !== "daily";
        if (field.value === "daily") body.daily_time = form.elements.daily_time.value || "06:00";
      }
      const status = document.getElementById("syncScheduleStatus");
      const error = document.getElementById("syncScheduleError");
      error.textContent = "";
      status.textContent = "Enregistrement…";
      try {
        const result = await api("/api/sync/settings", { method: "PUT", body: JSON.stringify(body) });
        const next = result?.status?.next_sync_at;
        document.getElementById("syncScheduleStatus").textContent = next ? `Enregistré. Prochaine synchro : ${formatDate(next, { weekday: "short" })}.` : "Enregistré.";
      } catch (failure) {
        document.getElementById("syncScheduleStatus").textContent = "";
        document.getElementById("syncScheduleError").textContent = failure.message;
      }
    });
  }

  function renderSourcesPanel(sources, sync = null) {
    state.sources = sources;
    return `${syncSchedule(sync)}
    <div class="settings-block" id="sourcesPanel">
      <h3 class="settings-block-title">Sources de données</h3>
      <p class="settings-intro">Calendriers ICS (Moodle, Outlook) et dossiers du serveur. Les liens secrets ne sont jamais réaffichés.</p>
      <div class="activity-list">${sources.map(sourceRow).join("") || sourcesEmptyState()}</div>
      <div class="settings-actions">
        <button class="btn" type="button" onclick="HelvyxUI.openSourceDialog()">${icons.add}<span>Ajouter une source</span></button>
        ${sources.length ? `<button class="btn" type="button" onclick="HelvyxUI.syncAll(this)">${icons.sync}<span>Synchroniser toutes les sources</span></button>` : ""}
      </div>
    </div>`;
  }

  function copyCalendarUrl() {
    const input = document.getElementById("calendarUrl");
    if (!input) return;
    input.select();
    navigator.clipboard?.writeText(input.value)
      .then(() => toast("Lien du calendrier copié."))
      .catch(() => toast("Sélectionne le lien puis copie-le."));
  }

  function copyNtfyUrl() {
    const target = [...document.querySelectorAll("#pageView .settings-source-detail")]
      .find((node) => node.textContent.includes("ntfy"));
    if (!target) return;
    navigator.clipboard?.writeText(target.textContent)
      .then(() => toast("URL copiée."))
      .catch(() => toast("Sélectionne le texte puis copie-le."));
  }

  async function autoSetupNtfy(button) {
    const old = button.textContent;
    button.disabled = true;
    button.textContent = "Enregistrement…";
    try {
      const result = await api("/api/config/ntfy", { method: "POST", body: JSON.stringify({}) });
      toast(`Sujet ntfy enregistré. Abonne-toi à ${result.url}.`);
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
    button.textContent = "Synchro…";
    try {
      const result = await api(`/api/sources/${id}/sync`, { method: "POST" });
      toast(sourceSyncText(result.source?.name || "Source", result.sync));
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
    const old = button?.innerHTML;
    const mobile = document.getElementById("mobileSyncBtn");
    mobile?.classList.add("is-syncing");
    if (button) {
      button.disabled = true;
      if (button !== mobile) button.textContent = "Synchronisation…"; // the phone button keeps its icon, which spins
    } else {
      toast("Synchronisation lancée…");
    }
    try {
      const result = await api("/api/sync", { method: "POST" });
      if (!result.sources) {
        toast("Aucune source active à synchroniser.");
      } else if (result.status === "running") {
        toast("Synchronisation en cours. Helvyx actualisera les données à la fin.");
      } else {
        const t = result.totals || {};
        toast(`${result.sources} source${result.sources === 1 ? "" : "s"} : ${t.new || 0} nouveau${t.new === 1 ? "" : "x"}, ${t.updated || 0} mis à jour${t.errors ? `, ${t.errors} en erreur` : ""}.`);
      }
      await refresh({ quiet: true });
    } catch (failure) {
      if (failure.status === 409) toast("Une synchronisation tourne déjà. Helvyx actualisera les données à la fin.");
      else toast(`La synchronisation a échoué : ${failure.message}`);
    } finally {
      mobile?.classList.remove("is-syncing");
      if (button) {
        button.disabled = false;
        button.innerHTML = old;
      }
    }
  }


  // Status of the reminder channels. Prefers the dedicated endpoint, falls back to /api/config.
  async function loadNotifyStatus() {
    const full = await optionalApi("/api/notifications/settings");
    if (full && typeof full === "object" && full.status) {
      const settings = full.settings || {};
      return {
        ...settings,
        ...full.status,
        in_quiet_hours: Boolean(full.status.quiet_now),
        lead_days: Array.isArray(settings.lead_days) ? settings.lead_days.join(",") : settings.lead_days,
        lead_days_list: Array.isArray(settings.lead_days) ? settings.lead_days : null,
        editable: true,
      };
    }
    const config = await optionalApi("/api/config");
    return config ? { ntfy_configured: Boolean(config.ntfy_configured), partial: true } : null;
  }

  const NOTICE_STATUS = {
    sent: ["Envoyée", "is-good", "check"],
    delivered: ["Envoyée", "is-good", "check"],
    pending: ["Programmée", "is-pending", "clock"],
    sending: ["Envoi en cours", "is-pending", "clock"],
    scheduled: ["Programmée", "is-pending", "clock"],
    failed: ["Échec", "is-error", "alert"],
    error: ["Échec", "is-error", "alert"],
    skipped: ["Ignorée", "", "bellOff"],
    quiet: ["Heures calmes", "", "moon"],
    cancelled: ["Annulée", "", "bellOff"],
  };

  function noticeRow(notice, { compact = false } = {}) {
    const [label, tone, icon] = NOTICE_STATUS[notice.status] || [notice.status || "Inconnue", "", "bell"];
    const when = notice.sent_at || notice.scheduled_at || notice.created_at;
    const stateClass = notice.status === "skipped" || notice.status === "cancelled" ? "is-muted"
      : tone === "is-good" ? "is-sent" : tone === "is-error" ? "is-failed" : tone === "is-pending" ? "is-pending" : "";
    const channel = { ntfy: "ntfy", desktop: "Bureau" }[notice.channel] || notice.channel || "";
    const kind = { reminder: "Rappel", overdue: "Échéance dépassée", digest: "Résumé du jour", test: "Test" }[notice.kind] || "";
    const urgency = Number(notice.priority) >= 5 ? '<span class="tag is-error">Urgent</span>'
      : Number(notice.priority) === 4 ? '<span class="tag is-pending">Bientôt</span>' : "";
    const open = notice.task_id ? `<button class="btn btn-small btn-quiet" type="button" aria-label="Voir la tâche : ${esc(notice.title)}" onclick="HelvyxUI.openTask(${Number(notice.task_id)})">Voir la tâche</button>` : "";
    return `<div class="notice-row ${stateClass}">
      ${icons[icon]}
      <div class="notice-copy">
        <div class="notice-title">${esc(notice.title)}</div>
        ${notice.body ? `<div class="notice-body">${esc(String(notice.body).slice(0, 160))}</div>` : ""}
        ${notice.error && tone === "is-error" ? `<div class="settings-error">${esc(String(notice.error).slice(0, 200))}</div>` : ""}
        <div class="item-meta"><span class="tag ${tone}">${esc(label)}</span>${urgency}${!compact && kind ? `<span class="tag">${esc(kind)}</span>` : ""}${!compact && channel ? `<span class="tag">${esc(channel)}</span>` : ""}</div>
      </div>
      <div class="notice-side">
        ${when ? `<time class="notice-when" datetime="${esc(when)}">${formatDate(when)}</time>` : ""}
        ${open}
      </div>
    </div>`;
  }

  function notifyStatusBlock(status) {
    if (!status) {
      return `<div class="notify-status"><span class="source-dot is-off" aria-hidden="true"></span><span class="notify-status-copy"><strong>État inconnu</strong><span>Le serveur ne donne pas l’état des rappels.</span></span></div>`;
    }
    const configured = Boolean(status.ntfy_configured);
    const enabled = configured && status.ntfy_enabled !== false;
    const quiet = status.quiet_start && status.quiet_end ? `Heures calmes ${esc(status.quiet_start)}–${esc(status.quiet_end)}` : "";
    const inQuiet = status.in_quiet_hours ? " · en cours" : "";
    const title = !configured ? "ntfy non configuré" : enabled ? "ntfy actif" : "ntfy en pause";
    const detail = !configured
      ? "Lance <code>helvyx connect</code> sur le serveur pour relier ton téléphone."
      : [quiet ? quiet + inQuiet : "", status.lead_days ? `Rappels ${esc(String(status.lead_days).replaceAll(",", "/"))} j avant` : ""].filter(Boolean).join(" · ") || "Les rappels partent vers ton téléphone.";
    return `<div class="notify-status">
      <span class="source-dot ${!configured ? "is-off" : enabled ? (status.in_quiet_hours ? "is-warn" : "") : "is-warn"}" aria-hidden="true"></span>
      <span class="notify-status-copy"><strong>${title}</strong><span>${detail}</span></span>
    </div>`;
  }

  // Today panel. Réglages has its own layout (settingsNotifications).
  function notificationsPanel(notices, status, { limit = 5, compact = false, exclude = new Set() } = {}) {
    // Skipped reminders (superseded by "Reporter d'un jour") are noise on Today; Réglages shows them muted.
    // On Today, reminders about tasks already listed in "À décider" would repeat them.
    const shown = notices.filter((notice) =>
      notice.status !== "skipped" && notice.status !== "failed" && notice.kind !== "test" && !exclude.has(Number(notice.task_id)));
    const failed = notices.filter((notice) => notice.status === "failed").length;
    const pending = typeof status?.pending === "number"
      ? status.pending
      : notices.filter((notice) => notice.status === "pending" || notice.status === "scheduled").length;
    const list = shown.slice(0, limit).map((notice) => noticeRow(notice, { compact })).join("") || noticesEmptyState();
    return `<section class="panel" aria-labelledby="notifyHeading">
      <header class="panel-header"><div><h2 class="panel-title" id="notifyHeading">${icons.bell}Rappels</h2><p class="panel-description">${pending ? `${pending} rappel${pending === 1 ? "" : "s"} programmé${pending === 1 ? "" : "s"}` : "Derniers rappels envoyés."}</p></div>${compact ? `<button class="btn btn-small btn-quiet" type="button" onclick="HelvyxUI.openSettings('notifications')">Réglages</button>` : ""}</header>
      ${notifyStatusBlock(status)}
      ${failed ? `<div class="notice-alert"><span class="source-dot is-error" aria-hidden="true"></span><span>${plural(failed, "envoi en échec", "envois en échec")}</span><button class="btn btn-small btn-quiet" type="button" onclick="HelvyxUI.openSettings('notifications')">Voir dans Réglages</button></div>` : ""}<div class="list">${list}</div>
    </section>`;
  }

  function noticesEmptyState() {
    return `<div class="empty-state"><strong>Aucun rappel pour l’instant.</strong><p>Helvyx t’avertit 7, 3 et 1 jour avant une échéance, hors heures calmes.</p></div>`;
  }

  function notifySwitch(key, label, help, checked) {
    return settingsRow(label, help, `<label class="switch"><input type="checkbox" role="switch" ${checked ? "checked" : ""} onchange="HelvyxUI.toggleNotify(this,'${key}')"><span class="visually-hidden">${label}</span></label>`);
  }

  function settingsNotifications(notices, status) {
    const configured = Boolean(status?.ntfy_configured);
    const channels = [
      configured && typeof status.ntfy_enabled === "boolean" ? notifySwitch("ntfy_enabled", "Rappels ntfy", "Les rappels partent vers ton téléphone.", status.ntfy_enabled) : "",
      typeof status?.desktop === "boolean" ? notifySwitch("desktop", "Notifications du bureau", "Sur la machine qui héberge Helvyx.", status.desktop) : "",
      settingsRow("Notification test", "Vérifie que les rappels arrivent.", `<button class="btn" type="button" onclick="HelvyxUI.testNotify(this)">${icons.bell}<span>Envoyer une notification test</span></button>`),
    ].join("");
    const recent = notices.slice(0, 3).map((notice) => noticeRow(notice)).join("") || noticesEmptyState();
    const older = notices.slice(3);
    return `<p class="settings-intro">Chaque réglage s’enregistre dès que tu le modifies. Rien n’est supprimé si un envoi échoue.</p>
      ${notifyStatusBlock(status)}
      ${settingsGroup("Envoi", channels)}
      ${status?.editable ? notifyForm(status) : ""}
      ${settingsGroup("Derniers rappels", `<div class="list">${recent}</div>${older.length ? `<details class="disclosure"><summary>Voir ${plural(older.length, "rappel précédent", "rappels précédents")}</summary><div class="list">${older.map((notice) => noticeRow(notice)).join("")}</div></details>` : ""}`)}`;
  }

  // Reminder settings (Réglages only). Every field saves when it changes.
  function notifyForm(status) {
    const timeValue = (value) => (/^\d{2}:\d{2}$/.test(String(value || "")) ? esc(value) : "");
    const days = (status.lead_days_list || []).join(", ");
    const time = (id, name, value, extra = "") => `<input id="${id}" name="${name}" type="time" value="${timeValue(value)}" ${extra}>`;
    return `<form class="settings-block" id="notifyForm" novalidate>
      <h3 class="settings-block-title">Rappels</h3>
      ${typeof status.digest_enabled === "boolean" ? notifySwitch("digest_enabled", "Résumé quotidien", "Une notification qui regroupe la journée.", status.digest_enabled) : ""}
      ${settingsRow("Heure du résumé", "Quand le résumé quotidien est envoyé.", time("digestTime", "digest_time", status.digest_time, status.digest_enabled === false ? "disabled" : ""), { forId: "digestTime" })}
      ${settingsRow("Jours de rappel avant l’échéance", "De 0 à 60, séparés par des virgules (10 au maximum).", `<input id="leadDays" name="lead_days" inputmode="numeric" autocomplete="off" value="${esc(days)}" placeholder="7, 3, 1" aria-describedby="leadDaysHint">`, { forId: "leadDays", helpId: "leadDaysHint" })}
      ${settingsRow("Heures calmes : début", "Laisse les deux heures vides pour les désactiver.", time("quietStart", "quiet_start", status.quiet_start, 'aria-describedby="quietHint"'), { forId: "quietStart", helpId: "quietHint" })}
      ${settingsRow("Heures calmes : fin", "Aucune notification entre le début et la fin.", time("quietEnd", "quiet_end", status.quiet_end, 'aria-describedby="quietHint"'), { forId: "quietEnd" })}
      ${typeof status.ntfy_actions === "boolean" ? notifySwitch("ntfy_actions", "Boutons dans la notification", "Terminer ou reporter sans ouvrir Helvyx.", status.ntfy_actions) : ""}
      <div class="form-error" id="notifyFormError" role="alert"></div>
      <p class="save-status" id="notifySaveStatus" role="status" aria-live="polite"></p>
    </form>`;
  }

  function bindNotifyForm() {
    const form = document.getElementById("notifyForm");
    if (!form) return;
    // Unsaved edits pause background refreshes (see userIsEditing).
    form.addEventListener("input", (event) => { if (event.target.matches(TEXT_FIELDS)) form.dataset.dirty = "1"; });
    let saving = Promise.resolve();
    let pending = 0;
    // Looked up when needed: a background re-render may have replaced the form.
    const status = { set textContent(text) { const node = document.getElementById("notifySaveStatus"); if (node) node.textContent = text; } };
    const error = { set textContent(text) { const node = document.getElementById("notifyFormError"); if (node) node.textContent = text; } };
    // Validates the whole form and saves it; called on every committed change.
    const save = () => {
      const values = new FormData(form);
      error.textContent = "";
      const rawDays = String(values.get("lead_days") || "").trim();
      const parts = rawDays ? rawDays.split(/[\s,;/]+/).filter(Boolean) : [];
      if (parts.some((part) => !/^\d+$/.test(part))) {
        error.textContent = "Jours de rappel : écris des nombres entiers séparés par des virgules, par exemple 7, 3, 1.";
        return;
      }
      if (parts.length > 10 || parts.some((part) => Number(part) > 60)) {
        error.textContent = "Jours de rappel : 10 valeurs au maximum, chacune entre 0 et 60.";
        return;
      }
      const quietStart = String(values.get("quiet_start") || "");
      const quietEnd = String(values.get("quiet_end") || "");
      if (Boolean(quietStart) !== Boolean(quietEnd)) {
        // Wait for the second time instead of saving half a range.
        status.textContent = "Heures calmes : remplis aussi " + (quietStart ? "la fin." : "le début.");
        return;
      }
      const body = { lead_days: parts.map(Number), quiet_start: quietStart, quiet_end: quietEnd };
      if (!form.elements.digest_time.disabled && values.get("digest_time")) body.digest_time = String(values.get("digest_time"));
      status.textContent = "Enregistrement…";
      pending += 1;
      saving = saving.then(async () => {
        try {
          await api("/api/notifications/settings", { method: "PUT", body: JSON.stringify(body) });
          if (pending === 1) {
            delete form.dataset.dirty;
            status.textContent = "Enregistré.";
          }
        } catch (failure) {
          status.textContent = "";
          error.textContent = failure.message;
        } finally {
          pending -= 1;
        }
      });
    };
    form.addEventListener("change", (event) => {
      if (event.target.matches(TEXT_FIELDS)) save();
    });
    form.addEventListener("submit", (event) => {
      event.preventDefault();
      save();
    });
  }

  // Every "Voir" opens the task the same way: Tâches, on the filter that contains it, row highlighted.
  function openTask(id) {
    state.focusTask = Number(id);
    state.taskQuery = "";
    navigate("tasks");
  }

  function filterForTask(task) {
    if (isOverdue(task)) return "review";
    if (task.status === "done" || task.status === "dismissed") return task.status;
    return "active";
  }

  function highlightRow(row) {
    row.classList.add("is-focused");
    const reduce = window.matchMedia("(prefers-reduced-motion: reduce)").matches;
    row.scrollIntoView({ block: "center", behavior: reduce ? "auto" : "smooth" });
    row.querySelector("button")?.focus({ preventScroll: true });
    setTimeout(() => row.classList.remove("is-focused"), 4000);
  }

  async function toggleNotify(input, key) {
    const wanted = input.checked;
    input.disabled = true;
    try {
      await api("/api/notifications/settings", { method: "PUT", body: JSON.stringify({ [key]: wanted }) });
      const label = { desktop: "Notifications du bureau", digest_enabled: "Résumé quotidien", ntfy_actions: "Boutons dans la notification" }[key] || "Rappels ntfy";
      toast(`${label} ${wanted ? "activés" : "en pause"}.`);
      input.disabled = false;
      await refresh({ quiet: true });
    } catch (failure) {
      input.checked = !wanted;
      input.disabled = false;
      const inline = document.getElementById("notifyFormError");
      if (inline) inline.textContent = failure.message;
      toast(`Le réglage n’a pas pu être changé : ${failure.message}`);
    }
  }

  async function testNotify(button) {
    const old = button.innerHTML;
    button.disabled = true;
    button.textContent = "Envoi…";
    try {
      await api("/api/notifications/test", { method: "POST" });
      toast("Notification test envoyée.");
      if (state.view === "settings") setTimeout(() => refresh({ quiet: true }), 800);
    } catch (failure) {
      toast(failure.message);
    } finally {
      button.disabled = false;
      button.innerHTML = old;
    }
  }

  async function openMoreMenu() {
    const dialog = document.getElementById("moreDialog");
    dialog.innerHTML = `<header class="dialog-head"><div><h2>Autres espaces</h2><p>Documents, notes, statistiques et réglages.</p></div><button class="btn btn-icon btn-quiet" type="button" aria-label="Fermer" onclick="document.getElementById('moreDialog').close()">${icons.close}<span>Fermer</span></button></header>
      ${navButton("documents", "Documents", "documents")}
      ${navButton("notes", "Notes", "notes")}
      ${navButton("stats", "Statistiques", "stats")}
      ${navButton("trash", "Corbeille", "trash")}
      ${navButton("settings", "Réglages", "settings")}
      <button class="nav-link" type="button" data-shutdown>${icons.check}<span>Clore la journée</span></button>
      <div class="more-foot"><button class="logout-button" type="button" onclick="HelvyxUI.logout()">Se déconnecter</button>${versionPill()}</div>`;
    dialog.querySelector("[data-shutdown]").addEventListener("click", () => { dialog.close(); openShutdown(); });
    dialog.querySelectorAll("[data-view]").forEach((button) => {
      button.addEventListener("click", () => {
        dialog.close();
        navigate(button.dataset.view);
      });
    });
    dialog.showModal();
  }

  async function logout() {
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
        <div class="offline-mark" aria-hidden="true">${icons.helvyx}</div>
        <h1>Connexion interrompue</h1>
        <p>Le serveur Helvyx n’est plus joignable. Tes données restent sur l’hôte et ne sont pas remplacées par des copies périmées.</p>
        <p class="offline-note">Vérifie Tailscale sur ton téléphone et que le serveur est allumé.</p>
        <button class="btn btn-primary" type="button" onclick="HelvyxUI.retryConnection(this)">Réessayer</button>
      </section>`;
      return;
    }
    page.innerHTML = `<div class="error-state" role="alert"><strong>Cette page n’a pas pu se charger.</strong><p>${esc(failure.message)}</p><button class="btn" type="button" onclick="HelvyxUI.refresh()">Réessayer</button></div>`;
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
    if (!row) return openTask(id);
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

  // ---------- Sources (Réglages + Today empty state) ----------
  // Self-contained block: the API never returns ICS URLs, only `location`
  // (host hint for feeds, folder path for local sources).

  // A sync error in plain French (what, then what to do), the raw text collapsed as « Détail technique » (#28).
  function friendlyError(info, fallback, cls = "settings-error") {
    if (!info) return fallback ? `<span class="${cls}">${esc(fallback)}</span>` : "";
    return `<span class="${cls} friendly-error"><strong>${esc(info.message)}</strong> ${esc(info.action)}${info.detail ? `<details class="error-detail"><summary>Détail technique</summary><code>${esc(info.detail)}</code></details>` : ""}</span>`;
  }

  function sourceSyncText(name, sync) {
    if (!sync) return `${name} : synchronisation lancée.`;
    if (sync.status === "running") return `${name} : synchronisation en cours, Helvyx actualisera à la fin.`;
    if (sync.status === "queued") return `${name} : enregistrée, elle sera lue à la prochaine synchronisation.`;
    if (sync.status === "error") return `${name} : ${sync.error_info ? `${sync.error_info.message} ${sync.error_info.action}` : `échec — ${sync.error || "erreur inconnue"}`}`;
    const parts = [];
    if (sync.new) parts.push(`${sync.new} nouveau${sync.new === 1 ? "" : "x"}`);
    if (sync.updated) parts.push(`${sync.updated} mis à jour`);
    if (!parts.length) parts.push("rien de nouveau");
    return `${name} : ${parts.join(", ")}.`;
  }

  function sourceRow(source) {
    const counts = source.kind === "ics"
      ? `${Number(source.events || 0)} événement${source.events === 1 ? "" : "s"}`
      : `${Number(source.items || 0)} fichier${source.items === 1 ? "" : "s"}`;
    const synced = `${source.last_sync_at ? `synchronisé ${formatDate(source.last_sync_at)}` : "pas encore synchronisé"}${source.enabled && source.next_sync_at ? ` · prochaine ${formatDate(source.next_sync_at)}` : ""}`;
    const dot = !source.enabled ? "is-off" : source.last_status === "error" ? "is-error" : source.unreadable_note ? "is-warn" : "";
    return `<div class="settings-source source-admin-row${source.enabled ? "" : " is-disabled"}" data-source-id="${Number(source.id)}">
      <span class="source-dot ${dot}" aria-hidden="true"></span>
      <span class="settings-source-copy">
        <span class="settings-source-name"><span class="visually-hidden">${dot === "is-error" ? "Erreur" : dot === "is-warn" ? "Avertissement" : dot === "is-off" ? "Désactivée" : "OK"} : </span>${esc(source.name)}</span>
        <span class="settings-source-detail" title="${esc(source.location || "")}">${esc(source.kind_label || source.kind)} · ${esc(String(source.location || "").split("/").filter(Boolean).pop() || source.location || "")}${source.category ? ` · ${esc(source.category)}` : ""}</span>
        <span class="settings-source-detail">${counts} · ${synced}${source.enabled ? "" : " · désactivée"}</span>
        ${source.last_error ? friendlyError(source.last_error_info, source.last_error) : ""}
        ${source.unreadable_note ? `<span class="settings-error is-warn">${esc(source.unreadable_note)}</span>` : ""}
        ${calendarColorPicker(source)}
      </span>
      <span class="source-admin-actions">
        <label class="switch" title="Inclure dans la synchro automatique"><input type="checkbox" role="switch" ${source.enabled ? "checked" : ""} onchange="HelvyxUI.toggleSource(${Number(source.id)}, this)"><span>Active</span></label>
        <button class="btn btn-small" type="button" onclick="HelvyxUI.syncOne(${Number(source.id)},this)">Synchroniser</button>
        <button class="btn btn-small btn-quiet source-remove" type="button" onclick="HelvyxUI.removeSource(${Number(source.id)})">Retirer</button>
      </span>
    </div>`;
  }

  // Colour of one calendar: a palette swatch, or "Auto" for the automatic hue.
  const CALENDAR_LABELS = { 185: "turquoise", 22: "orange", 42: "ambre", 285: "violet", 205: "bleu", 150: "vert" };
  function calendarColorPicker(source) {
    const id = Number(source.id);
    const current = nearestCalendarHue(source.color);
    const swatch = (hue, label, text) => `<button type="button" class="calendar-swatch${hue == null ? " is-auto" : ""}" data-color="${hue ?? "auto"}" style="--hue:${hue ?? CALENDAR_HUES[0]}" aria-pressed="${current === hue}" aria-label="${label}" title="${label}" onclick="HelvyxUI.setSourceColor(${id}, ${hue ?? "null"}, this)">${text}</button>`;
    return `<span class="calendar-colors" role="group" aria-label="Couleur de l’agenda ${esc(source.name)}">${swatch(null, "Automatique", "Auto")}${CALENDAR_HUES.map((hue) => swatch(hue, `Couleur ${CALENDAR_LABELS[hue]}`, "")).join("")}</span>`;
  }

  async function setSourceColor(id, hue, button) {
    if (button) button.disabled = true;
    try {
      await api(`/api/sources/${id}`, { method: "PATCH", body: JSON.stringify({ color: hue }) });
      await refresh({ quiet: true });
      document.querySelector(`[data-source-id="${id}"] .calendar-swatch[data-color="${hue ?? "auto"}"]`)?.focus();
    } catch (failure) {
      if (button) button.disabled = false;
      toast(failure.message);
    }
  }

  function sourcesEmptyState() {
    return `<div class="empty-state sources-empty"><strong>Aucune source : ajoute ton agenda Moodle ou Outlook.</strong>
      <p>Helvyx lira tes échéances et événements, puis te les rappellera.</p>
      <button class="btn btn-small empty-action" type="button" onclick="HelvyxUI.openSourceDialog()">${icons.add}<span>Ajouter une source</span></button></div>`;
  }

  async function openSourceDialog() {
    document.getElementById("sourceDialog")?.remove();
    const dialog = document.createElement("dialog");
    dialog.id = "sourceDialog";
    dialog.className = "source-dialog";
    dialog.setAttribute("aria-labelledby", "sourceDialogTitle");
    let folders = { configured: false, folders: [] };
    let categories = [];
    try {
      [folders, categories] = await Promise.all([
        optionalApi("/api/sources/folders").then((value) => value || folders),
        state.categories ? Promise.resolve(state.categories) : api("/api/categories"),
      ]);
      state.categories = categories;
    } catch (failure) {
      toast(failure.message);
    }
    const folderOptions = (folders.folders || []).map((folder) =>
      `<option value="${esc(folder.path)}">${esc(folder.label)}</option>`).join("");
    dialog.innerHTML = `<form class="task-form source-form" id="sourceForm" novalidate>
      <header class="task-form-head"><div><h2 id="sourceDialogTitle">Ajouter une source</h2><p>Helvyx la synchronise tout de suite, puis automatiquement.</p></div>
        <button class="btn btn-icon btn-quiet" type="button" aria-label="Fermer" data-close>${icons.close}<span>Fermer</span></button></header>
      <fieldset class="source-kind" aria-label="Type de source">
        <label><input type="radio" name="kind" value="ics" checked><span><strong>Calendrier ICS</strong><small>Moodle, Outlook, Google…</small></span></label>
        <label><input type="radio" name="kind" value="local"><span><strong>Dossier</strong><small>Notes, PDF du serveur</small></span></label>
      </fieldset>
      <div class="form-grid">
        <label class="form-field">Nom<input name="name" maxlength="80" required placeholder="Ex. Moodle école" autocomplete="off"></label>
        <label class="form-field">Catégorie (facultative)<input name="category" maxlength="40" list="sourceCategories" placeholder="Ex. École" autocomplete="off"></label>
      </div>
      <datalist id="sourceCategories">${(categories || []).map((category) => `<option value="${esc(category.name)}">`).join("")}</datalist>
      <div class="source-kind-ics">
        <label class="form-field">Adresse du calendrier
          <span class="secret-input"><input name="url" type="password" inputmode="url" autocomplete="off" spellcheck="false" placeholder="https://… ou webcal://…">
          <button class="btn btn-small btn-quiet" type="button" data-reveal aria-pressed="false">Afficher</button></span>
        </label>
        <details class="source-help disclosure"><summary>Où trouver ce lien ?</summary>
          <p><strong>Moodle</strong> : Calendrier → « Exporter le calendrier » → choisis les événements et la période → « Obtenir l'URL du calendrier », puis copie le lien.</p>
          <p><strong>Outlook</strong> : Paramètres → Calendrier → Calendriers partagés → « Publier un calendrier » → copie le lien <em>ICS</em>.</p>
          <p>Ce lien est secret (il contient une clé d'accès) : Helvyx le garde sur le serveur et n'affiche ensuite que le nom du site.</p>
        </details>
      </div>
      <div class="source-kind-local" hidden>
        ${folders.configured && folderOptions
          ? `<label class="form-field">Dossier<select name="path">${folderOptions}</select></label>`
          : `<p class="settings-source-detail">Aucun dossier autorisé sur le serveur. Ajoute <code>[sources] local_roots = ["/chemin"]</code> dans <code>config.toml</code>, puis redémarre Helvyx.</p>`}
      </div>
      <p class="form-error" role="alert" hidden></p>
      <div class="form-actions"><button class="btn" type="button" data-close>Annuler</button><button class="btn btn-primary" type="submit">${icons.check}<span>Ajouter et synchroniser</span></button></div>
    </form>`;
    document.body.appendChild(dialog);
    const form = dialog.querySelector("form");
    const errorBox = form.querySelector(".form-error");
    const showError = (message) => {
      errorBox.textContent = message;
      errorBox.hidden = !message;
    };
    const syncKind = () => {
      const kind = form.querySelector('[name="kind"]:checked').value;
      form.querySelector(".source-kind-ics").hidden = kind !== "ics";
      form.querySelector(".source-kind-local").hidden = kind !== "local";
      showError("");
    };
    form.querySelectorAll('[name="kind"]').forEach((input) => input.addEventListener("change", syncKind));
    // Background refresh() must not re-render under an unsent form.
    form.addEventListener("input", () => { form.dataset.dirty = "1"; });
    form.querySelector("[data-reveal]").addEventListener("click", (event) => {
      const input = form.querySelector('[name="url"]');
      const reveal = input.type === "password";
      input.type = reveal ? "text" : "password";
      event.currentTarget.textContent = reveal ? "Masquer" : "Afficher";
      event.currentTarget.setAttribute("aria-pressed", String(reveal));
    });
    dialog.querySelectorAll("[data-close]").forEach((button) => button.addEventListener("click", () => dialog.close()));
    dialog.addEventListener("click", (event) => { if (event.target === dialog) dialog.close(); });
    removeDialogOnClose(dialog);
    form.addEventListener("submit", async (event) => {
      event.preventDefault();
      const values = new FormData(form);
      const kind = values.get("kind");
      const body = {
        kind,
        name: String(values.get("name") || "").trim(),
        category: String(values.get("category") || "").trim() || null,
      };
      if (!body.name) return showError("Donne un nom à la source.");
      if (kind === "ics") {
        body.url = String(values.get("url") || "").trim();
        if (!/^(https|webcal):\/\//i.test(body.url)) return showError("L'adresse doit commencer par https:// ou webcal://.");
      } else {
        body.path = String(values.get("path") || "");
        if (!body.path) return showError("Aucun dossier disponible : configure local_roots sur le serveur.");
      }
      const submit = form.querySelector('[type="submit"]');
      submit.disabled = true;
      submit.textContent = "Ajout et première synchro…";
      showError("");
      try {
        const result = await api("/api/sources", { method: "POST", body: JSON.stringify(body) });
        delete form.dataset.dirty;
        dialog.close();
        toast(sourceSyncText(result.source?.name || body.name, result.sync));
        await refresh({ quiet: true });
      } catch (failure) {
        showError(failure.message);
        submit.disabled = false;
        submit.innerHTML = `${icons.check}<span>Ajouter et synchroniser</span>`;
      }
    });
    dialog.showModal();
    form.querySelector('[name="name"]').focus();
  }

  function confirmDialog({ title, message, confirmLabel }) {
    return new Promise((resolve) => {
      const dialog = document.createElement("dialog");
      dialog.className = "confirm-dialog";
      dialog.setAttribute("aria-labelledby", "confirmTitle");
      dialog.innerHTML = `<form method="dialog" class="task-form">
        <header class="task-form-head"><div><h2 id="confirmTitle">${esc(title)}</h2><p>${esc(message)}</p></div></header>
        <div class="form-actions"><button class="btn" value="cancel" autofocus>Annuler</button><button class="btn btn-danger" value="ok">${esc(confirmLabel)}</button></div>
      </form>`;
      document.body.appendChild(dialog);
      removeDialogOnClose(dialog);
      dialog.addEventListener("close", () => resolve(dialog.returnValue === "ok"), { once: true });
      dialog.showModal();
    });
  }

  async function removeSource(id) {
    const source = (state.sources || []).find((entry) => entry.id === id);
    const name = source?.name || `#${id}`;
    const count = Number(source?.items || 0);
    const ok = await confirmDialog({
      title: `Retirer « ${name} » ?`,
      message: `Ses ${count} élément${count === 1 ? "" : "s"} importé${count === 1 ? "" : "s"} (événements, fichiers et tâches liées) seront supprimés de Helvyx. La source d'origine n'est pas touchée.`,
      confirmLabel: "Retirer la source",
    });
    if (!ok) return;
    try {
      const result = await api(`/api/sources/${id}`, { method: "DELETE" });
      toast(`${result.name || name} retirée.`);
      await refresh({ quiet: true });
    } catch (failure) {
      toast(failure.message);
    }
  }

  async function toggleSource(id, input) {
    input.disabled = true;
    try {
      const source = await api(`/api/sources/${id}`, { method: "PATCH", body: JSON.stringify({ enabled: input.checked }) });
      toast(source.enabled ? `${source.name} réactivée.` : `${source.name} ne sera plus synchronisée.`);
      await refresh({ quiet: true });
    } catch (failure) {
      input.checked = !input.checked;
      toast(failure.message);
    } finally {
      input.disabled = false;
    }
  }

  // ---------- Command palette (Ctrl+K, "/") and shortcuts ----------
  const PALETTE_VIEWS = [
    ["today", "Aujourd’hui", "today"], ["tasks", "Tâches", "tasks"], ["calendar", "Agenda", "calendar"],
    ["inbox", "Boîte de réception", "inbox"], ["documents", "Documents", "documents"], ["notes", "Notes", "notes"], ["stats", "Statistiques", "stats"], ["trash", "Corbeille", "trash"], ["settings", "Réglages", "settings"],
  ];

  function typingTarget(target) {
    return target && (target.isContentEditable || target.matches?.("input, textarea, select"));
  }

  const PALETTE_RECENT_KEY = "helvyx-palette-recent";
  const GO_KEYS = { j: "today", t: "tasks", a: "calendar", b: "inbox", d: "documents", n: "notes", s: "stats", c: "trash", r: "settings" };
  const GO_LABELS = [["j", "Aujourd’hui"], ["t", "Tâches"], ["a", "Agenda"], ["b", "Boîte de réception"], ["d", "Documents"], ["n", "Notes"], ["s", "Statistiques"], ["c", "Corbeille"], ["r", "Réglages"]];
  let chordDeadline = 0; // "g" was pressed: the next key picks a page within 1.5 s

  // Recents: the last five views or tasks opened from the palette, kept on this device.
  const recordKey = (record) => (record.kind === "view" ? `view:${record.view}` : `task:${record.id}`);
  function readRecent() {
    try { return JSON.parse(localStorage.getItem(PALETTE_RECENT_KEY) || "[]").slice(0, 5); } catch { return []; }
  }
  function rememberRecent(record) {
    const next = [record, ...readRecent().filter((item) => recordKey(item) !== recordKey(record))].slice(0, 5);
    try { localStorage.setItem(PALETTE_RECENT_KEY, JSON.stringify(next)); } catch { /* private mode: recents are optional */ }
  }
  const recordAction = (record) => (record.kind === "view" ? () => navigate(record.view) : () => openTaskDetail(record.id));

  async function openPalette() {
    const previous = document.getElementById("palette");
    if (previous?.open) return;
    previous?.remove(); // still playing its exit motion
    const dialog = document.createElement("dialog");
    dialog.id = "palette";
    dialog.className = "palette";
    dialog.setAttribute("aria-label", "Commandes et recherche");
    dialog.innerHTML = `<div class="palette-panel">
      <label class="palette-search">${icons.search}<span class="visually-hidden">Rechercher</span>
        <input type="search" role="combobox" aria-expanded="true" aria-controls="paletteList" aria-autocomplete="list" placeholder="Aller à, chercher une tâche, ou écrire une nouvelle tâche…" autocomplete="off"></label>
      <ul class="palette-list" id="paletteList" role="listbox"></ul>
      <p class="palette-hint"><kbd>↑</kbd><kbd>↓</kbd> choisir · <kbd>Entrée</kbd> ouvrir · <kbd>Échap</kbd> fermer · <kbd>?</kbd> raccourcis</p>
    </div>`;
    document.body.appendChild(dialog);
    const input = dialog.querySelector("input");
    const list = dialog.querySelector("#paletteList");
    let tasks = state.allTasks;
    if (!tasks) tasks = await api("/api/tasks?status=active").catch(() => []);
    let items = [];
    let index = 0;
    const run = (item) => {
      if (item.record) rememberRecent(item.record);
      dialog.close();
      item.run();
    };
    const render = () => {
      const typed = input.value.trim();
      const query = fold(typed);
      const recents = query ? [] : readRecent().map((record) => ({
        group: "Récents", label: record.label, hint: record.kind === "view" ? "Aller à" : "Tâche",
        icon: record.kind === "view" ? record.view : "tasks", record, run: recordAction(record),
      }));
      const found = query
        ? (tasks || []).filter((task) => task.status !== "dismissed" && fold(`${task.title} ${task.category || ""} ${taskTags(task).join(" ")}`).includes(query))
          .sort((a, b) => Number(a.status === "done") - Number(b.status === "done")).slice(0, 6)
          .map((task) => ({
            group: "Tâches", label: task.title,
            hint: `${task.status === "done" ? "Terminée" : task.status === "late" ? "En retard" : "Tâche"}${task.due_at ? ` · ${dueLabel(task, { weekday: "short" })}` : ""}`,
            icon: task.status === "done" ? "check" : "tasks",
            record: { kind: "task", id: task.id, label: task.title }, run: () => openTaskDetail(task.id),
          }))
        : [];
      const views = PALETTE_VIEWS.filter(([, label]) => !query || fold(label).includes(query))
        .map(([view, label, icon]) => ({ group: "Aller à", label, hint: "Aller à", icon, record: { kind: "view", view, label }, run: () => navigate(view) }));
      const actions = [
        { group: "Actions", label: typed ? `Nouvelle tâche : « ${typed} »` : "Nouvelle tâche", hint: "Action", icon: "add", run: () => openTaskComposer({ title: typed }) },
        { group: "Actions", label: "Nouvel événement", hint: "Action", icon: "calendar", run: () => { navigate("calendar"); setTimeout(() => openEventDialog(), 400); } },
        { group: "Actions", label: "Clore la journée", hint: "Action", icon: "check", run: () => openShutdown() },
        { group: "Actions", label: "Synchroniser maintenant", hint: "Action", icon: "sync", run: () => api("/api/sync", { method: "POST" }).then(() => toast("Synchronisation lancée.")).catch((failure) => toast(failure.message)) },
      ].filter((action) => !query || fold(action.label).includes(query) || action.icon === "add");
      items = [...recents, ...found, ...views, ...actions];
      index = Math.min(index, Math.max(items.length - 1, 0));
      let group = "";
      list.innerHTML = items.map((item, i) => {
        const heading = item.group !== group ? `<li class="palette-group" role="presentation">${esc(item.group)}</li>` : "";
        group = item.group;
        return `${heading}<li id="palette-${i}" role="option" aria-selected="${i === index}" data-index="${i}">${icons[item.icon] || ""}<span class="palette-label">${esc(item.label)}</span><span class="palette-kind">${esc(item.hint)}</span></li>`;
      }).join("")
        || '<li class="palette-empty" role="option" aria-disabled="true">Aucun résultat.</li>';
      input.setAttribute("aria-activedescendant", items.length ? `palette-${index}` : "");
      list.querySelector('[aria-selected="true"]')?.scrollIntoView({ block: "nearest" });
    };
    input.addEventListener("input", () => { index = 0; render(); });
    input.addEventListener("keydown", (event) => {
      if (event.key === "ArrowDown") { event.preventDefault(); index = (index + 1) % Math.max(items.length, 1); render(); }
      else if (event.key === "ArrowUp") { event.preventDefault(); index = (index - 1 + items.length) % Math.max(items.length, 1); render(); }
      else if (event.key === "Enter" && items[index]) { event.preventDefault(); run(items[index]); }
    });
    list.addEventListener("click", (event) => {
      const option = event.target.closest("[data-index]");
      if (option) run(items[Number(option.dataset.index)]);
    });
    dialog.addEventListener("click", (event) => { if (event.target === dialog) dialog.close(); });
    removeDialogOnClose(dialog);
    render();
    dialog.showModal();
    input.focus();
  }

  // "?" opens this sheet; the same keys are listed for the user, so keep them in sync with bindShortcuts.
  function showShortcuts() {
    if (document.querySelector("dialog.shortcut-sheet[open]")) return;
    const dialog = document.createElement("dialog");
    dialog.className = "shortcut-sheet";
    dialog.setAttribute("aria-labelledby", "shortcutTitle");
    dialog.innerHTML = `<div class="dialog-panel">
      <header class="dialog-head"><div><h2 id="shortcutTitle">Raccourcis clavier</h2><p>Valables partout, sauf quand tu écris dans un champ.</p></div><button class="btn btn-icon btn-quiet" type="button" data-close aria-label="Fermer">${icons.close}<span>Fermer</span></button></header>
      <div class="dialog-body shortcut-body">
        <section class="shortcut-group"><h3>Partout</h3>
          <dl class="shortcut-list">
            <div><dt><kbd>Ctrl</kbd> <kbd>K</kbd></dt><dd>Rechercher ou aller à une page</dd></div>
            <div><dt><kbd>/</kbd></dt><dd>Rechercher</dd></div>
            <div><dt><kbd>n</kbd></dt><dd>Nouvelle tâche</dd></div>
            <div><dt><kbd>Ctrl</kbd> <kbd>R</kbd> ou <kbd>F5</kbd></dt><dd>Synchroniser les sources</dd></div>
            <div><dt><kbd>?</kbd></dt><dd>Afficher cette aide</dd></div>
            <div><dt><kbd>Échap</kbd></dt><dd>Fermer la fenêtre en cours</dd></div>
          </dl>
        </section>
        <section class="shortcut-group"><h3>Aller à une page</h3>
          <p class="shortcut-hint">Tape <kbd>g</kbd>, puis une lettre dans la seconde qui suit.</p>
          <dl class="shortcut-list">
            ${GO_LABELS.map(([key, label]) => `<div><dt><kbd>g</kbd> <kbd>${key}</kbd></dt><dd>${esc(label)}</dd></div>`).join("")}
          </dl>
        </section>
      </div>
    </div>`;
    document.body.appendChild(dialog);
    dialog.addEventListener("click", (event) => { if (event.target === dialog) dialog.close(); });
    dialog.querySelector("[data-close]").addEventListener("click", () => dialog.close());
    removeDialogOnClose(dialog);
    dialog.showModal();
    dialog.querySelector("[data-close]").focus();
  }

  // ---------- Fin de journée: what got done, what moves to tomorrow, then a short close ----------
  // Tomorrow keeps the task's clock time (09:00 for all-day tasks). Uses the existing reschedule action.
  function tomorrowDueAt(task, now) {
    const due = task.due_at && !task.due_all_day ? new Date(task.due_at) : null;
    const when = addDays(now, 1);
    when.setHours(due ? due.getHours() : 9, due ? due.getMinutes() : 0, 0, 0);
    return when.toISOString();
  }

  function moveToTomorrow(task) {
    return api(`/api/tasks/${task.id}/action`, {
      method: "POST",
      body: JSON.stringify({ action: "reschedule", due_at: tomorrowDueAt(task, new Date()) }),
    });
  }

  async function openShutdown() {
    if (document.querySelector("dialog.shutdown-sheet[open]")) return;
    const dialog = document.createElement("dialog");
    dialog.className = "shutdown-sheet";
    dialog.setAttribute("aria-labelledby", "shutdownTitle");
    dialog.innerHTML = '<div class="dialog-panel"><p class="visually-hidden" role="status">Chargement de la fin de journée…</p></div>';
    document.body.appendChild(dialog);
    let moved = false;
    let busy = false;
    removeDialogOnClose(dialog);
    dialog.addEventListener("close", () => { if (moved) refresh({ quiet: true }); }, { once: true });
    dialog.showModal();

    let tasks;
    try { tasks = await recentTasks(); } catch (failure) { dialog.close(); toast(failure.message); return; }
    const now = new Date();
    const dayStart = startOfLocalDay(now).getTime();
    const pending = (task) => (task.status === "open" || task.status === "late") && task.due_at;
    const done = tasks.filter((task) => task.status === "done" && task.done_at && sameDay(task.done_at, now));
    // Still open today (overdue earlier today included); and overdue from earlier days, in their own group.
    let open = tasks.filter((task) => pending(task) && sameDay(task.due_at, now));
    let overdue = tasks.filter((task) => pending(task) && new Date(task.due_at).getTime() < dayStart);

    const pendingRow = (task) => `<li class="shutdown-row"><span class="shutdown-title">${esc(task.title)}</span><span class="shutdown-meta">${task.due_all_day ? "Toute la journée" : sameDay(task.due_at, now) ? timeLabel(task.due_at) : dueLabel(task, { weekday: "short", day: "numeric", month: "short" })}</span><button class="btn btn-small" type="button" data-tomorrow="${Number(task.id)}" aria-label="Reporter « ${esc(task.title)} » à demain">→ demain</button></li>`;
    const section = (id, title, list, body) => `<section class="shutdown-group" aria-labelledby="${id}">
        <h3 id="${id}">${title} <span class="panel-count">${list.length}</span></h3>
        ${body}
      </section>`;
    const paint = () => {
      const left = open.length + overdue.length;
      const closing = left
        ? `${plural(left, "tâche reste", "tâches restent")} ouvertes pour demain${overdue.length ? ` (dont ${overdue.length} en retard)` : ""}. Bonne soirée.`
        : done.length
          ? `Journée close : ${plural(done.length, "tâche faite", "tâches faites")}. Bonne soirée.`
          : "Rien d’ouvert pour aujourd’hui. Bonne soirée.";
      const list = (items) => `<ul class="shutdown-list">${items.map(pendingRow).join("")}</ul>`;
      dialog.innerHTML = `<div class="dialog-panel">
        <header class="dialog-head"><div><h2 id="shutdownTitle">Fin de journée</h2><p>${esc(capitalize(formatDay(now)))}</p></div><button class="btn btn-icon btn-quiet" type="button" data-close aria-label="Fermer">${icons.close}<span>Fermer</span></button></header>
        <div class="dialog-body shutdown-body">
          ${section("shutdownDoneHeading", "Faites aujourd’hui", done, done.length
            ? `<ul class="shutdown-list">${done.map((task) => `<li class="shutdown-row"><span class="shutdown-title">${esc(task.title)}</span><time class="shutdown-meta" datetime="${esc(task.done_at)}">${timeLabel(task.done_at)}</time></li>`).join("")}</ul>`
            : '<p class="shutdown-empty">Rien de coché aujourd’hui pour l’instant.</p>')}
          ${section("shutdownOpenHeading", "Encore ouvertes", open, open.length ? list(open) : '<p class="shutdown-empty">Aucune tâche ouverte pour aujourd’hui.</p>')}
          ${overdue.length ? section("shutdownOverdueHeading", "En retard", overdue, list(overdue)) : ""}
          ${left ? `<button class="btn" type="button" data-all-tomorrow>Tout reporter à demain</button>` : ""}
          <p class="shutdown-close" role="status">${closing}</p>
        </div>
      </div>`;
    };

    const moveOne = async (task) => {
      await moveToTomorrow(task);
      moved = true;
      open = open.filter((entry) => entry.id !== task.id);
      overdue = overdue.filter((entry) => entry.id !== task.id);
    };
    dialog.addEventListener("click", async (event) => {
      if (event.target === dialog || event.target.closest("[data-close]")) { dialog.close(); return; }
      if (busy) return;
      const one = event.target.closest("[data-tomorrow]");
      const all = event.target.closest("[data-all-tomorrow]");
      if (!one && !all) return;
      busy = true;
      try {
        if (one) {
          const task = [...open, ...overdue].find((entry) => String(entry.id) === one.dataset.tomorrow);
          if (task) await moveOne(task);
        } else {
          const batch = open.length + overdue.length;
          const failures = [];
          for (const task of [...open, ...overdue]) {
            try { await moveOne(task); } catch (failure) { failures.push(failure.message); }
          }
          if (failures.length) toast(`${plural(failures.length, "tâche n’a", "tâches n’ont")} pas pu être reportée : ${failures[0]}`);
          else toast(`${plural(batch, "tâche reportée", "tâches reportées")} à demain.`);
        }
      } catch (failure) {
        toast(failure.message);
      } finally {
        busy = false;
        paint();
      }
    });
    paint();
  }

  function bindShortcuts() {
    document.addEventListener("keydown", (event) => {
      if (!state.user) return;
      // Ctrl+R and F5 = sync all sources, then refresh (issue #11). Ctrl+Shift+R stays the browser's hard reload.
      const syncKey = (event.key === "F5" && !event.ctrlKey && !event.altKey && !event.shiftKey)
        || ((event.ctrlKey || event.metaKey) && !event.shiftKey && !event.altKey && event.key.toLowerCase() === "r");
      if (syncKey) {
        event.preventDefault();
        if (!state.serverOnline) toast("Serveur inaccessible : impossible de synchroniser pour le moment.");
        else syncAll(null);
        return;
      }
      const typing = typingTarget(event.target);
      if ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === "k") {
        event.preventDefault();
        openPalette();
        return;
      }
      if (typing || event.ctrlKey || event.metaKey || event.altKey || document.querySelector("dialog[open]")) return;
      const chording = chordDeadline > Date.now();
      chordDeadline = 0;
      if (chording) {
        const target = GO_KEYS[event.key];
        if (target) { event.preventDefault(); navigate(target); }
        return;
      }
      if (event.key === "g") { event.preventDefault(); chordDeadline = Date.now() + 1500; }
      else if (event.key === "?") { event.preventDefault(); showShortcuts(); }
      else if (event.key === "/") { event.preventDefault(); openPalette(); }
      else if (state.view === "inbox" && inboxKey(event)) event.preventDefault();
      else if (event.key === "n" && !event.target.closest?.(".doc-rendered, .prose, #notePreview")) { event.preventDefault(); openTaskComposer(); }
    });
  }

  window.HelvyxUI = {
    openShutdown,
    openSettings,
    showSettingsSection,
    addNote,
    autoSetupNtfy,
    copyNtfyUrl,
    copyCalendarUrl,
    archiveAllPastEvents,
    toggleCalendar,
    showAllCalendars,
    setSourceColor,
    createTaskFromEvent,
    createTaskFromItem,
    createTaskFromPastEvent,
    decideEvent,
    logout,
    markRead,
    navigate,
    openDocument,
    openItem,
    openTask,
    openTasks,
    openTaskDetail,
    moveTask,
    restoreTrashItem,
    setTaskMode,
    clearTaskFilters,
    shiftAgenda,
    setAgendaMode,
    toggleHiddenEvents,
    openEventDialog,
    openPalette,
    snoozeTask,
    primaryAction,
    openSourceDialog,
    openTaskComposer,
    openTaskEditor,
    refresh,
    removeSource,
    retryConnection,
    saveReschedule,
    setDocumentFilter,
    setTaskFilter,
    syncAll,
    syncOne,
    taskAction,
    testNotify,
    toggleNotify,
    toggleSource,
    toggleReschedule,
  };

  const localDevelopmentHost = location.hostname === "localhost"
    || location.hostname.endsWith(".localhost")
    || location.hostname === "127.0.0.1";
  if ("serviceWorker" in navigator && (location.protocol === "https:" || localDevelopmentHost)) {
    const hadController = Boolean(navigator.serviceWorker.controller);
    if (hadController) {
      navigator.serviceWorker.addEventListener("controllerchange", () => {
        const refreshKey = `helvyx-sw-reloaded:${PWA_CACHE_VERSION}`;
        if (sessionStorage.getItem(refreshKey) === "1") return;
        sessionStorage.setItem(refreshKey, "1");
        location.reload();
      }, { once: true });
    }
    navigator.serviceWorker.register("/sw.js", { updateViaCache: "none" })
      .then((registration) => registration.update())
      .catch(() => {});
  }

  boot();
})();
