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
    agendaDay: null, // the day in view in the Agenda, null for today
    agendaMode: null,
    agendaFrom: null, // "month" while the Jour view was opened from a day of Mois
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
    openRolls: new Set(), // open .rollmenu ids, kept across re-renders
  };
  const UNDO_DELAY = 5000;
  const LIVE_VIEWS = ["today", "tasks", "calendar", "settings", "trash"];
  const START_PREF = () => (["today", "tasks", "calendar", "inbox"].includes(readPref("start", "today")) ? readPref("start", "today") : "today");
  const VIEWS = ["today", "tasks", "calendar", "inbox", "documents", "notes", "stats", "trash", "settings"];
  const PWA_CACHE_VERSION = "helvyx-shell-v32";

  const icons = {
    helvyx: '<svg viewBox="0 0 40 40" aria-hidden="true"><path fill="var(--ink)" d="M0 0h40v40H0z"/><path fill="var(--leaf)" d="M6 7h12v1.500h-2.500V19h9V8.500H22V7h12v1.500h-2.500v23H34V33H22v-1.500h2.500V20.500h-9v11H18V33H6v-1.500h2.500v-23H6z"/><circle cx="20" cy="19.700" r="4" fill="var(--sun)"/></svg>',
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
  const ITEM_KIND_LABELS = { task: "Tâche", event: "Événement", assignment: "Échéance", note: "Note", document: "Document", mail: "Mail", message: "Message" };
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
      failure.payload = payload;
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

  // ---------- Categories and surface patterns ----------
  const STARTER_CATEGORIES = ["Travail", "Perso", "Études", "Projet", "Santé", "Admin"];
  function allCategories(current = "") {
    return [...new Set([current, ...(state.categories || []).map((category) => category.name), ...STARTER_CATEGORIES].filter(Boolean))];
  }
  async function loadCategories() {
    if (!state.categories) state.categories = await api("/api/categories").catch(() => null);
  }
  // Value of [data-pattern]: the category wins when it says something, else the kind of thing.
  function categoryPattern(kind, category) {
    const name = String(category || "").toLowerCase();
    if (/perso|santé|famille/.test(name)) return "personal";
    if (/étude|etude|cours|école|ecole|study|module/.test(name)) return "study";
    if (/travail|work|projet|boulot|admin/.test(name)) return "work";
    return ["meeting", "note", "doc", "feed"].includes(kind) ? kind : "doc";
  }

  // ---------- Rollmenu: animated accordion ----------
  function rollmenu(id, title, body) {
    const open = state.openRolls.has(id);
    return `<div class="rollmenu" data-open="${open}" data-roll="${id}">
      <button type="button" class="rollmenu-trigger" aria-expanded="${open}" aria-controls="roll-${id}"><span>${title}</span><svg class="rollmenu-chev" viewBox="0 0 24 24" width="16" height="16" fill="none" aria-hidden="true"><path d="m6 9 6 6 6-6" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"/></svg></button>
      <div class="rollmenu-panel" id="roll-${id}" ${open ? "" : "inert"}><div class="rollmenu-inner">${body}</div></div>
    </div>`;
  }
  document.addEventListener("click", (event) => {
    const trigger = event.target.closest?.(".rollmenu-trigger");
    if (!trigger) return;
    const menu = trigger.closest(".rollmenu");
    const open = menu.dataset.open !== "true";
    menu.dataset.open = String(open);
    trigger.setAttribute("aria-expanded", String(open));
    menu.querySelector(".rollmenu-panel").inert = !open;
    state.openRolls[open ? "add" : "delete"](menu.dataset.roll);
  });

  // ---------- Reload cooldown: one 30 s window for every "reload the sources" gesture ----------
  const RELOAD_COOLDOWN_MS = 30000;
  let cooldownTimer = null;
  function cooldownLeft() {
    const left = Number(readPref("last-reload", "0")) + RELOAD_COOLDOWN_MS - Date.now();
    // A stamp from the future (clock moved back) never blocks for longer than one window.
    return left > 0 && left <= RELOAD_COOLDOWN_MS ? Math.ceil(left / 1000) : 0;
  }
  const cooldownMessage = (seconds) => `Déjà actualisé à l’instant. Réessaie dans ${seconds} s.`;
  function paintCooldown() {
    const left = cooldownLeft();
    document.querySelectorAll("[data-sync], #ptr").forEach((node) => {
      node.classList.toggle("is-cooldown", left > 0);
      if (node.id !== "ptr") node.setAttribute("aria-disabled", String(left > 0));
      let badge = node.querySelector(".sync-cooldown");
      if (!left) return badge?.remove();
      if (!badge) {
        badge = document.createElement("b"); // not a span: icon buttons hide their spans
        badge.className = "sync-cooldown";
        node.append(badge);
      }
      badge.textContent = `${left} s`;
    });
    if (!left && cooldownTimer) { clearInterval(cooldownTimer); cooldownTimer = null; }
    else if (left && !cooldownTimer) cooldownTimer = setInterval(paintCooldown, 1000);
  }
  function startCooldown() { writePref("last-reload", String(Date.now())); paintCooldown(); }
  function clearCooldown() { writePref("last-reload", "0"); paintCooldown(); }

  // ---------- Rendered Markdown: code headers, copy, wikilinks, link chips ----------
  // Every renderer writes into .doc-rendered, so one observer covers them all. The sanitizer forbids
  // <button> in server HTML, hence the header is built here.
  function enhanceRendered() {
    document.querySelectorAll(".doc-rendered pre").forEach((pre) => {
      if (pre.parentElement.classList.contains("code-block")) return;
      const lang = pre.dataset.lang || pre.querySelector('code[class*="language-"]')?.className.match(/language-([\w+-]+)/)?.[1] || "";
      const box = document.createElement("div");
      box.className = "code-block";
      box.innerHTML = `<div class="code-head"><span class="code-lang">${esc(lang || "texte")}</span><button type="button" class="code-copy-btn">Copier</button></div>`;
      pre.replaceWith(box);
      box.append(pre);
    });
    document.querySelectorAll(".doc-wikilink[data-wikilink]:not([tabindex])").forEach((link) => {
      link.tabIndex = 0;
      link.setAttribute("role", "link");
    });
  }
  new MutationObserver(enhanceRendered).observe(document.body, { childList: true, subtree: true });

  async function copyCode(button) {
    const pre = button.closest(".code-block").querySelector("pre");
    try {
      await navigator.clipboard.writeText(pre.textContent);
    } catch {
      // Plain http (LAN, Tailscale without HTTPS) has no clipboard API: copy the selection instead.
      const range = document.createRange();
      range.selectNodeContents(pre);
      getSelection().removeAllRanges();
      getSelection().addRange(range);
      if (!document.execCommand("copy")) return toast("Sélectionne le texte puis copie-le.");
      getSelection().removeAllRanges();
    }
    button.textContent = "Copié";
    button.classList.add("is-copied");
    setTimeout(() => { button.textContent = "Copier"; button.classList.remove("is-copied"); }, 1500);
  }

  const linkChip = (type, id, label) => `<button type="button" class="link-chip" data-chip="${type}:${Number(id)}">${icons[{ note: "notes", doc: "documents", event: "calendar" }[type]]}<span>${esc(label)}</span></button>`;

  document.addEventListener("click", (event) => {
    const copy = event.target.closest?.(".code-copy-btn");
    if (copy) return copyCode(copy);
    const link = event.target.closest?.(".doc-wikilink[data-wikilink]");
    if (link) {
      event.preventDefault();
      link.closest("dialog")?.close();
      return openWikilink(link.dataset.wikilink.trim()).catch((failure) => toast(failure.message));
    }
    const chip = event.target.closest?.("[data-chip]");
    if (chip) {
      const [type, id] = chip.dataset.chip.split(":");
      chip.closest("dialog")?.close();
      if (type === "event") openEventDialog(Number(id));
      else openKnowledge(type, Number(id));
    }
  });
  document.addEventListener("keydown", (event) => {
    if (event.key === "Enter" && event.target.matches?.(".doc-wikilink[data-wikilink], [data-chip][role=link]")) event.target.click();
  });

  // ··· menus (<details class="row-more|move-menu">): open upward near the viewport bottom,
  // close on Escape or an outside click, and give focus back to their summary.
  const POPOVER_MENUS = "details.row-more, details.move-menu";
  document.addEventListener("toggle", (event) => {
    const menu = event.target;
    if (!menu.matches?.(POPOVER_MENUS) || !menu.open) return;
    const list = menu.querySelector(":scope > .move-menu-list");
    if (!list || menu.matches(".sheet-danger")) return;
    list.style.removeProperty("top");
    list.style.removeProperty("bottom");
    const room = window.innerHeight - menu.getBoundingClientRect().bottom;
    const up = list.offsetHeight > room - 8 && menu.getBoundingClientRect().top > room;
    menu.classList.toggle("is-flip-up", up);
    if (up && getComputedStyle(list).position === "absolute") {
      list.style.top = "auto";
      list.style.bottom = "100%";
    }
  }, true);
  document.addEventListener("click", (event) => {
    document.querySelectorAll(`:is(${POPOVER_MENUS})[open]`).forEach((menu) => {
      if (!menu.contains(event.target)) menu.open = false;
    });
  });
  document.addEventListener("keydown", (event) => {
    if (event.key !== "Escape") return;
    const menu = event.target.closest?.(`:is(${POPOVER_MENUS})[open]`) || document.querySelector(`:is(${POPOVER_MENUS})[open]`);
    if (!menu) return;
    event.preventDefault(); // keep an enclosing <dialog> open
    menu.open = false;
    menu.querySelector(":scope > summary")?.focus();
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
    backLayers.length = 0;
    sectionLayer = null;
    wantedPage = null;
    root.innerHTML = `
      <main class="login-shell">
        <form class="login-panel" id="loginForm" aria-labelledby="loginTitle">
          <div class="brand">
            <span class="brand-mark">${icons.helvyx}</span>
            <span><span class="brand-name">Helvyx</span><span class="brand-caption">Ton espace de travail personnel</span></span>
          </div>
          <h1 id="loginTitle">Heureux de te revoir.</h1>
          <p>Connecte-toi pour retrouver tes rendez-vous, tâches et documents.</p>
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
    state.lastHealth = health;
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
        <div class="app-main">
          <div class="page-main">
            <header class="topbar">
              <div class="brand"><span class="brand-mark">${icons.helvyx}</span><span class="brand-name">Helvyx</span></div>
              <button class="btn find" id="mobileSearchBtn" type="button" onclick="HelvyxUI.openPalette()" aria-label="Rechercher ou aller à une page (Ctrl K)">${icons.search}<span>Rechercher</span><kbd>Ctrl K</kbd></button>
              <button class="btn" id="mobileSyncBtn" data-sync type="button" onclick="HelvyxUI.syncAll(this)" aria-label="Synchroniser">${icons.sync}<span>Synchroniser</span></button>
              <button class="btn btn-primary" id="mobileAddBtn" type="button" onclick="HelvyxUI.primaryAction()" aria-label="Nouveau">${icons.add}<span>Nouveau</span></button>
            </header>
            <nav class="index" aria-label="Navigation principale">
              ${navButton("today", "Aujourd’hui", "today", "", true)}
              ${navButton("tasks", "Tâches", "tasks", "", true)}
              ${navButton("calendar", "Agenda", "calendar")}
              ${navButton("inbox", "Boîte", "inbox", "", true)}
              ${navButton("notes", "Notes & Docs", "notes")}
              ${navButton("stats", "Statistiques", "stats")}
              ${navButton("trash", "Corbeille", "trash")}
              ${navButton("settings", "Réglages", "settings")}
            </nav>
            <div class="offline-banner" id="offlineBanner" role="status" hidden>
              <span><strong>Serveur inaccessible.</strong> Vérifie Tailscale ou l’ordinateur qui héberge Helvyx.</span>
              <button class="btn btn-small" type="button" onclick="HelvyxUI.retryConnection(this)">Réessayer</button>
            </div>
            <main><div class="page-view" id="pageView" tabindex="-1"><div class="skeleton" role="status" aria-busy="true"><span class="visually-hidden">Chargement de Helvyx…</span></div></div></main>
            <footer class="foot">${versionPill()}<button type="button" data-open-installer onclick="HelvyxUI.openInstallerWizard()">Assistant sources</button><span>${esc(state.user?.username || "Compte Helvyx")}</span><button type="button" onclick="HelvyxUI.logout()">Se déconnecter</button></footer>
          </div>
        </div>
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
    sectionObserver.observe(document.getElementById("pageView"), { childList: true, subtree: true, attributes: true, attributeFilter: ["class"] });
    setupSheetDrag(document.getElementById("moreDialog"));
    setupSheetDrag(document.getElementById("taskComposer"));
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
      window.addEventListener("pagehide", () => { commitPendingAction({ keepalive: true }); flushNoteSave({ keepalive: true }); releaseNoteDrafts(); });
      // A page the browser keeps for Back holds its stream open. After six of them no request leaves for a minute.
      window.addEventListener("pagehide", () => state.stream?.close());
      window.addEventListener("pageshow", (event) => {
        if (!event.persisted || !state.user) return;
        openStream();
        refresh({ quiet: true });
        freshenNotes();
      });
      document.addEventListener("visibilitychange", () => {
        if (document.visibilityState === "hidden") { commitPendingAction({ keepalive: true }); flushNoteSave({ keepalive: true }); state.stream?.close(); }
        else if (state.user) {
          sendStoredDecisions();
          // What changed while hidden was not announced to this tab.
          if (state.serverOnline) openStream();
          refresh({ quiet: true });
          freshenNotes();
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
          refresh({ quiet: true });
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
    state.stream = new EventSource("/api/stream");
    state.stream.addEventListener("error", () => setServerOnline(false));
    state.stream.addEventListener("refresh", () => {
      refresh({ quiet: true });
      freshenNotes();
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
      if (!state.serverOnline) throw new Error("Serveur inaccessible : impossible d’actualiser pour le moment.");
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

  // A dialog built on demand leaves the DOM once its CSS exit motion is over (280 ms at most).
  function removeDialogOnClose(dialog) {
    dialog.addEventListener("close", async () => {
      await Promise.race([
        Promise.allSettled(dialog.getAnimations().map((animation) => animation.finished)),
        new Promise((resolve) => setTimeout(resolve, 280)),
      ]);
      if (!dialog.open) dialog.remove();
    }, { once: true });
  }

  const PHONE = window.matchMedia("(max-width: 800px)");

  // History: one entry per page, plus one per opened layer (dialog, sheet, open note or document, settings
  // section), so Back (mouse, browser, Android) closes the layer first, then goes to the previous page.
  // Each entry holds { view, depth }: depth is the number of layers open above that page.
  const backLayers = [];
  const viewScroll = {}; // where each page was scrolled when it was left
  let traveling = false; // our own history.go() has not landed yet
  let wantedPage = null; // page entry to write once no layer entry is left above the current page
  function settleHistory() {
    if (traveling) return;
    let depth = history.state?.depth || 0;
    const keep = wantedPage ? 0 : backLayers.length;
    if (depth > keep) {
      traveling = true;
      history.go(keep - depth);
      return;
    }
    if (wantedPage) {
      const { view, replace } = wantedPage;
      wantedPage = null;
      if (replace || history.state?.view !== view) history[replace ? "replaceState" : "pushState"]({ view, depth: 0 }, "");
    }
    while (depth < backLayers.length) history.pushState({ view: state.view, depth: ++depth }, "");
  }
  function pushBackLayer(close, dialog) {
    const layer = { close, dialog };
    backLayers.push(layer);
    settleHistory();
    return () => { // the layer closed by itself: drop its history entry
      const index = backLayers.indexOf(layer);
      if (index < 0) return;
      backLayers.splice(index, 1);
      settleHistory();
    };
  }
  window.addEventListener("popstate", (event) => {
    if (traveling) {
      traveling = false;
      settleHistory();
      return;
    }
    if (!state.user) return; // login screen: nothing of the app comes back
    const entry = event.state;
    if (!entry?.view) { // an in-page anchor (table of contents): same page
      history.replaceState({ view: state.view, depth: backLayers.length }, "");
      return;
    }
    const keep = entry.view === state.view ? entry.depth : 0;
    while (backLayers.length > keep) backLayers.pop().close();
    if (entry.view !== state.view) {
      if (entry.view === "settings") state.settingsSection = null;
      showView(entry.view, viewScroll[entry.view]);
    }
    settleHistory(); // Forward onto the entry of a closed layer goes straight back to its page
  });

  // Every modal dialog: a visible Retour button on the phone, and a history entry.
  const nativeShowModal = HTMLDialogElement.prototype.showModal;
  HTMLDialogElement.prototype.showModal = function showModal() {
    nativeShowModal.call(this);
    if (!this.querySelector(":scope [data-phone-back]")) {
      const back = document.createElement("button");
      back.type = "button";
      back.className = "btn btn-quiet phone-back";
      back.dataset.phoneBack = "";
      back.textContent = "Retour";
      back.addEventListener("click", () => this.close());
      const head = this.querySelector(".sheet-head, .dialog-head, .task-form-head, .palette-head");
      (head || this.firstElementChild || this).prepend(back);
    }
    const drop = pushBackLayer(() => { if (this.open) this.close(); }, this);
    this.addEventListener("close", drop, { once: true });
  };

  // An open note, document or settings section of the current page: the same history entry, while its
  // own Back button is visible (phone and narrow layouts only; at any width for a day opened from Mois).
  let sectionLayer = null;
  const sectionBack = () => [...document.querySelectorAll("#pageView .notes-layout.has-active .note-back, #pageView .settings-layout.is-open .settings-back, #pageView .agenda-back")].find((button) => button.offsetParent);
  function syncSectionLayer() {
    const back = sectionBack();
    if (back && !sectionLayer) {
      sectionLayer = pushBackLayer(() => { sectionLayer = null; sectionBack()?.click(); });
    } else if (!back && sectionLayer) {
      const drop = sectionLayer;
      sectionLayer = null;
      drop();
    }
  }
  let sectionFrame = 0;
  const sectionObserver = new MutationObserver(() => {
    cancelAnimationFrame(sectionFrame);
    sectionFrame = requestAnimationFrame(syncSectionLayer);
  });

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
      const onHandle = touch.clientY - sheet.getBoundingClientRect().top <= 48 || event.target.closest(".sheet-head, .dialog-head, .task-form-head");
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
      const open = PHONE.matches && document.querySelector("dialog.sheet[open], dialog.more-options[open], #taskComposer[open]");
      const covered = open ? Math.max(0, Math.round(window.innerHeight - viewport.height * viewport.scale)) : 0;
      document.documentElement.style.setProperty("--kb-offset", `${covered}px`);
      document.documentElement.classList.toggle("has-keyboard", covered > 120);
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

  // A page change asked by the user (or the app): it adds one history entry, except for the first page
  // after the login (and a redirect of it), which replaces the current one.
  function navigate(view, { replace = !root.dataset.currentView } = {}) {
    if (view === "more") return openMoreMenu();
    if (replace || view !== state.view) {
      // Layers of the page being left lose their entry; a dialog that stays open gets one on the new page.
      backLayers.splice(0, backLayers.length, ...backLayers.filter((layer) => layer.dialog?.open));
      sectionLayer = null;
      wantedPage = { view, replace };
    }
    // With problems pending, Réglages opens on État du hub (the dot's target); Back shows the menu.
    if (view === "settings") state.settingsSection = state.healthProblems ? "status" : null;
    const shown = showView(view);
    settleHistory();
    return shown;
  }

  // Renders a page without touching history.
  async function showView(view, scroll = 0) {
    commitPendingAction();
    if (view === "notes" || view === "documents") notesUI.filter = view;
    if (root.dataset.currentView) animateViewSwitch(root.dataset.currentView, view);
    state.view = view;
    root.dataset.currentView = view;
    root.querySelectorAll("[data-view]").forEach((button) => {
      // Notes and documents share one entry of the index.
      const active = button.dataset.view === view || (view === "documents" && button.matches('.index [data-view="notes"]'));
      button.setAttribute("aria-current", active ? "page" : "false");
    });
    // The phone tab bar has no tab for these views: mark "Plus" as the current place.
    root.querySelector("[data-more]")?.setAttribute("aria-current", ["documents", "notes", "stats", "trash", "settings"].includes(view) ? "page" : "false");
    const main = root.querySelector(".app-main");
    if (main) {
      if (root.dataset.shownView) viewScroll[root.dataset.shownView] = main.scrollTop;
      main.scrollTop = 0;
    }
    root.dataset.shownView = view;
    await refresh();
    if (scroll && main && state.view === view) main.scrollTop = scroll;
  }

  function primaryAction() {
    const newNote = document.getElementById("noteNew");
    if (newNote) newNote.click();
    else if (state.view === "calendar") openEventDialog();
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
      documents: viewKnowledge,
      notes: viewKnowledge,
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
      paintCooldown();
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

  // Where a task or event came from, from its item and source kinds (see tasks.rs / events.rs).
  const ORIGIN_LABELS = { mail: "Mail", moodle: "Moodle", ics: "ICS", obsidian: "Obsidian", rss: "RSS", folder: "Dossier", webdav: "WebDAV", manual: "Manuel", source: "Source" };
  function originKey(entry) {
    if (!entry.item_id) return "manual";
    const name = fold(String(entry.source_name || ""));
    if (["mail", "message"].includes(entry.item_kind)) return "mail";
    if (name.includes("moodle") || entry.item_kind === "assignment") return "moodle";
    if (entry.source_kind === "local") return /obsidian|vault|coffre/.test(name) || entry.item_kind === "note" ? "obsidian" : "folder";
    if (entry.source_kind === "rss") return "rss";
    if (entry.source_kind === "ics" || entry.source_kind === "caldav") return "ics";
    if (entry.source_kind === "webdav") return "webdav";
    return "source";
  }
  // A chip, not inside another button: the click opens the origin panel (captured before the row's own click).
  function originChip(entry, type) {
    const key = originKey(entry);
    const name = entry.source_name ? ` · ${entry.source_name}` : "";
    return `<button type="button" class="origin-chip is-${key}" data-origin="${type}:${Number(entry.id)}" title="Provenance : ${esc(ORIGIN_LABELS[key] + name)}" aria-label="Provenance : ${esc(ORIGIN_LABELS[key] + name)}">${esc(ORIGIN_LABELS[key])}</button>`;
  }

  // Origin panel: what the task or event was made from (mail: subject, sender, date, link, preview).
  async function openOrigin(type, id) {
    try {
      const list = type === "task" ? state.allTasks || [...(state.taskIndex?.values?.() || [])] : state.events || [];
      let entry = list.find((candidate) => Number(candidate.id) === Number(id));
      if (!entry || entry.source_kind === undefined) {
        const fresh = await api(`/api/${type === "task" ? "tasks" : "events"}/${Number(id)}`);
        entry = fresh.task || fresh;
      }
      const key = originKey(entry);
      const detail = entry.item_id ? await api(`/api/items/${Number(entry.item_id)}`) : null;
      const item = detail?.item;
      const mail = key === "mail";
      const when = item ? (item.start_at || item.due_at || item.created_at) : entry.created_at;
      const fact = (label, value) => (value ? `<div class="origin-fact"><dt>${label}</dt><dd>${value}</dd></div>` : "");
      const preview = item ? stripMarkdown(item.summary || item.body_md || "").slice(0, 600) : "";
      const dialog = document.createElement("dialog");
      dialog.className = "item-dialog origin-dialog";
      dialog.innerHTML = `<div class="dialog-panel">
        <header class="dialog-head"><div><p class="origin-kicker"><span class="origin-chip is-${key}">${esc(ORIGIN_LABELS[key])}</span>${type === "task" ? "Tâche" : "Événement"} · provenance</p><h2>${esc(item?.title || entry.title)}</h2></div>
          <button class="btn btn-icon btn-quiet" type="button" data-close aria-label="Fermer">${icons.close}<span>Fermer</span></button></header>
        <div class="dialog-body">
          ${item ? `<dl class="origin-facts">
            ${fact(mail ? "Objet" : "Titre", esc(item.title))}
            ${fact(mail ? "De" : "Auteur", item.author ? esc(item.author) : "")}
            ${fact(mail ? "Reçu" : "Date", when ? esc(formatDate(when, { weekday: "long" })) : "")}
            ${fact("Source", esc(detail.source?.name || entry.source_name || ORIGIN_LABELS[key]))}
            ${fact("Type", esc(kindLabel(item.kind)))}
            ${fact("Lien", item.url ? sourceLink(item.url) : "")}
          </dl>
          ${preview ? `<h3 class="panel-title">Aperçu</h3><p class="origin-preview">${esc(preview)}</p>` : ""}
          <div class="settings-actions"><button class="btn" type="button" data-origin-item>${icons.documents}<span>Voir l’élément complet</span></button></div>`
          : `<p class="panel-description">Ajouté à la main dans Helvyx${entry.created_at ? ` le ${esc(formatDate(entry.created_at, { weekday: "long" }))}` : ""}. Aucune source externe.</p>`}
        </div>
      </div>`;
      document.body.appendChild(dialog);
      dialog.querySelector("[data-close]").addEventListener("click", () => dialog.close());
      dialog.querySelector("[data-origin-item]")?.addEventListener("click", () => { dialog.close(); openItem(item.id); });
      dialog.addEventListener("click", (event) => { if (event.target === dialog) dialog.close(); });
      removeDialogOnClose(dialog);
      dialog.showModal();
    } catch (failure) {
      toast(failure.message);
    }
  }
  document.addEventListener("click", (event) => {
    const chip = event.target.closest?.("[data-origin]");
    if (!chip) return;
    event.preventDefault();
    event.stopPropagation();
    const [type, id] = chip.dataset.origin.split(":");
    openOrigin(type, Number(id));
  }, true);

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

  function taskRow(task, context = "list") {
    const id = Number(task.id);
    // "dialog" rows live in the overdue dialog while the same task is also on Today:
    // each context needs its own element ids.
    const review = context === "review";
    const prefix = review ? "review" : "list";
    const active = task.status === "open" || task.status === "late";
    const done = task.status === "done";
    state.taskIndex.set(id, task);
    const due = task.due_at
      ? `<time class="m-due ${isOverdue(task) || task.status === "late" ? "is-overdue" : ""}" datetime="${esc(task.due_at)}">${dueLabel(task)}</time>`
      : '<span class="m-due">Sans échéance</span>';
    const actions = active ? `
      <div class="task-actions">
        <button class="btn btn-small btn-complete" type="button" onclick="HelvyxUI.taskAction(${id},'complete',this,'${prefix}')">${icons.check}<span>Terminée</span></button>
        <button class="btn btn-small btn-quiet" type="button" onclick="HelvyxUI.toggleReschedule(${id},'${prefix}')">Reporter</button>
        <details class="row-more"><summary aria-label="Plus d’actions pour « ${esc(task.title)} »">${icons.more}<span>Plus</span></summary>
          <div class="move-menu-list">
            <button type="button" onclick="HelvyxUI.openTaskDetail(${id})">Modifier…</button>
            ${review || isOverdue(task) ? `<button type="button" onclick="HelvyxUI.taskAction(${id},'keep_overdue',this,'${prefix}')">Garder en retard</button>` : ""}
            <button type="button" class="task-dismiss" onclick="HelvyxUI.taskAction(${id},'dismiss',this,'${prefix}')" title="Retirer de Helvyx, sans supprimer l’élément source">Retirer de Helvyx</button>
          </div>
        </details>
      </div>
      <div class="reschedule-form" id="reschedule-${prefix}-${id}" hidden>
        <div class="snooze-row"><span class="agenda-tasks-label">Me rappeler</span>${[["1h", "Dans 1 h"], ["evening", "Ce soir"], ["tomorrow", "Demain 8 h"], ["monday", "Lundi 8 h"]].map(([preset, label]) => `<button type="button" onclick="HelvyxUI.snoozeTask(${id},'${preset}',this,'${prefix}')">${label}</button>`).join("")}</div>
        <label>Ou une nouvelle échéance
        <input id="reschedule-date-${prefix}-${id}" type="datetime-local" value="${rescheduleDateValue(task.due_at)}">
        </label>
        <button class="btn btn-primary btn-small" type="button" onclick="HelvyxUI.saveReschedule(${id},'${prefix}',this)">Enregistrer</button>
      </div>` : "";
    return `<article class="task-row ${isOverdue(task) ? "is-overdue" : ""} ${done ? "is-done" : ""} ${review ? "review-row" : ""}" data-task-id="${id}">
      ${review
        ? `<span class="task-mark is-decide" aria-hidden="true">${icons.clock}</span>`
        : active
          ? `<button class="task-mark" type="button" aria-label="Marquer « ${esc(task.title)} » comme terminée" onclick="HelvyxUI.taskAction(${id},'complete',this,'${prefix}')">${icons.check}</button>`
          : `<button class="task-mark is-checked" type="button" aria-label="Rouvrir « ${esc(task.title)} »" title="Rouvrir" onclick="HelvyxUI.taskAction(${id},'reopen',this,'${prefix}')">${icons.check}</button>`}
      <div class="task-copy">
        <button class="task-title" type="button" onclick="HelvyxUI.openTaskDetail(${id})">${esc(task.title)}</button>
        ${descriptionBlock(task.description, "", `task-${id}`)}
        <div class="task-meta">${originChip(task, "task")}<span class="m-state">${taskTag(task)}</span>${Number(task.priority) ? `<span class="m-prio">${priorityTag(task)}</span>` : ""}${due}${task.category ? `<span class="m-cat">${esc(task.category)}</span>` : ""}${checklistBadge(task)}</div>
        ${actions}
      </div>
    </article>`;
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
    // Struck through in the day's list at the time it was finished; then leaves the list.
    const doneToday = doneTodayRows.map((task) => ({ ...task, due_at: task.done_at }));
    // Recurring events come expanded: each occurrence carries its own occurrence_start.
    const todayEvents = events.filter((event) => !event.hidden && (event.all_day ? eventOnDay(event, now) : sameDay(occStart(event), now)));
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
    const recent = dashboard.recent.slice(0, 5);
    const dayTasks = [...[...dueToday].sort((a, b) => new Date(a.due_at) - new Date(b.due_at)), ...doneToday];
    const thursday = addDays(mondayOf(now), 3);
    const yearDay = (date) => Math.round((Date.UTC(date.getFullYear(), date.getMonth(), date.getDate()) - Date.UTC(date.getFullYear(), 0, 0)) / 86400000);

    if (seq !== state.refreshSeq) return; // a newer refresh owns the page
    const col = "grid min-w-0 content-start gap-8 border-s border-line px-(--col) first:border-0 first:ps-0 last:pe-0 max-tablet:contents";
    const foot = "mt-2 flex flex-wrap items-center gap-x-3 gap-y-1";
    const rubric = (id, title, side = "", red = false) => `<header class="panel-header ${red ? "border-0 border-b-3 border-double border-rub" : ""}"><h2 class="panel-title ${red ? "text-rub" : ""}" id="${id}">${title}</h2>${side !== "" ? `<span class="panel-count">${side}</span>` : ""}</header>`;
    page.innerHTML = `<div class="td grid grid-cols-[minmax(0,1fr)_minmax(0,1.1fr)_minmax(0,1fr)] tablet:max-wide:grid-cols-[1fr_1fr] tablet:max-wide:gap-y-8 max-tablet:flex max-tablet:flex-col max-tablet:gap-7">
      <div class="${col} tablet:max-wide:row-start-2">
        <section class="panel max-tablet:order-2" aria-labelledby="reviewHeading">
          ${rubric("reviewHeading", "À décider", decideTotal ? plural(decideTotal, "date passée", "dates passées") : "", true)}
          ${needsDecision.length ? `<div class="list">${needsDecision.map((task) => taskRow(task, "review")).join("")}</div>` : ""}
          ${pastEventsBlock(pastEvents)}
          ${decideTotal ? "" : `<div class="empty-state all-clear"><strong>Rien à rattraper</strong><p>Toutes tes échéances passées ont une suite.</p></div>`}
        </section>
        ${late.length ? `<section class="panel max-tablet:order-6" aria-labelledby="lateHeading">${rubric("lateHeading", "Gardées en retard", late.length)}<div class="list">${late.map((task) => taskRow(task)).join("")}</div></section>` : ""}
        <div class="max-tablet:order-9 max-tablet:-mt-7" data-fold="notices">${notificationsPanel(notices || [], notifyStatus, { limit: 3, compact: true, exclude: new Set(needsDecision.map((task) => Number(task.id))) })}</div>
      </div>
      <div class="${col} max-wide:contents">
        <section class="text-center max-tablet:order-1 max-tablet:grid max-tablet:grid-cols-[auto_minmax(0,1fr)] max-tablet:items-center max-tablet:gap-x-3.5 max-tablet:text-left">
          <span class="-ms-[.04em] block pt-2 pb-[.12em] font-display text-[clamp(200px,17vw,320px)]/[.74] font-medium tracking-[-.03em] normal-nums max-wide:text-[180px] max-tablet:row-[1/3] max-tablet:pt-1.5 max-tablet:pb-3.5 max-tablet:text-[124px] max-narrow:text-[100px]" aria-hidden="true">${now.getDate()}</span>
          <h1 class="m-0 font-display text-[40px]/11 normal-nums max-tablet:self-end max-tablet:text-[30px]/8 max-narrow:text-[26px]/7"><span class="visually-hidden">Aujourd’hui, </span>${capitalize(new Intl.DateTimeFormat("fr-CH", { weekday: "long" }).format(now))} <span class="visually-hidden">${now.getDate()}</span><br>${new Intl.DateTimeFormat("fr-CH", { month: "long", year: "numeric" }).format(now)}</h1>
          <p class="m-0 text-ink2 max-tablet:type-small max-tablet:self-start">Semaine ${Math.ceil(yearDay(thursday) / 7)}, jour ${yearDay(now)} de l’année</p>
          <div class="mt-4 empty:hidden max-tablet:col-span-full max-tablet:mt-1" data-engraving="sun" aria-hidden="true"></div></section>
        <section class="panel tablet:max-wide:ps-(--col) max-tablet:order-4" aria-labelledby="todayHeading">
          ${rubric("todayHeading", "Agenda", todayEvents.length ? plural(todayEvents.length, "événement") : "Rien de prévu")}
          ${dayAgenda(todayEvents, nextEvent, now)}
          ${hiddenCalendars().size ? `<p class="mt-0 mb-3 text-ink2">${plural(hiddenCalendars().size, "agenda masqué", "agendas masqués")}</p>` : ""}
          <div class="${foot}"><button class="btn btn-quiet -ms-[9px]" type="button" onclick="HelvyxUI.navigate('calendar')">Voir l’agenda</button><button class="btn btn-quiet" type="button" onclick="HelvyxUI.openShutdown()">Clore la journée</button></div>
        </section>
        <section class="panel tablet:max-wide:col-span-full tablet:max-wide:row-start-3 max-tablet:order-7" data-fold="sync" aria-labelledby="sourceHealthHeading">
          ${rubric("sourceHealthHeading", "Synchronisation", latestSync ? relativeAgo(latestSync) : "")}
          ${sources.length ? `<div class="sync-text pt-3 *:m-0"><p>${sourceErrors.length ? `<span class="rub p">${plural(sourceErrors.length, "source en erreur", "sources en erreur")}</span>` : esc(sourceSummary)}</p>
            ${sourceErrors.slice(0, 2).map((source) => `<p>${esc(source.name)} : ${esc(source.last_error_info?.message || source.last_error || "échec de synchronisation")}</p>`).join("")}
            ${sourceWarnings.slice(0, 2).map((source) => `<p>${esc(source.name)} : ${esc(source.unreadable_note)}</p>`).join("")}
            <p class="type-small text-ink2">${dashboard.sync?.next_sync_at ? `Prochain passage : ${formatDate(dashboard.sync.next_sync_at, { weekday: "short" })}` : "Prochain passage selon le planning"}</p></div>
            <div class="${foot}"><button class="btn btn-quiet -ms-[9px]" type="button" onclick="HelvyxUI.navigate('settings')">Voir dans Réglages</button></div>` : sourcesEmptyState()}
        </section>
      </div>
      <div class="${col} tablet:max-wide:row-start-2">
        <section class="panel max-tablet:order-3" aria-labelledby="towerHeading">
          ${rubric("towerHeading", "À faire", `${plural(dueToday.length, "restante")}, ${plural(doneCount, "faite")}`)}
          <form class="grid grid-cols-[minmax(0,1fr)_auto] border-b border-ink" id="quickLine"><label class="visually-hidden" for="quickLineText">Ajout rapide</label><input class="min-h-12 border-0 px-0 py-2 text-[16px]" id="quickLineText" name="title" maxlength="300" autocomplete="off" placeholder="Rapport lundi 14h !2 #stage"><button class="btn btn-quiet" type="submit">Ajouter</button></form>
          <div class="list">${dayTasks.map(dayTaskRow).join("") || '<div class="empty-state"><strong>Rien de prévu aujourd’hui</strong></div>'}</div>
        </section>
        <section class="panel max-tablet:order-5" aria-labelledby="weekHeading">
          ${rubric("weekHeading", "Prochains jours", plural(dueWeek.length, "échéance"))}
          <div class="list">${dueWeek.map((task) => `<div class="grid min-h-12 grid-cols-[88px_minmax(0,1fr)] items-center gap-x-3 border-b border-line py-2" data-task-id="${Number(task.id)}"><time class="type-small min-w-0 self-start leading-6 text-ink2 capitalize" datetime="${esc(task.due_at)}">${dueChip(task, now, { weekday: "short", day: "numeric", month: "short" })}</time><span><button class="min-h-6 border-0 bg-transparent p-0 text-start wrap-anywhere decoration-1 underline-offset-3 hover:underline max-tablet:relative max-tablet:max-w-full max-tablet:after:absolute max-tablet:after:inset-x-0 max-tablet:after:-inset-y-2.5" type="button" onclick="HelvyxUI.openTask(${Number(task.id)})">${esc(task.title)}</button>${task.category ? `<span class="block type-meta text-ink2">${esc(task.category)}</span>` : ""}</span></div>`).join("") || '<div class="empty-state"><strong>Aucune échéance cette semaine</strong></div>'}</div>
          <div class="${foot}"><button class="btn btn-quiet -ms-[9px]" type="button" onclick="HelvyxUI.navigate('tasks')">Toutes les tâches</button>${unscheduled.length ? `<span class="panel-count">dont ${unscheduled.length} sans échéance</span>` : ""}</div>
        </section>
        ${stats?.days?.length ? `<section class="panel max-tablet:order-8 max-tablet:-mt-7" data-fold="week" aria-labelledby="weekGraphHeading">${rubric("weekGraphHeading", "Sept derniers jours")}${dayBars(stats.days.slice(-7))}</section>` : ""}
        <section class="panel max-tablet:order-9 max-tablet:-mt-7" data-fold="recent" aria-labelledby="recentHeading">
          ${rubric("recentHeading", "Récemment reçu", plural(dashboard.totals.items, "élément"))}
          <div class="activity-list">${recent.map((item) => itemRow(item, true)).join("") || emptyHtml("Rien de reçu pour l’instant.", "Les éléments de tes sources arrivent ici après une synchro.", "Voir les sources", () => navigate("settings"))}</div>
          <div class="${foot}"><button class="btn btn-quiet -ms-[9px]" type="button" onclick="HelvyxUI.navigate('inbox')">Tout voir</button><span class="panel-count">${plural(Number(dashboard.totals.unread) || 0, "non lu", "non lus")}</span></div>
        </section>
      </div>
    </div>`;
    document.getElementById("quickLine").addEventListener("submit", (event) => {
      event.preventDefault();
      openTaskComposer({ title: event.target.title.value.trim() });
    });
    if (PHONE.matches) foldRubrics(page);
    rememberOpen(page, ".past-rest", "pastRestOpen");
    paintEngraving();
    hydrateMarkdown(page);
    focusTaskRow();
  }

  // Phone: the rubrics marked data-fold become one line that opens on tap. The choice is kept on this device.
  // A line still says it when something is wrong inside.
  function foldRubrics(page) {
    page.querySelectorAll("[data-fold]").forEach((block) => {
      const header = block.querySelector(".panel-header");
      if (!header) return;
      const key = `fold-${block.dataset.fold}`;
      const fold = document.createElement("details");
      fold.className = "fold";
      fold.open = readPref(key, "0") === "1";
      const summary = document.createElement("summary");
      const body = document.createElement("div");
      body.className = "fold-body";
      const alert = block.querySelector(".sync-text .rub, .notice-alert > span:not(.source-dot)");
      const count = header.querySelector(".panel-count");
      summary.append(header.querySelector(".panel-title"));
      if (alert) summary.insertAdjacentHTML("beforeend", `<span class="panel-count rub">${esc(alert.textContent)}</span>`);
      else if (count) summary.append(count);
      const description = header.querySelector(".panel-description");
      const action = header.querySelector("button");
      const section = header.parentElement;
      header.remove();
      if (description) body.append(description);
      body.append(...section.childNodes);
      if (action) body.append(action);
      fold.append(summary, body);
      section.append(fold);
      fold.addEventListener("toggle", () => writePref(key, fold.open ? "1" : "0"));
    });
  }

  // A list kept open by the user stays open when the page redraws itself.
  function rememberOpen(page, selector, key) {
    const list = page.querySelector(selector);
    if (!list) return;
    if (!state.quietRefresh) state[key] = false;
    list.open = Boolean(state[key]);
    list.addEventListener("toggle", () => { state[key] = list.open; });
  }
  PHONE.addEventListener("change", () => { if (["today", "calendar"].includes(state.view)) refresh({ quiet: true }); });

  // ---------- À décider: past events (inbox) ----------
  // The inbox is a section on Today, never a blocking dialog. null = endpoint missing (older server): hidden.
  function setPastEvents(list) {
    state.pastEvents = Array.isArray(list) ? list : null;
    state.pastEventIds = new Set((state.pastEvents || []).map((event) => Number(event.id)));
    return state.pastEvents;
  }

  function pastEventsBlock(list) {
    if (!Array.isArray(list) || !list.length) return "";
    const shown = PHONE.matches ? 3 : list.length;
    const rest = list.length - shown;
    return `<div>
      <div class="mt-2 flex min-h-11 flex-wrap items-center justify-between gap-2 border-b border-line">
        <h3 class="type-title m-0 flex items-center gap-2">Événements passés <span class="panel-count is-danger">${list.length}</span></h3>
        ${list.length > 1 ? '<button class="btn btn-small btn-quiet" type="button" onclick="HelvyxUI.archiveAllPastEvents(this)">Tout archiver</button>' : ""}
      </div>
      <div class="list">${list.slice(0, shown).map(pastEventRow).join("")}</div>
      ${rest > 0 ? `<details class="past-rest"><summary>${rest > 1 ? `Voir les ${rest} autres` : "Voir 1 autre"}</summary><div class="list">${list.slice(shown).map(pastEventRow).join("")}</div></details>` : ""}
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
    return `<article class="border-b border-line py-3" data-past-event-id="${id}">
      <div class="grid min-w-0 gap-1">
        <div class="type-h3 leading-6.5 wrap-anywhere">${title}</div>
        <div class="mt-[3px] text-[14px] wrap-anywhere text-ink2"><time class="rub p" datetime="${esc(ended)}">Passé · ${esc(pastEventWhen(event))}</time>${event.location ? ` · ${esc(event.location)}` : ""}</div>
      </div>
      <div class="mt-2.5 flex flex-wrap gap-2 max-tablet:flex-nowrap max-tablet:gap-1.5 max-narrow:flex-wrap">
        <button class="btn btn-small max-tablet:px-[9px] max-tablet:text-[15px] max-tablet:whitespace-normal" type="button" onclick="HelvyxUI.createTaskFromPastEvent(${id})">Créer une tâche</button>
        <button class="btn btn-small max-tablet:text-[15px]" type="button" onclick="HelvyxUI.decideEvent(${id},'archive',this)">Archiver</button>
        <button class="btn btn-small btn-quiet max-tablet:px-[5px] max-tablet:text-[15px]" type="button" onclick="HelvyxUI.decideEvent(${id},'trash',this)">Supprimer</button>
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

  // Live label for the next event, refreshed by the clock tick without a re-render.
  function countdownText(event, now = new Date()) {
    const start = new Date(occStart(event));
    const end = occEnd(event) ? new Date(occEnd(event)) : null;
    if (!event.all_day && start <= now && end && end > now) return `En cours · finit à ${timeLabel(end)}`;
    const minutes = Math.round((start - now) / 60000);
    if (!event.all_day && minutes >= 60 && minutes < 1440) return `Dans ${Math.floor(minutes / 60)} h ${String(minutes % 60).padStart(2, "0")}`;
    return relativeWhen({ ...event, start_at: occStart(event), end_at: occEnd(event) }, now);
  }

  // One task of the day: circle, title, facts, hour.
  function dayTaskRow(task) {
    const id = Number(task.id);
    const done = task.status === "done";
    state.taskIndex.set(id, task);
    const facts = [task.category, Number(task.priority) > 0 ? PRIORITY_LABEL[task.priority] : ""].filter(Boolean).map(esc).join(" · ");
    return `<div class="grid min-h-13 grid-cols-[34px_minmax(0,1fr)_auto] items-center border-b border-line py-1.5" data-task-id="${id}">
      <button class="task-mark m-0 ${done ? "is-checked" : ""}" type="button" aria-label="${done ? "Rouvrir" : "Marquer"} « ${esc(task.title)} »${done ? "" : " comme terminée"}" onclick="HelvyxUI.taskAction(${id},'${done ? "reopen" : "complete"}',this,'list')">${icons.check}</button>
      <span><button class="task-title min-h-6 ${done ? "type-body" : "type-title"}" type="button" onclick="HelvyxUI.openTaskDetail(${id})">${esc(task.title)}</button>${facts || checklistBadge(task) ? `<span class="block type-meta text-ink2">${facts} ${checklistBadge(task)}</span>` : ""}</span>
      <time class="ms-3" datetime="${esc(task.due_at)}">${task.due_all_day && !done ? "" : timeLabel(task.due_at)}</time>
    </div>`;
  }

  // One ink bar per day: late (red), done (solid), planned (engraved). An empty day shows only the rule.
  function dayBars(days, { names = true } = {}) {
    const today = isoDay(new Date());
    const rows = days.map((day) => {
      const done = Number(day.done) || 0;
      const late = Number(day.late) || 0;
      return { day: day.day, done, late, plan: Math.max((Number(day.planned) || 0) - done - late, 0) };
    });
    const unit = 96 / Math.max(4, ...rows.map((row) => row.done + row.late + row.plan));
    const part = (name, count) => (count ? `<i class="${name}" style="height:${(count * unit).toFixed(1)}px"></i>` : "");
    return `<div class="ink-days ${names ? "" : "is-many"}">${rows.map((row) => {
      const date = new Date(`${row.day}T12:00:00`);
      const text = `${capitalize(formatDay(date))} : ${plural(row.done, "faite")}, ${plural(row.plan, "prévue")}, ${row.late} en retard`;
      const name = names ? `${capitalize(new Intl.DateTimeFormat("fr-CH", { weekday: "short" }).format(date).replace(".", ""))} ` : "";
      return `<div class="ink-day ${row.day === today ? "is-today" : ""}" role="img" aria-label="${esc(text)}" title="${esc(text)}"><span class="ink-bar">${row.done ? `<b>${row.done}</b>` : ""}${part("late", row.late)}${part("plan", row.plan)}${part("done", row.done)}</span><span class="ink-name">${name}${date.getDate()}</span></div>`;
    }).join("")}</div>
    <p class="ink-key" aria-hidden="true"><span><i class="done"></i>faites</span><span><i class="plan"></i>prévues</span><span><i class="late"></i>en retard</span></p>`;
  }

  function isoDay(date) {
    return `${date.getFullYear()}-${String(date.getMonth() + 1).padStart(2, "0")}-${String(date.getDate()).padStart(2, "0")}`;
  }

  // Events of the day in order, with the "now" line between them. The next event counts down, even on another day.
  function dayAgenda(events, next, now) {
    const list = [...events].sort((a, b) => Number(Boolean(b.all_day)) - Number(Boolean(a.all_day)) || new Date(occStart(a)) - new Date(occStart(b)));
    const nowRow = `<li class="grid grid-cols-[64px_minmax(0,1fr)] items-center gap-3 border-b border-line py-1"><time class="rub" data-now-time>${timeLabel(now)}</time><i class="h-0.5 bg-rub" role="img" aria-label="Maintenant"></i></li>`;
    const row = (event, day = "") => {
      const past = !event.all_day && new Date(occEnd(event) || occStart(event)) < now;
      const facts = [event.location, event.all_day ? "toute la journée" : past ? "terminé" : occEnd(event) ? `jusqu’à ${timeLabel(occEnd(event))}` : ""].filter(Boolean).map(esc).join(" · ");
      const soon = event === next && !event.all_day ? `<span class="rub p" data-countdown="${esc(occStart(event))}" data-countdown-end="${esc(occEnd(event) || "")}">${esc(countdownText(event, now))}</span>` : "";
      return `<li class="border-b border-line"><button class="group grid min-h-14 w-full grid-cols-[64px_minmax(0,1fr)] gap-3 border-0 bg-transparent px-0 py-2 text-start max-tablet:min-h-11" type="button" onclick="HelvyxUI.openEventDialog(${Number(event.id)})"><time datetime="${esc(occStart(event))}">${event.all_day ? "Journée" : timeLabel(occStart(event))}</time><span><b class="block wrap-anywhere decoration-1 underline-offset-3 group-hover:underline ${past ? "font-normal text-ink2" : "font-medium"}">${esc(event.title)}</b><span class="block type-meta text-ink2">${day}${facts}</span>${soon}</span></button></li>`;
    };
    let placed = false;
    const rows = list.map((event) => {
      const line = !placed && !event.all_day && new Date(occStart(event)) > now ? ((placed = true), nowRow) : "";
      return line + row(event);
    }).join("") + (placed ? "" : nowRow);
    const later = next && !events.includes(next) ? row(next, `${esc(capitalize(formatDay(occStart(next))))} · `) : "";
    return `<ol class="m-0 list-none p-0">${rows}${later}</ol>`;
  }

  // Moves the clock and the countdown every 30 s without re-rendering the page.
  function tickClock() {
    const now = new Date();
    document.querySelectorAll("[data-now-time]").forEach((node) => { node.textContent = timeLabel(now); });
    document.querySelectorAll("[data-countdown]").forEach((node) => {
      node.textContent = countdownText({ occurrence_start: node.dataset.countdown, occurrence_end: node.dataset.countdownEnd || null }, now);
    });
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

  // Cards: the same words as the list.
  function priorityMark(task) {
    const priority = Number(task.priority) || 0;
    return priority ? `<span class="prio-mark p${priority}">${PRIORITY_LABEL[priority]}</span>` : "";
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
    const query = fold((state.taskQuery || "").trim());
    if (query && !fold(`${task.title} ${task.category || ""} ${taskTags(task).join(" ")} ${task.description || ""}`).includes(query)) return false;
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
      <div class="task-card-meta">${originChip(task, "task")}${priorityMark(task)}${due}${isOverdue(task) ? '<span class="tag is-overdue">À décider</span>' : ""}${task.status === "late" ? '<span class="tag is-late">Gardée en retard</span>' : ""}${checklistBadge(task)}${task.recurrence ? `<span class="tag is-quiet" title="Tâche récurrente">${icons.sync}<span class="visually-hidden">Récurrente</span></span>` : ""}</div>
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
      <button class="btn new-task-action" type="button" onclick="HelvyxUI.openTaskComposer()">${icons.add}<span>Nouvelle tâche</span></button>`;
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
    // Open tasks first (by due date, no date last), then done ones; one group per moment.
    const ordered = [...tasks].sort((a, b) =>
      (a.status === "done") - (b.status === "done")
      || String(a.due_at || "9999").localeCompare(String(b.due_at || "9999")));
    const groupOf = (task) => (task.status === "late" ? "late" : taskBucket(task) || "dismissed");
    const groups = [["overdue", "À décider"], ["late", "Gardées en retard"], ["today", "Aujourd’hui"], ["week", "Cette semaine"], ["later", "Plus tard"], ["done", "Terminées"], ["dismissed", "Retirées"]];
    target.innerHTML = groups.map(([key, label]) => {
      const rows = ordered.filter((task) => groupOf(task) === key);
      return rows.length ? `<section class="task-group" data-group="${key}" aria-labelledby="group-${key}"><h2 id="group-${key}">${label} <span>${rows.length}</span></h2>${rows.map((task) => taskRow(task)).join("")}</section>` : "";
    }).join("");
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
    const waiting = new Set(storedDecisions().map((entry) => entry.id));
    if (state.pendingAction) waiting.add(state.pendingAction.id);
    document.querySelectorAll("#pageView [data-task-id]").forEach((row) => {
      row.hidden = waiting.has(Number(row.dataset.taskId));
      row.classList.remove("is-completing");
      row.querySelector(".task-mark")?.classList.remove("is-popping");
    });
  }

  // Sends a delayed action now (navigation, a second action, the app going to background).
  function commitPendingAction({ keepalive = false } = {}) {
    const pending = state.pendingAction;
    if (!pending) return null;
    clearTimeout(pending.timer);
    state.pendingAction = null;
    // From here "Annuler" is over: any start may send it again (sendStoredDecisions).
    storeDecision({ ...pending.entry, until: 0 });
    const request = { method: "POST", body: JSON.stringify({ action: pending.action }) };
    if (keepalive) {
      // The page may die before the reply: the decision stays stored until the server has it.
      fetch(`/api/tasks/${pending.id}/action`, { ...request, credentials: "same-origin", keepalive: true, headers: { "Content-Type": "application/json" } })
        .then((response) => { if (response.ok) forgetDecision(pending.id); })
        .catch(() => {});
      return null;
    }
    return api(`/api/tasks/${pending.id}/action`, request)
      .then(() => {
        forgetDecision(pending.id);
        return refresh({ quiet: true });
      })
      .catch((failure) => {
        if (canRetry(failure) && storedDecisions().some((entry) => entry.id === pending.id)) {
          toast("Serveur injoignable : ton action est gardée sur cet appareil et partira dès son retour.");
          return;
        }
        forgetDecision(pending.id);
        hidePendingRows();
        toast(`L’action n’a pas pu être enregistrée : ${failure.message}`);
      });
  }

  // Decisions the server has not confirmed yet, kept on this device from the click on:
  // { id, action, until: end of the "Annuler" delay (0 once it is over), before: the task as it was seen }.
  const UNSENT_KEY = "helvyx-unsent-action";
  const ACTION_RESULT = { complete: "done", keep_overdue: "late", dismiss: "dismissed" };

  function storedDecisions() {
    try {
      // Up to v0.3.1.6 the key held one object.
      return [JSON.parse(localStorage.getItem(UNSENT_KEY) || "[]")].flat().filter((entry) => entry?.id);
    } catch { return []; }
  }

  function writeDecisions(list) {
    try {
      if (list.length) localStorage.setItem(UNSENT_KEY, JSON.stringify(list));
      else localStorage.removeItem(UNSENT_KEY);
    } catch { /* storage unavailable: the decision is only sent the normal way */ }
  }

  const forgetDecision = (id) => writeDecisions(storedDecisions().filter((entry) => entry.id !== id));
  const storeDecision = (decision) => writeDecisions([...storedDecisions().filter((entry) => entry.id !== decision.id), decision]);
  const taskStamp = (task) => JSON.stringify([task.status, task.due_at ?? null, task.updated_at ?? null]);
  const canRetry = (failure) => failure.offline || failure.unauthorized || failure.status >= 500;

  // At each start, reconnection and return to the app: sends what the server does not have. It reads the task first, so a
  // decision that arrived is never sent twice and a change made elsewhere since then wins.
  async function sendStoredDecisions() {
    if (state.sendingDecisions || !storedDecisions().length) return;
    state.sendingDecisions = true;
    clearTimeout(state.decisionTimer);
    let sent = false;
    try {
      for (const { id, action, until, before } of storedDecisions()) {
        if (until > Date.now()) continue; // another tab may still cancel it
        try {
          const task = await api(`/api/tasks/${id}`);
          if (task.status !== ACTION_RESULT[action]) {
            if (task.trashed_at || !before || taskStamp(task) !== before) {
              toast(`« ${task.title} » a changé entre-temps : ton action faite avant la fermeture n’a pas été appliquée.`);
            } else {
              await api(`/api/tasks/${id}/action`, { method: "POST", body: JSON.stringify({ action }) });
              toast(TASK_MESSAGES[action]);
            }
          }
        } catch (failure) {
          if (canRetry(failure)) return; // kept for the next start
        }
        forgetDecision(id);
        sent = true;
      }
      const waiting = storedDecisions().filter((entry) => entry.until);
      const known = decisionsSeen;
      decisionsSeen = new Map(waiting.map((entry) => [decisionKey(entry), known.get(decisionKey(entry)) ?? performance.now()]));
      const next = Math.min(...waiting.map((entry) => entry.until));
      // A clock set back must not hold a decision for longer than the delay itself.
      if (Number.isFinite(next)) state.decisionTimer = setTimeout(releaseDecisions, Math.min(Math.max(next - Date.now(), 0), UNDO_DELAY) + 1000);
    } finally {
      state.sendingDecisions = false;
      if (sent) refresh({ quiet: true });
    }
  }

  // When this page first saw each waiting decision, on a clock that nobody sets.
  let decisionsSeen = new Map();
  const decisionKey = (entry) => `${entry.id}:${entry.until}`;
  const delayOver = (entry) => entry.until <= Date.now() || performance.now() - decisionsSeen.get(decisionKey(entry)) >= UNDO_DELAY;

  // The delay of a page that died (crash, battery) is over: its decision may go. A cancelled one is no longer stored, and
  // one whose own delay still runs waits for the next turn: another window may still cancel it.
  function releaseDecisions() {
    writeDecisions(storedDecisions().map((entry) => (entry.id === state.pendingAction?.id || !delayOver(entry) ? entry : { ...entry, until: 0 })));
    sendStoredDecisions();
  }

  // Today and Tâches: hide the row, wait UNDO_DELAY, then send. "Annuler" in the toast cancels.
  function deferTaskAction(id, action) {
    commitPendingAction();
    const task = state.taskIndex.get(id);
    const entry = { id, action, until: Date.now() + UNDO_DELAY, before: task ? taskStamp(task) : null };
    storeDecision(entry);
    state.pendingAction = { id, action, entry, timer: setTimeout(() => commitPendingAction(), UNDO_DELAY) };
    const rows = action === "complete" ? document.querySelectorAll(`#pageView .task-row[data-task-id="${id}"]`) : [];
    rows.forEach((row) => {
      row.classList.add("is-completing");
      row.querySelector("button.task-mark")?.classList.add("is-popping");
    });
    if (rows.length) setTimeout(hidePendingRows, 250); // lets the check pop and the row fade (--dur) before it goes
    else hidePendingRows();
    toast(TASK_MESSAGES[action], {
      label: "Annuler",
      run: () => {
        // Past the delay another window may have sent it, even if this page's timer is late (the computer slept).
        if (state.pendingAction?.id !== id || Date.now() >= state.pendingAction.entry.until) {
          toast("Trop tard : l’action est déjà envoyée.");
          return;
        }
        clearTimeout(state.pendingAction.timer);
        state.pendingAction = null;
        forgetDecision(id);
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
      toast(`Rappel : ${updated?.remind_at ? formatDate(updated.remind_at, { weekday: "long" }) : button.textContent}.`);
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

  function dueShortcuts(target, { none = true } = {}) {
    const monday = startOfDay((8 - new Date().getDay()) % 7 || 7);
    return `<div class="due-shortcuts" data-due-target="${target}">
      <button type="button" data-date="${localDateTimeValue(startOfDay(0)).slice(0, 10)}">Aujourd’hui</button>
      <button type="button" data-date="${localDateTimeValue(startOfDay(1)).slice(0, 10)}">Demain</button>
      <button type="button" data-date="${localDateTimeValue(monday).slice(0, 10)}">Lundi</button>
      <button type="button" data-date="${localDateTimeValue(startOfDay(7)).slice(0, 10)}">+1 semaine</button>
      ${none ? '<button type="button" data-date="">Sans date</button>' : ""}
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
        <button class="btn btn-icon btn-quiet" type="button" data-close aria-label="Fermer">${icons.close}<span>Fermer</span></button>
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
  const editorDanger = (buttons) => (buttons ? `<details class="row-more sheet-danger"><summary>${icons.more}<span>Retirer ou supprimer</span></summary><div class="move-menu-list">${buttons}</div></details>` : "");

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
    const sheet = editorSheet({
      id: "taskSheet",
      kind: "task",
      status: `${originChip(task, "task")}${taskTag(task)}${task.managed_by_source ? '<span class="tag is-quiet">Importée d’une source</span>' : ""}`,
      title: `<label class="visually-hidden" for="taskSheetTitle">Titre</label>
          <textarea id="taskSheetTitle" name="title" rows="1" maxlength="240" class="sheet-title" ${editable ? "" : "readonly"}>${esc(task.title)}</textarea>`,
      body: `
        ${editable ? "" : '<p class="field-hint">Cette tâche est terminée ou retirée : ses détails sont en lecture seule.</p>'}
        <section class="sheet-section">
          <h3>Échéance</h3>
          <div class="form-grid">
            <label class="form-field">Date<input name="due_date" type="date" value="${dateInputValue(task.due_at)}" ${editable ? "" : "disabled"}></label>
            <label class="form-field">Heure (facultative)<input name="due_time" type="time" value="${task.due_all_day ? "" : timeInputValue(task.due_at)}" ${editable ? "" : "disabled"}></label>
          </div>
          ${editable ? dueShortcuts("sheet") : ""}
          ${editable ? `<div class="snooze-row" aria-label="Me rappeler plus tard"><span class="agenda-tasks-label">Me rappeler</span>${[["1h", "Dans 1 h"], ["evening", "Ce soir 18:00"], ["tomorrow", "Demain 08:00"], ["monday", "Lundi 08:00"]].map(([preset, label]) => `<button type="button" data-snooze="${preset}">${label}</button>`).join("")}</div>` : ""}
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
      `,
      foot: `
        <div class="sheet-foot-main">
          ${editable ? `<button class="btn" type="button" data-sheet-action="complete">${icons.check}<span>Terminée</span></button>` : `<button class="btn" type="button" data-sheet-action="reopen">${icons.sync}<span>Rouvrir</span></button>`}
          ${editable && isOverdue(task) ? '<button class="btn" type="button" data-sheet-action="keep_overdue">Garder en retard</button><button class="btn btn-quiet" type="button" data-sheet-reschedule>Reporter</button>' : ""}
        </div>
        ${editorDanger(`${editable ? '<button type="button" class="task-dismiss" data-sheet-action="dismiss">Retirer de Helvyx<small>La source reste intacte.</small></button>' : ""}
          <button type="button" class="source-remove" data-sheet-action="delete">Mettre à la corbeille<small>Restaurable pendant 30 jours.</small></button>`)}
      `,
    });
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
        toast(`Rappel : ${updated?.remind_at ? formatDate(updated.remind_at, { weekday: "long" }) : button.textContent}.`);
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
    sheet.addEventListener("close", async () => {
      await saving;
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
    // "pas urgent", "non urgent", "pas très urgent" keep their words. One "!" alone is French punctuation: it stays too.
    take(/(?<!\s(?:pas|non|peu)(?:\s+(?:très|trop|si|vraiment))?\s*)\s(?:urgent!*|!{2,})[,;:?.]*(?=\s)/gi, () => urge(3));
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
        errorBox.textContent = parsed.impossible ? `« ${parsed.impossible} » n’existe pas. La tâche sera ajoutée sans date.` : "";
      }
      if (!touched.has("priority")) form.querySelector(`[name="priority"][value="${parsed.priority ?? 0}"]`).checked = true;
      if (!touched.has("category")) form.elements.category.value = categoryFromTag || "";
      preview.innerHTML = quick.value.trim() ? quickPreview(parsed, categoryFromTag) : "";
      return parsed;
    };
    quick.addEventListener("input", () => { errorBox.textContent = ""; update(); });
    form.querySelectorAll('[name="due_date"], [name="due_time"]').forEach((field) => field.addEventListener("input", () => { touched.add("due"); errorBox.textContent = ""; }));
    form.querySelectorAll('[name="priority"]').forEach((field) => field.addEventListener("change", () => touched.add("priority")));
    form.elements.category.addEventListener("input", () => touched.add("category"));
    form.querySelectorAll(".due-shortcuts button").forEach((button) => button.addEventListener("click", () => {
      touched.add("due");
      errorBox.textContent = "";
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

  // DESIGN.md data palette: one hue per calendar, manual events are one calendar too. The filter is the legend.
  const CALENDAR_HUES = [185, 22, 42, 285, 205, 150];
  // The calendar's chosen colour (Réglages) wins over its automatic one; a manual event colour wins over both.
  function eventHue(event) {
    return hexHue(event.color) ?? calendarHue(calendarKey(event), event.source_color);
  }

  const hueGap = (a, b) => Math.min(Math.abs(a - b), 360 - Math.abs(a - b));
  // Colours saved before the palette changed (e.g. 350) map to the nearest swatch on the hue circle.
  function nearestCalendarHue(hue) {
    if (hue == null) return null;
    return CALENDAR_HUES.reduce((best, candidate) => (hueGap(candidate, hue) < hueGap(best, hue) ? candidate : best));
  }

  // Automatic colours keep clear of each other and of the chosen ones, in the order of the sources. A chosen colour never moves.
  function automaticHues() {
    const names = calendarNames();
    const keys = Object.keys(names).sort((a, b) => a - b);
    const taken = keys.map((key) => nearestCalendarHue(names[key].color)).filter((hue) => hue != null);
    const hues = {};
    for (const key of ["manual", ...keys.filter((entry) => names[entry].color == null)]) {
      const room = (hue) => Math.min(...taken.map((other) => hueGap(hue, other)));
      const choices = [key === "manual" ? 285 : CALENDAR_HUES[Number(key) % CALENDAR_HUES.length], ...CALENDAR_HUES, 95, 245, 325];
      hues[key] = choices.find((hue) => room(hue) >= 30) ?? choices.reduce((best, hue) => (room(hue) > room(best) ? hue : best));
      taken.push(hues[key]);
    }
    return hues;
  }

  function calendarHue(key, color = null) {
    return nearestCalendarHue(color) ?? automaticHues()[key] ?? CALENDAR_HUES[Number(key) % CALENDAR_HUES.length];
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
    const item = "flex min-h-11 flex-none items-center gap-2 rounded-ctl bg-card px-3 type-small";
    return `<fieldset class="calendar-filters m-0 mb-4 min-w-0 border-0 p-0"><legend class="visually-hidden">Agendas affichés, avec leur couleur</legend>
      <div class="flex flex-wrap gap-2 max-tablet:flex-nowrap max-tablet:overflow-x-auto">${calendars.map((calendar) => `<label class="calendar-filter ${item} cursor-pointer text-ink has-[:focus-visible]:outline-2 has-[:focus-visible]:-outline-offset-2 has-[:focus-visible]:outline-ink" style="--hue:${calendar.hue}"><input class="m-0 size-5 min-h-0 p-0" type="checkbox" value="${esc(calendar.key)}" ${hidden.has(calendar.key) ? "" : "checked"} onchange="HelvyxUI.toggleCalendar(this)"><span class="dot"></span><span>${esc(calendar.name)}</span></label>`).join("")}<span class="${item} text-ink2"><span class="ring-dot"></span>Tâches</span></div>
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
    const end = occEnd(event) ? new Date(occEnd(event)).getTime() : event.all_day ? addDays(new Date(start), 1).getTime() : start;
    // An end at midnight belongs to the day before. An event without a length is on the day it starts.
    return start < dayEnd && (end > dayStart || start >= dayStart);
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

  // The hours of an event, as said on `day`: a later day than its first only says when it ends.
  function eventTime(event, day = occStart(event)) {
    const shortDay = (date) => new Intl.DateTimeFormat("fr-CH", { weekday: "short", day: "numeric", month: "short" }).format(date);
    const start = new Date(occStart(event));
    const end = occEnd(event) ? new Date(occEnd(event)) : null;
    if (event.all_day) {
      const lastDay = end && addDays(end, -1);
      return lastDay && !sameDay(lastDay, start) ? `Jusqu’au ${shortDay(lastDay)}` : "Journée";
    }
    // An end at 00:00 is midnight of the day before.
    const midnight = end && end.getTime() === startOfLocalDay(end).getTime();
    const lastDay = end && (midnight ? addDays(end, -1) : end);
    const until = midnight ? "minuit" : timeLabel(end);
    if (!sameDay(start, day)) return sameDay(lastDay, day) ? `jusqu’à ${until}` : `Jusqu’au ${shortDay(lastDay)} ${until}`;
    if (end - start >= 86400000) return `${timeLabel(start)}, jusqu’au ${shortDay(lastDay)} ${until}`;
    return `${timeLabel(start)}${end ? `–${timeLabel(end)}` : ""}`;
  }

  function eventCard(event, linkedItems, day) {
    const linked = event.item_id && linkedItems.has(event.item_id);
    const undecided = state.pastEventIds.has(Number(event.id));
    const past = !undecided && new Date(occEnd(event) || (event.all_day ? addDays(new Date(occStart(event)), 1) : occStart(event))).getTime() < Date.now();
    const soft = past || event.hidden;
    const about = [event.location, event.source_name || event.category].filter(Boolean).join(" · "); // a manual event says so in its origin
    const flags = `${undecided ? '<span class="font-semibold text-rub">À décider</span>' : ""}${originChip(event, "event")}${event.hidden ? "<span>Masqué</span>" : ""}${linked ? "<span>Tâche liée</span>" : ""}`;
    return `<article data-pattern="${categoryPattern("meeting", event.category)}" class="event-card m-0 min-w-0 rounded-event p-0 ${soft ? "is-past tint-past" : "tint"}" style="--hue:${eventHue(event)}" data-event-id="${Number(event.id)}">
      <button class="event-card-main block min-h-11 w-full rounded-event border-0 bg-transparent px-2 pt-2 pb-1 text-start text-ink" type="button" onclick="HelvyxUI.openEventDialog(${Number(event.id)})">
        <span class="event-card-time flex items-start gap-1.5 type-meta text-ink2 [&_svg]:mt-0.5 [&_svg]:size-3.5 [&_svg]:flex-none"><span class="dot mt-[5px]"></span><time datetime="${esc(occStart(event))}">${eventTime(event, day)}</time>${event.recurring ? `<span class="visually-hidden"> (répété)</span>${icons.sync}` : ""}${event.reminder_minutes != null ? `<span class="visually-hidden"> (rappel)</span>${icons.bell}` : ""}</span>
        <span class="event-card-title block type-title leading-5 wrap-anywhere ${soft ? "text-ink2" : "font-semibold"}">${esc(event.title)}</span>
        ${about ? `<span class="event-card-meta block type-meta text-ink2 wrap-anywhere">${esc(about)}</span>` : ""}
        ${event.note ? `<span class="event-card-note block type-meta text-ink2 wrap-anywhere">${esc(event.note)}</span>` : ""}
      </button>
      <span class="event-card-flags flex flex-wrap gap-x-2.5 px-2 pb-2 type-meta text-ink2">${flags}</span>
    </article>`;
  }

  function agendaTaskChip(task) {
    const late = isOverdue(task);
    const done = task.status === "done";
    const facts = [late ? "à décider" : done ? "terminée" : "", task.due_at && !task.due_all_day ? `<time datetime="${esc(task.due_at)}">${timeLabel(task.due_at)}</time>` : ""].filter(Boolean).join(" · ");
    return `<button class="agenda-task group/task flex min-h-11 w-full items-start gap-2 rounded-event border-0 bg-up px-2 py-2 text-start [.is-today_&]:bg-card ${late ? "is-overdue text-rub" : done ? "text-ink2" : "text-ink"}" type="button" onclick="HelvyxUI.openTaskDetail(${Number(task.id)})">
      <span class="ring-dot mt-1.5"></span><span class="min-w-0"><span class="block type-small font-medium wrap-anywhere group-hover/task:underline ${done ? "line-through" : ""}">${esc(task.title)}</span>${facts ? `<span class="block type-meta ${late ? "font-semibold" : "text-ink2"}">${facts}</span>` : ""}</span>
    </button>`;
  }

  async function viewCalendar(seq = state.refreshSeq) {
    const page = document.getElementById("pageView");
    showSkeleton(page, "Chargement de l’agenda");
    if (state.focusEvent) {
      const target = await optionalApi(`/api/events/${state.focusEvent}`);
      if (target && target.id) state.agendaDay = startOfLocalDay(new Date(occStart(target))).toISOString();
    }
    const mode = state.agendaMode || readPref("agenda-mode", window.matchMedia("(min-width: 1100px)").matches ? "week" : "list");
    state.agendaMode = mode;
    const inMonth = mode === "month";
    const inDay = mode === "day";
    const chosen = agendaDay();
    // Mois shows whole weeks, so the days around the month too.
    const weekStart = inDay ? chosen : mondayOf(inMonth ? new Date(chosen.getFullYear(), chosen.getMonth(), 1) : chosen);
    const weekEnd = inMonth ? addDays(mondayOf(new Date(chosen.getFullYear(), chosen.getMonth() + 1, 0)), 7) : addDays(weekStart, inDay ? 1 : 7);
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
    const calendars = calendarFilters(events); // first: it learns the calendars, which the automatic colours need
    const showHidden = state.agendaShowHidden;
    const inWeek = (value) => { const time = new Date(value).getTime(); return time >= weekStart.getTime() && time < weekEnd.getTime(); };
    const weekEvents = visibleEvents(events).filter((event) => !event.archived && (showHidden || !event.hidden))
      .sort((a, b) => (Number(b.all_day) - Number(a.all_day)) || String(occStart(a)).localeCompare(String(occStart(b))));
    const hiddenCount = events.filter((event) => event.hidden && inWeek(occStart(event))).length;
    const weekTasks = tasks.filter((task) => (task.status === "open" || task.status === "late" || task.status === "done") && task.due_at && inWeek(task.due_at));
    const days = [...Array(Math.round((weekEnd - weekStart) / 86400000))].map((_, index) => addDays(weekStart, index));
    const today = startOfLocalDay(new Date()).getTime();
    const dayHtml = (day) => {
      const dayEvents = weekEvents.filter((event) => eventOnDay(event, day));
      const dayTasks = weekTasks.filter((task) => sameDay(task.due_at, day));
      const isToday = day.getTime() === today;
      const weekday = new Intl.DateTimeFormat("fr-CH", { weekday: "long" }).format(day);
      if (mode === "list" && !dayEvents.length && !dayTasks.length && !isToday) return "";
      const number = `<span class="agenda-day-num font-display text-[24px]/7 font-medium ${isToday ? "rounded-small bg-fill px-1.5 text-fill-ink" : ""}">${day.getDate()}</span>`;
      const name = `<span class="agenda-day-name type-meta text-ink2">${esc(mode === "week" ? weekday.slice(0, 3) : weekday)}${isToday ? "," : ""}</span>${isToday ? '<span class="type-meta text-ink2">aujourd’hui</span>' : ""}`;
      return `<section class="agenda-day grid min-w-0 grid-cols-[minmax(0,1fr)] content-start gap-1.5 rounded-card p-2 ${mode === "week" ? "tablet:min-h-80" : ""} ${isToday ? "is-today bg-up" : "bg-card"}" id="agenda-day-${day.getDay() || 7}" aria-label="${esc(formatDay(day))}">
        <h2 class="agenda-day-head m-0 flex min-w-0 flex-wrap items-baseline gap-x-1.5 px-0.5 pb-1">${number}${name}</h2>
        ${dayEvents.map((event) => eventCard(event, linkedItems, day)).join("")}${dayTasks.map(agendaTaskChip).join("")}
        ${!dayEvents.length && !dayTasks.length ? '<p class="m-0 px-1 type-meta text-ink2">Rien de prévu.</p>' : ""}
      </section>`;
    };
    const fmt = (date, options) => new Intl.DateTimeFormat("fr-CH", options).format(date);
    const title = inDay ? `${capitalize(formatDay(chosen))} ${chosen.getFullYear()}` : inMonth ? capitalize(fmt(chosen, { month: "long", year: "numeric" })) : `Semaine du ${fmt(weekStart, { day: "numeric", month: "short" })} au ${fmt(addDays(weekStart, 6), { day: "numeric", month: "short" })}`;
    const views = [["day", "Jour", "calendar"], ["week", "Semaine", "calendar"], ["month", "Mois", "calendar"], ["list", "Liste", "tasks"]];
    const soft = "rounded-ctl border-0 bg-card hover:bg-up";
    const actions = `<div class="segmented agenda-views gap-1 rounded-card border-0 bg-card p-1" role="group" aria-label="Affichage">${views.map(([key, label, icon]) => `
        <button class="rounded-ctl text-ink2 hover:text-ink aria-pressed:bg-up aria-pressed:font-semibold aria-pressed:text-ink" type="button" aria-pressed="${mode === key}" onclick="HelvyxUI.setAgendaMode('${key}')">${icons[icon]}<span>${label}</span></button>`).join("")}
      </div>
      ${caps.write ? `<button class="btn new-task-action ${soft}" type="button" onclick="HelvyxUI.openEventDialog()">${icons.add}<span>Nouvel événement</span></button>` : ""}`;
    // Phone: this week starts at today, the days before are one tap away.
    const past = PHONE.matches ? days.filter((day) => day.getTime() < today && days.at(-1).getTime() >= today) : [];
    const pastDays = past.map(dayHtml).join("");
    const body = `${pastDays ? `<details class="past-days"><summary>Jours passés</summary><div class="grid gap-2 pt-2">${pastDays}</div></details>` : ""}${days.slice(past.length).map(dayHtml).join("")}`;
    const chips = `<nav class="agenda-chips mb-3 grid grid-cols-[repeat(7,minmax(44px,1fr))] gap-1 overflow-x-auto tablet:hidden" aria-label="Jours de la semaine">${days.map((day, index) => {
      const isToday = day.getTime() === today;
      const name = new Intl.DateTimeFormat("fr-CH", { weekday: "short" }).format(day).replace(".", "");
      return `<button type="button" class="agenda-chip grid min-h-11 min-w-0 focus-visible:-outline-offset-3 justify-items-center gap-0.5 rounded-ctl border-0 bg-card px-0.5 py-1.5 text-ink2" aria-label="${esc(capitalize(name))} ${day.getDate()}" onclick="const day = document.getElementById('agenda-day-${day.getDay() || 7}'); day?.closest('details')?.setAttribute('open', ''); day?.scrollIntoView({ block: 'start', behavior: 'smooth' })"><span class="type-meta">${esc(name)}</span><strong class="font-display text-[18px]/6 font-medium ${isToday ? "rounded-small bg-fill px-1.5 text-fill-ink" : "text-ink"}">${day.getDate()}</strong></button>`;
    }).join("")}</nav>`;
    const weekInRange = events.filter((event) => inWeek(occStart(event)));
    const allCalendarsHidden = hiddenCalendars().size > 0 && weekInRange.length > 0 && !visibleEvents(weekInRange).length && !weekTasks.length;
    if (seq !== state.refreshSeq) return; // a newer refresh owns the page
    const [before, now, after] = inDay ? ["Jour précédent", "Aujourd’hui", "Jour suivant"] : inMonth ? ["Mois précédent", "Ce mois", "Mois suivant"] : ["Semaine précédente", "Cette semaine", "Semaine suivante"];
    const shown = inMonth ? monthGrid(days, chosen, weekEvents, weekTasks) : inDay ? dayGrid(chosen, weekEvents, weekTasks, linkedItems) : body;
    page.innerHTML = `${pageHeader("Agenda", `Rendez-vous et échéances ${inDay ? "du jour" : inMonth ? "du mois" : "de la semaine"}. Transforme un événement en tâche quand une action est nécessaire.`, actions)}
      <div class="agenda-toolbar mb-3 flex flex-wrap items-center gap-x-5 gap-y-2">
        ${inDay && state.agendaFrom ? `<button class="btn agenda-back ${soft}" type="button" onclick="HelvyxUI.backToMonth()">${icons.chevronLeft}<span>Retour au mois</span></button>` : ""}
        <div class="agenda-nav flex items-center gap-2">
          <button class="btn btn-icon ${soft}" type="button" onclick="HelvyxUI.shiftAgenda(-1)" aria-label="${before}">${icons.chevronLeft}<span>${before}</span></button>
          <button class="btn ${soft}" type="button" onclick="HelvyxUI.shiftAgenda(0)">${now}</button>
          <button class="btn btn-icon ${soft}" type="button" onclick="HelvyxUI.shiftAgenda(1)" aria-label="${after}">${icons.chevronRight}<span>${after}</span></button>
        </div>
        <h2 class="agenda-title m-0 type-h3" tabindex="-1">${esc(title)}</h2>
        ${hiddenCount ? `<label class="switch"><input type="checkbox" role="switch" ${showHidden ? "checked" : ""} onchange="HelvyxUI.toggleHiddenEvents(this.checked)"><span>Montrer ${plural(hiddenCount, "événement masqué", "événements masqués")}</span></label>` : ""}
      </div>
      ${calendarFilterBar(calendars)}
      ${inMonth || inDay ? "" : chips}
      <div class="agenda agenda-${mode} ${mode === "week" ? "grid gap-2 tablet:grid-cols-[repeat(4,minmax(0,1fr))] wide:grid-cols-[repeat(7,minmax(0,1fr))]" : mode === "list" ? "grid grid-cols-[repeat(auto-fill,minmax(min(100%,380px),1fr))] items-start gap-4" : ""}">${allCalendarsHidden ? `<section class="panel">${emptyHtml("Tous les agendas sont masqués.", "Affiche un agenda depuis le filtre ci-dessus pour voir ses événements.", "Tout afficher", () => showAllCalendars())}</section>` : shown || `<section class="panel">${emptyHtml("Rien de prévu cette semaine.", "Les calendriers Moodle et Outlook apparaissent après leur synchronisation.", "Ajouter une tâche", () => openTaskComposer())}</section>`}</div>`;
    hydrateMarkdown(page);
    rememberOpen(page, ".past-days", "pastDaysOpen");
    if (state.focusEvent) {
      const id = state.focusEvent;
      state.focusEvent = null;
      const card = document.querySelector(`#pageView [data-event-id="${id}"]`);
      card?.closest("details.past-days")?.setAttribute("open", "");
      if (card) highlightRow(card);
      openEventDialog(id);
    }
  }

  function shiftAgenda(direction) {
    const current = agendaDay();
    const mode = state.agendaMode;
    const next = mode === "month" ? new Date(current.getFullYear(), current.getMonth() + direction, 1) : mode === "day" ? addDays(current, direction) : addDays(mondayOf(current), direction * 7);
    const today = startOfLocalDay(new Date());
    // The month or the week of today opens on today, not on its first day.
    const isNow = direction === 0 || (mode === "month" ? next.getFullYear() === today.getFullYear() && next.getMonth() === today.getMonth() : sameDay(mode === "day" ? next : mondayOf(next), mode === "day" ? today : mondayOf(today)));
    state.agendaDay = isNow ? null : next.toISOString();
    // Quiet: the focus stays on the arrow, and the way back to the month stays in place.
    return refresh({ quiet: mode === "month" || mode === "day" }).then(() => { if (direction === 0) placeDay(); });
  }

  function agendaDay() {
    return startOfLocalDay(state.agendaDay ? new Date(state.agendaDay) : new Date());
  }

  // ---------- Agenda: Mois ----------
  // One week of the month: seven lists of slots. An event of several days keeps the same slot on each of them, so its rule
  // runs across the week; the other events and the tasks fill what is left. An empty slot is undefined.
  function monthWeek(days, events, tasks) {
    const cells = days.map(() => []);
    const singles = days.map(() => []);
    const covered = events.map((event) => ({ event, on: days.flatMap((day, index) => (eventOnDay(event, day) ? [index] : [])) })).filter(({ on }) => on.length);
    const isLong = ({ event, on }) => on.length > 1 || eventOnDay(event, addDays(days[0], -1)) || eventOnDay(event, addDays(days[6], 1));
    for (const { event, on } of covered.filter(isLong).sort((a, b) => a.on[0] - b.on[0] || b.on.length - a.on.length)) {
      let slot = 0;
      while (on.some((index) => cells[index][slot])) slot += 1;
      for (const index of on) {
        cells[index][slot] = { event, day: days[index], title: index === on[0], first: !eventOnDay(event, addDays(days[index], -1)), last: !eventOnDay(event, addDays(days[index], 1)) };
      }
    }
    for (const { event, on } of covered.filter((entry) => !isLong(entry))) singles[on[0]].push({ event });
    days.forEach((day, index) => {
      for (const task of tasks.filter((entry) => sameDay(entry.due_at, day))) singles[index].push({ task });
      for (const item of singles[index]) {
        let slot = 0;
        while (cells[index][slot]) slot += 1;
        cells[index][slot] = item;
      }
    });
    return cells;
  }

  function monthSlot(slot) {
    const line = "h-6 w-full min-w-0 items-center gap-1.5 rounded-small border-0 px-2 py-0 text-start type-meta";
    if (!slot) return '<li class="h-6" aria-hidden="true"></li>';
    const name = "min-w-0 flex-1 truncate group-hover:underline";
    if (slot.task) {
      const { task } = slot;
      const late = isOverdue(task);
      const time = task.due_all_day ? "" : ` à ${timeLabel(task.due_at)}`;
      return `<li><button type="button" class="group flex ${line} bg-up ${late ? "text-rub" : ""}" title="${esc(task.title)}" aria-label="Échéance${time} : ${esc(task.title)}${late ? ", à décider" : task.status === "done" ? ", terminée" : ""}" onclick="HelvyxUI.openTaskDetail(${Number(task.id)})"><span class="ring-dot"></span>${late ? '<span class="font-semibold">¶</span>' : ""}<span class="${name} ${task.status === "done" ? "text-ink2 line-through" : ""}">${esc(task.title)}</span></button></li>`;
    }
    const { event } = slot;
    const long = "first" in slot;
    const until = long && !event.all_day && slot.last && !slot.first ? eventTime(event, slot.day) : "";
    const time = event.all_day || (long && !slot.first) ? "" : timeLabel(occStart(event));
    const label = `${time ? `${time} ` : event.all_day && !long ? "Journée : " : ""}${event.title}${long ? `${slot.first ? ", premier jour" : slot.last ? `, dernier jour${until ? `, ${until}` : ""}` : ", suite"}` : ""}${event.recurring ? ", répété" : ""}`;
    // One bar: a part runs over the padding of its cell and into the gap, up to the edge of the grid.
    const bar = long ? `flex-1 ${slot.first ? "" : `rounded-s-none ${slot.day.getDay() === 1 ? "-ms-1.5" : "-ms-2.5"}`} ${slot.last ? "" : `rounded-e-none ${slot.day.getDay() === 0 ? "-me-1.5" : "-me-2.5"}`}` : "";
    return `<li class="${long ? "flex" : ""}"><button type="button" class="group flex ${line} tint ${bar}" style="--hue:${eventHue(event)}" title="${esc(event.title)}" aria-label="${esc(label)}" onclick="HelvyxUI.openEventDialog(${Number(event.id)})">${long && !slot.title ? "" : `<span class="dot"></span>${time ? `<time class="flex-none text-ink2 max-wide:hidden">${time}</time>` : ""}<span class="${name} font-semibold">${esc(event.title)}</span>`}${until ? `<span class="flex-none text-ink2 ${slot.title ? "max-wide:hidden" : ""}">${until}</span>` : ""}</button></li>`;
  }

  // PC: titles in the grid. Phone: one dot per entry. A day opens in the Jour view.
  function monthGrid(days, chosen, events, tasks) {
    const fmt = (date, options) => new Intl.DateTimeFormat("fr-CH", options).format(date);
    const now = new Date();
    const weeks = [];
    for (let index = 0; index < days.length; index += 7) weeks.push(days.slice(index, index + 7));
    // The weeks share the height of the window: a tall screen shows more lines before « et N autres ».
    const row = Math.max(120, Math.floor((window.innerHeight - 470) / weeks.length));
    const lines = Math.floor((row - 36) / 28) + 1;
    const cell = (day, slots) => {
      const items = slots.filter(Boolean);
      const visible = slots.length > lines ? slots.slice(0, lines - 1) : slots;
      const more = items.length - visible.filter(Boolean).length;
      const isToday = sameDay(day, now);
      const eventCount = items.filter((item) => item.event).length;
      const late = items.filter((item) => item.task && isOverdue(item.task)).length;
      const facts = [eventCount ? plural(eventCount, "événement") : "", items.length - eventCount ? plural(items.length - eventCount, "échéance") : "", late ? `${late} à décider` : ""].filter(Boolean).join(", ");
      const outside = day.getMonth() !== chosen.getMonth();
      return `<td class="rounded-ctl p-0 align-top ${isToday ? "bg-up" : outside ? "" : "bg-card"}">
        <button type="button" class="month-day group flex focus-visible:-outline-offset-3 min-h-8 w-full items-center gap-2 rounded-ctl border-0 bg-transparent px-1.5 pt-1.5 pb-1 text-start max-tablet:min-h-14 max-tablet:flex-col max-tablet:gap-1 max-tablet:px-0" data-day="${isoDate(day)}" tabindex="${sameDay(day, chosen) ? 0 : -1}" ${isToday ? 'aria-current="date"' : ""} aria-label="${esc(`${capitalize(formatDay(day))}${isToday ? ", aujourd’hui" : ""} : ${facts || "rien de prévu"}`)}" onclick="HelvyxUI.openAgendaDay('${isoDate(day)}')">
          <span class="min-w-7 px-1 text-center font-display text-[18px]/6 normal-nums group-hover:underline font-medium ${isToday ? "rounded-small bg-fill text-fill-ink" : outside ? "text-ink2" : ""}">${day.getDate()}</span>${day.getDate() === 1 ? `<span class="type-meta text-ink2 max-tablet:hidden">${esc(fmt(day, { month: "long" }))}</span>` : ""}
          <span class="flex h-2 items-center gap-1 tablet:hidden">${items.slice(0, 4).map((item) => (item.event ? `<i class="dot" style="--hue:${eventHue(item.event)}"></i>` : isOverdue(item.task) ? '<b class="type-meta leading-2 font-semibold text-rub">!</b>' : '<i class="ring-dot"></i>')).join("")}</span>
        </button>
        <ul class="m-0 grid list-none grid-cols-[minmax(0,1fr)] gap-1 p-0 px-1.5 pb-2 max-tablet:hidden">${Array.from(visible, monthSlot).join("")}${more > 0 ? `<li><button type="button" class="type-meta h-6 border-0 bg-transparent px-2 py-0 text-ink2 underline underline-offset-3 hover:text-ink" aria-label="et ${plural(more, "autre")}, ${esc(formatDay(day))}" onclick="HelvyxUI.openAgendaDay('${isoDate(day)}')">et ${plural(more, "autre")}</button></li>` : ""}</ul>
      </td>`;
    };
    return `<table class="-mx-1.5 w-[calc(100%+12px)] table-fixed border-separate border-spacing-1.5 max-tablet:-mx-1 max-tablet:w-[calc(100%+8px)] max-tablet:border-spacing-1" onkeydown="HelvyxUI.agendaMonthKey(event)">
        <caption class="visually-hidden">${esc(capitalize(fmt(chosen, { month: "long", year: "numeric" })))}. Flèches : jour. Entrée : ouvrir le jour. Page précédente et Page suivante : mois.</caption>
        <thead><tr>${days.slice(0, 7).map((day) => `<th scope="col" class="type-meta px-2 py-1 text-start text-ink2 max-tablet:px-0 max-tablet:text-center" abbr="${esc(fmt(day, { weekday: "long" }))}">${esc(capitalize(fmt(day, { weekday: "short" }).replace(".", "")))}</th>`).join("")}</tr></thead>
        <tbody>${weeks.map((week) => `<tr class="max-tablet:h-auto!" style="height:${row}px">${monthWeek(week, events, tasks).map((slots, index) => cell(week[index], slots)).join("")}</tr>`).join("")}</tbody>
      </table>`;
  }

  // ---------- Agenda: Jour ----------
  // What has hours goes in the grid, cut at midnight. Beside it, above it on the phone: whole days, due tasks and, today, what comes next.
  function dayGrid(day, events, tasks, linkedItems) {
    const HOUR = 56; // px
    const LOW = PHONE.matches ? 46 : 26; // px, the lowest block: with its gap, a touch target of 44 on the phone
    const from = day.getTime();
    const to = addDays(day, 1).getTime();
    const now = new Date();
    const isToday = sameDay(day, now);
    const minutes = (date) => date.getHours() * 60 + date.getMinutes(); // as the clock says, also when it changes
    const whole = [];
    const timed = [];
    for (const event of events) {
      const start = new Date(occStart(event)).getTime();
      const end = occEnd(event) ? new Date(occEnd(event)).getTime() : start;
      if (!eventOnDay(event, day)) continue;
      if (event.all_day || (start <= from && end >= to)) whole.push(event);
      else {
        const top = start <= from ? 0 : minutes(new Date(start));
        const bottom = end >= to ? 1440 : end <= start ? top + 30 : minutes(new Date(end));
        // Low blocks collide as they are drawn, not as they last. At the end of the day they move up.
        const height = Math.max((bottom - top) * HOUR / 60, LOW);
        const at = Math.min(top * HOUR / 60, 24 * HOUR - height);
        timed.push({ event, at, end: at + height });
      }
    }
    // Side by side: each block takes the first free column; a group of blocks that touch shares the width.
    timed.sort((a, b) => a.at - b.at || b.end - a.end);
    let group = [];
    let reach = 0;
    const close = () => { const columns = Math.max(...group.map((block) => block.column)) + 1; group.forEach((block) => { block.columns = columns; }); };
    for (const block of timed) {
      if (group.length && block.at >= reach) { close(); group = []; }
      const taken = new Set(group.filter((other) => other.end > block.at).map((other) => other.column));
      block.column = 0;
      while (taken.has(block.column)) block.column += 1;
      group.push(block);
      reach = Math.max(group.length > 1 ? reach : 0, block.end);
    }
    if (group.length) close();
    // 7 h to 21 h, and further when something is earlier or later.
    const first = Math.min(7, ...timed.map((block) => Math.floor(block.at / HOUR)), ...(isToday ? [now.getHours()] : []));
    const last = Math.max(21, ...timed.map((block) => Math.ceil(block.end / HOUR)), ...(isToday ? [now.getHours() + 1] : []));
    const y = (px) => px - first * HOUR;
    const blocks = timed.map(({ event, at, end, column, columns }) => {
      const undecided = state.pastEventIds.has(Number(event.id));
      const label = `${eventTime(event, day)} : ${event.title}${event.location ? `, ${event.location}` : ""}${event.recurring ? ", répété" : ""}${undecided ? ", à décider" : ""}${event.hidden ? ", masqué" : ""}`;
      const low = end - at < 46;
      const roomy = end - at >= 74;
      const past = !undecided && new Date(occEnd(event) || occStart(event)).getTime() < now.getTime();
      const time = `<span class="min-w-0 ${low ? "shrink-[99]" : ""} overflow-hidden text-ellipsis whitespace-nowrap type-meta text-ink2">${undecided ? '<span class="font-semibold text-rub">À décider · </span>' : ""}${esc(eventTime(event, day))}${event.location && !roomy ? ` · ${esc(event.location)}` : ""}</span>`;
      const title = `<span class="min-w-0 truncate ${low ? "type-small" : "type-title leading-5"} group-hover:underline ${past || event.hidden ? "text-ink2" : "font-semibold"}">${esc(event.title)}</span>`;
      return `<li class="absolute px-0.5 py-px" style="top:${y(at)}px;height:${end - at}px;left:${100 * column / columns}%;width:${100 / columns}%"><button type="button" class="day-event group flex size-full min-w-0 overflow-hidden rounded-event px-2.5 text-start text-ink ${past || event.hidden ? "tint-past" : "tint"} ${end - at < 56 ? "py-0.5" : "py-1.5"} ${low ? "items-center gap-2" : "flex-col items-stretch gap-0"} ${event.hidden ? "border border-dashed border-ink2" : "border-0"}" style="--hue:${eventHue(event)}" title="${esc(label)}" aria-label="${esc(label)}" data-event-id="${Number(event.id)}" onclick="HelvyxUI.openEventDialog(${Number(event.id)})">
        ${low ? `<span class="dot"></span>${title}${time}` : `<span class="flex min-w-0 items-center gap-1.5"><span class="dot"></span>${time}</span>${title}${event.location && roomy ? `<span class="min-w-0 overflow-hidden text-ellipsis whitespace-nowrap type-meta text-ink2">${esc(event.location)}</span>` : ""}`}
      </button></li>`;
    }).join("");
    const dues = tasks.filter((task) => sameDay(task.due_at, day));
    const next = isToday ? timed.map(({ event }) => event).filter((event) => new Date(occStart(event)) > now) : [];
    const part = (title, list) => (list.length ? `<section class="grid grid-cols-[minmax(0,1fr)] gap-1.5"><h3 class="m-0 mb-0.5 type-h3">${title}</h3>${list.join("")}</section>` : "");
    const card = (event) => eventCard(event, linkedItems, day);
    const side = part("Toute la journée", whole.map(card)) + part("À rendre ce jour", dues.map(agendaTaskChip)) + part("Ensuite", next.map(card));
    const nowAt = y(minutes(now) * HOUR / 60);
    return `<div class="grid grid-cols-[minmax(0,1fr)] items-start gap-4 ${side ? "tablet:grid-cols-[minmax(0,1fr)_300px] wide:grid-cols-[minmax(0,1fr)_360px]" : ""}">
      <div class="rounded-card bg-card p-4 max-tablet:px-2">
        ${timed.length || side ? "" : '<p class="m-0 mb-3 type-small text-ink2">Rien de prévu.</p>'}
        <section class="relative" data-hours="${isoDate(day)}" data-from="${first}" style="height:${(last - first) * HOUR}px" aria-label="Heure par heure">
          <div aria-hidden="true">${[...Array(last - first)].map((_, index) => `<div class="absolute inset-x-0 border-t border-soft" style="top:${index * HOUR}px">${isToday && Math.abs(nowAt - index * HOUR - 13) < 18 ? "" : `<span class="type-meta block w-12 pt-1 text-ink2">${String(first + index).padStart(2, "0")}:00</span>`}</div>`).join("")}</div>
          <ul class="absolute inset-y-0 end-0 start-14 m-0 list-none p-0">${blocks}</ul>
          ${isToday ? `<div class="day-now pointer-events-none absolute end-0 start-12 h-0.5 rounded-small bg-rub" style="top:${nowAt}px"><span class="absolute -start-1 -top-1 size-2.5 rounded-small bg-rub"></span><span class="type-meta absolute end-full -top-2 me-1.5 bg-card font-semibold text-rub"><span class="visually-hidden">Maintenant, </span>${timeLabel(now)}</span></div>` : ""}
        </section>
      </div>
      ${side ? `<aside class="day-whole grid grid-cols-[minmax(0,1fr)] gap-5 rounded-card bg-card p-4 max-tablet:order-first" aria-label="Le jour en bref">${side}</aside>` : ""}
    </div>`;
  }

  const setAgendaDay = (day) => { state.agendaDay = sameDay(day, new Date()) ? null : startOfLocalDay(day).toISOString(); };
  const focusMonthDay = (value) => document.querySelector(`#pageView [data-day="${value}"]`)?.focus();

  // A day opens at its date; today goes down to the present hour when that is out of sight.
  function placeDay() {
    const main = root.querySelector(".app-main");
    if (!main || state.agendaMode !== "day") return;
    main.scrollTop = 0;
    const now = document.querySelector("#pageView .day-now");
    const top = now ? now.getBoundingClientRect().top - main.getBoundingClientRect().top : 0;
    if (top > main.clientHeight * 0.75) main.scrollTop = top - main.clientHeight / 3;
  }

  // A day of the month opens in the Jour view. The view kept on the device stays Mois: Back returns to it.
  async function openAgendaDay(value) {
    setAgendaDay(new Date(`${value}T12:00:00`));
    state.agendaMode = "day";
    state.agendaFrom = "month";
    await refresh();
    placeDay();
    document.querySelector("#pageView .agenda-title")?.focus({ preventScroll: true });
  }

  async function backToMonth() {
    const value = isoDate(agendaDay());
    state.agendaMode = "month";
    state.agendaFrom = null;
    await refresh();
    focusMonthDay(value);
  }

  // Arrows move between days, Home and End to the ends of the week, Page Up and Page Down by month.
  async function agendaMonthKey(event) {
    const from = event.target.closest?.("[data-day]");
    if (!from || event.ctrlKey || event.metaKey || event.altKey) return;
    const day = new Date(`${from.dataset.day}T12:00:00`);
    const weekday = (day.getDay() + 6) % 7;
    const step = { ArrowLeft: -1, ArrowRight: 1, ArrowUp: -7, ArrowDown: 7, Home: -weekday, End: 6 - weekday }[event.key];
    const month = { PageUp: -1, PageDown: 1 }[event.key];
    if (step === undefined && !month) return;
    event.preventDefault();
    const last = month ? new Date(day.getFullYear(), day.getMonth() + month + 1, 0).getDate() : 0;
    const target = isoDate(month ? new Date(day.getFullYear(), day.getMonth() + month, Math.min(day.getDate(), last), 12) : addDays(day, step));
    const button = document.querySelector(`#pageView [data-day="${target}"]`);
    if (!button || month) {
      setAgendaDay(new Date(`${target}T12:00:00`));
      await refresh({ quiet: true });
      return focusMonthDay(target);
    }
    from.tabIndex = -1;
    button.tabIndex = 0;
    button.focus();
  }

  function setAgendaMode(mode) {
    state.agendaMode = mode;
    state.agendaFrom = null;
    writePref("agenda-mode", mode);
    refresh().then(placeDay);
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
    const base = state.agendaDay && creating ? new Date(state.agendaDay) : startOfDay(0);
    const start = event ? event.start_at : combineDue(isoDate(base), "10:00");
    const end = event?.end_at || (event ? null : combineDue(isoDate(base), "11:00"));
    const lastAllDay = event?.all_day && end ? isoDate(addDays(new Date(end), -1)) : "";
    const field = (label, html, wide = false) => `<label class="form-field${wide ? " is-wide" : ""}">${label}${html}</label>`;
    const color = event?.color || "";
    const status = event
      ? `${originChip(event, "event")}${editable ? "" : '<span class="tag is-quiet">Synchronisé</span>'}${event.recurring ? '<span class="tag is-quiet">Répété</span>' : ""}${event.hidden ? '<span class="tag is-quiet">Masqué</span>' : ""}`
      : '<span class="tag">Nouvel événement</span>';
    const dialog = editorSheet({
      id: "eventDialog",
      kind: "event",
      status,
      title: editable
        ? `<label class="visually-hidden" for="eventDialogTitle">Titre</label><textarea id="eventDialogTitle" name="title" rows="1" maxlength="200" required class="sheet-title" placeholder="Ex. Révision avec Léa">${esc(event?.title || "")}</textarea>`
        : `<h2 class="sheet-title" id="eventDialogTitle">${esc(event.title)}</h2>`,
      body: `
        ${editable ? "" : `<p class="field-hint">Synchronisé (${esc(event.category || "calendrier")}) : la source reste la référence. Tu peux le masquer, l’annoter, choisir un rappel et une couleur.</p>`}
        <section class="sheet-section">
          <h3>Quand</h3>
          ${editable ? `${field("Date", `<input name="date" type="date" value="${dateInputValue(start)}">`)}
          ${dueShortcuts("event", { none: false })}
          <label class="switch-field is-inline"><span>Journée entière</span><span class="switch"><input type="checkbox" role="switch" name="all_day" ${event?.all_day ? "checked" : ""}><span class="visually-hidden">Journée entière</span></span></label>
          <div class="form-grid">
            ${field("Début", `<input name="start" type="time" value="${event?.all_day ? "09:00" : timeInputValue(start)}">`)}
            ${field("Fin", `<input name="end" type="time" aria-describedby="eventEndDay" value="${end && !event?.all_day ? timeInputValue(end) : ""}">`)}
          </div>
          <p class="field-hint" id="eventEndDay" aria-live="polite"></p>
          <div class="due-shortcuts" aria-label="Durée">${[[30, "30 min"], [60, "1 h"], [90, "1 h 30"], [120, "2 h"]].map(([minutes, label]) => `<button type="button" data-duration="${minutes}">${label}</button>`).join("")}</div>
          <label class="form-field all-day-end" ${event?.all_day ? "" : "hidden"}>Dernier jour<input name="last_day" type="date" value="${lastAllDay}"></label>`
          : `<p class="event-summary">${icons.clock}${esc(relativeWhen({ ...event, start_at: occStart(event), end_at: occEnd(event) }, new Date()))}${event.location ? ` · ${icons.pin}${esc(event.location)}` : ""}</p>`}
        </section>
        ${editable ? `<section class="sheet-section">
          <div class="form-grid">
            ${field("Lieu", `<input name="location" maxlength="120" value="${esc(event?.location || "")}">`)}
            ${field("Catégorie", `<input name="category" maxlength="40" list="eventCategories" value="${esc(event?.category || "")}" placeholder="Sans catégorie" autocomplete="off">`)}
          </div>
          <datalist id="eventCategories">${allCategories().map((name) => `<option value="${esc(name)}">`).join("")}</datalist>
        </section>
        <section class="sheet-section">
          ${field("Répétition", `<select name="rrule">${EVENT_REPEAT.map(([value, label]) => `<option value="${value}" ${String(event?.rrule || "").split(";").slice(0, 1).join("") === value ? "selected" : ""}>${label}</option>`).join("")}${event?.rrule && !EVENT_REPEAT.some(([value]) => value === event.rrule) ? `<option value="${esc(event.rrule)}" selected>Personnalisée</option>` : ""}</select>`)}
        </section>
        <section class="sheet-section">
          ${field("Description", `<textarea name="description" rows="2" maxlength="2000">${esc(event?.description || "")}</textarea>`)}
        </section>` : ""}
        <section class="sheet-section">
          <div class="form-grid">
            ${field("Rappel", `<select name="reminder_minutes">${REMINDERS.map(([value, label]) => `<option value="${value}" ${String(event?.reminder_minutes ?? "") === value ? "selected" : ""}>${label}</option>`).join("")}</select>`)}
            <fieldset class="form-field color-field"><legend>Couleur</legend><div class="color-swatches">
              <label title="Automatique (catégorie)"><input type="radio" name="color" value="" ${color ? "" : "checked"}><span class="swatch is-auto">A</span></label>
              ${EVENT_COLORS.map((hex) => `<label title="${hex}"><input type="radio" name="color" value="${hex}" ${color.toLowerCase() === hex ? "checked" : ""}><span class="swatch" style="--swatch:${hex}"></span></label>`).join("")}
            </div></fieldset>
          </div>
        </section>
        <section class="sheet-section event-note-field">
          <div class="sheet-md-head"><h3>Note personnelle</h3>
            <div class="note-tabs" role="tablist" aria-label="Lire ou modifier la note"><button type="button" role="tab" data-note-tab="preview">Lire</button><button type="button" role="tab" data-note-tab="write">Modifier</button></div></div>
          <textarea name="note" rows="3" maxlength="1000" aria-label="Note personnelle" placeholder="Lieu, matériel, à préparer… (Markdown)">${esc(event?.note || "")}</textarea>
          <div class="obsidian-doc doc-rendered sheet-md-preview" data-note-preview></div>
        </section>
        ${event ? '<section class="sheet-section event-links" data-links aria-label="Documents et notes liés"></section>' : ""}
        <p class="form-error" role="alert"></p>`,
      foot: `
        <div class="sheet-foot-main">
          <button class="btn btn-primary" type="submit">${icons.check}<span>${creating ? "Ajouter" : "Enregistrer"}</span></button>
          ${event && !linked ? `<button class="btn" type="button" data-event-task>${icons.add}<span>Créer une tâche</span></button>` : ""}
        </div>
        ${editorDanger(event ? `${editable ? "" : `<button type="button" class="task-dismiss" data-event-hide>${event.hidden ? "Ne plus masquer" : "Masquer"}<small>Reste dans la source, caché dans Helvyx.</small></button>`}
          ${editable ? '<button type="button" class="source-remove" data-event-delete>Mettre à la corbeille<small>Restaurable pendant 30 jours.</small></button>' : ""}` : "")}`,
    });
    const form = dialog.querySelector("form");
    const errorBox = form.querySelector(".form-error");
    // An error is said where the user looks, also when the form is longer than the screen.
    new MutationObserver(() => { if (errorBox.textContent) errorBox.scrollIntoView({ block: "center" }); }).observe(errorBox, { childList: true });
    const allDay = form.elements.all_day;
    // Whole days between the start and the end of the event as it was opened, the night over midnight not counted.
    const clock = (value) => timeInputValue(value);
    let longDays = event && end && !event.all_day
      ? Math.max(0, Math.round((startOfLocalDay(new Date(end)) - startOfLocalDay(new Date(start))) / 86400000) - (clock(end) < clock(start) ? 1 : 0))
      : 0;
    // The day the event ends: the day it starts, or the next one when the end is earlier than the start.
    const endDay = () => {
      const { date, start: from, end: to } = form.elements;
      if (!date.value || !to.value) return date.value;
      return isoDate(addDays(new Date(`${date.value}T12:00:00`), longDays + (to.value < (from.value || "09:00") ? 1 : 0)));
    };
    const sayEndDay = () => {
      const last = allDay && !allDay.checked ? endDay() : "";
      const next = last && last !== form.elements.date.value;
      const text = next ? `Finit ${last === isoDate(addDays(new Date(`${form.elements.date.value}T12:00:00`), 1)) ? "le lendemain, " : "le "}${formatDay(new Date(`${last}T12:00:00`))}.` : "";
      const hint = form.querySelector("#eventEndDay");
      if (hint && hint.textContent !== text) hint.textContent = text;
    };
    const syncAllDay = () => {
      if (!allDay) return;
      form.elements.start.disabled = allDay.checked;
      form.elements.end.disabled = allDay.checked;
      form.querySelector(".all-day-end").hidden = !allDay.checked;
      sayEndDay();
    };
    allDay?.addEventListener("change", syncAllDay);
    syncAllDay();
    // Same quick picks as the task editor: a day, then a length that sets Fin from Début.
    dialog.querySelectorAll('[data-due-target="event"] button').forEach((button) => button.addEventListener("click", () => {
      form.elements.date.value = button.dataset.date;
      form.dataset.dirty = "1";
      sayEndDay();
    }));
    dialog.querySelectorAll("[data-duration]").forEach((button) => button.addEventListener("click", () => {
      if (allDay.checked) { allDay.checked = false; syncAllDay(); }
      const [hours, minutes] = (form.elements.start.value || "09:00").split(":").map(Number);
      longDays = 0;
      const endMinutes = (hours * 60 + minutes + Number(button.dataset.duration)) % 1440;
      form.elements.start.value ||= "09:00";
      form.elements.end.value = `${String(Math.floor(endMinutes / 60)).padStart(2, "0")}:${String(endMinutes % 60).padStart(2, "0")}`;
      form.dataset.dirty = "1";
      sayEndDay();
    }));
    form.addEventListener("input", () => { form.dataset.dirty = "1"; sayEndDay(); });
    const noteTab = bindEventNote(form);
    if (event) bindEventLinks(dialog, event);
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
        endAt = values.get("end") ? combineDue(endDay(), values.get("end")) : null;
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
    dialog.dispatchEvent(new Event("editor-shown"));
    noteTab(form.elements.note.value.trim() ? "preview" : "write");
    (form.elements.title || form.querySelector('[data-note-tab][aria-selected="true"]'))?.focus();
  }

  // Note of an event: rendered (Lire) or raw (Modifier). Returns the tab switcher.
  function bindEventNote(form) {
    const area = form.elements.note;
    const preview = form.querySelector("[data-note-preview]");
    const show = async (tab) => {
      form.querySelectorAll("[data-note-tab]").forEach((button) => button.setAttribute("aria-selected", String(button.dataset.noteTab === tab)));
      area.hidden = tab !== "write";
      preview.hidden = tab !== "preview";
      if (tab !== "preview") return;
      const source = area.value;
      if (!source.trim()) return void (preview.innerHTML = '<p class="panel-description">Pas encore de note.</p>');
      preview.textContent = source;
      try {
        const { html } = await api("/api/notes/render", { method: "POST", body: JSON.stringify({ body_md: source }) });
        if (area.value === source) preview.innerHTML = html;
      } catch { /* the plain text stays */ }
    };
    form.querySelectorAll("[data-note-tab]").forEach((button) => button.addEventListener("click", () => show(button.dataset.noteTab)));
    return show;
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
      box.innerHTML = `<h3 class="panel-title">Documents &amp; Notes liés</h3>
        <div class="link-chips">${detail.linked_notes.map((note) => linkChip("note", note.id, note.title)).join("")}${linked.map((doc) => {
          const name = doc.filename || doc.title;
          return `<span class="link-chip">${icons.documents}<span role="link" tabindex="0" data-chip="doc:${Number(doc.id)}">${esc(name)}</span><button type="button" data-detach="${Number(doc.id)}" aria-label="Détacher « ${esc(name)} »" title="Détacher">${icons.close}</button></span>`;
        }).join("")}${detail.linked_notes.length || linked.length ? "" : '<span class="panel-description">Rien de lié pour l’instant.</span>'}</div>
        <div class="settings-actions">
          ${free.length ? `<select data-pick aria-label="Document à lier"><option value="">Choisir un document…</option>${free.map((doc) => `<option value="${Number(doc.id)}">${esc(doc.title)}</option>`).join("")}</select>
          <button type="button" class="btn btn-small" data-attach>Lier un document</button>` : ""}
          <button type="button" class="btn btn-small" data-new-note>${icons.add}<span>Créer une note liée</span></button>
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
          if (!picked) return toast("Choisis d’abord un document.");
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
    // On screen the rows are grouped by source, so "next" is read from the page: the first row left after the last one treated.
    const rows = [...document.querySelectorAll(".inbox-row")].map((row) => Number(row.dataset.id));
    const last = rows.findLastIndex((id) => ids.includes(id));
    const next = rows.slice(last + 1)[0] ?? rows.filter((id) => !ids.includes(id)).at(-1);
    try {
      await api("/api/inbox/action", { method: "POST", body: JSON.stringify({ ids, action, ...extra }) });
      // Keep the cursor where it was: the next item slides into place.
      inbox.selected.clear();
      inbox.active = inboxWide() ? next ?? null : null;
      document.querySelector("dialog.inbox-sheet")?.remove();
      const undo = meta.undo ? { label: "Annuler", run: async () => {
        try { await api("/api/inbox/action", { method: "POST", body: JSON.stringify({ ids, action: "restore" }) }); await refresh(); } catch (failure) { toast(failure.message); }
      } } : null;
      toast(ids.length > 1 ? `${meta.done.replace(/\.$/, "")} (${ids.length}).` : meta.done, undo);
      await refresh();
      // The list was drawn again: the keyboard goes on from the next row, or from the page when nothing is left.
      if (state.view === "inbox" && !document.querySelector("dialog[open]")) (document.querySelector(`.inbox-row[data-id="${next}"] .inbox-open`) || document.getElementById("pageView"))?.focus();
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
        <button class="btn" type="button" data-act="task">Créer une tâche</button>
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
          <button class="btn" type="button" data-act="task">Créer une tâche</button>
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
      body.innerHTML = `${note}<div class="obsidian-doc doc-rendered">${view.html || ""}</div>`;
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
  // case-insensitive) and the workspace opens it. Unknown names get a short message.
  async function openWikilink(name) {
    const { match } = await api(`/api/links/resolve?name=${encodeURIComponent(name)}`);
    if (!match) return toast(`Pas de note ni de document « ${name} ».`);
    openKnowledge(match.kind === "note" ? "note" : "doc", match.id);
  }

  // Opens one note or document in the unified workspace, with filters cleared so it is in the list.
  function openKnowledge(type, id) {
    notesUI.active = type === "note" ? id : null;
    notesUI.doc = type === "doc" ? id : null;
    notesUI.q = "";
    notesUI.tag = "";
    notesUI.category = "";
    notesUI.tab = "preview";
    navigate(type === "note" ? "notes" : "documents");
  }
  const openDocument = (id) => openKnowledge("doc", Number(id));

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
  }

  // ---------- Notes: Markdown editor, preview, tags, pin, search (#26) ----------
  // The list is on the left; the open note on the right (phone: one or the other). Edits save by themselves.
  const notesUI = { notes: [], tags: [], active: null, q: "", tag: "", sort: "updated", settings: { sort: "updated", template: "" }, saveTimer: null, previewTimer: null, drafts: new Map(), server: new Map(), saves: new Map(), clock: 0, listed: 0, base: null, retries: 0, tagError: "", tab: "preview", filter: "all", category: "", doc: null, docs: [], events: [] };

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
      <p class="m-0"><strong>Un autre texte non enregistré de cette note attend.</strong></p>
      <details><summary class="min-h-11 content-center underline">Le voir</summary><h3 class="m-0">${esc(waiting.title)}</h3><p class="m-0 max-h-60 overflow-auto whitespace-pre-wrap" tabindex="0">${esc(waiting.body_md || "Note vide")}</p><p class="field-hint">Il sera repris quand tu fermeras cette note.</p></details>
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
      const name = document.querySelector(`.note-row[data-id="${id}"] .note-row-name`);
      if (name) name.textContent = saved.title;
    }
    if ("event_id" in patch) paintNoteChips(notesUI.notes[at]);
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
      if (!note) throw Object.assign(new Error("Cette note n’existe plus."), { status: 404 });
      const verdict = judgeDraft(draft, note);
      if (verdict === "saved") return note;
      if (verdict === "conflict") throw Object.assign(new Error("La note a changé ailleurs."), { status: 409, conflict: note });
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
            toast("Cette note avait été supprimée ailleurs : ton texte est dans une nouvelle note.");
            return null;
          } catch (cause) { return cause; }
        }
        if (!noteRefused(failure) || failure.status === 409) { retry = retry || failure; continue; }
        // Say it once and keep the text on screen and on the device; repeating the same request cannot succeed.
        if ("title" in patch || "body_md" in patch) draft.refused = true;
        else for (const key of keys) delete draft.patch[key];
        if (Object.keys(draft.patch).length) storeDraft(draft);
        else dropDraft(id);
        setNoteStatus(id, "Non enregistré");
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
      setNoteStatus(draft.id, "Enregistrement…");
      notesUI.lastRefused = null;
      const failure = await saveDraft(draft, keepalive);
      if (failure) {
        retry = retry || failure;
        setNoteStatus(draft.id, "Non enregistré, nouvel essai bientôt");
        if (failure.offline || failure.unauthorized) break; // the others would fail the same way
      } else if (!notesUI.drafts.has(draft.id) && notesUI.lastRefused !== draft.id) {
        setNoteStatus(draft.id, notesUI.tagError ? `Étiquettes non enregistrées : ${notesUI.tagError}` : "Enregistré");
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
    setNoteStatus(id, "Modifications…");
    clearTimeout(notesUI.saveTimer);
    notesUI.saveTimer = setTimeout(flushNoteSave, 800);
  }

  // ---------- The same note changed here and elsewhere ----------
  function paintNoteConflict(draft) {
    const box = document.getElementById("noteConflict");
    if (!box || notesUI.active !== draft.id) {
      toast(`« ${draft.conflict.title} » a été modifiée ailleurs. Ton texte est gardé : ouvre la note pour choisir.`);
      return;
    }
    setNoteStatus(draft.id, "Non enregistré");
    box.innerHTML = `<div class="grid gap-3 border border-solid border-rub p-4" role="alert">
      <p class="m-0"><strong class="rub">Cette note a été modifiée ailleurs.</strong> Ton texte n’est pas enregistré : il reste ici et sur cet appareil. Choisis quoi faire.</p>
      <details><summary class="min-h-11 content-center underline">Lire l’autre version</summary><h3 class="m-0">${esc(draft.conflict.title)}</h3><p class="m-0 max-h-60 overflow-auto whitespace-pre-wrap" tabindex="0">${esc(draft.conflict.body_md || "Note vide")}</p></details>
      <div class="flex flex-wrap gap-2"><button class="btn btn-primary" type="button" data-keep-both>Garder les deux</button><button class="btn" type="button" data-take-other>Prendre l’autre version</button></div>
      <p class="field-hint">« Garder les deux » met ton texte dans une nouvelle note.</p>
    </div>`;
    box.querySelector("[data-keep-both]").addEventListener("click", async () => {
      const buttons = box.querySelectorAll("button");
      buttons.forEach((button) => { button.disabled = true; });
      try {
        await draftToNewNote(draft, `${draftText(draft).title.slice(0, 145)} (ma version)`);
        toast("Les deux textes sont gardés. Le tien est dans cette nouvelle note.");
      } catch (failure) {
        buttons.forEach((button) => { button.disabled = false; });
        toast(failure.message);
      }
    });
    box.querySelector("[data-take-other]").addEventListener("click", async () => {
      if (!await confirmDialog({ title: "Prendre l’autre version ?", message: "Le texte que tu as écrit ici sera effacé de cet appareil.", confirmLabel: "Effacer mon texte" })) return;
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
    const field = document.activeElement?.closest?.(".note-editor") ? document.activeElement : null;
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
  }

  // ---------- Knowledge workspace: notes and documents in one list, one reader ----------
  const KNOWLEDGE_TABS = [["all", "Tout"], ["notes", "Notes"], ["documents", "Documents"], ["linked", "Liés à un événement"]];
  const docCategory = (doc) => doc.category || doc.module_label || "";
  // shortcut: the documents list carries no links of its own on an older server; then only documents named by an event-linked note count.
  const docLinked = (doc) => Boolean(doc.event_ids?.length) || notesUI.notes.some((note) => note.event_id && note.document_id === doc.id);

  // What the list shows for the current tab, category, search and sort. Pinned notes stay first.
  function knowledgeEntries() {
    const { filter, category, sort, tag } = notesUI;
    const query = fold(notesUI.q.trim());
    const notes = filter === "documents" ? [] : notesUI.notes
      .filter((note) => filter !== "linked" || note.event_id)
      .map((note) => ({ type: "note", item: note, title: note.title, category: note.category || "", date: note.updated_at, pinned: Boolean(note.pinned) }));
    // Tags exist only on notes, so a tag filter hides documents. The server already searched the notes.
    const docs = filter === "notes" || tag ? [] : notesUI.docs
      .filter((doc) => filter !== "linked" || docLinked(doc))
      .filter((doc) => !query || fold(`${doc.title} ${doc.description || ""} ${doc.module || ""} ${doc.module_label || ""}`).includes(query))
      .map((doc) => ({ type: "doc", item: doc, title: doc.title, category: docCategory(doc), date: doc.created_at, pinned: false }));
    return [...notes, ...docs]
      .filter((entry) => !category || entry.category === category)
      .sort((a, b) => Number(b.pinned) - Number(a.pinned)
        || (sort === "title" ? a.title.localeCompare(b.title, "fr") : String(b.date).localeCompare(String(a.date))));
  }

  function knowledgeRowHtml({ type, item, category, date, pinned }) {
    const note = type === "note";
    const excerpt = note ? noteExcerpt(item.body_md) || "Note vide" : item.description || `${DOCUMENT_KINDS[documentKind(item)].label} · ${formatBytes(item.size)}`;
    const current = note ? item.id === notesUI.active : item.id === notesUI.doc;
    return `<button class="note-row" type="button" data-type="${type}" data-id="${Number(item.id)}" data-pattern="${categoryPattern(type, category)}" aria-current="${current}">
      <span class="note-row-title">${pinned ? `<span class="note-pin" role="img" aria-label="Épinglée">${icons.pin}</span>` : ""}<span class="note-row-name">${esc(item.title)}</span></span>
      <span class="note-row-excerpt">${esc(excerpt)}</span>
      <span class="note-row-meta"><span class="tag is-quiet">${note ? "Note" : "Document"}</span>${category ? `<span class="tag">${esc(category)}</span>` : ""}${note ? noteTags(item).map((t) => `<span class="tag">${esc(t)}</span>`).join("") : ""}<span>${esc(formatDate(date, { dateOnly: true }))}</span></span>
    </button>`;
  }

  function knowledgeListHtml() {
    const entries = knowledgeEntries();
    if (entries.length) return entries.map(knowledgeRowHtml).join("");
    return notesUI.q || notesUI.tag || notesUI.category || notesUI.filter === "linked"
      ? emptyHtml("Rien ne correspond.", "Essaie un autre mot ou retire un filtre.")
      : emptyHtml("Rien ici pour l’instant.", "Crée une note, ou ajoute un dossier de documents.", "Ajouter une source", () => openInstallerWizard("fichiers"));
  }

  function eventOptions(note) {
    const events = [...notesUI.events].sort((a, b) => String(a.start_at).localeCompare(String(b.start_at)));
    if (note.event_id && !events.some((event) => event.id === note.event_id)) events.push({ id: note.event_id, title: note.event_title || "Événement lié", start_at: null });
    return `<option value="">Aucun</option>${events.map((event) => `<option value="${Number(event.id)}" ${event.id === note.event_id ? "selected" : ""}>${esc(event.title)}${event.start_at ? ` · ${esc(formatDate(event.start_at, { dateOnly: true }))}` : ""}</option>`).join("")}`;
  }

  function noteChipsHtml(note) {
    return `${note.event_id ? linkChip("event", note.event_id, note.event_title || "Événement lié") : ""}${note.document_id ? linkChip("doc", note.document_id, note.document_title || "Document lié") : ""}`;
  }
  function paintNoteChips(note) {
    const box = document.getElementById("noteChips");
    if (box && note && document.querySelector(`.note-editor[data-id="${note.id}"]`)) box.innerHTML = noteChipsHtml(note);
  }

  function noteEditorHtml(note) {
    if (!note) return emptyHtml("Choisis une note ou un document", "Ou crée une note avec « Nouvelle note ».", "Nouvelle note", () => document.getElementById("noteNew")?.click(), "", "note-empty");
    return `<div class="note-editor" data-id="${Number(note.id)}" data-pattern="${categoryPattern("note", note.category)}">
      <div class="note-editor-bar">
        <button class="btn btn-quiet note-back" type="button" id="noteBack">← Liste</button>
        <span class="note-status" id="noteStatus" role="status" aria-live="polite">Enregistré</span>
        <button class="btn btn-small btn-quiet note-pin-toggle" type="button" id="notePin" aria-pressed="${note.pinned ? "true" : "false"}">${icons.pin}<span>${note.pinned ? "Épinglée" : "Épingler"}</span></button>
        <button class="btn btn-small btn-quiet source-remove" type="button" id="noteDelete">Supprimer</button>
      </div>
      <div id="noteConflict"></div>
      <div id="noteWaiting"></div>
      <label class="visually-hidden" for="noteTitle">Titre</label>
      <input id="noteTitle" class="note-title-input" maxlength="160" value="${note.title === "Sans titre" ? "" : esc(note.title)}" placeholder="Sans titre">
      <label class="visually-hidden" for="noteTags">Étiquettes</label>
      <input id="noteTags" class="note-tags-input" maxlength="840" value="${esc(noteTags(note).join(", "))}" placeholder="Étiquettes, séparées par des virgules">
      <div class="form-grid note-meta-fields">
        <label class="form-field">Catégorie<select id="noteCategory"><option value="">Aucune</option>${allCategories(note.category).map((name) => `<option value="${esc(name)}" ${name === note.category ? "selected" : ""}>${esc(name)}</option>`).join("")}</select></label>
        <label class="form-field">Événement lié<select id="noteEvent">${eventOptions(note)}</select></label>
      </div>
      <div class="link-chips" id="noteChips">${noteChipsHtml(note)}</div>
      <div class="note-tabs" role="tablist" aria-label="Lire ou modifier">
        <button type="button" role="tab" id="noteTabPreview" aria-selected="${notesUI.tab === "preview"}">Lire</button>
        <button type="button" role="tab" id="noteTabWrite" aria-selected="${notesUI.tab === "write"}">Modifier</button>
      </div>
      <div class="note-panes" data-tab="${notesUI.tab}">
        <textarea id="noteBody" class="note-body-input" spellcheck="true" aria-label="Contenu en Markdown" placeholder="Écris en Markdown. [[Titre]] relie une autre note.">${esc(note.body_md)}</textarea>
        <div id="notePreview" class="note-preview obsidian-doc doc-rendered" aria-label="Aperçu"></div>
      </div>
      <section class="note-backlinks" id="noteBacklinks" aria-label="Mentionné dans"></section>
    </div>`;
  }

  // Reader for one document, inside the workspace. .md and other previews come sanitized from the server.
  async function openDocReader(main, doc) {
    const kind = documentKind(doc);
    const meta = DOCUMENT_KINDS[kind];
    const fileUrl = `/api/documents/${Number(doc.id)}/file`;
    const category = docCategory(doc);
    const related = (doc.related || []).map((item) => `<li><strong>${esc(item.title)}</strong><span>${esc(item.excerpt || "")}</span></li>`).join("");
    const chips = [
      ...(doc.event_ids || []).map((id) => linkChip("event", id, notesUI.events.find((event) => event.id === id)?.title || "Événement lié")),
      ...notesUI.notes.filter((note) => note.document_id === doc.id).map((note) => linkChip("note", note.id, note.title)),
    ].join("");
    main.innerHTML = `<article class="knowledge-doc" data-doc="${Number(doc.id)}" data-pattern="${categoryPattern("doc", category)}">
      <div class="note-editor-bar"><button class="btn btn-quiet note-back" type="button" data-back>← Liste</button></div>
      <header class="doc-viewer-head"><div class="doc-viewer-title"><span class="doc-kind ${meta.className}">${meta.label}</span><h2>${esc(doc.title)}</h2><p>${formatBytes(doc.size)}${category ? ` · ${esc(category)}` : ""} · ${formatDate(doc.created_at, { dateOnly: true })}</p></div></header>
      ${chips ? `<div class="link-chips">${chips}</div>` : ""}
      <div class="doc-viewer-actions">
        <a class="btn btn-small" href="${fileUrl}?download=1" rel="noreferrer">${icons.documents}<span>Télécharger</span></a>
        <a class="btn btn-small" href="${fileUrl}" target="_blank" rel="noopener noreferrer">${icons.documents}<span>Ouvrir la source</span></a>
        <button class="btn btn-small" type="button" data-doc-task>${icons.add}<span>Créer une tâche</span></button>
      </div>
      <div class="doc-viewer-body"><p class="doc-preview-loading">Chargement de l’aperçu…</p></div>
      ${related ? `<footer class="doc-viewer-foot"><h3 class="panel-title">Références</h3><ul class="doc-related">${related}</ul></footer>` : ""}
    </article>`;
    main.querySelector("[data-doc-task]").addEventListener("click", () => {
      if (doc.item_id) createTaskFromItem(doc.item_id);
      else openTaskComposer({ title: doc.title, due_at: "", category });
    });
    const body = main.querySelector(".doc-viewer-body");
    if (kind === "pdf" || kind === "image") return renderDocBody(body, doc, { kind }, fileUrl);
    try {
      const view = await api(`/api/documents/${Number(doc.id)}/view`);
      if (body.isConnected) renderDocBody(body, doc, view, fileUrl);
    } catch (failure) {
      if (body.isConnected) body.innerHTML = `<p class="doc-note">Aperçu indisponible : ${esc(failure.message)}</p>`;
    }
  }

  async function viewKnowledge(seq = state.refreshSeq) {
    const page = document.getElementById("pageView");
    showSkeleton(page, "Chargement de tes notes et documents");
    await flushNoteSave();
    const settings = await optionalApi("/api/notes/settings");
    if (settings) { notesUI.settings = settings; if (!notesUI.sortTouched) notesUI.sort = settings.sort; }
    const [docs, events] = await Promise.all([api("/api/documents"), api("/api/events").catch(() => []), loadNotesList(), loadCategories()]);
    if (seq !== state.refreshSeq) return; // a newer refresh owns the page
    state.documents = notesUI.docs = docs;
    notesUI.events = events;
    if (!notesUI.notes.some((n) => n.id === notesUI.active)) notesUI.active = null;
    if (!docs.some((doc) => doc.id === notesUI.doc)) notesUI.doc = null;
    const hasActive = () => notesUI.active != null || notesUI.doc != null;
    page.innerHTML = `${pageHeader("Notes &amp; Docs", `${plural(notesUI.notes.length, "note")} · ${plural(docs.length, "document")}. Tout ce que tu gardes, au même endroit.`, `<button class="btn btn-small" type="button" id="noteNew">${icons.add}<span>Nouvelle note</span></button>`)}
      <div class="knowledge-shell notes-layout${hasActive() ? " has-active" : ""}" id="knowledgeView">
        <section class="notes-side" aria-label="Liste des notes et documents">
          <div class="search-bar">${icons.search}<label class="visually-hidden" for="noteSearch">Rechercher</label><input id="noteSearch" type="search" value="${esc(notesUI.q)}" placeholder="Rechercher…"></div>
          <div class="docs-filters knowledge-tabs" role="group" aria-label="Type de contenu" id="knowledgeTabs"></div>
          <div class="docs-filters knowledge-categories" role="group" aria-label="Filtrer par catégorie" id="knowledgeCategories"></div>
          <div class="notes-filters">
            <label class="docs-sort"><span>Trier</span><select id="noteSort"><option value="updated"${notesUI.sort === "updated" ? " selected" : ""}>Récents</option><option value="title"${notesUI.sort === "title" ? " selected" : ""}>Titre A–Z</option></select></label>
            <div class="docs-filters" role="group" aria-label="Filtrer par étiquette" id="noteTagFilters"></div>
          </div>
          <div class="note-list" id="noteList"></div>
          ${rollmenu("note-settings", "Réglages des notes", `
            <label class="form-field">Tri par défaut<select id="noteDefaultSort"><option value="updated"${notesUI.settings.sort === "updated" ? " selected" : ""}>Récentes</option><option value="title"${notesUI.settings.sort === "title" ? " selected" : ""}>Titre A–Z</option></select></label>
            <label class="form-field">Modèle d’une nouvelle note<textarea id="noteTemplate" rows="5" placeholder="## Contexte&#10;&#10;## Idées">${esc(notesUI.settings.template)}</textarea></label>
            <button class="btn" type="button" id="noteSettingsSave">Enregistrer</button>`)}
        </section>
        <section class="notes-main" id="noteMain" aria-label="Élément ouvert"></section>
      </div>`;
    const list = document.getElementById("noteList");
    const main = document.getElementById("noteMain");
    const layout = document.getElementById("knowledgeView");
    const paintList = () => {
      list.innerHTML = knowledgeListHtml();
      const tab = (attr, value, label, pressed) => `<button class="filter-tab" type="button" data-${attr}="${esc(value)}" aria-pressed="${pressed}">${label}</button>`;
      document.getElementById("knowledgeTabs").innerHTML = KNOWLEDGE_TABS.map(([key, label]) => tab("kfilter", key, label, key === notesUI.filter)).join("");
      const categories = [...new Set([...notesUI.notes.map((note) => note.category), ...notesUI.docs.map(docCategory)].filter(Boolean))].sort((a, b) => a.localeCompare(b, "fr"));
      document.getElementById("knowledgeCategories").innerHTML = categories.map((name) => tab("category", name, esc(name), name === notesUI.category)).join("");
      document.getElementById("noteTagFilters").innerHTML = notesUI.tags.map(({ tag, count }) => tab("tag", tag, `${esc(tag)} <span>${count}</span>`, tag === notesUI.tag)).join("");
    };
    const reload = async () => { await loadNotesList(); paintList(); };
    const markCurrent = () => list.querySelectorAll(".note-row").forEach((row) => row.setAttribute("aria-current", String(Number(row.dataset.id) === (row.dataset.type === "note" ? notesUI.active : notesUI.doc))));
    const close = () => {
      notesUI.active = null;
      notesUI.doc = null;
      main.innerHTML = noteEditorHtml(null);
      layout.classList.remove("has-active");
      markCurrent();
    };
    const open = async (id) => { await flushNoteSave(); paint(id); };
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
      layout.classList.add("has-active");
      markCurrent();
      wireEditor(note);
      paintNoteWaiting();
      if (draft?.conflict) paintNoteConflict(draft);
      else if (draft) setNoteStatus(id, "Non enregistré");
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
      layout.classList.add("has-active");
      markCurrent();
      await openDocReader(main, doc);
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
      const saveChoice = async (patch) => { queueNoteSave(note.id, patch); await flushNoteSave(); paintList(); };
      document.getElementById("noteCategory").addEventListener("change", (event) => {
        main.querySelector(".note-editor").dataset.pattern = categoryPattern("note", event.target.value);
        saveChoice({ category: event.target.value });
      });
      document.getElementById("noteEvent").addEventListener("change", (event) => saveChoice({ event_id: Number(event.target.value) || null }));
      document.getElementById("notePin").addEventListener("click", async () => {
        const pinned = !notesUI.notes.find((n) => n.id === note.id)?.pinned;
        queueNoteSave(note.id, { pinned });
        await flushNoteSave();
        await reload();
        await open(note.id);
      });
      document.getElementById("noteBack").addEventListener("click", async () => { await flushNoteSave(); await reload(); close(); keepNoteDrafts(); });
      document.getElementById("noteDelete").addEventListener("click", async () => {
        const ok = await confirmDialog({ title: `Supprimer « ${title.value || "Sans titre"} » ?`, message: "La note sera supprimée définitivement.", confirmLabel: "Supprimer" });
        if (!ok) return;
        try {
          clearTimeout(notesUI.saveTimer);
          await api(`/api/notes/${note.id}`, { method: "DELETE" });
          dropDraft(note.id);
          toast("Note supprimée.");
          close();
          await reload();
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
    main.addEventListener("click", (event) => { if (event.target.closest("[data-back]")) close(); });
    if (notesUI.active != null) await open(notesUI.active);
    else if (notesUI.doc != null) await openDoc(notesUI.doc);
    else main.innerHTML = noteEditorHtml(null);
    list.addEventListener("click", (event) => {
      const row = event.target.closest(".note-row");
      if (!row) return;
      notesUI.tab = "preview";
      (row.dataset.type === "doc" ? openDoc : open)(Number(row.dataset.id));
    });
    document.getElementById("knowledgeTabs").addEventListener("click", (event) => {
      const button = event.target.closest("[data-kfilter]");
      if (!button) return;
      notesUI.filter = button.dataset.kfilter;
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
    let searchTimer;
    document.getElementById("noteSearch").addEventListener("input", (event) => {
      clearTimeout(searchTimer);
      searchTimer = setTimeout(async () => { notesUI.q = event.target.value; await reload(); }, 220);
    });
    document.getElementById("noteSort").addEventListener("change", async (event) => { notesUI.sort = event.target.value; notesUI.sortTouched = true; await reload(); });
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

  // bars: [{ label, title, value, current }]. Same ink bars as the seven days: the current one solid, the others
  // engraved, no figure on an empty one. Returns "" when every value is zero.
  function statBarChart(bars, { name, unit = "", digits = 0 }) {
    const max = Math.max(0, ...bars.map((bar) => Number(bar.value) || 0));
    if (max <= 0) return "";
    const shown = (bar) => `${statNumber(bar.value, digits)}${unit}`;
    const summary = bars.map((bar) => `${bar.title} ${shown(bar)}`).join(", ");
    return `<div class="ink-days is-chart" role="img" aria-label="${esc(`${name} : ${summary}`)}">${bars.map((bar) => {
      const value = Number(bar.value) || 0;
      const ink = value ? `<b>${esc(shown(bar))}</b><i class="${bar.current ? "done" : "plan"}" style="height:${Math.max(2, (value / max) * 96).toFixed(1)}px"></i>` : "";
      return `<div class="ink-day ${bar.current ? "is-today" : ""}" title="${esc(`${bar.title} : ${shown(bar)}`)}"><span class="ink-bar">${ink}</span><span class="ink-name">${esc(bar.label)}</span></div>`;
    }).join("")}</div>`;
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
    })), { name: "Heures planifiées par semaine", unit: " h", digits: 1 });
    const modules = courses.modules || [];
    const max = Math.max(0, ...modules.map((m) => Number(m.hours) || 0));
    const moduleList = modules.length
      ? `<h3 class="stats-subtitle">Par module</h3><ul class="stats-list">${modules.map((m) => `<li class="stats-meter"><div class="stats-meter-head"><span class="stats-name">${esc(m.module)}</span><span class="stats-figures">${statNumber(m.hours, 1)} h</span></div>${statMeter(max ? m.hours / max : 0)}</li>`).join("")}</ul>`
      : statEmpty("Rien de planifié sur ces 9 semaines.", "Les événements avec une heure de début et de fin sont comptés. Les journées entières ne le sont pas.");
    const unparsed = Number(courses.unparsed_series) || 0;
    const unparsedNote = unparsed > 0
      ? `<p class="stats-note">${unparsed} série${unparsed > 1 ? "s" : ""} d’événements n’a pas pu être lue (règle de répétition inconnue) : ${unparsed > 1 ? "elles comptent" : "elle compte"} une seule fois.</p>`
      : "";
    return statPanel(
      "Temps planifié",
      "Heures planifiées, 4 semaines avant et 4 semaines après.",
      `${chart || statEmpty("Aucune heure planifiée sur cette période.", "Ajoute ou synchronise ton agenda pour voir la charge ici.")}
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

  // Three figures: done in the window, on-time share, streak.
  function statsKpis(stats) {
    const w = stats.window || {};
    const pct = w.with_due ? Math.round((w.on_time / w.with_due) * 100) : null;
    const streak = stats.streak || {};
    const since = streak.since ? new Intl.DateTimeFormat("fr-CH", { day: "numeric", month: "short" }).format(new Date(`${streak.since}T12:00:00`)) : null;
    const kpi = (label, hint, value, unit) => `<div class="stat-kpi"><span class="overview-label"><strong>${label}</strong><span>${hint}</span></span><span class="stat-kpi-value">${value}${unit ? `<span class="stat-kpi-unit">${unit}</span>` : ""}</span></div>`;
    return `<nav class="stats-kpis" aria-label="Chiffres clés de la période">
      ${kpi("Faites", `tâches sur ${(stats.days || []).length || 14} jours`, String(Number(w.done) || 0), "")}
      ${kpi("À temps", `${Number(w.on_time) || 0} sur ${Number(w.with_due) || 0} avant l’échéance`, pct === null ? "—" : String(pct), pct === null ? "" : "%")}
      ${kpi("Série", streak.days ? `depuis le ${since}` : "aucune série en cours", String(Number(streak.days) || 0), Number(streak.days) > 1 ? "jours" : "jour")}
    </nav>`;
  }

  // 14 days as ink bars.
  function dailyChartPanel(days) {
    if (!days.length) return "";
    return `<section class="panel stats-panel" aria-labelledby="dailyHeading">
      <header class="panel-header"><div><h2 class="panel-title" id="dailyHeading">Tâches faites par jour</h2><p class="panel-description">Le nombre au-dessus de chaque barre compte les tâches faites.</p></div></header>
      ${dayBars(days, { names: false })}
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
      <header class="panel-header"><div><h2 class="panel-title" id="catHeading">Charge par catégorie</h2></div><span class="panel-count">${plural(total, "tâche")}</span></header>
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
  const SETTINGS_ICONS = { general: "settings", notifications: "bell", sync: "sync", agenda: "calendar", appearance: "moon", account: "logout", status: "stats", about: "helvyx" };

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

  const LIGHT = window.matchMedia("(prefers-color-scheme: light)");
  const THEMES = [["noir", "Noir"], ["blanc", "Blanc"], ["auto", "Automatique"]];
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
        date: now, hour: now.getHours() + now.getMinutes() / 60, H: PHONE.matches ? (innerHeight <= 800 ? 127 : 170) : 270, sky: box.dataset.engraving || "sun",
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
    const rows = CLEANUP_FIELDS.map(([key, label, help, max]) => settingsRow(label, `${help} (1 à ${max} jours)`,
      `<input id="cleanup-${key}" type="number" min="1" max="${max}" inputmode="numeric" data-cleanup="${key}" data-good="${Number(cleanup[key]) || 1}" value="${Number(cleanup[key]) || 1}"> <span class="settings-value">jours</span>`,
      { forId: `cleanup-${key}` })).join("");
    const hour = typeof morningHour === "number"
      ? settingsRow("Rappel du matin", "Heure du rappel des échéances « toute la journée ».",
        `<select id="morningHour" aria-label="Heure du rappel du matin">${Array.from({ length: 24 }, (_, h) => `<option value="${h}" ${h === morningHour ? "selected" : ""}>${String(h).padStart(2, "0")}:00</option>`).join("")}</select>`,
        { forId: "morningHour" })
      : "";
    return `<div class="settings-block settings-group" id="cleanupBlock">
      <h3 class="settings-block-title settings-group-title">Rangement automatique</h3>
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
      <div class="settings-block settings-group" id="appearanceBlock">
        <fieldset class="theme-choice"><legend class="settings-label">Thème</legend>${THEMES.map(([id, label]) => `<label><input type="radio" name="theme" value="${id}" ${id === themePref() ? "checked" : ""}>${id === "auto"
          ? `<span class="theme-halves" aria-hidden="true"><span class="theme-sample" data-theme="noir">${new Date().getDate()}</span><span class="theme-sample" data-theme="blanc"><i></i></span></span>`
          : `<span class="theme-sample" data-theme="${id}" aria-hidden="true">${new Date().getDate()}<i></i></span>`}<span class="theme-name">${label}</span></label>`).join("")}</fieldset>
        ${settingsRow("Page de départ", "La page qui s’ouvre quand tu lances Helvyx.", `<select id="startView">${START_VIEWS.map(([id, label]) => `<option value="${id}" ${id === start ? "selected" : ""}>${label}</option>`).join("")}</select>`, { forId: "startView" })}
        ${settingsRow("Réduire les animations", "Supprime les glissements et fondus. Déjà actif si ton appareil le demande.", `<label class="switch"><input id="reduceMotion" type="checkbox" ${readPref("reduce-motion", "0") === "1" ? "checked" : ""}><span class="visually-hidden">Réduire les animations</span></label>`)}
        <p class="save-status" id="appearanceSaveStatus" role="status" aria-live="polite"></p>
      </div>`;
  }

  function bindAppearance() {
    const block = document.getElementById("appearanceBlock");
    if (!block) return;
    block.addEventListener("change", (event) => {
      if (event.target.name === "theme") { writePref("theme", event.target.value); rollTheme(); }
      else if (event.target.id === "startView") writePref("start", event.target.value);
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
    if (!window.matchMedia("(max-width: 800px)").matches) return;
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
        <div class="health-problem-head"><span class="health-level">${p.level === "error" ? "Erreur" : "À vérifier"}</span><strong>${esc(p.title)}</strong></div>
        <p class="health-problem-detail">${esc(p.detail)}</p>
        <p class="health-problem-action"><span>À faire :</span> ${esc(p.action)}</p>
        ${p.technical ? `<details class="error-detail"><summary>Détail technique</summary><code>${esc(p.technical)}</code></details>` : ""}
      </article>`;
    const when = (value) => (value ? formatDate(value) : "jamais");
    const kindLabel = { ics: "Calendrier ICS", rss: "Flux RSS / Atom", caldav: "CalDAV", webdav: "WebDAV", local: "Dossier" };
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
      <div class="settings-group">
      ${health.passing?.length ? rollmenu("health-passing", `Configuration : ${plural(health.passing.filter((c) => !c.unset).length, "vérification réussie", "vérifications réussies")}${health.passing.some((c) => c.unset) ? ` · ${plural(health.passing.filter((c) => c.unset).length, "non configurée", "non configurées")}` : ""}`, `<div class="settings-block">${health.passing.map((c) => settingsRow(esc(c.label), esc(c.detail), "")).join("")}</div>`) : ""}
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
      ${rollmenu("health-diagnostic", "Diagnostic technique", `<p class="settings-source-detail">Le serveur lance une synchro au démarrage puis selon la fréquence configurée.</p><pre class="item-summary settings-dump">${esc(JSON.stringify(settings, null, 2))}</pre>`)}
      </div>`;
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
          return `<button type="button" class="settings-nav-item${alert ? " is-alert" : ""}" data-settings-open="${id}" aria-current="${current}" onclick="HelvyxUI.showSettingsSection('${id}')" title="${label}">${icons[SETTINGS_ICONS[id]]}<span class="settings-nav-label">${label}</span><span class="settings-nav-summary">${esc(summary)}</span></button>`;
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
      <h3 class="settings-block-title settings-group-title">Synchronisation automatique</h3>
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
    <div class="settings-block settings-group" id="sourcesPanel">
      <h3 class="settings-block-title settings-group-title">Sources de données</h3>
      <p class="settings-intro">Agendas, flux, dossiers et serveurs de fichiers. Les liens et mots de passe ne sont jamais réaffichés.</p>
      <div class="activity-list">${sources.map(sourceRow).join("") || sourcesEmptyState()}</div>
      <div class="settings-actions">
        <button class="btn" type="button" onclick="HelvyxUI.openInstallerWizard()">${icons.add}<span>Ajouter une source</span></button>
        <button class="btn btn-quiet" type="button" onclick="HelvyxUI.openInstallerWizard('rapide')">Assistant d’installation &amp; sources</button>
        ${sources.length ? `<button class="btn" type="button" data-sync onclick="HelvyxUI.syncAll(this)">${icons.sync}<span>Synchroniser toutes les sources</span></button>` : ""}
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
    const wait = cooldownLeft();
    if (wait) return toast(cooldownMessage(wait));
    startCooldown();
    button?.querySelector(".sync-cooldown")?.remove();
    const old = button?.innerHTML;
    const mobile = document.getElementById("mobileSyncBtn");
    mobile?.classList.add("is-syncing");
    if (button) {
      button.disabled = true;
      if (button !== mobile) button.textContent = "Synchronisation…"; // the header button keeps its icon, which turns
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
      if (failure.status === 409) return toast("Une synchronisation tourne déjà. Helvyx actualisera les données à la fin.");
      clearCooldown();
      toast(`La synchronisation a échoué : ${failure.message}`);
    } finally {
      mobile?.classList.remove("is-syncing");
      if (button) {
        button.disabled = false;
        button.innerHTML = old;
      }
      paintCooldown();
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
      ${settingsGroup("Derniers rappels", `<div class="list">${recent}</div>${older.length ? rollmenu("older-notices", `Voir ${plural(older.length, "rappel précédent", "rappels précédents")}`, `<div class="list">${older.map((notice) => noticeRow(notice)).join("")}</div>`) : ""}`)}`;
  }

  // Reminder settings (Réglages only). Every field saves when it changes.
  function notifyForm(status) {
    const timeValue = (value) => (/^\d{2}:\d{2}$/.test(String(value || "")) ? esc(value) : "");
    const days = (status.lead_days_list || []).join(", ");
    const time = (id, name, value, extra = "") => `<input id="${id}" name="${name}" type="time" value="${timeValue(value)}" ${extra}>`;
    return `<form class="settings-block" id="notifyForm" novalidate>
      <h3 class="settings-block-title settings-group-title">Rappels</h3>
      ${typeof status.digest_enabled === "boolean" ? notifySwitch("digest_enabled", "Résumé quotidien", "Une notification qui regroupe la journée.", status.digest_enabled) : ""}
      ${settingsRow("Heure du résumé", "Quand le résumé quotidien est envoyé.", time("digestTime", "digest_time", status.digest_time, status.digest_enabled === false ? "disabled" : ""), { forId: "digestTime" })}
      ${settingsRow("Jours de rappel avant l’échéance", "De 0 à 60, séparés par des virgules (10 au maximum).", `<input id="leadDays" name="lead_days" inputmode="numeric" autocomplete="off" value="${esc(days)}" placeholder="7, 3, 1" aria-describedby="leadDaysHint">`, { forId: "leadDays", helpId: "leadDaysHint" })}
      ${settingsRow("Heures calmes : début", "Laisse les deux heures vides pour les désactiver.", time("quietStart", "quiet_start", status.quiet_start, 'aria-describedby="quietHint"'), { forId: "quietStart", helpId: "quietHint" })}
      ${settingsRow("Heures calmes : fin", "Aucune notification entre le début et la fin.", time("quietEnd", "quiet_end", status.quiet_end, 'aria-describedby="quietHint"'), { forId: "quietEnd" })}
      ${typeof status.ntfy_actions === "boolean" ? notifySwitch("ntfy_actions", "Boutons dans la notification", "Terminer ou choisir un rappel sans ouvrir Helvyx.", status.ntfy_actions) : ""}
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
  function openTask(id, options) {
    state.focusTask = Number(id);
    state.taskQuery = "";
    navigate("tasks", options);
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
    const tile = (view, label, icon, extra = "", cls = "more-tile") => `<button class="${cls}" type="button" data-view="${view}" aria-current="${state.view === view ? "page" : "false"}">${icons[icon]}<span>${label}</span>${extra}</button>`;
    const action = (key, label, icon) => `<button class="more-action" type="button" data-more-action="${key}">${icons[icon]}<span>${label}</span>${icons.chevronRight}</button>`;
    dialog.innerHTML = `<header class="dialog-head"><div><h2>Autres espaces</h2><p>Documents, notes, statistiques et réglages.</p></div><button class="btn btn-icon btn-quiet" type="button" aria-label="Fermer" data-more-close>${icons.close}<span>Fermer</span></button></header>
      <section class="more-section"><h3 class="more-section-title">Espaces</h3><div class="more-grid">
        ${tile("notes", "Notes", "notes")}
        ${tile("documents", "Documents", "documents")}
        ${tile("stats", "Statistiques", "stats")}
        ${tile("trash", "Corbeille", "trash", badgeHtml("trash"))}
        ${tile("settings", "Réglages", "settings", healthDotHtml(), "more-tile more-tile-wide")}
      </div></section>
      <section class="more-section"><h3 class="more-section-title">Actions rapides</h3><div class="more-actions">
        ${action("installer", "Assistant & sources", "add")}
        ${action("sync", "Synchroniser", "sync")}
        ${action("shutdown", "Clore la journée", "check")}
      </div></section>
      <div class="more-foot"><button class="logout-button" type="button" data-more-logout>Se déconnecter</button>${versionPill()}</div>`;
    // Fresh badge and dot copies start hidden: fill them from the last known values.
    setBadge("trash", state.counts.trash);
    if (state.healthProblems && state.lastHealth) setHealthDot(state.lastHealth);
    const run = { installer: () => openInstallerWizard(), sync: () => syncAll(), shutdown: () => openShutdown() };
    dialog.onclick = (event) => {
      const button = event.target.closest?.("button");
      if (!button || !dialog.contains(button)) return;
      if (button.matches("[data-more-close]")) return dialog.close();
      if (button.matches("[data-more-logout]")) { dialog.close(); return logout(); }
      const next = button.dataset.view ? () => navigate(button.dataset.view) : run[button.dataset.moreAction];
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
    const counts = ["ics", "caldav"].includes(source.kind)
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
    return `<div class="empty-state sources-empty"><strong>Aucune source connectée.</strong>
      <p>Ajoute un agenda, un dossier ou un flux : Helvyx lira tes dates et tes fichiers.</p>
      <button class="btn btn-small empty-action" type="button" onclick="HelvyxUI.openInstallerWizard()">${icons.add}<span>Ajouter une source</span></button></div>`;
  }

  // ---------- Installer and source setup wizard ----------
  const INSTALLER_TABS = [["agendas", "Agendas"], ["mail", "Mail & Messages"], ["fichiers", "Notes & Fichiers"], ["flux", "Flux"], ["rapide", "Installation rapide"]];
  const RELIABILITY = { high: "Fiable", self: "À héberger toi-même", fallback: "Solution de repli" };
  // A method without `kind` is a guide only: nothing to connect from here.
  const method = (label, kind, level, steps, placeholder = "") => ({ label, kind, level, steps, placeholder });
  const secretLink = "Ce lien est secret : ne le partage pas. Helvyx ne le réaffiche jamais.";
  const PROVIDERS = [
    { id: "outlook", tab: "agendas", name: "Outlook / Microsoft 365", hint: "Agenda pro ou perso", methods: [
      method("Lien ICS", "ics", "high", ["Ouvre Outlook sur le web.", "Paramètres → Calendrier → Calendriers partagés → « Publier un calendrier ».", "Choisis « Tous les détails », publie, puis copie le lien ICS.", secretLink], "https://outlook.office365.com/…/calendar.ics"),
      method("DavMail (CalDAV)", "caldav", "self", ["Utile quand la publication ICS est bloquée par ton organisation.", "Installe DavMail sur la machine de Helvyx et mets allow_private_ics = true dans config.toml. Sur une autre machine, il lui faut une adresse HTTPS.", "Colle l’adresse CalDAV du calendrier, ton identifiant et ton mot de passe."], "http://127.0.0.1:1080/users/toi@exemple.net/calendar/"),
    ] },
    { id: "google", tab: "agendas", name: "Google Calendar", hint: "Adresse secrète iCal", methods: [
      method("Lien ICS", "ics", "high", ["Ouvre Google Agenda sur ordinateur.", "Paramètres → clique sur ton agenda → « Intégrer l’agenda ».", "Copie « Adresse secrète au format iCal ».", secretLink], "https://calendar.google.com/calendar/ical/…/basic.ics"),
    ] },
    { id: "icloud", tab: "agendas", name: "Apple iCloud", hint: "Calendrier Apple", methods: [
      method("Lien public (ICS)", "ics", "high", ["Ouvre l’app Calendrier (iPhone, Mac ou icloud.com).", "Partage le calendrier et active « Calendrier public ».", "Copie le lien webcal://. Toute personne qui a ce lien peut lire l’agenda."], "webcal://p00-caldav.icloud.com/published/…"),
      method("CalDAV", "caldav", "fallback", ["Crée un « mot de passe pour application » sur account.apple.com.", "Il faut l’adresse exacte de la collection CalDAV, difficile à trouver : préfère le lien public.", "Saisis ton identifiant Apple et ce mot de passe d’application."], "https://pXX-caldav.icloud.com/…/calendars/…/"),
    ] },
    { id: "proton", tab: "agendas", name: "Proton", hint: "Proton Calendar", methods: [
      method("Lien ICS", "ics", "high", ["Ouvre Proton Calendar sur le web.", "Paramètres → Calendriers → ton calendrier → « Partager avec n’importe qui via un lien ».", "Choisis « Tous les détails », puis copie le lien.", secretLink], "https://calendar.proton.me/api/calendar/v1/url/…"),
    ] },
    { id: "moodle", tab: "agendas", name: "Moodle", hint: "Échéances de formation", methods: [
      method("Lien ICS", "ics", "high", ["Dans Moodle, ouvre le Calendrier.", "« Exporter le calendrier » → choisis les événements et la période.", "« Obtenir l’URL du calendrier », puis copie le lien.", secretLink], "https://moodle.exemple.org/calendar/export_execute.php?…"),
      method("Flux RSS", "rss", "fallback", ["Ouvre le forum ou les annonces du cours.", "Copie l’adresse du flux RSS (s’il est activé par ton établissement).", "Tu reçois les annonces, pas les échéances."], "https://moodle.exemple.org/rss/file.php/…"),
    ] },
    { id: "davmail", tab: "agendas", name: "DavMail", hint: "Passerelle Exchange", methods: [
      method("CalDAV", "caldav", "self", ["Lance DavMail avec accès à ton compte Exchange ou Office 365.", "Sur la machine de Helvyx : mets allow_private_ics = true dans config.toml. Sur une autre machine : publie-le en HTTPS.", "Colle l’adresse du calendrier et tes identifiants."], "http://127.0.0.1:1080/users/toi@exemple.net/calendar/"),
    ] },
    { id: "nextcloud-cal", tab: "agendas", name: "Nextcloud (agenda)", hint: "CalDAV", methods: [
      method("CalDAV", "caldav", "high", ["Dans Nextcloud : Paramètres → Sécurité → crée un mot de passe d’application.", "Dans Agenda, ouvre le menu du calendrier → « Copier le lien privé ».", "Colle l’adresse, ton identifiant et le mot de passe d’application."], "https://cloud.exemple.net/remote.php/dav/calendars/toi/personal/"),
    ] },
    { id: "gmail", tab: "mail", name: "Gmail", hint: "Dates reçues par mail", methods: [
      method("Agenda Google (ICS)", "ics", "high", ["Gmail ajoute les réservations et invitations à Google Agenda (réglage « Événements provenant de Gmail »).", "Dans Google Agenda : Paramètres → ton agenda → « Intégrer l’agenda ».", "Copie « Adresse secrète au format iCal ».", secretLink], "https://calendar.google.com/calendar/ical/…/basic.ics"),
      method("Transfert / IMAP (guide)", null, "fallback", ["Helvyx ne lit pas encore les boîtes mail.", "Pour une date reçue par mail : ajoute-la à Google Agenda, elle arrivera par le lien ICS.", "Pour une pièce jointe : enregistre-la dans un dossier que Helvyx lit (onglet Notes & Fichiers)."]),
    ] },
    { id: "proton-mail", tab: "mail", name: "Proton Mail", hint: "Proton Bridge", methods: [
      method("Guide Bridge", null, "fallback", ["Proton Bridge donne un accès IMAP local à un logiciel de mail ; Helvyx ne lit pas encore les mails.", "Connecte plutôt ton Proton Calendar (onglet Agendas).", "Enregistre les pièces jointes utiles dans un dossier que Helvyx lit."]),
    ] },
    { id: "obsidian", tab: "fichiers", name: "Obsidian", hint: "Ton coffre de notes", methods: [
      method("Dossier local", "local", "high", ["Mets ton coffre sur la machine qui héberge Helvyx.", "Autorise son dossier parent dans config.toml : [sources] local_roots.", "Choisis le dossier ci-dessous."]),
      method("Syncthing", "local", "self", ["Installe Syncthing sur ton appareil et sur le serveur.", "Partage le coffre vers un dossier autorisé du serveur (local_roots).", "Choisis ce dossier ci-dessous : les notes suivent toutes seules."]),
      method("WebDAV", "webdav", "fallback", ["Si ton coffre est sur un cloud WebDAV, crée un mot de passe d’application.", "Colle l’adresse du dossier du coffre.", "Helvyx lit au plus 40 fichiers .md, .txt ou .pdf (4 Mo chacun)."], "https://cloud.exemple.net/remote.php/dav/files/toi/Coffre/"),
    ] },
    { id: "nextcloud", tab: "fichiers", name: "Nextcloud / WebDAV", hint: "Fichiers en ligne", methods: [
      method("WebDAV", "webdav", "high", ["Crée un mot de passe d’application (Paramètres → Sécurité).", "Copie l’adresse WebDAV du dossier à lire.", "Helvyx lit au plus 40 fichiers .md, .txt ou .pdf (4 Mo chacun)."], "https://cloud.exemple.net/remote.php/dav/files/toi/Documents/"),
    ] },
    { id: "local", tab: "fichiers", name: "Dossier local", hint: "Sur le serveur", methods: [
      method("Dossier", "local", "high", ["Autorise le dossier dans config.toml : [sources] local_roots.", "Redémarre Helvyx si tu viens de modifier la configuration.", "Choisis le dossier ci-dessous."]),
    ] },
    { id: "rss", tab: "flux", name: "Flux RSS / Atom", hint: "Actus, blogs, annonces", methods: [
      method("Adresse du flux", "rss", "high", ["Sur le site, cherche le lien « RSS » ou « Atom ».", "Copie l’adresse du flux (elle finit souvent par .xml, /feed ou /rss).", "Colle-la ci-dessous et teste."], "https://exemple.org/feed.xml"),
    ] },
  ];

  const QUICK_STEPS = `<ol class="guide-steps">
    <li>Sur ton téléphone, ouvre l’adresse de Helvyx et connecte-toi.</li>
    <li>Android (Chrome) : menu ⋮ → « Ajouter à l’écran d’accueil ». iPhone (Safari) : Partager → « Sur l’écran d’accueil ».</li>
    <li>Ajoute un premier agenda (onglet Agendas), puis un dossier de notes (onglet Notes &amp; Fichiers).</li>
    <li>Active les rappels dans Réglages → Notifications, puis envoie une notification test.</li>
  </ol>`;

  async function openInstallerWizard(tab = "agendas") {
    document.querySelector("dialog.installer-dialog")?.remove();
    const [folders] = await Promise.all([
      optionalApi("/api/sources/folders").catch(() => null),
      loadCategories(),
    ]);
    const dialog = document.createElement("dialog");
    dialog.className = "installer-dialog source-dialog";
    dialog.setAttribute("aria-labelledby", "installerTitle");
    dialog.innerHTML = `<header class="dialog-head"><div><h2 id="installerTitle">Assistant d’installation &amp; sources</h2><p>Choisis un service, suis les étapes, teste, puis ajoute.</p></div>
        <button class="btn btn-icon btn-quiet" type="button" aria-label="Fermer" data-close>${icons.close}<span>Fermer</span></button></header>
      <div class="installer-tabs" role="tablist" aria-label="Type de source">${INSTALLER_TABS.map(([id, label]) => `<button type="button" role="tab" data-tab="${id}">${label}</button>`).join("")}</div>
      <div class="dialog-body">
        <div class="provider-grid"></div>
        <div class="installer-detail"></div>
      </div>`;
    document.body.appendChild(dialog);
    const grid = dialog.querySelector(".provider-grid");
    const detail = dialog.querySelector(".installer-detail");

    const showMethod = (provider, index) => {
      const chosen = provider.methods[index];
      detail.querySelectorAll(".method-pill").forEach((pill, i) => pill.setAttribute("aria-pressed", String(i === index)));
      const body = detail.querySelector(".method-body");
      const account = chosen.kind === "caldav" || chosen.kind === "webdav";
      const folderOptions = (folders?.folders || []).map((folder) => `<option value="${esc(folder.path)}">${esc(folder.label)}</option>`).join("");
      body.innerHTML = `<span class="reliability-badge is-${chosen.level}">${RELIABILITY[chosen.level]}</span>
        <ol class="guide-steps">${chosen.steps.map((step) => `<li>${esc(step)}</li>`).join("")}</ol>
        ${chosen.kind ? `<form class="task-form installer-form" novalidate>
          <div class="form-grid">
            <label class="form-field">Nom<input name="name" maxlength="80" required value="${esc(provider.name)}" autocomplete="off"></label>
            <label class="form-field">Catégorie (facultative)<input name="category" maxlength="40" list="installerCategories" autocomplete="off"></label>
          </div>
          <datalist id="installerCategories">${allCategories().map((name) => `<option value="${esc(name)}">`).join("")}</datalist>
          ${chosen.kind === "local"
            ? folderOptions
              ? `<label class="form-field">Dossier<select name="path">${folderOptions}</select></label>`
              : '<p class="settings-source-detail">Aucun dossier autorisé sur le serveur. Ajoute <code>[sources] local_roots = ["/chemin"]</code> dans <code>config.toml</code>, puis redémarre Helvyx.</p>'
            : `<label class="form-field">Adresse<input name="url" type="${account ? "url" : "password"}" inputmode="url" autocomplete="off" spellcheck="false" placeholder="${esc(chosen.placeholder)}"></label>
              ${account ? `<div class="form-grid"><label class="form-field">Identifiant<input name="username" autocomplete="off"></label><label class="form-field">Mot de passe d’application<input name="password" type="password" autocomplete="new-password"></label></div>` : ""}`}
          <p class="test-result" role="status" hidden></p>
          <div class="form-actions"><button class="btn" type="button" data-test>Tester la connexion</button><button class="btn btn-primary" type="submit">${icons.check}<span>Ajouter et synchroniser</span></button></div>
        </form>` : ""}`;
      const form = body.querySelector("form");
      if (!form) return;
      const result = form.querySelector(".test-result");
      const report = (ok, message) => {
        result.hidden = false;
        result.className = `test-result ${ok ? "is-ok" : "is-err"}`;
        result.textContent = message;
      };
      // Returns { config } with only the fields this kind needs, or null after saying what is missing.
      const read = () => {
        const value = (name) => String(form.elements[name]?.value || "").trim();
        if (chosen.kind === "local") return value("path") ? { path: value("path") } : void report(false, "Aucun dossier disponible : configure local_roots sur le serveur.");
        const url = value("url");
        const scheme = { ics: /^(https|webcal|webcals):\/\//i, rss: /^https?:\/\//i, caldav: /^(https:\/\/|http:\/\/(127\.|\[::1\]))/i }[chosen.kind] || /^https:\/\//i;
        if (!scheme.test(url)) return void report(false, `L’adresse doit commencer par https://${chosen.kind === "ics" ? " ou webcal://" : ""}.`);
        if (!account) return { url };
        const username = value("username");
        const password = String(form.elements.password.value);
        if (!username || !password) return void report(false, "Saisis l’identifiant et le mot de passe.");
        return { url, username, password };
      };
      const busy = async (button, label, run) => {
        const old = button.innerHTML;
        button.disabled = true;
        button.textContent = label;
        try { await run(); } catch (failure) { report(false, failure.status === 404 ? "Ce serveur ne sait pas encore le faire : mets Helvyx à jour." : failure.message); }
        button.disabled = false;
        button.innerHTML = old;
      };
      form.querySelector("[data-test]").addEventListener("click", (event) => {
        const config = read();
        if (!config) return;
        result.hidden = true;
        busy(event.currentTarget, "Test en cours…", async () => {
          const test = await api("/api/sources/test", { method: "POST", body: JSON.stringify({ kind: chosen.kind, config }) });
          const sample = test.sample_titles?.length ? ` Par exemple : ${test.sample_titles.slice(0, 3).join(", ")}.` : "";
          report(test.ok, test.ok ? `Connexion réussie : ${plural(test.count, "élément")} trouvé${test.count > 1 ? "s" : ""}.${sample}` : [test.message, test.detail].filter(Boolean).join(" "));
        });
      });
      form.addEventListener("submit", (event) => {
        event.preventDefault();
        const name = String(form.elements.name.value).trim();
        if (!name) return report(false, "Donne un nom à la source.");
        const config = read();
        if (!config) return;
        busy(form.querySelector('[type="submit"]'), "Ajout et première synchro…", async () => {
          const added = await api("/api/sources", { method: "POST", body: JSON.stringify({ kind: chosen.kind, name, category: String(form.elements.category.value).trim() || null, ...config }) });
          dialog.close();
          toast(sourceSyncText(added.source?.name || name, added.sync));
          await refresh({ quiet: true });
        });
      });
    };

    const showProvider = (provider) => {
      grid.querySelectorAll(".provider-card").forEach((card) => card.setAttribute("aria-pressed", String(card.dataset.provider === provider.id)));
      detail.innerHTML = `<h3 class="panel-title">${esc(provider.name)}</h3>
        <div class="method-list" role="group" aria-label="Méthode de connexion">${provider.methods.map((entry, i) => `<button type="button" class="method-pill" data-method="${i}">${esc(entry.label)}</button>`).join("")}</div>
        <div class="method-body"></div>`;
      detail.querySelectorAll(".method-pill").forEach((pill) => pill.addEventListener("click", () => showMethod(provider, Number(pill.dataset.method))));
      showMethod(provider, 0);
    };

    const showTab = (id) => {
      dialog.querySelectorAll("[data-tab]").forEach((button) => button.setAttribute("aria-selected", String(button.dataset.tab === id)));
      const providers = PROVIDERS.filter((provider) => provider.tab === id);
      grid.innerHTML = providers.map((provider) => `<button type="button" class="provider-card" data-provider="${provider.id}" aria-pressed="false"><strong>${esc(provider.name)}</strong><small>${esc(provider.hint)}</small></button>`).join("");
      grid.hidden = !providers.length;
      detail.innerHTML = providers.length ? '<p class="panel-description">Choisis un service pour voir les étapes.</p>' : QUICK_STEPS;
    };

    dialog.querySelectorAll("[data-tab]").forEach((button) => button.addEventListener("click", () => showTab(button.dataset.tab)));
    grid.addEventListener("click", (event) => {
      const card = event.target.closest("[data-provider]");
      if (card) showProvider(PROVIDERS.find((provider) => provider.id === card.dataset.provider));
    });
    dialog.querySelector("[data-close]").addEventListener("click", () => dialog.close());
    dialog.addEventListener("click", (event) => { if (event.target === dialog) dialog.close(); });
    removeDialogOnClose(dialog);
    showTab(tab);
    dialog.showModal();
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
    ["today", "Aujourd’hui"], ["tasks", "Tâches"], ["calendar", "Agenda"],
    ["inbox", "Boîte de réception"], ["documents", "Documents"], ["notes", "Notes"], ["stats", "Statistiques"], ["trash", "Corbeille"], ["settings", "Réglages"],
  ];

  function typingTarget(target) {
    // A checkbox or a radio button takes no letters: the shortcuts stay alive on it.
    return target && (target.isContentEditable || target.matches?.("input:not([type=checkbox], [type=radio]), textarea, select"));
  }

  const PALETTE_RECENT_KEY = "helvyx-palette-recent";
  const GO_KEYS = { j: "today", t: "tasks", a: "calendar", b: "inbox", d: "documents", n: "notes", s: "stats", c: "trash", r: "settings" };
  const GO_LABELS = [["j", "Aujourd’hui"], ["t", "Tâches"], ["a", "Agenda"], ["b", "Boîte de réception"], ["d", "Documents"], ["n", "Notes"], ["s", "Statistiques"], ["c", "Corbeille"], ["r", "Réglages"]];
  let chordDeadline = 0; // "g" was pressed: the next key picks a page within 1.5 s

  const PALETTE_FILTERS = [["all", "Tout"], ["tasks", "Tâches"], ["notes", "Notes & Docs"], ["events", "Agenda"], ["views", "Pages & Actions"]];
  // What each kind of result opens. A record is also what "Récents" stores.
  const PALETTE_KINDS = {
    view: { hint: "Aller à", icon: (record) => record.view, open: (record) => navigate(record.view) },
    task: { hint: "Tâche", icon: () => "tasks", open: (record) => openTaskDetail(record.id) },
    note: { hint: "Note", icon: () => "notes", open: (record) => openKnowledge("note", record.id) },
    doc: { hint: "Document", icon: () => "documents", open: (record) => openKnowledge("doc", record.id) },
    event: {
      hint: "Événement", icon: () => "calendar",
      // The week of this occurrence: the event alone only knows the start of its series.
      open: async (record) => {
        state.agendaDay = startOfLocalDay(new Date(record.start)).toISOString();
        await navigate("calendar");
        openEventDialog(record.id);
      },
    },
  };

  // Recents: the last five places or items opened from the palette, kept on this device.
  const recordKey = (record) => `${record.kind}:${record.view ?? record.id}`;
  function readRecent() {
    try { return JSON.parse(localStorage.getItem(PALETTE_RECENT_KEY) || "[]").slice(0, 5); } catch { return []; }
  }
  function rememberRecent(record) {
    const next = [record, ...readRecent().filter((item) => recordKey(item) !== recordKey(record))].slice(0, 5);
    try { localStorage.setItem(PALETTE_RECENT_KEY, JSON.stringify(next)); } catch { /* private mode: recents are optional */ }
  }
  const recordItem = (group, record, extra) => ({ group, label: record.label, hint: PALETTE_KINDS[record.kind].hint, icon: PALETTE_KINDS[record.kind].icon(record), record, run: () => PALETTE_KINDS[record.kind].open(record), ...extra });

  // One row per event: its next occurrence, or the last one when all are past.
  function paletteEvents(list) {
    const now = Date.now();
    const byId = new Map();
    [...visibleEvents(list)].filter((event) => !event.hidden && !event.archived)
      .sort((a, b) => new Date(occStart(a)) - new Date(occStart(b)))
      .forEach((event) => {
        const kept = byId.get(event.id);
        if (!kept || new Date(occStart(kept)).getTime() < now) byId.set(event.id, event);
      });
    const isPast = (event) => new Date(event.occurrence_end || event.end_at || occStart(event)).getTime() < now;
    return [...byId.values()].sort((a, b) => Number(isPast(a)) - Number(isPast(b)) || (isPast(a) ? -1 : 1) * (new Date(occStart(a)) - new Date(occStart(b))));
  }

  function openPalette() {
    const previous = document.getElementById("palette");
    if (previous?.open) return;
    previous?.remove(); // still playing its exit motion
    const dialog = document.createElement("dialog");
    dialog.id = "palette";
    dialog.className = "palette";
    dialog.setAttribute("aria-label", "Commandes et recherche");
    dialog.innerHTML = `<div class="palette-panel">
      <div class="palette-search">${icons.search}
        <input type="text" role="combobox" aria-label="Rechercher" aria-expanded="true" aria-controls="paletteList" aria-autocomplete="list" placeholder="Rechercher une tâche, une note, un événement, une page…" autocomplete="off" enterkeyhint="go">
        <button class="palette-clear" type="button" aria-label="Effacer" hidden>${icons.close}</button></div>
      <div class="palette-filters" role="tablist" aria-label="Filtrer la recherche">${PALETTE_FILTERS.map(([key, label]) => `<button type="button" role="tab" aria-controls="paletteList" aria-selected="${key === "all"}" data-palette-filter="${key}">${esc(label)}</button>`).join("")}</div>
      <ul class="palette-list" id="paletteList" role="listbox" aria-label="Résultats"></ul>
      <p class="palette-hint"><kbd>↑</kbd><kbd>↓</kbd> choisir · <kbd>Entrée</kbd> ouvrir · <kbd>Échap</kbd> fermer · <kbd>?</kbd> raccourcis</p>
    </div>`;
    document.body.appendChild(dialog);
    const input = dialog.querySelector("input");
    const list = dialog.querySelector("#paletteList");
    const clear = dialog.querySelector(".palette-clear");
    const filters = dialog.querySelector(".palette-filters");
    // What is already in memory shows at once; the fresh lists replace it when they arrive.
    const data = { tasks: state.allTasks || [], notes: notesUI.notes, docs: state.documents, events: state.events };
    let loading = 4;
    let filter = "all";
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
      clear.hidden = !input.value;
      const shows = (name) => filter === name || filter === "all";
      const limit = filter === "all" ? 5 : 30;
      const matches = (...parts) => fold(parts.filter(Boolean).join(" ")).includes(query);
      // With nothing typed, "Tout" stays on recents, pages and actions; a chosen filter lists its items.
      const pick = (name, build) => (shows(name) && (query || filter === name) ? build() : []);
      const recents = !query && filter === "all" ? readRecent().map((record) => recordItem("Récents", record)) : [];
      const found = [
        ...pick("tasks", () => data.tasks.filter((task) => task.status !== "dismissed" && matches(task.title, task.category, ...taskTags(task)))
          .sort((a, b) => Number(a.status === "done") - Number(b.status === "done")).slice(0, limit)
          .map((task) => recordItem("Tâches", { kind: "task", id: task.id, label: task.title }, {
            hint: `${task.status === "done" ? "Terminée" : task.status === "late" ? "En retard" : "Tâche"}${task.due_at ? ` · ${dueLabel(task, { weekday: "short" })}` : ""}`,
            icon: task.status === "done" ? "check" : "tasks",
          }))),
        ...pick("notes", () => data.notes.filter((note) => matches(note.title, note.category, ...noteTags(note))).slice(0, limit)
          .map((note) => recordItem("Notes", { kind: "note", id: note.id, label: note.title || "Sans titre" }))),
        ...pick("notes", () => data.docs.filter((doc) => matches(doc.title, docCategory(doc))).slice(0, limit)
          .map((doc) => recordItem("Documents", { kind: "doc", id: doc.id, label: doc.title }, { hint: DOCUMENT_KINDS[documentKind(doc)].label }))),
        ...pick("events", () => paletteEvents(data.events.filter((event) => matches(event.title, event.category, event.location))).slice(0, limit)
          .map((event) => recordItem("Agenda", { kind: "event", id: event.id, label: event.title, start: occStart(event) }, { hint: formatDate(occStart(event), { weekday: "short", dateOnly: Boolean(event.all_day) }) }))),
      ];
      const views = !shows("views") ? [] : PALETTE_VIEWS.filter(([, label]) => matches(label))
        .map(([view, label]) => recordItem("Aller à", { kind: "view", view, label }));
      const newTask = { group: "Actions", label: typed ? `Nouvelle tâche : « ${typed} »` : "Nouvelle tâche", hint: "Action", icon: "add", run: () => openTaskComposer({ title: typed }) };
      const otherActions = [
        { group: "Actions", label: "Nouvelle note", hint: "Action", icon: "notes", run: async () => { await navigate("notes"); document.getElementById("noteNew")?.click(); } },
        { group: "Actions", label: "Nouvel événement", hint: "Action", icon: "calendar", run: async () => { await navigate("calendar"); openEventDialog(); } },
        { group: "Actions", label: "Guide d’installation", hint: "Action", icon: "settings", run: () => openInstallerWizard() },
        { group: "Actions", label: "Clore la journée", hint: "Action", icon: "check", run: () => openShutdown() },
        { group: "Actions", label: "Synchroniser maintenant", hint: "Action", icon: "sync", run: () => syncAll() },
      ].filter((action) => matches(action.label));
      // Typed text can always become a task, but after the actions it names ("synchro" + Entrée synchronises).
      const actions = !shows("views") ? [] : query ? [...otherActions, newTask] : [newTask, ...otherActions];
      items = [...recents, ...found, ...views, ...actions];
      index = Math.min(index, Math.max(items.length - 1, 0));
      let group = "";
      list.innerHTML = items.map((item, i) => {
        const heading = item.group !== group ? `<li class="palette-group" role="presentation">${esc(item.group)}</li>` : "";
        group = item.group;
        return `${heading}<li id="palette-${i}" role="option" aria-selected="${i === index}" data-index="${i}">${icons[item.icon] || ""}<span class="palette-label">${esc(item.label)}</span><span class="palette-kind">${esc(item.hint)}</span></li>`;
      }).join("")
        || `<li class="palette-empty" role="option" aria-disabled="true">${loading ? "Recherche…" : "Aucun résultat."}</li>`;
      input.setAttribute("aria-activedescendant", items.length ? `palette-${index}` : "");
      list.querySelector('[aria-selected="true"]')?.scrollIntoView({ block: "nearest" });
    };
    // A list that arrives late must not move the row the user has already reached with the arrows.
    const load = (name, request) => request.catch(() => data[name]).then((list) => {
      loading -= 1;
      data[name] = list;
      const chosen = index ? items[index] : null;
      render();
      const at = chosen ? items.findIndex((item) => item.group === chosen.group && item.label === chosen.label && item.record?.id === chosen.record?.id) : -1;
      if (at >= 0 && at !== index) { index = at; render(); }
    });
    input.addEventListener("input", () => { index = 0; render(); });
    clear.addEventListener("click", () => { input.value = ""; index = 0; render(); input.focus(); });
    filters.addEventListener("mousedown", (event) => event.preventDefault()); // focus stays in the field: the arrows keep working
    filters.addEventListener("click", (event) => {
      const tab = event.target.closest("[data-palette-filter]");
      if (!tab) return;
      filter = tab.dataset.paletteFilter;
      filters.querySelectorAll("[data-palette-filter]").forEach((button) => button.setAttribute("aria-selected", String(button === tab)));
      tab.scrollIntoView({ block: "nearest", inline: "nearest" });
      index = 0;
      render();
      if (document.activeElement === tab) input.focus(); // chosen with the keyboard
    });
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
    load("tasks", recentTasks());
    load("notes", api("/api/notes").then((result) => result.notes));
    load("docs", api("/api/documents"));
    load("events", api("/api/events"));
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
    openInstallerWizard,
    openItem,
    openTask,
    openTasks,
    openTaskDetail,
    moveTask,
    restoreTrashItem,
    setTaskMode,
    clearTaskFilters,
    shiftAgenda,
    openAgendaDay,
    backToMonth,
    agendaMonthKey,
    setAgendaMode,
    toggleHiddenEvents,
    openEventDialog,
    openPalette,
    snoozeTask,
    primaryAction,
    openTaskComposer,
    openTaskEditor,
    refresh,
    removeSource,
    retryConnection,
    saveReschedule,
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
