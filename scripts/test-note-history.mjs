#!/usr/bin/env node
// The history of a note in the page: read an old text, bring it back, find a deleted note in the Trash, delete for ever.
// Nothing typed is lost on the way: before, during and after a restore, in one tab or two.
//
//   scripts/test-db.sh start && cargo build -p helvyx-cli && node scripts/test-note-history.mjs
//
// Throwaway server, database and browser profile. Needs `chromium` (or CHROMIUM=/path); HELVYX_BIN picks another binary.
import { execFileSync, spawn } from "node:child_process";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { createServer } from "node:net";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";

const BIN = process.env.HELVYX_BIN || resolve(import.meta.dirname, "../target/debug/helvyx");
const sleep = (ms) => new Promise((done) => setTimeout(done, ms));
const freePort = () => new Promise((done) => { const probe = createServer().listen(0, "127.0.0.1", () => { const { port } = probe.address(); probe.close(() => done(port)); }); });
const until = async (test, ms = 6000) => { for (const end = Date.now() + ms; Date.now() < end; await sleep(50)) { const value = await test(); if (value) return value; } return null; };
const tmp = mkdtempSync(join(tmpdir(), "helvyx-history-"));
const [port, cdp] = [await freePort(), await freePort()];
const BASE = `http://127.0.0.1:${port}`;
const DB = `helvyx_history_${process.pid}`;
const psql = (query, db = "postgres") => execFileSync("docker", ["exec", "-i", "helvyx-pg-test", "psql", "-X", "-q", "-t", "-A", "-v", "ON_ERROR_STOP=1", "-U", "postgres", "-d", db], { input: query }).toString().trim();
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
  execFileSync(BIN, ["user", "add", "ux", "--password-stdin"], { env, input: `${PASSWORD}\n`, stdio: ["pipe", "ignore", "inherit"] });
  server = spawn(BIN, ["serve", "--port", String(port)], { env, stdio: "ignore" });
  chrome = spawn(process.env.CHROMIUM || "chromium", ["--headless=new", `--remote-debugging-port=${cdp}`, "--no-first-run", "--disable-gpu", `--user-data-dir=${join(tmp, "chrome")}`, "about:blank"], { stdio: "ignore", detached: true });
  for (const url of [`${BASE}/healthz`, `http://127.0.0.1:${cdp}/json/version`]) if (!await until(() => fetch(url).then((r) => r.ok, () => false), 20000)) throw new Error(`${url} did not start`);

  // The test's own session, apart from the browser: seeds the notes, reads the truth.
  const credentials = JSON.stringify({ username: "ux", password: PASSWORD });
  const login = await fetch(`${BASE}/api/login`, { method: "POST", headers: { "Content-Type": "application/json" }, body: credentials });
  const cookie = login.headers.get("set-cookie").split(";")[0];
  const api = async (path, method = "GET", body) => { const response = await fetch(BASE + path, { method, headers: { cookie, Origin: BASE, ...(body ? { "Content-Type": "application/json" } : {}) }, body: body && JSON.stringify(body) }); if (!response.ok) throw new Error(`${method} ${path}: ${response.status} ${await response.text()}`); return response.json(); };
  const all = async () => (await api("/api/notes")).notes;
  const note = async (id) => (await all()).find((entry) => entry.id === id);
  const edit = (id, patch) => api(`/api/notes/${id}`, "PATCH", patch);
  // A note whose text was `bodies` one after the other, each from its own writing session.
  const add = async (title, bodies, more = {}) => {
    const { id } = await api("/api/notes", "POST", { title, body_md: bodies[0], ...more });
    for (const body_md of bodies.slice(1)) {
      await edit(id, { body_md });
      psql(`UPDATE note_versions SET in_session = false WHERE note_id = ${id}`, DB);
    }
    return id;
  };
  const versions = (id) => api(`/api/notes/${id}/versions`);
  const oldTexts = async (id) => Promise.all((await versions(id)).map(async (version) => (await api(`/api/notes/versions/${version.id}`)).body_md));
  const has = (id, text) => until(async () => (await note(id))?.body_md === text);

  const errors = [];
  const open = async (opener = null) => {
    let target;
    if (opener) { // its own window: a tab in front would hide the first one
      const { targetId } = await opener.send("Target.createTarget", { url: BASE, newWindow: true });
      target = await until(async () => (await (await fetch(`http://127.0.0.1:${cdp}/json`)).json()).find((entry) => entry.id === targetId));
    } else target = await (await fetch(`http://127.0.0.1:${cdp}/json/new?${encodeURIComponent(BASE)}`, { method: "PUT" })).json();
    const socket = new WebSocket(target.webSocketDebuggerUrl);
    await new Promise((done) => { socket.onopen = done; });
    const waiting = new Map();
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
    const KEYS = { Tab: 9, Enter: 13, Escape: 27, " ": 32 };
    const key = async (name, modifiers = 0) => {
      const text = { Enter: "\r", " ": " " }[name];
      const base = { key: name, code: name === " " ? "Space" : name, windowsVirtualKeyCode: KEYS[name], modifiers };
      await send("Input.dispatchKeyEvent", { type: text ? "keyDown" : "rawKeyDown", ...base, ...(text ? { text } : {}) });
      await send("Input.dispatchKeyEvent", { type: "keyUp", ...base });
    };
    const page = {
      send, js, key,
      size: (width, height) => send("Emulation.setDeviceMetricsOverride", { width, height, deviceScaleFactor: 1, mobile: false }),
      seen: (selector) => js(`Boolean(document.querySelector(${JSON.stringify(selector)})?.checkVisibility())`),
      press: async (selector) => { if (!await until(() => js(`Boolean(document.querySelector(${JSON.stringify(selector)}))`))) throw new Error(`${selector} is not there`); await js(`document.querySelector(${JSON.stringify(selector)}).click()`); },
      focused: (selector) => js(`Boolean(document.activeElement?.matches(${JSON.stringify(selector)}))`),
      text: (selector) => js(`document.querySelector(${JSON.stringify(selector)})?.innerText.trim() ?? null`),
      body: () => js(`document.getElementById("noteBody")?.value`),
      said: (words) => until(() => js(`document.getElementById("helvyxToast")?.textContent.includes(${JSON.stringify(words)})`)),
      // Tab until the control has the focus, as a person does.
      tabTo: async (selector) => { for (let at = 0; at < 90; at++) { if (await page.focused(selector)) return; await key("Tab"); } throw new Error(`the keyboard does not reach ${selector}`); },
      type: async (text) => { await js(`(() => { document.getElementById("noteTabWrite").click(); const field = document.getElementById("noteBody"); field.focus(); field.setSelectionRange(field.value.length, field.value.length); })()`); await send("Input.insertText", { text }); },
      go: async (view, ready) => {
        // A closed layer gives its history entry back with history.go(): a navigation in the same instant would be taken back too.
        await sleep(250);
        await js("window.before = true");
        await send("Page.navigate", { url: `${BASE}/?view=${view}` });
        if (!await until(() => js(`!window.before && Boolean(document.querySelector(${JSON.stringify(ready)}))`).catch(() => false), 10000)) throw new Error(`${view} did not open`);
      },
      show: async (id) => {
        await page.press(`.note-row[data-type="note"][data-id="${id}"]`);
        if (!await until(() => js(`document.querySelector(".note-editor")?.dataset.id === "${id}"`))) throw new Error(`note ${id} did not open`);
      },
      // The history of the open note, with its lines.
      history: async () => { await page.closed(); await page.press("#noteHistory"); if (!await until(() => page.seen(".note-history .note-version"))) throw new Error("the history has no line"); },
      read: async (at = 1) => { await page.press(`.note-version:nth-child(${at}) > summary`); if (!await until(() => page.seen(`.note-version:nth-child(${at}) .note-old`))) throw new Error("the old text did not open"); },
      closed: () => until(() => js(`!document.querySelector("dialog[open], .note-history")`)), // it leaves the page after its movement
      confirm: async () => { await page.press(".confirm-dialog[open] .btn-danger"); },
    };
    // Requests whose "METHOD path" matches window.hold wait for window.release(). window.cut makes them fail as a dead network does.
    await send("Page.enable");
    await send("Page.addScriptToEvaluateOnNewDocument", { source: `(() => { const real = window.fetch; let wake = []; window.release = () => { window.hold = null; wake.splice(0).forEach((go) => go()); };
      window.fetch = async (path, options) => { const name = (options?.method || "GET") + " " + path; if (window.cut?.test(name)) throw new TypeError("cut"); if (window.hold?.test(name)) { window.held = name; await new Promise((go) => wake.push(go)); } return real(path, options); }; })()` });
    return page;
  };

  const physics = await add("Physique", ["début", "début deux"], { tags: ["école"], category: "Études" });
  const empty = await add("Jamais changée", ["seul texte"]);
  const long = await add("Longue", [`${"motsansespace".repeat(40)}\n${"ligne\n".repeat(60)}`, "court"], { tags: ["un", "deux"], category: "Travail" });
  const page = await open();
  await until(() => page.js("document.readyState === 'complete'"));
  await page.js(`localStorage.setItem("helvyx-lang", "fr"); fetch("/api/login", { method: "POST", headers: { "Content-Type": "application/json" }, body: ${JSON.stringify(credentials)} }).then((r) => r.status)`);
  await page.size(1440, 900);
  await page.go("notes", ".note-row");

  // ---------- Edit, history, old text, bring back ----------
  await page.show(physics);
  await page.type(" trois");
  await page.history();
  check("what was just typed is saved before the history opens", (await note(physics)).body_md === "début deux trois");
  const lines = await page.js(`[...document.querySelectorAll(".note-version > summary")].map((line) => line.innerText.replace(/\\s+/g, " ")).join("|")`);
  check("a line says when the text was replaced, and how much shorter it is", /^Remplacé le \d.*6 caractères de moins\|Remplacé le \d.*11 caractères de moins$/.test(lines), lines);
  await page.read(1);
  check("the old text is shown, marked as old", await page.text(".note-old") === "début deux" && await page.seen(".note-version-text .badge") && /Ancien texte, lecture seule/.test(await page.text(".note-version-text")), await page.text(".note-version-text"));
  check("nobody can write in it", await page.js(`!document.querySelector(".note-history :is(input, textarea, [contenteditable])")`));
  await page.press(".note-version[open] [data-restore]");
  check("bring back: the page says that the replaced text became a version", await page.said("Celui d’avant est devenu une version"));
  check("bring back: the note and the editor have the old text", await has(physics, "début deux") && await until(async () => await page.body() === "début deux"), await page.body());
  check("bring back: the text it replaced is in the history", (await oldTexts(physics))[0] === "début deux trois", await oldTexts(physics));
  check("bring back: the dialog is closed, the focus is on « Historique »", await page.closed() && await until(() => page.focused("#noteHistory")), await page.js("document.activeElement.outerHTML.slice(0, 200)"));
  await page.type(" après");
  check("the next words are saved, without a question", await has(physics, "début deux après") && !await page.seen("#noteConflict [data-keep-both]"), (await note(physics)).body_md);

  // ---------- Typing around a restore ----------
  // The save cannot leave: nothing is replaced, and the words stay.
  await page.history();
  await page.read(1);
  await page.press("[data-close]");
  await page.closed();
  await page.js("window.cut = /^PATCH/");
  await page.type(" bloqué");
  await page.history();
  await page.read(1);
  const before = (await versions(physics)).length;
  await page.press(".note-version[open] [data-restore]");
  check("words that cannot be saved: the restore refuses with a sentence", await page.said("Rien n’a été remplacé"), await page.text("#helvyxToast"));
  check("and nothing changed, here or on the server", await page.body() === "début deux après bloqué" && (await note(physics)).body_md === "début deux après" && (await versions(physics)).length === before);
  await page.js("window.cut = null");
  await page.key("Escape");
  await page.closed();
  await page.type("!"); // the next key sends all of it, sooner than the next try
  check("the words arrive once the server answers", await has(physics, "début deux après bloqué!"), (await note(physics)).body_md);

  // The dialog is closed while the server answers, and the person types.
  await page.history();
  await page.read(2);
  const asked = await page.text(".note-version[open] .note-old");
  await page.js("window.hold = /restore$/");
  await page.press(".note-version[open] [data-restore]");
  await until(() => page.js("Boolean(window.held)"));
  await page.key("Escape");
  await page.closed();
  await page.type(" pendant");
  await sleep(1000); // longer than the wait of the automatic save
  await page.js("window.release()");
  check("typing during a restore: the page asks which text to keep", await until(() => page.seen("#noteConflict [data-keep-both]")), await page.body());
  check("the words are still in the editor", await page.body() === "début deux après bloqué! pendant", await page.body());
  await page.press("[data-keep-both]");
  check("keep both: the words are in a note, the old text in the other", await until(async () => (await all()).some((entry) => entry.body_md === "début deux après bloqué! pendant")) && await has(physics, asked), (await all()).map((entry) => entry.body_md.slice(0, 60)));

  // ---------- Two tabs ----------
  const pair = await add("Deux onglets", ["ancien", "nouveau"]);
  await page.go("notes", `.note-row[data-id="${pair}"]`);
  await page.show(pair);
  const other = await open(page);
  await other.size(1440, 900);
  await other.go("notes", `.note-row[data-id="${pair}"]`);
  await other.show(pair);
  await page.history();
  await page.read(1);
  await page.press(".note-version[open] [data-restore]");
  check("two tabs: the other one shows the restored text", await until(async () => await other.body() === "ancien"), await other.body());
  await other.type(" suite");
  check("two tabs: it goes on from there", await has(pair, "ancien suite") && await until(async () => await page.body() === "ancien suite"), [(await note(pair)).body_md, await page.body()]);
  await other.js("window.hold = /^PATCH/");
  await other.type(" ici");
  await until(() => other.js("Boolean(window.held)"));
  await page.history();
  await page.js(`[...document.querySelectorAll(".note-version")].find((line) => line.innerText.includes("1 caractère de plus") || line.innerText.includes("5 caractères de moins")).querySelector("summary").click()`);
  await until(() => page.seen(".note-version[open] [data-restore]"));
  await page.press(".note-version[open] [data-restore]");
  await page.closed();
  await other.js("window.release()");
  check("two tabs: words typed there during a restore here are kept, and the person chooses", await until(() => other.seen("#noteConflict [data-keep-both]")) && await other.body() === "ancien suite ici", await other.body());
  await other.press("[data-keep-both]");
  check("two tabs: both texts exist", await until(async () => (await all()).some((entry) => entry.body_md === "ancien suite ici")) && (await oldTexts(pair)).includes("ancien suite"), await oldTexts(pair));

  // A version deleted in another tab.
  await page.history();
  await page.read(1);
  await api(`/api/notes/${pair}/versions`, "DELETE");
  await page.press(".note-version[open] [data-restore]");
  check("an old text gone meanwhile: a sentence, and the list as it is now", await page.said("Cet ancien texte n’existe plus") && await until(() => page.seen(".note-history .empty-state")), await page.text("#helvyxToast"));
  await page.key("Escape");
  await page.closed();

  // ---------- The same text twice ----------
  const same = await add("Deux fois", ["un", "deux"]);
  await page.go("notes", `.note-row[data-id="${same}"]`);
  await page.show(same);
  for (const [said, count] of [["Celui d’avant est devenu une version", 2], ["Rien à changer", 2]]) {
    await page.history();
    await page.js(`document.querySelector(".note-version:last-child > summary").click()`); // « un », the oldest
    await page.press(".note-version[open] [data-restore]");
    check(`bring back « un »: the page says « ${said} »`, await page.said(said) && (await note(same)).body_md === "un" && (await versions(same)).length === count, [await page.text("#helvyxToast"), await oldTexts(same)]);
    await page.closed();
  }

  // ---------- Deleting a note whose words are not saved ----------
  const clash = await add("Conflit", ["base"]);
  for (const tab of [page, other]) { await tab.go("notes", `.note-row[data-id="${clash}"]`); await tab.show(clash); }
  await page.js("window.hold = /^PATCH/");
  await page.type(" ici");
  await until(() => page.js("Boolean(window.held)"));
  await other.type(" ailleurs");
  await has(clash, "base ailleurs");
  await page.press("#noteDelete");
  await page.confirm();
  await page.js("window.release()");
  check("a conflict, then a deletion: a sentence, and the note stays", await page.said("La note est gardée") && (await note(clash))?.body_md === "base ailleurs", [await page.text("#helvyxToast"), await note(clash)]);
  check("the words stay in the editor, with the choice", await until(() => page.seen("#noteConflict [data-keep-both]")) && await page.body() === "base ici" && await page.js(`Object.values(localStorage).some((text) => text.includes("base ici"))`), await page.body());
  if (await page.seen("#noteConflict [data-keep-both]")) await page.press("[data-keep-both]");
  check("keep both still works after it", await until(async () => (await all()).some((entry) => entry.body_md === "base ici")));

  const late = await add("Trop tard", ["avant"]);
  await page.go("notes", `.note-row[data-id="${late}"]`);
  await page.show(late);
  await page.js("window.hold = /^DELETE/");
  await page.press("#noteDelete");
  await page.confirm();
  await until(() => page.js("window.held?.startsWith('DELETE')"));
  await page.closed();
  await page.type(" après");
  await page.js("window.release()");
  check("words typed while the note is being deleted: they are in a new note", await until(async () => (await all()).some((entry) => entry.body_md === "avant après" && entry.id !== late)) && !await note(late), (await all()).map((entry) => entry.body_md.slice(0, 30)));
  await api(`/api/notes/${late}/versions`, "DELETE"); // the Trash is empty again for the checks below

  // ---------- Empty, waiting, failed ----------
  await page.go("notes", `.note-row[data-id="${empty}"]`);
  await page.show(empty);
  await page.press("#noteHistory");
  check("no history: a sentence says what will come", await until(async () => /Pas encore d’ancien texte/.test(await page.text(".note-history .dialog-body"))) && !await page.seen("[data-purge-all]"));
  await page.key("Escape");
  await page.closed();
  await page.js("window.hold = /versions$/");
  await page.press("#noteHistory");
  check("waiting: a sentence", await until(async () => await page.text(".note-history [role=status]") === "Chargement de l’historique…"));
  await page.js("window.release(); window.cut = /versions$/");
  await page.key("Escape");
  await page.closed();
  await page.press("#noteHistory");
  check("failed: a sentence and a way to try again", await until(async () => /^L’historique ne peut pas être lu/.test(await page.text(".note-history [role=alert]"))) && await page.text(".note-history .dialog-body button") === "Réessayer");
  await page.js("window.cut = null");
  await page.press(".note-history .dialog-body button");
  check("try again works", await until(() => page.seen(".note-history .empty-state")));
  await page.key("Escape");
  check("Escape closes, the focus goes back to « Historique »", await page.closed() && await until(() => page.focused("#noteHistory")));

  // ---------- Delete one old text, then all, with the keyboard alone ----------
  await page.show(long);
  await edit(long, { body_md: "secret" });
  psql(`UPDATE note_versions SET in_session = false WHERE note_id = ${long}`, DB);
  await edit(long, { body_md: "final" });
  await until(async () => await page.body() === "final");
  await page.tabTo("#noteHistory");
  await page.key("Enter");
  await until(() => page.seen(".note-version"));
  await page.tabTo(".note-version:first-child > summary");
  await page.key("Enter");
  await until(() => page.seen(".note-version[open] .note-old"));
  check("keyboard: Enter opens an old text", await page.text(".note-version[open] .note-old") === "secret");
  await page.tabTo(".note-version[open] [data-purge]");
  await page.key("Enter");
  await until(() => page.seen(".confirm-dialog[open]"));
  check("delete for ever asks first, and names what goes", /« Longue »/.test(await page.text(".confirm-dialog")), await page.text(".confirm-dialog"));
  await page.key("Escape");
  check("keyboard: Escape keeps it, the focus goes back to the button", await until(() => page.focused(".note-version[open] [data-purge]")) && (await versions(long)).length === 3, await page.js("document.activeElement.outerHTML.slice(0, 200)"));
  await page.key("Enter");
  await until(() => page.seen(".confirm-dialog[open]"));
  await page.tabTo(".confirm-dialog .btn-danger");
  await page.key("Enter");
  check("keyboard: that text is gone, the others stay", await until(async () => (await versions(long)).length === 2) && !(await oldTexts(long)).includes("secret"));
  check("keyboard: the focus goes to the next line", await until(() => page.focused(".note-version > summary")), await page.js("document.activeElement.outerHTML.slice(0, 200)"));
  await page.key("Enter");
  await until(() => page.seen(".note-version[open] [data-restore]"));
  await page.tabTo(".note-version[open] [data-restore]");
  await page.key("Enter");
  check("keyboard: bring back", await has(long, "court") && await until(() => page.focused("#noteHistory")), (await note(long)).body_md);
  await page.closed();
  await page.key("Enter");
  if (!await until(() => page.seen("[data-purge-all]"))) throw new Error("Enter does not open the history again");
  await page.tabTo("[data-purge-all]");
  await page.key("Enter");
  check("the whole history: the question counts what goes", await until(async () => /3 anciens textes/.test(await page.text(".confirm-dialog"))), await page.text(".confirm-dialog"));
  await page.confirm();
  check("the whole history is gone, the note is not", await until(async () => !(await versions(long)).length) && (await note(long)).body_md === "court" && psql(`SELECT count(*) FROM note_versions WHERE note_id = ${long}`, DB) === "0");
  await page.key("Escape");
  await page.closed();

  // ---------- A deleted note, from the Trash ----------
  const kept = await add("Recette", ["farine"], { tags: ["cuisine"], category: "Perso", pinned: true });
  const lost = await add("Mot intime", ["phrase intime", "phrase intime bis"]);
  await page.go("notes", `.note-row[data-id="${kept}"]`);
  await page.show(kept);
  await page.type(" et sel");
  await page.press("#noteDelete");
  await until(() => page.seen(".confirm-dialog[open]"));
  check("the question says that the note stays 180 days in the Trash", /corbeille pendant 180 jours/.test(await page.text(".confirm-dialog")), await page.text(".confirm-dialog"));
  await page.confirm();
  check("the note is deleted", await until(async () => !await note(kept)));
  await api(`/api/notes/${lost}`, "DELETE");
  const row = (id) => `[data-trash-kind="note"][data-trash-id="${id}"]`;
  await page.go("trash", row(kept));
  check("Trash: the row says when it was deleted and until when it stays", /Recette\s+Note\s+Supprimée le .+\s+Gardée jusqu’au /.test(await page.text(row(kept))), await page.text(row(kept)));
  check("Trash: the button has the word of the other rows", await page.text(`${row(kept)} [data-trash-action="restore"]`) === "Restaurer" && await page.js(`fetch("/app.js").then((r) => r.text()).then((code) => (code.match(/data-trash-action="restore">\\$\\{t\\("Restaurer"\\)/g) || []).length)`) === 3);
  await page.tabTo(`${row(kept)} [data-trash-action="restore"]`);
  await page.key("Enter");
  const back = await until(() => note(kept));
  check("the note is back with its last words, tags, category and pin", back?.body_md === "farine et sel" && back.title === "Recette" && back.tags === '["cuisine"]' && back.category === "Perso" && Boolean(back.pinned), back);
  check("its row is gone, the focus goes to the next note", await until(async () => !await page.seen(row(kept))) && await until(() => page.focused(`${row(lost)} button`)), await page.js("document.activeElement.outerHTML.slice(0, 200)"));
  await page.tabTo(`${row(lost)} [data-trash-action="purge"]`);
  await page.key("Enter");
  await until(() => page.seen(".confirm-dialog[open]"));
  check("delete for ever names the note and its old texts", /« Mot intime »/.test(await page.text(".confirm-dialog")) && /tous ses anciens textes/.test(await page.text(".confirm-dialog")), await page.text(".confirm-dialog"));
  await page.confirm();
  check("no row of the database holds the text any more", await until(() => psql("SELECT count(*) FROM note_versions WHERE body_md LIKE '%intime%'", DB) === "0"));
  check("and its row leaves the Trash", await until(async () => !await page.seen(row(lost))));
  check("an empty Trash says that a deleted note stays 180 days", await until(async () => /Une note supprimée y reste 180 jours/.test(await page.text("#pageView"))), await page.text("#pageView"));

  // ---------- Every width ----------
  const wide = await add("Un titre long pour voir comment la ligne se replie sur un petit écran", [`${"motsansespace".repeat(40)}\n${"ligne\n".repeat(60)}`, "court"], { tags: ["un", "etiquette-de-quarante-caracteres-au-plus"], category: "Travail" });
  await api(`/api/notes/${await add("motsansespace".repeat(11), ["x"])}`, "DELETE");
  for (const [width, height] of [[320, 640], [390, 844], [768, 1024], [1200, 800], [1440, 900], [2560, 1440]]) {
    await page.size(width, height);
    const wrong = [];
    const look = async (what, box) => { const over = await page.js(`(() => { const box = document.querySelector("${box}"), at = box.getBoundingClientRect(); return document.documentElement.scrollWidth > innerWidth || box.scrollWidth > box.clientWidth || at.left < 0 || at.right > innerWidth || at.bottom > innerHeight + 1; })()`); if (over) wrong.push(what); };
    await page.go("trash", '[data-trash-kind="note"]');
    await look("trash", ".app-main");
    await page.go("notes", `.note-row[data-id="${wide}"]`);
    await page.show(wide);
    if (width < 1200) await page.press("#noteDetailsToggle");
    await page.history();
    await sleep(350);
    await look("history", ".note-history");
    await look("lines", ".note-history .dialog-body");
    await page.read(1);
    await look("old text", ".note-history .dialog-body");
    await page.js(`document.querySelector(".note-history [data-restore]").scrollIntoView({ block: "nearest" })`);
    await look("bring back", ".note-history [data-restore]");
    const small = await page.js(`[...document.querySelectorAll(".note-history :is(button, summary)")].filter((box) => box.checkVisibility() && box.getBoundingClientRect().height < ${width < 768 ? 44 : 40}).map((box) => box.outerHTML.slice(0, 80))`);
    if (small.length) wrong.push(small);
    await page.key("Escape");
    if (!await page.closed() || !await until(() => page.focused("#noteHistory"))) wrong.push("focus");
    check(`${width} px: nothing scrolls sideways or is cut, targets are large enough, the focus comes back`, !wrong.length, wrong);
  }
  check("no error in the page", !errors.length, errors);
} catch (error) {
  check("the test ran to its end", false, error.stack);
}
console.log(failed.length ? `\n${failed.length} failed` : "\nall ok");
stop(failed.length ? 1 : 0);
