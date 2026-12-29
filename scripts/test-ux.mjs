#!/usr/bin/env node
// Headless check of the web UI (issue #94): no horizontal scroll on every page at phone, tablet and
// desktop widths, phone « Retour » + history.back() closes what is open, no sideways swipe, origin chip,
// page history with the mouse Back / Forward buttons.
//
//   scripts/test-db.sh start && cargo build -p helvyx-cli && node scripts/test-ux.mjs [screenshot-dir]
//
// Starts a throwaway server (temp data, free ports unless PORT / CDP_PORT are set; UX_ONLY=base|history|phone|theme|look|shell|sources|month|day|agenda-cards|agenda-look|event-form|create-panel|actions;
// UX_WIDTHS=320,390 and, for look, UX_PAGES=today,login and UX_THEMES=noir (agenda-look takes the widths and themes too) run a part alone; UX_SKIN=acid the other style; HELVYX_BIN picks another binary) with sample data, drives Chromium over the
// DevTools protocol (no npm package), writes one PNG per page and width plus results.json.
// Needs `chromium` (or CHROMIUM=/path) and the test database container (its own database in it). Exit code 1 when a check fails.
import { spawn, execFileSync } from "node:child_process";
import { mkdirSync, mkdtempSync, writeFileSync, rmSync, readFileSync } from "node:fs";
import { createServer as httpServer } from "node:http";
import { createServer } from "node:net";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";

const ROOT = resolve(import.meta.dirname, "..");
const BIN = process.env.HELVYX_BIN || join(ROOT, "target/debug/helvyx");
const OUT = resolve(process.argv[2] || join(tmpdir(), "helvyx-ux-shots"));
// A free port unless given, so two checkouts can run side by side.
const freePort = () => new Promise((done) => { const probe = createServer().listen(0, "127.0.0.1", () => { const { port } = probe.address(); probe.close(() => done(port)); }); });
const PORT = Number(process.env.PORT) || await freePort();
const CDP_PORT = Number(process.env.CDP_PORT) || await freePort();
const BASE = `http://127.0.0.1:${PORT}`;
const PARTS = ["base", "history", "phone", "theme", "look", "shell", "sources", "month", "day", "agenda-cards", "agenda-look", "event-form", "create-panel", "actions"];
if (process.env.UX_ONLY && !PARTS.includes(process.env.UX_ONLY)) { // it would run nothing, and pass
  console.error(`UX_ONLY=${process.env.UX_ONLY} is not a part. Parts: ${PARTS.join(", ")}`);
  process.exit(1);
}
const WIDTHS = [[320, 640], [360, 780], [390, 844], [768, 1024], [1024, 768], [1280, 800], [1440, 900], [1920, 1080], [2560, 1440], [3840, 2160]];
const VIEWS = ["today", "tasks", "calendar", "inbox", "documents", "notes", "stats", "trash", "settings"];
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

// ---------- throwaway server with sample data ----------
const tmp = mkdtempSync(join(tmpdir(), "helvyx-ux-"));
const DB = `helvyx_ux_${process.pid}`;
// HELVYX_TEST_DATABASE_SERVER (as for cargo test) picks another PostgreSQL, reached with a local psql.
const PG = process.env.HELVYX_TEST_DATABASE_SERVER;
const psql = (db, query) => (PG
  ? execFileSync("psql", ["-X", "-q", "-v", "ON_ERROR_STOP=1", `${PG}/${db}`], { input: query })
  : execFileSync("docker", ["exec", "-i", "helvyx-pg-test", "psql", "-X", "-q", "-v", "ON_ERROR_STOP=1", "-U", "postgres", "-d", db], { input: query }));
psql("postgres", `CREATE DATABASE ${DB}`);
let refused = /\b401\b/; // answers a part asks for on purpose are not page errors
const env = { ...process.env, HELVYX_CONFIG: join(tmp, "config.toml"), HELVYX_DATA_DIR: join(tmp, "data"),
  HELVYX_LANG: "fr", HELVYX_DATABASE_URL: `${PG || "postgres://postgres:test@127.0.0.1:55432"}/${DB}` };
mkdirSync(join(tmp, "notes"), { recursive: true });
mkdirSync(OUT, { recursive: true });
writeFileSync(env.HELVYX_CONFIG, `[server]\nbind = "127.0.0.1"\nport = ${PORT}\n[sources]\nallow_private_ics = true\n`);
writeFileSync(join(tmp, "notes", "plan-stage.md"), "# Plan de stage\n\nUne note de test avec du **texte**.\n\n```\nune_ligne_de_code_tres_longue_qui_pourrait_deborder_horizontalement_sur_un_telephone_etroit = 1\n```\n");
const cli = (args, input) => execFileSync(BIN, args, { env, input, stdio: ["pipe", "pipe", "pipe"] });
cli(["user", "add", "ux", "--password-stdin"], "ux-check-password\n");
cli(["source", "add-local", "Obsidian", join(tmp, "notes")]);
cli(["sync"]);
const sql = (query) => psql(DB, query);
sql(`INSERT INTO sources (id, kind, name, config) VALUES (50, 'ics', 'Mail école', '{}');
  INSERT INTO items (id, source_id, external_id, kind, title, author, url, summary) VALUES (500, 50, 'm1', 'mail', 'Rendu du rapport de stage', 'prof.martin@ecole.example', 'https://example.org/mail/1', 'Bonjour, merci de rendre le rapport vendredi avant midi.');
  INSERT INTO tasks (id, item_id, title, due_at, origin) VALUES (900, 500, 'Rendre le rapport de stage', now() + interval '1 day', 'source');
  INSERT INTO tasks (title, due_at, origin, category) VALUES ('Appeler la banque', now() - interval '1 day', 'manual', 'Admin');
  INSERT INTO tasks (title, due_at, origin, category, priority) VALUES ('Réviser le chapitre 4 de mathématiques avec un titre volontairement très long pour tester la coupure', now() + interval '3 hours', 'manual', 'Études', 2);
  INSERT INTO items (id, source_id, external_id, kind, title) VALUES (501, 50, 'e1', 'event', 'Cours réseau');
  INSERT INTO events (item_id, uid, title, start_at, end_at, location, category) VALUES (501, 'e1', 'Cours réseau', date_trunc('hour', now()) + interval '2 hours', date_trunc('hour', now()) + interval '4 hours', 'Salle B204', 'Études');
  INSERT INTO events (uid, title, start_at, manual) VALUES ('m2', 'Dentiste', date_trunc('hour', now()) + interval '1 day', true);`);
const MAIL_TASK = 900;
const server = spawn(BIN, ["serve", "--port", String(PORT)], { env, stdio: "ignore", detached: true });
const chrome = spawn(process.env.CHROMIUM || "chromium", ["--headless=new", `--remote-debugging-port=${CDP_PORT}`, "--no-first-run",
  "--hide-scrollbars", "--disable-renderer-backgrounding", "--disable-background-timer-throttling",
  "--disable-backgrounding-occluded-windows", "--disable-gpu", `--user-data-dir=${join(tmp, "chrome")}`, "about:blank"], { stdio: "ignore", detached: true });
// `chromium` is often a wrapper script: kill the whole process group, or the browser outlives the check.
const killGroup = (child) => { try { process.kill(-child.pid, "SIGTERM"); } catch { /* already gone */ } };
const stop = () => { killGroup(chrome); killGroup(server); if (firstRun) killGroup(firstRun.child); rmSync(tmp, { recursive: true, force: true, maxRetries: 10, retryDelay: 100 });
  for (const name of [DB, `${DB}_first`]) try { psql("postgres", `DROP DATABASE IF EXISTS ${name} WITH (FORCE)`); } catch { /* container already stopped */ } };
process.on("SIGINT", () => { stop(); process.exit(130); });
process.on("SIGTERM", () => { stop(); process.exit(143); });

// The first-run page only exists while there is no account.
let firstRun;
const emptyServer = async () => {
  if (firstRun) return firstRun.url;
  const port = await freePort();
  const dir = join(tmp, "first-run");
  mkdirSync(dir);
  psql("postgres", `CREATE DATABASE ${DB}_first`);
  writeFileSync(join(dir, "config.toml"), `[server]\nbind = "127.0.0.1"\nport = ${port}\n`);
  const child = spawn(BIN, ["serve", "--port", String(port)], { env: { ...env, HELVYX_CONFIG: join(dir, "config.toml"), HELVYX_DATA_DIR: join(dir, "data"),
    HELVYX_DATABASE_URL: `${env.HELVYX_DATABASE_URL}_first` }, stdio: "ignore", detached: true });
  firstRun = { child, url: `http://127.0.0.1:${port}` };
  for (let i = 0; i < 50; i++) { await sleep(200); if (await fetch(`${firstRun.url}/healthz`).then(() => true, () => false)) break; }
  return firstRun.url;
};

// ---------- DevTools protocol ----------
let target;
for (let i = 0; i < 100 && !target; i++) {
  await sleep(200);
  try {
    await fetch(`${BASE}/healthz`);
    target = (await (await fetch(`http://127.0.0.1:${CDP_PORT}/json/list`)).json()).find((t) => t.type === "page");
  } catch { /* not up yet */ }
}
if (!target) { stop(); throw new Error("Chromium or the server did not start"); }
const ws = new WebSocket(target.webSocketDebuggerUrl);
await new Promise((r) => ws.addEventListener("open", r));
await sleep(1000); // a tab answers late right after start
let seq = 0;
const posts = [];
const external = new Set();
const errors = new Set();
const waiting = new Map();
ws.addEventListener("message", (m) => {
  const d = JSON.parse(m.data);
  if (process.env.UX_DEBUG) console.log("cdp", String(m.data).slice(0, 160));
  if (d.id && waiting.has(d.id)) { waiting.get(d.id)(d); waiting.delete(d.id); }
  const p = d.params;
  if (d.method === "Network.requestWillBeSent") {
    const { url, method } = p.request;
    if (method === "POST") posts.push(new URL(url).pathname);
    if (!/^(data|blob|about|chrome):/.test(url) && new URL(url).hostname !== "127.0.0.1") external.add(url);
  }
  if (d.method === "Runtime.exceptionThrown") errors.add(p.exceptionDetails.exception?.description?.split("\n")[0] || p.exceptionDetails.text);
  if (d.method === "Runtime.consoleAPICalled" && p.type === "error") errors.add(p.args.map((a) => a.value ?? a.description).join(" "));
  // The login screen asks who is there: that 401 is the answer, not a fault.
  if (d.method === "Log.entryAdded" && p.entry.level === "error" && !(p.entry.source === "network" && refused.test(p.entry.text))) errors.add(`${p.entry.text} ${p.entry.url || ""}`);
});
const send = (method, params = {}) => new Promise((resolve, reject) => {
  const id = ++seq;
  const timer = setTimeout(() => { waiting.delete(id); reject(new Error(`${method}: timeout`)); }, 60000); // generous: a busy machine renders slowly
  waiting.set(id, (d) => { clearTimeout(timer); d.error ? reject(new Error(`${method}: ${d.error.message}`)) : resolve(d.result); });
  ws.send(JSON.stringify({ id, method, params }));
});
const evaluate = async (expression) => {
  const r = await send("Runtime.evaluate", { expression, awaitPromise: true, returnByValue: true });
  if (r.exceptionDetails) throw new Error(r.exceptionDetails.exception?.description || r.exceptionDetails.text);
  return r.result.value;
};
// Wait until `expression` is true (10 s at most): a busy machine renders late.
// Fails with its expression when it never becomes true: a wait that gives up in silence hides a fault and costs 10 s.
const until = async (expression) => {
  let cause = "";
  for (let i = 0; i < 50; i++) { try { if (await evaluate(`Boolean(${expression})`)) return; cause = ""; } catch (error) { cause = ` (${error.message || error})`; } await sleep(200); }
  throw new Error(`never true in 10 s: ${expression}${cause}`);
};
const loaded = '!document.querySelector("#pageView .skeleton, #pageView [aria-busy=\\"true\\"]") && document.querySelector("#pageView h1, #loginForm")';
const go = async (url) => { await send("Page.navigate", { url }); await sleep(400); await until(loaded); await sleep(300); };
const shot = async (name) => {
  const { data } = await send("Page.captureScreenshot", { format: "png" });
  writeFileSync(join(OUT, `${name}.png`), Buffer.from(data, "base64"));
};
const size = (width, height) => send("Emulation.setDeviceMetricsOverride", { width, height, deviceScaleFactor: 1, mobile: width < 768 });
// Page wider than the viewport, a visible element past the right edge (outside a horizontal scroller),
// or an open dialog wider than itself.
const overflow = () => evaluate(`(() => {
  const w = document.documentElement.clientWidth;
  const clipped = (el) => { for (let p = el.parentElement; p && p !== document.body; p = p.parentElement) if (/auto|scroll|hidden|clip/.test(getComputedStyle(p).overflowX)) return true; return false; };
  const offenders = [];
  for (const el of document.querySelectorAll("body *")) {
    const r = el.getBoundingClientRect();
    if (!r.width || !r.height || getComputedStyle(el).visibility === "hidden" || el.closest(".visually-hidden, .skip-link")) continue;
    if (r.right > w + 1 && !clipped(el)) offenders.push((el.id ? "#" + el.id : el.tagName.toLowerCase()) + (el.classList.length ? "." + [...el.classList].join(".") : "") + " right=" + Math.round(r.right));
  }
  const dialogs = [...document.querySelectorAll("dialog[open], dialog[open] :is(.dialog-panel, .dialog-body, .sheet-panel, .sheet-body, .task-form)")].filter((d) => d.scrollWidth > d.clientWidth + 1 || d.getBoundingClientRect().right > w + 1).map((d) => d.tagName.toLowerCase() + "." + d.className + " sw=" + d.scrollWidth + " cw=" + d.clientWidth);
  const scrollWidth = document.documentElement.scrollWidth;
  return { scrollWidth, width: w, ok: scrollWidth <= innerWidth && !offenders.length && !dialogs.length, offenders: offenders.slice(0, 6), dialogs };
})()`);

const results = [];
const failures = [];
const record = (label, value) => {
  results.push({ label, ...value });
  if (value.ok === false) failures.push(label);
  writeFileSync(join(OUT, "results.json"), JSON.stringify(results, null, 2));
};
const step = async (label, run) => {
  try { await run(); } catch (error) { record(label, { ok: false, error: String(error.message || error) }); }
};
const page = async (label) => { record(label, await overflow()); await shot(label); };

try {
  await send("Page.bringToFront");
  for (const domain of ["Network", "Runtime", "Log"]) await send(`${domain}.enable`);
  // Sizes are measured in Retro-futurism, the default; UX_SKIN=acid runs a part in the other style (the look of each: test-styles.mjs).
  await send("Page.enable");
  await send("Page.addScriptToEvaluateOnNewDocument", { source: `if (!localStorage.getItem("helvyx-skin")) localStorage.setItem("helvyx-skin", "${process.env.UX_SKIN || "retro"}");` });
  await size(1280, 800);
  await go(`${BASE}/`);
  await evaluate(`localStorage.setItem("helvyx-lang", "fr"); fetch("/api/login", { method: "POST", headers: { "Content-Type": "application/json" }, body: JSON.stringify({ username: "ux", password: "ux-check-password" }) }).then((r) => r.status)`);
  const only = process.env.UX_ONLY; // one of PARTS; nothing set runs everything
  const picked = (name, all) => (process.env[name] ? process.env[name].split(",") : all);
  for (const [w, h] of only && only !== "base" ? [] : WIDTHS.filter(([w]) => picked("UX_WIDTHS", [String(w)]).includes(String(w)))) {
    await step(`${w}-resize`, () => size(w, h));
    for (const view of VIEWS) await step(`${w}-${view}`, async () => { await go(`${BASE}/?view=${view}`); await page(`${w}-${view}`); });
    await step(`${w}-document`, async () => {
      await go(`${BASE}/?view=documents`);
      await until('document.querySelector("#noteList .note-row")');
      await evaluate(`document.querySelector("#noteList .note-row")?.click()`);
      await until('document.querySelector(".knowledge-doc .doc-viewer-body:not(:has(.doc-preview-loading))")');
      await page(`${w}-document`);
    });
    await step(`${w}-task-editor`, async () => {
      await go(`${BASE}/?view=today`);
      await evaluate(`HelvyxUI.openTaskDetail(${MAIL_TASK})`);
      await until('document.querySelector("dialog[open]")');
      await sleep(400);
      await page(`${w}-task-editor`);
    });
    await step(`${w}-event-editor`, async () => {
      await go(`${BASE}/?view=calendar`);
      await evaluate(`HelvyxUI.openEventDialog(null)`);
      await until('document.querySelector("dialog[open]")');
      await sleep(400);
      await page(`${w}-event-editor`);
    });
  }

  if (!only || only === "phone") {
  // Phone (390 px): Retour visible, history.back() (= Android back) closes, origin panel, no sideways swipe.
  await step("390-resize", () => size(390, 844));
  await step("390-back-document", async () => {
    await go(`${BASE}/?view=documents`);
    await until('document.querySelector("#noteList .note-row")');
    await evaluate(`document.querySelector("#noteList .note-row")?.click()`);
    await until('document.querySelector(".knowledge-doc")');
    const opened = await evaluate(`Boolean(document.querySelector(".notes-layout.has-active .note-back")?.offsetParent)`);
    await shot("390-back-document");
    await evaluate(`history.back()`);
    await sleep(900);
    const closed = await evaluate(`!document.querySelector(".notes-layout")?.classList.contains("has-active")`);
    record("390-back-document", { ok: opened && closed, backVisible: opened, closedByHistoryBack: closed });
  });
  await step("390-back-editor", async () => {
    await go(`${BASE}/?view=today`);
    await evaluate(`HelvyxUI.openTaskDetail(${MAIL_TASK})`);
    await until('document.querySelector("dialog[open]")');
    await sleep(400);
    const visible = await evaluate(`Boolean(document.querySelector("dialog[open] .phone-back")?.offsetParent)`);
    await shot("390-back-editor");
    await evaluate(`history.back()`);
    await sleep(900);
    const closed = await evaluate(`!document.querySelector("dialog[open]")`);
    record("390-back-editor", { ok: visible && closed, backVisible: visible, closedByHistoryBack: closed });
  });
  await step("390-shared-editor", async () => {
    await evaluate(`HelvyxUI.openTaskDetail(${MAIL_TASK})`);
    await until('document.querySelector("dialog[open]")');
    await sleep(400);
    const task = await evaluate(`document.querySelector("dialog[open]")?.className + " " + document.querySelector("dialog[open]")?.dataset.kind`);
    await evaluate(`document.querySelector("dialog[open]")?.close()`);
    await sleep(600);
    await evaluate(`HelvyxUI.openEventDialog(null)`);
    await until('document.querySelector("dialog[open]")');
    await sleep(400);
    const event = await evaluate(`document.querySelector("dialog[open]")?.className + " " + document.querySelector("dialog[open]")?.dataset.kind`);
    await evaluate(`document.querySelector("dialog[open]")?.close()`);
    await sleep(600);
    record("390-shared-editor", { ok: task === "sheet editor-sheet task" && event === "sheet editor-sheet event", task, event });
  });
  await step("390-origin", async () => {
    await go(`${BASE}/?view=tasks`);
    const chip = await evaluate(`document.querySelector('[data-origin="task:${MAIL_TASK}"]')?.textContent`);
    await evaluate(`document.querySelector('[data-origin="task:${MAIL_TASK}"]')?.click()`);
    await until('document.querySelector("dialog.origin-dialog[open]")');
    await sleep(300);
    const text = await evaluate(`document.querySelector("dialog.origin-dialog[open]")?.innerText.replace(/\\s+/g, " ") || ""`);
    const href = await evaluate(`document.querySelector("dialog.origin-dialog[open] a[href]")?.getAttribute("href")`);
    await shot("390-origin");
    await evaluate(`history.back()`);
    await sleep(800);
    const closed = await evaluate(`!document.querySelector("dialog[open]")`);
    const ok = chip === "Mail" && text.includes("Rendu du rapport de stage") && text.includes("prof.martin@ecole.example") && href === "https://example.org/mail/1" && closed;
    record("390-origin", { ok, chip, href, panel: text.slice(0, 240), closedByHistoryBack: closed });
  });
  await step("390-no-side-swipe", async () => {
    await go(`${BASE}/?view=calendar`);
    const state = `(document.querySelector("#pageView .agenda")?.innerText || "").slice(0, 200)`;
    const before = await evaluate(state);
    await send("Emulation.setTouchEmulationEnabled", { enabled: true, maxTouchPoints: 1 });
    await send("Input.dispatchTouchEvent", { type: "touchStart", touchPoints: [{ x: 340, y: 520 }] });
    for (let x = 300; x >= 40; x -= 40) await send("Input.dispatchTouchEvent", { type: "touchMove", touchPoints: [{ x, y: 522 }] });
    await send("Input.dispatchTouchEvent", { type: "touchEnd", touchPoints: [] });
    await sleep(1000);
    record("390-no-side-swipe", { ok: before === (await evaluate(state)) });
  });
  }
  // A page that is left closes its live stream. Six left open used up the browser's connections: the seventh page took a minute.
  if (!only || only === "history") {
    await step("many-pages", async () => {
      const took = [];
      for (const view of ["today", "tasks", "calendar", "inbox", "today", "tasks", "calendar", "inbox", "today"]) { const from = Date.now(); await send("Page.navigate", { url: `${BASE}/?view=${view}` }); await sleep(400); for (let i = 0; i < 350 && !await evaluate(`Boolean(${loaded})`).catch(() => false); i++) await sleep(200); took.push(Date.now() - from); }
      record("many-pages", { ok: Math.max(...took) < 5000, took });
    });
  }
  if (!only || ["history", "phone", "theme"].includes(only)) {
  // Theme set by the page itself before first paint: the one kept, else (nothing kept, auto, an unknown word) the one of the system.
  await step("theme", async () => {
    const seen = [];
    for (const [saved, system] of [[null, "light"], ["light", "dark"], ["blanc", "dark"], ["dark", "light"], ["auto", "light"], ["auto", "dark"], ["rouge", "light"]]) {
      await send("Emulation.setEmulatedMedia", { features: [{ name: "prefers-color-scheme", value: system }] });
      await evaluate(saved === null ? `localStorage.removeItem("helvyx-theme")` : `localStorage.setItem("helvyx-theme", "${saved}")`);
      await go(`${BASE}/`);
      seen.push(await evaluate(`document.documentElement.dataset.theme + document.querySelector('meta[name="theme-color"]').content.replace(/^#fff$/, "#ffffff")`));
    }
    await evaluate(`localStorage.removeItem("helvyx-theme")`);
    await send("Emulation.setEmulatedMedia", { features: [] });
    const expected = ["blanc#c4122d", "blanc#c4122d", "blanc#c4122d", "noir#5e0a17", "blanc#c4122d", "noir#5e0a17", "blanc#c4122d"];
    record("theme", { ok: seen.join() === expected.join(), seen, expected });
  });

  // Page history: the real mouse Back / Forward buttons, one visible step per press.
  const mouse = async (button) => {
    for (const type of ["mousePressed", "mouseReleased"]) await send("Input.dispatchMouseEvent", { type, x: 200, y: 300, button, clickCount: 1 });
    await sleep(900);
  };
  const where = () => evaluate(`(document.querySelector('nav.index [data-view][aria-current="page"], .app-shell [data-view][aria-current="page"]')?.dataset.view || "out") + (document.querySelector("dialog[open]") ? "+dialog" : "") + (document.querySelector(".settings-layout.is-open") ? "+section" : "")`);
  const nav = async (view) => { await evaluate(`HelvyxUI.navigate("${view}")`); await sleep(600); };
  const length = () => evaluate("history.length");
  // `trail` collects where each action landed, so a failure shows the whole path.
  const path = async (label, expected, run) => step(label, async () => {
    const trail = [];
    await run(async () => trail.push(await where()));
    record(label, { ok: trail.join(" ") === expected, trail: trail.join(" "), expected });
  });
  await step("history-resize", () => size(1280, 800));
  await path("history-back-forward", "calendar tasks today tasks calendar", async (mark) => {
    await go(`${BASE}/?view=today`);
    await nav("tasks"); await nav("calendar"); await mark();
    for (const button of ["back", "back", "forward", "forward"]) { await mouse(button); await mark(); }
  });
  await step("history-same-page", async () => {
    await go(`${BASE}/?view=today`);
    const before = await length();
    await nav("tasks"); await nav("tasks");
    await evaluate("HelvyxUI.refresh({ quiet: true })");
    const added = (await length()) - before;
    record("history-same-page", { ok: added === 1, added });
  });
  await path("history-dialog", "tasks+dialog tasks today tasks tasks today", async (mark) => {
    await go(`${BASE}/?view=today`);
    await nav("tasks");
    await evaluate(`HelvyxUI.openTaskDetail(${MAIL_TASK})`);
    await until('document.querySelector("dialog[open]")');
    await mark();
    // The second Forward lands on the closed dialog's entry: nothing moves, and one Back still leaves the page.
    for (const button of ["back", "back", "forward", "forward", "back"]) { await mouse(button); await mark(); }
  });
  await step("history-phone-resize", () => size(390, 844));
  await path("history-section", "settings+section settings today", async (mark) => {
    await go(`${BASE}/?view=today`);
    await nav("settings");
    await evaluate(`HelvyxUI.showSettingsSection("about")`);
    await sleep(600);
    await mark();
    await mouse("back"); await mark();
    await mouse("back"); await mark();
  });
  await path("history-section-to-page", "notes settings today settings notes", async (mark) => {
    await go(`${BASE}/?view=today`);
    await nav("settings");
    await evaluate(`HelvyxUI.showSettingsSection("about")`);
    await sleep(600);
    await evaluate(`document.querySelector("[data-more]").click()`);
    await sleep(600);
    await evaluate(`document.querySelector('#moreDialog [data-view="notes"]').click()`);
    await sleep(900);
    await mark();
    for (const button of ["back", "back", "forward", "forward"]) { await mouse(button); await mark(); }
  });
  await path("history-logout", "today out out out", async (mark) => {
    await go(`${BASE}/?view=tasks`);
    await nav("today"); await mark();
    await evaluate("HelvyxUI.logout()");
    await sleep(900); await mark();
    await mouse("back"); await mark();
    await mouse("forward"); await mark();
  });
  }
  const login = () => evaluate(`localStorage.setItem("helvyx-lang", "fr"); fetch("/api/login", { method: "POST", headers: { "Content-Type": "application/json" }, body: JSON.stringify({ username: "ux", password: "ux-check-password" }) }).then((r) => r.status)`);
  const height = (w) => (w < 768 ? (w === 320 ? 640 : 844) : w === 768 ? 1024 : w >= 1920 ? Math.round(w * 9 / 16) : 900);

  // ---------- look: contrast, touch targets, overflow, cut text, in both themes ----------
  // Ported from the design checks. Only the open dialog is read when there is one.
  const LAYOUT = `((touch) => {
    const out = [];
    const root = document.querySelector("dialog[open]") || document.body;
    const seen = (el) => { const r = el.getBoundingClientRect(); return r.width > 1 && r.height > 1 && el.checkVisibility({ visibilityProperty: true }) && !el.closest(".visually-hidden, .skip-link, [hidden]"); };
    const name = (el) => el.tagName.toLowerCase() + "." + (el.getAttribute("class") || "") + " " + (el.getAttribute("aria-label") || el.textContent || el.name || "").trim().slice(0, 28);
    const scroller = (el) => { for (let p = el.parentElement; p && p !== document.body; p = p.parentElement) if (/auto|scroll|hidden|clip/.test(getComputedStyle(p).overflowX)) return true; return false; };
    for (const el of root.querySelectorAll("*")) {
      if (el.closest("svg") || !seen(el)) continue;
      const s = getComputedStyle(el), r = el.getBoundingClientRect();
      const texts = [...el.childNodes].filter((n) => n.nodeType === 3 && n.textContent.trim());
      if (texts.length) {
        if (parseFloat(s.fontSize) < 13) out.push("small text " + s.fontSize + " " + name(el));
        if ((r.right > innerWidth + 1 || r.left < -1) && !scroller(el)) out.push("outside " + name(el));
        // An ellipsis or a line clamp is a chosen cut; anything else that hides text is a fault.
        const chosen = s.textOverflow === "ellipsis" || s.webkitLineClamp !== "none";
        if (!chosen && /hidden|clip/.test(s.overflowY) && el.clientHeight && el.scrollHeight > el.clientHeight + 3) out.push("cut low " + name(el));
        if (!chosen && /hidden|clip/.test(s.overflowX) && el.clientWidth && el.scrollWidth > el.clientWidth + 1) out.push("cut " + name(el));
        const range = document.createRange();
        for (const node of texts) for (const word of node.textContent.matchAll(/\\p{L}{4,}/gu)) {
          range.setStart(node, word.index); range.setEnd(node, word.index + word[0].length);
          const q = [...range.getClientRects()];
          if (q.length > 1 && Math.abs(q[0].top - q.at(-1).top) > 8) out.push("word cut " + word[0]);
        }
      }
      // Phone: whatever a finger can press, 44 px each way. Wider: the height of the one control system (DESIGN.md, section 5).
      const pressed = touch ? "button, a[href], input:not([type=hidden]), select, textarea, summary, [role=option], [role=tab]"
        : ".btn, .segmented :is(button, label), .pick-chip, .agenda-toggle, select, textarea, input:not([type=hidden], [type=checkbox], [type=radio])";
      if (el.matches(pressed) && !el.closest(".doc-rendered, .prose, p")) {
        const own = (el.closest("label") || el).getBoundingClientRect(), after = getComputedStyle(el, "::after");
        const past = (side) => after.content !== "none" && after.position === "absolute" ? Math.max(0, -parseFloat(after[side]) || 0) : 0;
        const box = { width: own.width + past("left") + past("right"), height: own.height + past("top") + past("bottom") };
        // As in the design check: a title in a row of 44 px or more counts the row.
        const row = el.matches(".task-title, .task-card-title") && el.closest("li, article, .task-row")?.getBoundingClientRect();
        // Seven day buttons cannot each be 44 px wide on the narrowest phones: 36 px is accepted there.
        const narrowest = el.matches(".month-day") && innerWidth < 360 ? 35.5 : 43.5;
        if ((box.height < 43.5 || touch && box.width < narrowest) && !(row && row.height >= 43.5)) out.push("target " + Math.round(box.width) + "x" + Math.round(box.height) + " " + name(el));
      }
    }
    return [...new Set(out)];
  })`;
  // Every text against the colour really behind it. A canvas turns any CSS colour (oklab, color-mix) into bytes.
  const COLOURS = `const ctx = Object.assign(document.createElement("canvas"), { width: 1, height: 1 }).getContext("2d", { willReadFrequently: true });
    const rgba = (css) => { ctx.clearRect(0, 0, 1, 1); ctx.fillStyle = css; ctx.fillRect(0, 0, 1, 1); const [r, g, b, a] = ctx.getImageData(0, 0, 1, 1).data; return [r, g, b, a / 255]; };
    const mix = (a, b) => [0, 1, 2].map((i) => a[i] * a[3] + b[i] * (1 - a[3])).concat(1);
    const lum = (c) => { const f = c.slice(0, 3).map((v) => (v /= 255) <= 0.04045 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4); return 0.2126 * f[0] + 0.7152 * f[1] + 0.0722 * f[2]; };
    const ratio = (a, b) => { const x = lum(a), y = lum(b); return (Math.max(x, y) + 0.05) / (Math.min(x, y) + 0.05); };`;
  const CONTRAST = `(() => {
    ${COLOURS}
    const behind = (el) => {
      const layers = [];
      for (let n = el; n; n = n.parentElement) { const c = rgba(getComputedStyle(n).backgroundColor); if (c[3]) layers.push(c); if (c[3] === 1 || n.matches("dialog")) break; }
      let base = rgba(getComputedStyle(document.documentElement).backgroundColor);
      if (!base[3]) base = rgba(getComputedStyle(document.body).backgroundColor);
      return layers.reverse().reduce((under, c) => mix(c, under), base);
    };
    const out = [];
    for (const el of (document.querySelector("dialog[open]") || document.body).querySelectorAll("*")) {
      const s = getComputedStyle(el), r = el.getBoundingClientRect();
      if (r.width < 2 || r.height < 2 || !el.checkVisibility({ visibilityProperty: true }) || el.closest("svg, .visually-hidden, .skip-link, :disabled, [aria-hidden=true]")) continue;
      if (![...el.childNodes].some((n) => n.nodeType === 3 && n.textContent.trim()) && !el.matches("input:not([type=checkbox]):not([type=radio]), select, textarea")) continue;
      const back = behind(el), value = ratio(mix(rgba(s.color), back), back);
      if (value < (parseFloat(s.fontSize) >= 24 ? 3 : 4.5)) out.push("contrast " + value.toFixed(2) + " " + el.tagName.toLowerCase() + "." + (el.getAttribute("class") || "") + " " + (el.textContent || el.name || "").trim().slice(0, 24));
    }
    return [...new Set(out)];
  })()`;
  // The page of login: every long name of a day or a month, whatever the date is today, and nothing wider than the panel.
  const LOGIN = `(() => {
    const out = [], month = document.querySelector(".login-month"), panel = document.querySelector(".login-panel"), range = document.createRange();
    const boxOf = (el) => { const r = el.getBoundingClientRect(), s = getComputedStyle(el); return [r.left + parseFloat(s.paddingLeft) + parseFloat(s.borderLeftWidth), r.right - parseFloat(s.paddingRight) - parseFloat(s.borderRightWidth)]; };
    const [left, right] = boxOf(panel);
    for (const el of panel.querySelectorAll("*")) {
      range.selectNodeContents(el);
      for (const r of [el.getBoundingClientRect(), ...range.getClientRects()]) if (r.width && (r.right > right + 1 || r.left < left - 1)) { out.push("wider than the panel " + el.tagName.toLowerCase() + " " + el.textContent.trim().slice(0, 20)); break; }
    }
    if (month.checkVisibility()) {
      const before = month.innerHTML, [from, to] = boxOf(month.parentElement);
      for (const word of ["Mercredi", "Vendredi", "septembre", "novembre", "décembre", "Wednesday", "Thursday", "September", "November", "December"]) {
        month.textContent = word; range.selectNodeContents(month);
        const lines = [...range.getClientRects()];
        if (lines.length > 1 || lines[0].right > to + 1 || lines[0].left < from - 1) out.push("does not fit " + word);
      }
      month.innerHTML = before;
    }
    return out;
  })()`;
  if (!only || only === "look") {
    const sections = ["general", "notifications", "sync", "agenda", "appearance", "account", "status", "about"];
    const open = async (view, script) => { await evaluate(`localStorage.removeItem("helvyx-task-mode"); localStorage.removeItem("helvyx-agenda-mode")`); await go(`${BASE}/?view=${view}`); if (script) { await evaluate(script); await sleep(700); } };
    const pages = [
      ...VIEWS.map((view) => [view, () => open(view)]),
      ...sections.map((id) => [`settings-${id}`, () => open("settings", `HelvyxUI.showSettingsSection("${id}")`)]),
      ["task-editor", () => open("today", `HelvyxUI.openTaskDetail(${MAIL_TASK})`)],
      ["composer", () => open("today", "HelvyxUI.openTaskComposer()")],
      ["event-editor", () => open("calendar", "HelvyxUI.openEventDialog(null)")],
      ["palette", () => open("today", "HelvyxUI.openPalette()")],
      ["search", () => open("today", `HelvyxUI.openPalette(); const i = document.querySelector("#palette input"); i.value = "rapport"; i.dispatchEvent(new Event("input", { bubbles: true }))`)],
      ["tasks-board", () => open("tasks", `HelvyxUI.setTaskMode("board")`)],
      ["calendar-list", () => open("calendar", `HelvyxUI.setAgendaMode("list")`)],
      ["more", () => open("today", `document.querySelector("[data-more]")?.click()`)],
      ["item", () => open("today", "HelvyxUI.openItem(500)")],
      ["origin", () => open("tasks", `document.querySelector('[data-origin="task:${MAIL_TASK}"]').click()`)],
      ["inbox-plan", () => open("inbox", `document.querySelector("#inboxAll").click(); document.querySelector('[data-act="plan"]').click()`)],
      ["inbox-sheet", () => open("inbox", `document.querySelector(".inbox-open").click()`)], // a dialog on the phone, the pane beside the list when wider
      ["shutdown", () => open("today", "HelvyxUI.openShutdown()")],
      ["shortcuts", () => open("today", `document.dispatchEvent(new KeyboardEvent("keydown", { key: "?", bubbles: true }))`)],
      ["installer", () => open("settings", "HelvyxUI.openInstallerWizard()")],
      ["confirm", () => open("settings", `HelvyxUI.showSettingsSection("sync"); setTimeout(() => HelvyxUI.removeSource(50), 300)`)],
      ...["fr", "en"].map((lang) => [lang === "fr" ? "login" : "login-en", async () => {
        await go(`${BASE}/`); await evaluate(`localStorage.setItem("helvyx-lang", "${lang}"); fetch("/api/logout", { method: "POST" }).then(() => 0)`); await send("Page.navigate", { url: `${BASE}/` }); await until('document.querySelector("#loginForm")'); await sleep(500);
        await evaluate(`document.querySelector(".login-month").innerHTML = "${lang === "fr" ? "Mercredi<br>septembre" : "Wednesday<br>September"} 2026"`);
      }]),
      ["setup", async () => { await send("Page.navigate", { url: `${await emptyServer()}/setup` }); await until('document.querySelector("#setup")'); await sleep(500); }],
    ];
    const DIALOGS = ["task-editor", "composer", "event-editor", "palette", "search", "item", "origin", "inbox-plan", "inbox-sheet", "shutdown", "shortcuts", "installer", "confirm"];
    const wanted = picked("UX_PAGES", pages.map(([label]) => label));
    for (const width of picked("UX_WIDTHS", ["320", "390", "767", "768", "1199", "1200", "1440", "1799", "1800", "2560"]).map(Number)) {
      await step(`look-${width}`, async () => {
        await size(width, height(width));
        await send("Emulation.setTouchEmulationEnabled", width < 768 ? { enabled: true, maxTouchPoints: 1 } : { enabled: false });
        for (const theme of picked("UX_THEMES", ["noir", "blanc"])) {
          await go(`${BASE}/`); await login(); await evaluate(`localStorage.setItem("helvyx-theme", "${theme}")`);
          const found = [];
          for (const [label, show] of pages.filter(([label]) => wanted.includes(label))) {
            await step(`look-${width}-${theme}-${label}`, async () => {
              await show();
              // Without this, a dialog that no longer opens would pass: the page behind it is fine.
              if (DIALOGS.includes(label) && !(label === "inbox-sheet" && width >= 768)) await until('document.querySelector("dialog[open]")');
              const faults = [...await evaluate(`${LAYOUT}(${width < 768})`), ...await evaluate(CONTRAST), ...(label.startsWith("login") ? await evaluate(LOGIN) : [])];
              const wide = await overflow();
              if (!wide.ok) faults.unshift(`overflow ${wide.scrollWidth} ${[...wide.offenders, ...wide.dialogs].join(", ")}`);
              found.push(...faults.map((fault) => `${label}: ${fault}`));
              await shot(`look-${width}-${theme}-${label}`);
              if (label.startsWith("login")) { await login(); }
              if (label === "setup") { await evaluate(`localStorage.setItem("helvyx-theme", "${theme}")`); }
            });
          }
          record(`look-${width}-${theme}`, { ok: !found.length, count: found.length, faults: found });
        }
      });
    }
  }

  // ---------- shell: the page takes the whole width, on both sides of every limit ----------
  if (!only || only === "shell") {
    // Texts of the page whose English is different: seen as they are in English mode, they were missed.
    const source = ["i18n", "i18n-notes", "i18n-stats"].map((name) => readFileSync(join(ROOT, `crates/server/assets/js/${name}.js`), "utf8")).join("");
    const FRENCH = Object.entries(new Function("readPref", `${source} return EN;`)()).filter(([fr, en]) => fr.trim() !== en.trim() && fr !== "Études").map(([fr]) => fr.trim()); // « Études » is a category in the data above
    const widths = picked("UX_WIDTHS", ["320", "360", "390", "768", "820", "1024", "1199", "1200", "1280", "1440", "1799", "1800", "1920", "2399", "2400", "2560", "3840"]).map(Number);
    for (const theme of picked("UX_THEMES", ["noir"])) for (const lang of picked("UX_LANGS", ["fr", "en"])) {
      await size(1280, 900); await go(`${BASE}/`); await login();
      await evaluate(`localStorage.setItem("helvyx-theme", "${theme}"); localStorage.setItem("helvyx-lang", "${lang}"); localStorage.removeItem("helvyx-agenda-mode")`);
      for (const view of picked("UX_PAGES", ["today", "tasks", "calendar", "inbox", "notes", "settings"])) await step(`shell-${lang}-${theme}-${view}`, async () => {
        const faults = [];
        await go(`${BASE}/?view=${view}`); await sleep(500);
        for (const width of widths) {
          await size(width, height(width)); await sleep(150);
          const wide = await overflow();
          if (!wide.ok) faults.push(`${width}: overflow ${wide.scrollWidth} ${[...wide.offenders, ...wide.dialogs].join(", ")}`);
          faults.push(...(await evaluate(`(() => {
            const out = [], box = (sel) => document.querySelector(sel).getBoundingClientRect(), style = getComputedStyle(document.querySelector(".page-main"));
            const page = box(".page-main"), sheet = document.querySelector(".page-main > main"), at = box(".page-main > main"), gutter = parseFloat(getComputedStyle(sheet).paddingLeft), head = box(".topbar"), view = box("#pageView");
            const left = page.left + parseFloat(style.paddingLeft), right = page.right - parseFloat(style.paddingRight);
            if (Math.abs(head.left - left) > 1 || Math.abs(head.right - right) > 1) out.push("header " + head.left + " to " + head.right + " of " + left + " to " + right);
            if (Math.abs(view.left - at.left - gutter) > 1 || Math.abs(at.right - gutter - view.right) > 1) out.push("page " + view.left + " to " + view.right + ", gutter " + gutter);
            if (gutter < 12 || gutter > 48) out.push("gutter " + gutter);
            if (parseFloat(style.borderLeftWidth) || style.outlineStyle !== "none") out.push("a frame around the page");
            const index = document.querySelector(innerWidth < 768 ? ".mobile-nav" : ".index");
            if (index.scrollWidth > index.clientWidth + 1 || [...index.children].some((e) => e.getClientRects().length && e.scrollWidth > e.clientWidth + 1)) out.push("navigation cut");
            if (innerWidth === 1280 && document.querySelector(".agenda") && box(".agenda").top >= 300) out.push("week starts at " + Math.round(box(".agenda").top));
            return out;
          })()`)).map((fault) => `${width}: ${fault}`));
          if (process.env.UX_SHOTS?.split(",").includes(String(width))) await shot(`shell-${lang}-${theme}-${view}-${width}`);
        }
        if (lang === "en") faults.push(...await evaluate(`(() => {
          const seen = [...document.querySelectorAll("#pageView, .topbar, .index, .mobile-nav, .foot")].flatMap((box) => [...box.querySelectorAll("*")]).filter((e) => !e.closest("[data-health], .health-problems, .health-state, .rollmenu-panel")).flatMap((e) => [...e.childNodes].filter((n) => n.nodeType === 3).map((n) => n.data).concat(["title", "aria-label", "placeholder"].map((name) => e.getAttribute(name) || "")));
          const french = ${JSON.stringify(FRENCH)};
          const left = [...new Set(seen.map((value) => value.trim()))].filter((value) => french.includes(value));
          if (document.documentElement.lang !== "en") left.push("html lang " + document.documentElement.lang);
          return left.map((value) => "still French: " + value);
        })()`));
        record(`shell-${lang}-${theme}-${view}`, { ok: !faults.length, faults });
      });
    }
    // Every settings tab, and the pages without a session.
    if (!process.env.UX_PAGES || process.env.UX_PAGES.includes("panes")) for (const lang of picked("UX_LANGS", ["fr", "en"])) for (const width of [390, 1280, 1920, 3840]) await step(`shell-panes-${lang}-${width}`, async () => {
      const faults = [];
      await size(width, height(width)); await go(`${BASE}/`); await login(); await evaluate(`localStorage.setItem("helvyx-lang", "${lang}")`); await go(`${BASE}/?view=settings`);
      for (const id of ["general", "notifications", "sync", "agenda", "appearance", "account", "status", "about"]) {
        await evaluate(`HelvyxUI.showSettingsSection("${id}")`); await sleep(250);
        const wide = await overflow();
        faults.push(...await evaluate(`${LAYOUT}(${width < 768})`), ...(wide.ok ? [] : [`overflow ${wide.scrollWidth} ${wide.offenders.join(", ")}`]));
        await shot(`pane-${lang}-${width}-${id}`);
      }
      await evaluate(`fetch("/api/logout", { method: "POST" }).then(() => 0)`); await send("Page.navigate", { url: `${BASE}/` }); await until('document.querySelector("#loginForm")'); await sleep(300);
      const form = await evaluate(`(() => { const box = document.querySelector(".login-panel").getBoundingClientRect(); return { right: innerWidth - box.right, day: document.querySelector(".login-date").getBoundingClientRect().left }; })()`);
      if (Math.abs(form.right) > 12 && width < 768 || form.day > 16) faults.push(`login ${JSON.stringify(form)}`);
      const wide = await overflow(); if (!wide.ok) faults.push(`login overflow ${wide.scrollWidth}`);
      await shot(`pane-${lang}-${width}-login`);
      record(`shell-panes-${lang}-${width}`, { ok: !faults.length, faults: [...new Set(faults)] });
    });
    if (!process.env.UX_PAGES || process.env.UX_PAGES.includes("details")) {
      const press = async (name, text) => { for (const type of ["keyDown", "keyUp"]) await send("Input.dispatchKeyEvent", { type, key: name, code: name === " " ? "Space" : name, windowsVirtualKeyCode: { " ": 32, Tab: 9 }[name], ...(text && type === "keyDown" ? { text } : {}) }); await sleep(400); };
      await step("shell-calendar-chip", async () => {
        await size(1280, 900); await go(`${BASE}/`); await login(); await evaluate(`localStorage.setItem("helvyx-lang", "fr")`); await go(`${BASE}/?view=calendar`);
        const chip = () => evaluate(`(() => { const box = document.activeElement, label = box.closest(".calendar-filter"); if (!label) return null; const dot = getComputedStyle(label.querySelector(".dot")); return { key: box.value, on: box.checked, check: getComputedStyle(label.querySelector("svg")).visibility, filled: dot.backgroundColor !== "rgba(0, 0, 0, 0)", edge: getComputedStyle(label).borderTopStyle, outline: getComputedStyle(label).outlineStyle }; })()`);
        await evaluate(`[...document.querySelectorAll(".agenda-toolbar button")].at(-1).focus()`); await press("Tab");
        const on = await chip(); await press(" ", " "); const off = await chip(); await shot("chip-off-1280"); await press(" ", " "); const again = await chip();
        record("shell-calendar-chip", { ok: on?.on && on.check === "visible" && on.filled && on.outline === "solid" && off?.key === on.key && !off.on && off.check === "hidden" && off.edge === "dashed" && on.edge === "solid" && again?.on && again.key === on.key, on, off, again });
      });
      // English until the device chooses; the switch is the first row of Settings and stands on the sign-in page too.
      await step("shell-language", async () => {
        const state = () => evaluate(`({ lang: document.documentElement.lang, title: document.querySelector("#pageView h1, .login-panel h1").textContent, pressed: [...document.querySelectorAll('[data-lang][aria-pressed="true"]')].map((b) => b.dataset.lang).join(), manifest: document.querySelector('link[rel="manifest"]').getAttribute("href") })`);
        const choose = async (value) => { await evaluate(`document.querySelector('button[data-lang="${value}"]').click()`); await sleep(400); await until(loaded); await sleep(400); return state(); };
        const settings = async (stored) => { await evaluate(`localStorage.${stored ? `setItem("helvyx-lang", "${stored}")` : 'removeItem("helvyx-lang")'}`); await go(`${BASE}/?view=settings`); return state(); };
        const first = await settings(), row = await evaluate(`Boolean(document.querySelector('.settings-row')?.querySelector("[data-lang]"))`);
        const fr = await choose("fr"), en = await choose("en"), odd = await settings("xx");
        await evaluate(`localStorage.removeItem("helvyx-lang"); fetch("/api/logout", { method: "POST" }).then(() => 0)`);
        await send("Page.navigate", { url: `${BASE}/` }); await until('document.querySelector("#loginForm")');
        const signIn = await state(); await evaluate(`document.querySelector('button[data-lang="fr"]').click()`); await sleep(800); await until('document.querySelector("#loginForm")'); const signInFr = await state();
        const before = refused; refused = /\b40[01]\b/; // the wrong password is refused on purpose
        await evaluate(`(() => { const f = document.querySelector("#loginForm"); f.username.value = "ux"; f.password.value = "not-the-password"; f.requestSubmit(); })()`); await sleep(900);
        const wrong = await evaluate(`document.querySelector(".login-panel").innerText.includes("Nom d’utilisateur ou mot de passe incorrect.")`);
        refused = before;
        await login();
        const is = (s, id, title) => s.lang === id && s.pressed.split(",").every((one) => one === id) && (!title || s.title === title) && s.manifest.endsWith("lang=fr") === (id === "fr");
        record("shell-language", { ok: row && wrong && is(first, "en", "Settings") && is(fr, "fr", "Réglages") && is(en, "en", "Settings") && is(odd, "en", "Settings") && is(signIn, "en") && is(signInFr, "fr"), row, wrong, first, fr, en, odd, signIn, signInFr });
      });
      await step("shell-reading", async () => {
        const text = "Une phrase assez longue pour remplir toute la largeur que la page veut bien lui laisser, et un peu plus encore. ".repeat(6);
        const made = await evaluate(`fetch("/api/notes", { method: "POST", headers: { "Content-Type": "application/json" }, body: JSON.stringify({ title: "Longue note", body_md: ${JSON.stringify(`# Titre\n\n${text}\n\n${text}`)} }) }).then((r) => r.status)`);
        const faults = made < 300 ? [] : [`note ${made}`];
        for (const width of [390, 1280, 1920, 3840]) {
          await size(width, height(width)); await go(`${BASE}/?view=notes`); await evaluate(`[...document.querySelectorAll(".note-list button, .note-list [role=option], .note-list a")].find((e) => e.textContent.includes("Longue note"))?.click()`); await sleep(700);
          const seen = await evaluate(`[...document.querySelectorAll("#pageView .doc-rendered p")].filter((p) => p.getClientRects().length).map((p) => { const probe = document.createElement("span"); probe.style.cssText = "position:absolute;width:65ch"; p.append(probe); const limit = probe.getBoundingClientRect().width; probe.remove(); return p.getBoundingClientRect().width - limit; })`);
          if (!seen.length || seen.some((extra) => extra > 1)) faults.push(`${width}: ${seen.length} paragraphs, ${seen.map(Math.round).join()} px over 65ch`);
          const wide = await overflow(); if (!wide.ok) faults.push(`${width}: overflow ${wide.scrollWidth}`);
          await shot(`reading-${width}`);
        }
        record("shell-reading", { ok: !faults.length, faults });
      });
    }
    await evaluate(`localStorage.setItem("helvyx-lang", "fr")`);
  }

  // ---------- sources: find calendars, test before adding, replace a link, days of a note ----------
  if (!only || only === "sources") {
    refused = /\b(400|401|428)\b/;
    // A made-up CalDAV account (alice / good-secret) on this computer. "moved" sends everything to another port, "empty" has no calendar.
    const fakes = [];
    const calDav = async (mode) => {
      const fake = httpServer((request, response) => {
        const send = (status, body, headers = {}) => { response.writeHead(status, { "Content-Type": "application/xml", ...headers }); response.end(body); };
        const multi = (body) => send(207, `<d:multistatus xmlns:d="DAV:" xmlns:c="urn:ietf:params:xml:ns:caldav">${body}</d:multistatus>`);
        const entry = (href, props) => `<d:response><d:href>${href}</d:href><d:propstat><d:prop>${props}</d:prop><d:status>HTTP/1.1 200 OK</d:status></d:propstat></d:response>`;
        const calendar = "<d:resourcetype><d:collection/><c:calendar/></d:resourcetype>";
        request.resume().on("end", () => {
          if (mode === "moved") return send(302, "", { Location: "http://127.0.0.1:1/private-path/" });
          const auth = Buffer.from(String(request.headers.authorization || "").replace("Basic ", ""), "base64").toString();
          if (!auth.startsWith("alice:good-secret")) return send(401, "");
          if (request.method === "REPORT") {
            const uid = request.url.includes("cours") ? "other" : "same";
            return multi(entry(`${request.url}1.ics`, `<d:getetag>"1"</d:getetag><c:calendar-data>BEGIN:VCALENDAR\r\nVERSION:2.0\r\nBEGIN:VEVENT\r\nUID:${uid}\r\nSUMMARY:Rendez-vous ${uid}\r\nDTSTART:20300311T090000Z\r\nDTEND:20300311T100000Z\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n</c:calendar-data>`));
          }
          if (request.url !== "/cal/alice/") return multi(entry(request.url, "<d:current-user-principal><d:href>/p/alice/</d:href></d:current-user-principal><c:calendar-home-set><d:href>/cal/alice/</d:href></c:calendar-home-set>"));
          multi(entry("/cal/alice/", "<d:resourcetype><d:collection/></d:resourcetype>") + (mode === "empty" ? "" : entry("/cal/alice/perso/", `${calendar}<d:displayname>Perso &amp; famille</d:displayname>`) + entry("/cal/alice/cours/", `${calendar}<d:displayname>Cours</d:displayname>`)));
        });
      });
      await new Promise((done) => fake.listen(0, "127.0.0.1", done));
      fakes.push(fake);
      return `http://127.0.0.1:${fake.address().port}`;
    };
    const good = await calDav("good"), empty = await calDav("empty"), moved = await calDav("moved");
    const fill = (form, values) => evaluate(`(() => { const form = document.querySelector(${JSON.stringify(form)}); for (const [name, value] of Object.entries(${JSON.stringify(values)})) { form.elements[name].value = value; form.elements[name].dispatchEvent(new Event("input", { bubbles: true })); } })()`);
    const press = (selector) => evaluate(`document.querySelector(${JSON.stringify(selector)}).click()`);
    // Nothing the page says may hold a password or the path of a private address.
    const leaks = (text) => /good-secret|wrong-secret|private-path|\/cal\/alice/.test(text);
    await size(1280, 900); await go(`${BASE}/`); await login();
    await step("sources-discover", async () => {
      await go(`${BASE}/?view=settings`);
      await evaluate(`HelvyxUI.openInstallerWizard("agendas")`); await until(`document.querySelector('[data-provider="caldav"]')`);
      await press('[data-provider="caldav"]'); await until(`document.querySelector(".discover:not([hidden]) button")`);
      const search = async (url, password) => {
        await fill(".installer-form", { url: `${url}/`, username: "alice", password });
        await press(".discover button"); await until(`!document.querySelector(".discover button").disabled && (document.querySelector("[data-found] input") || !document.querySelector(".test-result").hidden)`);
        return evaluate(`({ found: [...document.querySelectorAll("[data-found] label")].map((l) => l.textContent), said: document.querySelector(".test-result").hidden ? "" : document.querySelector(".test-result").textContent })`);
      };
      const none = await search(empty, "good-secret"), denied = await search(good, "wrong-secret"), elsewhere = await search(moved, "good-secret"), list = await search(good, "good-secret");
      await shot("sources-discover-1280");
      await press("[data-found] input"); const chosen = await evaluate(`document.querySelector(".installer-form").elements.url.value`);
      // Added without pressing "Tester": the page tests first, and a wrong password adds nothing.
      await fill(".installer-form", { name: "Agenda test", password: "wrong-secret" }); await press('.installer-form [type="submit"]');
      await until(`!document.querySelector('.installer-form [type="submit"]').disabled`); await sleep(200);
      const stopped = await evaluate(`document.querySelector(".installer-dialog")?.open && document.querySelector(".test-result.is-err")?.textContent`);
      const before = await evaluate(`fetch("/api/sources").then((r) => r.json()).then((l) => (l.sources || l).filter((s) => s.name === "Agenda test").length)`);
      await fill(".installer-form", { password: "good-secret" }); await press('.installer-form [type="submit"]'); await until(`!document.querySelector(".installer-dialog")`); // verify-pr: ignore
      const said = [none.said, denied.said, elsewhere.said, stopped].join(" | ");
      record("sources-discover", { ok: !none.found.length && !!none.said && !denied.found.length && !!denied.said && !elsewhere.found.length && !!elsewhere.said && list.found.join() === "Perso & famille,Cours" && chosen === `${good}/cal/alice/perso/` && !!stopped && before === 0 && !leaks(said), none, denied, elsewhere, list, chosen, stopped, before });
    });
    await step("sources-replace", async () => {
      await go(`${BASE}/?view=settings`); await evaluate(`HelvyxUI.showSettingsSection("sync")`); await sleep(500);
      const id = await evaluate(`fetch("/api/sources").then((r) => r.json()).then((l) => (l.sources || l).find((s) => s.name === "Agenda test").id)`);
      const button = `[data-replace-source='${id}']`, form = "#replaceSource form", out = {};
      const open = async () => { await press(button); await until(`document.querySelector("#replaceSource[open]")`); };
      const submit = async () => { await press(`${form} [type="submit"]`); await until(`!document.querySelector("#replaceSource") || !document.querySelector('${form} [type="submit"]').disabled`); await sleep(200); return evaluate(`document.querySelector("${form} .form-error")?.textContent ?? "closed"`); };
      await open(); await sleep(500); await shot("replace-1280");
      out.nothing = await submit();
      await fill(form, { url: "http://example.org/x" }); out.bad = await submit();
      await fill(form, { url: `${good}/cal/alice/cours/`, password: "good-secret" }); out.other = await submit(); // verify-pr: ignore
      out.asked = await evaluate(`!document.querySelector(".replace-confirm").hidden`); await shot("replace-confirm-1280");
      await press("#replaceSource [data-close]"); await until(`!document.querySelector("#replaceSource")`);
      const where = () => evaluate(`fetch("/api/sources").then((r) => r.json()).then((l) => (l.sources || l).find((s) => s.id === ${id}).items)`);
      out.kept = await where();
      await open(); await fill(form, { url: `${good}/cal/alice/perso/` }); out.same = await submit(); await until(`!document.querySelector("${button}")?.disabled`);
      await open(); await fill(form, { password: "good-secret-2" }); out.password = await submit(); await until(`!document.querySelector("${button}")?.disabled`); // verify-pr: ignore
      await open(); await fill(form, { password: "wrong-secret" }); out.wrong = await submit();
      await fill(form, { url: `${good}/cal/alice/cours/`, password: "good-secret" }); await submit(); await press(".replace-confirm input"); out.confirmed = await submit(); // verify-pr: ignore
      await sleep(600); out.toast = await evaluate(`[...document.querySelectorAll(".toast")].map((e) => e.textContent).join(" ")`);
      const said = Object.values(out).join(" | ");
      await size(390, 844); await go(`${BASE}/?view=settings`); await evaluate(`HelvyxUI.showSettingsSection("sync")`); await sleep(500); await open(); await sleep(500); const wide = await overflow(); await shot("replace-390"); await size(1280, 900);
      record("sources-replace", { ok: !!out.nothing && !!out.bad && out.bad !== "closed" && !!out.other && out.other !== "closed" && out.asked && out.same === "closed" && out.password === "closed" && !!out.wrong && out.wrong !== "closed" && out.confirmed === "closed" && !leaks(said) && wide.ok, ...out });
    });
    // Both servers need https, so the answers of Helvyx are made up here: what the page asks and shows is checked, and no token
    // leaves the browser. The tests of crates/ingest check the server side.
    await step("sources-forge", async () => {
      const out = {}, form = ".installer-form";
      const pick = async (id) => { await go(`${BASE}/?view=settings`); await evaluate(`HelvyxUI.openInstallerWizard("flux")`); await until(`document.querySelector('[data-provider="${id}"]')`); await press(`[data-provider="${id}"]`); await until(`document.querySelector("${form}")?.elements.password`); await sleep(500); };
      const said = async () => { await until(`!document.querySelector('${form} [type="submit"]').disabled && !document.querySelector(".test-result").hidden`); return evaluate(`document.querySelector(".test-result").textContent`); };
      await pick("github"); await shot("sources-github-1280");
      out.fields = await evaluate(`[...document.querySelector("${form}").elements].map((e) => e.name).filter(Boolean).join()`);
      await press(`${form} [type="submit"]`); out.empty = await said();
      await pick("gitlab"); await shot("sources-gitlab-1280");
      await evaluate(`(() => {
        const real = window.fetch; window.sent = [];
        const source = { id: 99001, name: "Projets test", kind: "gitlab", kind_label: "GitLab", enabled: true, items: 1, events: 0, location: "https://git.example.org/", last_status: "ok" };
        const json = (body) => new Response(JSON.stringify(body), { headers: { "Content-Type": "application/json" } });
        window.fetch = async (path, options = {}) => {
          if (!String(path).startsWith("/api/sources")) return real(path, options);
          if (options.method === "POST") {
            const body = options.body ? JSON.parse(options.body) : null;
            window.sent.push([path, body]);
            if (path.endsWith("/test")) return json(body.config.password === "wrong-token" ? { ok: false, message: "Jeton refusé" } : { ok: true, count: 1, sample_titles: [] });
            return json({ source, sync: { status: "ok", new: 1 } });
          }
          const list = await (await real(path, options)).json();
          (list.sources || list).push(source);
          return json(list);
        };
      })()`);
      await fill(form, { name: "Projets test", url: "http://git.example.org/", password: "wrong-token" });
      await press(`${form} [type="submit"]`); out.http = await said(); out.quiet = await evaluate("window.sent.length");
      await fill(form, { url: "https://git.example.org/" }); await press(`${form} [type="submit"]`); await until("window.sent.length === 1"); out.refused = await said();
      await fill(form, { password: "made-up-token" }); await press(`${form} [type="submit"]`); await until(`!document.querySelector(".installer-dialog")`); // verify-pr: ignore
      await evaluate(`HelvyxUI.showSettingsSection("sync")`); await until(`document.querySelector("[data-replace-source='99001']")`);
      out.row = await evaluate(`document.querySelector("[data-source-id='99001']").innerText`);
      await press("[data-replace-source='99001']"); await until(`document.querySelector("#replaceSource[open]")`); await sleep(500); await shot("replace-gitlab-1280");
      out.title = await evaluate(`document.querySelector("#replaceTitle").textContent`);
      await press('#replaceSource [type="submit"]'); out.nothing = await evaluate(`document.querySelector("#replaceSource .form-error").textContent`);
      await fill("#replaceSource form", { password: "made-up-token-2" }); await press('#replaceSource [type="submit"]'); await until(`!document.querySelector("#replaceSource")`); // verify-pr: ignore
      out.toast = await evaluate(`[...document.querySelectorAll(".toast")].map((e) => e.textContent).join(" ")`);
      const sent = await evaluate("window.sent.map((s) => JSON.stringify(s))");
      const wanted = [
        ["/api/sources", { kind: "gitlab", name: "Projets test", category: null, url: "https://git.example.org/", password: "made-up-token" }], // verify-pr: ignore
        ["/api/sources/99001/replace", { confirm: false, password: "made-up-token-2" }], // verify-pr: ignore
      ].map((s) => JSON.stringify(s));
      const page = JSON.stringify([out, await evaluate("document.body.innerText")]);
      record("sources-forge", { ok: out.fields === "name,category,password" && !!out.empty && !!out.http && out.quiet === 0 && out.refused === "Jeton refusé" && out.row.includes("GitLab") && out.row.includes("1 élément") && out.row.includes("Remplacer le jeton") && out.title === "Remplacer le jeton de « Projets test »" && out.nothing === "Colle le jeton d’accès." && wanted.every((s) => sent.includes(s)) && !/made-up-token|wrong-token/.test(page), ...out, calls: sent.length });
      await go(`${BASE}/`); // drops the made-up answers
    });
    await step("sources-note-days", async () => {
      sql(`INSERT INTO tasks (title, due_at, origin, scheduled_date, start_date) VALUES ('Relire la note', now() + interval '2 days', 'manual', '2030-03-11', '2030-03-09')`);
      await size(1920, 1080); await go(`${BASE}/?view=tasks`);
      const id = await evaluate(`Number([...document.querySelectorAll("#taskList .task-row")].find((row) => row.innerText.includes("Relire la note")).dataset.taskId)`);
      const row = await evaluate(`document.querySelector('#taskList .task-row[data-task-id="${id}"] .is-planned')?.textContent`);
      const red = await evaluate(`getComputedStyle(document.querySelector('#taskList .task-row[data-task-id="${id}"] .is-planned')).color === getComputedStyle(document.querySelector(".rub, .is-overdue")).color`);
      await shot("note-days-1920");
      await evaluate(`HelvyxUI.openTaskDetail(${id})`); await until(`document.querySelector("#taskSheet[open]")`);
      const sheet = await evaluate(`[...document.querySelectorAll("#taskSheet .field-hint")].map((e) => e.textContent).find((text) => text.includes("Obsidian"))`);
      record("sources-note-days", { ok: /11 mars/.test(row) && !red && /11 mars.*9 mars/.test(sheet), row, red, sheet });
    });
    for (const fake of fakes) fake.close();
    refused = /\b401\b/;
  }

  // ---------- agenda: the Mois and Jour views, on fixed dates far from today ----------
  if (!only || ["month", "day", "agenda-look", "agenda-cards"].includes(only)) {
    const at = (day, hour = 0, minute = 0) => `'${new Date(2030, 5, day, hour, minute).toISOString()}'`;
    sql(`INSERT INTO events (uid, title, start_at, end_at, all_day, manual, rrule) VALUES
      ('a1', 'Camp', ${at(6)}, ${at(12)}, true, true, NULL), ('a2', 'Voyage', ${at(7, 9)}, ${at(9, 17)}, false, true, NULL),
      ('a3', 'Fête', ${at(20, 22)}, ${at(21, 2)}, false, true, NULL), ('a4', 'Congé', ${at(18)}, ${at(19)}, true, true, NULL),
      ('a5', 'Chorale', ${at(4, 18)}, ${at(4, 19)}, false, true, 'FREQ=WEEKLY'),
      ('b2', 'Stage', ${at(14, 9)}, ${at(17, 0)}, false, true, NULL), ('b1', 'Minuit', ${at(13, 22)}, ${at(14, 0)}, false, true, NULL), ('a6', '<b>R&D</b>', ${at(26, 9)}, ${at(26, 10)}, false, true, NULL), ('a7', 'B', ${at(26, 10)}, ${at(26, 11)}, false, true, NULL),
      ('a8', 'C', ${at(26, 11)}, ${at(26, 12)}, false, true, NULL), ('a9', 'D', ${at(26, 12)}, ${at(26, 13)}, false, true, NULL);
      INSERT INTO events (uid, title, start_at, all_day, manual) VALUES ('c1', 'Rameaux', '${new Date(2027, 2, 28).toISOString()}', true, true);
      INSERT INTO tasks (title, due_at, due_all_day, origin) VALUES ('Rendre le dossier', ${at(28, 23, 59)}, true, 'manual'), ('Relire', ${at(26, 14)}, false, 'manual');`);
    const month = async (day) => { await evaluate(`localStorage.setItem("helvyx-agenda-mode", "month")`); await go(`${BASE}/?view=calendar`); await evaluate(`HelvyxUI.openAgendaDay("${day}").then(() => HelvyxUI.backToMonth())`); await until(`document.activeElement?.dataset.day === "${day}"`); await sleep(200); };
    const pressed = () => evaluate(`document.querySelector('.agenda-views [aria-pressed="true"]')?.textContent.trim()`);
    const heading = () => evaluate(`document.querySelector(".agenda-title")?.textContent`);
    const desk = async () => { await size(1280, 800); await send("Emulation.setTouchEmulationEnabled", { enabled: false }); };
    const key = async (name) => { for (const type of ["keyDown", "keyUp"]) await send("Input.dispatchKeyEvent", { type, key: name, code: name, windowsVirtualKeyCode: { Enter: 13, PageUp: 33, PageDown: 34, End: 35, Home: 36, ArrowLeft: 37, ArrowUp: 38, ArrowRight: 39, ArrowDown: 40 }[name], ...(name === "Enter" ? { text: "\r" } : {}) }); await sleep(150); };
    const days = (title) => evaluate(`[...document.querySelectorAll("#pageView td")].filter((td) => [...td.querySelectorAll("li button")].some((b) => b.title === ${JSON.stringify(title)})).map((td) => td.querySelector("[data-day]").dataset.day.slice(5)).join(" ")`);
    // Mid-July: a full day, with an evening that ends after midnight.
    const on = (day, hour = 0, minute = 0) => `'${new Date(2030, 6, day, hour, minute).toISOString()}'`;
    sql(`INSERT INTO events (uid, title, start_at, end_at, all_day, manual, location) VALUES
      ('d1', 'Foire', ${on(10)}, ${on(11)}, true, true, NULL), ('d2', 'Atelier', ${on(10, 9)}, ${on(10, 11)}, false, true, 'Salle B204'),
      ('d3', 'Réunion', ${on(10, 10)}, ${on(10, 12)}, false, true, NULL), ('d4', 'Point', ${on(10, 10, 30)}, ${on(10, 10, 45)}, false, true, NULL),
      ('d5', 'Repas', ${on(10, 12)}, ${on(10, 13)}, false, true, NULL), ('d6', 'Concert', ${on(10, 22)}, ${on(11, 2)}, false, true, NULL),
      ('d7', 'Bref', ${on(11, 23, 50)}, ${on(12)}, false, true, NULL);
      INSERT INTO tasks (title, due_at, due_all_day, origin) VALUES ('Envoyer la facture', ${on(10, 16)}, false, 'manual');`);
    const day = async (value) => { await evaluate(`localStorage.setItem("helvyx-agenda-mode", "day")`); await go(`${BASE}/?view=calendar`); await evaluate(`HelvyxUI.openAgendaDay("${value}")`); await until(`document.querySelector("[data-hours]")?.dataset.hours === "${value}"`); await sleep(300); };
    // Each block of the hour grid: title, hours from midnight as drawn, column / width in tenths.
    const blocks = () => evaluate(`(() => { const grid = document.querySelector("[data-hours]"); const zero = Number(grid.dataset.from); const box = grid.querySelector("ul").getBoundingClientRect(); return [...grid.querySelectorAll(".day-event")].map((b) => { const r = b.parentElement.getBoundingClientRect(); const hour = (y) => Math.round(((y - box.top) / 56 + zero) * 100) / 100; return { title: b.querySelector(".day-event-title").textContent, from: hour(r.top), to: hour(r.bottom), left: Math.round(100 * (r.left - box.left) / box.width), width: Math.round(100 * r.width / box.width), text: b.innerText.replace(/\\s+/g, " ") }; }); })()`);
    await desk(); await login();
    // Week and list, from Monday 9 September 2030. Sources 61, 67 and 62 have automatic colours that would meet; 63 is chosen, violet.
    const sept = (day, hour = 0) => `'${new Date(2030, 8, day, hour).toISOString()}'`;
    sql(`INSERT INTO sources (id, kind, name, config, color) VALUES (61, 'ics', 'Cours', '{"n":61}', NULL), (67, 'ics', 'Sport', '{"n":67}', NULL), (62, 'ics', 'Famille', '{"n":62}', NULL), (63, 'ics', 'Travail', '{"n":63}', '285');
      INSERT INTO items (id, source_id, kind, external_id, title) VALUES (961, 61, 'event', 'k61', 'Mathématiques'), (967, 67, 'event', 'k67', 'Course à pied'), (962, 62, 'event', 'k62', 'Souper'), (963, 63, 'event', 'k63', 'Réunion de projet');
      INSERT INTO events (uid, item_id, title, start_at, end_at, all_day, location) VALUES ('k61', 961, 'Mathématiques', ${sept(9, 8)}, ${sept(9, 10)}, false, 'Salle B204'), ('k67', 967, 'Course à pied', ${sept(10, 12)}, ${sept(10, 13)}, false, 'Bord du lac'),
        ('k62', 962, 'Souper', ${sept(13, 19)}, ${sept(13, 22)}, false, NULL), ('k63', 963, 'Réunion de projet', ${sept(11, 10)}, ${sept(11, 12)}, false, 'Salle 12');
      INSERT INTO events (uid, title, start_at, end_at, all_day, manual) VALUES ('k1', 'Marché', ${sept(13)}, ${sept(15)}, true, true);
      INSERT INTO tasks (title, due_at, due_all_day, origin) VALUES ('Réserver le train', ${sept(13, 16)}, false, 'manual');
      INSERT INTO tasks (title, due_at, due_all_day, origin) VALUES ('Payer le loyer', '${new Date(new Date().setHours(0, 1, 0, 0)).toISOString()}', false, 'manual');`);
    const view = async (mode, value) => { await evaluate(`localStorage.setItem("helvyx-agenda-mode", "${mode}")`); await go(`${BASE}/?view=calendar`); if (value) { await evaluate(`HelvyxUI.openAgendaDay("${value}").then(() => HelvyxUI.setAgendaMode("${mode}"))`); await until(`document.querySelector(".agenda-${mode}") && document.querySelector("#pageView").innerText.includes("Mathématiques")`); } await sleep(300); };
    // Overlapping timed events say so, in words, in Jour, Semaine and Liste; the others stay quiet. Mois under 1200 px drops task times.
    if (!only || only === "day" || only === "month" || only === "agenda-look") await step("agenda-conflicts", async () => {
      const oct = (day, hour, minute = 0) => `'${new Date(2030, 9, day, hour, minute).toISOString()}'`;
      sql(`INSERT INTO events (uid, title, start_at, end_at, all_day, manual) VALUES ('x1', 'Examen de réseau', ${oct(7, 9)}, ${oct(7, 11)}, false, true),
        ('x2', 'Entretien de stage', ${oct(7, 10)}, ${oct(7, 12)}, false, true), ('x3', 'Repas', ${oct(7, 12)}, ${oct(7, 13)}, false, true),
        ('x4', 'Appel', ${oct(8, 14)}, ${oct(8, 14, 30)}, false, true), ('x5', 'Point rapide', ${oct(8, 14, 15)}, ${oct(8, 14, 45)}, false, true);
        INSERT INTO tasks (title, due_at, due_all_day, origin) VALUES ('Rendre la maquette', ${oct(9, 18)}, false, 'manual');`);
      const faults = [];
      const show = async (mode) => { await evaluate(`localStorage.setItem("helvyx-agenda-mode", "${mode}")`); await go(`${BASE}/?view=calendar`); await evaluate(`HelvyxUI.openAgendaDay("2030-10-07").then(() => HelvyxUI.setAgendaMode("${mode}"))`); await until(`document.querySelector("#pageView").innerText.includes("Examen")`); await sleep(400); };
      for (const lang of ["fr", "en"]) for (const theme of ["noir", "blanc"]) for (const width of [390, 820, 1280, 1920]) {
        const at = `${width}-${theme}-${lang}`, word = lang === "fr" ? "Chevauchement" : "Overlap";
        await size(width, height(width)); await evaluate(`localStorage.setItem("helvyx-lang", "${lang}"); localStorage.setItem("helvyx-theme", "${theme}")`);
        for (const mode of ["day", "week", "list"]) {
          await show(mode);
          const seen = await evaluate(`[...document.querySelectorAll("#pageView [data-event-id]")].map((e) => ({ title: (e.querySelector(".event-card-title, .day-event-title") || e).textContent.trim(), marked: e.classList.contains("is-conflict"), mark: Boolean(e.querySelector(".conflict-mark")?.getClientRects().length), says: (e.getAttribute("aria-label") || e.innerText).toLowerCase().includes("${word}".toLowerCase()) }))`);
          const expected = mode === "day" ? 2 : 4; // Jour holds Monday only
          if (seen.filter((e) => e.marked).length !== expected) faults.push(`${mode} ${at}: ${seen.filter((e) => e.marked).length} marked`);
          for (const e of seen) if (e.marked !== ["Examen de réseau", "Entretien de stage", "Appel", "Point rapide"].includes(e.title) || e.marked !== e.mark || e.marked !== e.says) faults.push(`${mode} ${at}: ${e.title} ${e.marked}/${e.mark}/${e.says}`);
          // The badge stays whole in its block, and on the phone the header keeps no key cap.
          faults.push(...await evaluate(`[...document.querySelectorAll("#pageView .conflict-mark:not(.is-icon)")].filter((m) => { const r = m.getBoundingClientRect(), box = m.closest("[data-event-id]").getBoundingClientRect(); return m.scrollWidth > m.clientWidth || r.right > box.right + 1; }).map(() => "badge clipped")`).then((list) => list.map((f) => `${mode} ${at}: ${f}`)));
          if (width < 768 && await evaluate(`[...document.querySelectorAll(".topbar kbd")].some((k) => k.getClientRects().length)`)) faults.push(`${mode} ${at}: key cap in the phone header`);
          const wide = await overflow();
          faults.push(...await evaluate(CONTRAST).then((list) => list.map((f) => `${mode} ${at}: ${f}`)), ...(wide.ok ? [] : [`${mode} ${at}: overflow`]));
          await shot(`conflict-${mode}-${at}`);
        }
        await show("month");
        const task = await evaluate(`(() => { const t = [...document.querySelectorAll("#pageView .agenda-task")].find((e) => e.textContent.includes("Rendre la maquette")); const seen = (s) => Boolean(t?.querySelector(s)?.getClientRects().length); return { line: Boolean(t?.getClientRects().length), time: seen("time") }; })()`);
        if (width >= 768 && (!task.line || task.time !== (width >= 1200))) faults.push(`month ${at}: ${JSON.stringify(task)}`);
        await shot(`conflict-month-${at}`);
      }
      await evaluate(`["helvyx-theme", "helvyx-agenda-mode"].forEach((key) => localStorage.removeItem(key)); localStorage.setItem("helvyx-lang", "fr")`);
      await desk();
      sql("DELETE FROM events WHERE uid LIKE 'x_'; DELETE FROM tasks WHERE title = 'Rendre la maquette'");
      record("agenda-conflicts", { ok: !faults.length, count: faults.length, faults: faults.slice(0, 12) });
    });
    if (!only || only === "agenda-cards") {
    await step("agenda-cards-colours", async () => {
      await view("week", "2030-09-09");
      const seen = await evaluate(`(() => {
        const hue = (el) => Number(getComputedStyle(el).getPropertyValue("--hue")), colour = (el) => getComputedStyle(el).backgroundColor;
        const legend = Object.fromEntries([...document.querySelectorAll(".calendar-filter")].map((l) => [l.innerText.trim(), { hue: hue(l), dot: colour(l.querySelector(".dot")) }]));
        const cards = Object.fromEntries([...document.querySelectorAll(".event-card")].map((c) => [c.querySelector(".event-card-title").textContent, { hue: hue(c), dot: colour(c.querySelector(".dot")), ground: colour(c), mark: getComputedStyle(c.querySelector(".dot")).clipPath, says: c.innerText, bold: Number(getComputedStyle(c.querySelector(".event-card-title")).fontWeight), icon: c.querySelector("svg")?.getBoundingClientRect().height || 0 }]));
        const task = [...document.querySelectorAll(".agenda-task")].find((t) => t.innerText.includes("Réserver"));
        return { legend, cards, task: { edge: getComputedStyle(task).borderTopStyle, tick: Boolean(task.querySelector('[role="checkbox"]')), ground: colour(task) } };
      })()`);
      const faults = [];
      const pairs = { Mathématiques: "Cours", "Course à pied": "Sport", Souper: "Famille", "Réunion de projet": "Travail" };
      for (const [title, name] of Object.entries(pairs)) {
        const card = seen.cards[title], entry = seen.legend[name];
        if (!card || !entry || card.dot !== entry.dot) faults.push(`${title}: not the dot of ${name}`);
        if (!card?.says.includes(name)) faults.push(`${title}: does not say ${name}`);
      }
      if (Object.values(seen.cards).some((card) => card.bold < 600 || card.icon > 16)) faults.push("a title is not bold, or an icon is too big");
      const hues = Object.values(seen.legend).map((entry) => entry.hue);
      hues.forEach((a, i) => hues.slice(i + 1).forEach((b) => { const gap = Math.min(Math.abs(a - b), 360 - Math.abs(a - b)); if (gap < 25) faults.push(`hues ${a} and ${b}`); }));
      if (seen.legend.Travail?.hue !== 285) faults.push("a chosen colour moved");
      if (new Set(Object.values(seen.cards).map((card) => card.mark)).size < 5) faults.push("two calendars with one shape");
      if (seen.task.edge !== "dashed" || !seen.task.tick || seen.task.ground !== "rgba(0, 0, 0, 0)" || Object.values(seen.cards).some((card) => card.ground === seen.task.ground)) faults.push("a task looks like an event");
      record("agenda-cards-colours", { ok: !faults.length, faults, hues: Object.fromEntries(Object.entries(seen.legend).map(([name, entry]) => [name, entry.hue])) });
    });
    await step("agenda-cards-late", async () => {
      await view("week");
      const seen = await evaluate(`(() => { const t = [...document.querySelectorAll(".agenda-task")].find((x) => x.innerText.includes("Payer le loyer")); const probe = Object.assign(document.createElement("i"), { style: "color:var(--rub)" }); document.body.append(probe); const rub = getComputedStyle(probe).color; probe.remove(); return { text: t.innerText, red: getComputedStyle(t).color === rub, today: document.querySelectorAll(".agenda-day.is-today").length }; })()`);
      record("agenda-cards-late", { ok: seen.text.includes("à décider") && seen.red && seen.today === 1, ...seen });
    });
    // Any hue can come from a calendar: every text of a card, on each of them.
    for (const theme of ["noir", "blanc"]) await step(`agenda-cards-contrast-${theme}`, async () => {
      await evaluate(`localStorage.setItem("helvyx-theme", "${theme}")`);
      await view("week", "2030-09-09");
      const faults = await evaluate(`(() => { const cards = [...document.querySelectorAll(".event-card")], out = []; for (const soft of [false, true]) for (let hue = 0; hue < 360; hue += 10) { cards.forEach((c, i) => { c.style.setProperty("--hue", (hue + i) % 360); c.classList.toggle("tint", !soft); c.classList.toggle("tint-past", soft); c.style.transition = "none"; if (i === 0) c.querySelector(".event-card-title").style.color = "var(--rub)"; }); for (const fault of ${CONTRAST}) out.push(hue + (soft ? " past " : " ") + fault); } return out; })()`);
      // A dot is a sign, not a text: 3:1 on both tints, and in the filter.
      faults.push(...await evaluate(`(() => { ${COLOURS}
        const card = document.querySelector(".event-card"), filter = document.querySelector(".calendar-filter"), out = [];
        for (let hue = 0; hue < 360; hue += 5) for (const kind of ["tint", "tint-past", "filter"]) {
          const box = kind === "filter" ? filter : card, mark = box.querySelector(".dot");
          box.style.setProperty("--hue", hue); if (box === card) { card.classList.toggle("tint", kind === "tint"); card.classList.toggle("tint-past", kind === "tint-past"); }
          const value = ratio(rgba(getComputedStyle(mark).backgroundColor), rgba(getComputedStyle(box).backgroundColor));
          if (value < 3) out.push("dot " + hue + " " + kind + " " + value.toFixed(2));
        }
        return out; })()`));
      record(`agenda-cards-contrast-${theme}`, { ok: !faults.length, count: faults.length, faults: faults.slice(0, 12) });
      await evaluate(`localStorage.removeItem("helvyx-theme")`);
    });
    }
    if (!only || only === "month") {
    await step("agenda-month-events", async () => {
      await month("2030-06-26");
      const seen = {};
      for (const title of ["Camp", "Voyage", "Fête", "Congé", "Chorale", "Minuit", "<b>R&D</b>", "Rendre le dossier"]) seen[title] = await days(title);
      const expected = { Camp: "06-06 06-07 06-08 06-09 06-10 06-11", Voyage: "06-07 06-08 06-09", Fête: "06-20 06-21", Congé: "06-18", Chorale: "06-04 06-11 06-18 06-25", Minuit: "06-13", "<b>R&D</b>": "06-26", "Rendre le dossier": "06-28" };
      const label = await evaluate(`document.querySelector('[data-day="2030-06-26"]').getAttribute("aria-label")`);
      record("agenda-month-events", { ok: JSON.stringify(seen) === JSON.stringify(expected) && label === "Mercredi 26 juin : 4 événements, 1 échéance", seen, expected, label });
    });
    // An evening that ends after midnight is on both days, and the second says when it ends. Semaine says the same, after the calendar name.
    await step("agenda-month-after-midnight", async () => {
      await month("2030-06-21");
      const cell = await evaluate(`document.querySelector('[data-day="2030-06-21"]').closest("td").querySelector("li button")?.textContent.trim()`);
      await evaluate(`HelvyxUI.setAgendaMode("week")`); await until(`document.querySelector(".agenda-week")`); await sleep(300);
      const week = await evaluate(`[...document.querySelectorAll(".agenda-week .agenda-day")].filter((day) => day.innerText.includes("Fête")).map((day) => day.querySelector(".agenda-day-num").textContent + " " + day.querySelector(".event-card-time").textContent.trim()).join(" | ")`);
      // Three days that end at midnight: the last one is Sunday, not Monday.
      await evaluate("HelvyxUI.shiftAgenda(-1)"); await sleep(900);
      const stage = await evaluate(`[...document.querySelectorAll(".agenda-week .event-card")].filter((card) => card.innerText.includes("Stage")).map((card) => card.querySelector(".event-card-time").textContent.trim()).join(" | ")`);
      record("agenda-month-after-midnight", { stage, ok: stage === "Manuels09:00, jusqu’au dim. 16 juin minuit | ManuelsJusqu’au dim. 16 juin minuit | Manuelsjusqu’à minuit" && cell === "jusqu’à 02:00" && week === "20 Manuels22:00–02:00 | 21 Manuelsjusqu’à 02:00", cell, week });
    });
    await step("agenda-month-more", async () => {
      await month("2030-06-10");
      const more = await evaluate(`(() => { const b = [...document.querySelectorAll("#pageView td li button")].find((e) => e.textContent.startsWith("et ")); b?.scrollIntoView(); b?.click(); return b?.textContent; })()`);
      await until(`document.querySelector(".agenda-title")?.textContent.startsWith("Mercredi")`);
      await sleep(400);
      const day = [await heading(), await pressed()].join(" | ");
      const inView = await evaluate(`(() => { const top = document.querySelector(".agenda-title").getBoundingClientRect().top; return top > 0 && top < innerHeight; })()`);
      record("agenda-month-more", { inView, ok: inView && more === "et 2 autres" && day === "Mercredi 26 juin 2030 | Jour", more, day });
    });
    // A day opens Jour; the browser's Back (the phone's too) returns to the month, on that day. The view kept is Mois.
    await step("agenda-month-back", async () => {
      const seen = [];
      for (const width of [1280, 390]) {
        await size(width, height(width));
        await month("2030-06-10");
        await evaluate(`document.querySelector('[data-day="2030-06-12"]').click()`);
        await until(`document.querySelector(".agenda-back")`); await sleep(400);
        const day = await heading();
        await evaluate(`document.querySelector('.agenda-nav [aria-label="Jour suivant"]').click()`); await sleep(600);
        const next = await heading();
        await evaluate("history.back()");
        await until(`document.activeElement?.dataset.day`);
        seen.push([day, next, await heading(), await evaluate("document.activeElement.dataset.day"), await evaluate("HelvyxUI && location.pathname")].join(" | "));
      }
      await desk();
      await go(`${BASE}/?view=calendar`);
      const kept = await pressed();
      const expected = "Mercredi 12 juin 2030 | Jeudi 13 juin 2030 | Juin 2030 | 2030-06-13 | /";
      record("agenda-month-back", { ok: seen.every((value) => value === expected) && kept === "Mois", seen, expected, kept });
    });
    await step("agenda-month-today", async () => {
      await go(`${BASE}/?view=calendar`);
      const seen = await evaluate(`(() => { const now = new Date(); const b = document.querySelectorAll('#pageView [aria-current="date"]'); return { count: b.length, day: b[0]?.dataset.day, today: now.getFullYear() + "-" + String(now.getMonth() + 1).padStart(2, "0") + "-" + String(now.getDate()).padStart(2, "0"), says: b[0]?.getAttribute("aria-label").includes("aujourd’hui"), first: document.querySelector("#pageView th")?.abbr }; })()`);
      record("agenda-month-today", { ok: seen.count === 1 && seen.day === seen.today && seen.says && seen.first === "lundi", ...seen });
    });
    await step("agenda-month-hidden-calendar", async () => {
      await month("2030-06-26");
      const before = await days("Camp");
      const boxes = `[...document.querySelectorAll(".calendar-filters button, .calendar-filters input")]`;
      await evaluate(`${boxes}.forEach((b) => { if (b.checked || b.getAttribute("aria-pressed") === "true") b.click(); })`); await sleep(900);
      const after = await evaluate(`document.querySelectorAll('#pageView td li button[title="Camp"]').length`);
      const keys = await evaluate(`Object.keys(localStorage).filter((k) => k.includes("calendar")).join()`);
      await evaluate(`Object.keys(localStorage).filter((k) => k.includes("calendar")).forEach((k) => localStorage.removeItem(k))`);
      record("agenda-month-hidden-calendar", { ok: before && after === 0, before, after, keys });
    });
    await step("agenda-month-bar", async () => {
      await month("2030-06-10");
      const seen = await evaluate(`(() => {
        const parts = [...document.querySelectorAll('#pageView td li button[title="Camp"]')].map((b) => ({ box: b.getBoundingClientRect(), ground: getComputedStyle(b).backgroundColor, round: getComputedStyle(b).borderStartStartRadius + " " + getComputedStyle(b).borderEndEndRadius }));
        const [thu, fri, sat, sun, mon, tue] = parts;
        const legend = getComputedStyle(document.querySelector(".calendar-filter .dot")).backgroundColor;
        return { parts: parts.length, joined: [[thu, fri], [fri, sat], [sat, sun], [mon, tue]].every(([a, b]) => a.box.right >= b.box.left && Math.abs(a.box.top - b.box.top) < 1), ends: [thu.round, fri.round, tue.round].join(" | "), one: new Set(parts.map((p) => p.ground)).size, dot: getComputedStyle(document.querySelector('#pageView td li button[title="Camp"] .dot')).backgroundColor === legend };
      })()`);
      await size(390, 844);
      const phone = await evaluate(`(() => { const day = document.querySelector('[data-day="2030-06-07"]'); return [...day.querySelectorAll(".dot")].filter((d) => d.checkVisibility()).length; })()`);
      await desk();
      record("agenda-month-bar", { ok: seen.parts === 6 && seen.joined && /^[1-9]\d*px 0px \| 0px 0px \| 0px [1-9]\d*px$/.test(seen.ends) && seen.one === 1 && seen.dot && phone === 2, ...seen, phone });
    });
    await step("agenda-month-keyboard", async () => {
      await month("2030-05-31");
      const trail = [];
      for (const name of ["ArrowLeft", "ArrowUp", "Home", "End", "PageDown", "PageUp"]) { await key(name); await sleep(name.startsWith("Page") ? 900 : 0); trail.push(await evaluate(`document.activeElement.dataset.day?.slice(5) + (document.querySelectorAll('#pageView [data-day][tabindex="0"]').length === 1 ? "" : "!")`)); }
      await key("Enter"); await until(`document.querySelector(".agenda-back")`); await sleep(300);
      trail.push(await heading());
      const expected = "05-30 05-23 05-20 05-26 06-26 05-26 Dimanche 26 mai 2030";
      record("agenda-month-keyboard", { ok: trail.join(" ") === expected, trail: trail.join(" "), expected });
    });
    await step("agenda-month-clock-change", async () => {
      const faults = [];
      for (const [day, count] of [["2026-03-29", 42], ["2026-10-25", 35], ["2027-02-01", 28]]) {
        await month(day);
        const seen = await evaluate(`[...document.querySelectorAll("#pageView [data-day]")].map((b) => b.dataset.day)`);
        if (seen.length !== count || new Set(seen).size !== count || seen.some((value, index) => (new Date(value + "T12:00:00").getDay() + 6) % 7 !== index % 7)) faults.push(`${day}: ${seen.length} days`);
      }
      // 28 March 2027 lasts 23 hours: an event of that day, stored without an end, is not on the 29th too.
      await month("2027-03-28");
      const short = await days("Rameaux");
      if (short !== "03-28") faults.push(`Rameaux: ${short}`);
      record("agenda-month-clock-change", { ok: !faults.length, faults });
    });
    }
    // Four entries on a day of 36 px (June 26th has six): the dots stay inside it, two pixels from its edges.
    if (!only || only === "month") await step("agenda-month-dots", async () => {
      await size(320, height(320)); await month("2030-06-26");
      const seen = await evaluate(`(() => { const day = document.querySelector('[data-day="2030-06-26"]'), cell = day.closest("td").getBoundingClientRect(); const dots = [...day.querySelectorAll(".dot, .ring-dot")].filter((d) => d.checkVisibility()).map((d) => d.getBoundingClientRect()); return { count: dots.length, before: dots[0].left - cell.left, after: cell.right - dots.at(-1).right, apart: Math.min(...dots.slice(1).map((d, i) => d.left - dots[i].right)), size: dots[0].width }; })()`);
      await desk();
      record("agenda-month-dots", { ok: seen.count === 4 && seen.before >= 2 && seen.after >= 2 && seen.apart >= 2 && seen.size >= 6, ...seen });
    });
    if (!only || only === "day") {
    // The line of the present time never covers a title, and a full day keeps blocks wide enough to read on a small phone.
    await step("agenda-day-now-and-dense", async () => {
      const now = new Date(), midnight = new Date(now).setHours(0, 0, 0, 0);
      const at = (ms) => new Date(ms).toISOString();
      sql(`INSERT INTO events (uid, title, start_at, end_at, all_day, manual) VALUES ('w1', 'En ce moment', '${at(Math.max(midnight, now.getTime() - 900000))}', '${at(now.getTime() + 3600000)}', false, true)`);
      const seen = {};
      for (const width of [320, 1280]) {
        await size(width, height(width));
        await evaluate(`localStorage.setItem("helvyx-agenda-mode", "day")`); await go(`${BASE}/?view=calendar`); await until(`document.querySelector(".day-now")`); await sleep(400);
        // What is painted at each point of the line: the block, never the line, wherever a block is.
        seen[width] = await evaluate(`(() => { const line = document.querySelector(".day-now"); line.scrollIntoView({ block: "center" }); line.style.pointerEvents = "auto"; const r = line.getBoundingClientRect(), y = r.top + 1; const title = [...document.querySelectorAll(".day-event")].find((b) => b.textContent.includes("En ce moment")).getBoundingClientRect(); const over = []; for (let x = Math.ceil(title.left) + 2; x < title.right - 2; x += 3) if (document.elementFromPoint(x, y)?.closest(".day-now")) over.push(x); const label = line.querySelector(".type-meta").getBoundingClientRect(); return { crosses: y > title.top && y < title.bottom, over: over.length, line: !!document.elementFromPoint(r.left + 2, y)?.closest(".day-now"), label: label.width > 20 }; })()`);
      }
      sql("DELETE FROM events WHERE uid = 'w1'");
      const july = (hour, minute) => `'${new Date(2030, 6, 20, hour, minute).toISOString()}'`;
      sql(`INSERT INTO events (uid, title, start_at, end_at, all_day, manual) VALUES ${[...Array(41)].map((_, n) => `('w${n + 2}', 'Séance ${n + 1}', ${july(8 + Math.floor(n / 4), (n % 4) * 15)}, ${july(10 + Math.floor(n / 4), (n % 4) * 15)}, false, true)`).join()}`);
      await size(320, height(320)); await day("2030-07-20");
      const dense = await evaluate(`(async () => { const list = document.querySelector("[data-hours] ul"), blocks = [...list.querySelectorAll(".day-event")]; const room = Math.min(...blocks.map((b) => b.querySelector(".day-event-title").getBoundingClientRect().width)); const last = blocks.reduce((a, b) => (a.getBoundingClientRect().right > b.getBoundingClientRect().right ? a : b)); last.scrollIntoView({ inline: "end", block: "center" }); const r = last.getBoundingClientRect(); const seen = { sideways: list.scrollHeight <= list.clientHeight, narrow: Math.min(...blocks.map((b) => b.getBoundingClientRect().width)), page: document.documentElement.scrollWidth }; const kept = list.scrollLeft; await HelvyxUI.refresh({ quiet: true }); await new Promise((done) => setTimeout(done, 300)); return { kept: kept > 0 && document.querySelector("[data-hours] ul").scrollLeft === kept, count: blocks.length, room, reached: r.right <= innerWidth && r.left >= 0, ...seen }; })()`);
      // Tab from block to block: the focused one is whole, not cut at the side of the list.
      await evaluate(`(() => { const list = document.querySelector("[data-hours] ul"); list.scrollLeft = 0; list.querySelector(".day-event").focus(); })()`);
      const cut = [];
      for (let n = 1; n <= 12; n += 1) {
        for (const type of ["keyDown", "keyUp"]) await send("Input.dispatchKeyEvent", { type, key: "Tab", code: "Tab", windowsVirtualKeyCode: 9 });
        await sleep(150);
        const [visible, whole] = await evaluate(`(() => { const list = document.querySelector("[data-hours] ul").getBoundingClientRect(), box = document.activeElement.closest(".day-event")?.getBoundingClientRect(); return box ? [Math.round(Math.min(box.right, list.right) - Math.max(box.left, list.left)), Math.round(box.width)] : [0, 1]; })()`);
        if (visible < whole) cut.push(`${n}: ${visible}/${whole}`);
      }
      sql("DELETE FROM events WHERE uid LIKE 'w%' AND title LIKE 'Séance %'"); await desk();
      record("agenda-day-now-and-dense", { ok: [320, 1280].every((w) => seen[w].crosses && !seen[w].over && seen[w].line && seen[w].label) && dense.count === 41 && dense.narrow >= 80 && dense.room >= 48 && dense.reached && dense.kept && dense.page <= 320 && dense.sideways && !cut.length, seen, dense, cut });
    });
    await step("agenda-day-hours", async () => {
      await day("2030-07-10");
      const seen = (await blocks()).map((b) => `${b.title} ${b.from}-${b.to} ${b.left}/${b.width}`).join(" | ");
      const above = await evaluate(`document.querySelector(".day-whole").innerText.replace(/\\s+/g, " ")`);
      const expected = "Atelier 9-11 0/33 | Réunion 10-12 33/33 | Point 10.5-10.96 67/33 | Repas 12-13 0/100 | Concert 22-24 0/100";
      // A task with an hour is on the grid and ends at that hour.
      const task = await evaluate(`(() => { const found = [...document.querySelectorAll("[data-hours] .agenda-task")].find((t) => t.innerText.includes("Envoyer la facture")); if (!found) return {}; const grid = found.closest("[data-hours]"), [h, m] = found.querySelector("time").textContent.split(":").map(Number); return { ends: Math.round(((found.closest("li").getBoundingClientRect().bottom - grid.getBoundingClientRect().top) / 56 + Number(grid.dataset.from)) * 10) / 10, due: Math.round((h + m / 60) * 10) / 10 }; })()`);
      record("agenda-day-hours", { task, ok: seen === expected && above.includes("Foire") && task.ends === task.due && !above.includes("Envoyer la facture") && await heading() === "Mercredi 10 juillet 2030", seen, expected, above });
    });
    await step("agenda-day-after-midnight", async () => {
      await day("2030-07-11");
      const seen = (await blocks()).map((b) => `${b.title} ${b.from}-${b.to} ${b.text.includes("jusqu’à 02:00")}`).join(" | ");
      const above = await evaluate(`document.querySelector(".day-whole")?.innerText || ""`);
      await day("2030-07-12");
      const next = (await blocks()).length;
      record("agenda-day-after-midnight", { ok: seen === "Concert 0-2 true | Bref 23.54-24 false" && !above && next === 0, seen, above, next });
    });
    await step("agenda-day-several-days", async () => {
      const seen = [];
      for (const value of ["2030-06-07", "2030-06-08", "2030-06-09"]) { await day(value); const found = (await blocks()).find((b) => b.title === "Voyage"); seen.push(found ? `${found.from}-${found.to}` : await evaluate(`document.querySelector(".day-whole")?.innerText.includes("Voyage") ? "above" : "-"`)); }
      record("agenda-day-several-days", { ok: seen.join(" ") === "9-24 above 0-17", seen });
    });
    await step("agenda-day-navigation", async () => {
      await day("2030-07-31");
      const trail = [];
      const press = async (label) => { await evaluate(`[...document.querySelectorAll(".agenda-nav button")].find((b) => (b.getAttribute("aria-label") || b.textContent) === "${label}").focus()`); await key("Enter"); await sleep(700); trail.push(await heading()); };
      await press("Jour suivant"); await press("Jour suivant"); await press("Jour précédent");
      const focus = await evaluate(`document.activeElement.getAttribute("aria-label")`);
      const line = await evaluate(`!!document.querySelector(".day-now")`);
      await press("Aujourd’hui");
      const now = await evaluate(`(() => { const line = document.querySelector(".day-now"); if (!line) return null; const grid = line.closest("[data-hours]"); const drawn = (line.getBoundingClientRect().top - grid.getBoundingClientRect().top) / 56 + Number(grid.dataset.from); const d = new Date(); return { late: Math.abs(drawn - d.getHours() - d.getMinutes() / 60), seen: line.getBoundingClientRect().top < innerHeight && line.getBoundingClientRect().top > 0 }; })()`);
      record("agenda-day-navigation", { ok: trail.slice(0, 3).join(" | ") === "Jeudi 1 août 2030 | Vendredi 2 août 2030 | Jeudi 1 août 2030" && focus === "Jour précédent" && !line && now?.late < 0.05 && now.seen, trail, focus, line, now });
    });
    // The same event sheet as elsewhere; Back closes it, and Jour is still the view after a reload.
    // Today: beside the hours what is due and what comes next. On the phone what is due is above them, the rest is in the grid. The present time covers no hour.
    await step("agenda-day-beside", async () => {
      const now = new Date(), later = new Date(Math.min(now.getTime() + 60000, new Date(now).setHours(23, 59, 0, 0)));
      sql(`INSERT INTO events (uid, title, start_at, end_at, all_day, manual) VALUES ('n1', 'Tout à l’heure', '${new Date(later.getTime() + 59000).toISOString()}', '${new Date(later.getTime() + 3600000).toISOString()}', false, true)`);
      sql(`INSERT INTO tasks (title, due_at, due_all_day, origin) VALUES ('Sans heure', '${new Date(new Date().setHours(0, 0, 0, 0)).toISOString()}', true, 'manual')`);
      const seen = [];
      for (const width of [1280, 390]) {
        await size(width, height(width));
        await evaluate(`localStorage.setItem("helvyx-agenda-mode", "day")`); await go(`${BASE}/?view=calendar`); await sleep(400);
        seen.push(await evaluate(`(() => { const side = document.querySelector(".day-whole"), grid = document.querySelector("[data-hours]"); const a = side.getBoundingClientRect(), b = grid.getBoundingClientRect(); const label = document.querySelector(".day-now .type-meta").getBoundingClientRect(); return { place: a.left >= b.right ? "beside" : a.bottom <= b.top ? "above" : "?", width: Math.round(a.width), parts: [...side.querySelectorAll("h3")].map((h) => h.textContent).join(), next: [...side.querySelectorAll("section")].at(-1).innerText.includes("Tout à l’heure"), covered: [...grid.querySelectorAll("[aria-hidden] span")].filter((h) => { const r = h.getBoundingClientRect(); return r.bottom - 1 > label.top && r.top + 5 < label.bottom; }).length }; })()`));
      }
      await desk(); sql("DELETE FROM events WHERE uid = 'n1'; DELETE FROM tasks WHERE title = 'Sans heure'");
      record("agenda-day-beside", { ok: seen[0].place === "beside" && seen[0].width >= 300 && seen[0].width <= 360 && seen[1].place === "above" && seen[0].parts === "À rendre ce jour,Ensuite" && seen[0].next && seen[1].parts === "À rendre ce jour" && seen.every((s) => !s.covered), seen });
    });
    await step("agenda-day-sheet-and-view", async () => {
      await size(390, height(390));
      await evaluate(`localStorage.removeItem("helvyx-agenda-mode")`); await go(`${BASE}/?view=calendar`);
      await evaluate(`HelvyxUI.setAgendaMode("day")`); await until(`document.querySelector("[data-hours]")`); await sleep(400);
      const alone = await evaluate(`!document.querySelector(".agenda-back")`);
      await go(`${BASE}/?view=calendar`);
      const kept = await pressed();
      await day("2030-07-10");
      await evaluate(`document.querySelector(".day-event").click()`); await until(`document.querySelector("#eventDialog[open]")`); await sleep(500);
      const title = await evaluate(`document.querySelector("#eventDialogTitle").value`);
      await evaluate("history.back()"); await sleep(700);
      const closed = await evaluate(`!document.querySelector("dialog[open]")`);
      const still = await heading();
      record("agenda-day-sheet-and-view", { ok: alone && kept === "Jour" && title === "Atelier" && closed && still === "Mercredi 10 juillet 2030", alone, kept, title, closed, still });
      await desk();
    });
    }
    if (!only || only === "agenda-look") {
      // UX_LANGS=en draws the same pages in English (one language a run).
      await evaluate(`localStorage.setItem("helvyx-lang", "${picked("UX_LANGS", ["fr"])[0]}")`);
    for (const width of picked("UX_WIDTHS", ["320", "390", "768", "801", "900", "950", "1280", "1920", "2560"]).map(Number)) for (const theme of picked("UX_THEMES", ["noir", "blanc"])) {
      await step(`agenda-month-${width}-${theme}`, async () => {
        await size(width, height(width)); await send("Emulation.setTouchEmulationEnabled", width < 768 ? { enabled: true, maxTouchPoints: 1 } : { enabled: false });
        await evaluate(`localStorage.setItem("helvyx-theme", "${theme}")`);
        await month("2030-06-26");
        const wide = await overflow();
        const across = await evaluate(`document.querySelector(".agenda").getBoundingClientRect().width / document.querySelector(".page-main > main").getBoundingClientRect().width`);
        const faults = [...await evaluate(`${LAYOUT}(${width < 768})`), ...await evaluate(CONTRAST), ...(wide.ok ? [] : [`overflow ${wide.scrollWidth} ${wide.offenders.join(", ")}`])];
        if (width >= 1280 && across < 0.9) faults.push(`only ${Math.round(across * 100)} % of the width`);
        record(`agenda-month-${width}-${theme}`, { ok: !faults.length, faults });
        await shot(`agenda-month-${width}-${theme}`);
      });
      for (const mode of ["week", "list"]) await step(`agenda-${mode}-${width}-${theme}`, async () => {
        const faults = [];
        for (const value of ["", "2030-09-09"]) {
          await view(mode, value);
          const wide = await overflow();
          const across = await evaluate(`document.querySelector(".agenda").getBoundingClientRect().width / document.querySelector(".page-main > main").getBoundingClientRect().width`);
          if (width >= 1280 && across < 0.9) faults.push(`only ${Math.round(across * 100)} % of the width`);
          faults.push(...await evaluate(`${LAYOUT}(${width < 768})`), ...await evaluate(CONTRAST), ...(wide.ok ? [] : [`overflow ${wide.scrollWidth} ${wide.offenders.join(", ")}`]));
          const card = await evaluate(`Math.max(...[...document.querySelectorAll(".agenda-day")].map((d) => d.getBoundingClientRect().width))`);
          if (mode === "list" && card > 800) faults.push(`a day ${Math.round(card)} px wide`);
          faults.push(...await evaluate(`[...document.querySelectorAll(".agenda-day *")].filter((e) => !e.closest(".visually-hidden") && e.getBoundingClientRect().right > e.closest(".agenda-day").getBoundingClientRect().right - 3).map((e) => "wider than its day by " + Math.round(e.getBoundingClientRect().right - e.closest(".agenda-day").getBoundingClientRect().right + 8) + " " + (e.getAttribute("class") || e.tagName).split(" ")[0])`));
          await shot(`agenda-${mode}${value ? "" : "-today"}-${width}-${theme}`);
        }
        record(`agenda-${mode}-${width}-${theme}`, { ok: !faults.length, faults });
      });
      await step(`agenda-day-${width}-${theme}`, async () => {
        const faults = [];
        for (const value of ["2030-07-10", "2030-07-11"]) {
          await day(value);
          const wide = await overflow();
          faults.push(...await evaluate(`${LAYOUT}(${width < 768})`), ...await evaluate(CONTRAST), ...(wide.ok ? [] : [`overflow ${wide.scrollWidth} ${wide.offenders.join(", ")}`]));
          if (value === "2030-07-10") await shot(`agenda-day-${width}-${theme}`);
        }
        await evaluate(`HelvyxUI.setAgendaMode("day")`); await evaluate("HelvyxUI.shiftAgenda(0)"); await sleep(500);
        await shot(`agenda-day-today-${width}-${theme}`);
        record(`agenda-day-${width}-${theme}`, { ok: !faults.length, faults });
      });
    }
    }
    await evaluate(`localStorage.removeItem("helvyx-agenda-mode"); localStorage.setItem("helvyx-lang", "fr")`);
  }

  // ---------- event form: an end earlier than the start is the next day ----------
  if (!only || only === "event-form") {
    const local = (value) => { const d = new Date(value); return `${d.getMonth() + 1}/${d.getDate()} ${String(d.getHours()).padStart(2, "0")}:${String(d.getMinutes()).padStart(2, "0")}`; };
    const stored = async (title) => { const list = await evaluate(`fetch("/api/events?from=2030-08-01T00:00:00Z&to=2030-08-31T00:00:00Z").then((r) => r.json())`); const found = list.find((event) => event.title === title); return found && { id: found.id, span: `${local(found.start_at)} - ${found.end_at ? local(found.end_at) : ""}` }; };
    const set = (values) => evaluate(`(() => { const form = document.querySelector("#eventDialog form"); for (const [name, value] of Object.entries(${JSON.stringify(values)})) { form.elements[name].value = value; form.elements[name].dispatchEvent(new Event("input", { bubbles: true })); } })()`);
    const hint = () => evaluate(`document.querySelector("#eventEndDay")?.textContent`);
    const save = async () => { await evaluate(`document.querySelector('#eventDialog [type="submit"]').click()`); await sleep(900); };
    const edit = async (id) => { await evaluate(`HelvyxUI.openEventDialog(${id})`); await until(`document.querySelector("#eventDialog[open]")`); await sleep(400); };
    for (const width of picked("UX_WIDTHS", ["390", "1280"]).map(Number)) {
      await step(`event-form-${width}`, async () => {
        await size(width, height(width)); await go(`${BASE}/`); await login(); await go(`${BASE}/?view=calendar`);
        const seen = {};
        const night = `Soirée ${width}`;
        await edit("null");
        await set({ title: night, date: "2030-08-10", start: "22:00", end: "02:00" });
        seen.says = await hint();
        await save();
        const made = await stored(night);
        seen.created = made?.span;
        await edit(made.id);
        seen.opened = await hint();
        await set({ title: `${night} b` }); await save();
        seen.kept = (await stored(`${night} b`))?.span;
        await edit(made.id);
        await set({ end: "23:30" });
        seen.sameDay = await hint();
        await save();
        seen.shortened = (await stored(`${night} b`))?.span;
        await edit(made.id);
        await set({ end: "01:00" }); await save();
        seen.lengthened = (await stored(`${night} b`))?.span;
        // Three days: saving another field keeps the last day.
        const trip = await evaluate(`fetch("/api/events", { method: "POST", headers: { "Content-Type": "application/json" }, body: JSON.stringify({ title: "Trajet ${width}", start_at: new Date(2030, 7, 20, 9).toISOString(), end_at: new Date(2030, 7, 22, 17).toISOString() }) }).then((r) => r.json())`);
        await go(`${BASE}/?view=calendar`);
        await edit(trip.id); seen.trip = await hint();
        await set({ location: "Gare" }); await save();
        seen.tripKept = (await stored(`Trajet ${width}`))?.span;
        // The words of the error are on screen, wherever the form was scrolled.
        await edit(trip.id);
        await set({ title: "" });
        await evaluate(`document.querySelectorAll("#eventDialog, #eventDialog *").forEach((el) => { el.scrollTop = 0; })`);
        await save();
        seen.error = await evaluate(`(() => { const box = document.querySelector("#eventDialog #editorError"); const words = document.createRange(); words.selectNodeContents(box); const r = words.getBoundingClientRect(); const top = document.elementFromPoint(r.left + 5, r.top + r.height / 2); return box.textContent + (box.contains(top) ? " (on screen)" : " (hidden)"); })()`);
        await evaluate(`(() => { const d = document.querySelector("#eventDialog"); delete d.querySelector("form").dataset.dirty; d.close(); })()`);
        const expected = { says: "Finit le lendemain, dimanche 11 août.", created: "8/10 22:00 - 8/11 02:00", opened: "Finit le lendemain, dimanche 11 août.", kept: "8/10 22:00 - 8/11 02:00", sameDay: "", shortened: "8/10 22:00 - 8/10 23:30", lengthened: "8/10 22:00 - 8/11 01:00", trip: "Finit le jeudi 22 août.", tripKept: "8/20 09:00 - 8/22 17:00", error: "Donne un titre à l’événement. (on screen)" };
        record(`event-form-${width}`, { ok: Object.keys(expected).every((name) => seen[name] === expected[name]), wrong: Object.keys(expected).filter((name) => seen[name] !== expected[name]).map((name) => [name, seen[name], expected[name]]) });
      });
    }
  }

  // A synced event without a category: the sentence is in one language.
  if (!only || only === "event-form") await step("event-form-synced", async () => {
    await login(); await evaluate(`localStorage.setItem("helvyx-lang", "en")`); await go(`${BASE}/?view=calendar`);
    sql("UPDATE events SET category = NULL WHERE uid = 'e1'");
    await evaluate(`fetch("/api/events?from=" + new Date(Date.now() - 864e5).toISOString() + "&to=" + new Date(Date.now() + 2 * 864e5).toISOString()).then((r) => r.json()).then((list) => HelvyxUI.openEventDialog(list.find((event) => event.title === "Cours réseau").id))`);
    await until('document.querySelector("#eventDialog[open]")');
    const says = await evaluate(`document.querySelector("#eventDialog .field-hint").textContent`);
    await evaluate(`document.querySelector("#eventDialog").close()`);
    sql("UPDATE events SET category = 'Études' WHERE uid = 'e1'");
    await evaluate(`localStorage.setItem("helvyx-lang", "fr")`);
    record("event-form-synced", { ok: says.includes("(calendar)") && !says.includes("calendrier"), says });
  });

  // ---------- one panel for events and tasks, tasks in the Agenda, settings of each kind ----------
  if (!only || only === "create-panel") {
    const press = (selector) => evaluate(`(() => { const el = document.querySelector(${JSON.stringify(selector)}); el?.click(); return Boolean(el); })()`);
    const type = (values) => evaluate(`(() => { const form = document.querySelector("#eventDialog form"); for (const [name, value] of Object.entries(${JSON.stringify(values)})) { const field = form.elements[name]; field.value = value; field.dispatchEvent(new Event("input", { bubbles: true })); } })()`);
    // The server reads the title: its answer is waited for.
    const answers = () => evaluate(`performance.getEntriesByType("resource").filter((entry) => entry.name.endsWith("/api/quick-add/preview")).length`);
    const put = async (values) => {
      const before = await answers();
      await type(values);
      if (values.title) { await until(`performance.getEntriesByType("resource").filter((entry) => entry.name.endsWith("/api/quick-add/preview")).length > ${before}`); await sleep(100); }
    };
    const read = (...names) => evaluate(`(() => { const form = document.querySelector("#eventDialog form"); return ${JSON.stringify(names)}.map((name) => form.elements[name].value); })()`);
    const chips = () => evaluate(`[...document.querySelectorAll('#eventDialog [data-reminder][aria-pressed="true"]')].map((chip) => chip.innerText.trim()).join(", ")`);
    const small = (scope) => evaluate(`[...document.querySelectorAll(${JSON.stringify(scope)})].filter((el) => { const r = el.getBoundingClientRect(); return r.width && (r.height < 43.5 || r.width < 43.5); }).map((el) => el.outerHTML.slice(0, 90))`);
    const wide = () => evaluate(`document.documentElement.scrollWidth > innerWidth || (document.querySelector("dialog[open] .sheet-body")?.scrollWidth || 0) > (document.querySelector("dialog[open] .sheet-body")?.clientWidth || 0)`);
    const get = (path) => evaluate(`fetch("${path}").then((r) => r.json())`);
    for (const width of picked("UX_WIDTHS", ["390", "1280"]).map(Number)) {
      await step(`create-panel-${width}`, async () => {
        await size(width, height(width)); await go(`${BASE}/`); await login(); await go(`${BASE}/?view=calendar`);
        const faults = [];
        const same = (what, seen, wanted) => { if (JSON.stringify(seen) !== JSON.stringify(wanted)) faults.push([what, seen, wanted]); };
        // The quick line of Today: once the task is saved the line is empty, keeps the focus, and the task is on the page.
        await go(`${BASE}/?view=today`);
        await evaluate(`(() => { const line = document.querySelector("#quickLineText"); line.focus(); line.value = "Ligne ${width} aujourd'hui 23h"; line.form.requestSubmit(); })()`);
        await until('document.querySelector("#eventDialog[open]")');
        await evaluate(`document.querySelector("#eventDialog form").requestSubmit()`);
        await until(`document.querySelector("#pageView").innerText.includes("Ligne ${width}") && document.querySelector("#quickLineText").value === "" && document.activeElement?.id === "quickLineText"`);
        await evaluate(`fetch("/api/tasks").then((r) => r.json()).then((tasks) => Promise.all(tasks.filter((task) => task.title.startsWith("Ligne ")).map((task) => fetch("/api/tasks/" + task.id, { method: "DELETE" })))).then(() => 0)`); // the month below shows few tasks per day
        await go(`${BASE}/?view=calendar`);
        await evaluate("HelvyxUI.openEventDialog(null)");
        await until('document.querySelector("#eventDialog[open]")');
        await sleep(400);
        await put({ title: `Stage ${width}`, date: "2030-08-12", start: "17:00", end_date: "2030-08-14", end: "08:00", description: "Dossier", location: "Gare" });
        await press('#eventDialog .reminder-other summary');
        await press('#eventDialog [data-reminder-add]');
        await press('#eventDialog [data-reminder="10"]');
        await press('#eventDialog [name="rrule"][value="FREQ=YEARLY"]');
        await shot(`create-panel-event-${width}`);
        await evaluate(`document.querySelector("#eventDialog .reminder-field").scrollIntoView({ block: "start" })`); await sleep(200);
        await shot(`create-panel-reminders-${width}`);
        same("chips", await chips(), "10 min avant, 45 min avant");
        same("small targets", await small("#eventDialog :is(.kind-switch label, .reminder-field button, .reminder-field label, .reminder-field [type=number], .reminder-field summary, .event-span input, .pick-chip, .pick-search input)"), []);
        same("too wide", await wide(), false);
        await press('#eventDialog [name="kind"][value="task"]');
        await sleep(200);
        await shot(`create-panel-task-${width}`);
        same("shared values", await read("title", "due_date", "due_time", "description"), [`Stage ${width}`, "2030-08-12", "17:00", "Dossier"]);
        same("event fields are hidden", await evaluate(`document.querySelector('#eventDialog [name="location"]').getClientRects().length`), 0);
        await put({ title: `Stage bis ${width}` });
        await press('#eventDialog [name="kind"][value="event"]');
        same("kept while hidden", await read("title", "date", "start", "end_date", "end", "location"), [`Stage bis ${width}`, "2030-08-12", "17:00", "2030-08-14", "08:00", "Gare"]);
        await press('#eventDialog [data-reminder="none"]');
        same("no reminder", await chips(), "Aucun rappel");
        // The list of notes and documents, with the keyboard alone.
        await until('document.querySelector("#eventDialog .pick-search input")');
        const keys = (...pressed) => evaluate(`(() => { const field = document.querySelector("#eventDialog .pick-search input"); field.focus(); for (const key of ${JSON.stringify(pressed)}) field.dispatchEvent(new KeyboardEvent("keydown", { key, bubbles: true, cancelable: true })); })()`);
        await keys("ArrowDown"); await sleep(200);
        await evaluate(`document.querySelector("#eventDialog .pick-search").scrollIntoView({ block: "center" })`); await sleep(400);
        await shot(`create-panel-links-${width}`);
        same("small options", await small("#eventDialog [role=option]"), []);
        await keys("Escape");
        same("Escape closes the list only", await evaluate(`[document.querySelector("#eventDialog").open, document.querySelector("#linkOptions").hidden]`), [true, true]);
        await keys("ArrowDown", "Enter");
        same("picked", await evaluate(`document.querySelectorAll("#eventDialog .link-chip").length`), 1);
        await put({ url: "javascript:alert(1)" });
        await press('#eventDialog [type="submit"]'); await sleep(300);
        same("bad link", await evaluate(`document.querySelector("#editorError").textContent`), "Le lien doit commencer par https:// ou http://.");
        await put({ url: "https://meet.example.org/x" });
        await press('#eventDialog [type="submit"]');
        await until('!document.querySelector("#eventDialog[open]")');
        const made = (await get("/api/events?from=2030-08-01T00:00:00Z&to=2030-08-31T00:00:00Z")).find((event) => event.title === `Stage bis ${width}`);
        same("saved", [made?.rrule, made?.reminders, made?.url, made?.location, new Date(made?.end_at).getHours()], ["FREQ=YEARLY", [], "https://meet.example.org/x", "Gare", 8]);

        // The title of an event is a sentence, as the one of a task: read while it is typed, saved without the words that were read.
        const day = (days) => evaluate(`(() => { const d = new Date(); d.setDate(d.getDate() + ${days}); return [d.getFullYear(), d.getMonth() + 1, d.getDate()].map((n) => String(n).padStart(2, "0")).join("-"); })()`);
        const [tomorrow, later] = [await day(1), await day(3)];
        const when = () => read("date", "start", "end_date", "end");
        const preview = () => evaluate(`document.querySelector("#quickPreview").innerText.replace(/\\s+/g, " ")`);
        const openNew = async () => { await go(`${BASE}/?view=calendar`); await evaluate("HelvyxUI.openEventDialog(null)"); await until('document.querySelector("#eventDialog[open]")'); };
        const enter = (more = "") => evaluate(`document.querySelector("#eventDialogTitle").dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true, cancelable: true ${more} }))`);
        const events = () => evaluate(`fetch("/api/events?from=" + new Date(Date.now() - 864e5).toISOString() + "&to=" + new Date(Date.now() + 9 * 864e5).toISOString()).then((r) => r.json())`);
        const saved = async (title) => { await until('!document.querySelector("#eventDialog[open]")'); const found = (await events()).find((event) => event.title === title); const at = (value) => evaluate(`(() => { const d = new Date("${value}"); return [d.getDate(), d.getHours(), d.getMinutes()].join(" "); })()`); return found && [await at(found.start_at), await at(found.end_at), found.rrule || ""]; };
        await openNew();
        const first = await when();
        await put({ title: `Déjeuner ${width}a avec Léa demain de 12h30 à 13h30` });
        same("event title read", await when(), [tomorrow, "12:30", tomorrow, "13:30"]);
        const said = await preview();
        same("event preview", [`Déjeuner ${width}a avec Léa`, "12:30", "13:30"].every((part) => said.includes(part)) && !/demain/.test(said), true);
        await shot(`create-panel-title-${width}`);
        await put({ title: `Déjeuner ${width}a` });
        same("back to the first hours", await when(), first);
        await put({ title: `Fête ${width}a demain 22h à 2h` });
        same("ends the next day", await when(), [tomorrow, "22:00", await day(2), "02:00"]);
        await put({ title: `Lunch ${width}a with Sam tomorrow 12:30 to 13:30` });
        await enter(", isComposing: true"); await enter(", repeat: true"); await sleep(200);
        same("Enter waits for the input method", await evaluate(`document.querySelector("#eventDialog").open && document.activeElement.id`), "eventDialogTitle");
        await enter();
        const number = (iso) => Number(iso.slice(-2));
        same("event saved with Enter", await saved(`Lunch ${width}a with Sam`), [`${number(tomorrow)} 12 30`, `${number(tomorrow)} 13 30`, ""]);
        await openNew();
        await put({ date: later });
        await put({ title: `Main ${width}a demain 12h30` });
        same("the day picked by hand wins", await when(), [later, "12:30", later, "13:30"]);
        await press('#eventDialog [data-duration="120"]');
        await put({ title: `Main ${width}a demain de 12h30 à 13h30` });
        same("the duration picked by hand wins", await when(), [later, "12:30", later, "14:30"]);
        // Typed as a task, saved as an event, and the title is read again after the switch.
        await openNew();
        await put({ title: `Visite ${width}a #labo !2 demain` });
        const kept = await preview();
        same("an event keeps the words of a tag and a level in its title", [kept.includes(`Visite ${width}a #labo !2`), /Importante/.test(kept)], [true, false]);
        await press('#eventDialog [name="kind"][value="task"]');
        await put({ title: `Bascule ${width}a demain de 12h30 à 15h` });
        await press('#eventDialog [name="kind"][value="event"]');
        same("after the switch", await when(), [tomorrow, "12:30", tomorrow, "15:00"]);
        await enter();
        same("switched title is clean", await saved(`Bascule ${width}a`), [`${number(tomorrow)} 12 30`, `${number(tomorrow)} 15 0`, ""]);
        await openNew();
        await put({ title: `Sport ${width}a du lundi au vendredi 18h` });
        await enter();
        same("repeat read", (await saved(`Sport ${width}a`))?.[2], "FREQ=WEEKLY;BYDAY=MO,TU,WE,TH,FR");
        // A repeat that does not fall on the saved day is not saved: its words stay in the title, and no chip says it. 5 May 2031 is a Monday.
        const repeatCase = async (what, typed, wanted, act) => {
          await openNew();
          await put({ title: typed });
          await act?.();
          const shown = await evaluate(`[document.querySelector("#quickPreview .is-title").innerText.trim(), [...document.querySelectorAll("#quickPreview .preview-chip:not(.is-title)")].some((chip) => /tous les|chaque/.test(chip.innerText))]`);
          await enter(); await until('!document.querySelector("#eventDialog[open]")');
          const [title, date, rrule, chip] = wanted;
          const found = (await get(`/api/events?from=${date}T00:00:00Z&to=${date}T23:59:59Z`)).filter((event) => event.title.includes(`${width}r`));
          same(what, [shown, found.map((event) => [event.title, event.rrule || ""])], [[title, chip], [[title, rrule]]]);
          for (const event of found) await evaluate(`fetch("/api/events/${event.id}", { method: "DELETE" }).then(() => 0)`);
        };
        const pickDay = (date) => () => put({ date });
        const pickRepeat = (rule) => evaluate(`document.querySelector('#eventDialog label:has([name="rrule"][value="${rule}"])').click()`);
        const [weekly, monthly] = [`Sport ${width}r tous les lundis 18h`, `Loyer ${width}r le 12 du mois 18h`];
        await repeatCase("weekly, another weekday picked", weekly, [`Sport ${width}r tous les lundis`, "2031-05-07", "", false], pickDay("2031-05-07"));
        await repeatCase("weekly, the same weekday picked", weekly, [`Sport ${width}r`, "2031-05-05", "FREQ=WEEKLY", true], pickDay("2031-05-05"));
        await repeatCase("weekly, another day, then the right one", weekly, [`Sport ${width}r`, "2031-05-05", "FREQ=WEEKLY", true], async () => { await put({ date: "2031-05-07" }); await put({ date: "2031-05-05" }); });
        await repeatCase("weekly, another date in the title", `Sport ${width}r 7 mai 2031 tous les lundis 18h`, [`Sport ${width}r tous les lundis`, "2031-05-07", "", false]);
        await repeatCase("weekly, its own date in the title", `Sport ${width}r 5 mai 2031 tous les lundis 18h`, [`Sport ${width}r`, "2031-05-05", "FREQ=WEEKLY", true]);
        await repeatCase("several weekdays, one of them picked", `Stand ${width}r du lundi au vendredi 18h`, [`Stand ${width}r`, "2031-05-07", "FREQ=WEEKLY;BYDAY=MO,TU,WE,TH,FR", false], pickDay("2031-05-07"));
        await repeatCase("monthly, another day picked", monthly, [`Loyer ${width}r le 12 du mois`, "2031-05-20", "", false], pickDay("2031-05-20"));
        await repeatCase("monthly, the same day picked", monthly, [`Loyer ${width}r`, "2031-05-12", "FREQ=MONTHLY", true], pickDay("2031-05-12"));
        await repeatCase("monthly, another date in the title", `Loyer ${width}r 3 mars 2031 le 12 du mois 18h`, [`Loyer ${width}r le 12 du mois`, "2031-03-03", "", false]);
        await repeatCase("a repeat picked by hand", weekly, [`Sport ${width}r tous les lundis`, "2031-05-07", "FREQ=DAILY", false], async () => { await put({ date: "2031-05-07" }); await pickRepeat("FREQ=DAILY"); });
        await repeatCase("the repeat of the title picked by hand", weekly, [`Sport ${width}r`, "2031-05-05", "FREQ=WEEKLY", true], async () => { await put({ date: "2031-05-05" }); await pickRepeat("FREQ=WEEKLY"); });
        // The server answers the 30th for "the 31st" in a month of 30 days: here April, whatever the month of the test.
        await repeatCase("the 31st in a month of 30 days", `Revue ${width}r`, [`Revue ${width}r le 31 du mois`, "2031-04-30", "", false], async () => {
          await evaluate(`(() => { const real = window.fetch; window.fetch = async (url, options) => { const answer = await real(url, options); return String(url).endsWith("/api/quick-add/preview") ? new Response(JSON.stringify({ ...(await answer.json()), date: "2031-04-30" }), { headers: { "Content-Type": "application/json" } }) : answer; }; })()`);
          await put({ title: `Revue ${width}r le 31 du mois 14h-15h` });
        });

        // The answers of the server come late: each one waits as long as the page says, for its own words.
        const slow = (rules) => evaluate(`(() => { window.askFetch ||= window.fetch; window.asked = []; window.fetch = async (url, options) => {
          if (!String(url).endsWith("/api/quick-add/preview")) return askFetch(url, options);
          const { text } = JSON.parse(options.body);
          const answer = await askFetch(url, options);
          await new Promise((done) => setTimeout(done, (${JSON.stringify(rules)}).find(([words]) => text.includes(words))[1]));
          asked.push(text);
          return answer;
        }; })()`);
        const openTask = async () => { await go(`${BASE}/?view=calendar`); await evaluate("HelvyxUI.openTaskComposer()"); await until('document.querySelector("#eventDialog[open]")'); };
        const shownKind = () => evaluate(`[document.querySelector("#eventDialog").dataset.kind, document.querySelector('#eventDialog [name="kind"]:checked').value].join()`);
        const taskNamed = async (title) => (await get("/api/tasks?view=all")).find((task) => task.title === title);
        const drop = async (task) => { if (task) await evaluate(`fetch("/api/tasks/${task.id}", { method: "DELETE" }).then(() => 0)`); };
        await openTask(); await slow([["", 1200]]);
        // Typed inside the page: a busy machine makes no pause between two keys.
        await evaluate(`(async () => { const title = document.querySelector("#eventDialogTitle"); for (const words of ["Vite", "Vite ${width}", "Vite ${width} dem", "Vite ${width} demain"]) { title.value = words; title.dispatchEvent(new Event("input", { bubbles: true })); await new Promise((done) => setTimeout(done, 30)); } })()`);
        await enter(); await enter();
        same("Enter waits for the answer", [await evaluate(`document.querySelector("#eventDialog").open`), Boolean(await taskNamed(`Vite ${width} demain`))], [true, false]);
        await until('!document.querySelector("#eventDialog[open]")');
        const quick = (await get("/api/tasks?view=all")).filter((task) => task.title.startsWith("Vite"));
        same("fast typing then Enter", [quick.map((task) => task.title), await evaluate(`new Date(${JSON.stringify(quick[0]?.due_at)}).toDateString() === new Date("${tomorrow}T12:00").toDateString()`), await evaluate("asked")], [[`Vite ${width}`], true, [`Vite ${width} demain`]]);
        for (const task of quick) await drop(task);
        // An older answer that arrives last changes nothing.
        await openTask(); await slow([["demain", 1500], ["dans 3 jours", 50]]);
        await type({ title: `Tard ${width} demain` }); await sleep(400);
        await type({ title: `Tard ${width} dans 3 jours` });
        await until("asked.length === 1");
        await sleep(100);
        same("the newer answer", await read("due_date"), [later]);
        await until("asked.length === 2"); await sleep(100);
        same("the older answer changes nothing", [await evaluate("asked"), await read("title", "due_date")], [[`Tard ${width} dans 3 jours`, `Tard ${width} demain`], [`Tard ${width} dans 3 jours`, later]]);
        // Picked by hand while the answer is on its way, then more typing.
        await openTask(); await slow([["", 700]]);
        await type({ title: `Main ${width} demain 9h !1` }); await sleep(300);
        await type({ due_date: "2031-05-06" });
        await until("asked.length === 1"); await sleep(100);
        same("a late answer leaves the date picked by hand", await read("due_date", "due_time"), ["2031-05-06", "09:00"]);
        await type({ title: `Main ${width} demain 9h !1 encore` });
        await until("asked.length === 2"); await sleep(100);
        same("so does more typing", [await read("due_date", "due_time"), await evaluate(`document.querySelector('#eventDialog [name="priority"]:checked').value`)], [["2031-05-06", "09:00"], "3"]);
        // Only what is picked by hand wins: the hour typed is still saved, and the words that a pick overrides stay in the title.
        const kinds = async (title) => { const task = await taskNamed(title); await drop(task); return task && [await evaluate(`(() => { const d = new Date("${task.due_at}"); return [d.getFullYear(), d.getMonth() + 1, d.getDate(), d.getHours(), d.getMinutes()].join(" "); })()`), task.priority]; };
        const closed = () => until('!document.querySelector("#eventDialog[open]")');
        await openTask(); await slow([["", 0]]);
        await type({ due_date: "2031-05-06" });
        await put({ title: `Dentiste ${width} 14h` });
        same("the hour typed after a date picked by hand", await read("due_date", "due_time"), ["2031-05-06", "14:00"]);
        await enter(); await closed();
        same("saved with both", await kinds(`Dentiste ${width}`), ["2031 5 6 14 0", 0]);
        await openTask();
        await put({ title: `Rapport ${width} demain 9h !1` });
        await type({ due_date: "2031-05-06", due_time: "10:30" });
        await press('#eventDialog [name="priority"][value="1"]');
        const held = await preview();
        same("the preview says what was picked and keeps the words", [held.includes(`Rapport ${width} demain 9h !1`), held.includes("10:30"), held.includes("Basse"), held.includes("Très importante")], [true, true, true, false]);
        await enter(); await closed();
        same("saved as shown", await kinds(`Rapport ${width} demain 9h !1`), ["2031 5 6 10 30", 1]);
        await openTask();
        await put({ title: `Trajet ${width} demain 14h-16h` });
        await press('#eventDialog [name="kind"][value="task"]');
        await type({ due_date: tomorrow, due_time: "15:00" });
        same("a range whose start is picked again stays whole", (await preview()).includes(`Trajet ${width} 14h-16h`) && !/demain|jusqu/.test((await preview()).split("·")[0]), true);
        await openNew();
        await put({ date: later });
        await put({ title: `Oral ${width}a demain 12h30` });
        await enter();
        same("an event keeps them too", await saved(`Oral ${width}a demain`), [`${number(later)} 12 30`, `${number(later)} 13 30`, ""]);
        // A range of hours is an event, back to a task without it; never against a choice made by hand.
        await openTask(); await slow([["", 0]]);
        await put({ title: `Plage ${width}a demain 14h-16h` });
        same("a range is an event", [await shownKind(), await when()], ["event,event", [tomorrow, "14:00", tomorrow, "16:00"]]);
        await shot(`create-panel-range-${width}`);
        await put({ title: `Plage ${width}a demain 14h` });
        same("no range, a task again", [await shownKind(), await read("due_date", "due_time")], ["task,task", [tomorrow, "14:00"]]);
        await press('#eventDialog [name="kind"][value="event"]'); await press('#eventDialog [name="kind"][value="task"]');
        await put({ title: `Plage ${width}a demain 14h-16h` });
        same("Task chosen by hand stays", [await shownKind(), await read("due_date", "due_time")], ["task,task", [tomorrow, "14:00"]]);
        const told = `Plage ${width}a (jusqu’à 16 h)`;
        same("its title says the end", (await preview()).includes(told), true);
        await enter(); await until('!document.querySelector("#eventDialog[open]")');
        const ranged = await taskNamed(told);
        same("saved with the end", Boolean(ranged), true);
        await drop(ranged);
        // An end that makes no event by itself is the one of the next day, once the panel is on Event.
        await openTask();
        await put({ title: `Garde ${width}a demain 17h-1h` });
        same("17h-1h is a task by itself", [await shownKind(), await read("due_date", "due_time")], ["task,task", [tomorrow, "17:00"]]);
        same("17h-1h as a task: its title says the end", (await preview()).includes(`Garde ${width}a (jusqu’à 1 h)`), true);
        await press('#eventDialog [name="kind"][value="event"]');
        same("17h-1h, Event picked by hand", await when(), [tomorrow, "17:00", await day(2), "01:00"]);
        await enter();
        same("17h-1h saved", await saved(`Garde ${width}a`), [`${number(tomorrow)} 17 0`, `${number(await day(2))} 1 0`, ""]);
        await openNew();
        await put({ title: `Revue ${width}a demain 14h-13h` });
        same("14h-13h, opened as Event", await when(), [tomorrow, "14:00", await day(2), "13:00"]);
        await enter();
        same("14h-13h saved", await saved(`Revue ${width}a`), [`${number(tomorrow)} 14 0`, `${number(await day(2))} 13 0`, ""]);
        // The type already shown, picked by hand all the same: with a click on its label, then with Alt+2.
        for (const [how, pick] of [["click", `document.querySelector('#eventDialog label:has([name="kind"][value="task"])').click()`], ["Alt+2", `document.querySelector("#eventDialogTitle").dispatchEvent(new KeyboardEvent("keydown", { code: "Digit2", key: "2", altKey: true, bubbles: true, cancelable: true }))`]]) {
          await openTask();
          await evaluate(`(${pick}, 0)`);
          await put({ title: `Plage ${width}a demain 14h-16h` });
          same(`Task already shown, picked with ${how}`, await shownKind(), "task,task");
        }
        await openTask();
        await put({ title: `Visit ${width}a #lab !2 urgent demain 9h` });
        await press('#eventDialog [name="kind"][value="event"]');
        same("Event picked after the reading", (await preview()).includes(`Visit ${width}a #lab !2 urgent`), true);
        await enter();
        same("saved with every word", await saved(`Visit ${width}a #lab !2 urgent`), [`${number(tomorrow)} 9 0`, `${number(tomorrow)} 10 0`, ""]);
        await openTask();
        await type({ description: "À la main" });
        await put({ title: `Plage ${width}a demain 14h-16h` });
        same("another field typed by hand: the type stays", await shownKind(), "task,task");
        await openTask();
        await type({ title: `Plage ${width}a demain 14h-16h` });
        await enter();
        same("a range saved at once with Enter", await saved(`Plage ${width}a`), [`${number(tomorrow)} 14 0`, `${number(tomorrow)} 16 0`, ""]);
        // Closed while Enter waits: nothing is saved.
        await openTask(); await slow([["", 600]]);
        await type({ title: `Fermé ${width}` }); await enter();
        await evaluate(`document.querySelector("#eventDialog").close()`); await sleep(1000);
        same("closed while waiting", Boolean(await taskNamed(`Fermé ${width}`)), false);
        // No server: the words stay and the panel says it, then saves once the server is back.
        await openTask();
        const before = refused; refused = /\b401\b|ERR_INTERNET_DISCONNECTED/; // cut on purpose
        const offline = (cut) => send("Network.emulateNetworkConditions", { offline: cut, latency: 0, downloadThroughput: -1, uploadThroughput: -1 });
        await offline(true);
        try {
          await type({ title: `Coupé ${width} demain`, description: "Reste" });
          await until(`document.querySelector("#quickPreview .form-error")?.textContent.startsWith("Le serveur Helvyx ne répond pas")`);
          await enter();
          await until(`document.querySelector("#editorError").textContent.startsWith("Le serveur Helvyx ne répond pas")`);
          same("nothing typed is lost", [await evaluate(`document.querySelector("#eventDialog").open`), await read("title", "description")], [true, [`Coupé ${width} demain`, "Reste"]]);
          await shot(`create-panel-offline-${width}`);
          const said = () => evaluate(`document.querySelector("#quickPreview").textContent.startsWith("Le serveur Helvyx ne répond pas")`);
          await press('#eventDialog [name="kind"][value="event"]');
          const onEvent = await said();
          await press('#eventDialog [name="kind"][value="task"]');
          same("a change of type keeps the error", [onEvent, await said()], [true, true]);
        } finally { await offline(false); }
        await sleep(200); refused = before;
        await enter();
        await until('!document.querySelector("#eventDialog[open]")');
        const back = await taskNamed(`Coupé ${width}`);
        same("saved once the server is back", back?.description, "Reste");
        await drop(back);
        const hub = (await get("/api/categories")).map((category) => category.name);
        await openNew();
        same("categories of the hub only", (await evaluate(`[...document.querySelectorAll("#eventDialog [data-category]")].map((chip) => chip.dataset.category)`)).filter((name) => !hub.includes(name)), []);
        await evaluate(`document.querySelector("#eventDialog").close()`);
        for (const event of (await events()).filter((event) => event.title.includes(`${width}a`))) await evaluate(`fetch("/api/events/${event.id}", { method: "DELETE" }).then(() => 0)`); // the views below count their own

        // A task ticked in the Agenda: at once, put back when the server refuses, then for good.
        const id = await evaluate(`fetch("/api/tasks", { method: "POST", headers: { "Content-Type": "application/json" }, body: JSON.stringify({ title: "Cocher ${width}", due_at: new Date(new Date().setHours(23, 30, 0, 0)).toISOString() }) }).then((r) => r.json()).then((t) => t.id)`);
        const tick = `#pageView [data-agenda-tick="${id}"]`;
        const checked = () => evaluate(`document.querySelector('${tick}')?.getAttribute("aria-checked")`);
        for (const mode of ["month", "week", "day", "list"]) {
          await evaluate(`localStorage.setItem("helvyx-agenda-mode", "${mode}")`); await go(`${BASE}/?view=calendar`); await sleep(500);
          same(`task in ${mode}`, await evaluate(`(() => { const t = document.querySelector('${tick}')?.closest(".agenda-task"); return t && getComputedStyle(t).borderTopStyle; })()`), mode === "month" && width < 801 ? await evaluate(`document.querySelector('${tick}') ? "dashed" : null`) : "dashed");
          same(`too wide in ${mode}`, await wide(), false);
          await shot(`create-panel-${mode}-${width}`);
        }
        await evaluate(`window.realFetch = fetch; window.fetch = (url, options) => String(url).includes("/action") ? new Promise((done) => setTimeout(() => done(new Response(JSON.stringify({ error: "refusé" }), { status: 500, headers: { "Content-Type": "application/json" } })), 400)) : realFetch(url, options)`);
        same("at once", await evaluate(`(() => { document.querySelector('${tick}').click(); return document.querySelector('${tick}').getAttribute("aria-checked"); })()`), "true");
        await sleep(900);
        same("put back", await checked(), "false");
        await evaluate("window.fetch = realFetch");
        await press(tick); await sleep(1200);
        same("done", (await get("/api/tasks?view=all&recent_done=true")).find((task) => task.id === id)?.status, "done");
        await press("[data-agenda-tasks]"); await sleep(900);
        await go(`${BASE}/?view=calendar`); await sleep(500);
        same("tasks stay hidden", await evaluate(`[document.querySelectorAll("#pageView .agenda-task").length, document.querySelector("[data-agenda-tasks]").checked]`), [0, false]);
        await evaluate(`localStorage.removeItem("helvyx-agenda-tasks"); localStorage.removeItem("helvyx-agenda-mode")`);

        // A tablet wider than 800 px: the tick stays as large as a finger in every view.
        await evaluate(`fetch("/api/tasks/${id}/action", { method: "POST", headers: { "Content-Type": "application/json" }, body: '{"action":"reopen"}' })`);
        await send("Emulation.setTouchEmulationEnabled", { enabled: true, maxTouchPoints: 5 });
        await size(1024, 768);
        for (const mode of ["month", "week", "day", "list"]) {
          await evaluate(`localStorage.setItem("helvyx-agenda-mode", "${mode}")`); await go(`${BASE}/?view=calendar`); await sleep(500);
          same(`tablet ${mode}`, await evaluate(`[matchMedia("(pointer: coarse)").matches, Boolean(document.querySelector("#pageView .agenda-tick")?.getClientRects().length)]`), [true, true]);
          same(`tablet targets in ${mode}`, await small("#pageView .agenda-tick"), []);
          await shot(`create-panel-tablet-${mode}`);
        }
        await send("Emulation.setTouchEmulationEnabled", { enabled: false });
        await size(width, height(width));
        await evaluate(`localStorage.removeItem("helvyx-agenda-mode")`);

        // Settings: an event reminder leaves those of the tasks alone.
        await go(`${BASE}/?view=settings`);
        await evaluate(`HelvyxUI.showSettingsSection("notifications")`);
        await until(`document.querySelector('#notifyForm [name="event_lead_minutes"]')`);
        await press('[data-reminders]:has([name="event_lead_minutes"]) [data-reminder="10"]'); await sleep(900);
        await evaluate(`document.querySelector('#notifyForm [name="tasks_enabled"], #notifyForm [data-reminders]').scrollIntoView({ block: "start" })`); await sleep(200);
        await shot(`create-panel-settings-${width}`);
        const { settings } = await get("/api/notifications/settings");
        same("settings", [settings.event_lead_minutes, settings.task_lead_minutes], [[30, 10], [30]]);
        same("settings too wide", await wide(), false);
        await evaluate(`fetch("/api/notifications/settings", { method: "PUT", headers: { "Content-Type": "application/json" }, body: '{"event_lead_minutes":[30]}' })`);
        record(`create-panel-${width}`, { ok: !faults.length, faults });
      });

      // From here on the mouse, the keys and the finger are real ones: the finger on the phone, the mouse elsewhere.
      const phone = width < 768;
      const finger = (type, points) => send("Input.dispatchTouchEvent", { type, touchPoints: points });
      const pressAt = async (x, y) => {
        if (phone) { await finger("touchStart", [{ x, y }]); await finger("touchEnd", []); }
        else for (const type of ["mousePressed", "mouseReleased"]) await send("Input.dispatchMouseEvent", { type, x, y, button: "left", clickCount: 1 });
        await sleep(500);
      };
      const middle = (selector) => evaluate(`(async () => { const el = document.querySelector(${JSON.stringify(selector)}); if (!el) return null; el.scrollIntoView({ block: "center", behavior: "instant" }); let r, top; do { top = r?.top; await new Promise((done) => setTimeout(done, 100)); r = el.getBoundingClientRect(); } while (r.top !== top); return [r.left + r.width / 2, r.top + r.height / 2]; })()`);
      const tap = async (selector) => { const at = await middle(selector); if (at) await pressAt(...at); };
      const KEYS = { n: ["KeyN", 78], Enter: ["Enter", 13], Escape: ["Escape", 27] };
      const hit = async (name) => { const text = { n: "n", Enter: "\r" }[name]; for (const type of ["keyDown", "keyUp"]) await send("Input.dispatchKeyEvent", { type, key: name, code: KEYS[name][0], windowsVirtualKeyCode: KEYS[name][1], ...(text && type === "keyDown" ? { text } : {}) }); await sleep(400); };
      const write = async (text) => { await send("Input.insertText", { text }); await sleep(100); };
      const opened = () => evaluate(`Boolean(document.querySelector("#eventDialog[open]"))`);
      const newPanel = async () => { await hit("n"); await until('document.querySelector("#eventDialog[open]")'); await sleep(300); };
      const words = () => evaluate(`(() => { const form = document.querySelector("#eventDialog[open] form"), empty = form?.querySelector("[data-empty]"); return form && [form.elements.title.value, form.elements.description.value, Boolean(empty?.getClientRects().length)]; })()`);
      const begin = async (view) => { await size(width, height(width)); await send("Emulation.setTouchEmulationEnabled", { enabled: phone, maxTouchPoints: 5 }); await go(`${BASE}/`); await login(); await go(`${BASE}/?view=${view}`); };

      await step(`create-panel-kept-${width}`, async () => {
        await begin("tasks");
        const faults = [];
        const same = (what, seen, wanted) => { if (JSON.stringify(seen) !== JSON.stringify(wanted)) faults.push([what, seen, wanted]); };
        const titled = async (title) => (await get("/api/tasks?view=all")).filter((task) => task.title === title).length;
        const typed = [`Idée ${width} demain`, "Deux lignes", true];
        await newPanel();
        same("a new panel has nothing to empty", await words(), ["", "", false]);
        await write(typed[0]);
        await tap('#eventDialog [name="description"]'); await write(typed[1]);
        const beside = async () => pressAt(...await evaluate(`(() => { const r = document.querySelector("#eventDialog").getBoundingClientRect(); return r.top > 12 ? [innerWidth / 2, r.top / 2] : r.left > 12 ? [r.left / 2, innerHeight / 2] : [innerWidth / 2, (r.bottom + innerHeight) / 2]; })()`));
        for (const [how, close] of Object.entries({ "a click beside": beside, Escape: () => hit("Escape"), Back: async () => { await evaluate("history.back()"); await sleep(600); } })) {
          await close();
          same(`${how} closes`, await opened(), false);
          await newPanel();
          same(`the words are back after ${how}`, await words(), typed);
        }
        if (faults.length) return record(`create-panel-kept-${width}`, { ok: false, faults }); // the rest needs the words back
        same("the button is large enough", await small("#eventDialog [data-empty]"), []);
        await shot(`create-panel-kept-${width}`);
        // Saving an event that exists leaves them alone.
        await hit("Escape");
        const other = await evaluate(`fetch("/api/events", { method: "POST", headers: { "Content-Type": "application/json" }, body: JSON.stringify({ title: "Autre ${width}", start_at: "2031-01-10T10:00:00Z", end_at: "2031-01-10T11:00:00Z" }) }).then((r) => r.json()).then((made) => made.id)`);
        await evaluate(`HelvyxUI.openEventDialog(${other})`); await until('document.querySelector("#eventDialog[open]")');
        await tap('#eventDialog [type="submit"]'); await until('!document.querySelector("#eventDialog[open]")');
        await newPanel();
        same("still there after another event is saved", await words(), typed);
        await tap("#eventDialog [data-empty]");
        await until('document.querySelector("#eventDialog[open]")');
        same("emptied", await words(), ["", "", false]);
        await hit("Escape"); await newPanel();
        same("an empty panel leaves nothing", await words(), ["", "", false]);
        // Added after a way out and back: nothing comes back.
        await write(`Gardé ${width}`); await hit("Escape"); await newPanel(); await hit("Enter");
        await until('!document.querySelector("#eventDialog[open]")');
        await newPanel();
        same("nothing after Ajouter", [await words(), await titled(`Gardé ${width}`)], [["", "", false], 1]);
        // Closed while the server saves: added once, and nothing comes back.
        await evaluate(`(() => { window.realFetch = fetch; window.fetch = async (url, options) => { const answer = await realFetch(url, options); if (url === "/api/tasks" && options?.method === "POST") await new Promise((done) => setTimeout(done, 2500)); return answer; }; })()`);
        await write(`Parti ${width}`); await hit("Enter");
        for (let i = 0; i < 40 && !await titled(`Parti ${width}`); i++) await sleep(100);
        await hit("Escape"); await sleep(3000);
        await evaluate("window.fetch = realFetch");
        await newPanel();
        same("nothing after an answer that comes late", [await words(), await titled(`Parti ${width}`)], [["", "", false], 1]);
        await hit("Escape");
        // The quick line of Today opens the same panel.
        await go(`${BASE}/?view=today`);
        await tap("#quickLineText"); await write(`Ligne ${width}`); await hit("Enter");
        await until('document.querySelector("#eventDialog[open]")'); await sleep(300);
        await write("Bis "); await hit("Escape"); // the caret is before the words of the line
        await evaluate("document.activeElement.blur()"); await newPanel();
        same("from the quick line", (await words())?.[0], `Bis Ligne ${width}`);
        await hit("Enter"); await until('!document.querySelector("#eventDialog[open]")');
        same("the quick line is empty once added", await evaluate(`document.querySelector("#quickLineText").value`), "");
        await evaluate(`Promise.all([fetch("/api/events/${other}", { method: "DELETE" }), fetch("/api/tasks?view=all").then((r) => r.json()).then((tasks) => Promise.all(tasks.filter((task) => /^(Gardé|Parti|Bis Ligne) ${width}/.test(task.title)).map((task) => fetch("/api/tasks/" + task.id, { method: "DELETE" }))))]).then(() => 0)`);
        record(`create-panel-kept-${width}`, { ok: !faults.length, faults });
      });

      // Which kept panel comes back where.
      await step(`create-panel-places-${width}`, async () => {
        sql(`INSERT INTO events (uid, title, start_at, end_at, manual) VALUES ('gone-${width}', 'Fini ${width}', now() - interval '3 hours', now() - interval '2 hours', true)`);
        await begin("today");
        const faults = [];
        const same = (what, seen, wanted) => { if (JSON.stringify(seen) !== JSON.stringify(wanted)) faults.push([what, seen, wanted]); };
        const past = (await get("/api/events/past")).find((event) => event.title === `Fini ${width}`)?.id;
        const shut = async () => { for (let i = 0; i < 2 && await opened(); i++) await hit("Escape"); await sleep(300); };
        const forget = async () => { await go(`${BASE}/?view=tasks`); }; // a reload empties what is kept
        const fromPalette = async (text) => {
          for (const type of ["keyDown", "keyUp"]) await send("Input.dispatchKeyEvent", { type, key: "k", code: "KeyK", windowsVirtualKeyCode: 75, modifiers: 2 });
          await until('document.querySelector("dialog[open] .palette-head input, dialog[open] input[role=combobox]")'); await sleep(300);
          await write(text); await until(`[...document.querySelectorAll("dialog[open] [role=option]")].some((entry) => entry.textContent.includes("Nouvelle tâche : « ${text}"))`); await sleep(500);
          await evaluate(`[...document.querySelectorAll("dialog[open] [role=option]")].find((entry) => entry.textContent.includes("Nouvelle tâche : « ")).setAttribute("data-new-task", "")`);
          await tap("[data-new-task]"); await until('document.querySelector("#eventDialog[open]")'); await sleep(400);
        };

        // A panel made from an item or a past event comes back there, and only there.
        // Its title, category and date may change in the meantime: the words still come back.
        const places = {
          "an item": ["HelvyxUI.createTaskFromItem(501)", "UPDATE items SET title = 'Cours changé', due_at = now() + interval '9 days' WHERE id = 501"],
          "a past event": [`HelvyxUI.createTaskFromPastEvent(${past})`, `UPDATE events SET title = 'Fini, changé ${width}', category = 'Admin' WHERE uid = 'gone-${width}'`],
        };
        for (const [what, [call, change]] of Object.entries(places)) {
          await go(`${BASE}/?view=today`);
          await evaluate(`(${call}, 0)`); await until('document.querySelector("#eventDialog[open]")'); await sleep(300);
          await tap('#eventDialog [name="description"]'); await write("À garder"); await shut();
          await newPanel(); same(`New after ${what}`, await words(), ["", "", false]); await shut();
          await evaluate(`localStorage.setItem("helvyx-agenda-mode", "day")`);
          await evaluate(`HelvyxUI.navigate("calendar").then(() => HelvyxUI.openAgendaDay("2031-04-07")).then(() => 0)`); await until('document.querySelector(\'[data-hours="2031-04-07"]\')'); await sleep(400);
          await pressAt(...await evaluate(`(async () => { const grid = document.querySelector("#pageView [data-hours]"); const y = () => grid.getBoundingClientRect().top + (13.5 - Number(grid.dataset.from)) * 56; document.querySelector(".app-main").scrollTop += y() - innerHeight / 2; await new Promise((done) => setTimeout(done, 200)); return [innerWidth / 2, y()]; })()`));
          same(`an empty hour after ${what}`, [await words(), await evaluate(`document.querySelector("#eventDialog[open]")?.dataset.kind`)], [["", "", false], "event"]); await shut();
          sql(change);
          await evaluate(`HelvyxUI.navigate("today").then(() => 0)`); await sleep(400);
          await evaluate(`(${call}, 0)`); await until('document.querySelector("#eventDialog[open]")'); await sleep(300);
          same(`back from ${what}`, [(await words())?.[1], await evaluate(`document.querySelector("#eventDialog[open]")?.dataset.kind`)], ["À garder", "task"]); await shut();
        }
        sql(`UPDATE items SET title = 'Cours réseau', due_at = NULL WHERE id = 501`);
        await evaluate(`localStorage.removeItem("helvyx-agenda-mode")`);

        // Words typed in the palette are typed words.
        await forget();
        await fromPalette(`Palette ${width}`); await shut();
        await newPanel(); same("a title typed in the palette", (await words())?.[0], `Palette ${width}`); await shut();
        // Two texts wait: the last one first, and "Vider le formulaire" shows none.
        await go(`${BASE}/?view=today`);
        await newPanel(); await write(`Un ${width}`); await shut();
        await tap("#quickLineText"); await write(`Deux ${width}`); await hit("Enter");
        await until('document.querySelector("#eventDialog[open]")'); await sleep(300);
        await write("Les "); await shut(); await evaluate("document.activeElement.blur()");
        await newPanel(); same("the last text first", (await words())?.[0], `Les Deux ${width}`);
        await tap("#eventDialog [data-empty]"); await sleep(800);
        same("emptied while another text waits", await words(), ["", "", false]);
        await write(`Trois ${width}`); await shut();
        await newPanel(); same("the text written after emptying", (await words())?.[0], `Trois ${width}`);
        await tap("#eventDialog [data-empty]"); await sleep(800); await shut();
        await newPanel(); same("the text that waited", (await words())?.[0], `Un ${width}`);

        // The answer of Ajouter comes late: what is written meanwhile stays.
        await forget();
        const late = (failing) => evaluate(`(() => { window.realFetch ||= fetch; window.fetch = async (url, options) => { if (url !== "/api/tasks" || options?.method !== "POST") return realFetch(url, options); const answer = ${failing} ? new Response(JSON.stringify({ error: "refusé" }), { status: 500, headers: { "Content-Type": "application/json" } }) : await realFetch(url, options); await new Promise((done) => setTimeout(done, 3500)); window.answered = true; return answer; }; window.answered = false; })()`);
        await late(false);
        await newPanel(); await write(`Lent ${width}`); await hit("Enter"); await sleep(700); await shut();
        await newPanel(); await write(" et la suite"); await until("window.answered"); await sleep(700);
        same("a late answer leaves the open panel", (await words())?.[0]?.endsWith(" et la suite"), true);
        same("added once", (await get("/api/tasks?view=all")).filter((task) => task.title === `Lent ${width}`).length, 1);
        await forget(); await late(true);
        await newPanel(); await write(`Refus ${width}`); await hit("Enter"); await sleep(700); await shut();
        await until("window.answered"); await sleep(700);
        same("a late refusal is said", (await evaluate(`document.querySelector("#helvyxToast").textContent`)).includes("refusé"), true);
        await newPanel(); same("the words refused are back", (await words())?.[0], `Refus ${width}`); await shut();

        // The help says what "n" does in the Agenda, in both languages.
        for (const [lang, said] of [["fr", "nouvel événement dans l’Agenda"], ["en", "new event in the Calendar"]]) {
          await evaluate(`localStorage.setItem("helvyx-lang", "${lang}")`); await forget();
          await send("Input.dispatchKeyEvent", { type: "keyDown", key: "?", text: "?" }); await send("Input.dispatchKeyEvent", { type: "keyUp", key: "?" }); await sleep(500);
          same(`help, ${lang}`, await evaluate(`document.querySelector("dialog.shortcut-sheet")?.innerText.includes("${said}")`), true);
          await shot(`create-panel-help-${lang}-${width}`);
        }
        await evaluate(`localStorage.setItem("helvyx-lang", "fr")`);
        await evaluate(`fetch("/api/tasks?view=all").then((r) => r.json()).then((tasks) => Promise.all(tasks.filter((task) => /^Lent ${width}/.test(task.title)).map((task) => fetch("/api/tasks/" + task.id, { method: "DELETE" })))).then(() => 0)`);
        sql(`DELETE FROM events WHERE uid = 'gone-${width}'`);
        await go(`${BASE}/`); // nothing open, nothing kept
        record(`create-panel-places-${width}`, { ok: !faults.length, faults });
      });

      await step(`create-panel-agenda-${width}`, async () => {
        await begin("tasks");
        const faults = [];
        const same = (what, seen, wanted) => { if (JSON.stringify(seen) !== JSON.stringify(wanted)) faults.push([what, seen, wanted]); };
        const kindShown = () => evaluate(`document.querySelector("#eventDialog[open]")?.dataset.kind`);
        const when = () => evaluate(`(() => { const form = document.querySelector("#eventDialog[open] form"); return form && [form.closest("dialog").dataset.kind, ...["date", "start", "end_date", "end"].map((name) => form.elements[name].value)].join(" "); })()`);
        const shut = async () => { if (await opened()) await hit("Escape"); await sleep(300); };
        // The key "n": an event in the Agenda, a task elsewhere, a letter in a field.
        await newPanel(); same("n in Tâches", await kindShown(), "task"); await shut();
        await go(`${BASE}/?view=today`); await tap("#quickLineText"); await hit("n");
        same("n in a field", [await opened(), await evaluate(`document.querySelector("#quickLineText").value`)], [false, "n"]);
        for (const mode of ["month", "list", "week", "day"]) {
          await evaluate(`localStorage.setItem("helvyx-agenda-mode", "${mode}")`); await go(`${BASE}/?view=calendar`);
          await newPanel(); same(`n in ${mode}`, await kindShown(), "event");
          await hit("n"); same(`n in the open panel, ${mode}`, (await words())?.[0], "n");
          await tap('#eventDialog [name="description"]');
          await evaluate(`(() => { const form = document.querySelector("#eventDialog form"); form.elements.title.value = ""; })()`); await shut();
        }

        // Monday 10 March 2031 holds one event, 10:00 to 11:00; the other days are empty.
        const at = (hour) => `'${new Date(2031, 2, 10, hour).toISOString()}'`;
        sql(`INSERT INTO events (uid, title, start_at, end_at, manual) VALUES ('new-${width}', 'Pris ${width}', ${at(10)}, ${at(11)}, true)`);
        const view = async (mode) => { await evaluate(`HelvyxUI.openAgendaDay("2031-03-10").then(() => HelvyxUI.setAgendaMode("${mode}"))`); await until(`document.querySelector(".agenda-${mode}")?.innerText.includes("Pris ${width}")`); await sleep(400); };
        // The middle of an hour of the grid, once in view.
        const hourAt = (hour) => evaluate(`(async () => { const grid = document.querySelector("[data-hours]"), main = document.querySelector(".app-main"); const y = () => grid.getBoundingClientRect().top + (${hour} - Number(grid.dataset.from) + 0.5) * 56; main.scrollTop += y() - innerHeight / 2; await new Promise((done) => setTimeout(done, 200)); return [innerWidth / 2, y()]; })()`);
        const swipe = async ([x, y], dx, dy) => {
          await send("Emulation.setTouchEmulationEnabled", { enabled: true, maxTouchPoints: 5 });
          await finger("touchStart", [{ x, y }]);
          for (let i = 1; i <= 6; i++) { await finger("touchMove", [{ x: x + dx * i / 6, y: y + dy * i / 6 }]); await sleep(20); }
          await finger("touchEnd", []); await sleep(500);
          await send("Emulation.setTouchEmulationEnabled", { enabled: phone, maxTouchPoints: 5 });
        };
        await view("day");
        await pressAt(...await hourAt(15));
        same("an empty hour", await when(), "event 2031-03-10 15:00 2031-03-10 16:00");
        await shot(`create-panel-hour-${width}`);
        if (await opened()) await write(`Heure ${width}`);
        await sleep(600);
        same("a title without an hour keeps it", await when(), "event 2031-03-10 15:00 2031-03-10 16:00");
        if (await opened()) { await hit("Enter"); await until('!document.querySelector("#eventDialog[open]")'); }
        await until(`document.querySelector("[data-hours]").innerText.includes("Heure ${width}")`).catch(() => faults.push("the new event is not in its hour"));
        await pressAt(...await hourAt(10));
        same("an event opens itself", await evaluate(`document.querySelector("#eventDialog[open] form")?.elements.title.value`), `Pris ${width}`);
        await shut();
        // A double click opens one panel and leaves it open, whether the server answers at once or late.
        const twice = async (x, y, gap) => {
          for (const clickCount of [1, 2]) {
            if (phone) { await finger("touchStart", [{ x, y }]); await finger("touchEnd", []); }
            else for (const type of ["mousePressed", "mouseReleased"]) await send("Input.dispatchMouseEvent", { type, x, y, button: "left", clickCount });
            if (clickCount === 1) await sleep(gap);
          }
        };
        for (const [wait, gap] of [[0, 0], [0, 200], [1200, 0], [1200, 200]]) {
          await evaluate(`(() => { window.realFetch ||= fetch; window.fetch = async (url, options) => { if (url === "/api/notifications/settings") await new Promise((done) => setTimeout(done, ${wait})); return realFetch(url, options); }; window.panels = 0; window.counting = new MutationObserver((changes) => { panels += changes.flatMap((change) => [...change.addedNodes]).filter((node) => node.id === "eventDialog").length; }); counting.observe(document.body, { childList: true }); })()`);
          await twice(...await hourAt(13), gap); await sleep(wait * 2 + 800);
          same(`a double click in ${gap} ms, answer after ${wait} ms`, [await evaluate("panels"), await when()], [1, "event 2031-03-10 13:00 2031-03-10 14:00"]);
          await shut();
          same(`closed by one Escape, ${gap} ms, answer after ${wait} ms`, await opened(), false);
          await evaluate("counting.disconnect(); window.fetch = realFetch");
        }
        // The second click falls beside the panel that the first one opened.
        const edge = await evaluate(`(async () => { const grid = document.querySelector("[data-hours]"), main = document.querySelector(".app-main"); const top = main.getBoundingClientRect().top; main.scrollTop += grid.getBoundingClientRect().top + (13.5 - Number(grid.dataset.from)) * 56 - top - 40; await new Promise((done) => setTimeout(done, 200)); const r = grid.getBoundingClientRect(); return [r.left + 20, r.top + (13.5 - Number(grid.dataset.from)) * 56]; })()`);
        await twice(...edge, 300); await sleep(800);
        const beside = await evaluate(`(() => { const r = document.querySelector("#eventDialog")?.getBoundingClientRect(); return r && (${edge[0]} < r.left || ${edge[1]} < r.top); })()`);
        same("a double click beside the panel leaves it open", [await when(), phone || beside], ["event 2031-03-10 13:00 2031-03-10 14:00", true]);
        await shut();
        await swipe(await hourAt(13), 0, -120); same("a scroll opens nothing", await opened(), false); await shut();
        await swipe(await hourAt(13), 90, 4); same("a slide opens nothing", await opened(), false); await shut();
        // Words that wait come back at the hour that was picked, as an event.
        await evaluate(`HelvyxUI.navigate("tasks")`); await sleep(600);
        await newPanel(); await write(`Attend ${width} demain 9h`); await sleep(600); await shut();
        await evaluate(`HelvyxUI.navigate("calendar")`); await until(`document.querySelector("[data-hours]")`); await sleep(400);
        await pressAt(...await hourAt(17)); await sleep(600);
        same("words that wait, at the hour picked", [(await words())?.[0], await when()], [`Attend ${width} demain 9h`, "event 2031-03-10 17:00 2031-03-10 18:00"]);
        await tap("#eventDialog [data-empty]"); await sleep(600);
        same("emptied, the hour stays", [(await words())?.[0], await when()], ["", "event 2031-03-10 17:00 2031-03-10 18:00"]);
        await shut();

        await view("week");
        const tuesday = '[data-new-on="2031-03-11"]';
        const free = (selector) => evaluate(`(async () => { const day = document.querySelector(${JSON.stringify(selector)}); if (!day) return [5, 5]; day.scrollIntoView({ block: "center", behavior: "instant" }); await new Promise((done) => setTimeout(done, 200)); const r = day.getBoundingClientRect(); return [r.right - 14, r.top + Math.min(r.height / 2, 120)]; })()`);
        await pressAt(...await free(tuesday));
        same("the empty part of a day", await when(), "event 2031-03-11 10:00 2031-03-11 11:00");
        await shut();
        await tap("#agenda-day-2 .agenda-day-num"); same("the title of a day", await opened(), false); await shut();
        await tap("#agenda-day-1 .event-card-title");
        same("an event of the week opens itself", await evaluate(`document.querySelector("#eventDialog[open] form")?.elements.title.value`), `Pris ${width}`);
        await shut();
        await swipe(await free(tuesday), 0, -120); same("a scroll of the week opens nothing", await opened(), false); await shut();
        sql(`DELETE FROM events WHERE title IN ('Pris ${width}', 'Heure ${width}')`);
        await evaluate(`localStorage.removeItem("helvyx-agenda-mode")`);
        record(`create-panel-agenda-${width}`, { ok: !faults.length, faults });
      });
      await send("Emulation.setTouchEmulationEnabled", { enabled: false });
    }
  }

  // ---------- actions: the things the app is for, on PC and phone ----------
  if (!only || only === "actions") {
    const click = (selector) => evaluate(`(() => { const el = [...document.querySelectorAll(${JSON.stringify(selector)})].find((e) => e.getClientRects().length); el?.click(); return Boolean(el); })()`);
    const fill = (selector, value) => evaluate(`(() => { const el = document.querySelector(${JSON.stringify(selector)}); if (!el) return false; el.focus(); el.value = ${JSON.stringify(value)}; el.dispatchEvent(new Event("input", { bubbles: true })); el.dispatchEvent(new Event("change", { bubbles: true })); el.blur(); return true; })()`);
    const tasks = () => evaluate(`fetch("/api/tasks?view=all&recent_done=true").then((r) => r.json())`);
    const eventually = async (check) => { for (let i = 0; i < 40; i++) { const value = await check(); if (value) return value; await sleep(300); } return null; };
    const sheet = async (id) => { await evaluate(`HelvyxUI.openTaskDetail(${id})`); await until('document.querySelector("dialog[open]")'); await sleep(500); };
    const shut = async () => { await evaluate(`document.querySelectorAll("dialog[open]").forEach((d) => d.close())`); await sleep(600); };
    // Filters after a phone → desktop resize, counts while searching, an event begun yesterday, a refused sync setting.
    await step("w4-findings", async () => {
      await size(390, 844); await go(`${BASE}/?view=tasks`);
      const phone = await evaluate(`document.querySelector('[data-task-filter="priority"] option').textContent`);
      await size(1280, 800); await sleep(900);
      const desktop = await evaluate(`({ reach: Boolean(document.querySelector('[data-task-filter="priority"]').getClientRects().length), first: document.querySelector('[data-task-filter="priority"] option').textContent })`);
      await evaluate(`(() => { const field = document.getElementById("taskSearch"); field.value = "zzz-rien"; field.dispatchEvent(new Event("input", { bubbles: true })); })()`);
      const counts = await evaluate(`[...document.querySelectorAll(".task-filters .filter-tab span")].map((s) => s.textContent.trim()).join("")`);
      sql(`INSERT INTO events (uid, title, start_at, end_at, all_day, manual) VALUES ('y1', 'Depuis hier', now() - interval '1 day', now() + interval '1 hour', false, true)`);
      await go(`${BASE}/?view=today`);
      const today = await evaluate(`/jusqu’à \\d\\d:\\d\\d\\s+Depuis hier/.test(document.querySelector("#pageView").innerText)`);
      sql("DELETE FROM events WHERE uid = 'y1'");
      await go(`${BASE}/?view=settings`);
      await evaluate(`HelvyxUI.showSettingsSection("sources")`); await until(`document.querySelector('#syncSchedule [name="mode"]')`);
      const before = await evaluate(`document.querySelector("#syncSchedule").elements.mode.value`);
      await evaluate(`window.realFetch = fetch; window.fetch = (url, options) => options?.method === "PUT" ? Promise.resolve(new Response('{"error":"refusé"}', { status: 500, headers: { "Content-Type": "application/json" } })) : realFetch(url, options)`);
      await evaluate(`[...document.querySelectorAll('#syncSchedule [name="mode"]')].find((r) => r.value !== "${before}").click()`); await sleep(600);
      const after = await evaluate(`(() => { const f = document.querySelector("#syncSchedule"); return { mode: f.elements.mode.value, daily: !f.querySelector('[name="daily_time"]').closest(".settings-row").hidden }; })()`);
      await evaluate("window.fetch = realFetch");
      record("w4-findings", { ok: phone === "Toutes" && desktop.reach && desktop.first === "Priorité" && /^0+$/.test(counts) && today && after.mode === before && after.daily === (before === "daily"), phone, desktop, counts, today, before, after });
    });
    for (const width of picked("UX_WIDTHS", ["1280", "390"]).map(Number)) {
      const at = `actions-${width}`;
      const title = `Action ${width}`;
      let id;
      const act = (name, run) => step(`${at}-${name}`, async () => { await shut(); record(`${at}-${name}`, { ok: Boolean(await run()) }); });
      await size(width, height(width));
      await go(`${BASE}/`); await login(); await evaluate(`localStorage.clear(); localStorage.setItem("helvyx-lang", "fr")`);
      await act("add", async () => {
        await go(`${BASE}/?view=tasks`);
        await evaluate("HelvyxUI.openTaskComposer()");
        await until('document.querySelector("dialog[open] [name=title]")');
        await fill("dialog[open] [name=title]", title);
        await click('dialog[open] button[type="submit"]');
        id = (await eventually(async () => (await tasks()).find((t) => t.title === title)))?.id;
        return id;
      });
      await act("finish", async () => {
        await go(`${BASE}/?view=tasks`);
        if (!await click(`[data-task-id="${id}"] [onclick*="'complete'"]`)) return false;
        return eventually(async () => (await tasks()).find((t) => t.id === id)?.status === "done");
      });
      await act("reopen", async () => {
        await sheet(id);
        await click('dialog[open] [data-sheet-action="reopen"]');
        return eventually(async () => (await tasks()).find((t) => t.id === id)?.status !== "done");
      });
      await act("postpone", async () => {
        await sheet(id);
        if (!await click('dialog[open] [data-snooze="tomorrow"]')) return false;
        return eventually(async () => (await tasks()).find((t) => t.id === id)?.remind_at);
      });
      await act("edit", async () => {
        await sheet(id);
        await fill('dialog[open] [name="title"]', `${title} modifiée`);
        return eventually(async () => (await tasks()).find((t) => t.id === id)?.title === `${title} modifiée`);
      });
      await act("delete", async () => {
        await sheet(id);
        await evaluate(`document.querySelector('dialog[open] [data-sheet-action="delete"]')?.click()`);
        return eventually(async () => !(await tasks()).some((t) => t.id === id));
      });
      await act("restore", async () => {
        await go(`${BASE}/?view=trash`);
        if (!await click(`[data-trash-kind="task"][data-trash-id="${id}"] [data-trash-action="restore"]`)) return false;
        return eventually(async () => (await tasks()).some((t) => t.id === id));
      });
      await act("search", async () => {
        await go(`${BASE}/?view=today`);
        await evaluate("HelvyxUI.openPalette()");
        await fill("#palette input", title);
        return eventually(() => evaluate(`document.querySelector("#paletteList")?.textContent.includes(${JSON.stringify(title)})`));
      });
      await act("sync", async () => {
        await go(`${BASE}/?view=today`);
        const before = posts.length;
        if (!await click("button[data-sync]")) return false;
        if (!await eventually(() => posts.slice(before).includes("/api/sync"))) return false;
        const said = await eventually(() => evaluate(`document.getElementById("helvyxToast")?.textContent || ""`));
        return /source|synchronisation/i.test(said || "") && !/is not a function|échoué|failed/.test(said);
      });
      await act("event-create", async () => {
        await go(`${BASE}/?view=calendar`);
        await evaluate("HelvyxUI.openEventDialog(null)");
        await until('document.querySelector("dialog[open] [name=title]")');
        const day = new Date(Date.now() + 864e5).toISOString().slice(0, 10);
        await fill('dialog[open] [name="title"]', `${title} événement`);
        await fill('dialog[open] [name="date"]', day);
        await click('dialog[open] button[type="submit"]');
        return eventually(() => evaluate(`fetch("/api/events").then((r) => r.text()).then((t) => t.includes(${JSON.stringify(`${title} événement`)}))`));
      });
      // Keyboard triage: Space on a checkbox, then the letter; the focus goes to the next row, never to the top of the page.
      for (const [name, key] of [["inbox-e", "e"], ["inbox-trash", "#"]]) await act(name, async () => {
        sql(`INSERT INTO items (source_id, external_id, kind, title) SELECT 50, '${at}-${name}-' || value, 'mail', '${name} ' || value FROM generate_series(1, 3) AS value`);
        await go(`${BASE}/?view=inbox`);
        const row = (which) => `[...document.querySelectorAll(".inbox-row")][${which}]`;
        await until(`${row(2)}`);
        const [first, second] = await evaluate(`[${row(0)}.dataset.id, ${row(1)}.dataset.id]`);
        await evaluate(`${row(0)}.querySelector("input").focus()`);
        for (const [pressed, text] of [["Space", " "], [key, key]]) {
          await send("Input.dispatchKeyEvent", { type: "keyDown", key: text, code: pressed === "Space" ? "Space" : "", text, windowsVirtualKeyCode: pressed === "Space" ? 32 : 0 });
          await send("Input.dispatchKeyEvent", { type: "keyUp", key: text, code: pressed === "Space" ? "Space" : "", windowsVirtualKeyCode: pressed === "Space" ? 32 : 0 });
        }
        return eventually(() => evaluate(`!document.querySelector('.inbox-row[data-id="${first}"]') && document.activeElement.closest(".inbox-row")?.dataset.id === "${second}"`));
      });
      await act("theme-kept", async () => {
        await go(`${BASE}/?view=settings`);
        await evaluate(`HelvyxUI.showSettingsSection("appearance")`);
        await sleep(600);
        const chosen = await click('#appearanceBlock label:has(input[value="blanc"])');
        await sleep(600);
        await go(`${BASE}/?view=today`);
        const kept = await evaluate("document.documentElement.dataset.theme") === "blanc";
        await evaluate(`localStorage.removeItem("helvyx-theme")`);
        return chosen && kept;
      });
    }
  }
  record("console", { ok: !errors.size, errors: [...errors].slice(0, 15) });
  record("no-external-request", { ok: !external.size, urls: [...external].slice(0, 10) });
} finally {
  ws.close();
  stop();
}
console.log(`${results.length - failures.length}/${results.length} checks passed. Screenshots: ${OUT}`);
for (const label of failures) console.log("FAIL", JSON.stringify(results.find((r) => r.label === label)));
process.exit(failures.length ? 1 : 0);
