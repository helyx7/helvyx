#!/usr/bin/env node
// Dates in the page's quick add (parseQuickTask). No server, no browser: node scripts/test-quick-add.mjs [dashboard.js]
// The server's parser (crates/server/src/quick_add.rs) must give the same answers.
process.env.TZ = "Europe/Zurich";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";

const source = readFileSync(process.argv[2] || new URL("../crates/server/assets/dashboard.js", import.meta.url), "utf8");
const part = (pattern) => source.match(pattern)?.[0] ?? assert.fail(`not found in dashboard.js: ${pattern}`);
const parse = new Function(`
  ${part(/^  function startOfLocalDay\([\s\S]*?^  \}$/m)}
  ${part(/^  const MONTHS = [\s\S]*?(?=^  \/\/ French label for a quick-add repeat)/m)}
  return parseQuickTask;`)();

const two = (n) => String(n).padStart(2, "0");
const show = ({ title, due, hasTime, impossible }) => `${title} | ${due ? `${due.getFullYear()}-${two(due.getMonth() + 1)}-${two(due.getDate())}${hasTime ? ` ${two(due.getHours())}:${two(due.getMinutes())}` : ""}` : "-"}${impossible ? ` | impossible: ${impossible}` : ""}`;

const MONDAY = "2026-12-14T10:00"; // as in the server's tests
const cases = [
  // Both apostrophes.
  ["Rendre dossier aujourd'hui 18h", "Rendre dossier | 2026-12-14 18:00"],
  ["Rendre dossier aujourd’hui 18h", "Rendre dossier | 2026-12-14 18:00"],
  ["Mail au prof aujourd’hui", "Mail au prof | 2026-12-14"],
  ["L’exposé d’été 3 mars", "L’exposé d’été | 2027-03-03"],
  // "1er", and a year after the month.
  ["Loyer 1er mars", "Loyer | 2027-03-01"],
  ["Loyer le 1er mars", "Loyer | 2027-03-01"],
  ["Loyer 1er mars 14h", "Loyer | 2027-03-01 14:00"],
  ["Loyer 1 mars", "Loyer | 2027-03-01"],
  ["Loyer 1er mars 2028", "Loyer | 2028-03-01"],
  ["Remise 18 décembre", "Remise | 2026-12-18"],
  ["Remise 18 décembre 2027", "Remise | 2027-12-18"],
  // A day that does not exist: no date, no hour, the words stay in the title, and the user is told.
  ["Dossier le 31 février", "Dossier le 31 février | - | impossible: 31 février"],
  ["Dossier 31 février 14h", "Dossier 31 février 14h | - | impossible: 31 février"],
  ["Dossier 30 février 2028", "Dossier 30 février 2028 | - | impossible: 30 février 2028"],
  ["Dossier 31 avril #cours", "Dossier 31 avril | - | impossible: 31 avril"],
  ["Dossier 32 mars", "Dossier 32 mars | - | impossible: 32 mars"],
  ["Sortie 31.02", "Sortie 31.02 | - | impossible: 31.02"],
  ["Sortie 31/02/2027", "Sortie 31/02/2027 | - | impossible: 31/02/2027"],
  ["Dossier 29 février 2027", "Dossier 29 février 2027 | - | impossible: 29 février 2027"],
  ["Dossier 29 février 2028", "Dossier | 2028-02-29"],
  // 29 February without a year: this year or the next, whichever has it and is not over.
  ["Dossier 29 février", "Dossier 29 février | - | impossible: 29 février"],
  ["Dossier 29 février", "Dossier | 2028-02-29", "2027-12-14T10:00"],
  // Not written as a date: plain text, nothing to tell.
  ["Acheter 10.50 de pain", "Acheter 10.50 de pain | -"],
  ["Écran 16/99", "Écran 16/99 | -"],
  // An hour that does not exist is plain text too; a real date beside it is still read.
  ["Révision 24h du Mans", "Révision 24h du Mans | -"],
  ["Révision 24h du Mans 3 mars", "Révision 24h du Mans | 2027-03-03"],
  ["Appel 14h75", "Appel 14h75 | -"],
  ["Appel 25:00", "Appel 25:00 | -"],
  ["Appel 23h59", "Appel | 2026-12-14 23:59"],
  // After an hour, a number followed by a month is the day, not the minutes.
  ["Appel 8h 12 mars", "Appel | 2027-03-12 08:00"],
  ["Appel 8 h 12 mars", "Appel | 2027-03-12 08:00"],
  ["Appel à 8h 12 août 2028", "Appel | 2028-08-12 08:00"],
  ["Appel 8h 31 février", "Appel 8h 31 février | - | impossible: 31 février"],
  ["Appel 8h30 12 mars", "Appel | 2027-03-12 08:30"],
  ["Appel 8h 30 12 mars", "Appel | 2027-03-12 08:30"],
  ["Appel 12 mars 8h 30", "Appel | 2027-03-12 08:30"],
  ["Appel 14 h 30 mars", "Appel | 2027-03-30 14:00"],
  ["Appel 8h12 mars", "Appel mars | 2026-12-15 08:12"], // glued: minutes
  ["Appel 8h 12", "Appel | 2026-12-15 08:12"],
  // The hour may be spaced, and a comma may follow the date.
  ["Réunion 3 mars 14 h", "Réunion | 2027-03-03 14:00"],
  ["Réunion 3 mars à 14 h 30", "Réunion | 2027-03-03 14:30"],
  ["Réunion 3 mars 14 h30", "Réunion | 2027-03-03 14:30"],
  ["Réunion 3 mars 14h 30", "Réunion | 2027-03-03 14:30"],
  ["Dossier 3 mars, 14h", "Dossier | 2027-03-03 14:00"],
  ["Dossier 31 février.", "Dossier 31 février. | - | impossible: 31 février"],
  ["Appeler maman ?", "Appeler maman ? | -"],
  ["Réunion 3 mars 2027 14 h", "Réunion | 2027-03-03 14:00"],
  ["Réunion 3 mars 27", "Réunion | 2027-03-03"],
  ["Révision 24 h du Mans", "Révision 24 h du Mans | -"],
  // #105: two digits are a year only when nothing but times, tags, priority or the end follows.
  ["Réunion 3 mars 14 personnes", "Réunion 14 personnes | 2027-03-03"],
  ["Garde 3 mars 24 h", "Garde 24 h | 2027-03-03"],
  ["Réunion 3 mars 28 salle B", "Réunion 28 salle B | 2027-03-03"],
  ["Dîner 3 mars 14 personnes 20h", "Dîner 14 personnes | 2027-03-03 20:00"],
  ["Réunion 3 mars 28", "Réunion | 2028-03-03"],
  ["Réunion 3 mars 28.", "Réunion | 2028-03-03"],
  ["Réunion 3 mars 28 14h", "Réunion | 2028-03-03 14:00"],
  ["Réunion 3 mars 28 à 14 h", "Réunion | 2028-03-03 14:00"],
  ["Réunion 3 mars 28 de 14h à 16h", "Réunion (jusqu’à 16 h) | 2028-03-03 14:00"],
  ["Réunion 3 mars 28 14h-16h", "Réunion (jusqu’à 16 h) | 2028-03-03 14:00"],
  ["Réunion 3 mars 28 #cours !2", "Réunion | 2028-03-03"],
  ["Réunion 3 mars 28 urgent", "Réunion urgent | 2028-03-03"], // the page has no « urgent » word
  ["Bal 29 février 28 14h", "Bal | 2028-02-29 14:00"],
  ["Appel 14 h 12 du mois", "Appel | 2027-01-12 14:00"],
  ["Appel 14h 12 de chaque mois", "Appel | 2027-01-12 14:00"],
  // « N du mois » repeats only after « le », after an hour, or as « 1er »; never before « dernier », « prochain », « de <month> ».
  ["Lire chapitre 12 du mois", "Lire chapitre 12 du mois | -"],
  ["Top 10 du mois", "Top 10 du mois | -"],
  ["Facture n° 7 du mois", "Facture n° 7 du mois | -"],
  ["Loyer le 1er du mois prochain", "Loyer le 1er du mois prochain | -"],
  ["Bilan le 12 du mois dernier", "Bilan le 12 du mois dernier | -"],
  ["Bilan le 3 du mois de mars", "Bilan le 3 du mois de mars | -"],
  ["Rapport 1er du mois d’août", "Rapport 1er du mois d’août | -"],
  ["Top 10 du mois dernier", "Top 10 du mois dernier | -"],
  ["Payer le 12 du mois", "Payer | 2027-01-12"],
  ["Payer 1er du mois", "Payer | 2027-01-01"],
  ["Loyer 14h30 12 de chaque mois", "Loyer | 2027-01-12 14:30"],
  ["Appel 14h 12 du mois prochain", "Appel 12 du mois prochain | 2026-12-14 14:00"],
  ["Payer 2 de chaque mois", "Payer | 2027-01-02"],
  ["Bilan 12 de chaque mois", "Bilan | 2027-01-12"],
  ["Payer le 20 de ce mois", "Payer | 2026-12-20"],
  ["Payer le 5 de ce mois", "Payer | 2027-01-05"],
  ["Payer le 1er de ce mois", "Payer | 2027-01-01"],
  ["Payer le 20 de ce mois 14h", "Payer | 2026-12-20 14:00"],
  ["Payer le 31 de ce mois", "Payer | 2027-05-31", "2027-04-10T10:00"],
  // From one hour to another: the task is due at the first, and the title tells the second.
  ["Cours 3 mars 14 h - 16 h", "Cours (jusqu’à 16 h) | 2027-03-03 14:00"],
  ["Cours 3 mars 14h-16h", "Cours (jusqu’à 16 h) | 2027-03-03 14:00"],
  ["Cours 3 mars 14:00 – 16:30", "Cours (jusqu’à 16 h 30) | 2027-03-03 14:00"],
  ["Labo de 14h à 16h", "Labo (jusqu’à 16 h) | 2026-12-14 14:00"],
  ["Appel 8h - 9h 12 mars", "Appel (jusqu’à 9 h) | 2027-03-12 08:00"],
  ["Appel 8 h à 9 h 12 mars", "Appel (jusqu’à 9 h) | 2027-03-12 08:00"],
  ["Cours 31 février 14h-16h", "Cours 31 février 14h-16h | - | impossible: 31 février"],
  ["Cours 14 h à 16 h", "Cours (jusqu’à 16 h) | 2026-12-14 14:00"],
  ["Réunion 3 mars 14 h.", "Réunion | 2027-03-03 14:00"],
  ["Réunion 14 h, salle 30", "Réunion salle 30 | 2026-12-14 14:00"],
  // Only a date or an hour: no title, and the form refuses it.
  ["14 h", " | 2026-12-14 14:00"],
  ["14 h - 16 h.", " | 2026-12-14 14:00"],
  // Unchanged.
  ["Facture 18/12/2027", "Facture | 2027-12-18"],
  ["Déclaration 18.12", "Déclaration | 2026-12-18"],
  ["Payer le 1er du mois", "Payer | 2027-01-01"],
];
const wrong = cases.flatMap(([input, expected, now = MONDAY]) => { const got = show(parse(input, new Date(now))); return got === expected ? [] : [`${input}\n    expected ${expected}\n    got      ${got}`]; });
if (!wrong.length) assert.equal(show(parse("Dossier 1er février".normalize("NFD"), new Date(MONDAY))), "Dossier | 2027-02-01", "accents typed as separate characters");
// The parser runs at each key press: a long hostile line must not freeze the page (regex backtracking).
for (const [part, gap, end] of [["1h", "   ", "x"], ["1 h", "   ", "x"], ["1h 30", "  ", "x"], ["14h - 16h #a !2 de à", "   ", "x"], ["!!! urgent!! -", "    ", "x"], ["3 mars 28", "  ", "x"], ["", "        ", "x"]]) {
  const line = `x 3 mars 28${(gap + part).repeat(18)}${gap}${end}`;
  const start = performance.now();
  parse(line, new Date(MONDAY));
  const took = performance.now() - start;
  if (took >= 100) wrong.push(`slow (${took.toFixed(0)} ms): ${JSON.stringify(part)} x18, ${gap.length} spaces`);
}
for (const line of [`x${" pour le".repeat(26)} x`, `x${" avant d'ici pour le".repeat(16)} x`]) {
  const start = performance.now();
  parse(line, new Date(MONDAY));
  const took = performance.now() - start;
  if (took >= 100) wrong.push(`slow (${took.toFixed(0)} ms): ${JSON.stringify(line.slice(0, 30))}…`);
}
for (const [input, repeats] of [["Payer le 20 de ce mois", false], ["Payer le 1er de ce mois", false], ["Payer 2 de chaque mois", true]]) {
  if (Boolean(parse(input, new Date(MONDAY)).recurrence) !== repeats) wrong.push(`${input}: repeat expected ${repeats}`);
}
console.log(wrong.length ? `${wrong.length} of ${cases.length} wrong\n  ${wrong.join("\n  ")}` : `test-quick-add: ok (${cases.length} cases)`);
process.exit(wrong.length ? 1 : 0);
