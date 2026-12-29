#!/usr/bin/env node
// The everyday path, with a real mouse, keyboard and finger: no click is lost after typing, no typed text either, Back
// finds the place again, Statistiques speaks at once, a decision leads to the next.
//
//   scripts/test-db.sh start && cargo build -p helvyx-cli && node scripts/test-flow.mjs
//
// Throwaway server, database and browser profile. Needs `chromium` (or CHROMIUM=/path); HELVYX_BIN picks another binary.
// BROWSER=firefox runs the same steps in Firefox (or FIREFOX=/path). UX_ONLY=click,place,stats,next,lead,typing,event,open,pane,clock,date runs some parts.
// CLOCK=24 gives Chromium a 24-hour clock, for the part "clock".
// SHOTS=/some/folder writes screenshots there.
import { execFileSync, spawn } from "node:child_process";
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { freePort } from "./test-ports.mjs";

const BIN = process.env.HELVYX_BIN || resolve(import.meta.dirname, "../target/debug/helvyx");
const FIREFOX = process.env.BROWSER === "firefox";
const only = process.env.UX_ONLY?.split(",");
const sleep = (ms) => new Promise((done) => setTimeout(done, ms));
const until = async (test, ms = 15000) => { for (const end = Date.now() + ms; Date.now() < end; await sleep(50)) { const value = await test(); if (value) return value; } return null; };
const tmp = mkdtempSync(join(tmpdir(), "helvyx-flow-"));
const [port, remote] = [await freePort(), await freePort()];
const BASE = `http://127.0.0.1:${port}`;
const DB = `helvyx_flow_${process.pid}`;
const psql = (query) => execFileSync("docker", ["exec", "-i", "helvyx-pg-test", "psql", "-X", "-q", "-v", "ON_ERROR_STOP=1", "-U", "postgres"], { input: query });

let server, browser;
const stop = (code) => {
  try { process.kill(-browser.pid, "SIGKILL"); } catch { /* not started, or gone */ }
  server?.kill();
  setTimeout(() => {
    try { psql(`DROP DATABASE IF EXISTS ${DB} WITH (FORCE)`); } catch { /* container already stopped */ }
    rmSync(tmp, { recursive: true, force: true, maxRetries: 5 });
    process.exit(code);
  }, 500);
};
process.on("SIGTERM", () => stop(2));
setTimeout(() => { console.log("FAIL timeout"); stop(2); }, 360000).unref();

const failed = [];
const check = (name, ok, seen = "") => { console.log(`${ok ? "ok  " : "FAIL"} ${name}${ok ? "" : ` ${JSON.stringify(seen)}`}`); if (!ok) failed.push(name); };

// A date field follows the language of the computer: here month, day, year.
const AMERICAN = { ...process.env, LC_ALL: "C.UTF-8", LANGUAGE: process.env.CLOCK === "24" ? "en_GB" : "en_US" };
// ---------- One hand for two browsers: DevTools in Chromium, WebDriver BiDi in Firefox ----------
const KEYS = { Backspace: ["\uE003", 8], Enter: ["\uE007", 13, "\r"], Escape: ["\uE00C", 27], Tab: ["\uE004", 9], ArrowLeft: ["\uE012", 37], ArrowRight: ["\uE014", 39], End: ["\uE010", 35], Home: ["\uE011", 36] };
async function connect(url) {
  const socket = new WebSocket(url);
  await new Promise((done, fail) => { socket.onopen = done; socket.onerror = () => fail(new Error(`no answer at ${url}`)); });
  const waiting = new Map();
  let last = 0;
  socket.onmessage = (message) => { const data = JSON.parse(message.data); waiting.get(data.id)?.(data); waiting.delete(data.id); };
  return (method, params = {}) => new Promise((done, fail) => {
    const limit = setTimeout(() => fail(new Error(`the browser gave no answer to ${method} in 30 s`)), 30000);
    waiting.set(++last, (data) => { clearTimeout(limit); if (data.error) fail(new Error(`${method}: ${JSON.stringify(data.error)} ${data.message ?? ""}`)); else done(data.result); });
    socket.send(JSON.stringify({ id: last, method, params }));
  });
}
async function chromium() {
  browser = spawn(process.env.CHROMIUM || "chromium", ["--headless=new", `--remote-debugging-port=${remote}`, "--no-first-run", "--disable-gpu", `--user-data-dir=${join(tmp, "profile")}`, "about:blank"], { stdio: "ignore", detached: true, env: AMERICAN });
  if (!await until(() => fetch(`http://127.0.0.1:${remote}/json/version`).then(() => true, () => false), 30000)) throw new Error("chromium did not start");
  const target = await (await fetch(`http://127.0.0.1:${remote}/json/new?about:blank`, { method: "PUT" })).json();
  return chromiumTab(await connect(target.webSocketDebuggerUrl));
}
async function chromiumTab(send) {
  await send("Page.enable");
  const mouse = (type, x, y, button = "left") => send("Input.dispatchMouseEvent", { type, x, y, button: type === "mouseMoved" ? "none" : button, buttons: type === "mousePressed" ? 1 : 0, clickCount: 1 });
  const touch = (type, points) => send("Input.dispatchTouchEvent", { type, touchPoints: points.map(([x, y]) => ({ x, y })) });
  return {
    js: async (expression) => {
      const answer = await send("Runtime.evaluate", { expression, awaitPromise: true, returnByValue: true });
      if (answer.exceptionDetails) throw new Error(`${expression.slice(0, 160)}: ${answer.exceptionDetails.exception?.description}`);
      return answer.result.value;
    },
    goto: (url) => send("Page.navigate", { url }),
    size: async (width, height) => {
      await send("Emulation.setDeviceMetricsOverride", { width, height, deviceScaleFactor: 1, mobile: width < 768 });
      await send("Emulation.setTouchEmulationEnabled", { enabled: width < 768, maxTouchPoints: 1 });
    },
    // A hand holds the button for a moment: what is drawn again meanwhile loses the click.
    click: async (x, y, hold = 90) => { await mouse("mouseMoved", x, y); await mouse("mousePressed", x, y); await sleep(hold); await mouse("mouseReleased", x, y); },
    slide: async (points, hold = 30) => { await touch("touchStart", [points[0]]); for (const point of points.slice(1)) { await sleep(hold); await touch("touchMove", [point]); } await sleep(hold); await touch("touchEnd", []); },
    back: async () => { await mouse("mousePressed", 5, 300, "back"); await mouse("mouseReleased", 5, 300, "back"); },
    type: async (text) => { for (const key of text) await send("Input.dispatchKeyEvent", { type: "keyDown", key, text: key }).then(() => send("Input.dispatchKeyEvent", { type: "keyUp", key })); },
    press: async (key) => { const [, code, text] = KEYS[key]; const event = { key, code: key, windowsVirtualKeyCode: code }; await send("Input.dispatchKeyEvent", { type: "keyDown", ...event, text }); await send("Input.dispatchKeyEvent", { type: "keyUp", ...event }); },
    hold: async (key, times) => { const [, code, text] = KEYS[key]; const event = { key, code: key, windowsVirtualKeyCode: code }; for (let i = 0; i < times; i++) { await send("Input.dispatchKeyEvent", { type: "keyDown", ...event, text, autoRepeat: i > 0 }); await sleep(40); } await send("Input.dispatchKeyEvent", { type: "keyUp", ...event }); },
    picture: async () => (await send("Page.captureScreenshot")).data,
    // Another tab of the same browser, behind this one.
    another: async () => chromiumTab(await connect(`ws://127.0.0.1:${remote}/devtools/page/${(await send("Target.createTarget", { url: "about:blank", background: true })).targetId}`)),
  };
}
async function firefox() {
  const profile = join(tmp, "profile");
  mkdirSync(profile);
  browser = spawn(process.env.FIREFOX || "firefox", ["--headless", "--no-remote", `--remote-debugging-port=${remote}`, "--profile", profile, "about:blank"], { stdio: "ignore", detached: true, env: AMERICAN });
  let send;
  if (!await until(async () => { try { send = await connect(`ws://127.0.0.1:${remote}/session`); return true; } catch { return false; } }, 60000)) throw new Error("firefox did not start");
  await send("session.new", { capabilities: {} });
  // A new tab: the one Firefox starts with never gets the focus of the window, and there Enter presses nothing.
  const { context } = await send("browsingContext.create", { type: "tab" });
  await send("browsingContext.activate", { context });
  return firefoxTab(send, context);
}
function firefoxTab(send, context) {
  const act = (type, id, actions, parameters) => send("input.performActions", { context, actions: [{ type, id, actions, ...(parameters ? { parameters } : {}) }] });
  const keys = (list) => act("key", "keyboard", list.flatMap((value) => [{ type: "keyDown", value }, { type: "keyUp", value }]));
  return {
    js: async (expression) => {
      const answer = await send("script.evaluate", { expression: `(async () => JSON.stringify([await (${expression})]))()`, target: { context }, awaitPromise: true, userActivation: false });
      if (answer.type === "exception") throw new Error(`${expression.slice(0, 160)}: ${answer.exceptionDetails.text}`);
      return JSON.parse(answer.result.value)[0];
    },
    goto: (url) => send("browsingContext.navigate", { context, url, wait: "none" }),
    size: (width, height) => send("browsingContext.setViewport", { context, viewport: { width, height } }),
    click: (x, y, hold = 90) => act("pointer", "mouse", [{ type: "pointerMove", x: Math.round(x), y: Math.round(y) }, { type: "pointerDown", button: 0 }, { type: "pause", duration: hold }, { type: "pointerUp", button: 0 }]),
    slide: ([[x, y], ...rest], hold = 30) => act("pointer", "finger", [{ type: "pointerMove", x: Math.round(x), y: Math.round(y) }, { type: "pointerDown", button: 0 },
      ...rest.map(([left, top]) => ({ type: "pointerMove", x: Math.round(left), y: Math.round(top), duration: hold })), { type: "pause", duration: hold }, { type: "pointerUp", button: 0 }], { pointerType: "touch" }),
    back: () => send("browsingContext.traverseHistory", { context, delta: -1 }),
    type: (text) => keys([...text]),
    press: (key) => keys([KEYS[key][0]]),
    // A second keyDown of a key that is still down is a repeat.
    hold: (key, times) => act("key", "keyboard", [...Array.from({ length: times }, () => [{ type: "keyDown", value: KEYS[key][0] }, { type: "pause", duration: 40 }]).flat(), { type: "keyUp", value: KEYS[key][0] }]),
    picture: async () => (await send("browsingContext.captureScreenshot", { context })).data,
    another: async () => firefoxTab(send, (await send("browsingContext.create", { type: "tab", background: true })).context),
  };
}

const PASSWORD = "ux-check-password";
// The server archives an event two days after its end: these are younger.
const DATA = `
  INSERT INTO tasks (title, due_at, origin) SELECT 'Late ' || n, now() - n * interval '1 day', 'manual' FROM generate_series(1, 6) n;
  INSERT INTO events (uid, title, start_at, end_at) SELECT 'past' || n, 'Past ' || n, now() - n * interval '7 hours', now() - n * interval '7 hours' + interval '1 hour' FROM generate_series(1, 6) n;
  INSERT INTO tasks (title, due_at, origin) SELECT 'Soon ' || n, now() + interval '2 days' + n * interval '1 hour', 'manual' FROM generate_series(1, 30) n;
  INSERT INTO tasks (title, status, done_at, due_at, origin) SELECT 'Done', 'done', now() - d * interval '1 day', now() - d * interval '1 day', 'manual' FROM generate_series(0, 28) d, generate_series(0, d % 4) x WHERE d % 5 > 0 OR d = 0;`;

try {
  psql(`CREATE DATABASE ${DB}`);
  const env = { ...process.env, HELVYX_CONFIG: join(tmp, "config.toml"), HELVYX_DATA_DIR: join(tmp, "data"), HELVYX_LANG: "en", HELVYX_DATABASE_URL: `postgres://postgres:test@127.0.0.1:55432/${DB}` };
  writeFileSync(env.HELVYX_CONFIG, `[server]\nbind = "127.0.0.1"\nport = ${port}\n[calendar]\ntimezone = "${process.env.TZ || Intl.DateTimeFormat().resolvedOptions().timeZone}"\n`);
  execFileSync(BIN, ["user", "add", "ux", "--password-stdin"], { env, input: `${PASSWORD}\n`, stdio: ["pipe", "ignore", "inherit"] });
  psql(`\\c ${DB}\n${DATA}`);
  server = spawn(BIN, ["serve", "--port", String(port)], { env, stdio: "ignore" });
  if (!await until(() => fetch(`${BASE}/healthz`).then((r) => r.ok, () => false), 30000)) throw new Error("server did not start");
  // A second session, as another device: it makes tasks, changes them "elsewhere" and reads the truth.
  const LOGIN = { method: "POST", headers: { "Content-Type": "application/json" }, body: JSON.stringify({ username: "ux", password: PASSWORD }) };
  const cookie = (await fetch(`${BASE}/api/login`, LOGIN)).headers.get("set-cookie").split(";")[0];
  const api = async (path, method = "GET", body) => { const response = await fetch(BASE + path, { method, headers: { cookie, Origin: BASE, ...(body ? { "Content-Type": "application/json" } : {}) }, body: body && JSON.stringify(body) }); if (!response.ok) throw new Error(`${method} ${path}: ${response.status} ${await response.text()}`); return response.json(); };
  const read = (id) => api(`/api/tasks/${id}`).then((answer) => answer.task || answer);
  const inDays = (days) => new Date(Date.now() + days * 86400000).toISOString();
  const add = async (title, more = {}) => { const answer = await api("/api/tasks", "POST", { title, due_at: inDays(1), ...more }); return (answer.task || answer).id; };

  const page = await (FIREFOX ? firefox() : chromium());
  const { js } = page;
  const has = (selector) => js(`Boolean(document.querySelector(${JSON.stringify(selector)}))`);
  const wait = async (what, expression, ms) => { if (!await until(() => js(expression), ms)) throw new Error(`never seen: ${what}`); };
  // The middle of what is really on top there, once it has stopped moving: a finger cannot press what is covered.
  // Two frames lie between two looks: a slow computer draws none in 50 ms, and what still scrolls seems to stand.
  const place = async (selector) => {
    let before = "";
    const spot = await until(async () => {
      const box = await js(`new Promise((done) => requestAnimationFrame(() => requestAnimationFrame(done))).then(() => { const el = [...document.querySelectorAll(${JSON.stringify(selector)})].find((entry) => entry.checkVisibility()); if (!el) return null;
        const r0 = el.getBoundingClientRect(); if (r0.top < 0 || r0.bottom > innerHeight) el.scrollIntoView({ block: "center" });
        const r = el.getBoundingClientRect(), x = r.left + r.width / 2, y = r.top + r.height / 2, top = document.elementFromPoint(x, y); return el.contains(top) || top?.contains(el) && top.matches("label") ? [x, y] : null; })`);
      const same = box && String(box) === before;
      before = String(box);
      return same ? box : null;
    });
    if (!spot) throw new Error(`cannot be pressed: ${selector}`);
    return spot;
  };
  const click = async (selector) => page.click(...await place(selector));
  const tap = async (selector) => page.slide([await place(selector)]);
  const view = `document.getElementById("root").dataset.shownView`;
  const scroll = `document.querySelector(".app-main").scrollTop`;
  const quiet = () => wait("a page at rest", `!document.querySelector("#pageView [aria-busy], #pageView.view-enter-left, #pageView.view-enter-right")`);
  const open = async (width, height, start) => {
    await page.size(width, height);
    await page.goto(`${BASE}/?view=${start}`);
    await wait(`${start} at ${width} px`, `window.HelvyxUI && document.readyState === "complete" && innerWidth === ${width} && ${view} === "${start}" && !location.search && Boolean(document.querySelector("#pageView h1")) && !document.querySelector("#pageView [aria-busy]")`);
    await sleep(300);
  };
  const shot = async (name) => { if (process.env.SHOTS) writeFileSync(join(process.env.SHOTS, `${name}.png`), Buffer.from(await page.picture(), "base64")); };
  const part = async (name, run) => {
    if (only && !only.includes(name)) return;
    const from = Date.now();
    try { await run(); } catch (error) { check(`${name}: ${error.message}`, false); await shot(`failed-${name}`).catch(() => {}); }
    console.log(`     ${name}: ${((Date.now() - from) / 1000).toFixed(1)} s`);
  };

  await page.goto(BASE);
  await wait("the login page", `location.origin === ${JSON.stringify(BASE)} && document.readyState === "complete"`);
  await js(`fetch("/api/login", ${JSON.stringify(LOGIN)}).then((r) => { localStorage.setItem("helvyx-lang", "en"); return r.status; })`);
  // The answers of the server come late, as on a phone far from home: what they draw again shows.
  const slow = (path, ms) => js(`(() => { const real = window.fetch; window.fetch = async (url, options) => { if (String(url).includes(${JSON.stringify(path)})) await new Promise((done) => setTimeout(done, ${ms})); return real(url, options); }; })()`);
  const focused = () => js(`(() => { const el = document.activeElement, row = el.closest("[data-task-id], [data-past-event-id]"); return [row?.querySelector(".task-title, .type-h3")?.textContent ?? el.tagName, el.getAttribute("onclick")?.replace(/\\d+/, "") ?? el.tagName].join(" | "); })()`);

  // ---------- 1. In a sheet, a click after typing counts, and the words being typed stay ----------
  await part("click", async () => {
    const id = await add("Essay");
    for (const text of ["one", "two", "three"]) await api(`/api/tasks/${id}/checklist`, "POST", { text });
    const ticked = async () => (await read(id)).checklist.filter((entry) => entry.done).map((entry) => entry.text).join();
    const sheet = async () => { await js(`HelvyxUI.openTaskDetail(${id})`); await wait("the sheet", `Boolean(document.querySelector("#taskSheet[open]"))`); };
    const box = (row) => `#taskSheet #checklistItems li:nth-child(${row}) [data-check-toggle]`;
    const typed = () => js(`document.querySelector("#checklistNew").value`);
    await open(1440, 900, "tasks");
    await sheet();
    await slow("/checklist", 300);
    await place(box(1)); // both in view, so that nothing scrolls between the two
    const third = await place(box(3));
    await click(box(1));
    await page.click(...third, 700); // the answer to the first tick arrives while this one is pressed
    check("a tick pressed while an answer arrives counts", await until(async () => await ticked() === "one,three", 4000), await ticked());
    await click("#checklistNew");
    await page.type("four");
    await click(box(2));
    await until(async () => await ticked() === "one,two,three", 4000);
    await sleep(500);
    check("the words of the next item stay when a tick is saved", await typed() === "four", await typed());
    await js(`document.querySelector("#checklistNew").value = ""`);
    await click("#checklistNew");
    await page.type("four");
    await page.press("Enter");
    await page.type("five");
    await until(async () => (await read(id)).checklist.length > 3, 4000);
    await sleep(500);
    check("the words typed after Enter stay when the item is saved", await typed() === "five", await typed());
    await add("Made elsewhere");
    await sleep(800);
    check("a change made elsewhere leaves them alone", await typed() === "five", await typed());
    // The date digit by digit, then a title, then one click on Done.
    const year = new Date().getFullYear() + 1;
    await place('#taskSheet [name="due_date"]');
    const [left, middle] = await js(`(() => { const box = document.querySelector('#taskSheet [name="due_date"]').getBoundingClientRect(); return [box.left, box.top + box.height / 2]; })()`);
    await page.click(left + 20, middle);
    await page.type(`0122${year}`);
    await click("#taskSheetTitle");
    await page.press("End");
    await page.type(" done");
    await click('#taskSheet [data-sheet-action="complete"]');
    check("after typing, one click on Done is enough", await until(() => js(`!document.querySelector("#taskSheet[open]") && document.querySelector("#helvyxToast").matches(".is-visible.has-action")`), 3000));
    const saved = await until(async () => { const task = await read(id); return task.title === "Essay done" && task; }, 4000);
    check("the title and the date are the ones typed", Boolean(saved) && new Date(saved.due_at).toLocaleDateString("sv") === `${year}-01-22`, [saved?.title, saved?.due_at]);
  });

  // ---------- 2. Back finds the place in the page again ----------
  await part("place", async () => {
    await open(390, 700, "today");
    await js(`document.querySelector(".app-main").scrollTop = 1200`);
    await tap('.mobile-nav [data-view="tasks"]');
    await wait("Tasks", `${view} === "tasks" && Boolean(document.querySelector("#taskList .task-row"))`);
    check("another page opens at its top", await js(scroll) === 0, await js(scroll));
    await sleep(500);
    await page.back();
    check("Back: the place", await until(async () => await js(view) === "today" && Math.abs(await js(scroll) - 1200) <= 2, 4000), [await js(view), await js(scroll)]);
    // The same, and a sync arrives before the page is drawn: its refresh draws the page in place of the first one.
    await tap('.mobile-nav [data-view="tasks"]');
    await wait("Tasks", `${view} === "tasks" && Boolean(document.querySelector("#taskList .task-row"))`);
    await sleep(500);
    await slow("/api/dashboard", 500);
    await page.back();
    await wait("Today again", `${view} === "today"`);
    await js(`HelvyxUI.refresh({ quiet: true })`);
    await sleep(700);
    check("Back while a sync arrives: the place", Math.abs(await js(scroll) - 1200) <= 2, await js(scroll));
    // A refresh in the background never pulls the page back to where it was when it started.
    const drawn = js(`HelvyxUI.refresh({ quiet: true })`);
    await sleep(150);
    await js(`document.querySelector(".app-main").scrollTop = 700`);
    await drawn;
    await sleep(200);
    check("scrolled while a refresh runs: the new place", Math.abs(await js(scroll) - 700) <= 2, await js(scroll));
    // The arrows of the Agenda empty the page before they fill it: the page must stay under the finger.
    await open(390, 700, "calendar");
    await click(".agenda-views button:nth-child(1)");
    await wait("the day", `document.querySelector('.agenda-views button:nth-child(1)')?.getAttribute("aria-pressed") === "true"`);
    await sleep(700);
    const arrow = `[onclick="HelvyxUI.shiftAgenda(1)"]`;
    await js(`document.querySelector(".app-main").scrollTop += document.querySelector('${arrow}').getBoundingClientRect().top - 120`);
    await sleep(200);
    const from = await js(scroll);
    const seen = [];
    for (let i = 0; i < 2; i++) {
      const day = await js(`document.querySelector(".agenda-title").textContent`);
      await click(arrow); // not a finger: Firefox without a window makes no click of a second tap at the same place
      await wait("the next day, at rest", `document.querySelector(".agenda-title")?.textContent !== ${JSON.stringify(day)} && Boolean(document.querySelector("#pageView .agenda:not(:empty)")) && !document.querySelector(".whoosh-stage")`);
      await sleep(200);
      seen.push(await js(scroll));
    }
    check("the arrows of the Agenda keep the place", from > 20 && seen.every((at) => Math.abs(at - from) <= 2), [from, seen]);
  });

  // ---------- 3. Statistiques says something at once, and a finger reads every bar ----------
  await part("stats", async () => {
    const line = () => js(`document.querySelector("[data-bar-read]")?.textContent ?? ""`);
    for (const [width, height] of [[1440, 900], [390, 844], [320, 640]]) {
      await open(width, height, "stats");
      await wait("the chart", `document.querySelectorAll('[data-chart="days"] .ink-day').length === 30`);
      const words = await js(`[...document.querySelectorAll('[data-chart="days"] .ink-day')].map((bar) => bar.getAttribute("aria-label"))`);
      check(`${width} px: the last bar is read at once`, await line() === words.at(-1), await line());
      const [x, y] = await place('[data-chart="days"]');
      const bars = await js(`[...document.querySelectorAll('[data-chart="days"] .ink-day')].map((bar) => { const box = bar.getBoundingClientRect(); return box.left + box.width / 2; })`);
      if (width > 768) {
        await page.click(bars[3], y);
        check(`${width} px: the mouse reads the bar under it`, await line() === words[3], await line());
      } else {
        await js(`(() => { window.seen = new Set(); new MutationObserver(() => window.seen.add(document.querySelector("[data-bar-read]")?.textContent)).observe(document.getElementById("pageView"), { childList: true, characterData: true, subtree: true }); })()`);
        await page.slide(bars.toReversed().map((at) => [at, y]));
        const seen = await js(`[...window.seen]`);
        check(`${width} px: one slide of a finger reads all 30 days`, words.slice(0, -1).every((text) => seen.includes(text)) && await line() === words[0], [seen.length, await line()]);
      }
      // A line that changed its height would move the page under the finger.
      const heights = await js(`(() => { const line = document.querySelector("[data-bar-read]"); if (!line) return []; const kept = line.textContent; const out = new Set(${JSON.stringify(words)}.map((text) => { line.textContent = text; return line.offsetHeight; })); line.textContent = kept; return [...out]; })()`);
      check(`${width} px: the line keeps its height`, heights.length === 1, heights);
      await shot(`stats-${width}`);
    }
  });

  // ---------- 4. By keyboard, a decision leads to the next one ----------
  await part("next", async () => {
    await open(1440, 900, "today");
    const late = await js(`[...document.querySelectorAll("#pageView .review-row .task-title")].map((title) => title.textContent)`);
    const handler = "HelvyxUI.taskAction(,'complete',this,'review')";
    // Tab, as a hand does it: the focus must be one of the keyboard.
    await js(`document.querySelector("#pageView .review-row .task-title").focus()`);
    for (let i = 0; i < 6 && !(await focused()).includes("'complete'"); i++) await page.press("Tab");
    const trail = [await focused()];
    for (let i = 0; i < 3; i++) { await page.press("Enter"); await sleep(600); trail.push(await focused()); }
    check("Enter, Enter, Enter: three late tasks, and the focus on the fourth", trail.join() === late.slice(0, 4).map((title) => `${title} | ${handler}`).join(), trail);
    const bar = await js(`document.querySelector("#helvyxToast .toast-msg")?.textContent ?? ""`);
    check("one bar takes the three back", bar.startsWith("3 "), bar);
    await shot("next");
    await js(`document.querySelector("#helvyxToast .toast-action")?.click()`);
    await sleep(300);
    // Held down, the key decides one task, not the whole list.
    await js(`document.querySelector("#pageView .review-row .btn-complete").focus()`);
    await page.hold("Enter", 6);
    await sleep(600);
    const held = await js(`JSON.parse(localStorage.getItem("helvyx-unsent-action") || "[]").length`);
    check("Enter held down decides one task", held === 1, held);
    await js(`document.querySelector("#helvyxToast .toast-action")?.click()`);
    await sleep(300);
    await js(`document.querySelector("[data-past-event-id] button[onclick*=archive]").focus()`);
    const events = await js(`[...document.querySelectorAll("[data-past-event-id] .type-h3")].map((title) => title.textContent)`);
    await page.press("Enter");
    check("a past event leads to the next one", await until(async () => await focused() === `${events[1]} | HelvyxUI.decideEvent(,'archive',this)`, 5000), await focused());
    await click("#pageView .review-row .btn-complete");
    await sleep(600);
    check("after a click of the mouse the focus stays away from the next button", !(await focused()).includes("'complete'"), await focused());
  });

  // ---------- 5. The focus goes to the next one of the list, and never leaves a field ----------
  await part("lead", async () => {
    await open(1440, 900, "tasks");
    const pane = () => js(`document.querySelector("#taskInspector h2")?.textContent`);
    const inPane = `#taskInspector [onclick*="'complete'"]`;
    const titles = await js(`[...document.querySelectorAll("#taskList .task-row:not([hidden]) .task-title")].map((title) => title.textContent)`);
    const decide = async (index) => {
      await js(`document.querySelectorAll("#taskList .task-row:not([hidden]) .task-title")[${index}].click()`);
      await js(`document.querySelector("#taskInspector [onclick*=toggleReschedule]").focus()`);
      await page.press("Tab");
      await js(`document.querySelector(${JSON.stringify(inPane)}).focus()`);
      const chosen = await pane();
      await page.press("Enter");
      await until(async () => await pane() !== chosen, 5000);
      return [await pane(), await js(`document.activeElement === document.querySelector(${JSON.stringify(inPane)})`)];
    };
    const fifth = await decide(4);
    check("beside the list, the fifth task leads to the sixth", fifth.join() === [titles[5], true].join(), [fifth, titles.slice(0, 7)]);
    const last = await decide(titles.length - 2);
    check("the last one leads to the one before", last.join() === [titles.at(-2), true].join(), [last, titles.slice(-3)]);
    await js(`document.querySelector("#helvyxToast .toast-action")?.click()`);
    await sleep(300);

    // "Reschedule", then "Remind me", of a row to decide.
    await open(1440, 900, "today");
    const rows = () => js(`[...document.querySelectorAll("#pageView .review-row .task-title")].map((title) => title.textContent)`);
    const [, second, , fourth] = await rows();
    const answer = async (title, button, wanted) => {
      await js(`[...document.querySelectorAll("#pageView .review-row")].find((row) => row.querySelector(".task-title").textContent === ${JSON.stringify(title)}).querySelector("[onclick*=toggleReschedule]").focus()`);
      await page.press("Tab");
      await js(`(() => { const row = [...document.querySelectorAll("#pageView .review-row")].find((entry) => entry.querySelector(".task-title").textContent === ${JSON.stringify(title)}); row.querySelector("[onclick*=toggleReschedule]").click(); row.querySelector(${JSON.stringify(button)}).focus(); })()`);
      await page.press("Enter");
      await until(async () => await focused() === wanted, 6000);
      return focused();
    };
    const next = "HelvyxUI.toggleReschedule(,'review')";
    const [first, , third] = await rows();
    const later = await answer(first, "[onclick*=saveReschedule]", `${second} | ${next}`);
    check("Reschedule leads to the next late task", later === `${second} | ${next}`, [later, second]);
    const remind = await answer(third, "[onclick*=snoozeTask][onclick*=tomorrow]", `${fourth} | ${next}`);
    check("Remind me too", remind === `${fourth} | ${next}`, [remind, fourth]);

    // The live stream starts a second refresh right after the answer: the page is drawn by that one.
    await open(1440, 900, "today"); // a form left open above would hold every refresh back
    await js(`(() => { const real = window.fetch; window.fetch = async (url, options) => { const answer = await real(url, options); if (String(url).includes("/decide")) setTimeout(() => HelvyxUI.refresh({ quiet: true, background: true }), 10); return answer; }; })()`);
    const archive = `document.querySelectorAll("[data-past-event-id]")[1].querySelector("button[onclick*=archive]").focus()`; // not the first one
    await js(archive);
    await page.press("Tab");
    await js(archive);
    const after = `${await js(`document.querySelectorAll("[data-past-event-id] .type-h3")[2].textContent`)} | HelvyxUI.decideEvent(,'archive',this)`;
    await page.press("Enter");
    await until(async () => await focused() === after, 3000);
    await sleep(500);
    check("a sync that arrives with the answer does not lose the focus", await focused() === after, [await focused(), after]);

    // The answer is slow, and the user types somewhere else meanwhile.
    await slow("/decide", 700);
    await js(`document.querySelector("[data-past-event-id] button[onclick*=archive]").focus()`);
    await page.press("Tab");
    await js(`document.querySelector("[data-past-event-id] button[onclick*=archive]").focus()`);
    const events = await js(`[...document.querySelectorAll("[data-past-event-id] .type-h3")].map((title) => title.textContent)`);
    await page.press("Enter");
    await click("#quickLineText");
    await page.type("read ");
    await wait("the answer", `document.querySelector("#helvyxToast.is-visible .toast-msg")?.textContent.includes(${JSON.stringify(events[0])})`);
    await page.type("this");
    const line = await js(`[document.querySelector("#quickLineText").value, document.activeElement.id]`);
    check("an answer that comes late leaves the focus in the field", events.length > 1 && line.join() === "read this,quickLineText", [events, line]);
  });

  // ---------- 6. Words typed while the answers of a refresh travel stay ----------
  await part("typing", async () => {
    // Counts what the page draws and the decisions it sends.
    const watch = () => js(`(() => { window.draws = 0; window.decisions = 0; new MutationObserver(() => { window.draws += 1; }).observe(document.getElementById("pageView"), { childList: true }); const real = window.fetch; window.fetch = (url, options) => { if (/\\/(decide|action)$/.test(url)) window.decisions += 1; return real(url, options); }; })()`);
    // A refresh from elsewhere starts; `calm` says that it has ended.
    const sync = () => js(`(() => { window.calm = false; window.draws = 0; HelvyxUI.refresh({ quiet: true }).then(() => { window.calm = true; }); })()`);
    const calm = async () => { await wait("the end of the refresh", "window.calm"); await sleep(200); };
    const field = (selector) => js(`(() => { const el = document.querySelector(${JSON.stringify(selector)}); return [el?.value, document.activeElement === el, window.draws, window.decisions]; })()`);
    const year = new Date().getFullYear() + 1;
    const typeDate = async () => { for (const key of `0122${year}`) { await page.type(key); await sleep(20); } };

    // Archive, then the quick line: the page would be drawn again under the words.
    await open(1440, 900, "today");
    await watch();
    await slow("/api/dashboard", 1200);
    const archive = `document.querySelector("[data-past-event-id] button[onclick*=archive]").focus()`;
    await js(archive);
    await page.press("Tab");
    await js(archive);
    const events = await js(`document.querySelectorAll("[data-past-event-id]").length`);
    await page.press("Enter");
    await wait("the decision", "window.decisions === 1");
    await sleep(200); // the refresh that follows is on its way
    await click("#quickLineText");
    await page.type("read ");
    await sleep(1600);
    await page.type("this ");
    const line = await field("#quickLineText");
    check("Today: the words typed during a refresh stay, and Space decides nothing", events > 1 && line.join() === "read this ,true,0,1", [events, line]);
    await page.press("Tab");
    check("Today: the refresh comes when the field is left, and the words are still there", await until(async () => (await js(`document.querySelectorAll("[data-past-event-id]").length`)) === events - 1, 5000) && (await field("#quickLineText"))[0] === "read this ", [events, await field("#quickLineText")]);
    await sleep(300);

    // The date of a "Reschedule" form that is opened meanwhile.
    await sync();
    await click("#pageView .review-row [onclick*=toggleReschedule]");
    await typeDate();
    await calm();
    await page.press("Enter");
    const form = await field("#pageView .review-row .reschedule-form input");
    check("Today: a date typed in Reschedule during a refresh stays", form[0]?.startsWith(`${year}-01-22`) && form.slice(1).join() === "true,0,1", form);
    await click("#pageView .review-row [onclick*=toggleReschedule]");
    check("Today: the refresh comes when the form is closed", await until(() => js("window.draws > 0"), 5000), await js("window.draws"));

    await open(1440, 900, "tasks");
    await watch();
    await slow("/api/tasks", 900);
    await sync();
    await click("#taskSearch");
    await page.type("So");
    await calm();
    await page.type("on");
    const search = await field("#taskSearch");
    check("Tasks: the words of the search stay", search.join() === "Soon,true,0,0", search);
    await page.press("Tab");
    await until(() => js("window.draws > 0"), 5000);
    await sleep(300);
    // An item removed in a sheet is sent when its bar closes: the page is not drawn under the words typed since.
    const listed = await add("With a list");
    await api(`/api/tasks/${listed}/checklist`, "POST", { text: "one" });
    await js(`HelvyxUI.openTaskDetail(${listed})`);
    await wait("the sheet at rest", `Boolean(document.querySelector("#taskSheet[open] [data-check-remove]")) && !document.querySelector("#taskSheet").getAnimations({ subtree: true }).length`);
    await click("#taskSheet [data-check-remove]");
    await wait("the bar of the removed item", `Boolean(document.querySelector("#helvyxToast.has-action .toast-close"))`);
    await page.press("Escape");
    await wait("the sheet closed", `!document.querySelector("#taskSheet[open]")`);
    await sleep(1500);
    await click("#taskSearch");
    await page.type("n");
    await js(`(() => { window.draws = 0; document.querySelector("#helvyxToast .toast-close").click(); })()`);
    await until(async () => !(await read(listed)).checklist.length, 4000);
    await sleep(1300);
    await page.type("s");
    const removed = await field("#taskSearch");
    check("Tasks: the words stay when a removed item is sent", removed.join() === "Soonns,true,0,0", removed);
    await js(`document.activeElement.blur()`);
    await until(() => js("window.draws > 0"), 5000);
    await sleep(300);
    // A sync that starts while the rows of a page just opened still come.
    await js(`HelvyxUI.navigate("today")`);
    await wait("Today", `${view} === "today" && Boolean(document.querySelector("#quickLine"))`);
    await js(`(() => { window.calm = null; new MutationObserver((_, seen) => { if (!document.querySelector("#taskSearch")) return; seen.disconnect(); window.calm = false; HelvyxUI.refresh({ quiet: true }).then(() => { window.calm = true; }); }).observe(document.getElementById("pageView"), { childList: true }); HelvyxUI.navigate("tasks"); })()`);
    await wait("the sync", "window.calm === false");
    await click("#taskSearch");
    await page.press("End");
    await page.type("a");
    await calm();
    await page.type("b");
    const opened = await field("#taskSearch");
    check("Tasks: the words typed in a page just opened stay", opened[0].endsWith("ab") && opened[1], opened);
    await js(`(() => { const search = document.querySelector("#taskSearch"); search.value = ""; search.dispatchEvent(new Event("input", { bubbles: true })); search.blur(); window.draws = 0; })()`);
    await until(() => js("window.draws > 0"), 5000);
    await sleep(300);
    await js("window.decisions = 0");
    await sync();
    await click("#taskInspector [onclick*=toggleReschedule]");
    await typeDate();
    await calm();
    await page.press("Enter");
    const pane = await field("#taskInspector .reschedule-form input");
    check("Tasks: a date typed beside the list during a refresh stays", pane[0]?.startsWith(`${year}-01-22`) && pane.slice(1).join() === "true,0,0", pane);
    await click("#taskInspector [onclick*=toggleReschedule]");
    await until(() => js("window.draws > 0"), 5000);

    const id = await add("From the Agenda");
    await open(1440, 900, "calendar");
    await watch();
    await slow("/api/events", 1500);
    await sync();
    await js(`HelvyxUI.openTaskDetail(${id})`);
    await wait("the sheet", `document.querySelector("#taskSheet[open] #taskSheetTitle")?.value === "From the Agenda"`);
    await place('#taskSheet [name="due_date"]');
    const [left, middle] = await js(`(() => { const box = document.querySelector('#taskSheet [name="due_date"]').getBoundingClientRect(); return [box.left, box.top + box.height / 2]; })()`);
    await page.click(left + 20, middle);
    await typeDate();
    await calm();
    const date = await field('#taskSheet [name="due_date"]');
    check("Agenda: nothing is drawn under a date being typed", date.join() === `${year}-01-22,true,0,0`, date);
    await page.press("Escape");
    check("Agenda: the refresh comes when the sheet is closed", await until(() => js("window.draws > 0"), 6000), await js("window.draws"));

    // A click of the mouse on Archive leaves the focus away from the other events (Firefox kept it on the pressed button).
    await open(1440, 900, "today");
    const clicked = await js(`[...document.querySelectorAll("[data-past-event-id]")].at(-1).dataset.pastEventId`);
    await click(`[data-past-event-id="${clicked}"] button[onclick*=archive]`);
    await wait("the event gone", `!document.querySelector('[data-past-event-id="${clicked}"]')`);
    await sleep(400);
    check("a click of the mouse on Archive leads to no other event", !(await focused()).includes("decideEvent"), await focused());

    // The user is on another page when the answer to a decision comes: no focus waits for the next drawing of Today.
    await open(1440, 900, "today");
    await slow("/decide", 500);
    await js(archive);
    await page.press("Tab");
    await js(archive);
    await page.press("Enter");
    await js(`HelvyxUI.navigate("inbox")`);
    await wait("the answer", `/archived/.test(document.querySelector("#helvyxToast.is-visible .toast-msg")?.textContent)`);
    await js(`document.activeElement.blur()`);
    await js(`HelvyxUI.navigate("today")`);
    await wait("Today", `${view} === "today" && Boolean(document.querySelector("#quickLine"))`);
    await sleep(500);
    check("a focus asked before leaving the page is forgotten", !(await focused()).includes("decideEvent"), await focused());
  });

  // ---------- 7. An event that exists: closed without "Save", its changes come back with it ----------
  await part("event", async () => {
    const event = (id) => api(`/api/events/${id}`);
    const field = (name) => `#eventDialog[open] [name="${name}"]`;
    const values = (...names) => js(`${JSON.stringify(names)}.map((name) => document.querySelector("#eventDialog[open] form").elements[name].value)`);
    const note = () => js(`document.querySelector("#eventDialog[open] #eventKept")?.textContent.trim() ?? ""`);
    const shows = async (id) => { await js(`HelvyxUI.openEventDialog(${id ?? ""})`); await wait("the panel", `Boolean(document.querySelector("#eventDialog[open]"))`); await sleep(400); };
    // The browser says "close" a moment after the panel is gone: a hand does not open another one before.
    const closed = async () => { await wait("the panel closed", `!document.querySelector("#eventDialog[open]")`); await sleep(400); };
    for (const [width, height] of [[390, 844], [1280, 800]]) {
      const phone = width < 768;
      // In the middle first: at the edge of the sheet, its foot covers the field.
      const press = async (selector) => { await js(`document.querySelector(${JSON.stringify(selector)}).scrollIntoView({ block: "center" })`); await (phone ? tap : click)(selector); };
      const beside = async () => {
        const at = await js(`(() => { const r = document.querySelector("#eventDialog[open]").getBoundingClientRect(); return r.top > 12 ? [innerWidth / 2, r.top / 2] : r.left > 12 ? [r.left / 2, innerHeight / 2] : [innerWidth / 2, (r.bottom + innerHeight) / 2]; })()`);
        await (phone ? page.slide([at]) : page.click(...at));
      };
      const { id } = await api("/api/events", "POST", { title: "Meeting", start_at: "2031-03-10T10:00:00Z", end_at: "2031-03-10T11:00:00Z", location: "Room 1" });
      await open(width, height, "calendar");
      await shows(id);
      check(`${width} px: an event just opened has nothing to drop`, await note() === "" && !await js(`document.querySelector("#eventDialog [data-empty]")?.checkVisibility() ?? false`), await note());
      await press(field("title"));
      await page.press("End");
      let title = "Meeting";
      for (const [how, close] of [["Escape", () => page.press("Escape")], ["a click beside", beside], ["Back", page.back]]) {
        await page.type(" x");
        title += " x";
        await close();
        await closed();
        const kept = (await event(id)).title;
        await shows(id);
        check(`${width} px: after ${how} the words are back, and the panel says so`, (await values("title"))[0] === title && /unsaved changes are back/.test(await note()) && kept === "Meeting", [await values("title"), await note(), kept]);
      }
      await shot(`event-kept-${width}`);
      // Another event and a new panel know nothing of it.
      await page.press("Escape");
      await closed();
      await shows();
      check(`${width} px: a new panel stays empty`, (await values("title"))[0] === "", await values("title"));
      await page.press("Escape");
      await closed();
      // Changed elsewhere: the place, that is not touched here, is taken; the title, changed on both sides, is said.
      await api(`/api/events/${id}`, "PATCH", { title: "Moved <b>", location: "Room 2" });
      await shows(id);
      const said = await note();
      const both = await values("title", "location");
      check(`${width} px: changed elsewhere meanwhile: both are seen`, both.join() === `${title},Room 2` && said.includes("Title “Moved <b>”") && said.includes("Place “Room 2”"), [both, said]);
      await shot(`event-elsewhere-${width}`);
      await page.press("Escape");
      await closed();
      await shows(id);
      check(`${width} px: still said at the next opening`, (await note()).includes("Title “Moved <b>”"), await note());
      check(`${width} px: nothing was sent`, (await event(id)).title === "Moved <b>", (await event(id)).title);
      await press("#eventDialog[open] [data-empty]");
      await wait("the event as it is", `document.querySelector("#eventDialog[open] #eventDialogTitle")?.value === "Moved <b>"`);
      check(`${width} px: dropped: the event as it is`, await note() === "", await note());
      await sleep(400);
      await page.press("Escape");
      await closed();
      await shows(id);
      check(`${width} px: and nothing comes back`, await note() === "" && (await values("title"))[0] === "Moved <b>", [await note(), await values("title")]);
      // What is picked, not typed: a whole day of another date, a repeat and a reminder. Then saved from the panel that came back.
      await press('#eventDialog[open] [name="all_day"]');
      await press('#eventDialog[open] [data-due-target="event"] button:nth-child(2)');
      await press('#eventDialog[open] label:has([name="rrule"][value="FREQ=WEEKLY"])');
      await press('#eventDialog[open] [data-reminder="1440"]');
      const picked = await values("date", "end_date", "rrule", "reminders");
      await page.press("Escape");
      await closed();
      await shows(id);
      const back = await values("date", "end_date", "rrule", "reminders");
      const whole = await js(`[document.querySelector('#eventDialog[open] [name="all_day"]').checked, document.querySelector('#eventDialog[open] [name="start"]').checkVisibility(), Boolean(document.querySelector('#eventDialog[open] [data-reminder="1440"][aria-pressed="true"]'))]`);
      check(`${width} px: what was picked is back too`, back.join() === picked.join() && picked[2] === "FREQ=WEEKLY" && picked[3] === "[1440]" && whole.join() === "true,false,true", [picked, back, whole]);
      await press('#eventDialog[open] [type="submit"]');
      await closed();
      const saved = await event(id);
      check(`${width} px: saved: all of it`, saved.all_day && saved.rrule === "FREQ=WEEKLY" && String(saved.reminders) === "1440" && saved.location === "Room 2", saved);
      await shows(id);
      check(`${width} px: once saved, nothing is kept`, await note() === "", await note());
      await page.press("Escape");
      await closed();
      await api(`/api/events/${id}`, "DELETE");

      // One part of a date or an hour is emptied: the field is half typed, and nothing else is lost.
      const half = async (name) => {
        await js(`document.querySelector(${JSON.stringify(field(name))}).scrollIntoView({ block: "center" })`);
        const [, y] = await place(field(name));
        await page.click(await js(`document.querySelector(${JSON.stringify(field(name))}).getBoundingClientRect().left`) + 20, y);
        await page.press("Backspace");
        await sleep(100);
      };
      const toasted = () => js(`document.querySelector("#helvyxToast.is-visible .toast-msg")?.textContent ?? ""`);
      const refusal = () => js(`document.querySelector("#eventDialog[open] #editorError")?.textContent ?? ""`);
      const tomorrow = '#eventDialog[open] [data-due-target="event"] button:nth-child(2)';
      const { id: other } = await api("/api/events", "POST", { title: "First", start_at: "2031-03-10T10:00:00Z", end_at: "2031-03-10T11:00:00Z" });
      const before = JSON.stringify(await event(other));
      await shows(other);
      const [end] = await values("end");
      await press(tomorrow);
      const [day] = await values("date");
      await half("end");
      const empty = (await values("end"))[0];
      await page.press("Escape");
      await closed();
      const told = await toasted();
      await shows(other);
      let again = await values("date", "end_date", "end");
      check(`${width} px: a changed day stays when the end hour is half typed`, empty === "" && again.join() === [day, day, end].join() && await note() !== "" && /not complete/.test(told), [empty, again, day, end, await note(), told]);
      // The day itself, half typed after it was changed: the changed one, not the first one.
      await half("date");
      await page.press("Escape");
      await closed();
      await shows(other);
      again = await values("date", "end_date", "end");
      check(`${width} px: a changed day that is then half typed too`, again.join() === [day, day, end].join(), again);
      // "Save" with half an hour.
      await half("end");
      await press('#eventDialog[open] [type="submit"]');
      await sleep(600);
      check(`${width} px: Save refuses half an hour, and sends nothing`, /not complete/.test(await refusal()) && JSON.stringify(await event(other)) === before, [await refusal(), await event(other)]);
      await shot(`event-half-${width}`);
      await half("end");
      await page.press("Enter");
      await sleep(600);
      check(`${width} px: Enter in that hour too`, /not complete/.test(await refusal()) && JSON.stringify(await event(other)) === before, [await refusal(), await event(other)]);
      // The hour is hidden by "whole day": it does not count any more.
      await press('#eventDialog[open] [name="all_day"]');
      await page.press("Escape");
      await closed();
      await shows(other);
      const all = await js(`document.querySelector('#eventDialog[open] [name="all_day"]').checked`);
      check(`${width} px: whole day over half an hour: both changes stay`, all && (await values("date"))[0] === day, [all, await values("date")]);
      await press('#eventDialog[open] [name="all_day"]');
      await half("end");
      await press('#eventDialog[open] [name="all_day"]');
      await press('#eventDialog[open] [type="submit"]');
      await closed();
      check(`${width} px: and it is saved, without a word of refusal`, (await event(other)).all_day && await toasted() === "Event saved.", [await event(other), await toasted()]);
      // An event over several days, whose days and hours are half typed one after the other.
      const local = (value) => new Date(value).toLocaleString("sv").slice(0, 16);
      const at = (text) => new Date(text).toISOString();
      const reopened = async (of) => { await page.press("Escape"); await closed(); await shows(of); return values("date", "start", "end_date", "end"); };
      const into = async (name, text) => {
        await js(`document.querySelector(${JSON.stringify(field(name))}).scrollIntoView({ block: "center" })`);
        const [, y] = await place(field(name));
        await page.click(await js(`document.querySelector(${JSON.stringify(field(name))}).getBoundingClientRect().left`) + 20, y);
        for (const key of text) { await page.type(key); await sleep(20); }
        await sleep(100);
      };
      const { id: trip } = await api("/api/events", "POST", { title: "Trip", start_at: at("2031-03-10T09:00"), end_at: at("2031-03-12T17:00") });
      await shows(trip);
      await into("date", "031020");
      let span = await reopened(trip);
      check(`${width} px: part of a year in the first day leaves the last day`, span.join() === "2031-03-10,09:00,2031-03-12,17:00", span);
      await into("date", "03102032");
      span = await values("date", "end_date");
      check(`${width} px: once the year is complete, the last day moves by as many days`, span.join() === "2032-03-10,2032-03-12", span);
      await into("date", "031020");
      span = await reopened(trip);
      check(`${width} px: part of another year after it: the last whole days stay`, span.join() === "2032-03-10,09:00,2032-03-12,17:00", span);
      await half("end_date");
      span = await reopened(trip);
      check(`${width} px: a half-typed last day too`, span.join() === "2032-03-10,09:00,2032-03-12,17:00", span);
      await page.press("Escape");
      await closed();
      const { id: holiday } = await api("/api/events", "POST", { title: "Whole", all_day: true, start_at: "2031-03-10", end_at: "2031-03-12" });
      const length = JSON.stringify([(await event(holiday)).start_at, (await event(holiday)).end_at]);
      await shows(holiday);
      await into("date", "031020");
      span = await reopened(holiday);
      await press('#eventDialog[open] [type="submit"]');
      await closed();
      const after = await event(holiday);
      check(`${width} px: a whole-day event keeps its length after Save`, span[0] === "2031-03-10" && span[2] === "2031-03-12" && JSON.stringify([after.start_at, after.end_at]) === length, [span, after.start_at, after.end_at, length]);
      // A night: its last day follows from the two hours.
      const { id: night } = await api("/api/events", "POST", { title: "Night", start_at: at("2031-03-10T22:00"), end_at: at("2031-03-11T10:00") });
      for (const name of ["start", "end"]) {
        await shows(night);
        await half(name);
        await press(field("location")); // left half typed
        span = await reopened(night);
        check(`${width} px: a night whose ${name} hour is half typed keeps its last day`, span.join() === "2031-03-10,22:00,2031-03-11,10:00", span);
        await page.press("Escape");
        await closed();
      }
      check(`${width} px: nothing of the night was sent`, local((await event(night)).end_at) === "2031-03-11 10:00", (await event(night)).end_at);
      // Its last day emptied by hand: the night still ends on the next day, after Escape and with Enter.
      const emptied = async () => {
        await half("end_date");
        for (let part = 0; part < 2; part++) { await page.press("ArrowRight"); await page.press("Backspace"); }
        await sleep(100);
        return (await values("end_date"))[0];
      };
      await shows(night);
      const blank = await emptied();
      span = await reopened(night);
      check(`${width} px: a night whose last day is emptied has it again after Escape`, blank === "" && span.join() === "2031-03-10,22:00,2031-03-11,10:00", [blank, span]);
      await emptied();
      await page.press("Enter");
      await sleep(600);
      check(`${width} px: Enter in the emptied last day of a night saves the night`, await refusal() === "" && local((await event(night)).end_at) === "2031-03-11 10:00", [await refusal(), (await event(night)).end_at]);
      if (await js(`Boolean(document.querySelector("#eventDialog[open]"))`)) { await page.press("Escape"); await closed(); }
      // No end hour, and half of one typed: nothing to keep, but a word.
      const { id: endless } = await api("/api/events", "POST", { title: "Open", start_at: at("2031-03-10T09:00") });
      await js(`document.querySelector("#helvyxToast .toast-msg").textContent = ""`);
      await shows(endless);
      await into("end", "1");
      await page.press("Escape");
      await closed();
      check(`${width} px: half an hour typed where there was none: a message says so`, /not complete/.test(await toasted()), await toasted());
      for (const each of [trip, holiday, night, endless]) await api(`/api/events/${each}`, "DELETE");
      // A colour that is not one of the six: Save keeps it, and it can be seen.
      const { id: painted } = await api("/api/events", "POST", { title: "Painted", start_at: at("2031-03-10T09:00"), color: "#123456" });
      await shows(painted);
      const swatch = await js(`document.querySelector('#eventDialog [name="color"]:checked')?.value`);
      await page.click(...await place(field("title")));
      await page.type("!");
      await press('#eventDialog[open] [type="submit"]');
      await closed();
      const kept = await event(painted);
      check(`${width} px: Save keeps a colour that is not one of the six`, swatch === "#123456" && kept.color === "#123456" && kept.title.includes("!"), [swatch, kept.color, kept.title]);
      await api(`/api/events/${painted}`, "DELETE");
      // Back to the first title after a change on both sides.
      await shows(other);
      await press(field("title"));
      await page.press("End");
      await page.type("s");
      await page.press("Escape");
      await closed();
      await api(`/api/events/${other}`, "PATCH", { title: "Theirs" });
      await shows(other);
      await press(field("title"));
      await page.press("End");
      await page.press("Backspace");
      await page.press("Escape");
      await closed();
      await shows(other);
      check(`${width} px: the first title, typed again after a change elsewhere, is kept`, (await values("title"))[0] === "First" && (await note()).includes("Title “Theirs”"), [await values("title"), await note()]);
      await press("#eventDialog[open] [data-empty]");
      await wait("the event as it is", `document.querySelector("#eventDialog[open] #eventDialogTitle")?.value === "Theirs"`);
      await sleep(400);
      await page.press("Escape");
      await closed();
      await api(`/api/events/${other}`, "DELETE");
      // A new event: the same refusal.
      await shows();
      await press(field("title"));
      await page.type("Brand new");
      await sleep(800);
      await half("end");
      await press('#eventDialog[open] [type="submit"]');
      await sleep(600);
      const made = (await api(`/api/events?from=${inDays(-2)}&to=${inDays(3)}`)).filter((entry) => entry.title === "Brand new").length;
      check(`${width} px: a new event with half an hour is refused`, /not complete/.test(await refusal()) && made === 0, [await refusal(), made]);
      await page.press("Escape");
      await closed();
    }
  });

  // ---------- 7b. An event that changes in another tab while its panel is open ----------
  await part("open", async () => {
    const event = (id) => api(`/api/events/${id}`);
    const field = (name) => `#eventDialog[open] [name="${name}"]`;
    const values = (...names) => js(`${JSON.stringify(names)}.map((name) => document.querySelector("#eventDialog[open] form")?.elements[name].value)`);
    const note = () => js(`document.querySelector("#eventDialog[open] #eventKept")?.textContent.trim() ?? ""`);
    const isOpen = () => js(`Boolean(document.querySelector("#eventDialog[open]"))`);
    const shows = async (id) => { await js(`HelvyxUI.openEventDialog(${id})`); await wait("the panel", `Boolean(document.querySelector("#eventDialog[open]"))`); await sleep(400); };
    const gone = () => until(async () => !await isOpen(), 5000);
    const other = await page.another();
    await other.goto(`${BASE}/?view=calendar`);
    if (!await until(() => other.js(`Boolean(window.HelvyxUI && document.querySelector("#pageView h1"))`))) throw new Error("no other tab");
    // The same panel there, filled and saved.
    const elsewhere = async (id, changes) => {
      await other.js(`HelvyxUI.openEventDialog(${id})`);
      if (!await until(() => other.js(`Boolean(document.querySelector("#eventDialog[open]"))`))) throw new Error("no panel in the other tab");
      await other.js(`(() => { const form = document.querySelector("#eventDialog form"); for (const [name, value] of Object.entries(${JSON.stringify(changes)})) { form.elements[name].value = value; form.elements[name].dispatchEvent?.(new Event("input", { bubbles: true })); } form.requestSubmit(); })()`);
      if (!await until(() => other.js(`!document.querySelector("#eventDialog[open]")`), 5000)) throw new Error("the other tab did not save");
    };
    // No news reaches this tab: only Save can find the change.
    const deaf = (id) => js(`(() => { const real = window.fetch; let sent = false; window.fetch = (url, options) => { if (options?.method === "PATCH") sent = true; else if (!sent && String(url).endsWith("/api/events/${id}")) return new Promise(() => {}); return real(url, options); }; })()`);
    // The news of a change is asked for, and its answer comes back only once Save is on its way.
    const crossing = (id) => js(`(() => { const real = window.fetch; let send; const sent = new Promise((done) => { send = done; }); window.fetch = async (url, options) => { if (options?.method === "PATCH") { send(); await new Promise((done) => setTimeout(done, 300)); return real(url, options); } const answer = await real(url, options); if (String(url).endsWith("/api/events/${id}")) { window.newsHeld = true; await sent; } return answer; }; })()`);
    for (const [width, height] of [[390, 844], [1280, 800]]) {
      const press = async (selector) => { await js(`document.querySelector(${JSON.stringify(selector)}).scrollIntoView({ block: "center" })`); await (width < 768 ? tap : click)(selector); };
      const save = () => press('#eventDialog[open] [type="submit"]');
      const title = async (more) => { await press(field("title")); await page.press("End"); await page.type(more); };
      const make = async () => (await api("/api/events", "POST", { title: "Meeting", start_at: "2031-03-10T10:00:00Z", end_at: "2031-03-10T11:00:00Z", location: "Room 1" })).id;
      await open(width, height, "calendar");

      // The news arrives: the title was typed here too, the rest was not touched.
      let id = await make();
      await shows(id);
      await title(" x");
      await elsewhere(id, { title: "Theirs <b>", location: "Room 2", end_date: "2031-03-12", rrule: "FREQ=WEEKLY", note: "Bring it" });
      const arrived = await until(async () => /Changed elsewhere/.test(await note()), 5000);
      let seen = await values("title", "location", "end_date", "rrule", "note");
      let said = await note();
      check(`${width} px: the change of another tab arrives in the open panel`, arrived && seen.join() === "Meeting x,Room 2,2031-03-12,FREQ=WEEKLY,Bring it", [seen, said]);
      check(`${width} px: and the panel says both`, said.includes("Changed elsewhere in the meantime: Title “Theirs <b>”. “Save” puts your version back.") && said.includes("Place “Room 2”") && !/unsaved changes are back/.test(said), said);
      await shot(`event-open-${width}`);
      await js(`document.querySelector("#eventDialog .sheet-body").scrollTo(0, 0)`);
      await sleep(200);
      await save();
      await gone();
      let stored = await event(id);
      check(`${width} px: one Save, once it was read: this title, and the rest of the other tab`, !await isOpen() && [stored.title, stored.location, stored.rrule, stored.note].join() === "Meeting x,Room 2,FREQ=WEEKLY,Bring it" && stored.end_at.startsWith("2031-03-12"), stored);
      await api(`/api/events/${id}`, "DELETE");

      // It arrives above what is on screen: Save shows it first.
      id = await make();
      await shows(id);
      await title(" x");
      await press(field("description"));
      await js(`(() => { const body = document.querySelector("#eventDialog .sheet-body"); body.scrollTo(0, body.scrollHeight); })()`);
      await elsewhere(id, { title: "Theirs" });
      await until(async () => /Changed elsewhere/.test(await note()), 5000);
      await sleep(200);
      await js(`document.querySelector("#eventDialog form").requestSubmit()`);
      await sleep(600);
      const visible = () => js(`(() => { const box = document.querySelector("#eventDialog[open] #eventKept"); if (!box) return false; const r = box.getBoundingClientRect(); return box.contains(document.elementFromPoint(r.left + r.width / 2, r.top + r.height / 2)); })()`);
      check(`${width} px: a change that was out of sight is shown before Save writes over it`, await visible() && (await event(id)).title === "Theirs", [await note(), (await event(id)).title]);
      if (await isOpen()) await save();
      await gone();
      check(`${width} px: the second Save writes it`, (await event(id)).title === "Meeting x", (await event(id)).title);
      await api(`/api/events/${id}`, "DELETE");

      // Save finds the change by itself.
      id = await make();
      await shows(id);
      await deaf(id);
      await title(" x");
      await elsewhere(id, { title: "Theirs", location: "Room 2" });
      await save();
      await sleep(800);
      said = await note();
      seen = await values("title", "location");
      stored = await event(id);
      check(`${width} px: Save finds a change that nobody announced, and writes nothing`, stored.title === "Theirs" && seen.join() === "Meeting x,Room 2" && said.includes("Title “Theirs”") && await visible(), [stored.title, seen, said]);
      if (await isOpen()) await save();
      await gone();
      stored = await event(id);
      check(`${width} px: Save again puts this version back`, [stored.title, stored.location].join() === "Meeting x,Room 2", stored);
      await api(`/api/events/${id}`, "DELETE");

      // Nothing in common: one Save, and both changes are there.
      await open(width, height, "calendar");
      id = await make();
      await shows(id);
      await deaf(id);
      await title(" x");
      await elsewhere(id, { location: "Room 2" });
      await save();
      await gone();
      stored = await event(id);
      check(`${width} px: two changes with nothing in common are both saved, with one Save`, !await isOpen() && [stored.title, stored.location].join() === "Meeting x,Room 2", stored);
      await api(`/api/events/${id}`, "DELETE");

      // The same, when the news is read while Save is on its way.
      await open(width, height, "calendar");
      id = await make();
      await shows(id);
      await crossing(id);
      await title(" x");
      await elsewhere(id, { location: "Room 2" });
      await until(() => js("Boolean(window.newsHeld)"), 5000);
      await save();
      await gone();
      stored = await event(id);
      check(`${width} px: news read during a Save does not refuse it`, !await isOpen() && [stored.title, stored.location].join() === "Meeting x,Room 2", [stored.title, stored.location, await js(`document.querySelector("#eventDialog[open] .form-error")?.textContent`)]);
      await api(`/api/events/${id}`, "DELETE");

      // A long text changes again elsewhere, after the letters that the message shows.
      await open(width, height, "calendar");
      id = await make();
      await shows(id);
      const long = "a".repeat(130);
      await press(field("description"));
      await page.type("Mine");
      await elsewhere(id, { description: `${long}1` });
      await until(async () => /Changed elsewhere/.test(await note()), 5000);
      await js(`document.querySelector("#eventDialog .sheet-body").scrollTo(0, 0)`);
      await sleep(300);
      await js(`(() => { const body = document.querySelector("#eventDialog .sheet-body"); body.scrollTo(0, body.scrollHeight); window.firstNote = document.querySelector("#eventKept"); })()`);
      await sleep(300);
      await elsewhere(id, { description: `${long}2` });
      await until(() => js(`document.querySelector("#eventKept") !== window.firstNote`), 5000);
      await sleep(300);
      await js(`document.querySelector("#eventDialog form").requestSubmit()`);
      await sleep(600);
      check(`${width} px: a second change of a long text is shown before Save writes over it`, await visible() && (await event(id)).description === `${long}2`, (await event(id)).description);
      if (await isOpen()) await save();
      await gone();
      check(`${width} px: and then Save writes it`, (await event(id)).description === "Mine", (await event(id)).description);
      await api(`/api/events/${id}`, "DELETE");

      // An hour half typed here stays, and closing the panel keeps it apart from the other one.
      await open(width, height, "calendar");
      id = await make();
      await shows(id);
      const before = await values("start", "end");
      await js(`document.querySelector(${JSON.stringify(field("start"))}).scrollIntoView({ block: "center" })`);
      const [, y] = await place(field("start"));
      await page.click(await js(`document.querySelector(${JSON.stringify(field("start"))}).getBoundingClientRect().left`) + 20, y);
      await page.press("Backspace");
      await elsewhere(id, { end: "23:15", location: "Room 2" });
      await until(async () => /Changed elsewhere/.test(await note()), 5000);
      seen = await values("start", "end", "location");
      check(`${width} px: an hour being typed is left alone`, seen.join() === `,${before[1]},Room 2` && /in the meantime: When “.*(11|23):15/.test(await note()), [seen, await note()]);
      await page.press("Escape");
      await gone();
      await sleep(400);
      await api(`/api/events/${id}`, "DELETE");

      // Nothing typed here: the panel follows, and keeps nothing once closed.
      id = await make();
      await shows(id);
      await elsewhere(id, { title: "Theirs" });
      const followed = await until(async () => (await values("title"))[0] === "Theirs", 5000);
      await page.press("Escape");
      await gone();
      await sleep(400);
      await shows(id);
      check(`${width} px: an untouched panel follows the other tab, and keeps nothing`, followed && await note() === "" && (await values("title"))[0] === "Theirs", [followed, await note()]);
      await page.press("Escape");
      await gone();
      await api(`/api/events/${id}`, "DELETE");
    }
  });

  // ---------- 8. Beside the list, a date typed in "Reschedule" outlives an Undo and a refusal ----------
  await part("pane", async () => {
    for (const [width, height, press] of [[1280, 800, click], [820, 1100, tap]]) {
      const [first, second] = [await add("Pane A"), await add("Pane B")];
      const date = `#reschedule-date-pane-${second}`;
      const row = (id) => `#taskList .task-row[data-task-id="${id}"]`;
      // A is finished, then a date is typed for B.
      const type = async () => {
        await open(width, height, "tasks");
        await js(`(() => { const real = window.fetch; window.fetch = async (url, options) => String(url).includes("/api/tasks/${first}/action") ? new Response(JSON.stringify({ error: "Refused by the server" }), { status: 400, headers: { "Content-Type": "application/json" } }) : real(url, options); })()`);
        await press(`${row(second)} .task-title`);
        await wait("B beside the list", `document.querySelector("#taskInspector h2")?.textContent === "Pane B"`);
        await press(`${row(first)} button.task-mark`);
        await wait("A gone", `document.querySelector(${JSON.stringify(row(first))})?.hidden`);
        await press("#taskInspector [onclick*=toggleReschedule]");
        const [left, middle] = await js(`(() => { const box = document.querySelector("${date}").getBoundingClientRect(); return [box.left, box.top + box.height / 2]; })()`);
        await page.click(left + 20, middle);
        await page.type("0123");
        await js(`window.typedIn = document.querySelector("${date}")`);
        return js(`window.typedIn.value`);
      };
      const stays = (typed) => js(`(() => { const now = document.querySelector("${date}"); return [now === window.typedIn, now?.value === ${JSON.stringify(typed)}, now?.checkVisibility() ?? false, document.querySelector(${JSON.stringify(row(first))})?.hidden]; })()`);
      let typed = await type();
      await press("#helvyxToast .toast-action");
      await wait("A back", `document.querySelector(${JSON.stringify(row(first))})?.hidden === false`);
      let seen = await stays(typed);
      check(`${width} px: the date typed beside the list stays after an Undo`, /-01-23T/.test(typed) && seen.join() === "true,true,true,false", [typed, seen]);
      await press(`${row(second)} .task-title`);
      seen = await stays(typed);
      check(`${width} px: and after a click on the same task`, seen.join() === "true,true,true,false", seen);
      typed = await type();
      await wait("the refusal", `document.querySelector("#helvyxToast .toast-msg")?.textContent.includes("Refused by the server")`, 20000);
      seen = await stays(typed);
      check(`${width} px: and after a refusal of the server`, /-01-23T/.test(typed) && seen.join() === "true,true,true,false", [typed, seen]);
      await press(`${row(first)} .task-title`);
      check(`${width} px: another task takes its place`, await until(() => js(`document.querySelector("#taskInspector h2")?.textContent === "Pane A"`), 3000));
      for (const id of [first, second]) await api(`/api/tasks/${id}`, "DELETE");
    }
  });

  // ---------- 9. The hours of an event are read whole, AM or PM included ----------
  await part("clock", async () => {
    const { id } = await api("/api/events", "POST", { title: "Clock", start_at: "2031-03-10T10:00:00Z", end_at: "2031-03-10T21:30:00Z" });
    const twelve = process.env.CLOCK !== "24";
    for (const skin of ["retro", "acid"]) for (const [width, height] of [[320, 640], [360, 780], [390, 844], [1280, 800]]) {
      await js(`localStorage.setItem("helvyx-skin", "${skin}")`);
      await open(width, height, "calendar");
      await js(`HelvyxUI.openEventDialog(${id})`);
      await wait("the panel", `Boolean(document.querySelector("#eventDialog[open]"))`);
      await sleep(400);
      // [width of the field, width that all of its text and its button need, the same line as the day].
      const seen = await js(`["start", "end"].map((name) => {
        const field = document.querySelector('#eventDialog [name="' + name + '"]'), day = document.querySelector('#eventDialog [name="' + { start: "date", end: "end_date" }[name] + '"]');
        const probe = field.cloneNode();
        field.after(probe);
        probe.style.cssText = "position: absolute; width: max-content; min-width: 0";
        const need = probe.getBoundingClientRect().width;
        probe.remove();
        return [field.getBoundingClientRect().width, need, day.getBoundingClientRect().width, field.getBoundingClientRect().top === day.getBoundingClientRect().top];
      })`);
      const wide = await js(`(() => { const body = document.querySelector("#eventDialog .sheet-body"); return body.scrollWidth > body.clientWidth; })()`);
      if (twelve) check(`${skin}, ${width} px: the hours are whole with AM or PM`, seen.every(([has, need]) => need > 120 && has >= need - 0.5) && !wide, [seen, wide]);
      else check(`${skin}, ${width} px: the hours are whole with a 24-hour clock${width < 360 ? "" : ", in two columns, 3 for 2"}`, seen.every(([has, need, day, line]) => need < 120 && has >= need - 0.5 && (width < 360 ? !line : line && Math.abs(has * 1.5 - day) < 1)) && !wide, [seen, wide]);
      await js(`document.querySelector('#eventDialog .event-span').scrollIntoView({ block: "center" })`);
      await shot(`clock-${process.env.CLOCK || 12}-${skin}-${width}`);
    }
    await js(`localStorage.removeItem("helvyx-skin")`);
    await api(`/api/events/${id}`, "DELETE");
  });

  // ---------- 10. A date typed by keyboard is saved once, when it is complete ----------
  await part("date", async () => {
    const year = new Date().getFullYear() + 1;
    const sent = () => js(`window.sent.length`);
    const due = async (id) => { const { due_at } = await read(id); return due_at && new Date(due_at).toLocaleString("sv").slice(0, 16); };
    const into = async (name) => {
      await place(`#taskSheet [name="${name}"]`);
      const [left, middle] = await js(`(() => { const box = document.querySelector('#taskSheet [name="${name}"]').getBoundingClientRect(); return [box.left, box.top + box.height / 2]; })()`);
      await page.click(left + 20, middle);
    };
    const type = async (text) => { for (const key of text) { await page.type(key); await sleep(20); } await sleep(200); };
    const closed = () => wait("the sheet closed", `!document.querySelector("#taskSheet[open]")`);
    await open(1440, 900, "tasks");
    await js(`(() => { window.sent = []; const real = window.fetch; window.fetch = (url, options) => { if (options?.method === "PATCH") window.sent.push(options.body); return real(url, options); }; })()`);
    const sheet = async (title) => {
      const id = await add(title);
      await js(`HelvyxUI.openTaskDetail(${id})`);
      await wait("the sheet", `document.querySelector("#taskSheet[open] #taskSheetTitle")?.value === ${JSON.stringify(title)}`);
      await js(`window.sent = []`);
      return [id, await due(id)];
    };

    let [id, before] = await sheet("Left");
    await into("due_date");
    await type(`0122${year}`);
    check("nothing is saved while a date is typed", await sent() === 0 && await due(id) === before, await js(`window.sent`));
    await click("#taskSheetTitle");
    check("the date is saved once, when the field is left", await until(async () => (await due(id))?.startsWith(`${year}-01-22`), 4000) && await sent() === 1, [await due(id), await js(`window.sent`)]);
    await into("due_time");
    await type("1147");
    const hour = await sent();
    await click("#taskSheetTitle");
    check("the hour too", hour === 1 && await until(async () => /(11|23):47$/.test(await due(id)), 4000) && await sent() === 2, [hour, await due(id), await js(`window.sent`)]);
    // The calendar of the browser cannot be driven here: like it, a change without a key.
    await js(`(() => { const field = document.querySelector('#taskSheet [name="due_date"]'); field.value = "${year}-03-05"; field.dispatchEvent(new Event("change", { bubbles: true })); })()`);
    check("a picked date is saved at once", await until(async () => (await due(id)).startsWith(`${year}-03-05`), 4000), await due(id));
    await page.press("Escape");
    await closed();

    [id, before] = await sheet("Half");
    await into("due_date");
    await type("012220");
    await page.press("Escape");
    await closed();
    await sleep(500);
    const said = await js(`document.querySelector("#helvyxToast.is-visible .toast-msg")?.textContent`);
    check("and a message says so", /not complete/.test(said), said);
    check("closed in the middle of the year: the old date stays", await due(id) === before && await sent() === 0, [await due(id), before, await js(`window.sent`)]);

    [id, before] = await sheet("Back in place");
    await into("due_date");
    await type("012220");
    await click("#taskSheetTitle");
    const back = await js(`[document.querySelector('#taskSheet [name="due_date"]').value, document.querySelector("#taskSheetError").textContent]`);
    check("left in the middle: the old date is back, and the sheet says why", back[0] === before.slice(0, 10) && Boolean(back[1]) && await sent() === 0, back);
    await into("due_date");
    await type("012220");
    await page.press("Enter");
    await sleep(300);
    const refused = await js(`document.querySelector('#taskSheet [name="due_date"]').value`);
    check("Enter in the middle of the year saves nothing", refused === before.slice(0, 10) && await sent() === 0, [refused, await js(`window.sent`)]);
    await into("due_date");
    await type(`0122${year}`);
    await page.press("Enter");
    check("Enter saves the date", await until(async () => (await due(id)).startsWith(`${year}-01-22`), 4000) && await sent() === 1, [await due(id), await js(`window.sent`)]);
    await page.press("Escape");
    await closed();

    [id, before] = await sheet("Closed");
    await into("due_date");
    await type(`0122${year}`);
    await page.press("Escape");
    await closed();
    check("closed on a complete date: it is saved", await until(async () => (await due(id)).startsWith(`${year}-01-22`), 4000) && await sent() === 1, [await due(id), await js(`window.sent`)]);

    // A reminder asked right after the date: the date, sent first, must also arrive first.
    [id, before] = await sheet("Reminded");
    await js(`(() => { const real = window.fetch; window.fetch = async (url, options) => { if (options?.method === "PATCH") await new Promise((done) => setTimeout(done, 700)); return real(url, options); }; })()`);
    await into("due_date");
    await type(`0122${year}`);
    await click('#taskSheet [data-snooze="tomorrow"]');
    await closed();
    await sleep(1000);
    const reminded = await read(id);
    check("a reminder asked after the date stays", Boolean(reminded.remind_at) && (await due(id)).startsWith(`${year}-01-22`), [reminded.remind_at, await due(id)]);

    // The server refuses the date: the reminder waits for another press, and a closed sheet still says it.
    await open(1440, 900, "tasks");
    [id, before] = await sheet("Refused late");
    await js(`(() => { window.reminders = 0; const real = window.fetch; window.fetch = async (url, options) => { if (String(url).endsWith("/action")) window.reminders += 1; return options?.method === "PATCH" ? new Response(JSON.stringify({ error: "Refused by the server" }), { status: 400, headers: { "Content-Type": "application/json" } }) : real(url, options); }; })()`);
    await into("due_date");
    await type(`0122${year}`);
    await page.press("Escape");
    await closed();
    check("a date refused after the sheet is closed says so", await until(() => js(`document.querySelector("#helvyxToast.is-visible .toast-msg")?.textContent === "Refused by the server"`), 3000), await js(`document.querySelector("#helvyxToast .toast-msg")?.textContent`));
    [id, before] = await sheet("Refused");
    await into("due_date");
    await type(`0122${year}`);
    await click('#taskSheet [data-snooze="tomorrow"]');
    await sleep(700);
    const stopped = await js(`[Boolean(document.querySelector("#taskSheet[open]")), document.querySelector("#taskSheetError")?.textContent, window.reminders]`);
    check("a refused date stops the reminder, and says why", stopped.join() === "true,Refused by the server,0", stopped);

    // The page goes away while the field still has the focus: first in the middle of the year, then on a complete date.
    await open(1440, 900, "tasks"); // the real server again
    await js(`window.sent = []`);
    [id, before] = await sheet("Half gone");
    await into("due_date");
    await type("012220");
    await page.goto("about:blank");
    await sleep(700);
    check("the page is closed in the middle of the year: the old date stays", await due(id) === before, [await due(id), before]);
    // Day and month are typed and the year is still the old one: for the field this is a whole date.
    await open(1440, 900, "tasks");
    [id, before] = await sheet("Old year");
    await into("due_date");
    await type("0122");
    const shown = await js(`document.querySelector('#taskSheet [name="due_date"]').value`);
    await page.goto("about:blank");
    await sleep(700);
    check("the page is closed before the year: the old date stays", await due(id) === before, [await due(id), before, shown]);
    // The date is left, its answer is late, and the hour is typed by half: the date only.
    await open(1440, 900, "tasks");
    [id, before] = await sheet("Half an hour");
    await slow(`/api/tasks/${id}`, 60000);
    await js(`(() => { const late = window.fetch; const { fetch: now } = document.body.appendChild(document.createElement("iframe")).contentWindow; window.fetch = (url, options) => options?.keepalive ? now(url, options) : late(url, options); })()`);
    await into("due_date");
    await type(`0122${year}`);
    await into("due_time");
    await type("03");
    await page.goto("about:blank");
    check("the page is closed in the middle of the hour: the date that was left is saved, with the old hour", await until(async () => await due(id) === `${year}-01-22${before.slice(10)}`, 4000), [await due(id), before]);
    await open(1440, 900, "tasks");
    [id, before] = await sheet("Gone");
    await into("due_date");
    await type(`0122${year}`);
    await page.goto("about:blank");
    check("the page is closed on a complete date: it is saved", await until(async () => (await due(id)).startsWith(`${year}-01-22`), 4000), [await due(id), before]);
  });
} catch (error) {
  console.log(`FAIL ${error.stack}`);
  failed.push("crash");
}
console.log(failed.length ? `\n${failed.length} failed` : "\nall passed");
stop(failed.length ? 1 : 0);
