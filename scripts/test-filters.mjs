#!/usr/bin/env node
// The searches ignore accents, case and the kind of apostrophe. Tâches, Ctrl K and Notes all compare through fold(). No server, no browser: node scripts/test-filters.mjs [app.js]
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";

const source = process.argv[2] ? readFileSync(process.argv[2], "utf8") : execFileSync("bash", [fileURLToPath(new URL("js.sh", import.meta.url))], { encoding: "utf8" });
const part = (pattern) => source.match(pattern)?.[0] ?? assert.fail(`not found in the page script: ${pattern}`);
const finds = new Function("query", "task", `
  const state = { taskQuery: query, taskFilters: { priority: "", category: "", tag: "" } };
  const taskTags = (task) => task.tags || [];
  ${part(/^  const fold = .*$/m)}
  ${part(/^  function taskPassesFilters\(task\) \{[\s\S]*?^  \}$/m)}
  return taskPassesFilters(task);`);

const task = { title: "Échéance du projet", category: "Études", tags: ["été"], description: "Relire le résumé" };
for (const query of ["echeance", "échéance", " ÉCHÉANCE ", "etudes", "ete", "resume", "", "e\u0301che\u0301ance"]) assert.ok(finds(query, task), query);
assert.ok(finds("échéance", { title: "echeance" }), "accent typed, none in the title");
assert.ok(!finds("facture", task));
for (const typed of ["d'été", "d’été", "dʼete"]) for (const title of ["Projet d’été", "Projet d'été"]) assert.ok(finds(typed, { title }), `${typed} in ${title}`);
// The two other searches call the same fold(), on the text and on the query.
for (const line of ["const query = fold(typed);", "fold(parts.filter(Boolean).join(\" \")).includes(query)", "const query = fold(notesUI.q.trim());", "fold(`${doc.title} "]) assert.ok(source.includes(line), line);
// The quick add cuts the text at positions found in fold(): same length for composed text.
const fold = new Function(`${part(/^  const fold = .*$/m)} return fold;`)();
assert.equal(fold("Rendre aujourd’hui à 18h").length, "Rendre aujourd’hui à 18h".length);
console.log("test-filters: ok");
