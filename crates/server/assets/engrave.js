// Original engraving, drawn by code. No randomness: the same options always give the same picture.
// One light model for every theme: L(x, y) from 0 (dark) to 1 (light). Only the way ink carries L changes.
//   "black" (light paper): thick black lines where it is dark.   "white" (dark paper): thick light lines where it is light.
(function (global) {
"use strict";
const SEASONS = ["hiver", "printemps", "ete", "automne"];
const seasonOf = (d) => SEASONS[Math.floor(((d.getMonth() + 1) % 12) / 3)];
const yearDay = (d) => Math.round((new Date(d.getFullYear(), d.getMonth(), d.getDate()) - new Date(d.getFullYear(), 0, 0)) / 864e5);
// Day length at 47 degrees north, enough for a picture.
function sunTimes(d) {
  const decl = -0.409 * Math.cos((2 * Math.PI * (yearDay(d) + 10)) / 365);
  const half = (Math.acos(-Math.tan(0.82) * Math.tan(decl)) * 12) / Math.PI;
  return { rise: 12.55 - half, set: 12.55 + half, high: 0.42 + 0.58 * ((decl + 0.409) / 0.818) };
}
const moonPhase = (d) => ((((d - Date.UTC(2000, 0, 6, 18, 14)) / 864e5 / 29.530588) % 1) + 1) % 1;

function scenePoint(d, hour, W, hz) {
  const t = sunTimes(d), day = hour >= t.rise - 0.4 && hour <= t.set + 0.4;
  const len = day ? t.set - t.rise : 24 - (t.set - t.rise);
  const p = day ? (hour - t.rise) / len : ((hour - t.set + 24) % 24) / len;
  // The moon stays high, clear of the mountains.
  if (!day) return { day, x: W * (0.12 + 0.76 * p), y: hz * 0.15 + 9 + 10 * (1 - Math.sin(Math.PI * p)) };
  return { day, x: W * (0.1 + 0.8 * p), y: hz + 14 - Math.sin(Math.PI * Math.min(1, Math.max(0, p))) * (hz - 26) * (0.45 + 0.55 * t.high) };
}

function engrave({ date, hour, mode = "white", season = seasonOf(date), W = 480, H = 270, sky = "sun", cls = "" }) {
  const low = Math.min(1, H / 230), hz = Math.round(H * 0.7), step = 5, dx = 6, R = Math.min(46, H * 0.19), s = scenePoint(date, hour, W, hz);
  const lit = sky === "sun" || sky === "clear", night = lit && !s.day, sun = lit && s.day;
  const cx = s.x, cy = s.y, tri = (v) => Math.abs((((v % 1) + 1) % 1) * 2 - 1);
  const shape = { // height of the land above the horizon
    hiver: (x) => 14 + 62 * tri(x / 330 + 0.12) ** 1.3 + 22 * tri(x / 97 + 0.3) + 7 * tri(x / 31),
    printemps: (x) => 16 + 20 * Math.sin(x / 88 + 1) + 9 * Math.sin(x / 37),
    ete: (x) => Math.max(0, 34 * Math.exp(-(((x - W * 0.12) / 90) ** 2)) + 16 * Math.exp(-(((x - W * 0.95) / 60) ** 2)) - 3),
    automne: (x) => 18 + 12 * Math.sin(x / 105) + 15 * Math.abs(Math.sin(x / 13)) * (0.5 + 0.5 * Math.sin(x / 61)),
  }[season], ridge = (x) => shape(x) * low ** 1.6;
  const water = season === "hiver" || season === "ete";
  const far = (x, y) => Math.hypot(x - cx, y - cy);
  const skyL = (x, y) => night ? 0.1 + 0.3 * Math.exp(-far(x, y) / 60) + 0.1 * (y / hz)
    : sun ? 0.42 + 0.3 * (y / hz) ** 2 + 0.36 * Math.exp(-far(x, y) / 110) : sky === "rain" ? 0.2 + 0.25 * (y / hz) + 0.12 * Math.sin(x / 58 + y / 17) : 0.16 + 0.6 * (y / hz) ** 3;
  const landL = (x, k) => {
    const slope = ridge(x + 5) - ridge(x - 5), face = slope * (cx > x ? -1 : 1), dim = night ? 0.45 : sun ? 1 : 0.6;
    if (season === "hiver") return dim * (face > 0.4 ? 0.95 - k * 0.12 : 0.3 + k * 0.1);
    return dim * (season === "automne" ? 0.18 + 0.3 * k : 0.34 + 0.22 * Math.sin(x / 40) + 0.2 * k);
  };
  const groundL = (x, y) => {
    const d = (y - hz) / (H - hz), dim = night ? 0.5 : 1;
    if (water) return dim * (0.36 + 0.2 * Math.sin(x / 27 + y * 1.9) + 0.22 * (1 - d));
    return dim * (Math.sin(Math.atan2(x - W * 0.62, y - hz + 10) * 24) > 0 ? 0.72 : 0.26);
  };
  const ink = { l: [], d: [], r: [] };
  const put = (arr, pts) => { if (pts.length > 1) arr.push("M" + pts.map(([x, y, t]) => x + " " + (y - t / 2).toFixed(1)).join("L") + "L" + pts.reverse().map(([x, y, t]) => x + " " + (y + t / 2).toFixed(1)).join("L") + "z"); };
  // One engraved line. It stops where `at` returns null, so a cut never leaves a hairline.
  const line = (at, target) => {
    const run = (tone, arr) => { let pts = []; for (let x = 0; x <= W; x += dx) { const v = at(x), t = v && tone(v[1]); if (v && t > 0.25) pts.push([x, v[0], t]); else { put(arr, pts); pts = []; } } put(arr, pts); };
    if (target === "r") return run((t) => t, ink.r);
    if (mode === "white") return run((L) => 0.45 + 3.5 * L * L, ink.l);
    return run((L) => 0.45 + 3.3 * (1 - L) ** 1.35, ink.d);
  };
  const flush = () => { const out = `<path fill="var(--en-light)" d="${ink.l.join("")}"/><path fill="var(--en-dark)" d="${ink.d.join("")}"/>`; ink.l = []; ink.d = []; return out; };
  const g = [];
  for (let y = 4; y < hz; y += step) line((x) => [y, Math.min(1, skyL(x, y))]);
  g.push(flush());
  if (night) { const starBand = Math.max(12, Math.round(hz * 0.55)); g.push([...Array(16)].map((_, i) => [(i * 137) % W, 8 + ((i * 53) % starBand)]).filter(([x, y]) => far(x, y) > R).map(([x, y]) => `<circle cx="${x}" cy="${y}" r="1.500" fill="var(--en-light)"/>`).join("")); }
  if (sun || sky === "eclipse") {
    const ex = sky === "eclipse" ? { x: W / 2, y: hz * 0.46 } : s, r2 = sky === "eclipse" ? R + 16 : R;
    for (let y = -r2 + 2; y < r2; y += step) line((x) => { const u = x - W / 2, d = Math.hypot(u, y); return d < r2 && (sky !== "eclipse" || d > R) ? [y, sky === "eclipse" ? 4 * (1 - (d - R) / 22) : 3.7] : null; }, "r");
    // the sun is its own plate: a group that only ever moves by transform
    g.push(`<g class="sun" data-x="${ex.x.toFixed(1)}" data-y="${ex.y.toFixed(1)}" style="transform:translate(${ex.x.toFixed(1)}px,${ex.y.toFixed(1)}px)"><circle r="${R + 1}" fill="var(--leaf)"/><path transform="translate(${-W / 2} 0)" fill="var(--sun)" d="${ink.r.join("")}"/></g>`);
    ink.r = [];
  }
  if (night) {
    const ph = moonPhase(date), r = R * 0.55, k = Math.cos(2 * Math.PI * ph), wax = ph < 0.5;
    g.push(`<g class="sun" data-x="${cx.toFixed(1)}" data-y="${cy.toFixed(1)}" style="transform:translate(${cx.toFixed(1)}px,${cy.toFixed(1)}px)"><circle r="${r + 3}" fill="var(--${mode === "black" ? "ink" : "leaf"})"/><path fill="var(--${mode === "black" ? "leaf" : "ink"})" d="M0 ${-r}A${r} ${r} 0 0 ${wax ? 1 : 0} 0 ${r}A${Math.abs(k * r).toFixed(1)} ${r} 0 0 ${(k > 0) === wax ? 0 : 1} 0 ${-r}z"/></g>`);
  }
  const top = []; for (let x = 0; x <= W; x += dx) top.push(`${x} ${(hz - ridge(x)).toFixed(1)}`);
  g.push(`<path fill="var(--leaf)" d="M0 ${H}L0 ${hz}L${top.join("L")}L${W} ${H}z"/>`);
  for (let j = 0; j < 22; j++) line((x) => { const h = ridge(x), y = hz - h + 2 + j * step * 0.9; return y < hz - 1 ? [y, Math.max(0.03, Math.min(1, landL(x, (h - (hz - y)) / Math.max(h, 1))))] : null; });
  const wide = (y, i) => (12 + (y - hz) * 0.55) * (0.6 + 0.4 * Math.abs(Math.sin(i * 1.7)));
  for (let y = hz + 2; y < H; y += step) line((x) => [y, Math.max(0.04, Math.min(1, groundL(x, y)))]);
  g.push(flush());
  if (water && sun) {
    let gap = ""; // paper under the reflection: it travels with it
    for (let y = hz + 2, i = 0; y < H; y += step, i++) { const w = wide(y, i); gap += `M${(-w).toFixed(1)} ${y - 2.5}h${(2 * w).toFixed(1)}v5h${(-2 * w).toFixed(1)}z`; line((x) => Math.abs(x - W / 2) < w - 5 ? [y, 2.8] : null, "r"); }
    g.push(`<g class="glint" data-x="${cx.toFixed(1)}" style="transform:translate(${cx.toFixed(1)}px,0)"><path fill="var(--leaf)" d="${gap}"/><path transform="translate(${-W / 2} 0)" fill="var(--sun)" d="${ink.r.join("")}"/></g>`);
  }
  if (sky === "rain") g.push(`<path stroke="var(--ink)" stroke-width="1.200" fill="none" d="${[...Array(46)].map((_, i) => { const x = (i * 71) % W, y = (i * 43) % (hz - 20); return `M${x + 12} ${y}l-9 24`; }).join("")}"/>`);
  return `<svg class="en ${cls}" viewBox="0 0 ${W} ${H}" preserveAspectRatio="xMidYMid slice" aria-hidden="true" focusable="false">${g.join("")}</svg>`;
}
global.HelvyxEngrave = { engrave };
})(typeof window !== "undefined" ? window : globalThis);
