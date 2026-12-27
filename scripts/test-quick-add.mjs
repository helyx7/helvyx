#!/usr/bin/env node
// Dates in the page's quick add (parseQuickTask). No server, no browser: node scripts/test-quick-add.mjs [app.js]
// The cases are in quick-add-cases.json, read by the server's tests too (crates/server/src/quick_add.rs).
process.env.TZ = "Europe/Zurich";
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";

const source = process.argv[2] ? readFileSync(process.argv[2], "utf8") : execFileSync("bash", [fileURLToPath(new URL("js.sh", import.meta.url))], { encoding: "utf8" });
const part = (pattern) => source.match(pattern)?.[0] ?? assert.fail(`not found in the page script: ${pattern}`);
const parse = new Function(`
  const lang = () => "fr", t = (key, vars) => key.replace(/\\{(\\d)\\}/g, (all, n) => vars[n]);
  ${part(/^  function startOfLocalDay\([\s\S]*?^  \}$/m)}
  ${part(/^  const MONTHS = [\s\S]*?(?=^  \/\/ French label for a quick-add repeat)/m)}
  return parseQuickTask;`)();

const two = (n) => String(n).padStart(2, "0");
const MONDAY = "2026-12-14T10:00"; // when a case gives no "now"
// One table for this file and for the server's tests. "page" or "server" overrides a field for that side only, with "why".
const cases = JSON.parse(readFileSync(new URL("quick-add-cases.json", import.meta.url), "utf8"));
const repeatText = (rule) => rule ? [rule.freq, rule.interval, rule.month_day ? `day ${rule.month_day}` : "", rule.weekdays?.length ? `weekdays ${rule.weekdays.join(",")}` : ""].filter(Boolean).join(" ") : null;
const wrong = cases.flatMap((row) => {
  const { text, now = MONDAY, title, date, time, repeat, impossible = null, priority, page = {}, why } = row;
  assert.equal(Boolean(why), "page" in row || "server" in row, `${text}: a difference needs its "why", and only then`);
  const expected = JSON.stringify({ title, date, time, repeat, impossible, ...(priority === undefined ? {} : { priority }), ...page });
  const read = parse(text, new Date(now));
  const got = JSON.stringify({
    title: read.title,
    date: read.due ? `${read.due.getFullYear()}-${two(read.due.getMonth() + 1)}-${two(read.due.getDate())}` : null,
    time: read.due && read.hasTime ? `${two(read.due.getHours())}:${two(read.due.getMinutes())}` : null,
    repeat: repeatText(read.recurrence),
    impossible: read.impossible,
    // Checked only where the case gives it. The page counts as the server does: 3 is the most urgent.
    ...(priority === undefined ? {} : { priority: read.priority ?? 0 }),
  });
  return got === expected ? [] : [`${text}\n    expected ${expected}\n    got      ${got}`];
});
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
// The title of an event: the same reader, with the hour of the end. A level or a tag has no field there: the words stay.
for (const [text, title, date, time, end, hasDay] of [
  ["Lunch with Sam tomorrow 12:30 to 13:30", "Lunch with Sam", 15, "12:30", "13:30", true],
  ["Déjeuner avec Léa demain de 12h30 à 13h30", "Déjeuner avec Léa", 15, "12:30", "13:30", true],
  ["Party Friday 22:00-2:00", "Party", 18, "22:00", "02:00", true],
  ["Dentist 15:00", "Dentist", 14, "15:00", undefined, false],
  ["Holiday tomorrow", "Holiday", 15, "", undefined, true],
  ["Visit #lab !2 urgent", "Visit #lab !2 urgent", null, "", undefined, false],
]) {
  const read = parse(text, new Date(MONDAY), true);
  const got = JSON.stringify([read.title, read.due?.getDate() ?? null, read.hasTime ? `${two(read.due.getHours())}:${two(read.due.getMinutes())}` : "", read.end, read.hasDay ?? false]);
  if (got !== JSON.stringify([title, date, time, end, hasDay])) wrong.push(`event: ${text}\n    got ${got}`);
}
console.log(wrong.length ? `${wrong.length} of ${cases.length} wrong\n  ${wrong.join("\n  ")}` : `test-quick-add: ok (${cases.length} cases)`);
process.exit(wrong.length ? 1 : 0);
