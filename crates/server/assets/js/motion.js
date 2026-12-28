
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
    if (from !== to) chartsSeen = false;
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

  // Drawing a page takes longer than a frame, and a movement that runs meanwhile would stop. So the page that the user asked
  // for is drawn in a few frames, and one that comes from the background waits for the end of the movements.
  const nextPaint = () => new Promise((done) => {
    const limit = setTimeout(done, 100); // a hidden tab paints nothing
    requestAnimationFrame(() => setTimeout(() => { clearTimeout(limit); done(); }));
  });
  const drawsInSteps = () => !prefersReduced() && !document.hidden && (!state.quietRefresh || Boolean(nextWhoosh));
  async function motionIdle() {
    const short = document.getAnimations().filter((anim) => anim.playState === "running" && Number(anim.effect?.getComputedTiming().endTime) <= 500);
    await Promise.race([Promise.allSettled(short.map((anim) => anim.finished)), new Promise((done) => setTimeout(done, 500))]);
  }
  // Asked by a page between reading its data and drawing it: does a newer refresh own the page, or has the user begun to type
  // while the answers travelled? A page that is being opened is drawn anyway: the field belongs to the one before.
  async function superseded(seq) {
    if (seq === state.refreshSeq && state.backgroundRefresh) await motionIdle();
    if (seq !== state.refreshSeq) return true;
    if (!state.quietRefresh || state.pageOpening || !userIsEditing()) return false;
    state.refreshHeld = seq;
    state.refreshPending = true; // run once the user is done (flushPendingRefresh)
    return true;
  }
  // `shell` holds an empty box, `content` gives what goes in it. False when another page took the place in between.
  async function drawInSteps(page, shell, selector, content) {
    clearTimeout(skeletonTimer); // the page is here: a late skeleton must not replace it
    const steps = drawsInSteps();
    cancelWhoosh();
    page.innerHTML = shell;
    const box = page.querySelector(selector);
    const enter = steps ? leaveWhoosh(box) : null;
    if (steps) await nextPaint();
    if (!box.isConnected) return false;
    const html = content(); // writing it takes as long as laying it out: a frame for each
    if (steps) await nextPaint();
    if (!box.isConnected) return false;
    box.innerHTML = html;
    enter?.();
    return true;
  }

  // 7. Whoosh: another day or period (Agenda, Statistiques) goes by as one strip, another layout of the Agenda fades while the
  // days travel to their new place. The old content leaves with the first frame, the new one comes with the third.
  const AGENDA_MODES = ["day", "week", "month", "list"];
  const WHOOSH_BOX = ":is(.agenda, .stats-content):not(.whoosh-ghost)";
  const WHOOSH_CHOICE = "#pageView :is(.agenda-views, .stats-periods)";
  let nextWhoosh = null; // { kind: "day"|"layout", step, until, snap }: what the last click asked for
  let whooshAnims = [];
  let whooshCleanup = null;
  let chartsSeen = false; // the charts of this visit of Statistiques are drawn already

  function cancelWhoosh() {
    whooshAnims.forEach((anim) => { try { anim.cancel(); } catch { /* ended */ } });
    whooshAnims = [];
    whooshCleanup?.();
    whooshCleanup = null;
  }

  // Where the chosen button of a segmented choice is: the mark slides from the old place to the new one.
  function chosenTab(group) {
    const button = group?.querySelector('[aria-pressed="true"]');
    if (!button) return null;
    const [from, box] = [group.getBoundingClientRect(), button.getBoundingClientRect()];
    return { button, left: box.left - from.left, top: box.top - from.top, width: button.offsetWidth, height: button.offsetHeight, radius: getComputedStyle(button).borderRadius };
  }
  const agendaDays = (box) => [...box.querySelectorAll(".agenda-day")].map((el) => [el.classList.contains("is-today") ? "today" : el.id, el]);

  function snapshotWhoosh() {
    // Between the two frames the new box is still empty: the old content is what the user sees.
    const box = document.querySelector(`#pageView ${WHOOSH_BOX}:not(:empty)`) || document.querySelector("#pageView .whoosh-ghost");
    if (!box) return null;
    const rect = box.getBoundingClientRect();
    const ghost = box.cloneNode(true);
    ghost.querySelectorAll("[id]").forEach((el) => el.removeAttribute("id"));
    ghost.setAttribute("aria-hidden", "true");
    ghost.inert = true;
    ghost.classList.add("whoosh-ghost");
    return { ghost, height: Math.ceil(rect.height), width: Math.ceil(rect.width), days: new Map(agendaDays(box).map(([key, el]) => [key, el.getBoundingClientRect()])), tab: chosenTab(document.querySelector(WHOOSH_CHOICE)) };
  }

  // First frame: the old content, the title and the mark start. Returns what the last frame does once the box is filled.
  function leaveWhoosh(box) {
    const asked = nextWhoosh;
    nextWhoosh = null;
    const duration = cssMs("--t-whoosh");
    if (!asked?.snap || performance.now() > asked.until || !duration) return null;
    const { kind, step, snap } = asked;
    const outMs = cssMs("--t-page-out");
    const [moveEase, inEase, outEase] = ["--e-move", "--e-in", "--e-out"].map(cssToken);
    const dir = step > 0 ? 1 : -1;
    const travel = Math.min(240, Math.round(snap.width * 0.25));
    const tab = chosenTab(document.querySelector(WHOOSH_CHOICE)); // read before anything changes
    const stage = document.createElement("div");
    stage.className = "whoosh-stage";
    stage.style.minHeight = `${snap.height}px`;
    box.replaceWith(stage);
    stage.append(box, snap.ghost);

    const leaving = kind === "day"
      ? snap.ghost.animate([{ transform: "translateX(0)", opacity: 1 }, { transform: `translateX(${-dir * travel}px)`, opacity: 0 }], { duration, easing: moveEase, fill: "forwards" })
      : snap.ghost.animate([{ opacity: 1 }, { opacity: 0 }], { duration: outMs, easing: outEase, fill: "forwards" });
    const anims = whooshAnims = [leaving];
    const title = kind === "day" && document.querySelector("#pageView :is(.agenda-title, .page-head:has(.stats-periods) .page-subtitle)");
    if (title) anims.push(title.animate([{ transform: `translateX(${dir * 12}px)`, opacity: 0 }, { transform: "translateX(0)", opacity: 1 }], { duration, easing: moveEase }));
    let mark = null;
    if (tab && snap.tab && (Math.abs(tab.left - snap.tab.left) >= 1 || Math.abs(tab.top - snap.tab.top) >= 1)) {
      mark = document.createElement("span");
      mark.className = "whoosh-indicator";
      mark.setAttribute("aria-hidden", "true");
      Object.assign(mark.style, { width: `${tab.width}px`, height: `${tab.height}px`, borderRadius: tab.radius });
      tab.button.classList.add("is-sliding-bg");
      tab.button.parentElement.append(mark);
      anims.push(mark.animate([
        { transform: `translate(${snap.tab.left}px, ${snap.tab.top}px) scaleX(${snap.tab.width / Math.max(1, tab.width)})` },
        { transform: `translate(${tab.left}px, ${tab.top}px) scaleX(1)` },
      ], { duration, easing: moveEase, fill: "forwards" }));
    }
    const cleanup = whooshCleanup = () => {
      snap.ghost.remove();
      mark?.remove();
      tab?.button.classList.remove("is-sliding-bg");
      if (stage.isConnected) stage.replaceWith(box);
    };

    return () => {
      if (whooshCleanup !== cleanup) return;
      if (kind === "day") {
        const entering = box.animate([{ transform: `translateX(${dir * travel}px)`, opacity: 0 }, { transform: "translateX(0)", opacity: 1 }], { duration, easing: moveEase });
        entering.currentTime = leaving.currentTime; // one strip: both halves are at the same place of the way
        anims.push(entering);
      } else {
        const moved = agendaDays(box).map(([key, el]) => [el, snap.days.get(key), el.getBoundingClientRect()]);
        anims.push(box.animate([{ opacity: 0 }, { opacity: 1 }], { duration: Math.max(0, duration - outMs), delay: outMs, easing: inEase, fill: "backwards" }));
        moved.forEach(([el, old, now]) => {
          if (!old || (Math.abs(old.left - now.left) < 1 && Math.abs(old.top - now.top) < 1)) return;
          anims.push(el.animate([{ transform: `translate(${old.left - now.left}px, ${old.top - now.top}px)` }, { transform: "none" }], { duration, easing: moveEase }));
        });
      }
      Promise.allSettled(anims.map((anim) => anim.finished)).then(() => { if (whooshCleanup === cleanup) cancelWhoosh(); });
    };
  }

  // The charts draw themselves once for each visit of Statistiques.
  function drawCharts(page) {
    if (chartsSeen || prefersReduced()) return;
    chartsSeen = true;
    page.querySelectorAll(".ink-days, .meter").forEach((chart) => chart.classList.add("is-drawing"));
  }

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
  // It never lies over a neighbour: without free room beside the button, its name is a plain tooltip.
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
  // Does the label lie over a control or a text? The pill takes no pointer, so the page answers for what is under it.
  function stretchCovers(box) {
    const seen = new Set(), range = document.createRange();
    // Every 8 px, and the last pixel of each side.
    const points = (from, to) => [...Array(Math.ceil((to - from) / 8)).keys()].map((n) => from + 1 + n * 8).concat(to - 1);
    const crosses = (r) => r.width > 1 && r.left < box.right && r.right > box.left && r.top < box.bottom && r.bottom > box.top;
    for (const y of points(box.top, box.bottom)) for (const x of points(box.left, box.right)) {
      const el = document.elementFromPoint(x, y);
      if (!el || seen.has(el)) continue;
      seen.add(el);
      if (el.closest("button, a[href], input, select, textarea, summary, label")) return true;
      for (const node of el.childNodes) if (node.nodeType === Node.TEXT_NODE && node.data.trim()) {
        range.selectNodeContents(node);
        if ([...range.getClientRects()].some(crosses)) return true;
      }
    }
    return false;
  }
  // On the side the button asks for, else on the other one. False when neither has free room.
  function positionStretch(pill, button) {
    const rect = button.getBoundingClientRect(), height = Math.max(36, Math.round(rect.height));
    pill.style.height = `${height}px`;
    pill.style.top = `${Math.round(rect.top + (rect.height - height) / 2)}px`;
    pill.style.right = "auto";
    const { offsetWidth: width, offsetTop: top } = pill;
    const leftFirst = button.dataset.stretch === "left";
    for (const left of [leftFirst, !leftFirst]) {
      const start = Math.round(left ? rect.left - 8 - width : rect.right + 8);
      if (start < 8 || start + width > innerWidth - 8 || stretchCovers({ left: start, right: start + width, top, bottom: top + height })) continue;
      pill.classList.toggle("is-left", left);
      pill.style.left = `${start}px`;
      return true;
    }
    return false;
  }
  // `now`: without the fade.
  function closeStretch(now = false) {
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
    if (now || prefersReduced()) hide();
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
    if (!positionStretch(pill, button)) {
      button.title = text; // no free room: the browser shows the name, as on every other control
      return closeStretch(true); // the label of the button before may still fade: it never shows this name at its old place
    }
    if (button.title === text) button.removeAttribute("title");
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
    // Later, not now: a menu that closes gives the focus back while the browser still refuses to show another popover.
    if (button?.matches(":focus-visible") && isIconOnly(button)) setTimeout(() => { if (document.activeElement === button) showStretch(button); });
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
    const snap = !prefersReduced() && event.target.closest(".agenda-nav, .agenda-views, .agenda-back, .stats-periods") ? snapshotWhoosh() : null;
    beforeClick = { pending: state.pendingAction, day: agendaDay().getTime(), mode: state.agendaMode, period: statPeriod(), snap };
  }, { capture: true, passive: true });
  document.addEventListener("click", (event) => {
    if (prefersReduced()) return;
    const pending = state.pendingAction;
    if (pending && pending !== beforeClick.pending) {
      if (taskRows(pending.id).length) moveRows(pending, "is-leaving");
      else if (hideRowsAfterLeave) { hideRowsAfterLeave = false; hidePendingRows(); }
    } else if (!pending && beforeClick.pending && event.target.closest(".toast-action")) beforeClick.pending.entries.forEach((entry) => moveRows(entry, "is-returning"));
    event.target.closest("[data-agenda-tick]")?.classList.add("is-ticked");
    const modeChanged = state.agendaMode !== beforeClick.mode;
    const dayStep = agendaDay().getTime() - beforeClick.day;
    const step = modeChanged ? AGENDA_MODES.indexOf(state.agendaMode) - AGENDA_MODES.indexOf(beforeClick.mode) : dayStep;
    const order = STAT_PERIODS.map(([key]) => key);
    const periodStep = order.indexOf(statPeriod()) - order.indexOf(beforeClick.period);
    if (step && state.view === "calendar") nextWhoosh = { kind: modeChanged ? "layout" : "day", step, until: performance.now() + 800, snap: beforeClick.snap };
    else if (periodStep && state.view === "stats") nextWhoosh = { kind: "day", step: periodStep, until: performance.now() + 800, snap: beforeClick.snap };
  }, { passive: true });

  // 5. Centered panel (rules.md, section 9): one modal rectangle at a time, focus returned on close, no prototype patching.
  function removeDialogOnClose(dialog) {
    dialog.addEventListener("close", () => {
      onMotionEnd(dialog, () => { if (!dialog.open) dialog.remove(); });
    }, { once: true });
  }
  const seenOpenDialogs = new WeakSet();
  const dialogReturnFocus = new WeakMap();
  // The blur behind a panel stays. A device that is slow gets the veil alone, for this visit: a slow opening adds one, a good
  // one takes one away, and from three on there is no blur. One late frame says nothing: an opening is slow from two of them.
  // A page that is still starting and a hidden tab are slow for another reason: they do not count.
  const SLOW_OPENINGS = 3;
  const STARTING_MS = 5000;
  let slowOpenings = 0;
  function watchBlur(dialog) {
    document.documentElement.classList.toggle("no-blur", slowOpenings >= SLOW_OPENINGS); // never in the middle of a movement
    if (performance.now() < STARTING_MS) return;
    let last = 0, frames = 0, late = 0;
    const watch = (now) => {
      if (!dialog.open || document.hidden) return;
      if (last && now - last > 34) late += 1;
      last = now;
      if ((frames += 1) < 12) { requestAnimationFrame(watch); return; }
      slowOpenings = late > 1 ? Math.min(SLOW_OPENINGS, slowOpenings + 1) : Math.max(0, slowOpenings - 1);
    };
    requestAnimationFrame(watch);
  }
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
    if (!prefersReduced()) watchBlur(dialog);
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
