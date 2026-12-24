#!/usr/bin/env node
// Spacing stays on the 4 px scale of DESIGN.md (section 4): margins, paddings and gaps of the styles, and the Tailwind
// classes of the page script. 1 and 2 px are hairlines and nudges. No server, no browser: node scripts/test-spacing.mjs [--list]
import assert from "node:assert/strict";
import { readdirSync, readFileSync } from "node:fs";
import { join, resolve } from "node:path";

const ASSETS = resolve(import.meta.dirname, "../crates/server/assets");
// Values off the scale that are still there: none. Never raise these numbers.
const KNOWN = { css: 0, js: 0 };

const off = (px) => Math.abs(px) >= 3 && px % 4 !== 0;
const blank = (text) => text.replace(/[^\n]/g, " "); // keeps the line numbers
const line = (text, at) => text.slice(0, at).split("\n").length;

// The sizes of a value that are off the scale.
const sizes = (value) => [...value.matchAll(/(?<![\w.#-])(-?(?:\d+\.)?\d+|-?\.\d+)(px|rem)\b/g)]
  .filter(([, number, unit]) => off(Number(number) * (unit === "rem" ? 16 : 1))).map(([size]) => size);

// `margin: 6px 0`, `padding-inline: calc(-1 * var(--space-2) - 1px)`, `--gap: 1.75rem`
const DECLARATION = /(?<![\w-])((?:scroll-)?(?:margin|padding)(?:-[a-z-]+)?|(?:row-|column-)?gap|--(?:space-\d+|gap|col|gutter))\s*:\s*([^;}"`]+)/g;
function declarations(text) {
  const source = text.replace(/\/\*[\s\S]*?\*\//g, blank);
  return [...source.matchAll(DECLARATION)].flatMap((found) => sizes(found[2]).map((value) => ({ line: line(source, found.index), what: `${found[1]}: ${value}` })));
}
// `gap-1.5` is 6 px, `max-tablet:-ms-[9px]` is -9 px. `px-(--col)` and `pb-[.12em]` follow a token or the text.
const UTILITY = /(?<![\w.-])-?(?:[mp][trblxyse]?|gap(?:-[xy])?|space-[xy])-(?:(\d+(?:\.\d+)?)(?![\w.%/-])|\[([^\]\s]+)\])/g;
const utilities = (text) => [...text.matchAll(UTILITY)]
  .filter(([, step, own]) => (step ? off(step * 4) : sizes(own).length))
  .map((found) => ({ line: line(text, found.index), what: found[0] }));

// The reader itself, first.
const said = (list) => list.map((entry) => entry.what).join(" | ");
assert.equal(said(declarations("a { margin: 6px 0 -7px; /* gap: 5px */ padding: 2px 8px; top: 5px; gap: .625rem 1px }")), "margin: 6px | margin: -7px | gap: .625rem");
assert.equal(said(declarations("a { margin-left: calc(-1 * var(--space-2) - 1px); padding: clamp(16px, 1.3vw, 26px); --gap: 30px; font: 13px/18px x }")), "padding: 26px | --gap: 30px");
assert.equal(said(utilities('class="gap-1.5 px-0.5 mt-2 max-tablet:-ms-[9px] p-[8px] px-(--col) pb-[.12em] gap-x-2.5 top-1.5 -ms-[calc(var(--space-2)+1px)] p-[calc(1rem+5px)]"')), "gap-1.5 | -ms-[9px] | gap-x-2.5 | p-[calc(1rem+5px)]");

const read = (folder, type) => readdirSync(join(ASSETS, folder)).filter((name) => name.endsWith(type)).sort().map((name) => [name, readFileSync(join(ASSETS, folder, name), "utf8")]);
const found = {
  css: read("css", ".css").flatMap(([name, text]) => declarations(text).map((entry) => ({ name, ...entry }))),
  js: read("js", ".js").flatMap(([name, text]) => [...declarations(text), ...utilities(text)].map((entry) => ({ name, ...entry }))),
};
let wrong = false;
for (const [kind, list] of Object.entries(found)) {
  if (process.argv.includes("--list") || list.length > KNOWN[kind]) for (const entry of list) console.log(`${entry.name}:${entry.line} ${entry.what}`);
  if (list.length > KNOWN[kind]) console.error(`test-spacing: ${list.length} values off the 4 px scale in ${kind}, ${KNOWN[kind]} known. Use --space-1 to --space-8.`);
  if (list.length < KNOWN[kind]) console.error(`test-spacing: ${list.length} left in ${kind}: write this number in KNOWN, so that it never goes up again.`);
  wrong ||= list.length !== KNOWN[kind];
}
if (wrong) process.exit(1);
console.log(`test-spacing: ok (${found.css.length + found.js.length} values off the scale)`);
