#!/usr/bin/env node
// Every French text the page can show has an English line in i18n.js, and no line is left unused.
// Reads the literals given to t("…") and plural(n, "…"); French itself needs no dictionary.
import { readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";

const dir = join(import.meta.dirname, "../crates/server/assets/js");
const text = Object.fromEntries(readdirSync(dir).filter((name) => name.endsWith(".js")).map((name) => [name, readFileSync(join(dir, name), "utf8")]));
const EN = new Function(`${text["i18n.js"].match(/const EN = \{[\s\S]*?\n  \};/)[0]} return EN;`)();
const page = Object.entries(text).filter(([name]) => name !== "i18n.js");

const string = `"(?:[^"\\\\]|\\\\.)*"`;
const wanted = new Map();
const want = (key, name) => wanted.set(key, wanted.get(key) || name);
const plurals = [];
for (const [name, source] of page) {
  for (const [, key] of source.matchAll(new RegExp(`(?<![\\w.$])t\\((${string})`, "g"))) want(JSON.parse(key), name);
  // The count may hold brackets of its own: take the literals after it, on the same line.
  for (const [, one, , many] of source.matchAll(new RegExp(`(?<![\\w.$])plural\\((?:[^()"\\n]|\\((?:[^()\\n]|\\([^()\\n]*\\))*\\))+, (${string})(, (${string}))?\\)`, "g"))) {
    plurals.push(one);
    want(JSON.parse(one), name);
    want(many ? JSON.parse(many) : `${JSON.parse(one)}s`, name);
  }
  // Labels read through a table or a choice: t(LABELS[x]), t(n > 1 ? "jours" : "jour").
  for (const [, choice] of source.matchAll(/(?<![\w.$])t\((?!")([^\n]*)/g)) for (const [key] of choice.split(")")[0].matchAll(new RegExp(string, "g"))) if (JSON.parse(key)) want(JSON.parse(key), name);
}
const kinds = text["core.js"].match(/ITEM_KIND_LABELS = \{(.*)\}/)[1];
for (const [, key] of kinds.matchAll(/: (".*?")/g)) want(JSON.parse(key), "core.js");

const faults = [];
for (const [key, name] of wanted) if (!Object.hasOwn(EN, key)) faults.push(`${name}: no English for ${JSON.stringify(key)}`);
for (const key of Object.keys(EN)) if (!wanted.has(key)) faults.push(`i18n.js: unused line ${JSON.stringify(key)}`);
const holes = (value) => new Set(value.match(/\{\d+\}/g));
for (const [key, value] of Object.entries(EN)) {
  const extra = [...holes(value)].filter((hole) => !holes(key).has(hole));
  if (!value.trim() || extra.length) faults.push(`i18n.js: ${JSON.stringify(value)} is empty or uses ${extra.join(" ")} that the French does not have`);
}
// The real functions, in both languages and with a language nobody knows.
const counts = (saved) => new Function("readPref", `${text["i18n.js"]}\n${text["core.js"].match(/  function plural\([\s\S]*?\n  \}/)[0]}\n return [0, 1, 2].map((n) => plural(n, "élément")).join() + t(" le {0}", ["{0}"]);`)(() => saved);
for (const [saved, expected] of [["fr", "0 élément,1 élément,2 éléments le {0}"], ["en", "0 items,1 item,2 items on {0}"], ["xx", "0 élément,1 élément,2 éléments le {0}"]]) {
  if (counts(saved) !== expected) faults.push(`${saved}: ${counts(saved)} instead of ${expected}`);
}
// « Synchroniser » says what the sync did: a local named t would hide t() and turn each success into « a échoué ».
const sync = (saved) => new Function("readPref", `${text["i18n.js"]}
  const said = [], none = () => {}, document = { getElementById: none };
  const toast = (message) => said.push(message), cooldownLeft = none, startCooldown = none, clearCooldown = none, paintCooldown = none, refresh = async () => said.push("refreshed");
  const api = async () => ({ sources: 2, totals: { new: 3, updated: 1, errors: 0 } });
  ${text["settings.js"].match(/  async function syncAll\([\s\S]*?\n  \}/)[0]}
  return syncAll().then(() => said.slice(1).join(" | "));`)(() => saved);
for (const [saved, expected] of [["fr", "2 sources : 3 nouveaux, 1 mis à jour. | refreshed"], ["en", "2 sources: 3 new, 1 updated. | refreshed"]]) {
  const said = await sync(saved);
  if (said !== expected) faults.push(`syncAll, ${saved}: ${said} instead of ${expected}`);
}
// Decimals: a comma in French, a point in English.
const number = (saved) => new Function("readPref", `${text["i18n.js"]}\n${text["stats.js"].match(/  function statNumber\([\s\S]*?\n  \}/)[0]}\n return statNumber(1.5, 1);`)(() => saved);
if (number("fr") !== "1,5" || number("en") !== "1.5") faults.push(`statNumber: ${number("fr")} in French, ${number("en")} in English`);
if (wanted.size < 900 || plurals.length < 30) faults.push(`only ${wanted.size} texts and ${plurals.length} plurals found: the search is broken`);
if (faults.length) { console.error(faults.join("\n")); process.exit(1); }
console.log(`test-i18n: ${wanted.size} texts, all in English`);
