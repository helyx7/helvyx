#!/usr/bin/env node
// Every movement of the page is smooth (DESIGN.md, section 7; rules.md), measured in a real Chromium with the processor slowed 4 times:
// no moving frame over 34 ms, no unexpected layout shift, closing mid-open goes back from where it is, no red flash, and zero motion
// under reduced motion (both device and Réglages switch).
//
//   scripts/test-db.sh start && bash scripts/css.sh && cargo build -p helvyx-cli && node scripts/test-motion.mjs
//
// Throwaway server, database and browser profile. Needs `chromium` (or CHROMIUM=/path); HELVYX_BIN picks another binary.
// MOTION_WIDTHS=1280,390 picks the widths. Run it alone: another busy program makes frames late. Exit code 1 when a check fails.
import { execFileSync, spawn } from "node:child_process";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { createServer } from "node:net";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";

const BIN = process.env.HELVYX_BIN || resolve(import.meta.dirname, "../target/debug/helvyx");
const LONGEST_FRAME = 34; // two frames of a 60 Hz screen
const SLOWER = 4;
// Baseline measured on commit 4d56d1d (target/base/helvyx), 4x CPU throttle: [all ms, moving ms, raw shift].
const BEFORE = {
  "page: Tâches 1280": [150, 150, 0],
  "page: Agenda 1280": [33.4, 33.4, 0.0624],
  "agenda: next 1280": [66.7, 66.7, 0.0058],
  "agenda: previous 1280": [33.3, 33.3, 0.0058],
  "dialog: open 1280": [16.8, 16.8, 0],
  "dialog: close 1280": [16.8, 16.7, 0],
  "sheet: open 1280": [16.8, 16.7, 0],
  "sheet: close 1280": [66.7, 0, 0],
  "menu: open 1280": [16.8, 16.8, 0],
  "menu: close 1280": [16.8, 0, 0],
  "panel: open 1280": [16.8, 16.8, 0.0034],
  "panel: close 1280": [16.8, 16.8, 0.0024],
  "task: finished 1280": [16.8, 16.7, 0.0375],
  "task: undone 1280": [16.8, 16.8, 0.0375],
  "message 1280": [16.7, 16.7, 0],
  "page: Tâches 390": [66.6, 66.6, 0],
  "page: Agenda 390": [16.8, 16.8, 0],
  "agenda: next 390": [16.8, 16.8, 0],
  "agenda: previous 390": [16.7, 16.7, 0],
  "dialog: open 390": [16.8, 16.8, 0],
  "dialog: close 390": [16.8, 16.8, 0],
  "sheet: open 390": [50, 50, 0],
  "sheet: close 390": [50, 50, 0],
  "menu: open 390": [16.8, 16.8, 0],
  "menu: close 390": [16.8, 0, 0],
  "panel: open 390": [16.8, 16.8, 0],
  "panel: close 390": [16.7, 16.7, 0],
  "task: finished 390": [16.8, 16.8, 0.1366],
  "task: undone 390": [16.8, 16.7, 0.1366],
  "message 390": [16.8, 16.7, 0],
};

const sleep = (ms) => new Promise((done) => setTimeout(done, ms));
const freePort = () => new Promise((done) => { const probe = createServer().listen(0, "127.0.0.1", () => { const { port } = probe.address(); probe.close(() => done(port)); }); });
const until = async (test, ms = 10000) => { for (const end = Date.now() + ms; Date.now() < end; await sleep(50)) { const value = await test(); if (value) return value; } return null; };
const tmp = mkdtempSync(join(tmpdir(), "helvyx-motion-"));
const [port, cdp] = [await freePort(), await freePort()];
const BASE = `http://127.0.0.1:${port}`;
const DB = `helvyx_motion_${process.pid}`;
const psql = (query, db = "postgres") => execFileSync("docker", ["exec", "-i", "helvyx-pg-test", "psql", "-X", "-q", "-v", "ON_ERROR_STOP=1", "-U", "postgres", "-d", db], { input: query });
psql(`CREATE DATABASE ${DB}`);
const env = { ...process.env, HELVYX_CONFIG: join(tmp, "config.toml"), HELVYX_DATA_DIR: join(tmp, "data"), HELVYX_LANG: "fr", HELVYX_DATABASE_URL: `postgres://postgres:test@127.0.0.1:55432/${DB}` };
writeFileSync(env.HELVYX_CONFIG, `[server]\nbind = "127.0.0.1"\nport = ${port}\n`);
execFileSync(BIN, ["user", "add", "ux", "--password-stdin"], { env, input: "ux-check-password\n", stdio: ["pipe", "ignore", "inherit"] });
psql(`INSERT INTO tasks (title, due_at, origin, category) SELECT 'Tâche ' || n, now() + n * interval '7 hours', 'manual', 'Études' FROM generate_series(1, 24) n;
  INSERT INTO events (uid, title, start_at, end_at, manual) SELECT 'e' || n, 'Rendez-vous ' || n, now() + (n - 12) * interval '9 hours', now() + (n - 12) * interval '9 hours' + interval '1 hour', true FROM generate_series(1, 30) n;`, DB);
const server = spawn(BIN, ["serve", "--port", String(port)], { env, stdio: "ignore" });
const chrome = spawn(process.env.CHROMIUM || "chromium", ["--headless=new", `--remote-debugging-port=${cdp}`, "--no-first-run", "--disable-gpu", "--hide-scrollbars", "--lang=fr", `--user-data-dir=${join(tmp, "chrome")}`, "about:blank"], { stdio: "ignore", detached: true });
const stop = (code) => { try { process.kill(-chrome.pid, "SIGKILL"); } catch { /* gone */ } server.kill("SIGKILL"); setTimeout(() => { try { psql(`DROP DATABASE IF EXISTS ${DB} WITH (FORCE)`); } catch { /* container already stopped */ } rmSync(tmp, { recursive: true, force: true, maxRetries: 5 }); process.exit(code); }, 500); };
process.on("SIGTERM", () => stop(2));
process.on("SIGINT", () => stop(2));
setTimeout(() => { console.log("FAIL timeout"); stop(2); }, 240000).unref();

const failed = [];
const check = (name, ok, seen = "") => { console.log(`${ok ? "ok  " : "FAIL"} ${name}${ok ? "" : ` ${JSON.stringify(seen)}`}`); if (!ok) failed.push(name); };

const PROBE = `window.motionProbe = {
  start() {
    const seen = this.seen = { frames: [], shifts: [], cls: 0, moved: new Set(), last: performance.now(), on: true, transparentPage: false };
    this.watch ??= new PerformanceObserver((list) => {
      for (const entry of list.getEntries()) {
        const s = window.motionProbe.seen;
        if (!s) continue;
        s.shifts.push([entry.value, entry.hadRecentInput, (entry.sources || []).map((src) => (src.node?.className || src.node?.nodeName || "?") + "").slice(0, 4).join(" | ")]);
        if (!entry.hadRecentInput) s.cls += entry.value;
      }
    });
    this.watch.observe({ type: "layout-shift" });
    const frame = (now) => {
      if (!seen.on) return;
      const pv = document.getElementById("pageView");
      if (pv) {
        const op = parseFloat(getComputedStyle(pv).opacity);
        if (op < 0.99) seen.transparentPage = true;
      }
      const running = document.getAnimations().filter((a) => a.playState === "running" && a.effect?.getTiming().iterations !== Infinity);
      const moving = running.filter((a) => (a.effect?.getKeyframes() || []).some((k) => ["transform", "translate", "scale", "rotate", "opacity", "clipPath", "gridTemplateRows", "height", "width"].some((p) => p in k)) && a.animationName !== "toast-count" && a.animationName !== "sync-turn");
      for (const a of moving) for (const k of a.effect.getKeyframes()) for (const p in k) if (!["offset", "easing", "composite", "computedOffset"].includes(p)) seen.moved.add(p);
      seen.frames.push([now - seen.last, moving.length]);
      seen.last = now;
      requestAnimationFrame(frame);
    };
    requestAnimationFrame((now) => { seen.last = now; requestAnimationFrame(frame); });
  },
  end() {
    const { frames, shifts, cls, moved, transparentPage } = this.seen;
    this.seen.on = false;
    return { frames: frames.map(([ms, n]) => [Math.round(ms * 10) / 10, n]), rawShift: shifts.reduce((sum, [value]) => sum + value, 0), cls, shifts, moved: [...moved], moving: frames.filter(([, n]) => n).length, transparentPage };
  },
}`;

try {
  if (!await until(() => fetch(`${BASE}/healthz`).then((r) => r.ok, () => false), 20000)) throw new Error("server did not start");
  await until(() => fetch(`http://127.0.0.1:${cdp}/json/version`).then(() => true, () => false));
  const target = await (await fetch(`http://127.0.0.1:${cdp}/json/new?about:blank`, { method: "PUT" })).json();
  const socket = new WebSocket(target.webSocketDebuggerUrl);
  await new Promise((done) => { socket.onopen = done; });
  const waiting = new Map();
  let last = 0;
  socket.onmessage = (message) => { const data = JSON.parse(message.data); waiting.get(data.id)?.(data); waiting.delete(data.id); };
  const send = (method, params = {}) => new Promise((done, fail) => {
    const limit = setTimeout(() => fail(new Error(`no answer to ${method} in 20 s`)), 20000);
    waiting.set(++last, (data) => { clearTimeout(limit); if (data.error) fail(new Error(`${method}: ${data.error.message}`)); else done(data.result); });
    socket.send(JSON.stringify({ id: last, method, params }));
  });
  const js = async (expression) => {
    const { result, exceptionDetails } = await send("Runtime.evaluate", { expression, awaitPromise: true, returnByValue: true });
    if (exceptionDetails) throw new Error(`${exceptionDetails.exception?.description || exceptionDetails.text}: ${expression.slice(0, 120)}`);
    return result.value;
  };
  const wait = async (expression) => { if (!await until(() => js(`Boolean(${expression})`))) throw new Error(`never true: ${expression}`); };
  const still = () => wait(`!document.getAnimations().some((a) => a.playState === "running" && a.animationName !== "toast-count" && a.animationName !== "sync-turn")`);
  const click = async (selector) => {
    const spot = await js(`(() => { const el = [...document.querySelectorAll(${JSON.stringify(selector)})].find((e) => e.checkVisibility() && !e.closest("[inert]")); if (!el) return null; const box = el.getBoundingClientRect(); if (box.top < 60 || box.bottom > innerHeight - 70) el.scrollIntoView({ block: "center" }); const b = el.getBoundingClientRect(); return { x: b.left + b.width / 2, y: b.top + b.height / 2 }; })()`);
    if (!spot) throw new Error(`nothing to click: ${selector}`);
    for (const type of ["mouseMoved", "mousePressed", "mouseReleased"]) await send("Input.dispatchMouseEvent", { type, ...spot, button: type === "mouseMoved" ? "none" : "left", clickCount: type === "mouseMoved" ? 0 : 1 });
  };
  const key = async (name, code = name) => { for (const type of ["keyDown", "keyUp"]) await send("Input.dispatchKeyEvent", { type, key: name, code, windowsVirtualKeyCode: name === "Escape" ? 27 : 0 }); };
  const go = async (view) => { await js(`window.HelvyxUI.navigate(${JSON.stringify(view)})`); await wait(`document.querySelector("#pageView h1") && !document.querySelector("#pageView [aria-busy=true]")`); await sleep(300); await still(); };
  const OPEN = (selector) => `document.querySelector(${JSON.stringify(selector)})`;

  await send("Page.enable");
  await send("Page.addScriptToEvaluateOnNewDocument", { source: PROBE });
  await send("Page.navigate", { url: BASE });
  await wait(`document.readyState === "complete" && document.querySelector("#loginForm")`);
  await js(`localStorage.setItem("helvyx-lang", "fr"); fetch("/api/login", { method: "POST", headers: { "Content-Type": "application/json" }, body: JSON.stringify({ username: "ux", password: "ux-check-password" }) }).then((r) => r.status)`);

  const moves = [
    ["page: Tâches", () => go("today"), () => click('[data-view="tasks"]'), OPEN("#pageView .task-row")],
    ["page: Agenda", null, () => click('[data-view="calendar"]'), OPEN("#pageView .agenda")],
    ["agenda: next", null, () => click('.agenda-nav .btn-icon:last-child'), OPEN("#pageView .agenda")],
    ["agenda: previous", null, () => click('.agenda-nav .btn-icon:first-child'), OPEN("#pageView .agenda")],
    ["agenda: layout", null, () => click('.agenda-views button:nth-child(3)'), OPEN("#pageView .agenda-month")],
    ["dialog: open", null, () => key("?", "Slash"), OPEN("dialog.shortcut-sheet[open]")],
    ["dialog: close", null, () => key("Escape"), `!${OPEN("dialog[open]")}`],
    ["sheet: open", () => go("tasks"), () => click("#pageView .task-row .task-title"), OPEN("dialog.sheet[open], .tasks-side .pane.is-new, .tasks-side .pane")],
    ["sheet: close", null, () => js(`document.querySelector("dialog[open]")?.close()`), `!${OPEN("dialog[open]")}`],
    ["menu: open", () => go("tasks"), () => click("#pageView .row-more > summary"), OPEN("details.row-more[open]")],
    ["menu: close", null, () => key("Escape"), `!${OPEN("details.row-more[open]")}`],
    ["panel: open", async () => { await go("settings"); await js(`document.querySelector('[data-settings-open="status"]').click()`); await wait(OPEN('[data-roll="health-diagnostic"]')); await sleep(300); }, () => click('[data-roll="health-diagnostic"] > .rollmenu-trigger'), OPEN('[data-roll="health-diagnostic"][data-open="true"]')],
    ["panel: close", null, () => click('[data-roll="health-diagnostic"] > .rollmenu-trigger'), OPEN('[data-roll="health-diagnostic"][data-open="false"]')],
    ["task: finished", () => go("tasks"), () => click("#pageView .task-row button.task-mark:not(.is-checked)"), OPEN(".toast.is-visible .toast-action")],
    ["task: undone", null, () => click(".toast-action"), OPEN(".toast.is-visible:not(.has-action)")],
    ["message", async () => { await sleep(3600); await still(); }, () => click("[data-sync]"), OPEN(".toast.is-visible")],
  ];

  for (const width of (process.env.MOTION_WIDTHS || "1280").split(",").map(Number)) {
    await send("Emulation.setDeviceMetricsOverride", { width, height: width < 768 ? 844 : 800, deviceScaleFactor: 1, mobile: width < 768 });
    await send("Page.navigate", { url: BASE });
    await wait(OPEN("#pageView h1"));
    await sleep(500);
    for (const [name, before, act, after] of moves) {
      try {
        await before?.();
        await send("Emulation.setCPUThrottlingRate", { rate: SLOWER });
        await sleep(100);
        await js("motionProbe.start()");
        await act();
        await sleep(700);
        const seen = await js("motionProbe.end()");
        await send("Emulation.setCPUThrottlingRate", { rate: 1 });
        await wait(after);
        await still();
        const longest = Math.max(0, ...seen.frames.map(([ms]) => ms));
        const inMotion = Math.max(0, ...seen.frames.filter(([, n]) => n).map(([ms]) => ms));
        const prev = BEFORE[`${name} ${width}`];
        const prevStr = prev ? ` (before: ${prev[1]}/${prev[2]})` : "";
        console.log(name.padEnd(18), width, "all", longest, "moving", inMotion, "n", seen.moving, "cls", seen.cls.toFixed(4), "raw", seen.rawShift.toFixed(4), seen.moved.join(","), prevStr);
        check(`${name} ${width}: frame <= ${LONGEST_FRAME}ms`, inMotion <= LONGEST_FRAME, { inMotion, longest });
        check(`${name} ${width}: CLS == 0`, seen.cls === 0, { cls: seen.cls, shifts: seen.shifts });
        check(`${name} ${width}: no layout property animated`, !seen.moved.some((p) => ["gridTemplateRows", "height", "width"].includes(p)), seen.moved);
        check(`${name} ${width}: #pageView stayed opaque`, !seen.transparentPage);
      } catch (error) {
        check(`${name} ${width}: ran`, false, error.message);
        await send("Emulation.setCPUThrottlingRate", { rate: 1 });
      }
    }

    if (width === 1280) {
      // Mid-open reversal check: open dialog, wait 80ms (mid-open), press Escape, confirm opacity decreases smoothly without jump.
      await key("?", "Slash");
      await sleep(80);
      const midOpacity = await js(`parseFloat(getComputedStyle(document.querySelector("dialog.shortcut-sheet")).opacity)`);
      await key("Escape");
      await sleep(80);
      const backOpacity = await js(`(() => { const d = document.querySelector("dialog.shortcut-sheet"); return d ? parseFloat(getComputedStyle(d).opacity) : 0; })()`);
      check("reversal: dialog closes smoothly from mid-open", midOpacity > 0.05 && midOpacity < 1 && backOpacity <= midOpacity, { midOpacity, backOpacity });
      await still();

      // Stretch pill check: hover icon-only Agenda next button -> pill opens after 80 ms.
      await go("calendar");
      const btnBox = await js(`(() => { const b = document.querySelector('.agenda-nav .btn-icon:last-child').getBoundingClientRect(); return { x: b.left + b.width / 2, y: b.top + b.height / 2 }; })()`);
      await send("Input.dispatchMouseEvent", { type: "mouseMoved", ...btnBox });
      await sleep(220);
      const pillOpen = await js(`Boolean(document.querySelector('.stretch-pill.is-open')?.textContent.trim())`);
      check("stretch: icon-only button shows label on hover", pillOpen);
      await send("Input.dispatchMouseEvent", { type: "mouseMoved", x: 10, y: 10 });
      await sleep(250);

      // Rapid 3 clicks in Agenda: no queue, ends on expected week.
      await click('.agenda-nav .btn-icon:last-child');
      await click('.agenda-nav .btn-icon:last-child');
      await click('.agenda-nav .btn-icon:last-child');
      await sleep(600);
      await still();
      const ghostsLeft = await js(`document.querySelectorAll('.whoosh-ghost, .whoosh-stage').length`);
      check("whoosh: 3 rapid clicks settle cleanly with no ghosts", ghostsLeft === 0, { ghostsLeft });
    }
  }

  // Reduced motion: device preference and Réglages switch.
  for (const [mode, setup] of [
    ["device", () => send("Emulation.setEmulatedMedia", { features: [{ name: "prefers-reduced-motion", value: "reduce" }] })],
    ["settings", async () => {
      await send("Emulation.setEmulatedMedia", { features: [{ name: "prefers-reduced-motion", value: "no-preference" }] });
      await js(`localStorage.setItem("helvyx-reduce-motion", "1");`);
      await send("Page.navigate", { url: BASE });
      await wait(OPEN("#pageView h1"));
      await sleep(200);
    }],
  ]) {
    await setup();
    await send("Emulation.setDeviceMetricsOverride", { width: 1280, height: 800, deviceScaleFactor: 1, mobile: false });
    await go("today");
    await js("motionProbe.start()");
    await click('[data-view="tasks"]');
    await sleep(300);
    const pageSeen = await js("motionProbe.end()");
    check(`reduced (${mode}): page change does not move`, pageSeen.moving === 0, pageSeen.moving);
    await js("motionProbe.start()");
    await key("?", "Slash");
    await sleep(250);
    const dlgSeen = await js("motionProbe.end()");
    check(`reduced (${mode}): dialog does not move and still opens`, dlgSeen.moving === 0 && await js(`Boolean(document.querySelector("dialog.shortcut-sheet[open]"))`), dlgSeen.moving);
    await key("Escape");
  }
} catch (error) { check(`the test ran to its end: ${error.stack}`, false); }
stop(failed.length ? 1 : 0);
