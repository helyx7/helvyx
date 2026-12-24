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
// Small drawings for empty pages, on a 96 by 96 grid. `half` is half the width of the drawing, `line` is the contour, `tone` the light L inside it, null outside.
const ball = (x, y, r) => Math.max(0, Math.min(1, 0.95 - Math.hypot(x + r * 0.4, y + r * 0.4) / (1.7 * r))); // lit from the top left
const within = (v, a, b) => v >= a && v <= b;
const pageTop = (x) => 31 - 7 * Math.sin((Math.PI * Math.min(1, Math.abs(x - 48) / 36)) ** 0.8 * 0.9);
const pageEdge = (dy) => [...Array(19)].map((_, i) => `${12 + i * 4} ${(pageTop(12 + i * 4) + dy).toFixed(1)}`).join("L");
const BARS = [[14, 52], [34, 38], [54, 46], [74, 22]];
const VIGNETTES = {
  sun: {
    half: 41,
    line: "M8 64H88M26 64A22 22 0 0 1 70 64M48 34V22M27 43L18 34M69 43L78 34M18 56L7 52M78 56L89 52",
    tone: (x, y) => (y < 63 ? (Math.hypot(x - 48, y - 64) < 21 ? ball(x - 48, y - 58, 24) : null) : y > 66 && Math.abs(x - 48) < 38 - (y - 66) * 1.1 ? 0.45 + 0.25 * Math.sin(x / 5 + y) : null),
  },
  book: {
    half: 36,
    line: `M${pageEdge(0)}M${pageEdge(46)}M12 ${pageTop(12).toFixed(1)}v46M84 ${pageTop(84).toFixed(1)}v46M48 31v46`,
    tone: (x, y) => { const d = Math.abs(x - 48); return within(x, 14, 82) && d > 1.5 && within(y, pageTop(x) + 2, pageTop(x) + 44) ? (x < 48 ? 0.3 : 0.1) + 0.6 * Math.min(1, d / 28) : null; },
  },
  inbox: {
    half: 34,
    line: "M14 52L28 26H68L82 52V78H14zM14 52H34C35 60 40 63 48 63S61 60 62 52H82",
    tone: (x, y) => {
      if (y < 50) return Math.abs(x - 48) < 20 + ((y - 26) * 14) / 26 - 2 && y > 28 ? 0.9 - (y - 26) / 60 : null;
      if (!within(x, 16, 80) || y > 76) return null;
      return Math.abs(x - 48) < 15 && y < 63 - ((x - 48) / 6) ** 2 ? null : 0.62 - (x - 16) / 130;
    },
  },
  check: {
    half: 32,
    line: "M48 16A32 32 0 1 1 48 80A32 32 0 1 1 48 16M33 49L44 60L64 37",
    tone: (x, y) => {
      const near = (ax, ay, bx, by) => { const k = Math.max(0, Math.min(1, ((x - ax) * (bx - ax) + (y - ay) * (by - ay)) / ((bx - ax) ** 2 + (by - ay) ** 2))); return Math.hypot(x - ax - k * (bx - ax), y - ay - k * (by - ay)); };
      return Math.hypot(x - 48, y - 48) < 30 && Math.min(near(33, 49, 44, 60), near(44, 60, 64, 37)) > 5 ? ball(x - 48, y - 48, 32) : null;
    },
  },
  calendar: {
    half: 32,
    line: "M16 22H80V80H16zM16 38H80M32 15V28M64 15V28M56 56H70V70H56z",
    tone: (x, y) => {
      if (!within(x, 18, 78) || !within(y, 24, 78)) return null;
      if (y < 37) return Math.min(Math.abs(x - 32), Math.abs(x - 64)) < 4 && y < 31 ? null : 0.3;
      return y < 40 || (within(x, 53, 73) && within(y, 53, 73)) ? null : 0.92 - (x + y) / 400;
    },
  },
  chart: {
    half: 40,
    line: `M8 78H88${BARS.map(([x, y]) => `M${x} 78V${y}h12V78`).join("")}`,
    tone: (x, y) => { const bar = BARS.find(([at]) => within(x, at + 1, at + 11)); return bar && within(y, bar[1] + 2, 76) ? 0.9 - (x - bar[0]) / 16 : null; },
  },
  trash: {
    half: 30,
    line: "M18 32H78M38 32V23H58V32M25 32L30 80H66L71 32",
    tone: (x, y) => (within(y, 35, 78) && Math.abs(x - 48) < 21.5 - (y - 32) / 9.6 ? 0.95 - Math.abs(x - 40) / 32 : null),
  },
};
// The lines stay 4 px apart at any size, so give W and H in the pixels shown. An unknown kind draws nothing.
function vignette({ kind, mode = "white", W = 96, H = W }) {
  const shape = VIGNETTES[kind];
  if (!shape) return "";
  const k = Math.min(W, H) / 96, left = (W - 96 * k) / 2, top = (H - 96 * k) / 2, ink = [];
  for (let y = 2; y < H; y += 4) {
    let run = [];
    const end = () => { if (run.length > 1) ink.push("M" + run.map(([x, t]) => `${x} ${(y - t / 2).toFixed(2)}`).join("L") + "L" + run.reverse().map(([x, t]) => `${x} ${(y + t / 2).toFixed(2)}`).join("L") + "z"); run = []; };
    for (let x = 0; x <= W; x += 2) {
      const L = shape.tone((x - left) / k, (y - top) / k);
      if (L === null) end(); else run.push([x, mode === "white" ? 0.5 + 2 * L * L : 0.5 + 2 * (1 - L) ** 1.35]);
    }
    end();
  }
  // Cut at the sides of the drawing, so that it starts where the text under it starts.
  const w = Math.min(W, Math.ceil(2 * shape.half * k + 2));
  return `<svg class="engrave-vignette" viewBox="${(W - w) / 2} 0 ${w} ${H}" width="${w}" height="${H}" aria-hidden="true" focusable="false"><path fill="currentColor" d="${ink.join("")}"/><path fill="none" stroke="currentColor" stroke-width="${(1.5 / k).toFixed(2)}" stroke-linecap="round" stroke-linejoin="round" transform="translate(${left} ${top}) scale(${k.toFixed(4)})" d="${shape.line}"/></svg>`;
}
global.HelvyxEngrave = { engrave, vignette };
})(typeof window !== "undefined" ? window : globalThis);
