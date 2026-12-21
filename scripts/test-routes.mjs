import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { runInNewContext } from "node:vm";
import { test } from "node:test";
import logic from "../web/routes.js";
const { decode, analyze, timeline, locate, speed, createTracker, climbTime, ahead, suggestGear, GEARS, WHEEL_M } = logic;
const catalog = JSON.parse(readFileSync(new URL("../web/routes.json", import.meta.url)));
const source = readFileSync(new URL("../web/routes.js", import.meta.url), "utf8");

const route = (time, name = "A", extra = {}) => ({ kind: "route", time, name, hash: 7, world: 1, ...extra });
const cp = (time, index, name = "A", lap = 1, total = 11) => ({ kind: "checkpoint", time, index, total, name, lap });

test("checkpoint 1 is the start line, the last one the finish, and laps restart the count", () => {
  const events = timeline([route(0), cp(100, 1), cp(110, 2), cp(200, 11), cp(200, 1, "A", 2), cp(210, 2, "A", 2)]);
  assert.equal(locate(events, 100).progress, 0);
  assert.equal(locate(events, 110).progress, 0.1);
  // Halfway to the next checkpoint at the previous pace, never past it.
  assert.equal(locate(events, 115).progress, 0.15);
  assert.ok(locate(events, 140).progress < 0.2);
  const finish = locate(events, 200);
  assert.equal(finish.lap, 2);
  assert.equal(finish.progress, 0);
  assert.equal(locate(events, 210).lap, 2);
  assert.equal(locate(events, 210).progress, 0.1);
});

test("a route is recognised when chosen, before any checkpoint, and cleared when the ride ends", () => {
  const stats = { length: 12350.89, lead: 18, ascent: 67.4 };
  const events = [route(50, "Sprinter's Playground", stats), cp(60, 1, "Sprinter's Playground")];
  const lead = locate(events, 55);
  assert.equal(lead.phase, "leadin");
  assert.equal(lead.name, "Sprinter's Playground");
  assert.deepEqual(lead.stats, stats);
  assert.equal(lead.since, 5);
  assert.equal(locate(events, 61).phase, "route");
  assert.equal(locate([...events, { kind: "end", time: 70 }], 80), null);
  assert.equal(locate([], 0), null);
  // A checkpoint from another route before the route-set is ignored.
  assert.equal(locate([cp(1, 5, "Old"), route(2, "New")], 3).phase, "leadin");
});

test("drop-ins, mid-ride route changes, switched-off routes and foreign checkpoints", () => {
  // Real order: route-set at the start, DROP IN LateJoin, then Changing Route only.
  const drop = [
    route(13, "T", { start: true }),
    { kind: "join", time: 14, index: 41, lap: 1 },
    route(14, "T", { start: false }),
    { ...cp(24, 42, "T", 1, 285) },
  ];
  const joining = locate(drop, 15);
  assert.equal(joining.phase, "joining");
  assert.equal(joining.name, "T");
  assert.equal(locate(drop, 24).phase, "route");
  assert.equal(locate(drop, 24).progress, 41 / 284);
  // A route chosen mid-ride is not a lead-in.
  const change = [cp(1, 5, "A"), route(10, "B", { start: false })];
  assert.equal(locate(change, 11).phase, "approach");
  assert.equal(locate([route(10, "B", { start: true })], 11).phase, "leadin");
  // U-turn switches the route off at once; a later checkpoint resumes it.
  const off = [route(0), cp(10, 3), { kind: "off", time: 20 }];
  assert.equal(locate(off, 21).phase, "off");
  assert.equal(locate(off, 21).name, "A");
  assert.equal(locate([...off, cp(30, 4)], 31).phase, "route");
  // Checkpoints from another route with no route change logged are followed.
  const foreign = locate([route(0, "A"), cp(10, 3, "B"), cp(20, 4, "B")], 21);
  assert.equal(foreign.name, "B");
  assert.equal(foreign.hash, null);
  assert.equal(foreign.progress, 0.3 + 0.1 / 10);
});

test("switching pace partner shows the new route and position at once", () => {
  // Real order (pace partner switch): ride on Tempus Fugit, then a drop-in onto
  // Waisted 8 at checkpoint 76; the next checkpoint arrives a minute later.
  const events = [
    route(0, "Tempus Fugit", { start: true, checkpoints: 169, length: 17231 }),
    { kind: "join", time: 0, index: 121, lap: 1 },
    cp(4, 122, "Tempus Fugit", 1, 169),
    cp(13, 123, "Tempus Fugit", 1, 169),
    route(62, "Waisted 8", { hash: 3378411990, start: false, checkpoints: 278, length: 30686 }),
    { kind: "join", time: 62, index: 76, lap: 1 },
    cp(121, 77, "Waisted 8", 1, 278),
  ];
  const now = locate(events, 63);
  assert.equal(now.phase, "route");
  assert.equal(now.name, "Waisted 8");
  assert.equal(now.hash, 3378411990);
  assert.equal(now.index, 76);
  assert.equal(now.progress, 75 / 277);
  assert.equal(now.since, 1);
  // The tracker moves on from the drop-in point with the rider's power.
  const track = createTracker();
  const ride = { power: 250, mass: 84 };
  track(locate(events, 62), ride, null, 62);
  const later = track(locate(events, 72), ride, null, 72);
  assert.ok(later.progress > now.progress && later.progress < 76 / 277, later.progress);
  // Then the next checkpoint takes over (consecutive, so it calibrates the model).
  assert.equal(locate(events, 121).index, 77);
  assert.equal(locate(events, 121).progress, 76 / 277);
  // Still on the previous route before the switch.
  assert.equal(locate(events, 61).name, "Tempus Fugit");
  // Without the checkpoint count (older logs) it waits for a checkpoint, as before.
  const old = events.map((e) => (e.kind === "route" ? { ...e, checkpoints: undefined } : e));
  assert.equal(locate(old, 63).phase, "joining");
  // A drop-in index beyond the route is not trusted.
  const bad = events.map((e) => (e.kind === "join" && e.index === 76 ? { ...e, index: 999 } : e));
  assert.equal(locate(bad, 63).phase, "joining");
  // An old drop-in is stale like any checkpoint.
  assert.equal(locate(events.slice(0, 6), 200).stale, true);
});

test("a known route survives a stop; unknown stale checkpoints expire; midnight is crossed", () => {
  const known = [route(0), cp(10, 3), cp(20, 4)];
  const stopped = locate(known, 500);
  assert.equal(stopped.stale, true);
  assert.equal(stopped.rate, 0);
  assert.equal(stopped.progress, 0.3);
  assert.equal(locate([cp(10, 3), cp(20, 4)], 500), null);
  const night = timeline([route(86390), cp(86395, 1), cp(5, 2)]);
  assert.equal(night[2].time, 86405);
  assert.equal(locate(night, 86405).progress, 0.1);
});

test("named KOMs come from the catalog and suppress overlapping automatic climbs", () => {
  const z = Array.from({ length: 41 }, (_, i) => (i <= 20 ? i * 2 : 40));
  const pts = () => z.map((z) => ({ z }));
  const auto = analyze(pts(), 1000).climbs;
  assert.equal(auto.length, 1);
  assert.equal(auto[0].name, undefined);
  const named = analyze(pts(), 1000, [
    [100, 450, "c", "Test KOM"],
    [600, 700, "s", "Sprint"],
    [800, 900, "c", "Flat KOM"],
  ]).climbs;
  assert.equal(named.length, 1);
  assert.equal(named[0].name, "Test KOM");
  assert.ok(Math.abs(named[0].avg - 8) < 1e-9);
  assert.deepEqual(analyze([0, 1, 2, 3, 2, 0].map((z) => ({ z })), 125).climbs, []);
  assert.deepEqual(analyze([100, 90, 80, 70, 60].map((z) => ({ z })), 100).climbs, []);
});

test("every offline route decodes with its Zwift routeHash and bounded named climbs", () => {
  const entries = Object.entries(catalog);
  assert.ok(entries.length >= 360);
  assert.equal(new Set(entries.map(([, e]) => e[2])).size, entries.length);
  for (const [, data] of entries) {
    const { points, climbs, length, id } = decode(data);
    assert.ok(Number.isInteger(id) && id > 0);
    assert.ok(Math.abs(points.at(-1).distance - length) < 0.01);
    assert.ok(points.every((p) => Number.isFinite(p.grade)));
    assert.ok(climbs.every((c) => c.start < c.end && c.end < points.length && c.avg > 0));
  }
  assert.equal(catalog["Sprinter's Playground"][2], 3356878261);
  const alpe = decode(catalog["Road to Sky"]).climbs.find((c) => c.name === "Alpe du Zwift");
  assert.ok(alpe.avg > 7 && alpe.length > 11000);
});

test("the speed model rises with power, falls with grade and coasts downhill", () => {
  assert.ok(speed(300, 80, 0) > speed(200, 80, 0));
  assert.ok(speed(250, 80, 0) > speed(250, 80, 6));
  assert.equal(speed(0, 80, 5), 0);
  assert.ok(speed(0, 80, -6) > 10);
  const flat = speed(250, 80, 0) * 3.6;
  assert.ok(flat > 33 && flat < 43, String(flat));
});

test("the live tracker calibrates on real checkpoint spacing and never passes the next one", () => {
  const r = { length: 1000, step: 25, points: Array.from({ length: 41 }, () => ({ grade: 0 })) };
  const track = createTracker();
  const ride = { power: 250, mass: 83 };
  const fix = (index, lap = 1) => ({ name: "A", hash: 7, phase: "route", lap, index, total: 11, progress: (index - 1) / 10, stale: false });
  let out = track(fix(1), ride, r, 0);
  for (let t = 0.5; t <= 30; t += 0.5) out = track(fix(1), ride, r, t);
  // 30 s at ~10 m/s would be ~300 m, but checkpoint 2 sits at 100 m.
  assert.ok(Math.abs(out.progress - 0.098) < 1e-9);
  assert.equal(out.modelled, true);
  // Checkpoint 2 arrived late: the model was ~3x too fast, so k drops.
  out = track(fix(2), ride, r, 30.5);
  assert.ok(out.k < 1 && out.k >= 0.5, String(out.k));
  // A stale fix is passed through untouched.
  const stale = { ...fix(2), stale: true };
  assert.equal(track(stale, ride, r, 31).progress, stale.progress);
  // Without power data the checkpoint estimate is kept.
  assert.equal(track(fix(3), null, r, 32).progress, 0.2);
  const lead = createTracker();
  const leadFix = { name: "B", phase: "leadin", lap: 1, index: 0, total: 0, progress: 0, stats: { length: 5000, lead: 200 } };
  lead(leadFix, ride, null, 0);
  const later = lead(leadFix, ride, null, 2);
  assert.ok(later.leadLeft < 200 && later.leadLeft > 150, String(later.leadLeft));
});

test("time to the summit follows the climb profile at the rider's power", () => {
  const r = { step: 25, points: Array.from({ length: 41 }, (_, i) => ({ grade: i < 20 ? 0 : 8 })) };
  const f = { power: 250, mass: 83, k: 1 };
  const flat = climbTime(r, 0, 20, f),
    steep = climbTime(r, 20, 40, f);
  assert.ok(steep > 2 * flat);
  assert.equal(climbTime(r, 0, 20, { power: 0, mass: 83 }), null);
  assert.equal(climbTime(r, 20, 40, { power: 30, mass: 83 }), null);
});

test("the gear table and wheel match the Rust physics model", () => {
  const physics = readFileSync(new URL("../src/physics.rs", import.meta.url), "utf8");
  const table = physics.match(/ZWIFT_24_GEAR_RATIOS: \[f64; 24\] = \[([^\]]+)\]/)[1];
  assert.deepEqual(table.split(",").filter((x) => x.trim()).map(Number), GEARS);
  assert.equal(Number(physics.match(/WHEEL_CIRCUMFERENCE_M: f64 = ([\d.]+)/)[1]), WHEEL_M);
});

test("next 500 m and the suggested gear follow grade, power and target cadence", () => {
  const z = Array.from({ length: 81 }, (_, i) => (i < 40 ? 0 : (i - 40) * 2));
  const r = { step: 25, points: z.map((z) => ({ z })) };
  assert.equal(ahead(r, 0).avg, 0);
  assert.equal(ahead(r, 40).avg, 8);
  assert.deepEqual(ahead(r, 75), { from: 75, to: 80, avg: 8 });
  assert.equal(ahead(r, 80), null);
  const rider = { power: 250, mass: 83, k: 1 };
  const flat = suggestGear(r, 0, rider),
    climb = suggestGear(r, 40, rider);
  assert.ok(flat > climb && climb >= 1 && flat <= 24, `${flat} ${climb}`);
  assert.ok(suggestGear(r, 0, { ...rider, power: 400 }) > flat);
  assert.ok(suggestGear(r, 0, rider, 105) < flat);
  // Drafting (k > 1) means more speed for the same power: a harder gear.
  assert.ok(suggestGear(r, 0, { ...rider, k: 1.3 }) > flat);
  // At 250 W on the flat (~38 km/h) and 90 rpm the ratio is ~3.3: gear 16-17.
  assert.ok(flat >= 15 && flat <= 18, String(flat));
  assert.equal(suggestGear(r, 0, { ...rider, power: 0 }), null);
  assert.equal(suggestGear(r, 40, { ...rider, power: 20 }), null);
  assert.equal(suggestGear(r, 0, null), null);
});

async function mount(id, settings = {}) {
  let channel, expire;
  const ipc = [];
  const ctx = new Proxy({}, { get: () => () => ({ width: 10 }) });
  function node() {
    return {
      style: { setProperty() {} },
      children: [],
      append(child) {
        this.children.push(child);
      },
      replaceChildren() {
        this.children = [];
      },
      getBoundingClientRect: () => ({ width: 310, height: 260 }),
      getContext: () => ctx,
    };
  }
  const dom = {};
  runInNewContext(source, {
    window: { addEventListener() {}, ipc: { postMessage: (s) => ipc.push(JSON.parse(s)) } },
    localStorage: { getItem: (k) => (k === "zwiftant-lang" ? "pt" : JSON.stringify(settings)) },
    document: { querySelector: (s) => (dom[s] ??= node()), createElement: node },
    BroadcastChannel: class {
      constructor() {
        channel = this;
      }
    },
    location: { search: "?id=" + id },
    URLSearchParams,
    atob,
    clearTimeout() {},
    setTimeout(fn) {
      expire = fn;
    },
    fetch: async (url) => {
      assert.equal(url, "/routes.json");
      return { json: async () => catalog };
    },
  });
  await new Promise((resolve) => setImmediate(resolve));
  return { dom, ipc, expire: () => expire(), send: (fix, slot = 0) => channel.onmessage({ data: { fix, slot } }) };
}

const fixFor = (name, progress, extra = {}) => ({
  name,
  hash: catalog[name]?.[2] ?? null,
  phase: "route",
  lap: 1,
  index: 2,
  total: 10,
  progress,
  rate: 0.001,
  stale: false,
  ...extra,
});

test("panels show named climbs, Zwift totals for uncatalogued routes and the lead-in", async () => {
  const name = "Road to Sky";
  const { climbs, points } = decode(catalog[name]);
  const alpe = climbs.find((c) => c.name === "Alpe du Zwift");
  const progress = (alpe.start + 4) / (points.length - 1);
  for (const id of [1, 2, 3]) {
    const { dom, ipc, send, expire } = await mount(id, { locked: true, climb: { avg: false, graph: false } });
    // Found by routeHash even if the logged name differed.
    send(fixFor(name, progress, { name: "Road to Sky (event)" }));
    assert.equal(dom.h1.textContent, "Road to Sky (event)");
    assert.equal(dom.canvas.hidden, id === 3);
    assert.equal(dom.article.children.length, id === 3 ? 9 : 2);
    if (id === 3) assert.equal(dom.footer.textContent, "Alpe du Zwift");

    // Outside a climb the climb panel previews the next 500 m and a gear.
    send(fixFor(name, 0.01, { power: 250, mass: 83, k: 1, gear: 9 }));
    if (id === 3) {
      assert.equal(dom.footer.textContent, "Fora de subida · Próximos 500 m");
      const gear = dom.article.children.find((c) => c.textContent === "Marcha sugerida").children[0].textContent;
      assert.match(gear, /^\d+ · agora 9$/);
    }
    assert.ok(ipc.length && ipc.every((x) => x.action === "fit" && x.locked));

    send(fixFor("Hilltop Hustle", 0.5, { stats: { length: 13633.9, lead: 2205.2, ascent: 120 } }));
    assert.equal(dom.canvas.hidden, true);
    assert.equal(dom.footer.textContent, "Rota sem perfil local");
    assert.equal(dom.article.children.length, id === 1 ? 2 : id === 2 ? 1 : 0);

    send({ ...fixFor("Hilltop Hustle", 0), phase: "leadin", leadLeft: 1500, stats: { length: 13633.9, lead: 2205.2 } });
    assert.equal(dom.footer.textContent, "Lead-in até a largada · 1,50 km");
    assert.equal(dom.article.children.length, 0);

    for (const [phase, text] of [
      ["approach", "A caminho da rota"],
      ["joining", "Entrando junto de outro ciclista"],
      ["off", "Rota desligada · fora do percurso"],
    ]) {
      send({ ...fixFor(name, 0), phase, stats: { length: 1, lead: 500 } });
      assert.equal(dom.footer.textContent, text);
      assert.equal(dom.article.children.length, 0);
    }

    send(fixFor(name, progress, { stale: true, lap: 3 }));
    assert.equal(dom.footer.textContent, "Sem checkpoint recente");
    assert.match(dom.small.textContent, /Volta 3/);

    expire();
    assert.equal(dom.h1.textContent, "Aguardando rota no Zwift");
  }
});
