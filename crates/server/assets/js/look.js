  // ---------- Style and theme: kept on this device, read before the first paint in dashboard.html ----------
  // A style is its name here, its file css/style-*.css and its line in dashboard.html and setup.html. Nothing else knows which one is on.
  const STYLES = [["retro", t("Rétro-futurisme")], ["acid", t("Graphisme acide")]];
  const THEMES = [["noir", t("Noir")], ["blanc", t("Blanc")], ["auto", t("Automatique")]];
  const LIGHT = window.matchMedia("(prefers-color-scheme: light)");
  const isIn = (list, id) => list.some(([name]) => name === id);
  const stylePref = () => (isIn(STYLES, readPref("skin", "retro")) ? readPref("skin", "retro") : "retro");
  // Older versions saved "dark" or "light"; anything unknown follows the system.
  function themePref() {
    const saved = readPref("theme", "auto"), theme = { dark: "noir", light: "blanc" }[saved] || saved;
    return isIn(THEMES, theme) ? theme : "auto";
  }

  function applyTheme() {
    const html = document.documentElement, pref = themePref();
    html.dataset.skin = stylePref();
    html.dataset.theme = pref === "auto" ? (LIGHT.matches ? "blanc" : "noir") : pref;
    document.querySelectorAll(".look-pic").forEach((pic) => { pic.dataset.theme = html.dataset.theme; });
    document.querySelectorAll("[data-look]").forEach((field) => { field.checked = field.value === (field.dataset.look === "skin" ? stylePref() : pref); });
    document.querySelector('meta[name="theme-color"]')?.setAttribute("content", getComputedStyle(html).getPropertyValue("--chrome").trim());
    placeLookMenu();
  }
  // A choice: soft fade over --t-theme. Without view transitions or with reduced motion the change is instant.
  function rollTheme() {
    if (prefersReduced() || !document.startViewTransition) { applyTheme(); return; }
    const transition = document.startViewTransition(applyTheme);
    transition.ready?.catch(() => {});
    transition.finished?.catch(() => {});
  }
  LIGHT.addEventListener("change", applyTheme);

  // The same two groups in the menu of the header, in « Plus » and in Réglages. Radios: arrows move and choose, a screen reader says the rest.
  function lookPicker(place) {
    const group = (key, legend, list, current, picture) => `<fieldset class="look-group" data-group="${key}"><legend>${legend}</legend>${list.map(([id, label]) => `<label class="look"><input type="radio" name="${key}-${place}" value="${id}" data-look="${key}" ${id === current ? "checked" : ""}>${picture(id)}<span class="look-name">${label}</span></label>`).join("")}</fieldset>`;
    return `<div class="looks">${group("skin", t("Style"), STYLES, stylePref(), (id) => `<span class="look-pic" data-skin="${id}" data-theme="${document.documentElement.dataset.theme}" aria-hidden="true"></span>`)}${group("theme", t("Thème"), THEMES, themePref(), () => "")}</div>`;
  }
  // Header menu and « Plus »: the language too. In Réglages it has its own row.
  const lookMenu = (place) => `${lookPicker(place)}<fieldset class="look-group"><legend>${t("Langue")}</legend>${languageSwitch()}</fieldset>`;
  document.addEventListener("change", ({ target }) => {
    if (!target.dataset?.look) return;
    writePref(target.dataset.look, target.value);
    rollTheme();
  });

  // The menu stands under its button, inside the window.
  function placeLookMenu() {
    const menu = document.getElementById("lookMenu"), button = document.getElementById("lookBtn");
    if (!menu?.matches(":popover-open")) return;
    const box = button.getBoundingClientRect();
    if (!box.width) { menu.hidePopover(); return; } // the window became a phone: the choice is under « Plus »
    menu.style.top = `${Math.round(box.bottom + 8)}px`;
    menu.style.left = `${Math.round(Math.max(8, Math.min(box.right - menu.offsetWidth, innerWidth - menu.offsetWidth - 8)))}px`;
  }
  window.addEventListener("resize", placeLookMenu);
  function bindLookMenu() {
    document.getElementById("lookMenu").addEventListener("toggle", (event) => {
      if (event.newState !== "open") return;
      placeLookMenu();
      event.target.querySelector(":checked").focus();
    });
  }

