#!/usr/bin/env node
// Statistiques on the screen: the figures of GET /api/stats for each period, none of them twice, the empty page,
// the same days on Aujourd’hui, and no sideways scroll. How each figure is counted is tested in crates/core/src/stats.rs.
//
//   scripts/test-db.sh start && cargo build -p helvyx-cli && node scripts/test-stats-ui.mjs
//
// Throwaway server, database and browser profile. Needs `chromium` (or CHROMIUM=/path); HELVYX_BIN picks another binary.
// SHOTS=/some/folder also writes screenshots there, HEIGHT=2400 tall ones; nothing is written without it.
import { execFileSync, spawn } from "node:child_process";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { createServer } from "node:net";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";

const BIN = process.env.HELVYX_BIN || resolve(import.meta.dirname, "../target/debug/helvyx");
const sleep = (ms) => new Promise((done) => setTimeout(done, ms));
const freePort = () => new Promise((done) => { const probe = createServer().listen(0, "127.0.0.1", () => { const { port } = probe.address(); probe.close(() => done(port)); }); });
const until = async (test, ms = 8000) => { for (const end = Date.now() + ms; Date.now() < end; await sleep(50)) { const value = await test(); if (value) return value; } return null; };
const tmp = mkdtempSync(join(tmpdir(), "helvyx-stats-ui-"));
const [port, cdp] = [await freePort(), await freePort()];
const BASE = `http://127.0.0.1:${port}`;
const DB = `helvyx_stats_ui_${process.pid}`;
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
const same = (name, seen, expected) => check(name, JSON.stringify(seen) === JSON.stringify(expected), { seen, expected });

// A category with markup in its name: text from outside stays text.
const XSS = "<img src=x onerror=window.__xss=1>";
// [days ago it was finished, days from due to done or null, category]
const DONE = [
  [0, 0, "Maths"], [0, 2, "Maths"], [1, -3, "Réseaux"], [1, null, null], [2, 0, "Réseaux"], [4, 1, "Maths"], [5, 0, "Projet de semestre avec un nom très long"],
  [9, 0, "Maths"], [12, 3, XSS], [20, -1, "Perso"], [33, 0, "Perso"], [50, 5, "Admin"], [70, 0, null], [83, null, "Admin"],
  ...Array.from({ length: 9 }, (_, i) => [15, 0, `Catégorie ${i}`]),
];
const DATA = `
  ${DONE.map(([ago, delay, category]) => `INSERT INTO tasks (title, status, done_at, due_at, due_all_day, category, origin) VALUES ('t', 'done', now() - interval '${ago} days',
    ${delay === null ? "NULL" : `now() - interval '${ago + delay} days'`}, true, ${category ? `'${category}'` : "NULL"}, 'manual');`).join("\n")}
  INSERT INTO tasks (title, due_at, origin) VALUES ('retard', now() - interval '2 days', 'manual'), ('retard', now() - interval '9 days', 'manual'),
    ('à venir', now() + interval '1 day', 'manual'), ('à venir', now() + interval '3 days', 'manual'), ('à venir', now() + interval '3 days', 'manual'), ('loin', now() + interval '40 days', 'manual'), ('un jour', NULL, 'manual');
  INSERT INTO events (uid, title, start_at, end_at, category) VALUES ('a', 'Cours', now() - interval '3 days', now() - interval '3 days' + interval '90 minutes', 'Études'),
    ('b', 'Stage', now() - interval '40 days', now() - interval '40 days' + interval '8 hours', NULL), ('c', 'Labo', now() + interval '2 days', now() + interval '2 days' + interval '3 hours', 'Études');
  INSERT INTO sources (kind, name, config, last_status, last_sync_at) VALUES ('ics', 'Moodle', '1', 'ok', now()), ('ics', 'Outlook', '2', 'error', now());`;

try {
  psql(`CREATE DATABASE ${DB}`);
  const env = { ...process.env, HELVYX_CONFIG: join(tmp, "config.toml"), HELVYX_DATA_DIR: join(tmp, "data"), HELVYX_LANG: "fr", HELVYX_DATABASE_URL: `postgres://postgres:test@127.0.0.1:55432/${DB}` };
  writeFileSync(env.HELVYX_CONFIG, `[server]\nbind = "127.0.0.1"\nport = ${port}\n[sync]\nrun_on_start = false\n`);
  execFileSync(BIN, ["user", "add", "ux", "--password-stdin"], { env, input: "ux-check-password\n", stdio: ["pipe", "ignore", "inherit"] });
  server = spawn(BIN, ["serve", "--port", String(port)], { env, stdio: "ignore" });
  if (!await until(() => fetch(`${BASE}/healthz`).then((r) => r.ok, () => false), 20000)) throw new Error("server did not start");
  chrome = spawn(process.env.CHROMIUM || "chromium", ["--headless=new", `--remote-debugging-port=${cdp}`, "--no-first-run", "--disable-gpu", "--window-size=1280,900", `--user-data-dir=${join(tmp, "chrome")}`, "about:blank"], { stdio: "ignore", detached: true });
  if (!await until(() => fetch(`http://127.0.0.1:${cdp}/json/version`).then(() => true, () => false), 20000)) throw new Error("chromium did not start");

  const target = await (await fetch(`http://127.0.0.1:${cdp}/json/new?${encodeURIComponent(BASE)}`, { method: "PUT" })).json();
  const socket = new WebSocket(target.webSocketDebuggerUrl);
  await new Promise((done) => { socket.onopen = done; });
  const waiting = new Map();
  let last = 0;
  const errors = [];
  socket.onmessage = (message) => {
    const data = JSON.parse(message.data);
    if (data.method === "Runtime.exceptionThrown") errors.push(data.params.exceptionDetails.exception?.description);
    waiting.get(data.id)?.(data.result);
    waiting.delete(data.id);
  };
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
  const shot = async (name) => { if (process.env.SHOTS) writeFileSync(join(process.env.SHOTS, `${name}.png`), Buffer.from((await send("Page.captureScreenshot")).data, "base64")); };
  const size = (width) => send("Emulation.setDeviceMetricsOverride", { width, height: Number(process.env.HEIGHT) || 900, deviceScaleFactor: 1, mobile: false });
  const texts = (selector) => js(`[...document.querySelectorAll(${JSON.stringify(selector)})].map((node) => node.textContent.trim())`);
  const get = (path) => js(`fetch(${JSON.stringify(path)}).then((r) => r.json())`);
  const load = async () => {
    await send("Page.navigate", { url: BASE });
    if (!await until(() => js(`!!window.HelvyxUI && !!document.querySelector("[data-view]")`))) throw new Error("the app did not start");
  };
  const open = async (view, ready) => {
    await js(`HelvyxUI.navigate(${JSON.stringify(view)})`);
    if (!await until(() => js(`!!document.querySelector(${JSON.stringify(`#pageView ${ready}`)})`))) throw new Error(`${view} did not open`);
  };
  const number = (value, digits = 0) => Number(value).toLocaleString("fr-FR", { maximumFractionDigits: digits });
  const sideways = () => js(`(() => { const main = document.querySelector(".app-main"), page = document.scrollingElement;
    return [page.scrollWidth - page.clientWidth, main.scrollWidth - main.clientWidth]; })()`);

  await send("Page.enable");
  await send("Runtime.enable");
  if (!await until(() => js(`location.origin === ${JSON.stringify(BASE)} && document.readyState === "complete"`))) throw new Error("the page did not load");
  await js(`localStorage.setItem("helvyx-lang", "fr"); fetch("/api/login", { method: "POST", headers: { "Content-Type": "application/json" }, body: JSON.stringify({ username: "ux", password: "ux-check-password" }) }).then((r) => r.status)`);

  // ---------- Nothing yet ----------
  await load();
  await open("stats", "#statPunctuality");
  same("empty: 30 days unless chosen", await texts('[data-period][aria-pressed="true"]'), ["30 jours"]);
  same("empty: no figure and no chart", await js(`document.querySelectorAll("[data-figure], [data-chart]").length`), 0);
  same("empty: one action, one drawing", await js(`[document.querySelectorAll("#pageView .empty-action").length, document.querySelectorAll("#pageView .art").length]`), [1, 1]);
  await shot("empty");

  // ---------- Too little ----------
  psql(`\\c ${DB}\nINSERT INTO tasks (title, status, done_at, due_at, origin) VALUES ('t', 'done', now(), now(), 'manual');`);
  await open("today", ".td");
  await open("stats", "[data-figure]");
  const little = (await texts(".stats-fact.is-missing"))[0] ?? "";
  check("one task: the page says what is missing, no percentage", little.includes("il faut 5 tâches") && little.includes("tu en as 1") && !(await texts("#statPunctuality"))[0].includes("%"), little);

  // ---------- The figures of the API, for each period ----------
  psql(`\\c ${DB}\nDELETE FROM tasks;\n${DATA}`);
  let week;
  for (const [period, label, bars] of [["7d", "7 jours", 7], ["30d", "30 jours", 30], ["12w", "12 semaines", 12]]) {
    // The old figures leave as one strip and the mark slides; then nothing of the movement is left.
    const other = (await js(`localStorage.getItem("helvyx-stats-period")`) || "30d") !== period;
    await js(`document.querySelector('[data-period="${period}"]').click()`);
    if (other) check(`${period}: the change of period moves`, await until(() => js(`Boolean(document.querySelector(".stats-periods > .whoosh-indicator") && document.querySelector(".whoosh-stage > .whoosh-ghost"))`), 2000));
    if (!await until(() => js(`!document.querySelector(".whoosh-stage, .whoosh-indicator")`), 3000)) throw new Error("the movement did not end");
    if (!await until(async () => (await texts('[data-period][aria-pressed="true"]'))[0] === label)) throw new Error(`${period} was not shown`);
    const api = await get(`/api/stats?period=${period}`);
    const p = api.punctuality, c = api.coming;
    if (period === "7d") week = p;
    const shown = await js(`[...document.querySelectorAll("#pageView [data-figure]")].map((node) => [node.dataset.figure, node.textContent])`);
    const expected = { finished: number(p.finished.value), on_time_rate: number(p.on_time_rate.value), average_delay_days: number(Math.abs(p.average_delay_days.value), 1), active_days: number(p.active_days.value),
      on_time: number(p.on_time.value), late: number(p.late.value), no_due: number(p.no_due.value), overdue: number(c.overdue.value), open: number(c.open.value), due: number(c.due.value), hours: `${number(c.hours.value, 1)} h` };
    same(`${period}: each figure of the API is shown, exactly once`, shown.sort(), Object.entries(expected).sort());
    check(`${period}: the data is not empty`, p.finished.value > 5 && c.overdue.value === 2 && c.due.value === 3, api);
    const totals = await js(`[...document.querySelectorAll('[data-chart="days"] .ink-day')].map((day) => Number(day.title.match(/: (\\d+)/)[1]))`);
    same(`${period}: ${bars} bars, their sum is the figure`, [totals.length, totals.reduce((a, b) => a + b, 0)], [bars, p.finished.value]);
    same(`${period}: each day to come`, await js(`[...document.querySelectorAll(".stats-days tbody tr")].map((row) => [...row.querySelectorAll("td")].map((cell) => cell.textContent.trim()))`),
      c.days.value.map((day) => [number(day.due), `${number(day.hours, 1)} h`]));
    for (const [name, rows, format] of [["categories", api.time.categories.value.map((r) => [r.name ?? "Sans catégorie", r.finished]), number], ["modules", api.time.modules.value.map((r) => [r.name ?? "Sans module", r.hours]), (hours) => `${number(hours, 1)} h`]]) {
      const cut = rows.length > 9 ? 8 : rows.length;
      const rest = rows.slice(cut);
      const list = [...rows.slice(0, cut), ...(rest.length ? [[`${rest.length} autres`, rest.reduce((sum, row) => sum + row[1], 0)]] : [])];
      same(`${period}: ${name}, nothing left out`, await js(`[...document.querySelectorAll('[data-chart="${name}"] li')].map((row) => [row.querySelector(".stats-name").textContent, row.querySelector(".stats-figures").textContent])`), list.map(([label, value]) => [label, format(value)]));
    }
    const red = await js(`(() => { const probe = document.createElement("i"); probe.style.color = "var(--rub)"; document.body.append(probe); const rub = getComputedStyle(probe).color; probe.remove();
      return [...document.querySelectorAll("#pageView .app-main *, #pageView *")].filter((node) => { const style = getComputedStyle(node); return style.color === rub || style.backgroundImage.includes(rub) || style.backgroundColor === rub; }).map((node) => node.closest(".stats-fact")?.querySelector("[data-figure]")?.dataset.figure ?? node.className); })()`);
    same(`${period}: red only on what is overdue`, [...new Set(red)], ["overdue"]);
    // ---------- No sideways scroll ----------
    const wide = [];
    let dates = 0;
    for (const width of [320, 390, 768, 1200, 1440, 1920, 3840]) {
      await size(width);
      await sleep(120);
      const over = await sideways();
      if (over.some((px) => px > 0)) wide.push([width, over]);
      if (width < 768 && await js(`document.querySelector(".page-subtitle").offsetHeight > 10 && document.querySelector(".page-subtitle").textContent.startsWith("Du ")`)) dates++;
      await shot(`${period}-${width}`);
    }
    same(`${period}: the dates are on the page, on a phone too`, dates, 2);
    same(`${period}: no sideways scroll from 320 to 3840 px`, wide, []);
    await size(1280);
  }
  same("sections in the order of the questions", await texts(".stats-question h2"), ["Est-ce que je suis à l’heure ?", "Qu’est-ce qui arrive ?", "Où passe mon temps ?"]);
  same("the focus stays on the chosen period", await js(`document.activeElement.dataset.period`), "12w");
  check("a name with markup stays text", !await js("window.__xss"));
  check("one line about the sources", (await texts(".stats-sources"))[0]?.startsWith("Sources en erreur : 1 sur 2."), await texts(".stats-sources"));

  // ---------- Kept on this device, and the same days on Aujourd’hui ----------
  await load();
  await open("today", ".is-done");
  same("Aujourd’hui: the same three totals as 7 days", await js(`[...document.querySelectorAll("#pageView .ink-key [data-figure]")].map((node) => node.textContent)`), [week.on_time, week.late, week.no_due].map((f) => number(f.value)));
  same("Aujourd’hui: the same days", await js(`[...document.querySelectorAll("#pageView .is-done .ink-day")].map((day) => Number(day.title.match(/: (\\d+)/)[1]))`), week.days.value.map((day) => day.on_time + day.late + day.no_due));
  await shot("today");
  await open("stats", "[data-figure]");
  same("the period is kept after a reload", await texts('[data-period][aria-pressed="true"]'), ["12 semaines"]);
  await js(`document.querySelector(".stats-sources button").click()`);
  check("the sources lead to Réglages, their section open", await until(() => js(`document.querySelector('.settings-pane[data-section="sync"]')?.hidden === false`)));
  same("no script error", errors, []);
} catch (error) {
  console.log(`FAIL ${error.stack}`);
  failed.push("crash");
}
console.log(failed.length ? `\n${failed.length} failed` : "\nall passed");
stop(failed.length ? 1 : 0);
