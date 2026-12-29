#!/usr/bin/env node
// The search the user sees: Ctrl+K on GET /api/search, and the words found in Notes & Docs. Text from outside stays text.
//
//   scripts/test-db.sh start && cargo build -p helvyx-cli && node scripts/test-search-ui.mjs
//
// Throwaway server, database and browser profile. Needs `chromium` (or CHROMIUM=/path); HELVYX_BIN picks another binary.
// SHOTS=/some/folder also writes screenshots there; nothing is written without it.
import { execFileSync, spawn } from "node:child_process";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { createServer } from "node:net";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";

const BIN = process.env.HELVYX_BIN || resolve(import.meta.dirname, "../target/debug/helvyx");
const sleep = (ms) => new Promise((done) => setTimeout(done, ms));
const freePort = () => new Promise((done) => { const probe = createServer().listen(0, "127.0.0.1", () => { const { port } = probe.address(); probe.close(() => done(port)); }); });
const until = async (test, ms = 8000) => { for (const end = Date.now() + ms; Date.now() < end; await sleep(100)) { const value = await test(); if (value) return value; } return null; };
const tmp = mkdtempSync(join(tmpdir(), "helvyx-search-"));
const [port, cdp] = [await freePort(), await freePort()];
const BASE = `http://127.0.0.1:${port}`;
const DB = `helvyx_search_${process.pid}`;
const psql = (query) => execFileSync("docker", ["exec", "-i", "helvyx-pg-test", "psql", "-X", "-q", "-v", "ON_ERROR_STOP=1", "-U", "postgres"], { input: query });

let server, chrome;
const stop = (code) => {
  try { process.kill(-chrome.pid, "SIGKILL"); } catch { /* not started, or gone */ }
  server?.kill();
  setTimeout(() => {
    try { psql(`DROP DATABASE IF EXISTS ${DB} WITH (FORCE)`); } catch { /* container already stopped */ }
    rmSync(tmp, { recursive: true, force: true, maxRetries: 5 });
    process.exit(code);
  }, 500);
};
process.on("SIGTERM", () => stop(2));
setTimeout(() => { console.log("FAIL timeout"); stop(2); }, 120000).unref();

const failed = [];
const check = (name, ok, seen = "") => { console.log(`${ok ? "ok  " : "FAIL"} ${name}${ok ? "" : ` ${JSON.stringify(seen)}`}`); if (!ok) failed.push(name); };

const XSS = "<img src=x onerror=window.__xss=1>";

try {
  psql(`CREATE DATABASE ${DB}`);
  const env = { ...process.env, HELVYX_CONFIG: join(tmp, "config.toml"), HELVYX_DATA_DIR: join(tmp, "data"),
    HELVYX_LANG: "fr", HELVYX_DATABASE_URL: `postgres://postgres:test@127.0.0.1:55432/${DB}` };
  writeFileSync(env.HELVYX_CONFIG, `[server]\nbind = "127.0.0.1"\nport = ${port}\n`);
  execFileSync(BIN, ["user", "add", "ux", "--password-stdin"], { env, input: "ux-check-password\n", stdio: ["pipe", "ignore", "inherit"] });
  server = spawn(BIN, ["serve", "--port", String(port)], { env, stdio: "ignore" });
  if (!await until(() => fetch(`${BASE}/healthz`).then((r) => r.ok, () => false), 20000)) throw new Error("server did not start");
  chrome = spawn(process.env.CHROMIUM || "chromium", ["--headless=new", `--remote-debugging-port=${cdp}`, "--no-first-run", "--disable-gpu", "--window-size=1280,900", `--user-data-dir=${join(tmp, "chrome")}`, "about:blank"], { stdio: "ignore", detached: true });
  if (!await until(() => fetch(`http://127.0.0.1:${cdp}/json/version`).then(() => true, () => false), 20000)) throw new Error("chromium did not start");

  const credentials = JSON.stringify({ username: "ux", password: "ux-check-password" });
  const login = await fetch(`${BASE}/api/login`, { method: "POST", headers: { "Content-Type": "application/json" }, body: credentials });
  const cookie = login.headers.get("set-cookie").split(";")[0];
  const post = async (path, body) => { const response = await fetch(BASE + path, { method: "POST", headers: { cookie, Origin: BASE, "Content-Type": "application/json" }, body: JSON.stringify(body) }); if (!response.ok) throw new Error(`${path}: ${response.status} ${await response.text()}`); return response.json(); };
  await post("/api/tasks", { title: "Rendre le zephyr", description: "Le texte du zephyr attend une relecture." });
  await post("/api/notes", { title: "Carnet zephyr", body_md: `${"mot ".repeat(120)}puis le **zephyr** souffle enfin sur la page.` });
  await post("/api/notes", { title: `Piège ${XSS}`, body_md: `quartz ${XSS} quartz` });
  await post("/api/notes", { title: "R&D <b>amp</b> & co", body_md: "Vis & écrou, a < b, puis amp seul." });
  await post("/api/notes", { title: "Sans rapport", body_md: "rien" });
  await post("/api/events", { title: "Réunion zephyr", description: "Le zephyr en salle 4", start_at: "2030-01-07T09:00:00Z", end_at: "2030-01-07T10:00:00Z" });
  psql(`\\c ${DB}
    INSERT INTO sources (id, kind, name) VALUES (900, 'rss', 'search');
    INSERT INTO items (id, source_id, external_id, kind, title, summary) VALUES (900, 900, 'm1', 'mail', 'Mail zephyr', 'Un zephyr dans la boîte.');
    INSERT INTO items (id, source_id, external_id, kind, title, body_md) VALUES (901, 900, 'd1', 'document', 'Fiche', 'Un texte qui parle du zephyr en détail.');
    INSERT INTO documents (id, item_id, title, path, mime, sha256, size) VALUES (901, 901, 'fiche_de_cours.md', 'blobs/none', 'text/markdown', 'x', 12);`);

  const target = await (await fetch(`http://127.0.0.1:${cdp}/json/new?${encodeURIComponent(BASE)}`, { method: "PUT" })).json();
  const socket = new WebSocket(target.webSocketDebuggerUrl);
  await new Promise((done) => { socket.onopen = done; });
  const waiting = new Map();
  let last = 0;
  socket.onmessage = (message) => { const data = JSON.parse(message.data); waiting.get(data.id)?.(data.result); waiting.delete(data.id); };
  const send = (method, params = {}) => new Promise((done, fail) => {
    const limit = setTimeout(() => fail(new Error(`the browser gave no answer to ${method} in 10 s`)), 10000);
    waiting.set(++last, (result) => { clearTimeout(limit); done(result); });
    socket.send(JSON.stringify({ id: last, method, params }));
  });
  const js = async (expression) => {
    const answer = await send("Runtime.evaluate", { expression, awaitPromise: true, returnByValue: true });
    if (answer?.exceptionDetails) throw new Error(`${expression.slice(0, 120)}: ${answer.exceptionDetails.exception?.description}`);
    return answer?.result?.value;
  };
  const press = async (key, code, modifiers = 0) => { for (const type of ["rawKeyDown", "keyUp"]) await send("Input.dispatchKeyEvent", { type, key, code: key.length === 1 ? `Key${key.toUpperCase()}` : key, windowsVirtualKeyCode: code, modifiers }); };
  const shot = async (name) => { if (process.env.SHOTS) writeFileSync(join(process.env.SHOTS, `${name}.png`), Buffer.from((await send("Page.captureScreenshot")).data, "base64")); };

  await send("Page.enable");
  // Counts the requests, and lets a test answer /api/search itself: window.__answer(url) gives { wait, status, body } or nothing.
  await send("Page.addScriptToEvaluateOnNewDocument", { source: `
    window.__calls = [];
    const real = window.fetch;
    window.fetch = async (url, options) => {
      window.__calls.push(String(url));
      if (url === "/api/sources" && window.__slowSources) await new Promise((done) => setTimeout(done, window.__slowSources));
      const made = String(url).startsWith("/api/search") && window.__answer?.(new URL(url, location.href).searchParams);
      if (!made) return real(url, options);
      await new Promise((done) => setTimeout(done, made.wait || 0)); // answers even when it was dropped: the worst case
      if (!made.body) return real(url, options); // a slow request: dropped in between, it fails as in the browser
      return new Response(JSON.stringify(made.body), { status: made.status || 200, headers: { "Content-Type": "application/json" } });
    };` });
  await js(`localStorage.setItem("helvyx-lang", "fr"); fetch("/api/login", { method: "POST", headers: { "Content-Type": "application/json" }, body: ${JSON.stringify(credentials)} }).then((r) => r.status)`);
  await send("Page.navigate", { url: BASE });
  if (!await until(() => js(`!!window.HelvyxUI && !!document.querySelector("[data-view]")`))) throw new Error("the app did not start");
  await sleep(500);

  const text = (selector) => js(`document.querySelector(${JSON.stringify(selector)})?.textContent ?? null`);
  const texts = (selector) => js(`[...document.querySelectorAll(${JSON.stringify(selector)})].map((node) => node.textContent)`);
  const fill = (selector, value) => js(`(() => { const field = document.querySelector(${JSON.stringify(selector)}); field.focus(); field.value = ${JSON.stringify(value)}; field.dispatchEvent(new Event("input", { bubbles: true })); })()`);
  const searches = () => js(`window.__calls.filter((url) => url.startsWith("/api/search"))`);
  const answer = (body) => js(`window.__answer = ${body}; window.__calls = []; true`);
  const count = () => text("#paletteCount");
  const hit = (title, more = {}) => ({ kind: "note", id: 1, title, snippet: "", rank: 1, category: null, in_text: false, start_at: null, due_at: null, ...more });

  // ---------- Palette ----------
  await js("window.__calls = []; true");
  await press("k", 75, 2);
  check("Ctrl+K opens the palette", await until(() => js(`!!document.querySelector("#palette[open]")`)));
  await sleep(400);
  check("opening asks the server for no list", (await js("window.__calls.length")) === 0, await js("window.__calls"));

  for (const part of ["z", "ze", "zephyr"]) { await fill("#palette input", part); await sleep(40); }
  check("palette: the count is announced", await until(async () => await count() === "5 résultats"), await count());
  const asked = await searches();
  check("three quick keys make one request", asked.length === 1 && asked[0].includes("q=zephyr") && asked[0].includes("kind=all") && asked[0].includes("limit=20"), asked);
  check("the count is a polite live region", await js(`document.getElementById("paletteCount").getAttribute("aria-live")`) === "polite");
  const groups = await texts("#paletteList .palette-group");
  check("all five kinds are shown", ["Tâches", "Notes", "Documents", "Agenda", "Boîte de réception"].every((name) => groups.includes(name)), groups);
  const snippets = await texts("#paletteList .palette-snippet");
  check("snippets are shown, around the word found, without Markdown", snippets.length === 5 && snippets.some((line) => line.startsWith("… ") && line.includes("puis le zephyr souffle")), snippets);
  check("no badge without \"approximate\"", !await js(`!!document.querySelector("#paletteList .badge")`));
  await shot("palette");

  await js(`document.querySelector('[data-palette-filter="inbox"]').click()`);
  check("filter Boîte de réception: its kind only", await until(async () => await count() === "1 résultat") && (await searches()).at(-1).includes("kind=inbox"), [await count(), await searches()]);
  await press("Enter", 13);
  check("an inbox result opens its item", await until(async () => (await text(".item-dialog[open] h2")) === "Mail zephyr"), await text(".item-dialog h2"));
  await js(`document.querySelector(".item-dialog").close()`);
  await until(() => js(`!document.querySelector("dialog")`));

  await js("HelvyxUI.openPalette()");
  await fill("#palette input", "zephyr");
  await until(async () => await count() === "5 résultats");
  const tab = () => js(`(() => { const chosen = document.querySelectorAll('#palette [role=tab][aria-selected="true"]'); return [chosen.length, chosen[0].dataset.paletteFilter, document.activeElement === chosen[0], document.querySelectorAll('#palette [role=tab][tabindex="0"]').length].join(); })()`);
  await js(`document.querySelector('#palette [role=tab][tabindex="0"]').focus()`);
  for (const [key, code, name] of [["ArrowRight", 39, "tasks"], ["ArrowRight", 39, "notes"], ["ArrowLeft", 37, "tasks"], ["End", 35, "views"], ["ArrowRight", 39, "all"], ["ArrowLeft", 37, "views"], ["Home", 36, "all"], ["ArrowRight", 39, "tasks"], ["ArrowRight", 39, "notes"]]) {
    await press(key, code);
    check(`filters: ${key} goes to ${name}`, await tab() === `1,${name},true,1`, await tab());
  }
  check("filter Notes & Docs shows notes and documents", await until(async () => await count() === "2 résultats") && (await texts("#paletteList .palette-group")).sort().join() === "Documents,Notes", [await count(), await texts("#paletteList .palette-group")]);
  await answer(`(query) => ({ body: { results: query.get("kind") === "notes" ? [${JSON.stringify(hit("Note faible", { rank: 0.1 }))}] : [${JSON.stringify(hit("Fort.md", { kind: "document", rank: 0.9 }))}] } })`);
  await fill("#palette input", "ordre");
  check("filter Notes & Docs: the kind of the best result is first", await until(async () => (await texts("#paletteList .palette-group")).join() === "Documents,Notes"), await texts("#paletteList .palette-group"));
  await press("Home", 36); // the focus is in the field: the filter is reset below
  await js(`document.querySelector('[data-palette-filter="all"]').click()`);

  await answer(`() => (${JSON.stringify({ body: { query: "x", approximate: true, results: [hit(XSS, { snippet: `avant ${XSS} &amp; après` })] } })})`);
  await fill("#palette input", "onerror");
  check("approximate: a quiet badge, also announced", await until(async () => await text("#paletteList .badge") === "Approximatif") && await count() === "1 résultat · Approximatif", [await text("#paletteList .badge"), await count()]);
  check("palette: HTML in a title and a snippet stays text", await text("#paletteList .palette-label") === XSS && await text("#paletteList .palette-snippet") === `avant ${XSS} &amp; après` && !await js(`!!document.querySelector("#paletteList img")`), [await text("#paletteList .palette-label"), await text("#paletteList .palette-snippet")]);
  await shot("palette-approximate");

  // The first answer comes after the second, although it was dropped.
  await answer(`(query) => query.get("q") === "vieux" ? { wait: 900, body: { results: [${JSON.stringify(hit("Réponse vieux"))}] } } : { body: { results: [${JSON.stringify(hit("Réponse neuf"))}] } }`);
  await fill("#palette input", "vieux");
  await until(async () => (await searches()).length === 1);
  await fill("#palette input", "neuf");
  await until(async () => (await text("#paletteList .palette-label")) === "Réponse neuf");
  await sleep(1100);
  check("a late answer never replaces a newer one", (await searches()).length === 2 && await text("#paletteList .palette-label") === "Réponse neuf", [await searches(), await text("#paletteList .palette-label")]);

  await answer(`() => ({ status: 500, body: { error: "panne" } })`);
  await fill("#palette input", "corbeille");
  check("the search fails: said in words, pages and actions stay", await until(async () => (await text("#paletteList .palette-note"))?.startsWith("La recherche n’a pas abouti")) && (await texts("#paletteList .palette-label")).includes("Corbeille"), await texts("#paletteList li"));
  await answer("null");

  // A request dropped by the page is not an outage: nothing is asked after it, so nothing would hide the banner again.
  await answer("() => ({ wait: 500 })");
  await fill("#palette input", "zephyr");
  await until(async () => (await searches()).length === 1);
  await fill("#palette input", "");
  await sleep(800);
  check("a dropped request does not show the offline banner", await js(`document.getElementById("offlineBanner").hidden`) === true);
  // The same with an answer that comes after the drop: an old 502 or 401 says nothing about now.
  for (const status of [502, 401]) {
    await answer(`() => ({ wait: 500, status: ${status}, body: { error: "vieux" } })`);
    await fill("#palette input", "zephyr");
    await until(async () => (await searches()).length === 1);
    await fill("#palette input", "");
    await sleep(800);
    check(`a dropped request that ends in ${status} changes nothing`, await js(`document.getElementById("offlineBanner")?.hidden === true && !!document.querySelector("[data-view]")`));
  }
  await answer("null");
  // ---------- Filters of the palette: added and removed with the keyboard, and announced ----------
  const keys = { Tab: 9, Enter: 13, Escape: 27, Home: 36, ArrowDown: 40 };
  const key = async (name, modifiers = 0) => { for (const type of ["keyDown", "keyUp"]) await send("Input.dispatchKeyEvent", { type, key: name, code: name, windowsVirtualKeyCode: keys[name], modifiers, ...(name === "Enter" && type === "keyDown" ? { text: "\r" } : {}) }); };
  const focused = () => js(`(() => { const node = document.activeElement; return node.name || node.dataset.limit || (node.hasAttribute("data-limit-open") ? "open" : node.type === "submit" ? "submit" : node.getAttribute("role")); })()`);
  const said = () => text("#paletteLimitSaid");
  const formOpen = () => js(`!document.getElementById("paletteLimits").hidden`);
  // From the search field: Tab passes the button that clears the text, when there is a text, then the kinds.
  const toFilters = async () => { await js(`document.querySelector("#palette input").focus()`); for (let i = 0; i < 4 && await focused() !== "open"; i++) await key("Tab"); return focused(); };
  // A date as typed on the keyboard: its parts come in the order of the browser's language.
  const order = await js(`new Intl.DateTimeFormat().formatToParts(new Date()).map((part) => part.type).filter((type) => type !== "literal")`);
  const typeDate = async (date, parts = 3) => {
    const [year, month, day] = date.split("-");
    for (const digit of order.slice(0, parts).map((part) => ({ year, month, day })[part]).join("")) for (const type of ["keyDown", "keyUp"]) await send("Input.dispatchKeyEvent", { type, key: digit, code: `Digit${digit}`, windowsVirtualKeyCode: 48 + Number(digit), ...(type === "keyDown" ? { text: digit } : {}) });
  };
  const formReady = () => until(() => js(`document.querySelectorAll('#paletteLimits [name="source"] option').length > 1`));
  const tabTo = async (name) => { for (let i = 0; i < 12 && await focused() !== name; i++) await key("Tab"); return focused(); };
  const inView = (selector) => js(`(() => { const box = document.querySelector(${JSON.stringify(selector)}).getBoundingClientRect(); return box.left >= 0 && box.right <= innerWidth && box.top >= 0 && box.bottom <= innerHeight; })()`);
  for (const [width, height] of [[1280, 900], [390, 844]]) {
    await send("Emulation.setDeviceMetricsOverride", { width, height, deviceScaleFactor: 1, mobile: width < 768 });
    await js(`document.getElementById("palette").close()`);
    await until(() => js(`!document.getElementById("palette")`));
    await js("HelvyxUI.openPalette()");
    // Each search answers with its own filters: the title says what was asked.
    await answer(`(query) => ({ body: { results: [{ ...${JSON.stringify(hit("x"))}, title: ["from", "to", "source", "category", "tag"].filter((name) => query.has(name)).map((name) => name + "=" + query.get(name)).join("&") || "sans filtre" }] } })`);
    await fill("#palette input", "examen");
    const label = () => text("#paletteList .palette-label");
    check(`${width} px, no filter: none is sent`, await until(async () => await label() === "sans filtre"), await label());
    // How the keyboard fills each field, and what the button, the request and the announcement then say.
    for (const [name, enter, words, value] of [
      ["from", () => typeDate("2027-01-01"), "À partir du 1 janv. 2027", "2027-01-01"],
      ["to", () => typeDate("2027-01-31"), "Jusqu’au 31 janv. 2027", "2027-01-31"],
      ["source", () => key("ArrowDown"), "Source : search", "900"],
      ["category", () => key("ArrowDown"), null, null],
      ["tag", () => send("Input.insertText", { text: "#chimie" }), "Étiquette : chimie", "chimie"],
    ]) {
      check(`${width} px, ${name}: Tab reaches the button that adds a filter`, await toFilters() === "open", await focused());
      await key("Enter");
      check(`${width} px, ${name}: Enter opens the form on its first field`, await until(async () => await formOpen() && await focused() === "from"), await focused());
      await formReady();
      // A date field takes one Tab for each of its parts.
      for (let i = 0; i < 12 && await focused() !== name; i++) await key("Tab");
      check(`${width} px, ${name}: Tab reaches its field`, await focused() === name, await focused());
      await enter();
      const chosen = value ?? await js("document.activeElement.value");
      const shown = words ?? `Catégorie : ${chosen}`;
      for (let i = 0; i < 12 && await focused() !== "submit"; i++) await key("Tab");
      await key("Enter");
      check(`${width} px, ${name}: the search asks for it, and for no empty filter`, await until(async () => await label() === `${name}=${chosen}`), [await label(), await searches()]);
      check(`${width} px, ${name}: added, announced, and the focus is back in the search`, await said() === `Filtre ajouté : ${shown}` && !await formOpen() && await focused() === "combobox", [await said(), await focused()]);
      check(`${width} px, ${name}: a button names what it removes`, (await js(`[...document.querySelectorAll("#palette [data-limit]")].map((chip) => chip.getAttribute("aria-label") + "|" + chip.textContent.trim())`)).join() === `Retirer le filtre : ${shown}|${shown}`, await texts("#palette [data-limit]"));
      await toFilters();
      await key("Tab");
      check(`${width} px, ${name}: Tab reaches that button`, await focused() === name, await focused());
      await key("Enter");
      check(`${width} px, ${name}: removed, announced, and the search is asked again`, await until(async () => await label() === "sans filtre") && await said() === `Filtre retiré : ${shown}` && await focused() === "open" && !await js(`!!document.querySelector("#palette [data-limit]")`), [await label(), await said(), await focused()]);
    }
    const setAll = (values) => js(`(() => { const form = document.getElementById("paletteLimits"); if (form.hidden) document.querySelector("[data-limit-open]").click(); const values = ${JSON.stringify(values)}; for (const name in values) form.elements[name].value = values[name]; form.requestSubmit(); })()`);
    // Written in part, the browser gives an empty value: it must not pass for « no date ».
    await toFilters();
    await key("Enter");
    await formReady();
    await js("window.__calls = []; true");
    await typeDate("2027-01-31", 2);
    await tabTo("submit");
    await key("Enter");
    check(`${width} px, a date typed in part is said in the form, nothing is asked`, await until(async () => await text("#paletteLimits .form-error") === "Cette date n’est pas complète.") && await formOpen() && await focused() === "from" && !(await searches()).length, [await text("#paletteLimits .form-error"), await focused(), await searches()]);
    await key("Escape");
    await key("Enter");
    await formReady();
    check(`${width} px, opened again, the form has no trace of that date`, !await js(`document.getElementById("paletteLimits").elements.from.validity.badInput`));
    await key("Escape");

    // A year of five digits is a date for the browser, not for the search: a longer one must never close the form in silence.
    await toFilters();
    await key("Enter");
    await formReady();
    await js(`window.__errors = []; addEventListener("error", (event) => window.__errors.push(event.message)); window.__calls = []; true`);
    for (const name of ["from", "to"]) {
      await js(`(() => { const { from, to } = document.getElementById("paletteLimits").elements; from.value = to.value = ""; document.getElementById("paletteLimits").elements.${name}.value = "12027-01-01"; })()`);
      await tabTo("submit");
      await key("Enter");
      check(`${width} px, ${name}: a year of five digits is said in the form, nothing is asked`, await until(async () => await text("#paletteLimits .form-error") === "L’année doit avoir quatre chiffres.", 2000) && await formOpen() && await focused() === name && !(await searches()).length && !(await js("window.__errors.length")), [await text("#paletteLimits .form-error"), await formOpen(), await focused(), await js("window.__errors")]);
      if (!await formOpen()) { await toFilters(); await key("Enter"); await formReady(); }
    }
    await key("Escape");

    // « Toutes » chosen while the lists still load: their answer must not bring the old choice back.
    const category = await js(`document.getElementById("paletteLimits").elements.category.options[1].value`);
    await setAll({ source: "900", category });
    await until(async () => await label() === `source=900&category=${category}`);
    await js("window.__slowSources = 700; window.__calls = []; true");
    await toFilters();
    await key("Enter");
    for (const name of ["source", "category"]) { await tabTo(name); await key("Home"); }
    const early = await js(`(() => { const { source, category } = document.getElementById("paletteLimits").elements; return [source.value, category.value].join(); })()`);
    await sleep(1000);
    await js("window.__slowSources = 0; true");
    const late = await js(`(() => { const { source, category } = document.getElementById("paletteLimits").elements; return [source.value, category.value].join(); })()`);
    await tabTo("submit");
    await key("Enter");
    check(`${width} px, « Toutes » chosen before the lists arrive stays chosen`, early === "," && late === "," && await until(async () => await label() === "sans filtre", 3000) && !(await texts("#palette [data-limit]")).length, [early, late, await label(), await texts("#palette [data-limit]")]);

    await setAll({ from: "2027-01-01", to: "2027-01-31", tag: "R&D <b>" });
    check(`${width} px, three filters together`, await until(async () => await label() === "from=2027-01-01&to=2027-01-31&tag=R&D <b>") && (await texts("#palette [data-limit]")).at(-1).trim() === "Étiquette : R&D <b>", [await label(), await texts("#palette [data-limit]")]);
    check(`${width} px, a filter on: pages and actions leave the list`, (await texts("#paletteList .palette-group")).join() === "Notes", await texts("#paletteList .palette-group"));
    await shot(`palette-filters-${width}`);
    await toFilters();
    await key("Tab");
    await key("Enter");
    check(`${width} px, one removed: the focus goes to the next one`, await until(async () => await label() === "to=2027-01-31&tag=R&D <b>") && await focused() === "to", [await label(), await focused()]);
    check(`${width} px, that filter is whole on the screen`, await inView('#palette [data-limit="to"]'));
    await toFilters();
    await key("Enter");
    await formReady();
    check(`${width} px, every field and « Appliquer » are whole on the screen`, await js(`[...document.getElementById("paletteLimits").elements].every((node) => { node.scrollIntoView({ block: "nearest" }); const box = node.getBoundingClientRect(); const form = node.form.getBoundingClientRect(); return box.left >= 0 && box.right <= innerWidth && box.top >= form.top && box.bottom <= form.bottom && box.bottom <= innerHeight; })`));
    check(`${width} px, the form opens with the filters that are on`, (await js(`["from", "to", "tag"].map((name) => document.getElementById("paletteLimits").elements[name].value)`)).join() === ",2027-01-31,R&D <b>");
    await shot(`palette-filters-form-${width}`);
    await key("Escape");
    check(`${width} px, Escape closes the form, not the search`, !await formOpen() && await js(`document.getElementById("palette").open`) && await focused() === "open", await focused());
    await js("window.__calls = []; true");
    await setAll({ from: "2027-02-01", to: "2027-01-31" });
    check(`${width} px, a last day before the first is said in the form, nothing is asked`, await formOpen() && await text("#paletteLimits .form-error") === "Le dernier jour ne peut pas être avant le premier." && await focused() === "to" && !(await searches()).length, [await text("#paletteLimits .form-error"), await searches()]);
    await setAll({ from: "", to: "2027-01-31", tag: "" });
    await until(async () => await label() === "to=2027-01-31");

    // Only the server knows that a source is gone: its 400 is shown and announced, never an empty list.
    await answer(`() => ({ status: 400, body: { error: "source inconnue" } })`);
    await fill("#palette input", "corbeille");
    check(`${width} px, a 400 is shown as a message`, await until(async () => await text("#paletteList .palette-note") === "Source inconnue") && (await texts("#paletteList li")).length === 1, await texts("#paletteList li"));
    check(`${width} px, a 400 is announced`, await count() === "Source inconnue", await count());
    await shot(`palette-400-${width}`);
    await answer(`() => ({ status: 500, body: { error: "panne" } })`);
    await fill("#palette input", "corbeille ");
    check(`${width} px, the search fails with a filter: no unfiltered title takes its place`, await until(async () => await text("#paletteList .palette-note") === "La recherche n’a pas abouti. Réessaie, ou retire les filtres.") && (await texts("#paletteList li")).length === 1, await texts("#paletteList li"));
    await answer(`(query) => ({ body: { results: [{ ...${JSON.stringify(hit("x"))}, title: "to=" + query.get("to") }] } })`);
    await toFilters();
    await key("Enter");
    await formReady();
    await tabTo("submit");
    await key("Enter");
    check(`${width} px, after a failure, « Appliquer » with the same filters searches again`, await until(async () => await label() === "to=2027-01-31", 3000) && (await searches()).length === 1, [await label(), await searches()]);
    await js("window.__calls = []; true");
    await toFilters();
    await key("Enter");
    await formReady();
    await tabTo("submit");
    await key("Enter");
    await sleep(400);
    check(`${width} px, after a success, the same filters ask nothing`, !(await searches()).length, await searches());
    await js(`document.querySelector('[data-palette-filter="views"]').click()`);
    check(`${width} px, Pages & Actions has no filters`, await until(async () => (await texts("#paletteList .palette-label")).includes("Corbeille")) && await js(`document.querySelector(".palette-limits").hidden`), await texts("#paletteList .palette-label"));
    check(`${width} px, nothing is wider than the screen`, await js("document.documentElement.scrollWidth <= innerWidth"));
  }
  // ---------- The form by touch, also on a phone held sideways: « Appliquer » is under the finger ----------
  await send("Emulation.setTouchEmulationEnabled", { enabled: true });
  for (const [width, height] of [[844, 390], [390, 844], [1280, 900]]) {
    await send("Emulation.setDeviceMetricsOverride", { width, height, deviceScaleFactor: 1, mobile: width < 1280 });
    for (const values of [{}, { from: "2027-01-01", to: "2027-01-31", source: "900", tag: "R&D <b>" }]) {
      await js(`document.getElementById("palette").close()`);
      await until(() => js(`!document.getElementById("palette")`));
      await js("HelvyxUI.openPalette()");
      await fill("#palette input", "examen");
      // The answer of the server, not the titles in memory: a list drawn later scrolls the panel and moves the button.
      const found = await until(async () => await text("#paletteList .palette-label") === "to=null");
      await js(`document.querySelector("[data-limit-open]").click()`);
      await formReady();
      const on = Object.keys(values).length;
      if (on) {
        await js(`(() => { const form = document.getElementById("paletteLimits"); const values = ${JSON.stringify(values)}; for (const name in values) form.elements[name].value = values[name]; form.requestSubmit(); })()`);
        await until(async () => (await texts("#palette [data-limit]")).length === on);
        await until(async () => (await texts("#paletteList .palette-label")).length > 0);
        check(`${width} x ${height} px, ${on} filters, form closed: a result is in view`, await js(`(() => { const list = document.getElementById("paletteList").getBoundingClientRect(); const row = document.querySelector("#paletteList .palette-label").getBoundingClientRect(); const panel = document.querySelector(".palette-panel").getBoundingClientRect(); return row.top >= list.top && row.bottom <= Math.min(list.bottom, panel.bottom, innerHeight); })()`));
        await js(`document.querySelector("[data-limit-open]").click()`);
        await formReady();
      }
      await js(`Promise.allSettled(document.getElementById("palette").getAnimations({ subtree: true }).filter((motion) => motion.effect.getComputedTiming().iterations !== Infinity).map((motion) => motion.finished)).then(() => true)`); // the window has its place after its entrance motion
      const seen = await js(`(() => {
        const form = document.getElementById("paletteLimits");
        form.scrollTop = form.scrollHeight;
        const button = form.querySelector('[type="submit"]');
        const box = button.getBoundingClientRect();
        const panel = document.querySelector(".palette-panel").getBoundingClientRect();
        const top = document.elementFromPoint(box.left + box.width / 2, box.top + box.height / 2);
        return { inside: box.top >= panel.top && box.bottom <= panel.bottom && box.left >= panel.left && box.right <= panel.right,
          screen: box.top >= 0 && box.bottom <= innerHeight, hit: button.contains(top), form: form.clientHeight,
          button: [box.top, box.bottom], panel: [panel.top, panel.bottom] };
      })()`);
      check(`${width} x ${height} px, ${on} filters: with the form scrolled to its end, « Appliquer » can be touched`, found && seen.inside && seen.screen && seen.hit, { found, ...seen });
      await shot(`palette-touch-${width}-${on}`);
    }
  }
  await send("Emulation.setTouchEmulationEnabled", { enabled: false });
  // ---------- The mouse wheel on the row of the filters that are on: it moves the row, and at its end the page gets it ----------
  await send("Emulation.setDeviceMetricsOverride", { width: 844, height: 390, deviceScaleFactor: 1, mobile: false });
  await js(`(() => { if (!document.getElementById("paletteLimits").hidden) document.querySelector("[data-limit-open]").click(); document.querySelector(".palette-limits .pick-chips").scrollLeft = 0; window.__wheel = []; addEventListener("wheel", (event) => window.__wheel.push(event.defaultPrevented)); return true; })()`);
  const row = () => js(`(() => { const row = document.querySelector(".palette-limits .pick-chips"); const box = row.getBoundingClientRect(); return { left: row.scrollLeft, room: row.scrollWidth - row.clientWidth, x: box.left + box.width / 2, y: box.top + box.height / 2 }; })()`);
  // One turn of the wheel; gives what the page saw: true, the row kept it.
  const turn = async (deltaY) => { await js("window.__wheel = []; true"); const { x, y } = await row(); await send("Input.dispatchMouseEvent", { type: "mouseWheel", x, y, deltaX: 0, deltaY }); await until(() => js("window.__wheel.length")); return js("window.__wheel"); };
  const [start, kept, moved] = [await row(), await turn(60), await row()];
  check("the wheel moves the row of filters sideways", start.room > 60 && start.left === 0 && kept.join() === "true" && moved.left > 0, { start, kept, moved });
  for (let i = 0; i < 30 && (await row()).room - (await row()).left > 1; i++) await turn(120);
  const [end, given] = [await row(), await turn(120)];
  check("at the end of the row, the page gets the wheel", end.room - end.left <= 1 && given.join() === "false", { end, given });
  await send("Emulation.clearDeviceMetricsOverride");
  await answer("null");
  await js(`document.getElementById("palette").close()`);
  await until(() => js(`!document.getElementById("palette")`));

  // ---------- Notes & Docs ----------
  await js(`HelvyxUI.navigate("notes")`);
  await until(() => js(`document.querySelectorAll("#noteList .note-row").length === 5`));
  await js(`document.querySelector('[data-kfilter="all"]').click()`);
  const plain = await js(`document.getElementById("noteList").innerHTML`);
  check("no search: no mark, no passage, nothing announced", !/<mark|is-passage/.test(plain) && await text("#noteCount") === "", await text("#noteCount"));

  await fill("#noteSearch", "zephyr");
  check("notes: the count is announced", await until(async () => await text("#noteCount") === "2 résultats") && await js(`document.getElementById("noteCount").getAttribute("aria-live")`) === "polite", await text("#noteCount"));
  const marks = await texts("#noteList mark");
  check("notes: the words found are marked, in the title and the passages", marks.length === 3 && marks.every((word) => word === "zephyr"), marks);
  const passages = await texts("#noteList .is-passage");
  check("notes and documents show the passage found", passages.some((line) => line.startsWith("… ") && line.includes("souffle")) && passages.some((line) => line.includes("parle du zephyr en détail")), passages);
  await shot("notes");

  await fill("#noteSearch", "quartz");
  await until(async () => await text("#noteCount") === "1 résultat");
  check("notes: HTML in a title stays text", await text("#noteList .note-row-name") === `Piège ${XSS}` && (await texts("#noteList .is-passage mark")).join() === "quartz,quartz", [await text("#noteList .note-row-name"), await texts("#noteList mark")]);
  await answer(`(query) => query.get("kind") === "notes" ? { body: { results: [{ ...${JSON.stringify(hit("x", { snippet: `quartz ${XSS} &amp; fin` }))}, id: Number(document.querySelector("#noteList .note-row").dataset.id) }] } } : null`);
  await fill("#noteSearch", "quartz ");
  await sleep(100);
  await fill("#noteSearch", "quartz onerror");
  check("notes: HTML in a passage stays text, its words marked", await until(async () => await text("#noteList .is-passage") === `quartz ${XSS} &amp; fin`) && (await texts("#noteList .is-passage mark")).join() === "quartz,onerror", [await text("#noteList .is-passage"), await texts("#noteList mark")]);
  check("no image was made from the text", !await js(`!!document.querySelector("#noteList img")`));
  await answer("null");

  await fill("#noteSearch", "amp");
  await until(async () => await text("#noteList .note-row-name") === "R&D <b>amp</b> & co");
  check("\"amp\" leaves & and < as written", await text("#noteList .note-row-name") === "R&D <b>amp</b> & co" && (await text("#noteList .note-row-excerpt")).includes("Vis & écrou") && (await texts("#noteList mark")).join() === "amp,amp", [await text("#noteList .note-row-name"), await text("#noteList .note-row-excerpt"), await texts("#noteList mark")]);

  // A plural marks its singular as a whole word, never the start of another word.
  for (const [query, passage, expected] of [
    ["cours", "Le cours, un courrier, la cour et des Cours.", "cours,cour,Cours"],
    ["mois", "Ce mois, au moins un moine.", "mois"],
    ["prix", "Le prix, en principe.", "prix"],
    ["réseaux", "Un réseau, deux RÉSEAUX, sousréseau.", "réseau,RÉSEAUX"],
  ]) {
    await answer("null");
    await fill("#noteSearch", "");
    await until(() => js(`document.querySelectorAll("#noteList .note-row").length === 5`));
    // The server lists the row, so its text holds the passage too.
    await answer(`(query) => query.get("kind") === "documents" ? { body: { results: [{ ...${JSON.stringify(hit("x", { kind: "document", snippet: passage }))}, id: 901 }] } } : null`);
    psql(`\\c ${DB}\nUPDATE items SET body_md = '${passage}' WHERE id = 901;`);
    await fill("#noteSearch", query);
    const marked = () => texts('#noteList .note-row[data-type="doc"] .is-passage mark');
    check(`"${query}" marks ${expected}`, await until(async () => (await marked()).join() === expected, 4000), await marked());
  }
  await answer("null");

  await fill("#noteSearch", "introuvable");
  check("notes: no result is announced", await until(async () => await text("#noteCount") === "Aucun résultat."), await text("#noteCount"));
  await fill("#noteSearch", "");
  check("search cleared: the list is as before", await until(async () => await js(`document.getElementById("noteList").innerHTML`) === plain && await text("#noteCount") === ""), await text("#noteCount"));

  // ---------- Réglages, État du hub: PostgreSQL without checksums cannot say if the base is intact ----------
  for (const [value, shown] of [["null", "Non vérifiée"], ["true", "OK"], ["false", "Échec"]]) {
    await js(`(() => { window.__fetch ??= window.fetch; window.fetch = async (url, options) => { const response = await window.__fetch(url, options); if (!String(url).startsWith("/api/health")) return response; const health = await response.json(); health.facts.integrity_ok = ${value}; return Response.json(health); }; })()`);
    await js(`HelvyxUI.navigate("settings")`);
    // The last fact of the page.
    const integrity = () => js(`[...document.querySelectorAll('[data-section="status"] .settings-value')].at(-1)?.textContent ?? null`);
    check(`integrity ${value} is shown as ${shown}`, await until(async () => await integrity() === shown, 5000), await integrity());
  }
  // The page is left while a search waits: no error.
  await js(`HelvyxUI.navigate("notes")`);
  await until(() => js(`!!document.querySelector("#noteList .note-row")`));
  await js(`window.__errors = []; addEventListener("unhandledrejection", (event) => window.__errors.push(String(event.reason))); addEventListener("error", (event) => window.__errors.push(event.message)); true`);
  await fill("#noteSearch", "zephyr");
  await js(`document.activeElement.blur(); HelvyxUI.navigate("stats")`);
  await sleep(1200);
  check("leaving Notes & Docs during a search throws nothing", (await js("window.__errors.length")) === 0 && !await js(`!!document.getElementById("noteCount")`), await js("window.__errors"));
  await js(`HelvyxUI.navigate("notes")`);
  await until(() => js(`!!document.getElementById("noteSearch")`));
  await fill("#noteSearch", "");
  await sleep(400);
  check("no text from outside ran", await js("window.__xss === undefined"));
} catch (error) {
  console.log(`FAIL ${error.stack}`);
  failed.push("error");
}
console.log(failed.length ? `${failed.length} failed` : "test-search-ui: ok");
stop(failed.length ? 1 : 0);
