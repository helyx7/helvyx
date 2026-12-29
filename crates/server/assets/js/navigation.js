  const PHONE = window.matchMedia("(max-width: 767px)");

  // History: one entry per page, plus one per opened layer (dialog, sheet, open note or document, settings
  // section), so Back (mouse, browser, Android) closes the layer first, then goes to the previous page.
  // Each entry holds { view, depth }: depth is the number of layers open above that page.
  const backLayers = [];
  const viewScroll = {}; // where each page was scrolled when it was left
  let placeToFind = 0; // where the page being opened goes once it is drawn, by whichever refresh draws it
  let focusNext = null; // moves the focus once the page is drawn, by whichever refresh draws it (leadOn)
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

  // Every modal dialog: a visible Retour button on the phone, and a history entry. Called by motion.js when open changes.
  function prepareDialogOpen(dialog) {
    if (!dialog.querySelector(":scope [data-phone-back]")) {
      const back = document.createElement("button");
      back.type = "button";
      back.className = "btn btn-quiet phone-back";
      back.dataset.phoneBack = "";
      back.textContent = t("Retour");
      back.addEventListener("click", () => dialog.close());
      const head = dialog.querySelector(".sheet-head, .dialog-head, .task-form-head, .palette-head");
      (head || dialog.firstElementChild || dialog).prepend(back);
    }
    const drop = pushBackLayer(() => { if (dialog.open) dialog.close(); }, dialog);
    dialog.addEventListener("close", drop, { once: true });
  }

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

  // A page change asked by the user (or the app): it adds one history entry, except for the first page
  // after the login (and a redirect of it), which replaces the current one.
  // `filter`: what Notes & Docs shows at first ("notes" from the phone's « Plus », which has an entry for each).
  function navigate(view, { replace = !root.dataset.currentView, filter } = {}) {
    if (view === "more") return openMoreMenu();
    if (replace || view !== state.view) {
      // Layers of the page being left lose their entry; a dialog that stays open gets one on the new page.
      backLayers.splice(0, backLayers.length, ...backLayers.filter((layer) => layer.dialog?.open));
      sectionLayer = null;
      wantedPage = { view, replace };
    }
    // With problems pending, Réglages opens on État du hub (the dot's target); Back shows the menu.
    if (view === "settings") state.settingsSection = state.healthProblems ? "status" : null;
    const shown = showView(view, 0, filter);
    settleHistory();
    return shown;
  }

  // Renders a page without touching history.
  async function showView(view, scroll = 0, filter = view === "documents" ? "documents" : "all") {
    endPendingUndo();
    if (view === "notes" || view === "documents") notesUI.filter = filter;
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
      if (root.dataset.shownView) viewScroll[root.dataset.shownView] = placeToFind || main.scrollTop;
      main.scrollTop = 0;
      placeToFind = scroll;
    }
    root.dataset.shownView = view;
    await refresh();
  }

  function primaryAction() {
    const newNote = document.getElementById("noteNew");
    if (newNote) newNote.click();
    else if (state.view === "calendar") openEventDialog();
    else openTaskComposer();
  }

  // quiet: background refresh (timer, SSE, after an action). No skeleton, scroll kept,
  // and skipped entirely while the user is typing or has a form open.
  // background: nobody waits for it, so it lets a running movement end before it draws (superseded, in motion.js).
  async function refresh({ quiet = false, background = false } = {}) {
    if (quiet && !LIVE_VIEWS.includes(state.view) && state.view !== "stats") {
      focusNext = null;
      return;
    }
    if (quiet && userIsEditing()) {
      focusNext = null;
      state.refreshPending = true; // run once the user is done (see flushPendingRefresh)
      return;
    }
    state.refreshPending = false;
    if (!quiet) state.pageOpening = true;
    const seq = ++state.refreshSeq;
    const main = root.querySelector(".app-main");
    let scrollTop = main ? main.scrollTop : 0;
    const follow = () => { scrollTop = main.scrollTop; }; // the user may read on while the answer is on its way
    main?.addEventListener("scroll", follow, { passive: true });
    // Drawing empties the page for a moment, and the browser scrolls it up: from there on it is not the user who scrolls.
    // The place is kept for the refresh that ends the drawing, if a newer one takes over.
    const drawing = new MutationObserver(() => {
      main.removeEventListener("scroll", follow);
      if (quiet) placeToFind ||= scrollTop;
      if (document.querySelector("#pageView > .skeleton-shape")) return;
      drawing.disconnect();
      state.pageOpening = false; // the page is in place, even if its rows still come or a newer refresh takes over
    });
    if (main) drawing.observe(document.getElementById("pageView"), { childList: true });
    // The render replaces every row: remember which descriptions the user opened, and reopen them.
    const openDescriptions = quiet
      ? new Set([...root.querySelectorAll("details.desc[open][data-desc-key]")].map((el) => el.dataset.descKey))
      : null;
    const focusKey = quiet ? focusSignature(document.activeElement) : null;
    state.quietRefresh = quiet;
    state.backgroundRefresh = background;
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
      if (seq !== state.refreshSeq || seq === state.refreshHeld) return;
      state.pageOpening = false;
      if (!quiet && state.view !== "today") loadTrashCount();
      hidePendingRows();
      if (openDescriptions?.size) {
        root.querySelectorAll("details.desc[data-desc-key]").forEach((el) => { el.open = openDescriptions.has(el.dataset.descKey); });
      }
      if (main && (quiet || placeToFind)) main.scrollTop = placeToFind || scrollTop;
      placeToFind = 0;
      if (focusKey) restoreFocus(focusKey);
      focusNext?.();
      paintCooldown();
    } catch (failure) {
      if (seq !== state.refreshSeq) return;
      // A failed background update keeps what is on screen; only a view the user opened shows the error page.
      if (quiet) {
        if (!failure.offline && !failure.unauthorized) toast(t("Mise à jour impossible : {0}", [failure.message]));
      } else {
        state.pageOpening = false;
        renderError(failure);
      }
    } finally {
      drawing.disconnect();
      main?.removeEventListener("scroll", follow);
      if (seq === state.refreshSeq) {
        focusNext = null;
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
    const row = element.closest("[data-source-id], [data-task-id], [data-event-id], [data-past-event-id], section[id]");
    return {
      row: row ? `[${row.dataset.sourceId ? "data-source-id" : row.dataset.taskId ? "data-task-id" : row.dataset.eventId ? "data-event-id" : row.dataset.pastEventId ? "data-past-event-id" : "id"}="${row.dataset.sourceId || row.dataset.taskId || row.dataset.eventId || row.dataset.pastEventId || row.id}"]` : null,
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

