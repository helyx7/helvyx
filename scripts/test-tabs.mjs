#!/usr/bin/env node
// Ten tabs over plain HTTP all load, and a tab shown again is up to date (#113): a browser keeps six connections per
// server, so only a visible tab holds its live stream.
//
//   cargo build -p helvyx-cli && node scripts/test-tabs.mjs
//
// Throwaway server and browser profile. Needs `chromium` (or CHROMIUM=/path); HELVYX_BIN picks another binary.
import { execFileSync, spawn } from "node:child_process";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { createServer } from "node:net";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";

const BIN = process.env.HELVYX_BIN || resolve(import.meta.dirname, "../target/debug/helvyx");
const sleep = (ms) => new Promise((done) => setTimeout(done, ms));
const freePort = () => new Promise((done) => { const probe = createServer().listen(0, "127.0.0.1", () => { const { port } = probe.address(); probe.close(() => done(port)); }); });
const until = async (test, ms = 8000) => { for (const end = Date.now() + ms; Date.now() < end; await sleep(100)) { const value = await test(); if (value) return value; } return null; };
const tmp = mkdtempSync(join(tmpdir(), "helvyx-tabs-"));
const [port, cdp] = [await freePort(), await freePort()];
const BASE = `http://127.0.0.1:${port}`;
const env = { ...process.env, HELVYX_CONFIG: join(tmp, "config.toml"), HELVYX_DATA_DIR: join(tmp, "data") };
writeFileSync(env.HELVYX_CONFIG, `[server]\nbind = "127.0.0.1"\nport = ${port}\n`);
execFileSync(BIN, ["user", "add", "ux", "--password-stdin"], { env, input: "ux-check-password\n", stdio: ["pipe", "ignore", "inherit"] });

let server;
const startServer = async () => { server = spawn(BIN, ["serve", "--port", String(port)], { env, stdio: "ignore" }); if (!await until(() => fetch(`${BASE}/healthz`).then((r) => r.ok, () => false), 20000)) throw new Error("server did not start"); };
const stopServer = () => new Promise((done) => { server.once("exit", done); server.kill(); });
const chrome = spawn(process.env.CHROMIUM || "chromium", ["--headless=new", `--remote-debugging-port=${cdp}`, "--no-first-run", "--disable-gpu", `--user-data-dir=${join(tmp, "chrome")}`, "about:blank"], { stdio: "ignore", detached: true });
const stop = (code) => { try { process.kill(-chrome.pid, "SIGKILL"); } catch { /* gone */ } server?.kill(); setTimeout(() => { rmSync(tmp, { recursive: true, force: true, maxRetries: 5 }); process.exit(code); }, 500); };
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
  const add = (title) => api("/api/notes", "POST", { title, body_md: "début" });
  const signIn = `fetch("/api/login", { method: "POST", headers: { "Content-Type": "application/json" }, body: JSON.stringify({ username: "ux", password: "ux-check-password" }) }).then((r) => r.status)`;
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
} catch (failure) {
  console.log(failure);
  failed.push("crashed");
}
console.log(failed.length ? `${failed.length} failed` : "all good");
stop(failed.length ? 1 : 0);
