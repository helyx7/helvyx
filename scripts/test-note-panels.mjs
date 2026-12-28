#!/usr/bin/env node
// Notes & Docs in three panels: the list, the text, the details. The side ones roll away, their state stays on the device,
// every filter works from its panel, and a text being typed never moves or disappears.
//
//   scripts/test-db.sh start && cargo build -p helvyx-cli && node scripts/test-note-panels.mjs
//
// Throwaway server, database and browser profile. Needs `chromium` (or CHROMIUM=/path); HELVYX_BIN picks another binary.
import { execFileSync, spawn } from "node:child_process";
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { createServer } from "node:net";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";

const BIN = process.env.HELVYX_BIN || resolve(import.meta.dirname, "../target/debug/helvyx");
const sleep = (ms) => new Promise((done) => setTimeout(done, ms));
const freePort = () => new Promise((done) => { const probe = createServer().listen(0, "127.0.0.1", () => { const { port } = probe.address(); probe.close(() => done(port)); }); });
const until = async (test, ms = 6000) => { for (const end = Date.now() + ms; Date.now() < end; await sleep(50)) { const value = await test(); if (value) return value; } return null; };
const tmp = mkdtempSync(join(tmpdir(), "helvyx-panels-"));
const [port, cdp] = [await freePort(), await freePort()];
const BASE = `http://127.0.0.1:${port}`;
const DB = `helvyx_panels_${process.pid}`;
const psql = (query) => execFileSync("docker", ["exec", "-i", "helvyx-pg-test", "psql", "-X", "-q", "-v", "ON_ERROR_STOP=1", "-U", "postgres"], { input: query });
const env = { ...process.env, HELVYX_CONFIG: join(tmp, "config.toml"), HELVYX_DATA_DIR: join(tmp, "data"), HELVYX_LANG: "fr", HELVYX_DATABASE_URL: `postgres://postgres:test@127.0.0.1:55432/${DB}` };
const PASSWORD = "ux-check-password";

let server, chrome;
const stop = (code) => {
  try { process.kill(-chrome.pid, "SIGKILL"); } catch { /* gone */ }
  server?.kill();
  setTimeout(() => { try { psql(`DROP DATABASE IF EXISTS ${DB} WITH (FORCE)`); } catch { /* container already stopped */ } rmSync(tmp, { recursive: true, force: true, maxRetries: 5 }); process.exit(code); }, 500);
};
process.on("SIGTERM", () => stop(2));
setTimeout(() => { console.log("FAIL timeout"); stop(2); }, 150000).unref();

const failed = [];
const check = (name, ok, seen = "") => { console.log(`${ok ? "ok  " : "FAIL"} ${name}${ok ? "" : ` ${JSON.stringify(seen)}`}`); if (!ok) failed.push(name); };

try {
  psql(`CREATE DATABASE ${DB}`);
  writeFileSync(env.HELVYX_CONFIG, `[server]\nbind = "127.0.0.1"\nport = ${port}\n`);
  const cli = (args, input) => execFileSync(BIN, args, { env, input, stdio: ["pipe", "ignore", "inherit"] });
  cli(["user", "add", "ux", "--password-stdin"], `${PASSWORD}\n`);
  mkdirSync(join(tmp, "docs"));
  writeFileSync(join(tmp, "docs/Guide.md"), `# Guide\n\n${["Un", "Deux", "Trois"].map((name) => `## Partie ${name}\n\n${"Une phrase du guide. ".repeat(120)}\n`).join("\n")}`);
  writeFileSync(join(tmp, "docs/Table.csv"), `${Array.from({ length: 16 }, (_, at) => `colonne_${at}`).join()}\n${"valeur assez longue,".repeat(15)}fin\n`);
  cli(["source", "add-local", "Docs", join(tmp, "docs")]);
  cli(["sync"]);
  server = spawn(BIN, ["serve", "--port", String(port)], { env, stdio: "ignore" });
  if (!await until(() => fetch(`${BASE}/healthz`).then((r) => r.ok, () => false), 20000)) throw new Error("server did not start");
  chrome = spawn(process.env.CHROMIUM || "chromium", ["--headless=new", `--remote-debugging-port=${cdp}`, "--no-first-run", "--disable-gpu", `--user-data-dir=${join(tmp, "chrome")}`, "about:blank"], { stdio: "ignore", detached: true });

  // The test's own session, apart from the browser: seeds the page, reads the truth.
  const credentials = JSON.stringify({ username: "ux", password: PASSWORD });
  const login = await fetch(`${BASE}/api/login`, { method: "POST", headers: { "Content-Type": "application/json" }, body: credentials });
  const cookie = login.headers.get("set-cookie").split(";")[0];
  const api = async (path, method = "GET", body) => { const response = await fetch(BASE + path, { method, headers: { cookie, Origin: BASE, ...(body ? { "Content-Type": "application/json" } : {}) }, body: body && JSON.stringify(body) }); if (!response.ok) throw new Error(`${method} ${path}: ${response.status} ${await response.text()}`); return response.json(); };
  const event = await api("/api/events", "POST", { title: "Examen", start_at: new Date(Date.now() + 864e5).toISOString(), end_at: new Date(Date.now() + 864e5 + 36e5).toISOString() });
  const add = async (title, body_md, more = {}) => {
    const { id } = await api("/api/notes", "POST", { title, body_md });
    if (Object.keys(more).length) await api(`/api/notes/${id}`, "PATCH", more);
    return id;
  };
  const target = await add("Alpha", "début", { tags: ["rust"], category: "Études" });
  await add("Bravo", `Voir [[Alpha]]. ${"unmottreslongsansespace".repeat(12)}`, { category: "Travail" });
  await add("Charlie", "lié", { tags: ["cuisine"], event_id: event.id ?? event.event?.id });
  const note = async (id) => (await api("/api/notes")).notes.find((entry) => entry.id === id);

  await until(() => fetch(`http://127.0.0.1:${cdp}/json/version`).then(() => true, () => false));
  const tab = await (await fetch(`http://127.0.0.1:${cdp}/json/new?${encodeURIComponent(BASE)}`, { method: "PUT" })).json();
  const socket = new WebSocket(tab.webSocketDebuggerUrl);
  await new Promise((done) => { socket.onopen = done; });
  const waiting = new Map();
  const errors = [];
  let last = 0;
  socket.onmessage = (message) => {
    const data = JSON.parse(message.data);
    if (data.method === "Runtime.exceptionThrown") errors.push(data.params.exceptionDetails.exception?.description || data.params.exceptionDetails.text);
    waiting.get(data.id)?.(data);
    waiting.delete(data.id);
  };
  const send = (method, params = {}) => new Promise((done, fail) => {
    const limit = setTimeout(() => fail(new Error(`no answer to ${method} in 10 s`)), 10000);
    waiting.set(++last, (data) => { clearTimeout(limit); done(data.result); });
    socket.send(JSON.stringify({ id: last, method, params }));
  });
  const js = async (expression) => {
    const answer = await send("Runtime.evaluate", { expression, awaitPromise: true, returnByValue: true });
    if (answer?.exceptionDetails) throw new Error(`${answer.exceptionDetails.exception?.description}\n  in ${expression.slice(0, 200)}`);
    return answer?.result?.value;
  };
  await send("Runtime.enable");
  const KEYS = { Tab: 9, Enter: 13, Escape: 27, " ": 32, End: 35 };
  const key = async (name, modifiers = 0) => {
    const text = { Enter: "\r", " ": " " }[name];
    const base = { key: name, code: name === " " ? "Space" : name, windowsVirtualKeyCode: KEYS[name], modifiers };
    await send("Input.dispatchKeyEvent", { type: text ? "keyDown" : "rawKeyDown", ...base, ...(text ? { text } : {}) });
    await send("Input.dispatchKeyEvent", { type: "keyUp", ...base });
  };
  const insert = (text) => send("Input.insertText", { text });
  const size = (width, height) => send("Emulation.setDeviceMetricsOverride", { width, height, deviceScaleFactor: 1, mobile: false });
  const seen = (selector) => js(`(() => { const box = document.querySelector(${JSON.stringify(selector)}); return Boolean(box?.getClientRects().length) && getComputedStyle(box).visibility === "visible"; })()`);
  const press = (selector) => js(`document.querySelector(${JSON.stringify(selector)}).click()`);
  const focused = (selector) => js(`Boolean(document.activeElement?.matches(${JSON.stringify(selector)}))`);
  const names = () => js(`[...document.querySelectorAll("#noteList .note-row-name")].map((name) => name.textContent).sort().join()`);
  const lists = async (name, expected) => check(name, await until(async () => await names() === expected, 4000), await names());
  const wide = () => js(`document.documentElement.scrollWidth <= innerWidth && document.querySelector(".app-main").scrollWidth <= document.querySelector(".app-main").clientWidth`);
  const load = async () => {
    // A closed layer gives its history entry back with history.go(): a navigation in the same instant would be taken back too.
    await until(() => js(`(async () => { const depth = history.state?.depth; await new Promise((done) => setTimeout(done, 200)); return depth === history.state?.depth; })()`));
    await js("window.before = true");
    await send("Page.navigate", { url: `${BASE}/?view=notes` });
    if (!await until(() => js(`!window.before && !!document.querySelector("#noteList .note-row")`).catch(() => false), 10000)) throw new Error("Notes & Docs did not open");
  };
  const openNote = async (id) => {
    await press(`.note-row[data-type="note"][data-id="${id}"]`);
    if (!await until(() => js(`document.querySelector(".note-editor")?.dataset.id === "${id}"`))) throw new Error(`note ${id} did not open`);
  };
  const openDoc = async (name) => {
    await js(`[...document.querySelectorAll('.note-row[data-type="doc"]')].find((row) => row.textContent.includes("${name}")).click()`);
    if (!await until(() => js(`document.querySelector(".knowledge-doc h2")?.textContent === "${name}" && !document.querySelector(".doc-preview-loading")`))) throw new Error(`${name} did not open`);
  };
  // Tab until the control has the focus, as a person does.
  const tabTo = async (selector, modifiers = 0) => { for (let at = 0; at < 90; at++) { if (await focused(selector)) return true; await key("Tab", modifiers); } return false; };

  await until(() => js("document.readyState === 'complete'"));
  await js(`localStorage.setItem("helvyx-lang", "fr"); fetch("/api/login", { method: "POST", headers: { "Content-Type": "application/json" }, body: ${JSON.stringify(credentials)} }).then((r) => r.status)`);
  await size(1440, 900);
  await load();

  // ---------- The left panel ----------
  const above = await js(`(() => {
    const top = document.getElementById("noteList").getBoundingClientRect().top;
    const shown = [...document.querySelectorAll("#notesList :is(input, select, textarea, button, summary)")].filter((box) => box.getClientRects().length && box.getBoundingClientRect().bottom <= top && !box.closest("#noteActiveFilters"));
    return shown.map((box) => box.id).join();
  })()`);
  check("1440 px: one search field and one filter button stand above the rows", above === "noteSearch,noteFiltersToggle", above);
  check("the filter panel is closed at first, and says so", !await seen("#noteFilters") && await js(`document.getElementById("noteFiltersToggle").getAttribute("aria-expanded") === "false"`));
  await lists("opened from the menu: notes and documents together, no filter", "Alpha,Bravo,Charlie,Guide,Table");
  await js(`HelvyxUI.navigate("documents")`); await lists("Documents keeps its filter", "Guide,Table");
  await press('.index [data-view="notes"]'); await lists("the menu shows both again", "Alpha,Bravo,Charlie,Guide,Table");
  await js(`HelvyxUI.navigate("more")`); await until(() => seen("#moreDialog[open]")); await press('#moreDialog [data-view="notes"]');
  await lists("Notes under « Plus » keeps its filter", "Alpha,Bravo,Charlie");
  check("that filter is counted and labelled", await js(`document.getElementById("noteFiltersToggle").textContent.trim()`) === "Filtres 1" && await seen('[data-clear="filter"]'));
  await press('[data-clear="filter"]');
  await lists("the label takes its filter away", "Alpha,Bravo,Charlie,Guide,Table");
  check("no filter: no number, no label", await js(`document.getElementById("noteFiltersToggle").textContent.trim()`) === "Filtres" && !await seen("#noteActiveFilters"));

  // The number of notes in the title follows at once.
  const count = () => js(`document.querySelector(".page-subtitle").textContent`);
  const three = await count();
  await press("#noteNew");
  check("a new note is counted at once", await until(async () => await count() === "4 notes · 2 documents", 2000), [three, await count()]);
  await press("#noteDelete"); await until(() => seen("dialog[open] .btn-danger")); await press("dialog[open] .btn-danger");
  check("a deleted note is no longer counted", await until(async () => await count() === "3 notes · 2 documents", 2000), await count());

  // A filter that leaves nothing says so and can be taken away there.
  await js(`(() => { const box = document.getElementById("noteSearch"); box.value = "introuvable"; box.dispatchEvent(new Event("input", { bubbles: true })); })()`);
  check("nothing found: the list offers to take the filters away", await until(() => js(`/^Rien ne correspond/.test(document.querySelector("#noteList .empty-state")?.textContent) && Boolean(document.querySelector("#noteList .empty-action"))`), 2000), await js(`document.getElementById("noteList").textContent`));
  check("a search does not change the number of notes", await count() === "3 notes · 2 documents", await count());
  await js(`document.querySelector("#noteList .empty-action")?.click()`);
  await lists("taken away: everything is back", "Alpha,Bravo,Charlie,Guide,Table");
  check("the search field is empty too", await js(`document.getElementById("noteSearch").value`) === "");

  // Every filter, by the keyboard alone.
  await js(`document.getElementById("noteSearch").focus()`);
  await key("Tab");
  check("Tab goes from the search to « Filtres »", await focused("#noteFiltersToggle"));
  await key("Enter");
  check("Enter opens the filters", await seen("#noteFilters") && await js(`document.getElementById("noteFiltersToggle").getAttribute("aria-expanded") === "true"`));
  const choose = async (selector) => { if (!await tabTo(selector)) throw new Error(`the keyboard does not reach ${selector}`); await key("Enter"); };
  const back = async (selector) => { if (!await tabTo(selector, 8)) throw new Error(`the keyboard does not go back to ${selector}`); await key("Enter"); };
  await choose('[data-kfilter="notes"]');
  await lists("type, notes", "Alpha,Bravo,Charlie");
  check("the button pressed keeps the focus", await focused('[data-kfilter="notes"]'));
  await choose('[data-kfilter="documents"]');
  await lists("type, documents", "Guide,Table");
  await choose('[data-kfilter="linked"]');
  await lists("type, linked", "Charlie");
  await back('[data-kfilter="all"]');
  await lists("type, all", "Alpha,Bravo,Charlie,Guide,Table");
  await choose('[data-category="Études"]');
  await lists("category", "Alpha");
  await choose('[data-category="Études"]');
  await lists("the same category again takes it away", "Alpha,Bravo,Charlie,Guide,Table");
  await choose('[data-tag="cuisine"]');
  await lists("tag", "Charlie");
  check("the tag pressed keeps the focus once the server answered", await focused('[data-tag="cuisine"]'));
  await back('[data-kfilter="notes"]');
  await back("#noteFiltersToggle");
  check("filters closed: both are counted and labelled", !await seen("#noteFilters") && await js(`document.getElementById("noteFiltersToggle").textContent.trim()`) === "Filtres 2" && await js(`[...document.querySelectorAll("[data-clear]")].map((label) => label.textContent.trim()).join()`) === "Notes,cuisine");
  await key("Tab");
  await key("Tab");
  check("a label says what it does", await js(`document.activeElement.getAttribute("aria-label")`) === "Retirer le filtre : cuisine", await js("document.activeElement.outerHTML"));
  await key("Enter");
  await lists("a tag taken away by its label", "Alpha,Bravo,Charlie");
  check("the focus goes to the next label", await until(() => focused('[data-clear="filter"]')));
  await key("Enter");
  await lists("the last label gone, everything is back", "Alpha,Bravo,Charlie,Guide,Table");
  check("the focus goes to « Filtres »", await focused("#noteFiltersToggle"));
  await key("Enter");
  await js(`(() => { const sort = document.getElementById("noteSort"); sort.value = "title"; sort.dispatchEvent(new Event("change", { bubbles: true })); })()`);
  check("sort", await until(() => js(`[...document.querySelectorAll("#noteList .note-row-name")].map((name) => name.textContent).join() === "Alpha,Bravo,Charlie,Guide,Table"`)));
  await choose('[data-roll="note-settings"] .rollmenu-trigger');
  check("the settings of the notes open from the filters", await until(() => seen("#noteTemplate")));
  await js(`document.getElementById("noteTemplate").value = "## Modèle"`);
  await press("#noteSettingsSave");
  check("the settings of the notes are saved", await until(async () => (await api("/api/notes/settings")).template === "## Modèle"));
  await press("#noteFiltersToggle");

  // ---------- The panels roll away ----------
  await openNote(target);
  const middle = await js(`[...document.querySelectorAll("#noteMain :is(input, select, textarea, button)")].map((box) => box.id).join()`);
  check("the middle holds the title and the text only", middle === "noteTitle,noteBody", middle);
  const inside = await js(`["noteTags", "noteCategory", "noteEvent", "notePin", "noteHistory", "noteDelete", "noteBacklinks"].filter((id) => !document.querySelector("#noteDetails #" + id)).join()`);
  check("the details hold the tags, category, event, pin, history, delete and mentions", inside === "", inside);
  check("« Mentionné dans » names the note that links here", await until(() => js(`document.querySelector("#noteDetails .note-backlink")?.textContent === "Bravo"`)));
  const PANELS = [["list", "#notesListToggle", "#notesList", "helvyx-notes-list"], ["details", "#noteDetailsToggle", "#noteDetails", "helvyx-notes-details"]];
  for (const [name, toggle, panel, pref] of PANELS) {
    const state = () => js(`(() => { const button = document.querySelector("${toggle}"); return [button.getAttribute("aria-expanded"), "#" + button.getAttribute("aria-controls") === "${panel}", localStorage.getItem("${pref}")].join(); })()`);
    const room = () => js(`document.getElementById("noteMain").offsetWidth`);
    const before = await room();
    check(`${name}: open at first`, await seen(panel) && (await state()).startsWith("true,true"), await state());
    await js(`document.querySelector("${toggle}").focus()`);
    await key("Enter");
    check(`${name}: Enter rolls it away, the focus stays on its button`, !await seen(panel) && await state() === "false,true,closed" && await focused(toggle), await state());
    check(`${name}: the middle takes the room`, await room() > before, [before, await room()]);
    await load();
    await openNote(target);
    check(`${name}: still away after a reload`, !await seen(panel) && (await state()).startsWith("false,true"), await state());
    await js(`document.querySelector("${toggle}").focus()`);
    await key(" ");
    check(`${name}: Space brings it back`, await seen(panel) && await state() === "true,true,open", await state());
    await load();
    await openNote(target);
    check(`${name}: still there after a reload`, await seen(panel), await state());
  }

  // ---------- Typing while a panel changes ----------
  await press("#noteTabWrite");
  await js(`(() => { const body = document.getElementById("noteBody"); window.body = body; body.focus(); body.setSelectionRange(body.value.length, body.value.length); })()`);
  let expected = "début";
  const word = async (text) => { expected += text; await insert(text); };
  for (const step of ["#notesListToggle", "#noteDetailsToggle", "#noteFiltersToggle", "#notesListToggle", "#noteDetailsToggle", "#noteFiltersToggle"]) {
    await word(" a");
    await press(step);
    await word("b");
  }
  for (const [width, height] of [[1000, 800], [390, 844], [1440, 900]]) { await size(width, height); await word(" c"); await sleep(120); await word("d"); }
  const typing = () => js(`[document.getElementById("noteBody") === window.body, document.activeElement === window.body, window.body.value].join("|")`);
  check("typing while panels move and the window changes: same field, same focus, every letter", await typing() === `true|true|${expected}`, [await typing(), expected]);
  check("and the server has it", await until(async () => (await note(target)).body_md === expected), (await note(target)).body_md);
  // Pin and category are saved from the details while the text goes on.
  await word(" e");
  await press("#notePin");
  await word("f");
  await js(`(() => { const box = document.getElementById("noteCategory"); box.value = "Travail"; box.dispatchEvent(new Event("change", { bubbles: true })); })()`);
  await word("g");
  check("pin and category changed during the typing: all three are saved", await until(async () => { const held = await note(target); return held.body_md === expected && held.pinned && held.category === "Travail"; }), await note(target));
  check("the pin says so, the field was not drawn again", await until(() => js(`document.getElementById("notePin").getAttribute("aria-pressed") === "true"`)) && await typing() === `true|true|${expected}`, await typing());
  await js(`document.getElementById("noteTags").focus()`);
  await key("End");
  await insert(", neuf");
  await key("Tab");
  check("tags typed in the details are saved", await until(async () => (await note(target)).tags === '["rust","neuf"]'), (await note(target)).tags);
  await js(`(() => { window.body.focus(); })()`);
  await key("End", 2);
  await word(" h");
  await press("#noteDetailsToggle");
  await send("Page.reload");
  check("a reload right after a panel closed loses nothing", await until(async () => (await note(target)).body_md === expected), (await note(target)).body_md);

  // ---------- Below the desktop: the details lie over the text ----------
  await js(`localStorage.setItem("helvyx-notes-details", "open")`);
  for (const [width, height, where] of [[900, 800, "right"], [390, 844, "bottom"]]) {
    await size(width, height);
    await load();
    await openNote(target);
    check(`${width} px: the text comes first, the details wait`, await seen("#noteMain") && !await seen("#noteDetails"));
    const text = await js(`document.getElementById("noteMain").offsetWidth`);
    if (!await tabTo("#noteDetailsToggle")) throw new Error("the keyboard does not reach « Détails »");
    await key("Enter");
    await sleep(500);
    const place = await js(`(() => { const box = document.getElementById("noteDetails").getBoundingClientRect(); return [document.getElementById("noteMain").offsetWidth, Math.round(innerWidth - box.right), Math.round(innerHeight - box.bottom), Math.round(box.width)]; })()`);
    check(`${width} px: the details come from the ${where}, the text keeps its width`, place[0] === text && (where === "bottom" ? place[2] === 0 && place[3] === width : place[1] >= 0 && place[1] < 60 && place[3] <= 360), place);
    await key("Tab");
    check(`${width} px: the text behind the details is dimmed`, await js(`(() => { const [box, pseudo] = innerWidth < 768 ? ["#knowledgeView", "::after"] : [".notes-body", "::before"]; const veil = getComputedStyle(document.querySelector(box), pseudo); return parseFloat(veil.height) > 200 && !/, 0\\)$|transparent/.test(veil.backgroundColor); })()`));
    check(`${width} px: Tab goes into the details`, await js(`document.getElementById("noteDetails").contains(document.activeElement)`));
    const hit = await js(`[...document.querySelectorAll("#noteDetails :is(input, select, button)")].filter((box) => { const at = box.getBoundingClientRect(); const top = document.elementFromPoint(at.left + at.width / 2, at.top + at.height / 2); return at.bottom < innerHeight && !box.contains(top); }).map((box) => box.id).join()`);
    check(`${width} px: nothing lies over the details`, hit === "", hit);
    await key("Escape");
    check(`${width} px: Escape closes them, the focus goes back to the button`, await until(async () => !await seen("#noteDetails")) && await focused("#noteDetailsToggle"));
    await press("#noteDetailsToggle");
    await sleep(300);
    await js("history.back()");
    check(`${width} px: Back closes them, the note stays open`, await until(async () => !await seen("#noteDetails")) && await seen(".note-editor"));
    await sleep(200);
    await press("#noteDetailsToggle");
    await sleep(300);
    for (const type of ["mousePressed", "mouseReleased"]) await send("Input.dispatchMouseEvent", { type, x: where === "bottom" ? 40 : 240, y: Math.round(height * (where === "bottom" ? 0.15 : 0.9)), button: "left", clickCount: 1 });
    check(`${width} px: a click beside them closes them`, await until(async () => !await seen("#noteDetails")));
    check(`${width} px: the choice made on a wide screen is untouched`, await js(`localStorage.getItem("helvyx-notes-details")`) === "open");
    // Another page while they are open: no error (checked at the end), and one step back returns here.
    await press("#noteDetailsToggle");
    await sleep(300);
    await js(`HelvyxUI.navigate("tasks")`);
    await until(async () => !await seen("#knowledgeView"));
    await sleep(300);
    await js("history.back()");
    check(`${width} px: another page opened over them, then Back: the note again, details closed`, await until(() => seen(".note-editor")) && !await seen("#noteDetails"));
    await sleep(300);
    if (where === "bottom") {
      await press("#noteBack");
      check("390 px: « ← Liste » goes back to the list", await until(() => seen("#noteList")) && !await seen(".notes-center"));
    }
  }

  // ---------- Documents ----------
  await size(1440, 900);
  await load();
  await openDoc("Guide");
  const doc = await js(`[...document.querySelectorAll(".doc-viewer-actions .btn")].map((button) => button.textContent.trim()).join() + "|" + [...document.querySelectorAll("#noteDetails dt")].map((term) => term.textContent).join() + "|" + document.querySelectorAll("#noteDetails .doc-contents a").length + "|" + !!document.querySelector("#noteDetails [data-doc-task]")`);
  check("a document: open and download in the middle; facts, contents and task in the details", /^Ouvrir le fichier,Télécharger\|Type,Taille,Date.*\|4\|true$/.test(doc), doc);
  const jumped = () => js(`(() => { const top = document.getElementById("doc-h-2").getBoundingClientRect().top; return top > document.querySelector(".notes-bar").getBoundingClientRect().bottom - 1 && top < 300; })()`);
  await press('.doc-contents a[href="#doc-h-2"]');
  check("the contents table goes to its heading, clear of the bar", await until(jumped), await js(`document.getElementById("doc-h-2").getBoundingClientRect().top`));
  await size(390, 844);
  await sleep(200);
  await js(`document.querySelector(".app-main").scrollTop = 0`);
  await press("#noteDetailsToggle");
  await sleep(300);
  await press('.doc-contents a[href="#doc-h-2"]');
  await sleep(500);
  check("390 px: a line of the contents closes the panel and goes there", !await seen("#noteDetails") && await js(`(() => { const top = document.getElementById("doc-h-2").getBoundingClientRect().top; return top >= 50 && top < 300; })()`), await js(`document.getElementById("doc-h-2").getBoundingClientRect().top`));

  // ---------- Motion ----------
  await size(1440, 900);
  const moving = await js(`(async () => {
    const main = document.getElementById("noteMain"), rows = [...document.querySelectorAll("#noteList .note-row")], seen = { moved: 0, cut: 0 };
    let on = true;
    const watch = () => { const runs = main.getAnimations({ subtree: true }).some((animation) => animation.playState === "running"); if (runs) seen.moved++; if (runs && !main.classList.contains("is-new")) seen.cut++; if (on) requestAnimationFrame(watch); };
    watch();
    rows[0].click(); await new Promise((done) => setTimeout(done, 150)); rows[1].click(); await new Promise((done) => setTimeout(done, 900)); on = false;
    return [seen.moved > 0, seen.cut, main.classList.contains("is-new")].join();
  })()`);
  check("two rows in a row: the motion ends when the browser says so", moving === "true,0,false", moving);
  await js(`document.documentElement.classList.add("reduce-motion")`);
  const still = await js(`(() => { const count = (id) => { document.getElementById(id).click(); return document.getElementById("knowledgeView").getAnimations({ subtree: true }).length; }; return [count("noteDetailsToggle"), count("noteDetailsToggle"), count("notesListToggle"), count("notesListToggle")].join(); })()`);
  check("reduced motion: the panels change without movement", still === "0,0,0,0", still);
  await js(`document.documentElement.classList.remove("reduce-motion")`);

  // ---------- Every width ----------
  for (const [width, height] of [[320, 640], [390, 844], [768, 1024], [1200, 800], [1440, 900], [1920, 1080], [3840, 2160]]) {
    await size(width, height);
    await load();
    const wrong = [];
    const look = async (what) => { if (!await wide()) wrong.push(what); };
    await look("list");
    await press("#noteFiltersToggle");
    await look("filters");
    await press('[data-kfilter="all"]');
    await js(`[...document.querySelectorAll("#noteList .note-row")].find((row) => row.textContent.includes("Bravo")).click()`);
    await until(() => seen(".note-editor"));
    await look("note");
    const open = () => js(`document.getElementById("knowledgeView").dataset.details === "open"`);
    if (!await open()) await press("#noteDetailsToggle");
    await sleep(300);
    await look("details");
    await press("#noteTabWrite");
    await look("editor");
    await press("#noteDetailsToggle");
    if (width < 768) { await press("#noteBack"); await until(() => seen("#noteList")); }
    else { await press("#notesListToggle"); await look("list away"); await press("#notesListToggle"); }
    await openDoc("Table");
    await look("table");
    if (await open()) await press("#noteDetailsToggle");
    check(`${width} px: nothing scrolls sideways`, !wrong.length, wrong);
    await js(`localStorage.removeItem("helvyx-notes-details"); document.getElementById("noteFilters").hidden || document.getElementById("noteFiltersToggle").click()`);
  }
  check("no error in the page", !errors.length, errors);
} catch (error) {
  check("the test ran to its end", false, error.stack);
}
console.log(failed.length ? `\n${failed.length} failed` : "\nall ok");
stop(failed.length ? 1 : 0);
