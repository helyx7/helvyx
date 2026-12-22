#!/usr/bin/env node
// Headless check of the web UI (issue #94): no horizontal scroll on every page at phone, tablet and
// desktop widths, phone « Retour » + history.back() closes what is open, no sideways swipe, origin chip.
//
//   scripts/test-db.sh start && cargo build -p helvyx-cli && node scripts/test-ux.mjs [screenshot-dir]
//
// Starts a throwaway server (temp data, port 8797) with sample data, drives Chromium over the
// DevTools protocol (no npm package), writes one PNG per page and width plus results.json.
// Needs `chromium` (or CHROMIUM=/path) and the test database container (its own database in it). Exit code 1 when a check fails.
import { spawn, execFileSync } from "node:child_process";
import { mkdirSync, mkdtempSync, writeFileSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";

const ROOT = resolve(import.meta.dirname, "..");
const BIN = join(ROOT, "target/debug/helvyx");
const OUT = resolve(process.argv[2] || join(tmpdir(), "helvyx-ux-shots"));
const PORT = 8797;
const CDP_PORT = 9337;
const BASE = `http://127.0.0.1:${PORT}`;
const WIDTHS = [[320, 640], [360, 780], [390, 844], [768, 1024], [1024, 768], [1280, 800], [1920, 1080]];
const VIEWS = ["today", "tasks", "calendar", "inbox", "documents", "notes", "stats", "trash", "settings"];
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

// ---------- throwaway server with sample data ----------
const tmp = mkdtempSync(join(tmpdir(), "helvyx-ux-"));
const DB = `helvyx_ux_${process.pid}`;
const psql = (db, query) => execFileSync("docker", ["exec", "-i", "helvyx-pg-test", "psql", "-X", "-q", "-v", "ON_ERROR_STOP=1", "-U", "postgres", "-d", db], { input: query });
psql("postgres", `CREATE DATABASE ${DB}`);
const env = { ...process.env, HELVYX_CONFIG: join(tmp, "config.toml"), HELVYX_DATA_DIR: join(tmp, "data"),
  HELVYX_DATABASE_URL: `postgres://postgres:test@127.0.0.1:55432/${DB}` };
mkdirSync(join(tmp, "notes"), { recursive: true });
mkdirSync(OUT, { recursive: true });
writeFileSync(env.HELVYX_CONFIG, `[server]\nbind = "127.0.0.1"\nport = ${PORT}\n`);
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
  INSERT INTO events (uid, title, start_at, manual) VALUES ('m2', 'Dentiste', date_trunc('hour', now()) + interval '1 day', 1);`);
const MAIL_TASK = 900;
const server = spawn(BIN, ["serve", "--port", String(PORT)], { env, stdio: "ignore", detached: true });
const chrome = spawn(process.env.CHROMIUM || "chromium", ["--headless=new", `--remote-debugging-port=${CDP_PORT}`, "--no-first-run",
  "--hide-scrollbars", "--disable-renderer-backgrounding", "--disable-background-timer-throttling",
  "--disable-backgrounding-occluded-windows", "--disable-gpu", `--user-data-dir=${join(tmp, "chrome")}`, "about:blank"], { stdio: "ignore", detached: true });
// `chromium` is often a wrapper script: kill the whole process group, or the browser outlives the check.
const killGroup = (child) => { try { process.kill(-child.pid, "SIGTERM"); } catch { /* already gone */ } };
const stop = () => { killGroup(chrome); killGroup(server); rmSync(tmp, { recursive: true, force: true });
  try { psql("postgres", `DROP DATABASE IF EXISTS ${DB} WITH (FORCE)`); } catch { /* container already stopped */ } };
process.on("SIGINT", () => { stop(); process.exit(130); });
process.on("SIGTERM", () => { stop(); process.exit(143); });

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
const waiting = new Map();
ws.addEventListener("message", (m) => {
  const d = JSON.parse(m.data);
  if (process.env.UX_DEBUG) console.log("cdp", String(m.data).slice(0, 160));
  if (d.id && waiting.has(d.id)) { waiting.get(d.id)(d); waiting.delete(d.id); }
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
const until = async (expression) => {
  for (let i = 0; i < 50; i++) { if (await evaluate(`Boolean(${expression})`).catch(() => false)) return; await sleep(200); }
};
const loaded = '!document.querySelector("#pageView .skeleton, #pageView [aria-busy=\\"true\\"]") && document.querySelector("#pageView .page-head")';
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
  await size(1280, 800);
  await go(`${BASE}/`);
  await evaluate(`fetch("/api/login", { method: "POST", headers: { "Content-Type": "application/json" }, body: JSON.stringify({ username: "ux", password: "ux-check-password" }) }).then((r) => r.status)`);
  for (const [w, h] of WIDTHS) {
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
    await shot("390-origin");
    await evaluate(`history.back()`);
    await sleep(800);
    const closed = await evaluate(`!document.querySelector("dialog[open]")`);
    const ok = chip === "Mail" && text.includes("Rendu du rapport de stage") && text.includes("prof.martin@ecole.example") && text.includes("example.org") && closed;
    record("390-origin", { ok, chip, panel: text.slice(0, 240), closedByHistoryBack: closed });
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
} finally {
  ws.close();
  stop();
}
console.log(`${results.length - failures.length}/${results.length} checks passed. Screenshots: ${OUT}`);
for (const label of failures) console.log("FAIL", JSON.stringify(results.find((r) => r.label === label)));
process.exit(failures.length ? 1 : 0);
