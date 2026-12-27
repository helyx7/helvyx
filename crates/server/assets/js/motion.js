
  // ---------- Motion ----------
  // Only what a click of the user explains. The styles are in w6-motion.css: this file puts classes on and never delays an action.
  const prefersReduced = () => document.documentElement.classList.contains("reduce-motion") || matchMedia("(prefers-reduced-motion: reduce)").matches;

  // A row that leaves is already `hidden` for the rest of the page: the class only keeps it in view until it is gone.
  // `inert`, so a double click cannot send the action twice.
  const taskRows = (id) => document.querySelectorAll(`#pageView [data-task-id="${id}"]`);
  function settleRow(row) {
    row.classList.remove("is-leaving", "is-returning", "is-inked");
    row.inert = false;
  }
  function moveRows({ id, action }, way) {
    taskRows(id).forEach((row) => {
      settleRow(row);
      if (action === "complete") {
        const title = row.querySelector(".task-title, .task-card-title, button:not(.task-mark)");
        if (title) title.dataset.ink = title.textContent;
        row.classList.add("is-inked");
      }
      row.classList.add(way);
      row.inert = way === "is-leaving";
    });
  }
  // 3. Page: content fades and slides 12 px on an opaque surface. Background refreshes never animate.
  const VIEW_ENTER = ["view-enter", "view-enter-left", "view-enter-right"];
  let viewEnterObserver = null;
  function animateViewSwitch(from, to) {
    const page = document.getElementById("pageView");
    viewEnterObserver?.disconnect();
    page.classList.remove(...VIEW_ENTER);
    if (prefersReduced()) return;
    const step = Math.sign(VIEWS.indexOf(to) - VIEWS.indexOf(from));
    viewEnterObserver = new MutationObserver((_, observer) => {
      observer.disconnect();
      page.classList.add(step > 0 ? "view-enter-right" : step < 0 ? "view-enter-left" : "view-enter");
    });
    viewEnterObserver.observe(page, { childList: true });
  }

  // 4. Panel: fold/unfold rollmenu and close popover menus with compositor-only motion (reversible).
  function toggleRollmenu(menu, open) {
    const panel = menu.querySelector(".rollmenu-panel");
    const inner = menu.querySelector(".rollmenu-inner");
    const trigger = menu.querySelector(".rollmenu-trigger");
    trigger?.setAttribute("aria-expanded", String(open));
    if (panel) panel.inert = !open;
    state.openRolls[open ? "add" : "delete"](menu.dataset.roll);
    if (open) {
      menu.classList.remove("is-closing");
      menu.dataset.open = "true";
      return;
    }
    if (!inner || prefersReduced()) {
      menu.classList.remove("is-closing");
      menu.dataset.open = "false";
      return;
    }
    menu.classList.add("is-closing");
    onMotionEnd(inner, () => {
      if (!menu.classList.contains("is-closing")) return;
      menu.classList.remove("is-closing");
      menu.dataset.open = "false";
    });
  }
  function closePopoverMenu(menu) {
    if (!menu?.open) return;
    const list = menu.querySelector(":scope > .move-menu-list");
    if (!list || prefersReduced()) {
      menu.classList.remove("is-closing");
      menu.open = false;
      return;
    }
    if (menu.classList.contains("is-closing")) return;
    menu.classList.add("is-closing");
    onMotionEnd(list, () => {
      if (!menu.classList.contains("is-closing")) return;
      menu.classList.remove("is-closing");
      menu.open = false;
    });
  }
  document.addEventListener("click", (event) => {
    const summary = event.target.closest?.("details.row-more > summary, details.move-menu > summary");
    if (!summary) return;
    const menu = summary.parentElement;
    if (menu.open && !menu.classList.contains("is-closing")) {
      event.preventDefault();
      closePopoverMenu(menu);
    }
  });
  document.addEventListener("toggle", (event) => {
    const menu = event.target;
    if (menu.matches?.("details.row-more, details.move-menu") && menu.open) menu.classList.remove("is-closing");
  }, true);

  // 6. Row: single animationend handler for both row movements and page transitions.
  let hideRowsAfterLeave = false;
  function hidePendingRowsWithMotion() {
    if (prefersReduced()) { hidePendingRows(); return; }
    hideRowsAfterLeave = true;
  }
  function glideSiblingsClosed(group, hideFn) {
    if (!group || prefersReduced()) { hideFn(); return; }
    const rows = [...group.querySelectorAll(".task-row:not([hidden])")];
    const before = new Map(rows.map((row) => [row, row.getBoundingClientRect().top]));
    hideFn();
    const duration = cssMs("--t-row-out");
    const ease = cssToken("--e-move") || "cubic-bezier(.65, 0, .35, 1)";
    if (!duration) return;
    rows.forEach((row) => {
      if (row.hidden) return;
      const dy = before.get(row) - row.getBoundingClientRect().top;
      if (Math.abs(dy) >= 1) row.animate([{ transform: `translateY(${dy}px)` }, { transform: "none" }], { duration, easing: ease });
    });
  }
  document.addEventListener("animationend", (event) => {
    if (["row-leave", "row-return"].includes(event.animationName)) {
      const row = event.target;
      const shouldHide = hideRowsAfterLeave && event.animationName === "row-leave";
      if (shouldHide) hideRowsAfterLeave = false;
      const group = row.closest(".task-group");
      settleRow(row);
      if (shouldHide) glideSiblingsClosed(group, hidePendingRows);
    }
    if (["uncover-right", "uncover-left", "arrive"].includes(event.animationName)) {
      const page = document.getElementById("pageView");
      if (page && (event.target === page || event.target.parentElement === page)) page.classList.remove(...VIEW_ENTER);
    }
  });

  // Read motion durations/curves from the single CSS token table in w6-motion.css.
  const cssToken = (name) => getComputedStyle(document.documentElement).getPropertyValue(name).trim();
  const cssMs = (name) => {
    const raw = cssToken(name);
    const value = parseFloat(raw) || 0;
    return raw.endsWith("ms") ? value : value * 1000;
  };

  // 7. Whoosh: Agenda day/period strip (next/prev/today) and layout morph (Month/Week/Day/List).
  // Reusable for Statistics period switches and Today date changes.
  const AGENDA_MODES = ["day", "week", "month", "list"];
  let agendaSlide = null; // { kind: "day"|"layout", step, until, snap }
  let whooshAnims = [];
  let whooshCleanup = null;
  let chartsSeen = false; // the charts of this visit of Statistiques are drawn already

  function cancelWhoosh() {
    whooshAnims.forEach((anim) => { try { anim.cancel(); } catch { /* ended */ } });
    whooshAnims = [];
    whooshCleanup?.();
    whooshCleanup = null;
  }

  function snapshotAgenda() {
    const page = document.getElementById("pageView");
    const agenda = page?.querySelector(".agenda:not(.whoosh-ghost)");
    if (!agenda) return null;
    const rect = agenda.getBoundingClientRect();
    const ghost = agenda.cloneNode(true);
    ghost.removeAttribute("id");
    ghost.querySelectorAll("[id]").forEach((el) => el.removeAttribute("id"));
    ghost.setAttribute("aria-hidden", "true");
    ghost.inert = true;
    ghost.classList.add("whoosh-ghost");
    const shared = new Map();
    const collect = (selector, keyOf) => {
      agenda.querySelectorAll(selector).forEach((el) => {
        const key = keyOf(el);
        if (key && !shared.has(key)) shared.set(key, el.getBoundingClientRect());
      });
    };
    collect(".agenda-day.is-today", () => "today");
    collect(".agenda-day[id]", (el) => el.id);
    const views = page.querySelector(".agenda-views");
    const activeTab = views?.querySelector('[aria-pressed="true"]');
    const tabRect = activeTab && views ? {
      left: activeTab.getBoundingClientRect().left - views.getBoundingClientRect().left,
      top: activeTab.getBoundingClientRect().top - views.getBoundingClientRect().top,
      width: activeTab.offsetWidth,
      height: activeTab.offsetHeight,
    } : null;
    return { ghost, height: Math.ceil(rect.height), width: Math.ceil(rect.width), shared, tabRect };
  }

  function playWhoosh(agenda, { kind, step, snap }) {
    cancelWhoosh();
    if (prefersReduced() || !agenda) return;
    const duration = cssMs("--t-whoosh");
    const outMs = cssMs("--t-page-out");
    const moveEase = cssToken("--e-move") || "cubic-bezier(.65, 0, .35, 1)";
    const inEase = cssToken("--e-in") || "cubic-bezier(.22, 1, .36, 1)";
    const outEase = cssToken("--e-out") || "cubic-bezier(.4, 0, 1, 1)";
    if (!duration) return;

    const parent = agenda.parentElement;
    if (!parent) return;
    const stage = document.createElement("div");
    stage.className = "whoosh-stage";
    const newHeight = Math.ceil(agenda.getBoundingClientRect().height);
    const keepHeight = Math.max(snap?.height || 0, newHeight);
    if (keepHeight) stage.style.minHeight = `${keepHeight}px`;
    parent.insertBefore(stage, agenda);
    stage.appendChild(agenda);
    if (snap?.ghost) stage.appendChild(snap.ghost);

    const anims = [];
    let slideIndicator = null;
    let activeBtn = null;
    if (kind === "day") {
      const dir = step > 0 ? 1 : -1;
      const travel = Math.min(240, Math.round((snap?.width || agenda.getBoundingClientRect().width || 600) * 0.25));
      if (snap?.ghost) {
        anims.push(snap.ghost.animate(
          [{ transform: "translateX(0)", opacity: 1 }, { transform: `translateX(${-dir * travel}px)`, opacity: 0 }],
          { duration, easing: moveEase, fill: "forwards" },
        ));
      }
      anims.push(agenda.animate(
        [{ transform: `translateX(${dir * travel}px)`, opacity: 0 }, { transform: "translateX(0)", opacity: 1 }],
        { duration, easing: moveEase, fill: "none" },
      ));
      const title = document.querySelector("#pageView .agenda-title");
      if (title) {
        anims.push(title.animate(
          [{ transform: `translateX(${dir * 12}px)`, opacity: 0 }, { transform: "translateX(0)", opacity: 1 }],
          { duration, easing: moveEase, fill: "none" },
        ));
      }
    } else {
      // Layout change: old ghost fades out in 120 ms, new content fades in after it (320 ms total);
      // shared elements (today, matching days, matching events) travel from old rect to new rect.
      if (snap?.ghost) {
        anims.push(snap.ghost.animate(
          [{ opacity: 1 }, { opacity: 0 }],
          { duration: outMs, easing: outEase, fill: "forwards" },
        ));
      }
      anims.push(agenda.animate(
        [{ opacity: 0 }, { opacity: 1 }],
        { duration: Math.max(0, duration - outMs), delay: outMs, easing: inEase, fill: "backwards" },
      ));
      if (snap?.shared?.size) {
        const move = (selector, keyOf) => {
          agenda.querySelectorAll(selector).forEach((el) => {
            const oldRect = snap.shared.get(keyOf(el));
            if (!oldRect) return;
            const now = el.getBoundingClientRect();
            const dx = oldRect.left - now.left;
            const dy = oldRect.top - now.top;
            if (Math.abs(dx) < 1 && Math.abs(dy) < 1) return;
            anims.push(el.animate(
              [{ transform: `translate(${dx}px, ${dy}px)` }, { transform: "none" }],
              { duration, easing: moveEase, fill: "none" },
            ));
          });
        };
        move(".agenda-day.is-today", () => "today");
        move(".agenda-day[id]", (el) => el.id);
      }
      const views = document.querySelector("#pageView .agenda-views");
      activeBtn = views?.querySelector('[aria-pressed="true"]');
      if (views && activeBtn && snap?.tabRect) {
        const viewsRect = views.getBoundingClientRect();
        const nowRect = activeBtn.getBoundingClientRect();
        const toLeft = nowRect.left - viewsRect.left;
        const toTop = nowRect.top - viewsRect.top;
        const toWidth = activeBtn.offsetWidth;
        const toHeight = activeBtn.offsetHeight;
        slideIndicator = document.createElement("span");
        slideIndicator.className = "whoosh-indicator";
        slideIndicator.setAttribute("aria-hidden", "true");
        slideIndicator.style.width = `${toWidth}px`;
        slideIndicator.style.height = `${toHeight}px`;
        slideIndicator.style.transform = `translate(${toLeft}px, ${toTop}px)`;
        slideIndicator.style.borderRadius = getComputedStyle(activeBtn).borderRadius;
        activeBtn.classList.add("is-sliding-bg");
        views.prepend(slideIndicator);
        const sx = snap.tabRect.width / Math.max(1, toWidth);
        anims.push(slideIndicator.animate(
          [
            { transform: `translate(${snap.tabRect.left}px, ${snap.tabRect.top}px) scaleX(${sx})` },
            { transform: `translate(${toLeft}px, ${toTop}px) scaleX(1)` },
          ],
          { duration, easing: moveEase, fill: "forwards" },
        ));
      }
    }

    const cleanup = () => {
      snap?.ghost?.remove();
      slideIndicator?.remove();
      activeBtn?.classList.remove("is-sliding-bg");
      if (stage.isConnected && agenda.parentElement === stage) {
        stage.parentElement.insertBefore(agenda, stage);
        stage.remove();
      }
      whooshAnims = [];
      whooshCleanup = null;
    };
    whooshAnims = anims;
    whooshCleanup = cleanup;
    Promise.allSettled(anims.map((anim) => anim.finished)).then(() => {
      if (whooshCleanup === cleanup) cleanup();
    });
  }

  const pageMotion = new MutationObserver(() => {
    const page = document.getElementById("pageView");
    if (state.view !== "stats") chartsSeen = false;
    else if (!chartsSeen && page.querySelector(".stats-grid")) {
      chartsSeen = true;
      if (!state.quietRefresh && !prefersReduced()) page.querySelectorAll(".ink-days, .hm-grid, .cat-bar, .meter").forEach((chart) => chart.classList.add("is-drawing"));
    }
    const agenda = agendaSlide && page.querySelector(".agenda");
    if (!agenda) return;
    const pending = agendaSlide;
    agendaSlide = null;
    if (performance.now() < pending.until) playWhoosh(agenda, pending);
  });
  // The page container is drawn again at each login.
  new MutationObserver(() => {
    const page = document.getElementById("pageView");
    if (page) pageMotion.observe(page, { childList: true });
  }).observe(root, { childList: true });

  /* 1. Press: every button, tab, row and tick gives way at pointer down, Enter or Space. */
const PRESS_TARGET = 'button, summary, [role="button"], [role="tab"], [role="option"], .segmented label, .pick-chip, .agenda-toggle, .link-chip';
const PRESS_FLAT = ".task-row, .inbox-row, .note-row, .palette-list li, .move-menu-list button, .rollmenu-trigger, .settings-nav-item, .more-action, .agenda-task-open, .task-title, .task-card-title";
let pressing = null;
function releasePress() {
  if (!pressing) return;
  pressing.classList.remove("is-pressing", "is-press-flat");
  pressing = null;
}
function startPress(target) {
  releasePress();
  if (!target || prefersReduced() || target.disabled || target.getAttribute("aria-disabled") === "true") return;
  pressing = target;
  target.classList.add("is-pressing");
  if (target.matches(PRESS_FLAT)) target.classList.add("is-press-flat");
}
document.addEventListener("pointerdown", (event) => {
  if (event.button !== 0 && event.pointerType === "mouse") return;
  startPress(event.target.closest?.(PRESS_TARGET));
}, { capture: true, passive: true });
document.addEventListener("pointerup", releasePress, { capture: true, passive: true });
document.addEventListener("pointercancel", releasePress, { capture: true, passive: true });
document.addEventListener("pointerleave", releasePress, { passive: true });
window.addEventListener("blur", releasePress, { passive: true });
document.addEventListener("keyup", releasePress, { capture: true, passive: true });

  // 2. Stretch: one shared pill for every icon-only button.
  // Pointer hover waits --t-stretch-delay (80 ms); keyboard focus opens at once; touch opens on press for 900 ms.
  function iconButton(icon, label, { className = "btn btn-icon btn-quiet", ariaLabel = label, attrs = "" } = {}) {
    return `<button class="${className}" type="button" aria-label="${esc(ariaLabel)}"${attrs ? ` ${attrs}` : ""}>${icons[icon] || icon}<span>${esc(label)}</span></button>`;
  }
  const STRETCH_TOUCH_MS = 900;
  const stretchDelay = () => parseFloat(getComputedStyle(document.documentElement).getPropertyValue("--t-stretch-delay")) || 0;
  let stretchEl = null;
  let stretchFor = null;
  let stretchOpenTimer = null;
  let stretchCloseTimer = null;
  function ensureStretch() {
    if (stretchEl?.isConnected) return stretchEl;
    stretchEl = document.createElement("span");
    stretchEl.className = "stretch-pill";
    stretchEl.setAttribute("popover", "manual");
    stretchEl.setAttribute("aria-hidden", "true");
    document.body.appendChild(stretchEl);
    return stretchEl;
  }
  function isIconOnly(button) {
    if (!button || button.disabled || !button.matches(".btn-icon, .palette-clear, .topbar .btn")) return false;
    const span = button.querySelector(":scope > span");
    if (span && getComputedStyle(span).display !== "none" && !button.classList.contains("btn-icon") && span.getBoundingClientRect().width > 2) return false;
    return Boolean(stretchLabel(button));
  }
  function stretchLabel(button) {
    return button.getAttribute("aria-label")?.trim() || button.querySelector(":scope > span")?.textContent.trim() || "";
  }
  function positionStretch(pill, button) {
    const rect = button.getBoundingClientRect();
    const rightFree = innerWidth - rect.right - 8;
    const leftFree = rect.left - 8;
    const left = rightFree < 120 && leftFree > rightFree;
    pill.classList.toggle("is-left", left);
    pill.style.height = `${Math.max(36, Math.round(rect.height))}px`;
    pill.style.top = `${Math.round(rect.top + (rect.height - Math.max(36, Math.round(rect.height))) / 2)}px`;
    pill.style.left = "auto";
    pill.style.right = "auto";
    if (left) pill.style.right = `${Math.round(innerWidth - rect.left + 8)}px`;
    else pill.style.left = `${Math.round(rect.right + 8)}px`;
    const width = pill.offsetWidth;
    if (!left && rect.right + 8 + width > innerWidth - 8) pill.style.left = `${Math.max(8, Math.round(innerWidth - width - 8))}px`;
    if (left && rect.left - 8 - width < 8) pill.style.right = `${Math.max(8, Math.round(innerWidth - width - 8))}px`;
  }
  function closeStretch() {
    clearTimeout(stretchOpenTimer);
    clearTimeout(stretchCloseTimer);
    stretchOpenTimer = stretchCloseTimer = null;
    stretchFor = null;
    if (!stretchEl) return;
    stretchEl.classList.remove("is-open");
    const hide = () => {
      if (!stretchEl.classList.contains("is-open") && stretchEl.showPopover && stretchEl.matches(":popover-open")) {
        stretchEl.hidePopover();
      }
    };
    if (prefersReduced()) hide();
    else onMotionEnd(stretchEl, hide);
  }
  function showStretch(button, { touch = false } = {}) {
    clearTimeout(stretchOpenTimer);
    clearTimeout(stretchCloseTimer);
    stretchOpenTimer = stretchCloseTimer = null;
    if (!isIconOnly(button)) return closeStretch();
    const pill = ensureStretch();
    const text = stretchLabel(button);
    pill.textContent = text;
    stretchFor = button;
    if (pill.showPopover && !pill.matches(":popover-open")) pill.showPopover();
    positionStretch(pill, button);
    // Flush layout once so the transition plays from closed state.
    if (!prefersReduced()) void pill.offsetWidth;
    pill.classList.add("is-open");
    if (touch) stretchCloseTimer = setTimeout(closeStretch, STRETCH_TOUCH_MS);
  }
  function scheduleStretch(button) {
    clearTimeout(stretchOpenTimer);
    if (!isIconOnly(button)) return;
    const delay = prefersReduced() ? 0 : stretchDelay();
    if (!delay) showStretch(button);
    else stretchOpenTimer = setTimeout(() => showStretch(button), delay);
  }
  document.addEventListener("pointerover", (event) => {
    if (event.pointerType === "touch") return;
    const button = event.target.closest?.("button");
    if (button && button !== stretchFor && isIconOnly(button)) scheduleStretch(button);
  }, { passive: true });
  document.addEventListener("pointerout", (event) => {
    if (event.pointerType === "touch") return;
    const button = event.target.closest?.("button");
    if (button && (button === stretchFor || stretchOpenTimer) && !button.contains(event.relatedTarget)) closeStretch();
  }, { passive: true });
  document.addEventListener("pointerdown", (event) => {
    const button = event.target.closest?.("button");
    if (event.pointerType === "touch" && isIconOnly(button)) showStretch(button, { touch: true });
    else if (button && button === stretchFor) closeStretch();
  }, { passive: true });
  document.addEventListener("focusin", (event) => {
    const button = event.target.closest?.("button");
    if (button?.matches(":focus-visible") && isIconOnly(button)) showStretch(button);
  });
  document.addEventListener("focusout", (event) => {
    if (event.target.closest?.("button") === stretchFor) closeStretch();
  });
  window.addEventListener("scroll", () => { if (stretchFor) closeStretch(); }, { capture: true, passive: true });
  window.addEventListener("resize", () => { if (stretchFor) closeStretch(); }, { passive: true });

  // Wait for an element's CSS transition/animation to finish, with a safe fallback read from computed style (no hardcoded duration).
  function onMotionEnd(el, done) {
    let called = false;
    const finish = () => {
      if (called) return;
      called = true;
      clearTimeout(timer);
      el.removeEventListener("transitionend", onEnd);
      el.removeEventListener("animationend", onEnd);
      done();
    };
    const onEnd = (event) => { if (event.target === el) finish(); };
    if (!el?.isConnected || prefersReduced()) { done(); return; }
    const style = getComputedStyle(el);
    const parseMs = (list) => list.split(",").reduce((max, part) => {
      const trimmed = part.trim();
      const num = parseFloat(trimmed) || 0;
      return Math.max(max, trimmed.endsWith("ms") ? num : num * 1000);
    }, 0);
    const total = Math.max(
      parseMs(style.transitionDuration) + parseMs(style.transitionDelay),
      parseMs(style.animationDuration) + parseMs(style.animationDelay),
    );
    if (!total) { done(); return; }
    el.addEventListener("transitionend", onEnd);
    el.addEventListener("animationend", onEnd);
    const timer = setTimeout(finish, total + 60);
  }

  // What a click changed is read by comparing before (capture) and after (bubble) its own handlers.
  let caller = null; // where the last click was: { x, y, at }
  let beforeClick = {};
  document.addEventListener("click", (event) => {
    const box = (event.target.closest("button, a, summary, label, [role=button]") || event.target).getBoundingClientRect();
    caller = box.width ? { x: box.left + box.width / 2, y: box.top + box.height / 2, at: performance.now() } : null;
    const snap = state.view === "calendar" && event.target.closest(".agenda-nav, .agenda-views, .agenda-back") ? snapshotAgenda() : null;
    beforeClick = { pending: state.pendingAction, day: agendaDay().getTime(), mode: state.agendaMode, snap };
  }, { capture: true, passive: true });
  document.addEventListener("click", (event) => {
    if (prefersReduced()) return;
    const pending = state.pendingAction;
    if (pending && pending !== beforeClick.pending) {
      if (taskRows(pending.id).length) moveRows(pending, "is-leaving");
      else if (hideRowsAfterLeave) { hideRowsAfterLeave = false; hidePendingRows(); }
    } else if (!pending && beforeClick.pending && event.target.closest(".toast-action")) moveRows(beforeClick.pending, "is-returning");
    event.target.closest("[data-agenda-tick]")?.classList.add("is-ticked");
    const modeChanged = state.agendaMode !== beforeClick.mode;
    const dayStep = agendaDay().getTime() - beforeClick.day;
    const step = modeChanged ? AGENDA_MODES.indexOf(state.agendaMode) - AGENDA_MODES.indexOf(beforeClick.mode) : dayStep;
    if (step && state.view === "calendar") {
      agendaSlide = { kind: modeChanged ? "layout" : "day", step, until: performance.now() + 800, snap: beforeClick.snap };
    }
  }, { passive: true });

  // 5. Centered panel (rules.md, section 9): one modal rectangle at a time, focus returned on close, no prototype patching.
  function removeDialogOnClose(dialog) {
    dialog.addEventListener("close", () => {
      onMotionEnd(dialog, () => { if (!dialog.open) dialog.remove(); });
    }, { once: true });
  }
  const seenOpenDialogs = new WeakSet();
  const dialogReturnFocus = new WeakMap();
  function onDialogOpened(dialog) {
    if (!dialog.open || seenOpenDialogs.has(dialog)) return;
    // One rectangle at a time: close any previous modal dialog cleanly.
    document.querySelectorAll("dialog[open]").forEach((other) => {
      if (other !== dialog) other.close();
    });
    seenOpenDialogs.add(dialog);
    const active = document.activeElement;
    if (active && active !== document.body && !dialog.contains(active)) {
      dialogReturnFocus.set(dialog, active);
    }
    if (dialog.matches(":modal")) prepareDialogOpen(dialog);
    // rules.md section 9: if the 12 px backdrop blur causes a frame over 34 ms, fall back to the 60 % veil alone.
    if (!prefersReduced() && !document.documentElement.classList.contains("no-blur")) {
      let last = performance.now();
      let left = 4;
      const checkBlur = (now) => {
        if (!dialog.open) return;
        if (now - last > 34) {
          document.documentElement.classList.add("no-blur");
          return;
        }
        last = now;
        if (--left > 0) requestAnimationFrame(checkBlur);
      };
      requestAnimationFrame((now) => { last = now; requestAnimationFrame(checkBlur); });
    }
    dialog.addEventListener("close", () => {
      seenOpenDialogs.delete(dialog);
      const opener = dialogReturnFocus.get(dialog);
      dialogReturnFocus.delete(dialog);
      if (opener?.isConnected && !document.querySelector("dialog[open]")) {
        opener.focus({ preventScroll: true });
      }
    }, { once: true });
  }
  new MutationObserver((mutations) => {
    for (const mutation of mutations) {
      if (mutation.target.tagName === "DIALOG" && mutation.target.hasAttribute("open")) {
        onDialogOpened(mutation.target);
      }
    }
  }).observe(document.body, { subtree: true, attributes: true, attributeFilter: ["open"] });
  // A shortcut (Ctrl+K, n) has no place on the screen. Enter on a button sends its click after this.
  document.addEventListener("keydown", (event) => {
    caller = null;
    if ((event.key === "Enter" || event.key === " ") && !event.repeat && !event.target.matches?.("input, textarea, select, [contenteditable]")) {
      startPress(event.target.closest?.(PRESS_TARGET));
    }
  }, { capture: true, passive: true });
