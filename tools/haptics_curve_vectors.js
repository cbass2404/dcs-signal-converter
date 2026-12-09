// Test vectors for the haptics curve evaluator, from SimAppPro's own curve
// model.
//
// Feeds made-up curves (never WinWing's profiles, which are their data) to
// ContinuousModelInit / ContinuousModelOperatoion in SimAppPro's native
// WWTHID_JSAPI.node and writes what it answers, for
// crates/dsc-haptics/tests/curve_vectors.rs to check against. Nothing here
// opens a device: only the curve functions are called.
//
// The module is built for SimAppPro's Electron, so run it with that, as Node:
//
//   set ELECTRON_RUN_AS_NODE=1
//   "%LOCALAPPDATA%\Programs\SimAppPro\SimAppPro.exe" tools\haptics_curve_vectors.js ^
//       "%LOCALAPPDATA%\Programs\SimAppPro\resources\app.asar.unpacked\WWTHID_JSAPI.node" ^
//       crates\dsc-haptics\tests\fixtures\curve_vectors.json
//
// See docs/HAPTICS.md, "Curve model".

const fs = require("fs");
const os = require("os");
const path = require("path");
const out = path.resolve(process.argv[3]);
// The module starts a crash handler that writes crash_log.txt into the
// working folder, so load it from the temp folder, not the repo.
process.chdir(os.tmpdir());
const model = require(path.resolve(process.argv[2]));

const cases = [
  {
    name: "one row, even points, a spike",
    points: { x: [0, 2, 4, 6, 8, 10], cv: [{ c: 0, v: [0, 0, 100, 0, 0, 0] }] },
  },
  {
    name: "one row, a step",
    points: { x: [0, 2, 4, 6, 8, 10], cv: [{ c: 0, v: [0, 0, 0, 100, 100, 100] }] },
  },
  {
    name: "one row, unsorted x, values past 0..100",
    points: {
      x: [0, 0.03, 0.045, 0.065, 0.046, 0.08, 0.12, 0.155, 0.18, 0.19],
      cv: [{ c: 0, v: [80, 40, 120, 5, -20, 0, 10, 100, 0, 0] }],
    },
  },
  {
    name: "one row, numbers as strings",
    points: { x: ["0", "1", "2", "3", "4", "5"], cv: [{ c: "0", v: ["00", "10", 20, "35", 50, "0"] }] },
  },
  {
    name: "one row, vMin 10 vMax 80",
    vmin: 10,
    vmax: 80,
    points: { x: [0, 1, 2, 3, 4, 5, 6], cv: [{ c: 0, v: [0, 30, 60, 90, 60, 30, 0] }] },
  },
  {
    name: "one row, four points",
    points: { x: [0, 3, 6, 10], cv: [{ c: 0, v: [0, 40, 70, 100] }] },
  },
  {
    name: "one row, three points",
    points: { x: [0, 5, 10], cv: [{ c: 0, v: [0, 50, 100] }] },
  },
  {
    name: "two rows",
    points: {
      x: [0, 10, 20, 30, 40, 50],
      cv: [
        { c: 0, v: [0, 5, 10, 20, 30, 40] },
        { c: 100, v: [10, 30, 50, 70, 90, 100] },
      ],
    },
  },
  {
    name: "three rows, uneven c, strings",
    points: {
      x: [0, 13, 26, 38, 49, 58, 65, 75, 80, 89, 100],
      cv: [
        { c: "5", v: ["0", 0, "0", 0, 0, 0, 0, 0, 0, 0, 0] },
        { c: "50", v: [0, 0, 0.1, 0, 2.7, 3.5, 4.7, 8.4, 11.2, 16.4, 0] },
        { c: "70", v: ["00", 2.7, 4.1, 5.2, 7.8, 11.2, 15.5, 19.8, 24.4, 31, 0] },
      ],
    },
  },
  {
    name: "two rows, unsorted x",
    points: {
      x: [0, 30, 10, 50, 20, 40],
      cv: [
        { c: 0, v: [0, 20, 5, 40, 10, 30] },
        { c: 10, v: [100, 70, 90, 50, 80, 60] },
      ],
    },
  },
  {
    name: "two rows, highest c first",
    points: {
      x: [0, 25, 50, 75, 100],
      cv: [
        { c: 300, v: [10, 40, 60, 80, 100] },
        { c: 10, v: [0, 5, 10, 15, 20] },
      ],
    },
  },
  {
    name: "two rows, values past 0..100",
    points: {
      x: [0, 25, 50, 75, 100],
      cv: [
        { c: 0, v: [-20, 0, 50, 110, 150] },
        { c: 1, v: [0, 0, 0, 0, 0] },
      ],
    },
  },
];

function num(v) {
  return typeof v === "string" ? parseFloat(v) : v;
}

const vectors = [];
cases.forEach((k, i) => {
  const key = "case" + i;
  const opt = { degreeOfcurve: 4, vmin: k.vmin ?? 0, vmax: k.vmax ?? 100 };
  model.ContinuousModelInit(key, k.points, opt);
  const xs = k.points.x.map(num);
  const cs = k.points.cv.map((r) => num(r.c));
  const [xlo, xhi] = [Math.min(...xs), Math.max(...xs)];
  const [clo, chi] = [Math.min(...cs), Math.max(...cs)];
  const span = xhi - xlo;
  // Past both ends of the points too, to see what holds there.
  const xsamples = [];
  for (let s = -4; s <= 44; s++) xsamples.push(xlo + (span * s) / 40);
  // Each row, between rows, and just outside them.
  const csamples = new Set(cs);
  for (let s = 0; s <= 8; s++) csamples.add(clo + ((chi - clo) * s) / 8);
  csamples.add(clo - 1);
  csamples.add(chi + 1);
  const samples = [];
  for (const x of xsamples) {
    for (const c of [...csamples].sort((a, b) => a - b)) {
      const r = model.ContinuousModelOperatoion(key, x, c);
      samples.push([x, c, r.error ? null : r.data]);
    }
  }
  model.ContinuousModelDelete(key);
  vectors.push({ name: k.name, vmin: opt.vmin, vmax: opt.vmax, points: k.points, samples });
});

fs.writeFileSync(out, JSON.stringify({ source: "SimAppPro WWTHID_JSAPI.node ContinuousModelOperatoion", cases: vectors }, null, 1) + "\n");
console.log(`${vectors.length} cases, ${vectors.reduce((n, v) => n + v.samples.length, 0)} samples -> ${out}`);
// The module keeps a thread alive, so leave rather than wait for it.
process.exit(0);
