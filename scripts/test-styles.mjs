#!/usr/bin/env node
// The styles of DESIGN.md, section 2: each one in Black and in White, on every page of the app.
// First paint, the menu by mouse and keyboard, the blur behind a panel, contrast, no sideways scroll, no script error,
// and room: a stretched label, the undo bar and the clock cover nothing.
//
//   scripts/test-db.sh start && bash scripts/css.sh && cargo build -p helvyx-cli && node scripts/test-styles.mjs
//
// Throwaway server, database and browser profiles, one browser per variation. Needs `chromium` (or CHROMIUM=/path);
// HELVYX_BIN picks another binary. A part alone: PARTS=paint,menu,pages,room LOOKS=retro-noir,acid-blanc WIDTHS=390,1440 PAGES=today,tasks.
// SHOTS=/some/folder also writes one picture per page. All data is invented. Exit code 1 when a check fails.
import { execFileSync, spawn } from "node:child_process";
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { createServer } from "node:net";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";

const BIN = process.env.HELVYX_BIN || resolve(import.meta.dirname, "../target/debug/helvyx");
const pick = (name, all) => (process.env[name] ? all.filter((entry) => process.env[name].split(",").includes(String(entry))) : all);
const LOOKS = pick("LOOKS", ["retro-noir", "retro-blanc", "acid-noir", "acid-blanc"]);
const WIDTHS = pick("WIDTHS", [320, 390, 768, 1280, 1440, 2560]);
const PARTS = pick("PARTS", ["paint", "menu", "pages", "room"]);
const VIEWS = ["today", "calendar", "month", "day", "list", "tasks", "board", "inbox", "notes", "documents", "stats", "trash", "settings", "appearance"];
const EXTRA = ["new", "event", "search", "more", "undo", "look", "login", "offline", "setup"];
const PAGES = pick("PAGES", [...VIEWS, ...EXTRA]);
const SHOTS = process.env.SHOTS;
const HEIGHTS = { 320: 640, 390: 844, 768: 1024, 1280: 800, 1440: 900, 2560: 1440 };
const sleep = (ms) => new Promise((done) => setTimeout(done, ms));
const freePort = () => new Promise((done) => { const probe = createServer().listen(0, "127.0.0.1", () => { const { port } = probe.address(); probe.close(() => done(port)); }); });
const until = async (test, ms = 8000) => { for (const end = Date.now() + ms; Date.now() < end; await sleep(40)) { const value = await test().catch(() => null); if (value) return value; } return null; };

const tmp = mkdtempSync(join(tmpdir(), "helvyx-styles-"));
const DB = `helvyx_styles_${process.pid}`, PG = process.env.HELVYX_TEST_DATABASE_SERVER;
const psql = (db, input) => (PG ? execFileSync("psql", ["-X", "-q", "-v", "ON_ERROR_STOP=1", `${PG}/${db}`], { input })
  : execFileSync("docker", ["exec", "-i", "helvyx-pg-test", "psql", "-X", "-q", "-v", "ON_ERROR_STOP=1", "-U", "postgres", "-d", db], { input }));
const children = [], databases = [];
const start = (command, args, options = {}) => { const child = spawn(command, args, { stdio: "ignore", detached: true, ...options }); children.push(child); return child; };
const stop = () => {
  for (const child of children) try { process.kill(-child.pid, "SIGTERM"); } catch { /* already gone */ }
  rmSync(tmp, { recursive: true, force: true, maxRetries: 10, retryDelay: 100 });
  for (const name of databases) try { psql("postgres", `DROP DATABASE IF EXISTS ${name} WITH (FORCE)`); } catch { /* container stopped */ }
};
for (const signal of ["SIGINT", "SIGTERM"]) process.on(signal, () => { stop(); process.exit(1); });

async function serve(name, sample) {
  databases.push(name);
  psql("postgres", `CREATE DATABASE ${name}`);
  const port = await freePort(), home = join(tmp, name);
  mkdirSync(join(home, "notes"), { recursive: true });
  const env = { ...process.env, HELVYX_CONFIG: join(home, "config.toml"), HELVYX_DATA_DIR: join(home, "data"), HELVYX_DATABASE_URL: `${PG || "postgres://postgres:test@127.0.0.1:55432"}/${name}` };
  writeFileSync(env.HELVYX_CONFIG, `[server]\nbind = "127.0.0.1"\nport = ${port}\n`);
  if (sample) {
    writeFileSync(join(home, "notes", "virtual-memory.md"), "---\ntags: [reading]\n---\n# Virtual memory\n\nA page table maps **virtual** pages to frames.\n\n## Steps\n\n- [ ] Read chapter 4\n- [x] Copy the diagram\n\n| Level | Entries |\n|---|---|\n| 1 | 512 |\n\n```rust\nlet page = address >> 12;\n```\n");
    const cli = (args, input) => execFileSync(BIN, args, { env, input, stdio: ["pipe", "pipe", "pipe"] });
    cli(["user", "add", "styles", "--password-stdin"], "styles-check-password\n");
    cli(["source", "add-local", "Course notes", join(home, "notes")]);
    cli(["sync"]);
    const day = (days, hour) => `date_trunc('day', now()) + interval '${days} days ${hour} hours'`;
    psql(name, `INSERT INTO sources (id, kind, name, config, enabled) VALUES (50, 'ics', 'Coursework', '{"n":1}', false), (51, 'ics', 'Work placement', '{"n":2}', false), (52, 'ics', 'Climbing club', '{"n":3}', false);
      INSERT INTO items (id, source_id, external_id, kind, title, author, summary) VALUES (500, 50, 'm1', 'mail', 'Lab report: new date', 'A teacher', 'The report is due on Friday.'), (501, 51, 'm2', 'mail', 'Placement timesheet', 'The office', 'Please send it.');
      INSERT INTO tasks (title, due_at, origin, category, priority) VALUES ('Send the placement timesheet', now() - interval '2 days', 'manual', 'Work placement', 3), ('Hand in the networks lab report', now() - interval '1 day', 'manual', 'Coursework', 2),
        ('Book the study room for Saturday', now() + interval '1 hour', 'manual', 'Coursework', 1), ('Read chapter 4 on virtual memory', now() + interval '1 day', 'manual', 'Coursework', 2), ('Weekly backup check', now() + interval '3 days', 'manual', 'Personal', 1), ('Sort the photos', NULL, 'manual', 'Personal', 0);
      INSERT INTO tasks (title, due_at, origin, status, done_at) VALUES ('Print the dentist form', now() - interval '1 hour', 'manual', 'done', now()), ('Return the borrowed harness', now() - interval '5 days', 'manual', 'late', NULL);
      CREATE TEMP TABLE sample (uid, title, start_at, end_at, location, source_id) AS VALUES ('a', 'Networks', ${day(0, 9)}, ${day(0, 10.5)}, 'Room B204', 50), ('b', 'Statistics', ${day(0, 13)}, ${day(0, 15)}, 'Room A112', 50), ('c', 'Placement review', ${day(0, 14)}, ${day(0, 16)}, 'Video call', 51), ('d', 'Technical English', ${day(1, 10)}, ${day(1, 12)}, 'Room C021', 50), ('e', 'Evening session', ${day(1, 18)}, ${day(1, 20)}, 'Boulder hall', 52), ('f', 'Outdoor practice', ${day(2, 14)}, ${day(2, 17)}, 'Quarry wall', 52), ('h', 'Team stand-up', ${day(-1, 9)}, ${day(-1, 10)}, 'Video call', 51);
      INSERT INTO items (id, source_id, external_id, kind, title, status) SELECT 600 + row_number() OVER (), source_id, uid, 'event', title, 'read' FROM sample;
      INSERT INTO events (item_id, uid, title, start_at, end_at, location) SELECT items.id, uid, sample.title, sample.start_at, sample.end_at, sample.location FROM sample JOIN items ON external_id = uid AND kind = 'event';
      INSERT INTO events (uid, title, start_at, end_at, location, manual) VALUES ('g', 'Dentist', ${day(0, 17)}, ${day(0, 18)}, 'Health centre', true);`);
  }
  start(BIN, ["serve", "--port", String(port)], { env });
  const base = `http://127.0.0.1:${port}`;
  if (!await until(() => fetch(`${base}/healthz`).then((r) => r.ok))) throw new Error("the server does not answer");
  return base;
}

// What the stretched label lies over: every other control and line of text it crosses. A dialog hides the page behind it.
const crossed = `(() => {
  const pill = document.querySelector(".stretch-pill.is-open"), button = document.querySelector("[data-tried]");
  if (!button) return null;
  const top = document.querySelector("dialog[open]") || document.body;
  const other = (el) => el && !pill?.contains(el) && !button.contains(el) && el.checkVisibility({ checkOpacity: true, checkVisibilityCSS: true }) && !el.closest(".visually-hidden, .skip-link");
  const under = (box) => { const found = [];
  const hit = (r) => r.width > 1 && r.height > 1 && r.left < box.right - 1 && r.right > box.left + 1 && r.top < box.bottom - 1 && r.bottom > box.top + 1;
  for (const el of top.querySelectorAll("button, a[href], input, select, textarea, summary")) if (other(el) && hit(el.getBoundingClientRect())) found.push(el.getAttribute("aria-label") || el.textContent.trim() || el.id);
  const walk = document.createTreeWalker(top, NodeFilter.SHOW_TEXT), range = document.createRange();
  for (let node; node = walk.nextNode();) if (node.data.trim() && other(node.parentElement)) { range.selectNodeContents(node); if ([...range.getClientRects()].some(hit)) found.push(node.data.trim()); }
  if (box.left < 0 || box.right > innerWidth) found.push("the edge of the window");
  return [...new Set(found)].map((name) => name.slice(0, 40)); };
  if (pill) return under(pill.getBoundingClientRect());
  if (innerWidth >= 1024 || !button.title || button.title !== button.getAttribute("aria-label")) return ["no label"];
  // Below 1024 px a tooltip stands for the label, but only when the label has no room: the same pill, tried on both sides.
  const probe = Object.assign(document.createElement("span"), { className: "stretch-pill", textContent: button.title });
  probe.style.cssText = "display: inline-flex; visibility: hidden"; top.append(probe);
  const wide = probe.offsetWidth, r = button.getBoundingClientRect(), high = Math.max(36, r.height), y = r.top + (r.height - high) / 2;
  probe.remove();
  return [["left", r.left - 8 - wide], ["right", r.right + 8]].filter(([, x]) => x >= 8 && x + wide <= innerWidth - 8 && !under({ left: x, right: x + wide, top: y, bottom: y + high }).length).map(([side]) => "nothing: a tooltip, with free room at the " + side);
})()`;

async function browser(name) {
  const port = await freePort();
  start(process.env.CHROMIUM || "chromium", ["--headless=new", `--remote-debugging-port=${port}`, "--no-first-run", "--hide-scrollbars", "--disable-gpu", "--force-color-profile=srgb", `--user-data-dir=${join(tmp, name)}`, "about:blank"]);
  const target = await until(() => fetch(`http://127.0.0.1:${port}/json`).then((r) => r.json()).then((list) => list.find((entry) => entry.type === "page")), 15000);
  const socket = new WebSocket(target.webSocketDebuggerUrl);
  await new Promise((done) => { socket.onopen = done; });
  const waiting = new Map(), errors = [];
  let count = 0;
  socket.onmessage = ({ data }) => {
    const message = JSON.parse(data);
    if (message.id) { const { done, fail } = waiting.get(message.id); waiting.delete(message.id); message.error ? fail(new Error(message.error.message)) : done(message.result); }
    else if (message.method === "Runtime.exceptionThrown") errors.push(message.params.exceptionDetails.exception?.description || message.params.exceptionDetails.text);
    else if (message.method === "Log.entryAdded" && message.params.entry.level === "error" && !/40[14]|ERR_INTERNET_DISCONNECTED|ERR_FAILED/.test(message.params.entry.text)) errors.push(message.params.entry.text);
  };
  const send = (method, params = {}) => new Promise((done, fail) => { const id = ++count; waiting.set(id, { done, fail }); socket.send(JSON.stringify({ id, method, params })); });
  const js = async (expression) => { const { result, exceptionDetails } = await send("Runtime.evaluate", { expression, awaitPromise: true, returnByValue: true }); if (exceptionDetails) throw new Error(exceptionDetails.exception?.description || expression); return result.value; };
  const key = async (name, code = 0, text) => { for (const type of ["keyDown", "keyUp"]) await send("Input.dispatchKeyEvent", { type, key: name, code: name, windowsVirtualKeyCode: code, ...(text && type === "keyDown" ? { text } : {}) }); };
  const click = async (selector) => { const [x, y] = await js(`(() => { const r = document.querySelector(${JSON.stringify(selector)}).getBoundingClientRect(); return [r.x + r.width / 2, r.y + r.height / 2]; })()`); for (const type of ["mousePressed", "mouseReleased"]) await send("Input.dispatchMouseEvent", { type, x, y, button: "left", clickCount: 1 }); };
  const size = (width, height = HEIGHTS[width]) => send("Emulation.setDeviceMetricsOverride", { width, height, deviceScaleFactor: 1, mobile: false });
  for (const domain of ["Page", "Runtime", "Log", "Network"]) await send(`${domain}.enable`);
  await send("Network.setBypassServiceWorker", { bypass: true });
  // What the page was when its body began: the style must be there already.
  await send("Page.addScriptToEvaluateOnNewDocument", { source: `new MutationObserver((list, self) => { if (!document.body) return; self.disconnect(); window.atPaint = { ...document.documentElement.dataset, bar: document.querySelector('meta[name="theme-color"]')?.content }; }).observe(document, { childList: true, subtree: true });` });
  const go = async (url) => { await js("window.left = true"); await send("Page.navigate", { url }); await until(() => js(`!window.left && document.readyState === "complete"`)); };
  const shot = async (file) => { mkdirSync(SHOTS, { recursive: true }); writeFileSync(join(SHOTS, file), Buffer.from((await send("Page.captureScreenshot", { format: "png" })).data, "base64")); };
  return { send, js, key, click, size, go, shot, errors };
}

// ---------- in the page ----------
// Text against the ground it stands on (4.5, large text 3) and the edge of fields and choices (3). A button is told by its text or icon.
// A ground drawn with an image or a pseudo element is not read here: those are looked at in the pictures.
const contrast = `(() => {
  const canvas = document.createElement("canvas").getContext("2d", { willReadFrequently: true });
  const rgba = (color) => { canvas.clearRect(0, 0, 1, 1); canvas.fillStyle = "#000"; canvas.fillStyle = color; canvas.fillRect(0, 0, 1, 1); const [r, g, b, a] = canvas.getImageData(0, 0, 1, 1).data; return [r, g, b, a / 255]; };
  const over = (top, under) => [0, 1, 2].map((i) => top[i] * top[3] + under[i] * (1 - top[3])).concat(1);
  const light = ([r, g, b]) => [r, g, b].map((v) => (v /= 255) <= .04045 ? v / 12.92 : ((v + .055) / 1.055) ** 2.4).reduce((sum, v, i) => sum + v * [.2126, .7152, .0722][i], 0);
  const ratio = (a, b) => { const [x, y] = [light(a), light(b)].sort((p, q) => q - p); return (x + .05) / (y + .05); };
  const ground = (node) => { const layers = []; for (let el = node; el; el = el.parentElement) { const style = getComputedStyle(el); if (style.backgroundImage !== "none" && el.matches(".look-pic, .digit")) return null; const color = rgba(style.backgroundColor); if (color[3]) layers.push(color); if (color[3] === 1) break; } return layers.reverse().reduce((under, top) => over(top, under), [255, 255, 255, 1]); };
  const top = document.querySelector("dialog[open]") || document.body, faults = new Set();
  const seen = (el) => el.checkVisibility({ checkOpacity: true, checkVisibilityCSS: true }) && !el.closest(".visually-hidden, [aria-hidden='true'], .skip-link, :disabled");
  const say = (el) => \`\${el.tagName.toLowerCase()}.\${String(el.className.baseVal ?? el.className).split(" ").slice(0, 2).join(".")} "\${(el.textContent || "").trim().slice(0, 24)}"\`;
  const walk = document.createTreeWalker(top, NodeFilter.SHOW_TEXT);
  let texts = 0, lowest = 99;
  while (walk.nextNode()) {
    const el = walk.currentNode.parentElement;
    if (!walk.currentNode.data.trim() || el.closest("script, style, option") || !seen(el)) continue;
    const box = el.getBoundingClientRect(), style = getComputedStyle(el);
    if (box.width < 3 || box.height < 3) continue;
    const back = ground(el); if (!back) continue;
    const size = parseFloat(style.fontSize), need = size >= 24 || (size >= 18.66 && style.fontWeight >= 700) ? 3 : 4.5, found = ratio(over(rgba(style.color), back), back);
    texts += 1; lowest = Math.min(lowest, found);
    if (found < need) faults.add(\`\${say(el)} \${found.toFixed(2)}\`);
  }
  for (const el of top.querySelectorAll("input:not([type=radio], [type=hidden]), select, textarea, .pick-chip, .segmented, .look")) {
    if (!seen(el)) continue;
    const style = getComputedStyle(el); if (style.opacity === "0") continue;
    const back = ground(el.parentElement); if (!back) continue;
    const edge = style.borderBottomWidth === "0px" ? 0 : ratio(over(rgba(style.borderBottomColor), back), back), face = ratio(over(rgba(style.backgroundColor), back), back);
    if (Math.max(edge, face) < 3 && !el.matches(".sheet-title, .note-title-input, .palette-search *, #quickLineText") && el.type !== "checkbox") faults.add(\`edge of \${say(el)} \${Math.max(edge, face).toFixed(2)}\`);
  }
  return { texts, lowest, faults: [...faults] };
})()`;
const sideways = `(() => {
  const faults = [], wide = innerWidth;
  for (const el of [document.scrollingElement, document.querySelector(".app-main"), document.querySelector(".login-shell, .offline-shell"), document.querySelector("dialog[open]")]) if (el && el.scrollWidth > el.clientWidth + 1) faults.push(\`\${el.className || el.tagName} \${el.scrollWidth} > \${el.clientWidth}\`);
  const scrolls = (el) => { for (let p = el.parentElement; p; p = p.parentElement) if (/(auto|scroll|hidden|clip)/.test(getComputedStyle(p).overflowX) && !p.matches(".app-main, html, body, dialog")) return true; return false; };
  for (const el of document.querySelectorAll("main *, .topbar *, .mobile-nav > *, dialog[open] *")) { const r = el.getBoundingClientRect(); if (r.width && r.height && (r.right > wide + 1 || r.left < -1) && el.checkVisibility() && !el.closest(".visually-hidden") && !scrolls(el)) { faults.push(\`outside: \${el.tagName}.\${String(el.className.baseVal ?? el.className).slice(0, 40)}\`); break; } }
  // A title under the buttons beside it.
  for (const title of document.querySelectorAll(".page-head h1, .td-hero h1")) { const words = document.createRange(); words.selectNodeContents(title); const a = words.getBoundingClientRect(); for (const other of (title.closest(".page-head") || title.parentElement).querySelectorAll("button, .digit")) { const b = other.getBoundingClientRect(); if (b.width && getComputedStyle(other).display !== "inline" && a.left < b.right - 1 && b.left < a.right - 1 && a.top < b.bottom - 1 && b.top < a.bottom - 1) { faults.push("the title is under " + other.className); break; } } }
  return faults;
})()`;

// Size of every text and field that is read, by what it is and says. Left out: the titles of the styles (--h1, --h2, --h3), the name of the app, and the day drawn on plates.
const typeSizes = `(() => {
  const top = document.querySelector("dialog[open]") || document.body, sizes = {}, roles = ["--h1", "--h2", "--h3"].map((role) => { const probe = document.createElement("i"); probe.style.font = "var(" + role + ")"; document.body.append(probe); const font = getComputedStyle(probe).font; probe.remove(); return font; });
  const add = (el, text) => {
    if (!el.checkVisibility({ checkOpacity: true, checkVisibilityCSS: true }) || el.closest(".visually-hidden, .skip-link, svg, script, style, option, .brand, .digit")) return;
    const style = getComputedStyle(el); if (roles.includes(style.font)) return;
    const name = el.tagName.toLowerCase() + "." + String(el.className).split(" ").filter((part) => !part.startsWith("is-")).slice(0, 2).join(".") + " in " + String(el.parentElement.className).split(" ")[0] + ' "' + text.trim().slice(0, 24) + '"';
    sizes[name] = Math.min(sizes[name] || 999, parseFloat(style.fontSize));
  };
  const walk = document.createTreeWalker(top, NodeFilter.SHOW_TEXT);
  while (walk.nextNode()) if (walk.currentNode.data.trim()) add(walk.currentNode.parentElement, walk.currentNode.data);
  for (const el of top.querySelectorAll("input:not([type=checkbox], [type=radio], [type=hidden], [type=color]), select, textarea")) add(el, el.id || el.name);
  return sizes;
})()`;

let failed = false;
const report = (name, faults, extra = "") => { failed ||= faults.length > 0; console.log(`${faults.length ? "FAIL" : "ok  "} ${name}${extra ? ` (${extra})` : ""}`); for (const fault of faults.slice(0, Number(process.env.FAULTS) || 40)) console.log(`     ${fault}`); };

try {
  const [base, first] = await Promise.all([PARTS.some((part) => part !== "pages") ? serve(DB, true) : "", PARTS.includes("pages") && PAGES.includes("setup") ? serve(`${DB}_first`, false) : ""]);
  const login = (tab) => tab.js(`fetch("/api/login", { method: "POST", headers: { "Content-Type": "application/json" }, body: JSON.stringify({ username: "styles", password: "styles-check-password" }) }).then((r) => r.status)`); // verify-pr: ignore
  const ready = (tab) => until(() => tab.js(`Boolean(document.querySelector("#pageView > :not(.skeleton, .skeleton-shape)")) && !document.querySelector("#pageView [aria-busy=true]") && document.fonts.status === "loaded"`));
  const keep = (tab, prefs) => tab.js(`Object.entries(${JSON.stringify(prefs)}).forEach(([key, value]) => (value == null ? localStorage.removeItem("helvyx-" + key) : localStorage.setItem("helvyx-" + key, value)))`);

  // What is kept on the device decides, before the body exists: [style kept, theme kept, system] gives [style, theme, bar].
  const paint = async () => {
    const tab = await browser("paint"), faults = [];
    await tab.go(`${base}/`);
    // "almanach" is a style of older versions: it becomes Retro-futurism and keeps the theme.
    const cases = [[null, null, "light", "retro blanc #c4122d"], [null, null, "dark", "retro noir #5e0a17"], [null, "blanc", "dark", "retro blanc #c4122d"], [null, "dark", "light", "retro noir #5e0a17"],
      ["acid", "noir", "light", "acid noir #08090a"], ["acid", "auto", "light", "acid blanc #f3f4f5"], ["almanach", "light", "dark", "retro blanc #c4122d"], ["almanach", "noir", "light", "retro noir #5e0a17"], ["unknown", "rouge", "dark", "retro noir #5e0a17"]];
    for (const [skin, theme, system, expected] of cases) {
      await tab.send("Emulation.setEmulatedMedia", { features: [{ name: "prefers-color-scheme", value: system }] });
      await keep(tab, { skin, theme });
      await tab.go(`${base}/`);
      await until(() => tab.js(`Boolean(document.querySelector(".login-panel"))`));
      const said = await tab.js(`[atPaint, { ...document.documentElement.dataset, bar: document.querySelector('meta[name="theme-color"]').content }].map((at) => [at.skin, at.theme, at.bar].join(" "))`);
      for (const [at, value] of [["at the first paint", said[0]], ["once the script ran", said[1]]]) if (value !== expected) faults.push(`${skin}, ${theme}, system ${system}, ${at}: ${value}, not ${expected}`);
    }
    report("first paint: the kept style and theme, else Retro-futurism and the system", [...faults, ...tab.errors], `${cases.length} cases`);
  };

  // Every style and theme by keyboard and by mouse, at once, without losing what is typed; the same choice under More and in Settings.
  const menu = async () => {
    const tab = await browser("menu"), faults = [];
    const check = async (what, expression) => { if (!await until(() => tab.js(expression), 2500)) faults.push(what); };
    await tab.size(1440); await tab.go(`${base}/`); await login(tab); await keep(tab, { theme: "noir" }); await tab.go(`${base}/`); await ready(tab);
    await tab.js(`document.getElementById("quickLineText").value = "half a tho"`);
    await tab.js(`document.getElementById("lookBtn").focus()`); await tab.key("Enter", 13, "\r");
    await check("Enter opens the menu, on the current style", `document.querySelector("#lookMenu:popover-open") && document.activeElement.value === "retro" && document.activeElement.dataset.look === "skin"`);
    await check("it stands inside the window", `(() => { const r = lookMenu.getBoundingClientRect(); return r.left >= 0 && r.right <= innerWidth && r.bottom <= innerHeight && r.top >= lookBtn.getBoundingClientRect().bottom; })()`);
    await check("it has a name, its groups too", `lookMenu.getAttribute("aria-label") && [...lookMenu.querySelectorAll("fieldset")].every((group) => group.querySelector("legend").textContent.trim())`);
    for (const skin of ["acid", "retro"]) { await tab.key("ArrowRight", 39); await check(`arrow: ${skin}, applied and kept`, `document.documentElement.dataset.skin === "${skin}" && localStorage.getItem("helvyx-skin") === "${skin}" && document.activeElement.value === "${skin}"`); }
    await tab.key("Tab", 9); await check("Tab goes to the theme", `document.activeElement.dataset.look === "theme" && document.activeElement.value === "noir"`);
    await tab.key("ArrowRight", 39); await check("arrow: White", `document.documentElement.dataset.theme === "blanc" && localStorage.getItem("helvyx-theme") === "blanc"`);
    await tab.key("Escape", 27); await check("Escape closes, focus goes back to the button", `!document.querySelector("#lookMenu:popover-open") && document.activeElement.id === "lookBtn"`);
    await check("the typed text is still there", `document.getElementById("quickLineText").value === "half a tho"`);
    // The browser itself loses a click during the fade of a theme change.
    const faded = async () => { await sleep(80); await until(() => tab.js(`!document.getAnimations().some((run) => run.effect.pseudoElement?.startsWith("::view-transition"))`)); };
    await faded();
    await tab.click("#lookBtn"); await until(() => tab.js(`Boolean(document.querySelector("#lookMenu:popover-open"))`)); await sleep(350);
    for (const [key, value] of [["skin", "acid"], ["theme", "noir"], ["theme", "auto"], ["skin", "retro"]]) { await tab.click(`#lookMenu label:has([data-look="${key}"][value="${value}"])`); await check(`click: ${value}`, `localStorage.getItem("helvyx-${key}") === "${value}" && document.querySelector('#lookMenu [value="${value}"]').checked`); await faded(); }
    await tab.go(`${base}/?view=settings`); await ready(tab); await tab.js(`HelvyxUI.showSettingsSection("appearance")`); await sleep(300);
    await tab.click(`#appearanceBlock label:has([value="acid"])`); await check("Settings: the same choice", `document.documentElement.dataset.skin === "acid" && document.querySelector('#lookMenu [value="acid"]').checked`);
    await tab.size(390); await tab.go(`${base}/`); await ready(tab); await tab.click("[data-more]"); await sleep(500);
    await tab.js(`document.querySelector('#moreDialog label:has([value="retro"])').scrollIntoView({ block: "center" })`); await sleep(100);
    await tab.click(`#moreDialog label:has([value="retro"])`); await check("More on the phone: the same choice", `document.documentElement.dataset.skin === "retro" && document.querySelector("#moreDialog").open`);
    await check("the button is not in the header of the phone", `!lookBtn.checkVisibility()`);
    // The page behind a panel is blurred. Three slow openings leave the veil alone, for this visit only and until one is good.
    const blurred = (what, filter) => check(what, `getComputedStyle(document.querySelector("dialog[open]"), "::backdrop").backdropFilter === "${filter}"`);
    // An opening whose frames are `gap` ms apart, whatever the computer does.
    const opening = async (gap, stay = false) => {
      await tab.js(`window.frameGap = ${gap}; HelvyxUI.openTaskComposer()`); await until(() => tab.js(`Boolean(document.querySelector("dialog[open]"))`)); await sleep(500);
      if (!stay) { await tab.js(`document.querySelector("dialog[open]").close()`); await sleep(350); }
    };
    const frames = `(() => { const real = window.requestAnimationFrame.bind(window); let at = 0; window.requestAnimationFrame = (run) => real(() => run(at += window.frameGap || 16)); })()`;
    await keep(tab, { "slow-openings": "3" }); await tab.go(`${base}/`); await ready(tab); await tab.js(frames);
    await tab.js(`performance.now = () => 1000`); for (let n = 0; n < 3; n++) await opening(50);
    await opening(16, true); await blurred("slow openings of an earlier visit, or of the first seconds: still blurred", "blur(12px)"); await tab.js(`document.querySelector("dialog[open]").close()`);
    await tab.js(`performance.now = () => 60000`); await sleep(350); for (let n = 0; n < 3; n++) await opening(50);
    await opening(16, true); await blurred("three slow openings: the veil alone", "none"); await tab.js(`document.querySelector("dialog[open]").close()`); await sleep(350);
    await opening(16, true); await blurred("a good opening brings the blur back", "blur(12px)"); await tab.js(`document.querySelector("dialog[open]").close()`);
    await tab.go(`${base}/`); await ready(tab);
    report("the menu: every choice by keyboard and mouse, nothing lost, kept", [...faults, ...tab.errors]);
  };

  const open = { month: ["calendar", "month"], back: ["calendar", "month"], day: ["calendar", "day"], list: ["calendar", "list"], calendar: ["calendar", "week"], board: ["tasks"], appearance: ["settings"] };
  const act = {
    new: `HelvyxUI.openTaskComposer()`, event: `HelvyxUI.openEventDialog(Number(document.querySelector("[onclick*='openEventDialog(']").getAttribute("onclick").match(/\\d+/)[0]))`, search: `HelvyxUI.openPalette()`,
    more: `document.querySelector("[data-more]").click()`, undo: `document.querySelector(".review-row .btn-complete, .review-row .btn").click()`, look: `lookBtn.click()`,
  };
  // Its own server: what one variation changes (the undo bar needs a finished task) is not missing in another.
  const pages = async (look) => {
    const base = await serve(`${DB}_${look.replace("-", "_")}`, true);
    const tab = await browser(look), [skin, theme] = look.split("-"), faults = [];
    let texts = 0, lowest = 99, states = 0, compared = 0;
    const sizes = {};
    await tab.go(`${base}/`); await login(tab);
    for (const width of WIDTHS) {
      await tab.size(width);
      for (const page of PAGES) {
        if ((page === "more" && width >= 768) || (page === "look" && width < 768)) continue;
        await keep(tab, { skin, theme, lang: "en", "agenda-mode": open[page]?.[1] || null, "task-mode": page === "board" ? "board" : "list", "reduce-motion": "1", "slow-openings": "0" });
        if (page === "login") await tab.send("Network.clearBrowserCookies");
        await tab.go(page === "setup" ? `${first}/setup` : `${base}/?view=${VIEWS.includes(page) ? open[page]?.[0] || page : "today"}`);
        if (page === "setup") { await keep(tab, { skin, theme }); await tab.go(`${first}/setup`); }
        else if (page === "login") await until(() => tab.js(`Boolean(document.querySelector(".login-panel"))`));
        else if (!await ready(tab)) faults.push(`${width} ${page}: the page did not come`);
        if (page === "appearance") await tab.js(`HelvyxUI.showSettingsSection("appearance")`);
        if (["notes", "documents"].includes(page)) { await tab.js(`document.querySelector(".note-row")?.click()`); await sleep(200); }
        if (page === "offline") { await tab.send("Network.emulateNetworkConditions", { offline: true, latency: 0, downloadThroughput: 0, uploadThroughput: 0 }); await sleep(200); await tab.js(`dispatchEvent(new Event("offline"))`); }
        if (act[page]) await tab.js(act[page]);
        await sleep(act[page] ? 250 : 80);
        const where = `${width} ${page}`, found = await tab.js(contrast);
        states += 1; texts += found.texts; lowest = Math.min(lowest, found.lowest);
        faults.push(...found.faults.map((fault) => `${where}: contrast ${fault}`), ...(await tab.js(sideways)).map((fault) => `${where}: sideways, ${fault}`));
        if (await tab.js(`/\\bundefined\\b|\\[object |\\bNaN\\b/.test(document.body.innerText)`)) faults.push(`${where}: "undefined" on the page`);
        if (await tab.js(`document.documentElement.dataset.skin + "-" + document.documentElement.dataset.theme`) !== look) faults.push(`${where}: another style is on`);
        if (width === 1440) sizes[page] = await tab.js(typeSizes);
        // On a very wide screen every text is larger than on a desktop.
        if (width === 2560 && sizes[page]) for (const [name, size] of Object.entries(await tab.js(typeSizes))) if (sizes[page][name]) { compared += 1; if (size <= sizes[page][name]) faults.push(`2560 ${page}: ${name} stays at ${size} px`); }
        if (SHOTS) await tab.shot(`${look}-${page}-${width}.png`);
        if (page === "offline") await tab.send("Network.emulateNetworkConditions", { offline: false, latency: 0, downloadThroughput: -1, uploadThroughput: -1 });
        if (page === "login") await login(tab);
        if (page === "undo") { await tab.js(`document.querySelector("#helvyxToast .toast-action").click()`); await sleep(200); }
      }
    }
    if (WIDTHS.includes(1440) && WIDTHS.includes(2560) && compared < PAGES.length * 10) faults.push(`only ${compared} sizes compared`);
    report(look, [...new Set(faults), ...tab.errors.map((error) => `script: ${error}`)], `${states} states, ${texts} texts, lowest ${lowest.toFixed(2)}, ${compared} sizes compared`);
  };

  // Every icon-only button of every page, stretched, in both languages; then the undo bar, the clock, a switch and the week on a wide screen.
  const room = async ([skin, lang]) => {
    const base = await serve(`${DB}_room_${skin}_${lang}`, true), tab = await browser(`room-${skin}-${lang}`), faults = [];
    let tried = 0;
    const shown = {};
    await tab.go(`${base}/`); await login(tab);
    for (const [width, height] of [[390, 844], [768, 1024], [900, 1200], [1024, 768], [1440, 900], [2560, 1440]]) {
      await tab.size(width, height);
      for (const page of ["today", "calendar", "month", "day", "back", "list", "tasks", "board", "inbox", "notes", "documents", "stats", "trash", "settings", "new", "search"]) {
        await keep(tab, { skin, theme: "blanc", lang, "agenda-mode": open[page]?.[1] || null, "task-mode": page === "board" ? "board" : "list", "reduce-motion": "1" });
        await tab.go(`${base}/?view=${act[page] ? "today" : open[page]?.[0] || page}`);
        if (!await ready(tab)) faults.push(`${width} ${page}: the page did not come`);
        if (act[page]) { await tab.js(act[page]); await sleep(200); }
        // A day opened from the month has one more button in the row.
        if (page === "back") { await tab.js(`document.querySelector(".month-day").click()`); if (!await until(() => tab.js(`Boolean(document.querySelector(".agenda-back"))`))) faults.push(`${width}: no way back to the month`); }
        const list = () => tab.js(`(() => { window.tries = [...(document.querySelector("dialog[open]") || document).querySelectorAll(".btn-icon, .palette-clear, .topbar .btn")].filter((el) => el.checkVisibility({ checkOpacity: true, checkVisibilityCSS: true }) && !el.disabled); return tries.length; })()`);
        const count = await list();
        let again = 0;
        for (let i = 0; i < count; i += 1) {
          const at = await tab.js(`(() => { document.querySelector("[data-tried]")?.removeAttribute("data-tried"); const el = tries[${i}]; el.dataset.tried = ""; el.scrollIntoView({ block: "nearest" }); const r = el.getBoundingClientRect(), span = el.querySelector(":scope > span"); return !el.matches(".btn-icon") && span?.getBoundingClientRect().width > 2 ? null : [r.x + r.width / 2, r.y + r.height / 2, el.getAttribute("aria-label")]; })()`);
          if (!at) continue;
          // A finger on the phone, taken back before it is a click; the mouse on a wider screen.
          if (width < 768) await tab.send("Input.dispatchTouchEvent", { type: "touchStart", touchPoints: [{ x: at[0], y: at[1] }] });
          else { await tab.send("Input.dispatchMouseEvent", { type: "mouseMoved", x: 2, y: 2 }); await tab.send("Input.dispatchMouseEvent", { type: "mouseMoved", x: at[0], y: at[1] }); }
          await sleep(30);
          const over = await tab.js(crossed);
          shown[width] = (shown[width] || 0) + await tab.js(`document.querySelectorAll(".stretch-pill.is-open").length`);
          if (width < 768) await tab.send("Input.dispatchTouchEvent", { type: "touchCancel", touchPoints: [] });
          // The page drew itself again under the pointer: the same button, once more.
          if (!over && again < 5) { again += 1; await sleep(200); await list(); i -= 1; continue; }
          tried += 1;
          if (!over) { faults.push(`${lang} ${width} ${page}: the button does not stay`); continue; }
          if (over.length) faults.push(`${lang} ${width} ${page}: "${at[2]}" lies over ${over.join(", ")}`);
        }
        await tab.send("Input.dispatchMouseEvent", { type: "mouseMoved", x: 2, y: 2 });
        if (page === "today" && skin === "retro") {
          const hidden = await tab.js(`(() => { const art = document.querySelector(".td-hero .art").getBoundingClientRect(), clock = document.querySelector(".hero-clock").getBoundingClientRect(), [, w, h] = getComputedStyle(document.querySelector(".td-hero .art")).backgroundImage.includes("small") ? [0, 160, 96] : [0, 900, 260], k = Math.min(art.width / w, art.height / h), left = art.right - w * k, top = art.bottom - h * k; return Math.max(0, Math.min(clock.right, art.right) - Math.max(clock.left, left)) * Math.max(0, Math.min(clock.bottom, art.bottom) - Math.max(clock.top, top)) / (w * h * k * k); })()`);
          if (hidden > .1) faults.push(`${width}: the clock hides ${Math.round(hidden * 100)} % of the picture`);
        }
        if (page === "tasks" && skin === "retro" && await tab.js(`[...document.querySelectorAll(".page-head .segmented > *")].some((el) => parseFloat(getComputedStyle(el).borderInlineStartWidth))`)) faults.push(`${width}: a line stands inside the round switch`);
        if (page === "calendar" && width === 2560) { const low = await tab.js(`document.querySelector(".agenda-day").getBoundingClientRect().bottom / innerHeight`); if (low < .85 || low > 1) faults.push(`${width}: the week ends at ${Math.round(low * 100)} % of the window`); }
      }
      if (width < 768) continue; // a phone may end the title with an ellipsis
      await keep(tab, { "task-mode": "list" }); await tab.go(`${base}/?view=tasks`); await ready(tab);
      await tab.js(`[...document.querySelectorAll(".task-row")].find((row) => row.textContent.includes("Book the study room for Saturday")).querySelector(".task-mark").click()`); await sleep(400);
      if (!await tab.js(`(() => { const text = document.querySelector("#helvyxToast .toast-msg"); return text?.textContent.includes("Saturday") && text.scrollWidth <= text.clientWidth; })()`)) faults.push(`${lang} ${width}: the undo bar cuts the title`);
      await tab.js(`document.querySelector("#helvyxToast .toast-action")?.click()`); await sleep(300);
    }
    if (skin === "retro") for (const file of ["noir", "blanc"]) if (await tab.js(`fetch("/art/retro-hero-${file}.svg").then((r) => r.text()).then((svg) => [...svg.matchAll(/cx="560" cy="(\\d+)" r="(\\d+)"/g)].some(([, y, r]) => +r > +y))`)) faults.push(`${file}: the sun is cut at the top`);
    // A neighbour under the last 2 px of the label, at its right or its lower edge, is a neighbour too.
    await tab.send("Input.dispatchMouseEvent", { type: "mouseMoved", x: 2, y: 2 });
    await tab.js(`document.body.insertAdjacentHTML("beforeend", '<div id="edge" style="position: fixed; inset: 0; z-index: 9999; background: #fff"><button class="btn btn-icon" type="button" aria-label="Previous month" style="position: absolute; left: 400px; top: 400px; width: 40px; min-height: 0; height: 40px"></button><button type="button" style="position: absolute; left: 0; top: 380px; width: 396px; height: 80px"></button><button type="button" id="edgeNext" style="position: absolute; width: 80px; height: 80px; min-height: 0; padding: 0; left: 1200px; top: 400px"></button></div>')`);
    const pillAt = async () => { await tab.send("Input.dispatchMouseEvent", { type: "mouseMoved", x: 2, y: 2 }); await sleep(250); await tab.send("Input.dispatchMouseEvent", { type: "mouseMoved", x: 420, y: 420 }); await sleep(250); return tab.js(`(() => { const r = document.querySelector(".stretch-pill.is-open")?.getBoundingClientRect(); return r ? [r.left, r.top, r.right, r.bottom] : null; })()`); };
    for (const label of ["Close", "Next month", "Previous month"]) {
      await tab.js(`edge.firstChild.setAttribute("aria-label", "${label}"); Object.assign(edgeNext.style, { left: "1200px", top: "400px" })`);
      const free = await pillAt();
      if (!free) { faults.push(`"${label}" does not open beside free room`); continue; }
      for (const [side, x, y] of [["right", free[2] - 2, free[1]], ["lower", free[0], free[3] - 2]]) {
        await tab.js(`Object.assign(edgeNext.style, { left: "${x}px", top: "${y}px" })`);
        if (await pillAt()) faults.push(`"${label}" lies over a neighbour under its ${side} edge`);
      }
    }
    // With motion on: from a button with room to one without. The label that still fades never shows the second name.
    await tab.send("Input.dispatchMouseEvent", { type: "mouseMoved", x: 2, y: 2 });
    await tab.js(`(() => {
      document.documentElement.classList.remove("reduce-motion");
      edge.firstChild.setAttribute("aria-label", "Previous month"); Object.assign(edgeNext.style, { left: "1200px", top: "400px" });
      edge.insertAdjacentHTML("beforeend", '<button class="btn btn-icon" type="button" aria-label="No room" style="position: absolute; left: 400px; top: 600px; width: 40px; min-height: 0; height: 40px"></button><button type="button" style="position: absolute; left: 0; top: 580px; width: 396px; height: 80px"></button><button type="button" style="position: absolute; left: 444px; top: 580px; width: 396px; height: 80px"></button>');
      window.seen = new Set();
      const look = () => { const pill = document.querySelector(".stretch-pill:popover-open"); if (pill) seen.add(pill.textContent); if (window.edge) requestAnimationFrame(look); }; look();
    })()`);
    await tab.send("Input.dispatchMouseEvent", { type: "mouseMoved", x: 420, y: 420 }); await sleep(500);
    await tab.send("Input.dispatchMouseEvent", { type: "mouseMoved", x: 420, y: 620 }); await sleep(500);
    const names = await tab.js(`[...seen]`);
    if (!names.includes("Previous month")) faults.push("with motion, the label does not open");
    if (names.includes("No room")) faults.push("a label that fades shows the name of the next button");
    await tab.js(`edge.remove()`);
    if (!tried) faults.push("no button was tried");
    for (const [width, labels] of Object.entries(shown)) if (width >= 768 && !labels) faults.push(`${lang} ${width}: no label opens at all`);
    report(`room, ${skin}, ${lang}: a label, the undo bar and the clock cover nothing`, [...new Set(faults), ...tab.errors], `${tried} buttons, labels ${Object.entries(shown).map((entry) => entry.join(": ")).join(", ")}`);
  };

  await Promise.all([...(PARTS.includes("room") ? [...new Set(LOOKS.map((look) => look.split("-")[0]))].flatMap((skin) => [[skin, "en"], [skin, "fr"]]).map(room) : []), ...(PARTS.includes("paint") ? [paint()] : []), ...(PARTS.includes("menu") ? [menu()] : []), ...(PARTS.includes("pages") ? LOOKS.map(pages) : [])]);
} catch (error) { console.error(error); failed = true; } finally { stop(); }
process.exit(failed ? 1 : 0);
