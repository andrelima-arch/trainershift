import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { runInNewContext } from "node:vm";
import { test } from "node:test";
import logic from "../web/routes.js";
const { decode, analyze, timeline, locate } = logic;
const catalog = JSON.parse(readFileSync(new URL("../web/routes.json", import.meta.url)));
const source = readFileSync(new URL("../web/routes.js", import.meta.url), "utf8");

test("replay crosses midnight without looking ahead, extrapolating past a marker or reusing stale speed", () => {
  const p = (time, index, name = "A") => ({ time, index, total: 10, name });
  const points = timeline([p(86395, 1), p(5, 2), p(40, 5), p(50, 6, "B"), p(60, 1, "B")]);
  assert.equal(locate(points, 86390), null);
  assert.equal(locate(points, 86410).progress, 0.25);
  assert.ok(locate(points, 86430).progress < 0.3);
  assert.equal(locate(points, 86430).rate, 0);
  for (const time of [86440, 86450, 86460]) assert.equal(locate(points, time).rate, 0);
  assert.equal(locate(points, 86551), null);
  assert.equal(locate([], 0), null);
  assert.equal(locate([p(0, 1), p(0, 2)], 10).progress, 0.2);
});

test("climbs reject bumps and descents and retain the crest at the end", () => {
  const route = (z) =>
    analyze(
      z.map((z) => ({ z })),
      (z.length - 1) * 25,
    );
  assert.deepEqual(route([0, 1, 2, 3, 2, 0]).climbs, []);
  assert.deepEqual(route([100, 90, 80, 70, 60]).climbs, []);
  const { climbs, points } = route(Array.from({ length: 21 }, (_, i) => i * 2));
  assert.equal(climbs.length, 1);
  assert.equal(climbs[0].avg, 8);
  assert.equal(climbs[0].length, 500);
  assert.equal(points.at(-1).gain, 40);
});

test("every offline route decodes with finite grades and bounded climb indexes", () => {
  assert.ok(Object.keys(catalog).length >= 360);
  for (const data of Object.values(catalog)) {
    const { points, climbs, length } = decode(data);
    assert.ok(Math.abs(points.at(-1).distance - length) < 0.01);
    assert.ok(points.every((p) => Number.isFinite(p.grade)));
    assert.ok(climbs.every((c) => c.start < c.end && c.end < points.length));
  }
});

async function mount(id, settings = {}) {
  let channel, expire;
  const ipc = [];
  const ctx = new Proxy({}, { get: () => () => {} });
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
  return { dom, ipc, expire: () => expire(), send: (fix) => channel.onmessage({ data: { fix, slot: 2 } }) };
}

test("independent panels consume replay, clear unknown routes and expire without touching controls", async () => {
  const name = "Watts of the Wild";
  const { climbs, points } = decode(catalog[name]);
  const progress = (climbs[0].start + 2) / (points.length - 1);
  for (const id of [1, 2, 3]) {
    const { dom, ipc, send, expire } = await mount(id, { locked: true, climb: { avg: false, graph: false } });
    send({ name, progress, rate: 0.001 });
    assert.equal(dom.h1.textContent, name);
    assert.equal(dom.canvas.hidden, id === 3);
    assert.equal(dom.article.children.length, id === 3 ? 7 : 2);
    assert.ok(ipc.length && ipc.every((x) => x.action === "fit" && x.locked));
    send({ name: "<unavailable>", progress: 0.5 });
    assert.equal(dom.article.children.length, 0);
    assert.equal(dom.canvas.hidden, true);
    assert.equal(dom.footer.textContent, "Rota sem perfil local");
    expire();
    assert.equal(dom.h1.textContent, "Sem checkpoints recentes");
  }
});
