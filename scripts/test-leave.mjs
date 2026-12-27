#!/usr/bin/env node
// A decision still inside its "Annuler" delay must survive leaving the page: reload, hard reload, close, crash, server down.
// It is sent once, never over a newer change, and "Annuler" still cancels.
//
//   scripts/test-db.sh start && cargo build -p helvyx-cli && node scripts/test-leave.mjs
//
// Throwaway server and browser profile, data created through the API. Needs `chromium` (or CHROMIUM=/path); HELVYX_BIN picks
// another binary. UX_ONLY=leave|offline|windows runs one part, so they can run side by side.
import { execFileSync, spawn } from "node:child_process";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { createServer } from "node:net";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";

const BIN = process.env.HELVYX_BIN || resolve(import.meta.dirname, "../target/debug/helvyx");
const only = process.env.UX_ONLY;
const sleep = (ms) => new Promise((done) => setTimeout(done, ms));
const freePort = () => new Promise((done) => { const probe = createServer().listen(0, "127.0.0.1", () => { const { port } = probe.address(); probe.close(() => done(port)); }); });
const until = async (test, ms = 8000) => { for (const end = Date.now() + ms; Date.now() < end; await sleep(100)) { const value = await test(); if (value) return value; } return null; };
const tmp = mkdtempSync(join(tmpdir(), "helvyx-leave-"));
const [port, cdp] = [await freePort(), await freePort()];
const BASE = `http://127.0.0.1:${port}`;
const DB = `helvyx_leave_${process.pid}`;
const psql = (query) => execFileSync("docker", ["exec", "-i", "helvyx-pg-test", "psql", "-X", "-q", "-v", "ON_ERROR_STOP=1", "-U", "postgres"], { input: query });
psql(`CREATE DATABASE ${DB}`);
const env = { ...process.env, HELVYX_CONFIG: join(tmp, "config.toml"), HELVYX_DATA_DIR: join(tmp, "data"),
  HELVYX_LANG: "fr", HELVYX_DATABASE_URL: `postgres://postgres:test@127.0.0.1:55432/${DB}` };
writeFileSync(env.HELVYX_CONFIG, `[server]\nbind = "127.0.0.1"\nport = ${port}\n`);
execFileSync(BIN, ["user", "add", "ux", "--password-stdin"], { env, input: "ux-check-password\n", stdio: ["pipe", "ignore", "inherit"] });

let server;
const startServer = async () => { server = spawn(BIN, ["serve", "--port", String(port)], { env, stdio: "ignore" }); if (!await until(() => fetch(`${BASE}/healthz`).then((r) => r.ok, () => false), 20000)) throw new Error("server did not start"); };
const stopServer = () => new Promise((done) => { server.once("exit", done); server.kill("SIGKILL"); });
const chrome = spawn(process.env.CHROMIUM || "chromium", ["--headless=new", `--remote-debugging-port=${cdp}`, "--no-first-run", "--disable-gpu", `--user-data-dir=${join(tmp, "chrome")}`, "about:blank"], { stdio: "ignore", detached: true });
const stop = (code) => { try { process.kill(-chrome.pid, "SIGKILL"); } catch { /* gone */ } server?.kill("SIGKILL"); setTimeout(() => { try { psql(`DROP DATABASE IF EXISTS ${DB} WITH (FORCE)`); } catch { /* container already stopped */ } rmSync(tmp, { recursive: true, force: true, maxRetries: 5 }); process.exit(code); }, 500); };
process.on("SIGTERM", () => stop(2));
setTimeout(() => { console.log("FAIL timeout"); stop(2); }, 170000).unref();

const failed = [];
const check = (name, ok, seen = "") => { console.log(`${ok ? "ok  " : "FAIL"} ${name}${ok ? "" : ` ${JSON.stringify(seen)}`}`); if (!ok) failed.push(name); };

try {
  await startServer();
  await until(() => fetch(`http://127.0.0.1:${cdp}/json/version`).then(() => true, () => false));
  // The test's own session, apart from the browser: seeds tasks, changes them "elsewhere", reads the truth.
  const login = await fetch(`${BASE}/api/login`, { method: "POST", headers: { "Content-Type": "application/json" }, body: JSON.stringify({ username: "ux", password: "ux-check-password" }) });
  const cookie = login.headers.get("set-cookie").split(";")[0];
  const api = async (path, method = "GET", body) => { const response = await fetch(BASE + path, { method, headers: { cookie, Origin: BASE, ...(body ? { "Content-Type": "application/json" } : {}) }, body: body && JSON.stringify(body) }); if (!response.ok) throw new Error(`${method} ${path}: ${response.status} ${await response.text()}`); return response.json(); };
  const status = async (id) => (await api(`/api/tasks/${id}`)).status;
  const tomorrow = new Date(Date.now() + 86400000).toISOString();
  const add = async (title, more = {}) => { const task = await api("/api/tasks", "POST", { title, due_at: tomorrow, ...more }); return (task.task || task).id; };

  const targets = async () => (await fetch(`http://127.0.0.1:${cdp}/json`)).json();
  const open = async (url = BASE, opener = null) => {
    let target;
    if (opener) { // its own window: a tab in front would hide the opener, which sends its decision at once
      const { targetId } = await opener.send("Target.createTarget", { url, newWindow: true });
      target = await until(async () => (await targets()).find((entry) => entry.id === targetId));
    } else target = await (await fetch(`http://127.0.0.1:${cdp}/json/new?${encodeURIComponent(url)}`, { method: "PUT" })).json();
    const socket = new WebSocket(target.webSocketDebuggerUrl);
    await new Promise((done) => { socket.onopen = done; });
    const waiting = new Map();
    let last = 0;
    socket.onmessage = (message) => { const data = JSON.parse(message.data); waiting.get(data.id)?.(data.result); waiting.delete(data.id); };
    // The browser may never answer (a page that crashes): fail with the name of the call, do not hang.
    const send = (method, params = {}) => new Promise((done, fail) => {
      const limit = setTimeout(() => fail(new Error(`the browser gave no answer to ${method} in 10 s: ${JSON.stringify(params).slice(0, 200)}`)), 10000);
      waiting.set(++last, (result) => { clearTimeout(limit); done(result); });
      socket.send(JSON.stringify({ id: last, method, params }));
    });
    const js = async (expression) => (await send("Runtime.evaluate", { expression, awaitPromise: true, returnByValue: true }))?.result?.value;
    return { send, js, close: () => fetch(`http://127.0.0.1:${cdp}/json/close/${target.id}`) };
  };
  const mark = (id) => `document.querySelector('#pageView .task-row[data-task-id="${id}"]:not([hidden]) button.task-mark')`;
  const ready = async (page, id) => { if (!await until(async () => { await page.js(`window.HelvyxUI?.navigate("tasks")`); await sleep(250); return page.js(`!!${mark(id)}`); })) throw new Error(`task ${id} is not on the page`); };
  const tick = async (page, id) => { await ready(page, id); await page.js(`${mark(id)}.click()`); await sleep(50); };
  const stored = (page) => page.js(`localStorage.getItem("helvyx-unsent-action")`);
  const undo = (page) => page.js(`document.querySelector("#helvyxToast .toast-action").click()`);

  let page = await open();
  await page.js(`localStorage.setItem("helvyx-lang", "fr"); fetch("/api/login", { method: "POST", headers: { "Content-Type": "application/json" }, body: JSON.stringify({ username: "ux", password: "ux-check-password" }) }).then((r) => r.status)`);
  await page.send("Page.navigate", { url: BASE });
  check("the service worker is in charge", await until(() => page.js("!!navigator.serviceWorker.controller")));

  if (!only || only === "leave") {
    const leave = {
      reload: () => page.send("Page.reload"),
      "hard reload": () => page.send("Page.reload", { ignoreCache: true }),
      close: async () => { await page.close(); page = await open(); },
    };
    for (const [name, go] of Object.entries(leave)) for (const round of [1, 2, 3]) {
      const id = await add(`${name} ${round}`);
      await tick(page, id);
      const before = await status(id);
      await go();
      check(`${name} ${round}: the tick arrives`, before === "open" && await until(async () => await status(id) === "done", 5000), [before, await status(id)]);
      check(`${name} ${round}: nothing left on the device`, await until(async () => await stored(page) === null, 5000), await stored(page));
    }

    // The request is lost for good (as in a browser that drops it): the next start sends it, once.
    const block = (on) => page.send("Network.setBlockedURLs", { urls: on ? ["*/api/tasks/*/action"] : [] });
    await page.send("Network.enable");
    const repeat = await add("repeat", { recurrence: { freq: "daily" } });
    await tick(page, repeat);
    await block(true);
    await page.js(`window.dispatchEvent(new Event("pagehide"))`);
    await sleep(300);
    check("lost request: still open on the server", await status(repeat) === "open");
    await block(false);
    await page.send("Page.reload");
    check("lost request: sent at the next start", await until(async () => await status(repeat) === "done"));
    await page.send("Page.reload");
    await sleep(1500);
    const copies = (await api("/api/tasks?view=all")).filter((task) => task.title === "repeat" && task.status === "open");
    check("a repeating task advances once", copies.length === 1, copies.length);

    // Arrived, but the reply was lost: the decision is dropped, not sent again.
    const [again] = copies;
    await api(`/api/tasks/${again.id}/action`, "POST", { action: "complete" });
    await page.js(`localStorage.setItem("helvyx-unsent-action", JSON.stringify([{ id: ${again.id}, action: "complete", until: 0, before: ${JSON.stringify(JSON.stringify(["open", again.due_at, again.updated_at]))} }]))`);
    await page.send("Page.reload");
    await until(async () => await stored(page) === null);
    const after = (await api("/api/tasks?view=all")).filter((task) => task.title === "repeat" && task.status === "open");
    check("an action that arrived is not sent twice", after.length === 1 && await stored(page) === null, after.length);

    const moved = await add("moved elsewhere");
    await tick(page, moved);
    await block(true);
    await page.js(`window.dispatchEvent(new Event("pagehide"))`);
    await sleep(1100); // updated_at counts whole seconds
    await api(`/api/tasks/${moved}`, "PATCH", { title: "moved elsewhere, renamed" });
    await block(false);
    await page.send("Page.reload");
    check("a newer change elsewhere wins", await until(async () => (await page.js(`document.getElementById("helvyxToast")?.textContent || ""`)).includes("a changé entre-temps")) && await status(moved) === "open", await status(moved));

    const kept = await add("cancelled");
    await tick(page, kept);
    await undo(page);
    check("Annuler clears the device", await stored(page) === null, await stored(page));
    await page.send("Page.reload");
    await sleep(1500);
    check("Annuler still cancels", await status(kept) === "open", await status(kept));
  }

  if (!only || only === "offline") {
    // A second tab that starts inside the delay must not send what the first can still cancel.
    const shared = await add("two tabs");
    await tick(page, shared);
    const other = await open(`${BASE}/?view=today`, page);
    await sleep(1500);
    const early = await status(shared);
    await undo(page);
    await sleep(5500);
    check("another tab leaves Annuler its delay", early === "open" && await status(shared) === "open", [early, await status(shared)]);
    await other.close();

    // The page dies without a word: no pagehide, no request. The decision goes after its delay.
    const crash = await add("crash");
    await tick(page, crash);
    // Its service worker shares the process: killed with it, it holds the next navigation for about 40 s (Chromium 159).
    await page.send("ServiceWorker.enable");
    await page.send("ServiceWorker.stopAllWorkers");
    page.send("Page.crash").catch(() => {}); // a dead page does not answer
    await sleep(500);
    const dead = page;
    page = await open("about:blank");
    dead.close();
    await sleep(500);
    await page.send("Page.navigate", { url: BASE });
    check("crash: sent at the next start", await until(async () => await status(crash) === "done", 10000), [await status(crash), await stored(page), await page.js("document.visibilityState + document.body.innerText.slice(0, 200)")]);

    // Server down: tick, the delay ends, reload into the offline screen, the server returns.
    const down = await add("server down");
    const second = await add("server down too");
    await ready(page, down);
    await stopServer();
    await page.js(`${mark(down)}.click()`);
    await sleep(100);
    await page.js(`${mark(second)}.click()`);
    await sleep(5400);
    check("server down: both ticks are kept", JSON.parse(await stored(page) || "[]").length === 2, await stored(page));
    check("server down: their rows stay away", !await page.js(`!!${mark(down)} || !!${mark(second)}`));
    await page.send("Page.reload");
    await until(() => page.js(`!!document.querySelector(".offline-retry")`));
    await startServer();
    await page.js(`document.querySelector(".offline-retry").click()`);
    check("server back: both ticks arrive", await until(async () => await status(down) === "done" && await status(second) === "done"), [await status(down), await status(second)]);
  }

  if (!only || only === "windows") {
    // The other window waits for the end of an older decision: a newer one keeps its whole delay.
    const [older, newer] = [await add("two windows, older"), await add("two windows, newer")];
    await tick(page, older);
    const from = Date.now();
    const window2 = await open(`${BASE}/?view=today`, page);
    await sleep(3500 - (Date.now() - from));
    await tick(page, newer);
    await sleep(3600);
    const sent = await status(newer);
    await undo(page);
    const said = await page.js(`document.getElementById("helvyxToast").textContent`);
    await sleep(3000);
    check("two windows: Annuler tells the truth", sent === "open" && said.includes("Rien n’a changé") && await status(newer) === "open" && await status(older) === "done", [sent, said, await status(newer), await status(older)]);

    // The delay is over by the clock (the computer slept): the other window may have sent it, so nothing is promised.
    const slept = await add("two windows, slept");
    await tick(page, slept);
    await page.js(`(() => { const real = Date.now; Date.now = () => real() + 60000; })()`);
    await undo(page);
    const told = await page.js(`document.getElementById("helvyxToast").textContent`);
    check("delay over by the clock: Annuler does not promise", told.includes("Trop tard") && await until(async () => await status(slept) === "done", 10000), [told, await status(slept)]);
  }
} catch (failure) {
  console.log(failure);
  failed.push("crashed");
}
console.log(failed.length ? `${failed.length} failed` : "all good");
stop(failed.length ? 1 : 0);
