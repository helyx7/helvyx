#!/usr/bin/env node
// Every French text the page can show has an English line in i18n.js or i18n-*.js, and no line is left unused.
// Reads the literals given to t("…") and plural(n, "…"); French itself needs no dictionary.
import { readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";

const dir = join(import.meta.dirname, "../crates/server/assets/js");
const text = Object.fromEntries(readdirSync(dir).filter((name) => name.endsWith(".js")).map((name) => [name, readFileSync(join(dir, name), "utf8")]));
// The dictionary is i18n.js, then one i18n-<screen>.js per group of screens: read here as one file.
for (const name of Object.keys(text).filter((name) => name.startsWith("i18n-"))) { text["i18n.js"] += text[name]; delete text[name]; }
const EN = new Function("readPref", `${text["i18n.js"]} return EN;`)();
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
for (const [key] of text["core.js"].match(/STARTER_CATEGORIES = \[(.*)\]/)[1].matchAll(/".*?"/g)) want(JSON.parse(key), "core.js");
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
// French left inside an English line, and a text of the page that never goes through t(). « Léa » is a name.
const FRENCH = /[àâçéèêëîïôùûœ«»]|(?<![\p{L}-])(le|la|les|des|du|une|et|pour|dans|sur|pas|aucune?|jours?|heures?|demain|lundi|avec|est|aux?|ce|cette|terminer|ouvrir|rappeler|paramètres|langue)(?![\p{L}-])/iu;
for (const value of Object.values(EN)) if (FRENCH.test(value.replace("Léa", ""))) faults.push(`i18n.js: French in the English ${JSON.stringify(value)}`);
const known = new Set([...wanted.keys()].map((key) => JSON.stringify(key)));
// quick-add.js reads French words that a user types: it is left out.
for (const [name, source] of page) if (name !== "quick-add.js") source.split("\n").forEach((line, at) => {
  const bare = line.replace(/(?<!:)\/\/ .*$/, "").replace(new RegExp(string, "g"), (found, ...at) => (known.has(found) && !/(toast\(|textContent = |Error\(|innerHTML = )$/.test(line.slice(0, at.at(-2))) ? "" : found));
  for (const [found] of bare.matchAll(new RegExp(`${string}|>[^<>{}\`$]+<`, "g"))) if (FRENCH.test(found)) faults.push(`${name}:${at + 1}: French outside t(): ${found}`);
});
// The real functions, in both languages and with a language nobody knows.
const counts = (saved) => new Function("readPref", `${text["i18n.js"]}\n${text["core.js"].match(/  function plural\([\s\S]*?\n  \}/)[0]}\n return [0, 1, 2].map((n) => plural(n, "élément")).join() + t(" le {0}", ["{0}"]);`)(() => saved);
for (const [saved, expected] of [["fr", "0 élément,1 élément,2 éléments le {0}"], ["en", "0 items,1 item,2 items on {0}"], ["xx", "0 items,1 item,2 items on {0}"]]) {
  if (counts(saved) !== expected) faults.push(`${saved}: ${counts(saved)} instead of ${expected}`);
}
const undo = (saved) => new Function("readPref", `${text["i18n.js"]} return [t("Annuler|undo"), t("Annuler")].join();`)(() => saved);
if (undo("fr") !== "Annuler,Annuler" || undo("en") !== "Undo,Cancel") faults.push(`undo: ${undo("fr")} in French, ${undo("en")} in English`);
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
// A document: its size in the units of the language, labels that follow it, and a file name made readable.
const documents = (saved) => new Function("readPref", `${text["i18n.js"]}\n${text["documents.js"].slice(0, text["documents.js"].indexOf("  function docSheet("))}
  return { size: [0, 1023, 2048, 2621440].map(formatBytes).join(), label: DOCUMENT_KINDS.other.label, docTitle };`)(() => saved);
for (const [saved, expected] of [["fr", "0 o,1023 o,2 Ko,2,5 Mo Fichier"], ["en", "0 B,1023 B,2 KB,2.5 MB File"]]) {
  const { size, label } = documents(saved);
  if (`${size} ${label}` !== expected) faults.push(`documents, ${saved}: ${size} ${label} instead of ${expected}`);
}
for (const [name, expected] of [
  ["20 - Courses/Module 123/Summary_final_v2.md", "Summary final v2"], ["lettre_de_motivation__FINAL-v3.docx", "Lettre de motivation FINAL-v3"],
  ["Budget%202026_V1.xlsx", "Budget 2026 V1"], ["100% coton.pdf", "100% coton"], ["fiche.révision.chap.4.md", "Fiche révision chap 4"],
  ["Notes v2.1.pdf", "Notes v2.1"], ["app_v0.4.0.0.zip", "App v0.4.0.0"], ["plan.final", "Plan.final"], ["2026-10-14.md", "2026-10-14"],
  ["RÃ©sumÃ©.pdf", "Résumé"], ["SÃO PAULO.pdf", "SÃO PAULO"], ["Re\u0301sume\u0301 (1).pdf", "Résumé (1)"], ["iPhone.png", "iPhone"], ["README", "README"], [".md", ".md"], ["", ""],
]) {
  const seen = documents("fr").docTitle(name);
  if (seen !== expected) faults.push(`docTitle(${JSON.stringify(name)}): ${JSON.stringify(seen)} instead of ${JSON.stringify(expected)}`);
}
// One day is singular, in both languages, and no English text keeps the space that French puts before « : ; ! ? ».
const regular = (saved) => new Function("readPref", `${text["i18n.js"]}\n${text["core.js"].match(/  function plural\([\s\S]*?\n  \}/)[0]}
  const statNumber = String, p = { active_days: { value: 1 }, days: { value: Array(30) } };
  return ((figure, label, value, unit) => value + " " + unit)(${text["stats.js"].match(/statCell\(("active_days", .*)\)\}$/m)[1]});`)(() => saved);
if (regular("fr") !== "1 jour sur 30" || regular("en") !== "1 day of 30") faults.push(`active days: ${regular("fr")} in French, ${regular("en")} in English`);
for (const value of Object.values(EN)) if (/[\p{L}\p{N}}”)] [:;!?](?=\s|$)/u.test(value)) faults.push(`i18n.js: French space in the English ${JSON.stringify(value)}`);
for (const [name, source] of page) for (const [found] of source.matchAll(/[`"] ?[:;!?] \$\{.*/g)) faults.push(`${name}: a sentence made outside t(): ${found.slice(0, 60)}`);
// The categories offered: those of the hub, the starters only in a hub without any. A note without a title, in the language of the page.
const shown = (saved, names) => new Function("readPref", "state", `${text["i18n.js"]}\n${text["core.js"].match(/  const STARTER_CATEGORIES[\s\S]*?\n  \}/)[0]}
  ${text["core.js"].match(/  const noteTitle = .*/)?.[0] ?? "const noteTitle = String;"}
  return [allCategories("Old").join(), noteTitle("Sans titre"), noteTitle("Plan")].join(" | ");`)(() => saved, { categories: names.map((name) => ({ name })) });
for (const [saved, names, expected] of [["fr", ["School", "Work"], "Old,School,Work | Sans titre | Plan"], ["en", ["École"], "Old,École | Untitled | Plan"], ["en", [], "Old,Work,Personal,Studies,Project,Health,Admin | Untitled | Plan"]]) {
  if (shown(saved, names) !== expected) faults.push(`categories and note title, ${saved}: ${shown(saved, names)} instead of ${expected}`);
}
if (wanted.size < 900 || plurals.length < 30) faults.push(`only ${wanted.size} texts and ${plurals.length} plurals found: the search is broken`);
if (faults.length) { console.error(faults.join("\n")); process.exit(1); }
console.log(`test-i18n: ${wanted.size} texts, all in English`);
