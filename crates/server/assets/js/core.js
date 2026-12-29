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
    refreshHeld: 0, // the last refresh that gave up just before it drew: the user had begun to type
    pageOpening: false, // a page the user asked for is not drawn yet
    healthProblems: 0, // count from /api/health, drives where Réglages opens
    taskIndex: new Map(), // tasks as last rendered, read by the edit form
    ptrBusy: false,
    counts: { trash: 0, inbox: 0 },
    version: "", // version of the running binary, from /api/config
    openRolls: new Set(), // open .rollmenu ids, kept across re-renders
  };
  const UNDO_DELAY = 8000;
  const LIVE_VIEWS = ["today", "tasks", "calendar", "settings", "trash"];
  const START_PREF = () => (["today", "tasks", "calendar", "inbox"].includes(readPref("start", "today")) ? readPref("start", "today") : "today");
  const VIEWS = ["today", "tasks", "calendar", "inbox", "documents", "notes", "stats", "trash", "settings"];
  const PWA_CACHE_VERSION = "helvyx-shell-v49";

  // One set: a 24 by 24 grid, one 1.75 stroke, round ends. Only the brand mark and solid dots differ.
  const icon = (body) => `<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.75" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">${body}</svg>`;
  const icons = {
    today: icon('<rect x="3.5" y="5" width="17" height="15.5" rx="2"/><path d="M8 3.5v3M16 3.5v3M3.5 9.5h17"/><circle cx="12" cy="15" r="2" fill="currentColor" stroke="none"/>'),
    tasks: icon('<path d="m4 6.5 1.7 1.7 2.8-3M11.5 6.5H20M4 12l1.7 1.7 2.8-3M11.5 12H20M4 17.5l1.7 1.7 2.8-3M11.5 17.5H20"/>'),
    calendar: icon('<rect x="3.5" y="5" width="17" height="15.5" rx="2"/><path d="M8 3.5v3M16 3.5v3M3.5 9.5h17M8 13h2M14 13h2M8 16.5h2M14 16.5h2"/>'),
    look: icon('<circle cx="12" cy="12" r="8.5"/><path d="M12 3.5v17M12 8h7.500M12 12h8.500M12 16h7.500"/>'),
    inbox: icon('<rect x="3.5" y="4.5" width="17" height="15" rx="2"/><path d="M3.5 13h4.2l1.6 2.5h5.4l1.6-2.5h4.2"/>'),
    documents: icon('<path d="M6.5 3.5h7l4.5 4.5v10.5a2 2 0 0 1-2 2h-9.5a2 2 0 0 1-2-2v-13a2 2 0 0 1 2-2Z"/><path d="M13 3.5v4.5h5M8.5 12h7M8.5 15.5h5"/>'),
    notes: icon('<path d="M12.5 4.5H6a2 2 0 0 0-2 2V18a2 2 0 0 0 2 2h11.5a2 2 0 0 0 2-2v-6.5"/><path d="M17.3 3.9a1.85 1.85 0 0 1 2.6 2.6l-7.9 7.9-3.4.8.8-3.4Z"/>'),
    settings: icon('<circle cx="12" cy="12" r="2.6"/><path d="M9.95 6.04L10.28 3.17L13.72 3.17L14.05 6.04L16.13 7.25L18.79 6.1L20.51 9.07L18.18 10.8L18.18 13.2L20.51 14.93L18.79 17.9L16.13 16.75L14.05 17.96L13.72 20.83L10.28 20.83L9.95 17.96L7.87 16.75L5.21 17.9L3.49 14.93L5.82 13.2L5.82 10.8L3.49 9.07L5.21 6.1L7.87 7.25Z"/>'),
    stats: icon('<path d="M4 4v14a2 2 0 0 0 2 2h14"/><path d="M9 16.5v-4M13.5 16.5v-9M18 16.5v-7"/>'),
    more: icon('<circle cx="5" cy="12" r="1.35" fill="currentColor" stroke="none"/><circle cx="12" cy="12" r="1.35" fill="currentColor" stroke="none"/><circle cx="19" cy="12" r="1.35" fill="currentColor" stroke="none"/>'),
    add: icon('<path d="M12 5v14M5 12h14"/>'),
    sync: icon('<path d="M19.2 10.5A7.2 7.2 0 0 0 6.8 7L4.8 9M4.8 4.8V9H9M4.8 13.5A7.2 7.2 0 0 0 17.2 17L19.2 15M19.2 19.2V15H15"/>'),
    check: icon('<path d="m4.5 12.5 5 5 10-11"/>'),
    search: icon('<circle cx="10.75" cy="10.75" r="6.25"/><path d="m15.3 15.3 4.7 4.7"/>'),
    close: icon('<path d="m6 6 12 12M18 6 6 18"/>'),
    chevronUp: icon('<path d="m6 15 6-6 6 6"/>'),
    chevronDown: icon('<path d="m6 9 6 6 6-6"/>'),
    chevronLeft: icon('<path d="m15 6-6 6 6 6"/>'),
    chevronRight: icon('<path d="m9 6 6 6-6 6"/>'),
    pin: icon('<path d="M12 20.5s-6.5-5.2-6.5-10.2a6.5 6.5 0 0 1 13 0c0 5-6.5 10.2-6.5 10.2Z"/><circle cx="12" cy="10.2" r="2.2"/>'),
    pushpin: icon('<path d="M9 4h6M10 4v5.5L7.5 12v2h9v-2L14 9.5V4M12 14v6.5"/>'),
    bell: icon('<path d="M6.5 10a5.5 5.5 0 0 1 11 0v4.2l1.8 2.3H4.7l1.8-2.3Z"/><path d="M9.8 19a2.2 2.2 0 0 0 4.4 0"/>'),
    bellOff: icon('<path d="M17.5 14V10a5.5 5.5 0 0 0-8.6-4.5M6.5 10.2v4L4.7 16.5h11.8"/><path d="M9.8 19a2.2 2.2 0 0 0 4.4 0M4.5 4.5l15 15"/>'),
    clock: icon('<circle cx="12" cy="12" r="8"/><path d="M12 7.5V12l3.2 2"/>'),
    alert: icon('<path d="M10.4 4.8 3.6 17a1.8 1.8 0 0 0 1.6 2.7h13.6a1.8 1.8 0 0 0 1.6-2.7L13.6 4.8a1.8 1.8 0 0 0-3.2 0Z"/><path d="M12 9.2v3.4"/><circle cx="12" cy="16.1" r="1.15" fill="currentColor" stroke="none"/>'),
    trash: icon('<path d="M4.5 6.5h15M9.5 6.5V5a1.5 1.5 0 0 1 1.5-1.5h2A1.5 1.5 0 0 1 14.5 5v1.5M6.5 6.5l.8 12a2 2 0 0 0 2 1.8h5.4a2 2 0 0 0 2-1.8l.8-12M10 10.5v5.5M14 10.5v5.5"/>'),
    logout: icon('<path d="M9.5 4H6a2 2 0 0 0-2 2v12a2 2 0 0 0 2 2h3.5M15.5 8l4 4-4 4M19.5 12H9.5"/>'),
    moon: icon('<path d="M19.5 14.4A7.6 7.6 0 0 1 9.6 4.5a7.8 7.8 0 1 0 9.9 9.9Z"/>'),
    sun: icon('<circle cx="12" cy="12" r="3.8"/><path d="M12 3.8v1.9M12 18.3v1.9M4.9 4.9l1.4 1.4M17.7 17.7l1.4 1.4M3.8 12h1.9M18.3 12h1.9M4.9 19.1l1.4-1.4M17.7 6.3l1.4-1.4"/>'),
    globe: icon('<circle cx="12" cy="12" r="8"/><path d="M4 12h16M12 4a11 11 0 0 1 0 16M12 4a11 11 0 0 0 0 16"/>'),
    palette: icon('<path d="M12 4a8 8 0 1 0 0 16c1.2 0 1.8-.9 1.8-1.8 0-.5-.2-.9-.5-1.3-.3-.3-.4-.7-.4-1.2 0-.9.8-1.7 1.8-1.7H17a3 3 0 0 0 3-3A7.5 7.5 0 0 0 12 4Z"/><circle cx="8" cy="12.4" r="1.2" fill="currentColor" stroke="none"/><circle cx="10" cy="8.4" r="1.2" fill="currentColor" stroke="none"/><circle cx="14.8" cy="8.6" r="1.2" fill="currentColor" stroke="none"/>'),
    filter: icon('<path d="M4 5.5h16l-6.2 7.2v5.3l-3.6 2v-7.3Z"/>'),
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
    ? `<a href="${esc(url)}" target="_blank" rel="noreferrer">${t("Ouvrir la source")}</a>`
    : `<span>${esc(url)}</span>`;
  const ITEM_KIND_LABELS = { task: "Tâche", event: "Événement", assignment: "Échéance", note: "Note", document: "Document", mail: "Mail", message: "Message" };
  const kindLabel = (kind) => t(ITEM_KIND_LABELS[kind] || kind || "");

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
      if (options.signal?.aborted) throw cause; // dropped by the page itself: the server is not down
      const failure = new Error(t("Le serveur Helvyx ne répond pas. Vérifie ta connexion et que l’hôte est allumé."));
      failure.offline = true;
      failure.cause = cause;
      setServerOnline(false);
      throw failure;
    }
    // Dropped after the answer came: its status must not change the login or offline state.
    if (options.signal?.aborted) throw new DOMException("Aborted", "AbortError");
    if ([502, 503, 504].includes(response.status)) {
      const failure = new Error(t("Le serveur Helvyx ne répond pas. Vérifie ta connexion et que l’hôte est allumé."));
      failure.offline = true;
      setServerOnline(false);
      throw failure;
    }
    const wasAway = !state.serverOnline;
    setServerOnline(true);
    if (response.status === 401) {
      const failure = new Error(t("La session a expiré. Connecte-toi à nouveau."));
      failure.unauthorized = true;
      if (state.user) showLogin(failure.message);
      throw failure;
    }
    // Any request may be the first to find the server again: the outage closed the live stream.
    if (wasAway && state.user) reopenStream();
    const contentType = response.headers.get("content-type") || "";
    const payload = contentType.includes("json")
      ? await response.json()
      : await response.text();
    if (!response.ok) {
      const failure = new Error(
        typeof payload === "object" && payload?.error
          ? payload.error
          : t("La demande a échoué ({0}). Réessaie.", [response.status]),
      );
      failure.status = response.status;
      failure.payload = payload;
      throw failure;
    }
    return payload;
  }

  // One undo bar component (rules.md, section 10): compact, centered, pause on hover/focus/hidden, Ctrl+Z, swipe down on phone.
  let pendingUndo = null;
  let toastState = null; // { action, remaining, startedAt, timer, countTimer, paused, viaKeyboard }
  let toastElBound = false;
  function commitPendingUndo(options) {
    const pending = pendingUndo;
    if (!pending) return;
    pendingUndo = null;
    pending.commit?.(options);
  }
  // Sends what the bar still holds and closes it: from here "Annuler" could not keep its promise.
  function endPendingUndo(options) {
    if (!pendingUndo?.commit) return;
    commitPendingUndo(options);
    hideToastNode(document.getElementById("helvyxToast"));
  }
  const toastOpen = (node) => Boolean(node.showPopover) && node.matches(":popover-open");
  function clearToastTimers() {
    clearTimeout(state.toastTimer);
    clearInterval(toastState?.countTimer);
    state.toastTimer = null;
  }
  // The only clock of an undo: the action behind the bar has none of its own, it is told the time that is left.
  function updateToastCountdown(node) {
    if (!toastState?.action) return;
    const { action, pending, paused, remaining, startedAt } = toastState;
    const left = Math.max(0, paused ? remaining : remaining - (performance.now() - startedAt));
    if (action.hold?.(left, paused) === false) return expireToast(node, action, pending);
    const num = node.querySelector(".toast-count-num");
    if (num) num.textContent = `${Math.ceil(left / 1000)} s`;
  }
  function hideToastNode(node, { commit = false } = {}) {
    clearToastTimers();
    toastState = null;
    node.classList.remove("is-visible", "is-paused", "is-counting");
    node.style.removeProperty("--toast-drag");
    node.classList.remove("is-dragging");
    if (commit) commitPendingUndo();
    onMotionEnd(node, () => {
      if (!node.classList.contains("is-visible")) {
        node.querySelector(".toast-action")?.remove();
        node.classList.remove("has-action");
        if (toastOpen(node)) node.hidePopover();
      }
    });
  }
  function expireToast(node, action, pending) {
    hideToastNode(node);
    if (action && pendingUndo === pending) commitPendingUndo();
  }
  function scheduleToastTimer(node) {
    clearTimeout(state.toastTimer);
    if (!toastState || toastState.paused) return;
    const { action, pending } = toastState;
    toastState.startedAt = performance.now();
    state.toastTimer = setTimeout(() => expireToast(node, action, pending), Math.max(0, toastState.remaining));
  }
  function setToastPaused(node, paused) {
    if (!toastState?.action || toastState.paused === paused) return;
    if (paused) {
      toastState.remaining = Math.max(0, toastState.remaining - (performance.now() - toastState.startedAt));
      clearTimeout(state.toastTimer);
      toastState.paused = true;
      node.classList.add("is-paused");
    } else {
      toastState.paused = false;
      node.classList.remove("is-paused");
      scheduleToastTimer(node);
    }
    updateToastCountdown(node);
  }
  function bindToastNode(node) {
    if (toastElBound) return;
    toastElBound = true;
    const pause = () => setToastPaused(node, true);
    const resume = () => {
      if (node.matches(":hover") || node.contains(document.activeElement) || document.hidden) return;
      setToastPaused(node, false);
    };
    node.addEventListener("pointerenter", pause);
    node.addEventListener("pointerleave", resume);
    node.addEventListener("focusin", pause);
    node.addEventListener("focusout", () => setTimeout(resume, 0));
    let startY = null;
    let dragY = 0;
    node.addEventListener("touchstart", (event) => {
      pause();
      if (event.touches.length === 1) startY = event.touches[0].clientY;
      dragY = 0;
    }, { passive: true });
    node.addEventListener("touchmove", (event) => {
      if (startY === null || event.touches.length !== 1) return;
      const dy = event.touches[0].clientY - startY;
      if (dy <= 0) return;
      dragY = dy;
      node.classList.add("is-dragging");
      node.style.setProperty("--toast-drag", `${Math.round(dy)}px`);
    }, { passive: true });
    node.addEventListener("touchend", () => {
      startY = null;
      node.classList.remove("is-dragging");
      node.style.removeProperty("--toast-drag");
      if (dragY > 48) hideToastNode(node, { commit: true });
      else resume();
    }, { passive: true });
    node.addEventListener("touchcancel", () => {
      startY = null;
      node.classList.remove("is-dragging");
      node.style.removeProperty("--toast-drag");
      resume();
    }, { passive: true });
  }
  function toast(message, action = null) {
    const node = document.getElementById("helvyxToast");
    if (!node) return;
    bindToastNode(node);
    const merge = Boolean(action?.key) && pendingUndo?.key === action.key;
    if (!merge) commitPendingUndo();
    clearToastTimers();
    node.textContent = "";
    node.classList.remove("is-paused", "is-dragging");
    node.style.removeProperty("--toast-drag");
    const isUndo = Boolean(action);
    if (isUndo) {
      const icon = document.createElement("span");
      icon.className = "toast-icon";
      icon.innerHTML = icons.check;
      node.append(icon);
    }
    const text = document.createElement("span");
    text.className = "toast-msg";
    text.textContent = message;
    text.title = message;
    node.append(text);
    node.classList.toggle("has-action", isUndo);
    let pending = null;
    if (action) {
      pending = { key: action.key ?? null, commit: action.commit ?? null };
      pendingUndo = pending;
      const button = document.createElement("button");
      button.type = "button";
      button.className = "toast-action";
      const label = document.createElement("span");
      label.textContent = action.label;
      button.append(label);
      const isMac = /Mac|iPhone|iPad/.test(navigator.platform || "");
      const kbd = document.createElement("kbd");
      kbd.className = "toast-kbd";
      kbd.textContent = isMac ? "⌘Z" : "Ctrl Z";
      button.append(kbd);
      const runUndo = async (viaKeyboard = false) => {
        if (pendingUndo === pending) pendingUndo = null;
        hideToastNode(node);
        try {
          await action.run(viaKeyboard);
        } catch (failure) {
          toast(failure?.message || t("La demande a échoué ({0}). Réessaie.", [""]), { label: t("Réessayer"), run: () => runUndo(viaKeyboard) });
        }
      };
      button.addEventListener("click", () => runUndo(Boolean(toastState?.viaKeyboard)), { once: true });
      node.append(button);
      const num = document.createElement("span");
      num.className = "toast-count-num";
      num.setAttribute("aria-hidden", "true");
      node.append(num);
      const closeWrap = document.createElement("span");
      closeWrap.innerHTML = iconButton("close", t("Fermer"), { className: "btn btn-icon btn-quiet toast-close" });
      const closeBtn = closeWrap.firstElementChild;
      closeBtn.addEventListener("click", () => hideToastNode(node, { commit: true }));
      node.append(closeBtn);
    }
    const duration = action ? UNDO_DELAY : 2400;
    toastState = { action, pending, remaining: duration, startedAt: performance.now(), paused: false, countTimer: null, viaKeyboard: false };
    node.classList.add("is-visible");
    if (node.showPopover && !toastOpen(node)) node.showPopover();
    node.classList.remove("is-counting");
    if (action) {
      node.style.setProperty("--toast-ms", `${UNDO_DELAY}ms`);
      void node.offsetWidth; // restarts the countdown bar when one undo toast replaces another
      node.classList.add("is-counting");
      updateToastCountdown(node);
      toastState.countTimer = setInterval(() => updateToastCountdown(node), 250);
    }
    scheduleToastTimer(node);
    // A bar that replaces another one under the pointer gets no pointerenter.
    if (action && matchMedia("(hover: hover)").matches && node.matches(":hover")) setToastPaused(node, true);
  }
  document.addEventListener("keydown", (event) => {
    if (!toastState?.action || event.shiftKey || event.altKey) return;
    if (!(event.ctrlKey || event.metaKey) || event.key.toLowerCase() !== "z") return;
    if (typingTarget(event.target)) return;
    const btn = document.querySelector("#helvyxToast.is-visible .toast-action");
    if (!btn) return;
    event.preventDefault();
    toastState.viaKeyboard = true;
    btn.click();
  });
  // A hidden page may never come back: what waits for the bar is sent, and the bar closes. An undo that works on what is
  // already saved (the trash) stays, and its time stands still.
  document.addEventListener("visibilitychange", () => {
    const node = document.getElementById("helvyxToast");
    if (document.hidden) {
      endPendingUndo({ keepalive: true });
      if (node) setToastPaused(node, true);
    } else if (node && !node.matches(":hover") && !node.contains(document.activeElement)) {
      setToastPaused(node, false);
    }
  });
  window.addEventListener("pagehide", () => endPendingUndo({ keepalive: true }));

  // The place of the drawing of an empty page: one per screen, filled by the style.
  const EMPTY_ART = `<i class="art" data-art="empty" aria-hidden="true"></i>`;

  // The day of the month, one element per figure: a style can make a flap clock or cast letters of it.
  const dateDigits = (date) => [...String(date.getDate())].map((digit) => `<span class="digit" data-d="${digit}"><b>${digit}</b></span>`).join("");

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
  // The hub's own categories, in the words the user gave them. The starters only fill a hub that has none.
  function allCategories(current = "") {
    const own = (state.categories || []).map((category) => category.name);
    return [...new Set([current, ...(own.length ? own : STARTER_CATEGORIES.map((name) => t(name)))].filter(Boolean))];
  }
  async function loadCategories() {
    if (!state.categories) state.categories = await api("/api/categories").catch(() => null);
  }
  // Value of [data-pattern]: the category wins when it says something, else the kind of thing.
  function categoryPattern(kind, category) {
    const name = String(category || "").toLowerCase();
    if (/perso|santé|famille|health|family/.test(name)) return "personal";
    if (/étude|etude|cours|école|ecole|stud(y|ies)|school|module/.test(name)) return "study";
    if (/travail|work|projet|boulot|admin/.test(name)) return "work";
    return ["meeting", "note", "doc", "feed"].includes(kind) ? kind : "doc";
  }

  // ---------- Rollmenu: animated accordion ----------
  function rollmenu(id, title, body) {
    const open = state.openRolls.has(id);
    return `<div class="rollmenu" data-open="${open}" data-roll="${id}">
      <button type="button" class="rollmenu-trigger" aria-expanded="${open}" aria-controls="roll-${id}"><span>${title}</span><span class="rollmenu-chev">${icons.chevronDown}</span></button>
      <div class="rollmenu-panel" id="roll-${id}" ${open ? "" : "inert"}><div class="rollmenu-inner">${body}</div></div>
    </div>`;
  }
  document.addEventListener("click", (event) => {
    const trigger = event.target.closest?.(".rollmenu-trigger");
    if (!trigger) return;
    const menu = trigger.closest(".rollmenu");
    toggleRollmenu(menu, menu.dataset.open !== "true");
  });

  // ---------- Reload cooldown: one 30 s window for every "reload the sources" gesture ----------
  const RELOAD_COOLDOWN_MS = 30000;
  let cooldownTimer = null;
  function cooldownLeft() {
    const left = Number(readPref("last-reload", "0")) + RELOAD_COOLDOWN_MS - Date.now();
    // A stamp from the future (clock moved back) never blocks for longer than one window.
    return left > 0 && left <= RELOAD_COOLDOWN_MS ? Math.ceil(left / 1000) : 0;
  }
  const cooldownMessage = (seconds) => t("Déjà actualisé à l’instant. Réessaie dans {0} s.", [seconds]);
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
      box.innerHTML = `<div class="code-head"><span class="code-lang">${esc(lang || t("texte"))}</span><button type="button" class="code-copy-btn">${t("Copier")}</button></div>`;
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
      if (!document.execCommand("copy")) return toast(t("Sélectionne le texte puis copie-le."));
      getSelection().removeAllRanges();
    }
    button.textContent = t("Copié");
    button.classList.add("is-copied");
    setTimeout(() => { button.textContent = t("Copier"); button.classList.remove("is-copied"); }, 1500);
  }

  // The server stores a note without a title as « Sans titre », in every language: shown in the language of the page.
  const noteTitle = (title) => (!title || title === "Sans titre" ? t("Sans titre") : title);
  const linkChip = (type, id, label) => `<button type="button" class="link-chip" data-chip="${type}:${Number(id)}">${icons[{ note: "notes", doc: "documents", event: "calendar" }[type]]}<span>${esc(label)}</span></button>`;

  document.addEventListener("click", (event) => {
    const language = event.target.closest?.("[data-lang]:is(button)");
    if (language) return changeLanguage(language.dataset.lang);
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
      if (!menu.contains(event.target)) closePopoverMenu(menu);
    });
  });
  document.addEventListener("keydown", (event) => {
    if (event.key !== "Escape") return;
    const menu = event.target.closest?.(`:is(${POPOVER_MENUS})[open]`) || document.querySelector(`:is(${POPOVER_MENUS})[open]`);
    if (!menu) return;
    event.preventDefault(); // keep an enclosing <dialog> open
    closePopoverMenu(menu);
    menu.querySelector(":scope > summary")?.focus();
  });

  // plural(1, "élément") -> "1 élément", plural(3, "élément") -> "3 éléments". English: "0 items", "1 item".
  function plural(count, singular, pluralForm = `${singular}s`) {
    const n = Number(count) || 0;
    return `${n} ${t((lang() === "en" ? n === 1 : n <= 1) ? singular : pluralForm)}`;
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
    // A field hidden with its form keeps focus for a moment: only a visible field counts. The quick line that was just sent has nothing to lose.
    if (active && view.contains(active) && active.matches(TEXT_FIELDS) && active.getClientRects().length && !(active.dataset.sent && !active.value)) return true;
    if (view.querySelector(".reschedule-form:not([hidden]), form[data-dirty]")) return true;
    return Boolean(document.querySelector("dialog[open]"));
  }

