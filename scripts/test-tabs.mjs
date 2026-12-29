#!/usr/bin/env node
// Ten tabs over plain HTTP all load, and a tab shown again is up to date (#113): a browser keeps six connections per
// server, so only a visible tab holds its live stream. A server that stops and returns gets the stream back too.
//
//   scripts/test-db.sh start && cargo build -p helvyx-cli && node scripts/test-tabs.mjs
//
// Throwaway server and browser profile. Needs `chromium` (or CHROMIUM=/path); HELVYX_BIN picks another binary.
// HOLD=30 leaves the page that many seconds in front of each broken stream (3 otherwise), then one case waits for the
// page's own 60 s timer: about 5 minutes.
// HELVYX_TEST_DATABASE_SERVER (as for cargo test) picks another PostgreSQL, reached with a local psql.
import { execFileSync, spawn } from "node:child_process";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { createServer as createProxy, request } from "node:http";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { freePort } from "./test-ports.mjs";

const HOLD = Number(process.env.HOLD || 3) * 1000;
const BIN = process.env.HELVYX_BIN || resolve(import.meta.dirname, "../target/debug/helvyx");
const sleep = (ms) => new Promise((done) => setTimeout(done, ms));
const until = async (test, ms = 8000) => { for (const end = Date.now() + ms; Date.now() < end; await sleep(100)) { const value = await test(); if (value) return value; } return null; };
const tmp = mkdtempSync(join(tmpdir(), "helvyx-tabs-"));
const [port, cdp] = [await freePort(), await freePort()];
const BASE = `http://127.0.0.1:${port}`;
const DB = `helvyx_tabs_${process.pid}`;
const PG = process.env.HELVYX_TEST_DATABASE_SERVER;
const SQL = ["-X", "-q", "-v", "ON_ERROR_STOP=1"];
const psql = (query) => (PG ? execFileSync("psql", [...SQL, `${PG}/postgres`], { input: query }) : execFileSync("docker", ["exec", "-i", "helvyx-pg-test", "psql", ...SQL, "-U", "postgres"], { input: query }));
psql(`CREATE DATABASE ${DB}`);
const env = { ...process.env, HELVYX_CONFIG: join(tmp, "config.toml"), HELVYX_DATA_DIR: join(tmp, "data"),
  HELVYX_LANG: "fr", HELVYX_DATABASE_URL: `${PG || "postgres://postgres:test@127.0.0.1:55432"}/${DB}` };
writeFileSync(env.HELVYX_CONFIG, `[server]\nbind = "127.0.0.1"\nport = ${port}\n`);
execFileSync(BIN, ["user", "add", "ux", "--password-stdin"], { env, input: "ux-check-password\n", stdio: ["pipe", "ignore", "inherit"] });

let server;
const startServer = async () => { server = spawn(BIN, ["serve", "--port", String(port)], { env, stdio: "ignore" }); if (!await until(() => fetch(`${BASE}/healthz`).then((r) => r.ok, () => false), 20000)) throw new Error("server did not start"); };
const stopServer = () => new Promise((done) => { server.once("exit", done); server.kill(); });
const chrome = spawn(process.env.CHROMIUM || "chromium", ["--headless=new", `--remote-debugging-port=${cdp}`, "--no-first-run", "--disable-gpu", `--user-data-dir=${join(tmp, "chrome")}`, "about:blank"], { stdio: "ignore", detached: true });
const stop = (code) => { try { process.kill(-chrome.pid, "SIGKILL"); } catch { /* gone */ } server?.kill(); setTimeout(() => { try { psql(`DROP DATABASE IF EXISTS ${DB} WITH (FORCE)`); } catch { /* container already stopped */ } rmSync(tmp, { recursive: true, force: true, maxRetries: 5 }); process.exit(code); }, 500); };
process.on("SIGTERM", () => stop(2));
setTimeout(() => { console.log("FAIL timeout"); stop(2); }, 170000 + (HOLD > 3000 ? 5 * HOLD + 60000 : 0)).unref();

const failed = [];
const check = (name, ok, seen = "") => { console.log(`${ok ? "ok  " : "FAIL"} ${name}${ok ? "" : ` ${JSON.stringify(seen)}`}`); if (!ok) failed.push(name); };

try {
  await startServer();
  await until(() => fetch(`http://127.0.0.1:${cdp}/json/version`).then(() => true, () => false));
  // The test's own session, apart from the browser: seeds tasks, changes them "elsewhere", reads the truth.
  const login = await fetch(`${BASE}/api/login`, { method: "POST", headers: { "Content-Type": "application/json" }, body: JSON.stringify({ username: "ux", password: "ux-check-password" }) });
  const cookie = login.headers.get("set-cookie").split(";")[0];
  const api = async (path, method = "GET", body) => { const response = await fetch(BASE + path, { method, headers: { cookie, Origin: BASE, ...(body ? { "Content-Type": "application/json" } : {}) }, body: body && JSON.stringify(body) }); if (!response.ok) throw new Error(`${method} ${path}: ${response.status} ${await response.text()}`); return response.json(); };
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
  const add = (title) => api("/api/notes", "POST", { title, body_md: "début" });
  const signIn = `localStorage.setItem("helvyx-lang", "fr"); fetch("/api/login", { method: "POST", headers: { "Content-Type": "application/json" }, body: JSON.stringify({ username: "ux", password: "ux-check-password" }) }).then((r) => r.status)`;
  const loaded = (tab) => until(() => tab.js(`!!document.getElementById("taskComposer")`), 12000);
  const front = (tab) => tab.send("Page.bringToFront");

  const first = await open();
  await first.js(signIn);
  await first.send("Page.navigate", { url: BASE });
  await loaded(first);
  const note = await add("onglets");
  await until(async () => { await first.js(`window.HelvyxUI?.navigate("notes")`); await sleep(400); return first.js(`!!document.querySelector('.note-row[data-id="${note.id}"]')`); });
  await first.js(`document.querySelector('.note-row[data-id="${note.id}"]').click()`);
  await until(() => first.js(`!!document.getElementById("noteBody")`));
  await first.js(`(() => { document.getElementById("noteTabWrite").click(); const field = document.getElementById("noteBody"); field.focus(); field.setSelectionRange(field.value.length, field.value.length); })()`);
  await first.send("Input.insertText", { text: " tapé" });
  // Nine more tabs at once, each hiding the one before. Typed text is not saved yet when the first is hidden.
  const tabs = [first];
  for (let n = 2; n <= 10; n += 1) {
    const tab = await open();
    tabs.push(tab);
    check(`tab ${n} loads`, await loaded(tab));
    if (failed.length) break;
  }
  check("the text typed before leaving the tab is saved", await until(async () => (await api("/api/notes")).notes.some((entry) => entry.body_md === "début tapé"), 6000));
  await api(`/api/notes/${note.id}`, "PATCH", { body_md: "changé ailleurs" });
  await front(first);
  check("a tab shown again is up to date", await until(() => first.js(`document.getElementById("noteBody")?.value === "changé ailleurs"`), 6000), await first.js(`document.getElementById("noteBody")?.value`));
  await api(`/api/notes/${note.id}`, "PATCH", { body_md: "puis en direct" });
  check("and follows live changes again", await until(() => first.js(`document.getElementById("noteBody")?.value === "puis en direct"`), 6000), await first.js(`document.getElementById("noteBody")?.value`));

  // The server stops and returns while the tab stays visible. Any request finds it first, long before the 60 s timer.
  const shows = (title) => until(() => first.js(`document.querySelector(".app-main").innerText.includes("${title}")`), 6000);
  await first.js(`HelvyxUI.navigate("tasks")`);
  await until(() => first.js(`!document.getElementById("noteBody")`));
  await stopServer();
  check("the page says that the server is away", await until(() => first.js(`document.getElementById("offlineBanner")?.hidden === false`)), await first.js(`[document.visibilityState, document.getElementById("offlineBanner")?.outerHTML.slice(0, 80), document.body.innerText.slice(0, 200)]`));
  await startServer();
  await api("/api/tasks", "POST", { title: "ajoutée pendant la coupure" });
  await first.js(`HelvyxUI.testNotify(document.createElement("button"))`);
  check("and that it is back", await until(() => first.js(`document.getElementById("offlineBanner")?.hidden === true`)));
  check("what was missed is shown", await shows("ajoutée pendant la coupure"));
  await api("/api/tasks", "POST", { title: "ajoutée en direct" });
  check("the page is live again", await shows("ajoutée en direct"));

  // Behind a proxy that breaks the stream: the page asks a few times, never in a loop, and is live once the proxy is good.
  // `stream` is "good", a status, "cut", "down" (nothing answers) or how many ms a stream lasts. Other answers take 150 ms.
  let stream = "good", asked = 0;
  const live = new Set();
  const proxy = createProxy((ask, answer) => {
    if (ask.url.startsWith("/api/")) asked += 1;
    answer.setHeader("Connection", "close"); // Chromium itself repeats a request on each idle connection cut: count the page's own
    if (stream === "down") return ask.socket.destroy();
    const isStream = ask.url === "/api/stream";
    if (isStream && stream !== "good") {
      if (stream === "cut") return ask.socket.destroy();
      if (stream === 503) return answer.writeHead(503).end();
      answer.writeHead(200, { "Content-Type": "text/event-stream" }).flushHeaders();
      return setTimeout(() => answer.end(), stream);
    }
    if (isStream) { live.add(answer); answer.on("close", () => live.delete(answer)); }
    const pass = request({ host: "127.0.0.1", port, path: ask.url, method: ask.method, headers: ask.headers }, (back) => setTimeout(() => { answer.writeHead(back.statusCode, { ...back.headers, connection: "close" }); answer.flushHeaders(); back.pipe(answer); }, isStream ? 0 : 150));
    pass.on("error", () => answer.destroy());
    answer.on("close", () => pass.destroy());
    ask.pipe(pass);
  });
  const proxyPort = await freePort();
  await new Promise((done) => proxy.listen(proxyPort, "127.0.0.1", done));
  const behind = await open(`http://127.0.0.1:${proxyPort}/?view=tasks`);
  await front(behind);
  check("the page loads behind the proxy", await loaded(behind) && await until(() => live.size));
  const seen = (title, ms = 6000) => until(() => behind.js(`document.querySelector(".app-main").innerText.includes("${title}")`), ms);
  for (const broken of [503, "cut", 50, 5, "down"]) {
    const name = typeof broken === "number" && broken < 100 ? `stream that ends after ${broken} ms` : `stream ${broken}`;
    await sleep(1500); // what the case before started is over
    stream = broken;
    for (const answer of live) answer.destroy();
    await until(() => behind.js(`document.getElementById("offlineBanner")?.hidden === false`));
    asked = 0;
    await behind.js(`HelvyxUI.testNotify(document.createElement("button"))`); // the first retry comes too early
    await sleep(HOLD);
    console.log(`     ${name}: ${asked} requests in ${HOLD / 1000} s`);
    check(`${name}: no loop`, asked <= 8, asked);
    stream = "good";
    await api("/api/tasks", "POST", { title: `manquée ${broken}` });
    const alone = HOLD > 3000 && broken === 5; // nobody touches the page
    if (!alone) await behind.js(`HelvyxUI.testNotify(document.createElement("button"))`);
    check(`${name}: what was missed is shown${alone ? ", untouched" : ""}`, await seen(`manquée ${broken}`, alone ? 65000 : 6000));
    await api("/api/tasks", "POST", { title: `direct ${broken}` });
    check(`${name}: live again`, await seen(`direct ${broken}`));
  }
  proxy.close();
} catch (failure) {
  console.log(failure);
  failed.push("crashed");
}
console.log(failed.length ? `${failed.length} failed` : "all good");
stop(failed.length ? 1 : 0);
