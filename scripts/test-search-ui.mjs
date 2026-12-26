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
    HELVYX_DATABASE_URL: `postgres://postgres:test@127.0.0.1:55432/${DB}` };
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
      const made = String(url).startsWith("/api/search") && window.__answer?.(new URL(url, location.href).searchParams);
      if (!made) return real(url, options);
      await new Promise((done) => setTimeout(done, made.wait || 0)); // answers even when it was dropped: the worst case
      if (!made.body) return real(url, options); // a slow request: dropped in between, it fails as in the browser
      return new Response(JSON.stringify(made.body), { status: made.status || 200, headers: { "Content-Type": "application/json" } });
    };` });
  await js(`fetch("/api/login", { method: "POST", headers: { "Content-Type": "application/json" }, body: ${JSON.stringify(credentials)} }).then((r) => r.status)`);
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
