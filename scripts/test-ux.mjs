#!/usr/bin/env node
// Headless check of the web UI (issue #94): no horizontal scroll on every page at phone, tablet and
// desktop widths, phone « Retour » + history.back() closes what is open, no sideways swipe, origin chip,
// page history with the mouse Back / Forward buttons.
//
//   cargo build -p helvyx-cli && node scripts/test-ux.mjs [screenshot-dir]
//
// Starts a throwaway server (temp data, free ports unless PORT / CDP_PORT are set; UX_ONLY=base|history|phone|theme|look|month|day|agenda-look|event-form|actions;
// UX_WIDTHS=320,390 and, for look, UX_PAGES=today,login and UX_THEMES=noir (agenda-look takes the widths and themes too) run a part alone; HELVYX_BIN picks another binary) with sample data, drives Chromium over the
// DevTools protocol (no npm package), writes one PNG per page and width plus results.json.
// Needs `chromium` (or CHROMIUM=/path) and `sqlite3`. Exit code 1 when a check fails.
import { spawn, execFileSync } from "node:child_process";
import { mkdirSync, mkdtempSync, writeFileSync, rmSync } from "node:fs";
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
const WIDTHS = [[320, 640], [360, 780], [390, 844], [768, 1024], [1024, 768], [1280, 800], [1920, 1080]];
const VIEWS = ["today", "tasks", "calendar", "inbox", "documents", "notes", "stats", "trash", "settings"];
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

// ---------- throwaway server with sample data ----------
const tmp = mkdtempSync(join(tmpdir(), "helvyx-ux-"));
const env = { ...process.env, HELVYX_CONFIG: join(tmp, "config.toml"), HELVYX_DATA_DIR: join(tmp, "data") };
mkdirSync(join(tmp, "notes"), { recursive: true });
mkdirSync(OUT, { recursive: true });
writeFileSync(env.HELVYX_CONFIG, `[server]\nbind = "127.0.0.1"\nport = ${PORT}\n`);
writeFileSync(join(tmp, "notes", "plan-stage.md"), "# Plan de stage\n\nUne note de test avec du **texte**.\n\n```\nune_ligne_de_code_tres_longue_qui_pourrait_deborder_horizontalement_sur_un_telephone_etroit = 1\n```\n");
const cli = (args, input) => execFileSync(BIN, args, { env, input, stdio: ["pipe", "pipe", "pipe"] });
cli(["user", "add", "ux", "--password-stdin"], "ux-check-password\n");
cli(["source", "add-local", "Obsidian", join(tmp, "notes")]);
cli(["sync"]);
const sql = (query) => execFileSync("sqlite3", [join(tmp, "data", "helvyx.db"), query]);
sql(`INSERT INTO sources (id, kind, name, config) VALUES (50, 'ics', 'Mail école', '{}');
  INSERT INTO items (id, source_id, external_id, kind, title, author, url, summary) VALUES (500, 50, 'm1', 'mail', 'Rendu du rapport de stage', 'prof.martin@ecole.example', 'https://example.org/mail/1', 'Bonjour, merci de rendre le rapport vendredi avant midi.');
  INSERT INTO tasks (id, item_id, title, due_at, origin) VALUES (900, 500, 'Rendre le rapport de stage', strftime('%Y-%m-%dT%H:%M:%SZ','now','+1 day'), 'source');
  INSERT INTO tasks (title, due_at, origin, category) VALUES ('Appeler la banque', strftime('%Y-%m-%dT%H:%M:%SZ','now','-1 day'), 'manual', 'Admin');
  INSERT INTO tasks (title, due_at, origin, category, priority) VALUES ('Réviser le chapitre 4 de mathématiques avec un titre volontairement très long pour tester la coupure', strftime('%Y-%m-%dT%H:%M:%SZ','now','+3 hours'), 'manual', 'Études', 2);
  INSERT INTO items (id, source_id, external_id, kind, title) VALUES (501, 50, 'e1', 'event', 'Cours réseau');
  INSERT INTO events (item_id, uid, title, start_at, end_at, location, category) VALUES (501, 'e1', 'Cours réseau', strftime('%Y-%m-%dT%H:00:00Z','now','+2 hours'), strftime('%Y-%m-%dT%H:00:00Z','now','+4 hours'), 'Salle B204', 'Études');
  INSERT INTO events (uid, title, start_at, manual) VALUES ('m2', 'Dentiste', strftime('%Y-%m-%dT%H:00:00Z','now','+1 day'), 1);`);
const MAIL_TASK = 900;
const server = spawn(BIN, ["serve", "--port", String(PORT)], { env, stdio: "ignore", detached: true });
const chrome = spawn(process.env.CHROMIUM || "chromium", ["--headless=new", `--remote-debugging-port=${CDP_PORT}`, "--no-first-run",
  "--hide-scrollbars", "--disable-renderer-backgrounding", "--disable-background-timer-throttling",
  "--disable-backgrounding-occluded-windows", "--disable-gpu", `--user-data-dir=${join(tmp, "chrome")}`, "about:blank"], { stdio: "ignore", detached: true });
// `chromium` is often a wrapper script: kill the whole process group, or the browser outlives the check.
const killGroup = (child) => { try { process.kill(-child.pid, "SIGTERM"); } catch { /* already gone */ } };
const stop = () => { killGroup(chrome); killGroup(server); if (firstRun) killGroup(firstRun.child); rmSync(tmp, { recursive: true, force: true, maxRetries: 10, retryDelay: 100 }); };
process.on("SIGINT", () => { stop(); process.exit(130); });
process.on("SIGTERM", () => { stop(); process.exit(143); });

// The first-run page only exists while there is no account.
let firstRun;
const emptyServer = async () => {
  if (firstRun) return firstRun.url;
  const port = await freePort();
  const dir = join(tmp, "first-run");
  mkdirSync(dir);
  writeFileSync(join(dir, "config.toml"), `[server]\nbind = "127.0.0.1"\nport = ${port}\n`);
  const child = spawn(BIN, ["serve", "--port", String(port)], { env: { ...env, HELVYX_CONFIG: join(dir, "config.toml"), HELVYX_DATA_DIR: join(dir, "data") }, stdio: "ignore", detached: true });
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
  if (d.method === "Log.entryAdded" && p.entry.level === "error" && !(p.entry.source === "network" && p.entry.text.includes("401"))) errors.add(`${p.entry.text} ${p.entry.url || ""}`);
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
const size = (width, height) => send("Emulation.setDeviceMetricsOverride", { width, height, deviceScaleFactor: 1, mobile: width <= 800 });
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
  const dialogs = [...document.querySelectorAll("dialog[open]")].filter((d) => d.scrollWidth > d.clientWidth + 1 || d.getBoundingClientRect().right > w + 1).map((d) => "dialog." + d.className + " sw=" + d.scrollWidth + " cw=" + d.clientWidth);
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
  await size(1280, 800);
  await go(`${BASE}/`);
  await evaluate(`fetch("/api/login", { method: "POST", headers: { "Content-Type": "application/json" }, body: JSON.stringify({ username: "ux", password: "ux-check-password" }) }).then((r) => r.status)`);
  const only = process.env.UX_ONLY; // one part; nothing set runs everything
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
  // Theme set by the page itself before first paint: noir unless blanc, or auto on a light system.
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
    const expected = ["noir#0e0c0c", "blanc#ffffff", "blanc#ffffff", "noir#0e0c0c", "blanc#ffffff", "noir#0e0c0c", "noir#0e0c0c"];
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
  const login = () => evaluate(`fetch("/api/login", { method: "POST", headers: { "Content-Type": "application/json" }, body: JSON.stringify({ username: "ux", password: "ux-check-password" }) }).then((r) => r.status)`);
  const height = (w) => (w <= 800 ? (w === 320 ? 640 : 844) : w === 768 ? 1024 : w >= 1920 ? w * 9 / 16 : 900);

  // ---------- look: contrast, touch targets, overflow, cut text, in both themes ----------
  // Ported from the design checks (almanach-v2/_build/check.mjs). Only the open dialog is read when there is one.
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
      if (touch && el.matches("button, a[href], input:not([type=hidden]), select, textarea, summary, [role=option], [role=tab]") && !el.closest(".doc-rendered, .prose, p")) {
        const own = (el.closest("label") || el).getBoundingClientRect(), after = getComputedStyle(el, "::after");
        const past = (side) => after.content !== "none" && after.position === "absolute" ? Math.max(0, -parseFloat(after[side]) || 0) : 0;
        const box = { width: own.width + past("left") + past("right"), height: own.height + past("top") + past("bottom") };
        // As in the design check: a title in a row of 44 px or more counts the row.
        const row = el.matches(".task-title, .task-card-title") && el.closest("li, article, .task-row")?.getBoundingClientRect();
        // Seven day buttons cannot each be 44 px wide on the narrowest phones: 36 px is accepted there.
        const narrowest = el.matches(".month-day") && innerWidth < 360 ? 35.5 : 43.5;
        if ((box.height < 43.5 || box.width < narrowest) && !(row && row.height >= 43.5)) out.push("target " + Math.round(box.width) + "x" + Math.round(box.height) + " " + name(el));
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
      ["login", async () => { await go(`${BASE}/`); await evaluate(`fetch("/api/logout", { method: "POST" }).then(() => 0)`); await send("Page.navigate", { url: `${BASE}/` }); await until('document.querySelector("#loginForm")'); await sleep(500); }],
      ["setup", async () => { await send("Page.navigate", { url: `${await emptyServer()}/setup` }); await until('document.querySelector("#setup")'); await sleep(500); }],
    ];
    const wanted = picked("UX_PAGES", pages.map(([label]) => label));
    for (const width of picked("UX_WIDTHS", ["320", "390", "768", "1440", "1920"]).map(Number)) {
      await step(`look-${width}`, async () => {
        await size(width, height(width));
        await send("Emulation.setTouchEmulationEnabled", width <= 800 ? { enabled: true, maxTouchPoints: 1 } : { enabled: false });
        for (const theme of picked("UX_THEMES", ["noir", "blanc"])) {
          await go(`${BASE}/`); await login(); await evaluate(`localStorage.setItem("helvyx-theme", "${theme}")`);
          const found = [];
          for (const [label, show] of pages.filter(([label]) => wanted.includes(label))) {
            await step(`look-${width}-${theme}-${label}`, async () => {
              await show();
              const faults = [...await evaluate(`${LAYOUT}(${width <= 390})`), ...await evaluate(CONTRAST)];
              const wide = await overflow();
              if (!wide.ok) faults.unshift(`overflow ${wide.scrollWidth} ${[...wide.offenders, ...wide.dialogs].join(", ")}`);
              found.push(...faults.map((fault) => `${label}: ${fault}`));
              await shot(`look-${width}-${theme}-${label}`);
              if (label === "login") { await login(); }
              if (label === "setup") { await evaluate(`localStorage.setItem("helvyx-theme", "${theme}")`); }
            });
          }
          record(`look-${width}-${theme}`, { ok: !found.length, count: found.length, faults: found });
        }
      });
    }
  }

  // ---------- agenda: the Mois and Jour views, on fixed dates far from today ----------
  if (!only || ["month", "day", "agenda-look", "agenda-cards"].includes(only)) {
    const at = (day, hour = 0, minute = 0) => `'${new Date(2030, 5, day, hour, minute).toISOString()}'`;
    sql(`INSERT INTO events (uid, title, start_at, end_at, all_day, manual, rrule) VALUES
      ('a1', 'Camp', ${at(6)}, ${at(12)}, 1, 1, NULL), ('a2', 'Voyage', ${at(7, 9)}, ${at(9, 17)}, 0, 1, NULL),
      ('a3', 'Fête', ${at(20, 22)}, ${at(21, 2)}, 0, 1, NULL), ('a4', 'Congé', ${at(18)}, ${at(19)}, 1, 1, NULL),
      ('a5', 'Chorale', ${at(4, 18)}, ${at(4, 19)}, 0, 1, 'FREQ=WEEKLY'),
      ('b2', 'Stage', ${at(14, 9)}, ${at(17, 0)}, 0, 1, NULL), ('b1', 'Minuit', ${at(13, 22)}, ${at(14, 0)}, 0, 1, NULL), ('a6', '<b>R&D</b>', ${at(26, 9)}, ${at(26, 10)}, 0, 1, NULL), ('a7', 'B', ${at(26, 10)}, ${at(26, 11)}, 0, 1, NULL),
      ('a8', 'C', ${at(26, 11)}, ${at(26, 12)}, 0, 1, NULL), ('a9', 'D', ${at(26, 12)}, ${at(26, 13)}, 0, 1, NULL);
      INSERT INTO events (uid, title, start_at, all_day, manual) VALUES ('c1', 'Rameaux', '${new Date(2027, 2, 28).toISOString()}', 1, 1);
      INSERT INTO tasks (title, due_at, due_all_day, origin) VALUES ('Rendre le dossier', ${at(28, 23, 59)}, 1, 'manual'), ('Relire', ${at(26, 14)}, 0, 'manual');`);
    const month = async (day) => { await evaluate(`localStorage.setItem("helvyx-agenda-mode", "month")`); await go(`${BASE}/?view=calendar`); await evaluate(`HelvyxUI.openAgendaDay("${day}").then(() => HelvyxUI.backToMonth())`); await until(`document.activeElement?.dataset.day === "${day}"`); await sleep(200); };
    const pressed = () => evaluate(`document.querySelector('.agenda-views [aria-pressed="true"]')?.textContent.trim()`);
    const heading = () => evaluate(`document.querySelector(".agenda-title")?.textContent`);
    const desk = async () => { await size(1280, 800); await send("Emulation.setTouchEmulationEnabled", { enabled: false }); };
    const key = async (name) => { for (const type of ["keyDown", "keyUp"]) await send("Input.dispatchKeyEvent", { type, key: name, code: name, windowsVirtualKeyCode: { Enter: 13, PageUp: 33, PageDown: 34, End: 35, Home: 36, ArrowLeft: 37, ArrowUp: 38, ArrowRight: 39, ArrowDown: 40 }[name], ...(name === "Enter" ? { text: "\r" } : {}) }); await sleep(150); };
    const days = (title) => evaluate(`[...document.querySelectorAll("#pageView td")].filter((td) => [...td.querySelectorAll("li button")].some((b) => b.title === ${JSON.stringify(title)})).map((td) => td.querySelector("[data-day]").dataset.day.slice(5)).join(" ")`);
    // Mid-July: a full day, with an evening that ends after midnight.
    const on = (day, hour = 0, minute = 0) => `'${new Date(2030, 6, day, hour, minute).toISOString()}'`;
    sql(`INSERT INTO events (uid, title, start_at, end_at, all_day, manual, location) VALUES
      ('d1', 'Foire', ${on(10)}, ${on(11)}, 1, 1, NULL), ('d2', 'Atelier', ${on(10, 9)}, ${on(10, 11)}, 0, 1, 'Salle B204'),
      ('d3', 'Réunion', ${on(10, 10)}, ${on(10, 12)}, 0, 1, NULL), ('d4', 'Point', ${on(10, 10, 30)}, ${on(10, 10, 45)}, 0, 1, NULL),
      ('d5', 'Repas', ${on(10, 12)}, ${on(10, 13)}, 0, 1, NULL), ('d6', 'Concert', ${on(10, 22)}, ${on(11, 2)}, 0, 1, NULL),
      ('d7', 'Bref', ${on(11, 23, 50)}, ${on(12)}, 0, 1, NULL);
      INSERT INTO tasks (title, due_at, due_all_day, origin) VALUES ('Envoyer la facture', ${on(10, 16)}, 0, 'manual');`);
    const day = async (value) => { await evaluate(`localStorage.setItem("helvyx-agenda-mode", "day")`); await go(`${BASE}/?view=calendar`); await evaluate(`HelvyxUI.openAgendaDay("${value}")`); await until(`document.querySelector("[data-hours]")?.dataset.hours === "${value}"`); await sleep(300); };
    // Each block of the hour grid: title, hours from midnight as drawn, column / width in tenths.
    const blocks = () => evaluate(`(() => { const grid = document.querySelector("[data-hours]"); const zero = Number(grid.dataset.from); const box = grid.querySelector("ul").getBoundingClientRect(); return [...grid.querySelectorAll(".day-event")].map((b) => { const r = b.parentElement.getBoundingClientRect(); const hour = (y) => Math.round(((y - box.top) / 56 + zero) * 100) / 100; return { title: b.querySelector(".truncate").textContent, from: hour(r.top), to: hour(r.bottom), left: Math.round(100 * (r.left - box.left) / box.width), width: Math.round(100 * r.width / box.width), text: b.innerText.replace(/\\s+/g, " ") }; }); })()`);
    await desk(); await login();
    // Week and list, from Monday 9 September 2030. Sources 61, 67 and 62 have automatic colours that would meet; 63 is chosen, violet.
    const sept = (day, hour = 0) => `'${new Date(2030, 8, day, hour).toISOString()}'`;
    sql(`INSERT INTO sources (id, kind, name, config, color) VALUES (61, 'ics', 'Cours', '{"n":61}', NULL), (67, 'ics', 'Sport', '{"n":67}', NULL), (62, 'ics', 'Famille', '{"n":62}', NULL), (63, 'ics', 'Travail', '{"n":63}', '285');
      INSERT INTO items (id, source_id, kind, external_id, title) VALUES (961, 61, 'event', 'k61', 'Mathématiques'), (967, 67, 'event', 'k67', 'Course à pied'), (962, 62, 'event', 'k62', 'Souper'), (963, 63, 'event', 'k63', 'Réunion de projet');
      INSERT INTO events (uid, item_id, title, start_at, end_at, all_day, location) VALUES ('k61', 961, 'Mathématiques', ${sept(9, 8)}, ${sept(9, 10)}, 0, 'Salle B204'), ('k67', 967, 'Course à pied', ${sept(10, 12)}, ${sept(10, 13)}, 0, 'Bord du lac'),
        ('k62', 962, 'Souper', ${sept(13, 19)}, ${sept(13, 22)}, 0, NULL), ('k63', 963, 'Réunion de projet', ${sept(11, 10)}, ${sept(11, 12)}, 0, 'Salle 12');
      INSERT INTO events (uid, title, start_at, end_at, all_day, manual) VALUES ('k1', 'Marché', ${sept(13)}, ${sept(15)}, 1, 1);
      INSERT INTO tasks (title, due_at, due_all_day, origin) VALUES ('Réserver le train', ${sept(13, 16)}, 0, 'manual');
      INSERT INTO tasks (title, due_at, due_all_day, origin) VALUES ('Payer le loyer', '${new Date(new Date().setHours(0, 1, 0, 0)).toISOString()}', 0, 'manual');`);
    const view = async (mode, value) => { await evaluate(`localStorage.setItem("helvyx-agenda-mode", "${mode}")`); await go(`${BASE}/?view=calendar`); if (value) { await evaluate(`HelvyxUI.openAgendaDay("${value}").then(() => HelvyxUI.setAgendaMode("${mode}"))`); await until(`document.querySelector('.agenda-views [aria-pressed="true"]').textContent.trim() !== "Jour" && document.querySelector("#pageView").innerText.includes("Mathématiques")`); } await sleep(300); };
    if (!only || only === "agenda-cards") {
    await step("agenda-cards-colours", async () => {
      await view("week", "2030-09-09");
      const seen = await evaluate(`(() => {
        const hue = (el) => Number(getComputedStyle(el).getPropertyValue("--hue")), colour = (el) => getComputedStyle(el).backgroundColor;
        const legend = Object.fromEntries([...document.querySelectorAll(".calendar-filter")].map((l) => [l.innerText.trim(), { hue: hue(l), dot: colour(l.querySelector(".dot")) }]));
        const cards = Object.fromEntries([...document.querySelectorAll(".event-card")].map((c) => [c.querySelector(".event-card-title").textContent, { hue: hue(c), dot: colour(c.querySelector(".dot")), ground: colour(c), says: c.innerText, bold: Number(getComputedStyle(c.querySelector(".event-card-title")).fontWeight), icon: c.querySelector("svg")?.getBoundingClientRect().height || 0 }]));
        const task = [...document.querySelectorAll(".agenda-task")].find((t) => t.innerText.includes("Réserver"));
        return { legend, cards, task: { ring: getComputedStyle(task.querySelector(".ring-dot")).boxShadow, ground: colour(task) } };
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
      if (new Set(Object.values(seen.cards).map((card) => card.ground)).size < 5) faults.push("two calendars with one ground");
      if (!seen.task.ring.includes("inset") || Object.values(seen.cards).some((card) => card.ground === seen.task.ground)) faults.push("a task looks like an event");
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
    // An evening that ends after midnight is on both days, and the second says when it ends. Semaine says the same.
    await step("agenda-month-after-midnight", async () => {
      await month("2030-06-21");
      const cell = await evaluate(`document.querySelector('[data-day="2030-06-21"]').closest("td").querySelector("li button")?.textContent.trim()`);
      await evaluate(`HelvyxUI.setAgendaMode("week")`); await until(`document.querySelector(".agenda-week")`); await sleep(300);
      const week = await evaluate(`[...document.querySelectorAll(".agenda-week .agenda-day")].filter((day) => day.innerText.includes("Fête")).map((day) => day.querySelector(".agenda-day-num").textContent + " " + day.querySelector(".event-card-time").textContent.trim()).join(" | ")`);
      // Three days that end at midnight: the last one is Sunday, not Monday.
      await evaluate("HelvyxUI.shiftAgenda(-1)"); await sleep(900);
      const stage = await evaluate(`[...document.querySelectorAll(".agenda-week .event-card")].filter((card) => card.innerText.includes("Stage")).map((card) => card.querySelector(".event-card-time").textContent.trim()).join(" | ")`);
      record("agenda-month-after-midnight", { stage, ok: stage === "09:00, jusqu’au dim. 16 juin minuit | Jusqu’au dim. 16 juin minuit | jusqu’à minuit" && cell === "jusqu’à 02:00" && week === "20 22:00–02:00 | 21 jusqu’à 02:00", cell, week });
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
      record("agenda-month-bar", { ok: seen.parts === 6 && seen.joined && seen.ends === "8px 0px | 0px 0px | 0px 8px" && seen.one === 1 && seen.dot && phone === 2, ...seen, phone });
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
    if (!only || only === "day") {
    await step("agenda-day-hours", async () => {
      await day("2030-07-10");
      const seen = (await blocks()).map((b) => `${b.title} ${b.from}-${b.to} ${b.left}/${b.width}`).join(" | ");
      const above = await evaluate(`document.querySelector(".day-whole").innerText.replace(/\\s+/g, " ")`);
      const expected = "Atelier 9-11 0/33 | Réunion 10-12 33/33 | Point 10.5-10.96 67/33 | Repas 12-13 0/100 | Concert 22-24 0/100";
      record("agenda-day-hours", { ok: seen === expected && above.includes("Foire") && above.includes("Envoyer la facture") && await heading() === "Mercredi 10 juillet 2030", seen, expected, above });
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
    // Today: beside the hours what is due and what comes next, above them on the phone. The present time covers no hour.
    await step("agenda-day-beside", async () => {
      const now = new Date(), later = new Date(Math.min(now.getTime() + 60000, new Date(now).setHours(23, 59, 0, 0)));
      sql(`INSERT INTO events (uid, title, start_at, end_at, all_day, manual) VALUES ('n1', 'Tout à l’heure', '${new Date(later.getTime() + 59000).toISOString()}', '${new Date(later.getTime() + 3600000).toISOString()}', 0, 1)`);
      const seen = [];
      for (const width of [1280, 390]) {
        await size(width, height(width));
        await evaluate(`localStorage.setItem("helvyx-agenda-mode", "day")`); await go(`${BASE}/?view=calendar`); await sleep(400);
        seen.push(await evaluate(`(() => { const side = document.querySelector(".day-whole"), grid = document.querySelector("[data-hours]"); const a = side.getBoundingClientRect(), b = grid.getBoundingClientRect(); const label = document.querySelector(".day-now .type-meta").getBoundingClientRect(); return { place: a.left >= b.right ? "beside" : a.bottom <= b.top ? "above" : "?", width: Math.round(a.width), parts: [...side.querySelectorAll("h3")].map((h) => h.textContent).join(), next: [...side.querySelectorAll("section")].at(-1).innerText.includes("Tout à l’heure"), covered: [...grid.querySelectorAll("[aria-hidden] span")].filter((h) => { const r = h.getBoundingClientRect(); return r.bottom - 1 > label.top && r.top + 5 < label.bottom; }).length }; })()`));
      }
      await desk(); sql("DELETE FROM events WHERE uid = 'n1'");
      record("agenda-day-beside", { ok: seen[0].place === "beside" && seen[0].width >= 300 && seen[0].width <= 360 && seen[1].place === "above" && seen.every((s) => s.parts === "À rendre ce jour,Ensuite" && s.next && !s.covered), seen });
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
    for (const width of picked("UX_WIDTHS", ["320", "390", "768", "801", "900", "950", "1280", "1920", "2560"]).map(Number)) for (const theme of picked("UX_THEMES", ["noir", "blanc"])) {
      await step(`agenda-month-${width}-${theme}`, async () => {
        await size(width, height(width)); await send("Emulation.setTouchEmulationEnabled", width <= 800 ? { enabled: true, maxTouchPoints: 1 } : { enabled: false });
        await evaluate(`localStorage.setItem("helvyx-theme", "${theme}")`);
        await month("2030-06-26");
        const wide = await overflow();
        const across = await evaluate(`document.querySelector(".agenda").getBoundingClientRect().width / innerWidth`);
        const faults = [...await evaluate(`${LAYOUT}(${width <= 390})`), ...await evaluate(CONTRAST), ...(wide.ok ? [] : [`overflow ${wide.scrollWidth} ${wide.offenders.join(", ")}`])];
        if (width >= 1280 && across < 0.9) faults.push(`only ${Math.round(across * 100)} % of the width`);
        record(`agenda-month-${width}-${theme}`, { ok: !faults.length, faults });
        await shot(`agenda-month-${width}-${theme}`);
      });
      for (const mode of ["week", "list"]) await step(`agenda-${mode}-${width}-${theme}`, async () => {
        const faults = [];
        for (const value of ["", "2030-09-09"]) {
          await view(mode, value);
          const wide = await overflow();
          const across = await evaluate(`document.querySelector(".agenda").getBoundingClientRect().width / innerWidth`);
          if (width >= 1280 && across < 0.9) faults.push(`only ${Math.round(across * 100)} % of the width`);
          faults.push(...await evaluate(`${LAYOUT}(${width <= 390})`), ...await evaluate(CONTRAST), ...(wide.ok ? [] : [`overflow ${wide.scrollWidth} ${wide.offenders.join(", ")}`]));
          const card = await evaluate(`Math.max(...[...document.querySelectorAll(".agenda-day")].map((d) => d.getBoundingClientRect().width))`);
          if (mode === "list" && card > 800) faults.push(`a day ${Math.round(card)} px wide`);
          faults.push(...await evaluate(`[...document.querySelectorAll(".agenda-day *")].filter((e) => !e.closest(".visually-hidden") && e.getBoundingClientRect().right > e.closest(".agenda-day").getBoundingClientRect().right - 7).map((e) => "wider than its day by " + Math.round(e.getBoundingClientRect().right - e.closest(".agenda-day").getBoundingClientRect().right + 8) + " " + (e.getAttribute("class") || e.tagName).split(" ")[0])`));
          await shot(`agenda-${mode}${value ? "" : "-today"}-${width}-${theme}`);
        }
        record(`agenda-${mode}-${width}-${theme}`, { ok: !faults.length, faults });
      });
      await step(`agenda-day-${width}-${theme}`, async () => {
        const faults = [];
        for (const value of ["2030-07-10", "2030-07-11"]) {
          await day(value);
          const wide = await overflow();
          faults.push(...await evaluate(`${LAYOUT}(${width <= 390})`), ...await evaluate(CONTRAST), ...(wide.ok ? [] : [`overflow ${wide.scrollWidth} ${wide.offenders.join(", ")}`]));
          if (value === "2030-07-10") await shot(`agenda-day-${width}-${theme}`);
        }
        await evaluate(`HelvyxUI.setAgendaMode("day")`); await evaluate("HelvyxUI.shiftAgenda(0)"); await sleep(500);
        await shot(`agenda-day-today-${width}-${theme}`);
        record(`agenda-day-${width}-${theme}`, { ok: !faults.length, faults });
      });
    }
    }
    await evaluate(`localStorage.removeItem("helvyx-agenda-mode")`);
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
        // The error is on screen, wherever the form was scrolled.
        await edit(trip.id);
        await set({ title: "" });
        await evaluate(`document.querySelectorAll("#eventDialog, #eventDialog *").forEach((el) => { el.scrollTop = 0; })`);
        await save();
        seen.error = await evaluate(`(() => { const box = document.querySelector("#eventDialog .form-error"); const r = box.getBoundingClientRect(); const top = document.elementFromPoint(r.left + 5, r.top + r.height / 2); return box.textContent + (box.contains(top) ? " (on screen)" : " (hidden)"); })()`);
        await evaluate(`(() => { const d = document.querySelector("#eventDialog"); delete d.querySelector("form").dataset.dirty; d.close(); })()`);
        const expected = { says: "Finit le lendemain, dimanche 11 août.", created: "8/10 22:00 - 8/11 02:00", opened: "Finit le lendemain, dimanche 11 août.", kept: "8/10 22:00 - 8/11 02:00", sameDay: "", shortened: "8/10 22:00 - 8/10 23:30", lengthened: "8/10 22:00 - 8/11 01:00", trip: "Finit le jeudi 22 août.", tripKept: "8/20 09:00 - 8/22 17:00", error: "Donne un titre à l’événement. (on screen)" };
        record(`event-form-${width}`, { ok: Object.keys(expected).every((name) => seen[name] === expected[name]), wrong: Object.keys(expected).filter((name) => seen[name] !== expected[name]).map((name) => [name, seen[name], expected[name]]) });
      });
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
    for (const width of picked("UX_WIDTHS", ["1280", "390"]).map(Number)) {
      const at = `actions-${width}`;
      const title = `Action ${width}`;
      let id;
      const act = (name, run) => step(`${at}-${name}`, async () => { await shut(); record(`${at}-${name}`, { ok: Boolean(await run()) }); });
      await size(width, height(width));
      await go(`${BASE}/`); await login(); await evaluate("localStorage.clear()");
      await act("add", async () => {
        await go(`${BASE}/?view=tasks`);
        await evaluate("HelvyxUI.openTaskComposer()");
        await until('document.querySelector("dialog[open] [name=quick]")');
        await fill("dialog[open] [name=quick]", title);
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
        return eventually(() => posts.slice(before).includes("/api/sync"));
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
        sql(`PRAGMA busy_timeout = 5000; INSERT INTO items (source_id, external_id, kind, title) SELECT 50, '${at}-${name}-' || value, 'mail', '${name} ' || value FROM json_each('[1,2,3]')`);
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
        const chosen = await click('.theme-choice label:has(input[value="blanc"])');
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
