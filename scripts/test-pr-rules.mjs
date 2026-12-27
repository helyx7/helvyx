#!/usr/bin/env node
// Rules of a pull request that a reader forgets: icons and motion (DESIGN.md), French with « tu », cache name, private addresses.
// No server, no browser: node scripts/test-pr-rules.mjs [--root <checkout>]. A private address is never displayed.
import { existsSync, readdirSync, readFileSync } from "node:fs";
import { join, relative, resolve } from "node:path";

const args = process.argv.slice(2);
if (args.length && (args[0] !== "--root" || !args[1] || args.length > 2)) {
  console.error("usage: test-pr-rules.mjs [--root <checkout>]");
  process.exit(2);
}
const root = resolve(args[1] ?? ".");
const assets = join(root, "crates/server/assets");
const read = (path) => readFileSync(join(assets, path), "utf8");
const blank = (text) => text.replace(/[^\n]/g, " "); // keeps the line numbers
const line = (text, at) => text.slice(0, at).split("\n").length;

// The texts of a script: everything but the insides of strings and templates is blank.
const CODE = /\/\/.*|\/\*[^]*?\*\/|"(?:[^"\\\n]|\\[^])*"|'(?:[^'\\\n]|\\[^])*'|(?<=(?:^|[(,=:[!&|?{};+>]|\breturn)\s*)\/(?:[^\\/[\n]|\\.|\[(?:[^\]\\\n]|\\.)*\])+\/[a-z]*|[\w$]+|\s+|[^]/y;
const TEMPLATE = /(?:[^`\\$]|\\[^]|\$(?!\{))*(`|\$\{)/y;
function strings(source) {
  const holes = []; // braces open in each ${…}
  let out = "", inside = false;
  while (out.length < source.length) {
    const next = inside ? TEMPLATE : CODE;
    next.lastIndex = out.length;
    const found = next.exec(source);
    if (!found) break;
    const [token, end] = found;
    out += inside || /^["']./.test(token) ? token : blank(token);
    if (inside) {
      inside = false;
      if (end === "${") holes.push(0);
    } else if (token === "`") inside = true;
    else if (token === "{" && holes.length) holes[holes.length - 1]++;
    else if (token === "}" && holes.length && holes[holes.length - 1]-- === 0) {
      holes.pop();
      inside = true;
    }
  }
  if (inside || holes.length) throw new Error("a template of the script does not end");
  return out;
}

function icons() {
  const core = read("js/core.js");
  const helper = core.match(/^ *const icon = \(.*$/m);
  if (!helper) return "no icon() helper in this older checkout";
  const table = core.match(/^( *)const icons = \{[^]*?\n\1\};/m);
  if (!table) return ["core.js: no table of icons"];
  const faults = [];
  for (const [name, svg] of Object.entries(new Function(`${helper[0]}\n${table[0]}\nreturn icons;`)())) {
    if (name === "helvyx") continue; // the brand mark
    if (!/^<svg [^>]*viewBox="0 0 24 24"/.test(svg)) faults.push(`icons.${name}: viewBox is not "0 0 24 24"`);
    const shapes = svg.match(/<(?!svg|\/|g\b)[^>]+>/g) ?? [];
    const dots = shapes.length && shapes.every((shape) => /^<circle .*fill="currentColor"/.test(shape) && !/stroke="(?!none)/.test(shape));
    const widths = [...svg.matchAll(/stroke-width="([^"]*)"/g)].map(([, width]) => width);
    if ((!widths.length && !dots) || widths.some((width) => width !== "1.75")) faults.push(`icons.${name}: stroke-width is ${widths.join(", ") || "missing"}, not 1.75`);
  }
  return faults;
}

const LONGEST = 320; // --t-sheet-in (rules.md, section 1)
function motion() {
  const file = "css/w6-motion.css";
  if (!existsSync(join(assets, file))) return "no w6-motion.css in this checkout";
  const uncomment = (text) => text.replace(/\/\*[^]*?\*\//g, blank);
  const css = uncomment(read(file));
  const tokens = {}; // the longest value of each token: reduced motion sets them to 0
  const ms = (number, unit) => Number(number) * (unit === "s" ? 1000 : 1);
  for (const name of readdirSync(join(assets, "css"))) {
    for (const [, token, number, unit] of uncomment(read(`css/${name}`)).matchAll(/(--[\w-]+)\s*:\s*([\d.]+)(ms|s)\s*[;}]/g)) tokens[token] = Math.max(tokens[token] ?? 0, ms(number, unit));
    for (const [, token, other] of uncomment(read(`css/${name}`)).matchAll(/(--[\w-]+)\s*:\s*var\((--[\w-]+)\)\s*[;}]/g)) tokens[token] ??= other;
  }
  const value = (token, seen = 0) => (typeof tokens[token] === "string" && seen < 9 ? value(tokens[token], seen + 1) : tokens[token]);
  const faults = [];
  const fault = (at, what) => faults.push(`w6-motion.css:${line(css, at)}: ${what}`);
  for (const found of css.matchAll(/\binfinite\b/g)) fault(found.index, "an animation never ends (infinite)");
  for (const found of css.matchAll(/(?<![\w-])animation(-duration)?\s*:\s*([^;}]+)/g)) {
    // One animation per comma that is not inside brackets; its first time is the duration, the second the delay.
    for (const one of found[2].split(/,(?![^(]*\))/)) {
      if (/^\s*(?:none|inherit|initial|unset|revert)\s*(?:!important\s*)?$/.test(one)) continue;
      const times = [...one.matchAll(/(?<![\w.-])([\d.]+)(ms|s)\b|var\((--[\w-]+)[^)]*\)/g)].map(([, number, unit, token]) => (token ? value(token) : ms(number, unit)));
      const duration = /\bcalc\(/.test(one) ? undefined : times.find((time) => typeof time === "number");
      if (duration === undefined) fault(found.index, `no duration can be read in "${one.trim()}"`);
      else if (duration > LONGEST) fault(found.index, `an animation lasts ${duration} ms, more than ${LONGEST}`);
    }
  }
  for (const found of css.matchAll(/@keyframes\s+([\w-]+)\s*\{((?:[^{}]*\{[^{}]*\})*)/g)) {
    for (const [, body] of found[2].matchAll(/\{([^{}]*)\}/g)) {
      for (const [, property] of body.matchAll(/(?:^|;)\s*([\w-]+)\s*:/g)) {
        if (!/^(?:transform|opacity|clip-path|animation-timing-function)$/.test(property)) fault(found.index, `@keyframes ${found[1]} animates ${property}`);
      }
    }
  }
  for (const name of ["almanach.css", "responsive.css", "events-tasks.css", "w6-motion.css"]) {
    const path = join(assets, "css", name);
    if (!existsSync(path)) continue;
    const text = uncomment(read(`css/${name}`));
    for (const found of text.matchAll(/--(?:dur|ease)-[\w-]*/g)) faults.push(`${name}:${line(text, found.index)}: old token ${found[0]}`);
  }
  // A duration or curve that is defined nowhere: the browser drops the whole transition without a word.
  const sheets = readdirSync(join(assets, "css")).filter((name) => name.endsWith(".css")).map((name) => [name, uncomment(read(`css/${name}`))]);
  const known = new Set(sheets.flatMap(([, text]) => [...text.matchAll(/(--[te]-[\w-]+)\s*:/g)].map((found) => found[1])));
  for (const [name, text] of sheets) for (const found of text.matchAll(/var\((--[te]-[\w-]+)\)/g)) {
    if (!known.has(found[1])) faults.push(`${name}:${line(text, found.index)}: ${found[1]} is not defined`);
  }
  for (const name of readdirSync(join(assets, "js")).filter((name) => name.endsWith(".js") && name !== "motion.js")) {
    const path = join(assets, "js", name);
    if (!existsSync(path)) continue;
    const text = read(`js/${name}`);
    for (const found of text.matchAll(/prefers-reduced-motion/g)) faults.push(`js/${name}:${line(text, found.index)}: use prefersReduced() from motion.js`);
  }
  return faults;
}

// i18n*.js are left out: their French lines are the texts of the other files (test-i18n.mjs), the rest is English.
function tone() {
  const pages = readdirSync(join(assets, "js")).filter((name) => name.endsWith(".js") && !name.startsWith("i18n")).map((name) => [`js/${name}`, strings(read(`js/${name}`))]);
  const setup = read("setup.html").replace(/<!--[^]*?-->/g, blank).replace(/(<script\b[^>]*>)([^]*?)(<\/script>)/g, (all, open, script, close) => open + strings(script) + close);
  return [...pages, ["setup.html", setup]].flatMap(([name, text]) =>
    [...text.matchAll(/(?<![\p{L}\p{N}_$]|rendez-)(?:vous|votre|vos)(?![\p{L}\p{N}_$])/giu)].map((found) => `${name}:${line(text, found.index)}: « ${found[0]} », write with « tu »`));
}

function cache() {
  const worker = read("sw.js").match(/^const CACHE = ['"]([^'"]+)['"]/m)?.[1];
  const page = read("js/core.js").match(/\bconst PWA_CACHE_VERSION = ['"]([^'"]+)['"]/)?.[1];
  return worker && worker === page ? [] : [`sw.js has ${worker}, core.js has ${page}`];
}

// The same patterns as verify-pr.sh, which also reads the commits. A whole network (10.0.0.0/8) is not a machine.
function addresses() {
  const faults = [];
  for (const dir of [assets, join(root, "docs")]) {
    for (const entry of readdirSync(dir, { recursive: true, withFileTypes: true })) {
      if (!entry.isFile()) continue;
      const path = join(entry.parentPath, entry.name);
      const text = readFileSync(path, "utf8");
      if (text.includes("\0")) continue; // an image or a font
      text.split("\n").forEach((content, index) => {
        if (content.includes("verify-pr: ignore")) return;
        const where = `${relative(root, path)}:${index + 1}`;
        if (/\b(?!ton-tailnet\b)(?:tail[0-9a-f]{4,}|[a-z]+-[a-z]+)\.ts\.net/i.test(content)) faults.push(`${where}: name of a real tailnet`);
        if (/(?<![\d.])(?:10\.\d+|192\.168|172\.(?:1[6-9]|2\d|3[01]))\.(?!\d+\.0\/\d)\d+\.\d+(?![\d.])/.test(content)) faults.push(`${where}: private IP address`);
      });
    }
  }
  return faults;
}

let failed = false;
for (const [name, rule] of Object.entries({ "icons: 24 grid, 1.75 stroke": icons, "motion: short, finite, light": motion, "French: tu, never vous": tone, "PWA cache: same name twice": cache, "no private address": addresses })) {
  let result;
  try { result = rule(); } catch (error) { result = [error.message]; }
  if (typeof result === "string") console.log(`ok    ${name} (not checked: ${result})`);
  else if (!result.length) console.log(`ok    ${name}`);
  else {
    failed = true;
    console.log(`FAIL  ${name}: ${result.join(" | ")}`);
  }
}
process.exit(failed ? 1 : 0);
