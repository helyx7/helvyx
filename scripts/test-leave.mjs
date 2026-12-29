#!/usr/bin/env node
// A decision still inside its "Annuler" delay must survive leaving the page: reload, hard reload, close, crash, server down.
// It is sent once, never over a newer change, and "Annuler" still cancels.
//
//   scripts/test-db.sh start && cargo build -p helvyx-cli && node scripts/test-leave.mjs
//
// Throwaway server and browser profile, data created through the API. Needs `chromium` (or CHROMIUM=/path); HELVYX_BIN picks
// another binary. UX_ONLY=leave|offline|windows|undo|hidden|batch|after runs one part, so they can run side by side.
import { execFileSync, spawn } from "node:child_process";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { freePort } from "./test-ports.mjs";

const BIN = process.env.HELVYX_BIN || resolve(import.meta.dirname, "../target/debug/helvyx");
const only = process.env.UX_ONLY;
const sleep = (ms) => new Promise((done) => setTimeout(done, ms));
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
setTimeout(() => { console.log("FAIL timeout"); stop(2); }, 280000).unref();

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
    // Before that, a sign-in is lost without a word: it runs in the empty page that comes first.
    if (!await until(() => js(`(${url === "about:blank"} || location.href !== "about:blank") && document.readyState === "complete"`), 20000)) throw new Error("the page did not load");
    return { send, js, close: () => fetch(`http://127.0.0.1:${cdp}/json/close/${target.id}`) };
  };
  const mark = (id) => `document.querySelector('#pageView .task-row[data-task-id="${id}"]:not([hidden]) button.task-mark')`;
  const ready = async (page, id) => { if (!await until(async () => { await page.js(`window.HelvyxUI?.navigate("tasks")`); await sleep(250); return page.js(`!!${mark(id)}`); })) throw new Error(`task ${id} is not on the page`); };
  const tick = async (page, id) => { await ready(page, id); await page.js(`${mark(id)}.click()`); await sleep(50); };
  const tickAlso = async (page, id) => { await page.js(`${mark(id)}.click()`); await sleep(50); }; // on the same page: changing page sends what waits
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
    // Two ticks share one bar: the other window, which saw the older one first, waits as long as the bar does.
    const [older, newer] = [await add("two windows, older"), await add("two windows, newer")];
    await tick(page, older);
    const from = Date.now();
    const window2 = await open(`${BASE}/?view=today`, page);
    await sleep(3500 - (Date.now() - from));
    await tickAlso(page, newer);
    await sleep(6500); // the first delay of the older one, and the second that the other window adds, are over
    const sent = [await status(older), await status(newer)];
    await undo(page);
    const said = await page.js(`document.getElementById("helvyxToast").textContent`);
    await sleep(3000);
    check("two windows: Annuler tells the truth", sent.join() === "open,open" && said.includes("Rien n’a changé") && await status(newer) === "open" && await status(older) === "open", [sent, said, await status(newer), await status(older)]);

    // The delay is over by the clock (the computer slept): the other window may have sent it, so nothing is promised.
    const slept = await add("two windows, slept");
    await tick(page, slept);
    await page.js(`(() => { const real = Date.now; Date.now = () => real() + 60000; })()`);
    const told = await page.js(`(() => { document.querySelector("#helvyxToast .toast-action").click(); return document.getElementById("helvyxToast").textContent; })()`);
    check("delay over by the clock: Annuler does not promise", told.includes("Trop tard") && await until(async () => await status(slept) === "done", 10000), [told, await status(slept)]);
  }
  // The bar as the user sees it: its words, and whether it still offers « Annuler ».
  const bar = () => page.js(`(() => { const node = document.getElementById("helvyxToast"); const shown = node.classList.contains("is-visible"); return { shown, offers: shown && !!node.querySelector(".toast-action"), text: shown ? node.querySelector(".toast-msg")?.textContent || "" : "" }; })()`);
  const pointer = async (over) => {
    const at = await page.js(`(() => { const box = document.getElementById("helvyxToast").getBoundingClientRect(); return [box.left + 60, box.top + box.height / 2]; })()`);
    await page.send("Input.dispatchMouseEvent", { type: "mouseMoved", x: over ? at[0] : 5, y: over ? at[1] : 5 });
  };
  const hide = (hidden) => page.js(`(() => { Object.defineProperty(document, "hidden", { configurable: true, get: () => ${hidden} }); Object.defineProperty(document, "visibilityState", { configurable: true, get: () => ${hidden} ? "hidden" : "visible" }); document.dispatchEvent(new Event("visibilitychange")); })()`);

  if (!only || only === "undo") {
    // One clock: the pointer on the bar holds the decision too, in this window and in another one.
    const held = await add("held under the pointer");
    await tick(page, held);
    await sleep(400);
    await pointer(true);
    const witness = await open(`${BASE}/?view=today`, page);
    await sleep(11500);
    const [offered, waiting] = [await bar(), await status(held)];
    await undo(page);
    const said = (await bar()).text;
    await sleep(1500);
    check("pointer on the bar: Annuler works after 11 s", offered.offers && waiting === "open" && said.includes("Rien n’a changé") && await status(held) === "open", [offered, waiting, said, await status(held)]);
    await witness.close();
    await pointer(false);

    const released = await add("released by the pointer");
    await tick(page, released);
    await sleep(400);
    await pointer(true);
    await sleep(9500);
    const during = await status(released);
    await pointer(false);
    check("pointer gone: the time goes on, then the action leaves", during === "open" && await until(async () => await status(released) === "done", 9500) && !(await bar()).offers, [during, await status(released), await bar()]);

    // The bar and the action end together.
    const together = await add("ends with the bar");
    await tick(page, together);
    await until(async () => !(await bar()).offers, 12000);
    check("the bar closes: the action is sent", await until(async () => await status(together) === "done", 1500), await status(together));

    // Another page sends the action at once: nothing is offered that cannot be done.
    const left = await add("page changed");
    await tick(page, left);
    await page.js(`window.HelvyxUI.navigate("today")`);
    check("another page: sent, and Annuler is gone", await until(async () => await status(left) === "done", 3000) && !(await bar()).offers, [await status(left), await bar()]);
  }

  if (!only || only === "hidden") {
    const away = await add("hidden tab");
    await tick(page, away);
    await hide(true);
    check("hidden tab: the action is sent at once", await until(async () => await status(away) === "done", 3000), await status(away));
    await hide(false);
    check("back on the tab: no Annuler for what is sent", !(await bar()).offers, await bar());

    // A removal in a checklist waits for the bar as well.
    const listed = await add("with a checklist");
    const withList = await api(`/api/tasks/${listed}/checklist`, "POST", { text: "first line" });
    const lines = async () => (await api(`/api/tasks/${listed}`)).checklist.length;
    await ready(page, listed);
    await page.js(`window.HelvyxUI.openTaskDetail(${listed})`);
    await until(() => page.js(`!!document.querySelector("[data-check-remove]")`));
    await page.js(`document.querySelector("[data-check-remove]").click()`);
    await sleep(100);
    const open1 = await bar();
    await hide(true);
    const gone = await until(async () => await lines() === 0, 3000);
    await hide(false);
    check("hidden tab: a removed line is sent, without Annuler", Boolean(withList) && open1.offers && gone && !(await bar()).offers, [open1, await lines(), await bar()]);
    await page.js(`document.querySelectorAll("dialog[open]").forEach((dialog) => dialog.close())`);
  }

  if (!only || only === "batch") {
    const [first, second] = [await add("batch one"), await add("batch two")];
    await tick(page, first);
    await sleep(1000);
    await tickAlso(page, second);
    await sleep(300);
    const both = await bar();
    check("two tasks finished: the bar counts them", both.text.startsWith("2 tâches terminées"), both);
    await sleep(1500);
    await undo(page);
    await sleep(1500);
    check("Annuler brings both back", await status(first) === "open" && await status(second) === "open" && await stored(page) === null && await page.js(`!!${mark(first)} && !!${mark(second)}`), [await status(first), await status(second), await stored(page)]);
    await tick(page, first);
    await tickAlso(page, second);
    check("without Annuler both are sent", await until(async () => await status(first) === "done" && await status(second) === "done", 11000), [await status(first), await status(second)]);
    // Another kind of action takes the place of the first, which is sent.
    const [third, fourth] = [await add("kind one"), await add("kind two")];
    await tick(page, third);
    await page.js(`window.HelvyxUI.taskAction(${fourth}, "dismiss", null, "list")`);
    const sentNow = await until(async () => await status(third) === "done", 3000);
    await undo(page);
    await sleep(800);
    check("another kind: the first is sent, Annuler is for the second", sentNow && await status(fourth) === "open", [await status(third), await status(fourth)]);
  }
  // Once the action is sent: the other pages show it.
  if (!only || only === "after") {
    const go = async (view) => { await page.js(`window.HelvyxUI.navigate("${view}")`); await until(() => page.js(`document.documentElement && !document.querySelector("#pageView .skeleton")`)); };
    const trash = () => page.js(`[...document.querySelectorAll("#pageView .trash-row")].map((row) => row.querySelector(".trash-title").textContent + ": " + [...row.querySelectorAll("[data-trash-action]")].map((button) => button.dataset.trashAction)).sort().join("; ")`);
    if (only) { // the first part would have filled the trash
      await until(() => page.js(`Boolean(window.HelvyxUI)`)); await go("trash");
      const says = await until(() => page.js(`document.querySelector("#pageView .empty-state")?.textContent`));
      check("the empty trash says that a note does not come here", /note/i.test(says || ""), says);
    }
    const [finished, retired, counted] = [await add("after finished"), await add("after removed"), await add("after counted")];
    await tick(page, finished);
    check("after the undo time: the finished task is sent", await until(async () => await status(finished) === "done", 11000));
    await ready(page, retired);
    await page.js(`window.HelvyxUI.taskAction(${retired}, "dismiss", null, "list")`);
    check("after the undo time: the removed task is sent", await until(async () => await status(retired) === "dismissed", 11000));
    await go("trash");
    const both = async () => { const seen = await trash(); return seen.includes("after finished: reopen") && seen.includes("after removed: reopen"); };
    check("the trash page holds the finished and the removed task", await until(both, 3000), await trash());
    await page.js(`[...document.querySelectorAll(".trash-row")].find((row) => row.textContent.includes("after removed"))?.querySelector("button").click()`);
    check("a removed task comes back from there", await until(async () => await status(retired) === "open", 3000), await status(retired));

    const figure = () => page.js(`document.querySelector('#pageView [data-figure="finished"]')?.textContent`);
    await go("stats");
    const before = Number(await until(figure));
    await tick(page, counted);
    // A slow server: Statistiques is drawn before the action has arrived.
    await page.js(`(() => { const real = window.fetch; window.fetch = async (url, options) => { if (String(url).endsWith("/action")) await new Promise((done) => setTimeout(done, 900)); return real(url, options); }; })()`);
    await go("stats");
    check("Statistiques opened during the undo time counts the task once it is sent", before > 0 && await until(async () => Number(await figure()) === before + 1, 5000), [before, await figure()]);
  }
} catch (failure) {
  console.log(failure);
  failed.push("crashed");
}
console.log(failed.length ? `${failed.length} failed` : "all good");
stop(failed.length ? 1 : 0);
