#!/usr/bin/env node
// Text typed in a note is never lost without the user knowing: reload, server down, two tabs, two devices, note deleted.
//
//   scripts/test-db.sh start && cargo build -p helvyx-cli && node scripts/test-notes.mjs
//
// Throwaway server and browser profile, notes created through the API. Needs `chromium` (or CHROMIUM=/path); HELVYX_BIN picks
// another binary. UX_ONLY=draft|same-id|conflict|list|abandoned|create runs one part alone.
// All but "draft" and "same-id" need a server that gives each note a "version"; on an older one they are reported as skipped.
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
const tmp = mkdtempSync(join(tmpdir(), "helvyx-notes-"));
const [port, cdp] = [await freePort(), await freePort()];
const BASE = `http://127.0.0.1:${port}`;
const DB = `helvyx_notes_${process.pid}`;
const psql = (query) => execFileSync("docker", ["exec", "-i", "helvyx-pg-test", "psql", "-X", "-q", "-v", "ON_ERROR_STOP=1", "-U", "postgres"], { input: query });
psql(`CREATE DATABASE ${DB}`);
const env = { ...process.env, HELVYX_CONFIG: join(tmp, "config.toml"), HELVYX_DATA_DIR: join(tmp, "data"),
  HELVYX_DATABASE_URL: `postgres://postgres:test@127.0.0.1:55432/${DB}` };
writeFileSync(env.HELVYX_CONFIG, `[server]\nbind = "127.0.0.1"\nport = ${port}\n`);
execFileSync(BIN, ["user", "add", "ux", "--password-stdin"], { env, input: "ux-check-password\n", stdio: ["pipe", "ignore", "inherit"] });

let server;
const startServer = async () => { server = spawn(BIN, ["serve", "--port", String(port)], { env, stdio: "ignore" }); if (!await until(() => fetch(`${BASE}/healthz`).then((r) => r.ok, () => false), 20000)) throw new Error("server did not start"); };
const stopServer = () => new Promise((done) => { server.once("exit", done); server.kill(); });
const chrome = spawn(process.env.CHROMIUM || "chromium", ["--headless=new", `--remote-debugging-port=${cdp}`, "--no-first-run", "--disable-gpu", `--user-data-dir=${join(tmp, "chrome")}`, "about:blank"], { stdio: "ignore", detached: true });
const stop = (code) => { try { process.kill(-chrome.pid, "SIGKILL"); } catch { /* gone */ } server?.kill(); setTimeout(() => { try { psql(`DROP DATABASE IF EXISTS ${DB} WITH (FORCE)`); } catch { /* container already stopped */ } rmSync(tmp, { recursive: true, force: true, maxRetries: 5 }); process.exit(code); }, 500); };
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
  const add = (title, body_md = "début", more = {}) => api("/api/notes", "POST", { title, body_md, ...more });
  const all = async () => (await api("/api/notes")).notes;
  const note = async (id) => (await all()).find((entry) => entry.id === id);
  const elsewhere = (id, patch) => api(`/api/notes/${id}`, "PATCH", patch);
  const show = async (target, id) => {
    if (!await until(async () => { await target.js(`window.HelvyxUI?.navigate("notes")`); await sleep(400); return target.js(`!!document.querySelector('.note-row[data-id="${id}"][data-type="note"]')`); })) throw new Error(`note ${id} is not in the list`);
    await target.js(`document.querySelector('.note-row[data-id="${id}"][data-type="note"]').click()`);
    if (!await until(() => target.js(`document.querySelector(".note-editor")?.dataset.id === "${id}"`))) throw new Error(`note ${id} did not open`);
    await target.js(`document.getElementById("noteTabWrite").click()`);
  };
  // Real typing, at the end of the field.
  const type = async (target, text, field = "noteBody") => { await target.js(`(() => { const field = document.getElementById("${field}"); field.focus(); field.setSelectionRange(field.value.length, field.value.length); })()`); await target.send("Input.insertText", { text }); };
  const typed = (target) => target.js(`document.getElementById("noteBody")?.value`);
  const left = (target) => target.js(`Object.keys(localStorage).filter((key) => key.startsWith("helvyx-note-draft")).length`);
  const asks = (target) => target.js(`!!document.querySelector("#noteConflict [data-keep-both]")`);
  const has = (id, text) => until(async () => (await note(id))?.body_md === text, 6000);

  let page = await open();
  await page.js(`fetch("/api/login", { method: "POST", headers: { "Content-Type": "application/json" }, body: JSON.stringify({ username: "ux", password: "ux-check-password" }) }).then((r) => r.status)`);
  await page.send("Page.navigate", { url: BASE });
  check("the service worker is in charge", await until(() => page.js("!!navigator.serviceWorker.controller")));

  if (!only || only === "draft") {
    for (const wait of [0, 200]) for (const round of [1, 2, 3]) {
      const { id } = await add(`reload ${wait} ${round}`);
      await show(page, id);
      await type(page, " tapé");
      await sleep(wait);
      await page.send("Page.reload");
      check(`reload after ${wait} ms, ${round}: the text arrives`, await has(id, "début tapé"), (await note(id)).body_md);
    }
    check("nothing left on the device", await until(async () => await left(page) === 0), await left(page));

    // The page dies without a word, before the automatic save.
    const crash = await add("crash");
    await show(page, crash.id);
    await type(page, " tapé");
    await sleep(200);
    // Its service worker shares the process: killed with it, it holds the next navigation for about 40 s (Chromium 159).
    await page.send("ServiceWorker.enable");
    await page.send("ServiceWorker.stopAllWorkers");
    page.send("Page.crash").catch(() => {}); // a dead page does not answer
    await sleep(500);
    const dead = page;
    page = await open("about:blank");
    dead.close();
    await page.send("Page.navigate", { url: BASE });
    // Another tab may still own the text for a while: the test does not wait 90 s, it ages what is stored.
    await until(() => page.js(`!!window.HelvyxUI && !!document.querySelector("[data-view]")`));
    await page.js(`Object.keys(localStorage).filter((key) => key.startsWith("helvyx-note-draft")).forEach((key) => localStorage.setItem(key, JSON.stringify({ ...JSON.parse(localStorage.getItem(key)), at: 0 })))`);
    await page.send("Page.reload");
    check("crash: sent at the next start", await has(crash.id, "début tapé"), (await note(crash.id)).body_md);

    // Server down: two notes typed in, reload into the offline screen, the server returns.
    const [first, second] = [await add("down 1"), await add("down 2")];
    await show(page, first.id);
    await stopServer();
    await type(page, " un");
    await sleep(1000);
    await page.js(`document.querySelector('.note-row[data-id="${second.id}"]').click()`);
    await until(() => page.js(`document.querySelector(".note-editor")?.dataset.id === "${second.id}"`));
    await page.js(`document.getElementById("noteTabWrite").click()`);
    await type(page, " deux");
    if (await typed(page) !== "début deux") throw new Error(`typed: ${await typed(page)}`);
    await sleep(300);
    await page.send("Page.reload");
    await until(() => page.js(`!!document.querySelector(".offline-retry")`));
    await startServer();
    await page.js(`document.querySelector(".offline-retry").click()`);
    check("server back: both texts arrive", await has(first.id, "début un") && await has(second.id, "début deux"), [(await note(first.id)).body_md, (await note(second.id)).body_md]);

    // "Sans titre" is a placeholder: typing in the title replaces it.
    await until(async () => { await page.js(`HelvyxUI.navigate("notes")`); await sleep(400); return page.js(`!!document.getElementById("noteNew")`); });
    await page.js(`document.getElementById("noteNew").click()`);
    await until(() => page.js(`document.activeElement?.id === "noteTitle"`));
    await type(page, "Deux", "noteTitle");
    check("a new note takes the typed title alone", await until(async () => (await all()).some((entry) => entry.title === "Deux"), 4000), (await all()).map((entry) => entry.title).filter((title) => title.includes("Deux")));
  }

  // A note and a document can have the same number: saving one leaves the row of the other alone.
  if (!only || only === "same-id") {
    const { id } = await add("same number", "Voir [[fiche_de_cours]]");
    psql(`\\c ${DB}\nINSERT INTO documents (id, title, path, mime, sha256, size) VALUES (${id}, 'fiche_de_cours.md', 'blobs/none', 'text/markdown', 'x', 12);`);
    await show(page, id);
    await page.js(`document.querySelector('[data-kfilter="all"]').click()`);
    // Above the note in the list, where a selector on the number alone finds it first.
    await page.js(`(() => { const row = (type) => document.querySelector('.note-row[data-type="' + type + '"][data-id="${id}"]'); row("note").before(row("doc")); })()`);
    const name = (type) => page.js(`document.querySelector('.note-row[data-type="${type}"][data-id="${id}"] .note-row-name')?.textContent`);
    await type(page, " bis", "noteTitle");
    check("same number: the row of the note follows its title", await until(async () => await name("note") === "same number bis"), await name("note"));
    check("same number: the row of the document keeps its own", await name("doc") === "Fiche de cours", await name("doc"));
    await page.js(`document.querySelector('[data-kfilter="notes"]').click()`);
    await page.js(`document.getElementById("noteTabPreview").click()`);
    await until(() => page.js(`!!document.querySelector("#notePreview .doc-wikilink")`));
    await page.js(`document.querySelector("#notePreview .doc-wikilink").click()`);
    check("a link to a document opens it, with its row marked in the list", await until(() => page.js(`document.querySelector('.note-row[data-type="doc"][data-id="${id}"]')?.getAttribute("aria-current") === "true" && document.querySelector(".knowledge-doc")?.dataset.doc === "${id}"`)));
  }

  if (!only || only === "conflict") {
    if ((await add("probe")).version === undefined) console.log("skip conflict: this server gives notes no version");
    else {
      const taken = await add("two devices");
      await show(page, taken.id);
      await type(page, " ici");
      await elsewhere(taken.id, { body_md: "ailleurs" });
      check("two devices: the page asks", await until(() => asks(page), 4000));
      check("two devices: nobody's text is gone", (await note(taken.id)).body_md === "ailleurs" && await typed(page) === "début ici", [(await note(taken.id)).body_md, await typed(page)]);
      await type(page, " encore");
      await sleep(1200);
      check("two devices: no automatic save meanwhile", (await note(taken.id)).body_md === "ailleurs");
      await page.send("Page.reload");
      await sleep(500);
      await show(page, taken.id);
      check("two devices: still there after a reload", await until(() => asks(page), 4000) && await typed(page) === "début ici encore", await typed(page));
      await page.js(`document.querySelector("#noteConflict [data-keep-both]").click()`);
      check("keep both: mine is a new note", await until(async () => (await all()).some((entry) => entry.id !== taken.id && entry.body_md === "début ici encore")) && (await note(taken.id)).body_md === "ailleurs");
      check("keep both: once, and nothing left on the device", (await all()).filter((entry) => entry.body_md === "début ici encore").length === 1 && await until(async () => await left(page) === 0), await left(page));

      const other = await add("take the other");
      await show(page, other.id);
      await type(page, " ici");
      await elsewhere(other.id, { body_md: "ailleurs" });
      await until(() => asks(page));
      await page.js(`document.querySelector("#noteConflict [data-take-other]").click()`);
      await until(() => page.js(`!!document.querySelector("dialog.confirm-dialog[open] button[value=ok]")`));
      check("take the other: it asks first", await typed(page) === "début ici" && await left(page) === 1);
      await page.js(`document.querySelector("dialog.confirm-dialog[open] button[value=ok]").click()`);
      check("take the other: shown, nothing left", await until(async () => await typed(page) === "ailleurs" && await left(page) === 0 && !await asks(page)), [await typed(page), await left(page)]);

      const tagged = await add("tags elsewhere");
      await show(page, tagged.id);
      await type(page, " ici");
      await elsewhere(tagged.id, { tags: ["vu"], pinned: true });
      check("only tags changed elsewhere: both are kept, no question", await has(tagged.id, "début ici") && (await note(tagged.id)).tags === '["vu"]' && !await asks(page), await note(tagged.id));

      const gone = await add("deleted elsewhere");
      await show(page, gone.id);
      await type(page, " ici");
      await api(`/api/notes/${gone.id}`, "DELETE");
      check("deleted elsewhere: the text becomes a new note", await until(async () => (await all()).filter((entry) => entry.title === "deleted elsewhere" && entry.body_md === "début ici").length === 1));

      // Two tabs, each in its own window. An idle one follows; two that type at once keep both texts.
      const shared = await add("two tabs");
      await show(page, shared.id);
      const second = await open(BASE, page);
      await until(() => second.js(`!!window.HelvyxUI && !!document.querySelector("[data-view]")`));
      await show(second, shared.id);
      await type(page, " A");
      check("two tabs: the idle one shows the newest text", await has(shared.id, "début A") && await until(async () => await typed(second) === "début A"), await typed(second));
      await type(second, " B");
      check("two tabs: it types on after it, no question", await has(shared.id, "début A B") && !await asks(second), (await note(shared.id)).body_md);
      await until(async () => await typed(page) === "début A B");
      await Promise.all([type(page, " un"), type(second, " deux")]);
      const asked = await until(async () => await asks(page) || await asks(second), 5000);
      const texts = [(await note(shared.id)).body_md, await typed(page), await typed(second)];
      check("two tabs typing at once: both texts exist, one is asked", asked && texts.includes("début A B un") && texts.includes("début A B deux"), texts);
      // Answer, then close both: a question left open, or a tab still at work, disturbs the parts that follow.
      const asking = await asks(page) ? page : second;
      await asking.js(`document.querySelector("#noteConflict [data-keep-both]")?.click()`);
      check("two tabs: once answered, nothing is left on the device", await until(async () => await left(asking) === 0 && !await asks(asking)), await left(asking));
      await second.close();
      await page.close();
    }
  }

  // Answers that arrive late. hold() keeps the answers of one kind of request back; the server has already done the work.
  if ((!only || ["list", "abandoned", "create"].includes(only)) && (await add("probe late")).version !== undefined) {
    page = await open("about:blank");
    // The page looks for abandoned drafts every 20 s: every second here.
    await page.send("Page.enable");
    await page.send("Page.addScriptToEvaluateOnNewDocument", { source: "const every = window.setInterval; window.setInterval = (run, ms, ...rest) => every(run, ms === 20000 ? 1000 : ms, ...rest);" });
    await page.send("Page.navigate", { url: BASE });
    await until(() => page.js(`!!window.HelvyxUI && !!document.querySelector("[data-view]")`));
    await page.js(`(() => {
      const real = window.fetch;
      window.held = {};
      window.fetch = async (url, options = {}) => {
        const answer = await real(url, options);
        const path = String(url).split("?")[0];
        const kind = path === "/api/notes" ? (options.method === "POST" ? "create" : "list") : path.startsWith("/api/notes/") && options.method === "PATCH" ? "save" : "";
        if (window.held[kind]) await new Promise((done) => setTimeout(done, window.held[kind]));
        return answer;
      };
    })()`);
    const hold = (kinds) => page.js(`window.held = ${JSON.stringify(kinds)}`);

    // A list asked before a save and answered after it.
    if (!only || only === "list") for (const wait of [300, 900, 2500]) {
      const { id } = await add(`late list ${wait}`);
      await show(page, id);
      await hold({ list: wait });
      let expected = "début";
      const lost = [];
      for (let word = 1; word <= 8; word += 1) {
        await type(page, ` mot${word}`);
        expected += ` mot${word}`;
        for (let look = 0; look < 6; look += 1) { await sleep(170); const seen = await typed(page); if (seen !== expected) lost.push(seen); }
      }
      await sleep(wait + 600);
      check(`list ${wait} ms late: no typed word leaves the screen`, !lost.length && await typed(page) === expected, lost[0] ?? await typed(page));
      check(`list ${wait} ms late: the server has every word, no question`, await has(id, expected) && !await asks(page), (await note(id)).body_md);
      await hold({});
      await elsewhere(id, { body_md: "ailleurs" });
      check(`list ${wait} ms late: a real change elsewhere is still shown`, await until(async () => await typed(page) === "ailleurs", 4000), await typed(page));
    }

    // The draft of a page that died, its note open here.
    if (!only || only === "abandoned") {
      const taken = await add("abandoned draft");
      const base = await note(taken.id);
      await show(page, taken.id);
      await page.js(`localStorage.setItem("helvyx-note-draft:gone:${taken.id}", JSON.stringify(${JSON.stringify({ id: taken.id, patch: { body_md: "TEXTE ABANDONNE" }, base: { version: base.version, title: base.title, body_md: base.body_md }, sent: [], at: 0 })}))`);
      await elsewhere(taken.id, { body_md: "ailleurs" });
      await sleep(2500);
      // #108: the open note says that another text waits, and shows it on demand.
      const waits = () => page.js(`document.getElementById("noteWaiting")?.innerText ?? ""`);
      check("abandoned draft, note open: one line says that a text waits", /Un autre texte non enregistré/.test(await waits()) && !(await waits()).includes("TEXTE ABANDONNE"), await waits());
      await page.js(`document.querySelector("#noteWaiting summary")?.click()`);
      check("abandoned draft, note open: the button shows it, the editor keeps its own", (await waits()).includes("TEXTE ABANDONNE") && await typed(page) === "ailleurs", [await waits(), await typed(page)]);
      if (process.env.SHOTS) {
        await page.send("Emulation.setDeviceMetricsOverride", { width: 390, height: 844, deviceScaleFactor: 1, mobile: true });
        for (const theme of ["noir", "blanc"]) {
          await page.js(`document.documentElement.dataset.theme = "${theme}"`);
          writeFileSync(join(process.env.SHOTS, `draft-${theme}.png`), Buffer.from((await page.send("Page.captureScreenshot", { format: "png" })).data, "base64"));
        }
        check("390 px: nothing wider than the screen", await page.js("document.documentElement.scrollWidth <= 390"));
        await page.send("Emulation.clearDeviceMetricsOverride");
      }
      await type(page, " puis ici");
      await sleep(1500);
      const kept = async () => await page.js(`Object.keys(localStorage).some((key) => key.startsWith("helvyx-note-draft") && JSON.parse(localStorage.getItem(key)).patch.body_md === "TEXTE ABANDONNE")`) || (await all()).some((entry) => entry.body_md.includes("TEXTE ABANDONNE"));
      check("abandoned draft, note open: typing does not erase it", await kept(), await page.js("JSON.stringify(localStorage)"));
      check("abandoned draft, note open: what is typed is saved", (await all()).some((entry) => entry.body_md === "ailleurs puis ici"), (await note(taken.id)).body_md);
      await page.js(`document.getElementById("noteBack").click()`);
      await sleep(2500);
      await show(page, taken.id);
      check("abandoned draft, note closed then opened: shown, the page asks", await until(() => asks(page), 4000) && await typed(page) === "TEXTE ABANDONNE", await typed(page));
      await page.js(`document.querySelector("#noteConflict [data-keep-both]").click()`);
      check("abandoned draft: kept in a new note", await until(async () => (await all()).some((entry) => entry.body_md === "TEXTE ABANDONNE")) && (await note(taken.id)).body_md === "ailleurs puis ici", (await note(taken.id)).body_md);
    }

    // A gone page's draft taken after the list was read: the note reopened from that list must show it.
    if (!only || only === "abandoned") {
      const taken = await add("reopened", "début", { tags: ["avant"] });
      const base = await note(taken.id);
      await show(page, taken.id);
      await page.js(`localStorage.setItem("helvyx-note-draft:gone:${taken.id}", JSON.stringify(${JSON.stringify({ id: taken.id, patch: { title: "TITRE GARDE", body_md: "TEXTE GARDE", tags: ["garde"], category: "Cours" }, base: { version: base.version, title: base.title, body_md: base.body_md }, sent: [], at: 0 })}))`);
      await elsewhere(taken.id, { body_md: "ailleurs" });
      await sleep(1500);
      await page.js(`document.getElementById("noteBack").click()`);
      await sleep(3000); // the page takes the draft, and no list is read after that
      await page.js(`document.querySelector('.note-row[data-id="${taken.id}"][data-type="note"]').click()`);
      await until(() => page.js(`document.querySelector(".note-editor")?.dataset.id === "${taken.id}"`));
      const shown = () => page.js(`["noteTitle", "noteBody", "noteTags", "noteCategory"].map((id) => document.getElementById(id).value).join(" | ")`);
      check("reopened before any list: the taken draft is shown, every field", await shown() === "TITRE GARDE | TEXTE GARDE | garde | Cours", await shown());
      await page.js(`document.getElementById("noteTabWrite").click()`);
      await type(page, " puis");
      await type(page, " !", "noteTitle");
      await sleep(1500);
      const held = () => page.js(`Object.keys(localStorage).filter((key) => key.startsWith("helvyx-note-draft")).map((key) => JSON.parse(localStorage.getItem(key))).filter((draft) => draft.id === ${taken.id}).map((draft) => [draft.patch.title, draft.patch.body_md, String(draft.patch.tags), draft.patch.category].join(" | ")).join(" / ")`);
      check("reopened before any list: a key press adds to the kept text", await held() === "TITRE GARDE ! | TEXTE GARDE puis | garde | Cours", await held());
      if (await asks(page)) await page.js(`document.querySelector("#noteConflict [data-keep-both]").click()`);
      await sleep(1500);
    }

    // Typing goes on while the new note is being created, then while the list is read again.
    if (!only || only === "create") for (const how of ["keep both", "deleted elsewhere"]) {
      const old = await add(`typing on, ${how}`);
      await show(page, old.id);
      await hold({ create: 2000, list: 2000 });
      await type(page, " ici");
      if (how === "keep both") {
        await elsewhere(old.id, { body_md: "ailleurs" });
        await until(() => asks(page));
        await page.js(`document.querySelector("#noteConflict [data-keep-both]").click()`);
      } else {
        await api(`/api/notes/${old.id}`, "DELETE");
        await until(async () => (await all()).some((entry) => entry.title === old.title));
      }
      let expected = "début ici";
      for (let word = 1; word <= 8; word += 1) { await sleep(600); await type(page, ` w${word}`); expected += ` w${word}`; }
      const mine = async () => (await all()).filter((entry) => entry.body_md.startsWith("début ici"));
      check(`${how}: words typed while it waits are kept, in one note`, await until(async () => (await mine()).some((entry) => entry.body_md === expected && entry.title.startsWith(old.title))) && (await mine()).filter((entry) => entry.title.startsWith(old.title)).length === 1, await mine());
      await hold({});
      check(`${how}: they are on screen, nothing left on the device`, await until(async () => await typed(page) === expected && await left(page) === 0 && !await asks(page)), [await typed(page), await left(page)]);
      if (how === "keep both") check("keep both: the other version is untouched", (await note(old.id)).body_md === "ailleurs", (await note(old.id)).body_md);
      for (const entry of await mine()) await api(`/api/notes/${entry.id}`, "DELETE");
    }
  }
} catch (failure) {
  console.log(failure);
  failed.push("crashed");
}
console.log(failed.length ? `${failed.length} failed` : "all good");
stop(failed.length ? 1 : 0);
