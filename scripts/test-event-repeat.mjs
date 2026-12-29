#!/usr/bin/env node
// A repeat that Helvyx reads in part: the Agenda, Aujourd’hui, the window and the source say that dates may be missing.
//
//   scripts/test-db.sh start && cargo build -p helvyx-cli && node scripts/test-event-repeat.mjs
//
// Throwaway server, database and browser profile. Needs `chromium` (or CHROMIUM=/path); HELVYX_BIN picks another binary.
import { execFileSync, spawn } from "node:child_process";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { createServer } from "node:net";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";

const BIN = process.env.HELVYX_BIN || resolve(import.meta.dirname, "../target/debug/helvyx");
const sleep = (ms) => new Promise((done) => setTimeout(done, ms));
const freePort = () => new Promise((done) => { const probe = createServer().listen(0, "127.0.0.1", () => { const { port } = probe.address(); probe.close(() => done(port)); }); });
const until = async (test, ms = 8000) => { for (const end = Date.now() + ms; Date.now() < end; await sleep(100)) { const value = await test(); if (value) return value; } return null; };
const tmp = mkdtempSync(join(tmpdir(), "helvyx-repeat-"));
const [port, cdp] = [await freePort(), await freePort()];
const BASE = `http://127.0.0.1:${port}`;
const DB = `helvyx_repeat_${process.pid}`;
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

const TEXTS = {
  fr: {
    card: "Répétition lue en partie : des dates peuvent manquer.",
    note: "Helvyx ne lit pas toute la répétition de cet événement. Des dates peuvent manquer. Vérifie-les dans l’agenda d’origine.",
    source: (count) => `Répétition lue en partie pour ${count} : des dates peuvent manquer. Vérifie-les dans l’agenda d’origine.`,
    counts: ["1 événement", "2 événements"], day: "1 répétition lue en partie",
  },
  en: {
    card: "Repeat read in part: some dates may be missing.",
    note: "Helvyx does not read the whole repeat of this event. Some dates may be missing. Check them in the original calendar.",
    source: (count) => `Repeat read in part for ${count}: some dates may be missing. Check them in the original calendar.`,
    counts: ["1 event", "2 events"], day: "1 repeat read in part",
  },
};

try {
  psql(`CREATE DATABASE ${DB}`);
  const env = { ...process.env, HELVYX_CONFIG: join(tmp, "config.toml"), HELVYX_DATA_DIR: join(tmp, "data"),
    HELVYX_LANG: "fr", HELVYX_DATABASE_URL: `postgres://postgres:test@127.0.0.1:55432/${DB}` };
  writeFileSync(env.HELVYX_CONFIG, `[server]\nbind = "127.0.0.1"\nport = ${port}\n`);
  execFileSync(BIN, ["user", "add", "ux", "--password-stdin"], { env, input: "ux-check-password\n", stdio: ["pipe", "ignore", "inherit"] });
  server = spawn(BIN, ["serve", "--port", String(port)], { env, stdio: "ignore" });
  if (!await until(() => fetch(`${BASE}/healthz`).then((r) => r.ok, () => false), 20000)) throw new Error("server did not start");
  const today = (hour) => new Date(new Date().setHours(hour, 0, 0, 0)).toISOString();
  // The sources are off: nothing is read from the network. 972 and 973 have extra dates that are not read (RDATE with a period), which only the faked answer marks: 972 has no rule, so it is not « répété »; the rule of 973 is read.
  psql(`\\c ${DB}
    INSERT INTO sources (id, kind, name, config, enabled) VALUES (70, 'ics', 'Horaire', '{"n":70}', false), (71, 'ics', 'Sport', '{"n":71}', false), (72, 'ics', 'Famille', '{"n":72}', false);
    INSERT INTO items (id, source_id, kind, external_id, title) VALUES (970, 70, 'event', 'k70', 'Cours du matin'), (971, 71, 'event', 'k71', 'Natation'), (972, 72, 'event', 'k72', 'Repas'), (973, 72, 'event', 'k73', 'Chorale');
    INSERT INTO events (id, uid, item_id, title, start_at, end_at, all_day, rrule) VALUES
      (970, 'k70', 970, 'Cours du matin', '2030-01-07T08:00:00Z', '2030-01-07T09:00:00Z', false, 'FREQ=DAILY;BYHOUR=9,14'),
      (971, 'k71', 971, 'Natation', '2030-01-08T08:00:00Z', '2030-01-08T09:00:00Z', false, 'FREQ=WEEKLY'),
      (972, 'k72', 972, 'Repas', '2030-01-09T10:00:00Z', '2030-01-09T11:00:00Z', false, NULL),
      (973, 'k73', 973, 'Chorale', '2030-01-10T17:00:00Z', '2030-01-10T18:00:00Z', false, 'FREQ=WEEKLY'),
      (980, 'k80', NULL, 'Garde', '${today(12)}', '${today(13)}', false, 'FREQ=DAILY;BYHOUR=9,14'),
      (981, 'k81', NULL, 'Courses', '${today(14)}', '${today(15)}', false, NULL);`);
  chrome = spawn(process.env.CHROMIUM || "chromium", ["--headless=new", `--remote-debugging-port=${cdp}`, "--no-first-run", "--disable-gpu", "--window-size=1280,900", `--user-data-dir=${join(tmp, "chrome")}`, "about:blank"], { stdio: "ignore", detached: true });
  if (!await until(() => fetch(`http://127.0.0.1:${cdp}/json/version`).then(() => true, () => false), 20000)) throw new Error("chromium did not start");

  const target = await (await fetch(`http://127.0.0.1:${cdp}/json/new?${encodeURIComponent(BASE)}`, { method: "PUT" })).json();
  const socket = new WebSocket(target.webSocketDebuggerUrl);
  await new Promise((done) => { socket.onopen = done; });
  const waiting = new Map();
  let last = 0;
  socket.onmessage = (message) => { const data = JSON.parse(message.data); waiting.get(data.id)?.(data.result); waiting.delete(data.id); };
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

  await send("Page.enable");
  // Fixed answers for the two fields under test, whatever the server computes today.
  await send("Page.addScriptToEvaluateOnNewDocument", { source: `
    const real = window.fetch;
    const supported = { 970: false, 971: true, 972: false, 973: false, 980: false, 981: true };
    const mark = (event) => ({ ...event, rrule_supported: supported[event.id] ?? event.rrule_supported });
    window.fetch = async (url, options) => {
      const response = await real(url, options);
      const { pathname } = new URL(url, location.href);
      if (!response.ok || !/^\\/api\\/(events(\\/\\d+)?|sources)$/.test(pathname)) return response;
      const body = await response.json();
      if (pathname === "/api/sources") return Response.json(body.map((source) => ({ ...source, unsupported_repeats: { 70: 2, 71: 0, 72: 1 }[source.id] })));
      return Response.json(Array.isArray(body) ? body.map(mark) : mark(body));
    };` });
  if (!await until(() => js(`location.origin === "${BASE}" && document.readyState === "complete"`).catch(() => false))) throw new Error("the page did not open");
  await js(`localStorage.setItem("helvyx-lang", "fr"); fetch("/api/login", { method: "POST", headers: { "Content-Type": "application/json" }, body: ${JSON.stringify(JSON.stringify({ username: "ux", password: "ux-check-password" }))} }).then((r) => r.status)`);

  // The text, when it is drawn and inside the screen.
  const shown = (selector) => js(`(() => { const node = document.querySelector(${JSON.stringify(selector)}); if (!node) return null; const box = node.getBoundingClientRect(); return box.width && box.left >= 0 && box.right <= innerWidth ? node.textContent.trim() : "not on the screen"; })()`);
  for (const [width, height] of [[1280, 900], [390, 844]]) {
    await send("Emulation.setDeviceMetricsOverride", { width, height, deviceScaleFactor: 1, mobile: width < 768 });
    for (const [lang, says] of Object.entries(TEXTS)) {
      for (const mode of ["week", "list"]) {
        await js(`localStorage.setItem("helvyx-lang", "${lang}"); localStorage.setItem("helvyx-agenda-mode", "${mode}")`);
        await send("Page.navigate", { url: `${BASE}/?view=calendar` });
        if (!await until(() => js(`!!window.HelvyxUI?.openAgendaDay && !!document.querySelector("#pageView .agenda")`))) throw new Error("the Agenda did not open");
        await js(`HelvyxUI.openAgendaDay("2030-01-07").then(() => HelvyxUI.setAgendaMode("${mode}"))`);
        await until(() => js(`!!document.querySelector('.agenda-${mode} [data-event-id="972"]')`));
        const line = (id) => shown(`.agenda-${mode} [data-event-id="${id}"] .repeat-partial`);
        check(`${width} px, ${lang}, ${mode}: the card of a rule that is not read says it`, await line(970) === says.card, await line(970));
        check(`${width} px, ${lang}, ${mode}: extra dates (RDATE) without a rule say it too`, await line(972) === says.card && await js(`fetch("/api/events/972").then((r) => r.json()).then((event) => event.recurring === false && event.rrule_supported === false)`), await line(972));
        check(`${width} px, ${lang}, ${mode}: extra dates beside a rule that is read say it too`, await line(973) === says.card, await line(973));
        check(`${width} px, ${lang}, ${mode}: a repeat that is read says nothing`, await js(`!!document.querySelector('[data-event-id="971"]')`) && await line(971) === null, await line(971));
      }
      // Mois and the hours of Jour: a sign in the block, the words in its label and its tooltip.
      const block = (id) => js(`(() => { const node = document.querySelector('#pageView button[onclick="HelvyxUI.openEventDialog(${id})"]'); const sign = node?.querySelector(".repeat-partial.is-sign svg"); return node && { sign: !!sign?.getClientRects().length, inside: !sign || sign.getBoundingClientRect().right <= node.getBoundingClientRect().right, label: node.getAttribute("aria-label"), title: node.title }; })()`);
      const openDay = async (day) => { await js(`HelvyxUI.openAgendaDay("${day}").then(() => true)`); await until(() => js(`document.querySelector("#pageView [data-hours]")?.dataset.hours === "${day}"`)); };
      const says_it = (seen) => seen?.sign && seen.inside && seen.label.endsWith(`. ${says.card}`) && seen.title.endsWith(`. ${says.card}`);
      const quiet = (seen) => seen && !seen.sign && !`${seen.label}${seen.title}`.includes(says.card);
      for (const [id, day] of [[970, "2030-01-07"], [971, "2030-01-08"], [972, "2030-01-09"], [973, "2030-01-10"], [973, "2030-01-17"]]) {
        await openDay(day);
        const seen = await block(id);
        check(`${width} px, ${lang}, day: event ${id} on ${day} ${id === 971 ? "says nothing" : "has the sign, the label and the tooltip"}`, (id === 971 ? quiet : says_it)(seen), seen);
      }
      await js(`HelvyxUI.backToMonth().then(() => true)`);
      await until(() => js(`!!document.querySelector('#pageView [data-day="2030-01-07"]')`));
      // A phone has no blocks in Mois.
      for (const id of width < 768 ? [] : [970, 971, 972, 973]) {
        const seen = await block(id);
        check(`${width} px, ${lang}, month: event ${id} ${id === 971 ? "says nothing" : "has the sign, the label and the tooltip"}`, (id === 971 ? quiet : says_it)(seen), seen);
      }
      // A phone shows dots only: the label of the day says it.
      const dayLabel = (day) => js(`document.querySelector('#pageView [data-day="${day}"]').getAttribute("aria-label")`);
      check(`${width} px, ${lang}, month: the label of the day counts it`, (await dayLabel("2030-01-07")).endsWith(says.day) && !(await dayLabel("2030-01-08")).includes(says.day), [await dayLabel("2030-01-07"), await dayLabel("2030-01-08")]);
      for (const [id, expected] of [[970, says.note], [971, null], [972, says.note], [973, says.note]]) {
        await js(`HelvyxUI.openEventDialog(${id}); true`);
        await until(() => js(`!!document.querySelector("#eventDialog[open]")`));
        check(`${width} px, ${lang}: the window of event ${id} ${expected ? "says it in full" : "says nothing"}`, await shown("#eventDialog .repeat-partial") === expected, await shown("#eventDialog .repeat-partial"));
        if (expected) check(`${width} px, ${lang}: the window of event ${id} opens on that text, in view`, await js(`(() => { const note = document.querySelector("#eventDialog .repeat-partial"); const box = note.getBoundingClientRect(); return document.activeElement === note && box.top >= document.querySelector("#eventDialog .sheet-head").getBoundingClientRect().bottom && box.bottom <= document.querySelector("#eventDialog .sheet-foot").getBoundingClientRect().top; })()`));
        await js(`document.getElementById("eventDialog").close()`);
        await until(() => js(`!document.getElementById("eventDialog")`));
      }
      await js(`HelvyxUI.navigate("today")`);
      await until(() => js(`!!document.querySelector('#pageView button[onclick="HelvyxUI.openEventDialog(980)"]')`));
      const row = (id) => shown(`#pageView button[onclick="HelvyxUI.openEventDialog(${id})"] .repeat-partial`);
      check(`${width} px, ${lang}, today: the row of a rule that is not read says it`, await row(980) === says.card, await row(980));
      check(`${width} px, ${lang}, today: another event says nothing`, await js(`!!document.querySelector('#pageView button[onclick="HelvyxUI.openEventDialog(981)"]')`) && await row(981) === null, await row(981));
      // The navigation can end before the page is drawn, when a refresh in the background overtakes it.
      await js(`HelvyxUI.navigate("settings")`);
      await until(() => js(`!!document.querySelector(".settings-layout")`));
      await js(`HelvyxUI.showSettingsSection("sync")`);
      await until(() => js(`!!document.querySelector('[data-source-id="70"]')`));
      const warning = (id) => shown(`[data-source-id="${id}"] .settings-error.is-warn`);
      check(`${width} px, ${lang}: the source counts two such events`, await until(async () => await warning(70) === says.source(says.counts[1])), await warning(70));
      check(`${width} px, ${lang}: the source counts one such event`, await until(async () => await warning(72) === says.source(says.counts[0])), await warning(72));
      check(`${width} px, ${lang}: a source with none says nothing`, await warning(71) === null, await warning(71));
    }
  }
} catch (error) {
  console.log(`FAIL ${error.stack}`);
  failed.push("error");
}
console.log(failed.length ? `${failed.length} failed` : "test-event-repeat: ok");
stop(failed.length ? 1 : 0);
