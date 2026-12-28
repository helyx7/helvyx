  function bindShortcuts() {
    document.addEventListener("keydown", (event) => {
      if (!state.user) return;
      // Ctrl+R and F5 = sync all sources, then refresh (issue #11). Ctrl+Shift+R stays the browser's hard reload.
      const syncKey = (event.key === "F5" && !event.ctrlKey && !event.altKey && !event.shiftKey)
        || ((event.ctrlKey || event.metaKey) && !event.shiftKey && !event.altKey && event.key.toLowerCase() === "r");
      if (syncKey) {
        event.preventDefault();
        if (!state.serverOnline) toast(t("Serveur inaccessible : impossible de synchroniser pour le moment."));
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
      else if (event.key === "n" && !event.target.closest?.(".doc-rendered, .prose, #notePreview")) { event.preventDefault(); if (state.view === "calendar") openEventDialog(); else openTaskComposer(); }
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
