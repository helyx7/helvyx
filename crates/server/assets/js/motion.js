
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
  document.addEventListener("animationend", (event) => {
    if (["row-leave", "row-return"].includes(event.animationName)) settleRow(event.target);
  });

  // The Agenda slides in the direction of time, or of the view buttons, on the next draw only.
  const AGENDA_MODES = ["day", "week", "month", "list"];
  let agendaSlide = null; // { step, until }
  let chartsSeen = false; // the charts of this visit of Statistiques are drawn already
  const pageMotion = new MutationObserver(() => {
    const page = document.getElementById("pageView");
    if (state.view !== "stats") chartsSeen = false;
    else if (!chartsSeen && page.querySelector(".stats-grid")) {
      chartsSeen = true;
      if (!state.quietRefresh && !prefersReduced()) page.querySelectorAll(".ink-days, .hm-grid, .cat-bar, .meter").forEach((chart) => chart.classList.add("is-drawing"));
    }
    const agenda = agendaSlide && page.querySelector(".agenda");
    if (!agenda) return;
    if (performance.now() < agendaSlide.until) agenda.classList.add(agendaSlide.step > 0 ? "is-forward" : "is-backward");
    agendaSlide = null;
  });
  // The page container is drawn again at each login.
  new MutationObserver(() => {
    const page = document.getElementById("pageView");
    if (page) pageMotion.observe(page, { childList: true });
  }).observe(root, { childList: true });

  // What a click changed is read by comparing before (capture) and after (bubble) its own handlers.
  let caller = null; // where the last click was: { x, y, at }
  let beforeClick = {};
  document.addEventListener("click", (event) => {
    const box = (event.target.closest("button, a, summary, label, [role=button]") || event.target).getBoundingClientRect();
    caller = box.width ? { x: box.left + box.width / 2, y: box.top + box.height / 2, at: performance.now() } : null;
    beforeClick = { pending: state.pendingAction, day: agendaDay().getTime(), mode: state.agendaMode };
  }, { capture: true, passive: true });
  document.addEventListener("click", (event) => {
    if (prefersReduced()) return;
    const pending = state.pendingAction;
    if (pending && pending !== beforeClick.pending) moveRows(pending, "is-leaving");
    else if (!pending && beforeClick.pending && event.target.closest(".toast-action")) moveRows(beforeClick.pending, "is-returning");
    event.target.closest("[data-agenda-tick]")?.classList.add("is-ticked");
    const step = state.agendaMode === beforeClick.mode
      ? agendaDay().getTime() - beforeClick.day
      : AGENDA_MODES.indexOf(state.agendaMode) - AGENDA_MODES.indexOf(beforeClick.mode);
    if (step && state.view === "calendar") agendaSlide = { step, until: performance.now() + 800 };
  }, { passive: true });

  // A window comes from the control that called it, and goes back there. Opened by the keyboard alone, it keeps the plain motion.
  // Scaling around the control is the same as scaling around the centre plus 4 % of the way to it: no layout to read.
  const showModalWithBack = HTMLDialogElement.prototype.showModal;
  HTMLDialogElement.prototype.showModal = function showModal() {
    const called = caller && performance.now() - caller.at < 1500;
    this.classList.toggle("is-called", Boolean(called));
    if (called) {
      const pull = (from, size) => `${Math.max(-32, Math.min(32, (from - size / 2) * 0.04)).toFixed(1)}px`;
      this.style.setProperty("--call-x", pull(caller.x, innerWidth));
      this.style.setProperty("--call-y", pull(caller.y, innerHeight));
    }
    showModalWithBack.call(this);
  };
  // A shortcut (Ctrl+K, n) has no place on the screen. Enter on a button sends its click after this.
  document.addEventListener("keydown", () => { caller = null; }, { capture: true, passive: true });
