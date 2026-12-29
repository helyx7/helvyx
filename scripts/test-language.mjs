#!/usr/bin/env node
// The page in English shows no French: every view, settings pane, dialog and a few messages, on a hub whose data is English.
// Prints the French words it finds and where. SHOTS=<folder> keeps a picture of each.
//
//   scripts/test-db.sh start && cargo build -p helvyx-cli && node scripts/test-language.mjs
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
const until = async (test, ms = 8000) => { for (const end = Date.now() + ms; Date.now() < end; await sleep(50)) { const value = await test(); if (value) return value; } return null; };
const tmp = mkdtempSync(join(tmpdir(), "helvyx-language-"));
const [port, emptyPort, cdp] = [await freePort(), await freePort(), await freePort()];
const BASE = `http://127.0.0.1:${port}`;
const DB = `helvyx_language_${process.pid}`;
const psql = (query, db = "postgres") => execFileSync("docker", ["exec", "-i", "helvyx-pg-test", "psql", "-X", "-q", "-v", "ON_ERROR_STOP=1", "-U", "postgres", "-d", db], { input: query });
const hub = (name, at) => {
  const env = { ...process.env, HELVYX_LANG: "en", HELVYX_CONFIG: join(tmp, `${name}.toml`), HELVYX_DATA_DIR: join(tmp, name), HELVYX_DATABASE_URL: `postgres://postgres:test@127.0.0.1:55432/${name}` };
  psql(`CREATE DATABASE ${name}`);
  writeFileSync(env.HELVYX_CONFIG, `[server]\nbind = "127.0.0.1"\nport = ${at}\n`);
  return env;
};
const running = [];
const stop = (code) => {
  for (const child of running) try { process.kill(-child.pid, "SIGKILL"); } catch { /* gone */ }
  setTimeout(() => {
    for (const name of [DB, `${DB}_empty`]) try { psql(`DROP DATABASE IF EXISTS ${name} WITH (FORCE)`); } catch { /* container already stopped */ }
    rmSync(tmp, { recursive: true, force: true, maxRetries: 5 });
    process.exit(code);
  }, 500);
};
process.on("SIGTERM", () => stop(2));
setTimeout(() => { console.log("FAIL timeout"); stop(2); }, 150000).unref();

// A word that only French has, or a letter that English does not use. Names keep theirs.
const FRENCH = /[àâçèêëîïôùûœ«»]|é|(?<![\p{L}'’-])(le|la|les|des|du|une|et|pour|dans|sur|pas|aucune?|jours?|heures?|tâches?|lundi|mardi|mercredi|jeudi|vendredi|samedi|dimanche|demain|hier|semaine|mois|ton|tes|avec|est|au|aux|ce|cette|ajouter|ouvrir|fermer|annuler|terminer|reporter|réglages|corbeille|rapport|sans|nouveau|nouvelle|tout|toutes?|tous|plus tard|agenda du|langue|travail|perso|personnel|administratif|projets|mot)(?![\p{L}'’-])/iu;
const NAMES = /Français|Léa/g;
const failed = [];

try {
  const env = hub(DB, port), first = hub(`${DB}_empty`, emptyPort);
  const cli = (args, input) => execFileSync(BIN, args, { env, input, stdio: ["pipe", "ignore", "inherit"] });
  cli(["user", "add", "ux", "--password-stdin"], "ux-check-password\n");
  mkdirSync(join(tmp, "docs"));
  writeFileSync(join(tmp, "docs/Guide.md"), "# Guide\n\n## Start\n\nSome **text** and [[Reading list]].\n\n- [ ] Print the guide\n");
  writeFileSync(join(tmp, "docs/Courses.md"), `# Courses\n\n- [ ] Hand in the essay 📅 ${new Date(Date.now() + 5 * 86400000).toISOString().slice(0, 10)}\n`);
  writeFileSync(join(tmp, "docs/Budget.csv"), "month,total\nMay,12\n");
  cli(["source", "add-local", "Documents", join(tmp, "docs")]);
  cli(["sync"]);
  psql(`INSERT INTO sources (id, kind, name, config, last_error) VALUES (50, 'ics', 'College', '{}', NULL);
    INSERT INTO items (id, source_id, external_id, kind, title, author, summary) VALUES (500, 50, 'm1', 'mail', 'Hand in the report', 'teacher@college.example', 'Please send it by Friday.'), (502, 50, 'a1', 'announcement', 'Room change', NULL, 'Now in B204.');
    INSERT INTO items (id, source_id, external_id, kind, title) VALUES (501, 50, 'e1', 'event', 'Networks');
    INSERT INTO tasks (id, item_id, title, due_at, origin) VALUES (900, 500, 'Hand in the report', now() + interval '1 day', 'source');
    INSERT INTO tasks (title, due_at, origin, category, priority) VALUES ('Call the bank', now() - interval '1 day', 'manual', 'Admin', 2), ('Read chapter 4', now() + interval '3 hours', 'manual', 'Studies', 1), ('Water the plants', now() + interval '6 days', 'manual', NULL, 0), ('Someday', NULL, 'manual', NULL, 0);
    INSERT INTO tasks (title, status, done_at, due_at, origin) SELECT 'Done ' || n, 'done', now() - n * interval '1 day', now() - n * interval '1 day', 'manual' FROM generate_series(0, 8) AS n;
    INSERT INTO events (item_id, uid, title, start_at, end_at, location, category) VALUES (501, 'e1', 'Networks', now() + interval '2 hours', now() + interval '4 hours', 'Room B204', 'Studies');
    INSERT INTO events (uid, title, start_at, end_at, manual) VALUES ('m2', 'Dentist', now() + interval '1 day', now() + interval '25 hours', true), ('m3', 'Lunch', now() - interval '3 days', now() - interval '71 hours', true);
    INSERT INTO notes (title, body_md, category) VALUES ('Reading list', '# Books' || chr(10) || chr(10) || 'See [[Guide]].', 'Studies');`, DB);
  const start = (bin, args, options) => { const child = spawn(bin, args, { stdio: "ignore", detached: true, ...options }); running.push(child); };
  start(BIN, ["serve", "--port", String(port)], { env });
  start(BIN, ["serve", "--port", String(emptyPort)], { env: first });
  start(process.env.CHROMIUM || "chromium", ["--headless=new", `--remote-debugging-port=${cdp}`, "--no-first-run", "--disable-gpu", "--hide-scrollbars", `--user-data-dir=${join(tmp, "chrome")}`, "about:blank"]);
  for (const url of [`${BASE}/healthz`, `http://127.0.0.1:${emptyPort}/healthz`, `http://127.0.0.1:${cdp}/json/version`]) {
    if (!await until(() => fetch(url).then((r) => r.ok, () => false), 20000)) throw new Error(`${url} did not start`);
  }
  const tab = await (await fetch(`http://127.0.0.1:${cdp}/json/new?${encodeURIComponent(BASE)}`, { method: "PUT" })).json();
  const socket = new WebSocket(tab.webSocketDebuggerUrl);
  await new Promise((done) => { socket.onopen = done; });
  const waiting = new Map();
  let last = 0;
  socket.onmessage = (message) => { const data = JSON.parse(message.data); waiting.get(data.id)?.(data); waiting.delete(data.id); };
  const send = (method, params = {}) => new Promise((done, fail) => {
    const limit = setTimeout(() => fail(new Error(`no answer to ${method} in 20 s`)), 20000);
    waiting.set(++last, (data) => { clearTimeout(limit); done(data.result); });
    socket.send(JSON.stringify({ id: last, method, params }));
  });
  const js = async (expression) => {
    const answer = await send("Runtime.evaluate", { expression, awaitPromise: true, returnByValue: true });
    if (answer?.exceptionDetails) throw new Error(`${answer.exceptionDetails.exception?.description}\n  in ${expression.slice(0, 160)}`);
    return answer?.result?.value;
  };
  await send("Emulation.setDeviceMetricsOverride", { width: 1280, height: 900, deviceScaleFactor: 1, mobile: false });
  const go = async (url, ready = "document.querySelector('#pageView h1, #pageView .td, #pageView .stats-page, #pageView main, #pageView section') && !document.querySelector('#pageView .skeleton')") => {
    await send("Page.navigate", { url });
    if (!await until(() => js(`document.readyState === "complete" && Boolean(${ready})`).catch(() => false))) throw new Error(`${url} did not open`);
    await sleep(400);
  };
  // What a reader meets: the text on the page, and the texts given to a screen reader or shown on hover.
  const texts = () => js(`(() => {
    const out = document.body.innerText.split("\\n");
    for (const node of document.querySelectorAll("body *")) {
      if (!node.checkVisibility()) continue;
      for (const name of ["aria-label", "title", "placeholder", "aria-roledescription", "aria-valuetext", "alt"]) if (node.hasAttribute(name)) out.push(node.getAttribute(name));
      if (node.matches("option, datalist *")) out.push(node.textContent || node.value);
    }
    return [document.title, ...out].map((text) => text.trim()).filter(Boolean);
  })()`);
  let seen = 0;
  const look = async (name) => {
    const all = [...new Set(await texts())], french = all.filter((text) => FRENCH.test(text.replace(NAMES, "")));
    seen += all.length;
    if (process.env.SHOTS) writeFileSync(join(process.env.SHOTS, `en-${name}.png`), Buffer.from((await send("Page.captureScreenshot")).data, "base64"));
    console.log(`${french.length ? "FAIL" : "ok  "} ${name}${french.length ? `: ${JSON.stringify(french.slice(0, 12))}` : ""}`);
    if (french.length) failed.push(name);
  };

  // ---------- Before the account, before the session ----------
  await go(`http://127.0.0.1:${emptyPort}/setup`, 'document.querySelector("#setup")');
  await js(`document.querySelector("#setup").requestSubmit()`);
  await look("setup");
  await go(BASE, 'document.querySelector("#loginForm")');
  await js(`(() => { const form = document.querySelector("#loginForm"); form.username.value = "ux"; form.password.value = "wrong"; form.requestSubmit(); })()`);
  await until(() => js(`document.querySelector("#loginError").textContent`));
  await look("sign-in");
  if (!await js(`document.querySelector("#loginError").textContent.includes("Wrong username or password")`)) { console.log("FAIL sign-in: the wrong password is not named"); failed.push("wrong password"); }
  await js(`fetch("/api/login", { method: "POST", headers: { "Content-Type": "application/json" }, body: JSON.stringify({ username: "ux", password: "ux-check-password" }) }).then((r) => r.status)`);

  // ---------- Views ----------
  for (const view of ["today", "tasks", "calendar", "inbox", "notes", "documents", "stats", "trash", "settings"]) { await go(`${BASE}/?view=${view}`); await look(view); }
  for (const pane of ["general", "notifications", "sync", "agenda", "appearance", "account", "status", "about"]) { await js(`HelvyxUI.showSettingsSection("${pane}")`); await sleep(300); await look(`settings-${pane}`); }

  // ---------- Dialogs, modes and messages: [name, view, script, what it opens] ----------
  const press = (key) => `document.dispatchEvent(new KeyboardEvent("keydown", { key: "${key}", bubbles: true }))`;
  const DIALOG = "dialog[open]";
  for (const [name, view, script, opens] of [
    ["tasks-board", "tasks", `HelvyxUI.setTaskMode("board")`],
    ["calendar-list", "calendar", `HelvyxUI.setAgendaMode("list")`],
    ["calendar-month", "calendar", `HelvyxUI.setAgendaMode("month")`],
    ["task", "today", "HelvyxUI.openTaskDetail(900)", DIALOG],
    ["new-task", "today", "HelvyxUI.openTaskComposer()", DIALOG],
    ["new-event", "calendar", "HelvyxUI.openEventDialog(null)", DIALOG],
    ["search", "today", "HelvyxUI.openPalette()", DIALOG],
    ["search-results", "today", `HelvyxUI.openPalette(); const i = document.querySelector("#palette input"); i.value = "report"; i.dispatchEvent(new Event("input", { bubbles: true }))`, DIALOG],
    ["item", "today", "HelvyxUI.openItem(500)", DIALOG],
    ["inbox-plan", "inbox", `document.querySelector("#inboxAll")?.click(); document.querySelector('[data-act="plan"]').click()`, DIALOG],
    ["shutdown", "today", "HelvyxUI.openShutdown()", DIALOG],
    ["shortcuts", "today", press("?"), DIALOG],
    ["remove-source", "settings", `HelvyxUI.showSettingsSection("sync"); setTimeout(() => HelvyxUI.removeSource(50), 200)`, DIALOG],
    ["note", "notes", `document.querySelector("#noteList .note-row").click()`],
    ["document", "documents", `document.querySelector("#noteList .note-row").click()`],
    ["undo-bar", "tasks", `document.querySelector("button.task-mark:not(.is-checked)").click()`, "#helvyxToast button"],
  ]) {
    await js(`localStorage.removeItem("helvyx-task-mode"); localStorage.removeItem("helvyx-agenda-mode")`);
    await go(`${BASE}/?view=${view}`);
    await js(`(() => { ${script}; })()`);
    if (opens && !await until(() => js(`Boolean(document.querySelector("${opens}"))`))) throw new Error(`${name}: ${opens} did not open`);
    await sleep(500);
    await look(name);
    if (name === "undo-bar" && !await js(`document.querySelector("#helvyxToast").textContent.includes("Undo")`)) { console.log("FAIL undo-bar: no « Undo »"); failed.push("undo"); }
  }
  // The example that the field shows does what it says.
  await go(`${BASE}/?view=today`);
  await js(`(() => { const line = document.querySelector("#quickLineText"); line.value = "read chapter 5 tomorrow 14:00 !2 #reading"; line.form.requestSubmit(); })()`);
  await until(() => js(`document.querySelector("dialog[open]")`));
  await sleep(500);
  await look("quick-add");
  await js(`document.querySelector('dialog[open] button[type="submit"]').click()`);
  const made = await until(() => js(`fetch("/api/tasks").then((r) => r.json()).then((all) => (all.tasks ?? all).find((task) => task.title.toLowerCase() === "read chapter 5"))`));
  const due = made && new Date(made.due_at), tomorrow = new Date();
  tomorrow.setDate(tomorrow.getDate() + 1);
  const added = due && due.toDateString() === tomorrow.toDateString() && due.getHours() === 14 && Number(made.priority) === 2 && JSON.stringify(made.tags).includes("reading");
  console.log(`${added ? "ok  " : "FAIL"} quick add in English${added ? "" : `: ${JSON.stringify(made)}`}`);
  if (!added) failed.push("quick add");
  const said = await until(() => js(`document.querySelector("#helvyxToast")?.textContent.match(/Task added.*/)?.[0]`));
  if (!/^Task added: /.test(said)) { console.log(`FAIL task message: ${said}`); failed.push("task message"); }
  // A note stored without a title, in the list, and the title of an event read in English.
  await js(`fetch("/api/notes", { method: "POST", headers: { "Content-Type": "application/json" }, body: JSON.stringify({ title: "", body_md: "Empty title" }) }).then((r) => r.status)`);
  await go(`${BASE}/?view=notes`);
  await look("untitled-note");
  if (!await js(`document.querySelector("#noteList").innerText.includes("Untitled")`)) { console.log("FAIL untitled note"); failed.push("untitled"); }
  await go(`${BASE}/?view=calendar`);
  await js(`HelvyxUI.openEventDialog(null)`);
  await until(() => js(`document.querySelector("#eventDialog[open]")`));
  await js(`(() => { const title = document.querySelector("#eventDialogTitle"); title.value = "Lunch with Sam tomorrow 12:30 to 13:30"; title.dispatchEvent(new Event("input", { bubbles: true })); })()`);
  await sleep(300);
  await look("event-title");
  await js(`document.querySelector("#eventDialog form").requestSubmit()`);
  const lunch = await until(() => js(`fetch("/api/events").then((r) => r.json()).then((all) => all.find((event) => event.title.startsWith("Lunch with")))`));
  const [from, to] = [new Date(lunch?.start_at), new Date(lunch?.end_at)];
  if (lunch?.title !== "Lunch with Sam" || from.toDateString() !== tomorrow.toDateString() || `${from.getHours()}:${from.getMinutes()} ${to.getHours()}:${to.getMinutes()}` !== "12:30 13:30") { console.log(`FAIL event in English: ${JSON.stringify(lunch)}`); failed.push("event"); }
  // A task read from a note of a folder: its category is in English too.
  const essay = await js(`fetch("/api/tasks").then((r) => r.json()).then((all) => (all.tasks ?? all).find((task) => task.title === "Hand in the essay"))`);
  if (essay?.category !== "School") { console.log(`FAIL task of a note: ${JSON.stringify(essay)}`); failed.push("task of a note"); }
  await go(`${BASE}/?view=tasks`);
  await js(`HelvyxUI.openTaskDetail(${essay?.id})`);
  await until(() => js(`document.querySelector("dialog[open]")`));
  await sleep(500);
  await look("task-of-a-note");
  // The same note changed here and elsewhere: the copy that keeps both is named in the language of the page.
  for (const [lang, title] of [["fr", "Plan fr (ma version)"], ["en", "Plan en (my version)"]]) {
    const save = (method, path, body) => js(`fetch("/api/notes${path}", { method: "${method}", headers: { "Content-Type": "application/json" }, body: ${JSON.stringify(JSON.stringify(body))} }).then((r) => r.json())`);
    await js(`localStorage.setItem("helvyx-lang", "${lang}")`);
    const { id } = await save("POST", "", { title: `Plan ${lang}`, body_md: "Start" });
    await go(`${BASE}/?view=notes`);
    const row = `document.querySelector('.note-row[data-id="${id}"][data-type="note"]')`;
    await until(() => js(`Boolean(${row})`));
    await js(`${row}.click()`);
    await until(() => js(`document.querySelector(".note-editor")?.dataset.id === "${id}"`));
    await js(`(() => { document.getElementById("noteTabWrite").click(); document.getElementById("noteBody").focus(); })()`);
    await save("PATCH", `/${id}`, { body_md: "Changed on the phone" });
    await send("Input.insertText", { text: " typed here" });
    await until(() => js(`Boolean(document.querySelector("#noteConflict [data-keep-both]"))`));
    if (lang === "en") await look("note-conflict");
    await js(`document.querySelector("#noteConflict [data-keep-both]").click()`);
    const copy = await until(() => js(`fetch("/api/notes").then((r) => r.json()).then((all) => (all.notes ?? all).find((note) => note.title === "${title}")?.title)`));
    if (copy !== title) { console.log(`FAIL conflict copy: no « ${title} »`); failed.push(`conflict copy ${lang}`); }
  }
  await go(`${BASE}/?view=notes`);
  // Every service and every way to connect it.
  await go(`${BASE}/?view=settings`);
  await js("HelvyxUI.openInstallerWizard()");
  await until(() => js(`document.querySelector(".provider-card")`));
  const tabs = await js(`document.querySelectorAll("dialog[open] [data-tab]").length`);
  for (let at = 0; at < tabs; at += 1) {
    await js(`document.querySelectorAll("dialog[open] [data-tab]")[${at}].click()`);
    for (let card = 0; card < await js(`document.querySelectorAll(".provider-card").length`); card += 1) {
      await js(`document.querySelectorAll(".provider-card")[${card}].click()`);
      for (let way = 0; way < Math.max(1, await js(`document.querySelectorAll(".method-pill").length`)); way += 1) {
        await js(`document.querySelectorAll(".method-pill")[${way}]?.click()`);
        await look(`installer-${at}-${card}-${way}`);
      }
    }
  }
  if (await js(`document.documentElement.lang`) !== "en") failed.push("html lang");
  if (seen < 1000) failed.push(`only ${seen} texts read`);
  console.log(`test-language: ${seen} texts read, ${failed.length} places with French`);
} catch (error) {
  console.log(`FAIL the test ran to its end: ${error.message}`);
  failed.push("end");
}
stop(failed.length ? 1 : 0);
