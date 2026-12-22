#!/usr/bin/env node
// The Tâches search ignores accents and case. No server, no browser: node scripts/test-filters.mjs [dashboard.js]
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";

const source = readFileSync(process.argv[2] || new URL("../crates/server/assets/dashboard.js", import.meta.url), "utf8");
const part = (pattern) => source.match(pattern)?.[0] ?? assert.fail(`not found in dashboard.js: ${pattern}`);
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
console.log("test-filters: ok");
