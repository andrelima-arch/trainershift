// npm install --prefix target/route-tools --ignore-scripts zwift-data@2.2.1
// node scripts/build-routes.mjs (only for refreshing the committed offline catalog)
import { createRequire } from "node:module";
import { copyFileSync, writeFileSync } from "node:fs";
const require = createRequire(import.meta.url);
const pkg = "../target/route-tools/node_modules/zwift-data/";
if (require(pkg + "package.json").version !== "2.2.1") throw Error("Unexpected zwift-data version");
const streams = require(pkg + "lib/streams").routes;
const segments = Object.fromEntries(require(pkg + "lib").segments.map((s) => [s.slug, s]));
const catalog = {};
for (const route of require(pkg + "lib").routes) {
  const stream = streams[route.slug];
  if (!stream) continue;
  const { distance, latlng, altitude } = stream;
  const end = distance.at(-1);
  const length = Math.round(route.distance * 1000);
  if (end < length * 0.95 || !length) continue;
  // Some streams include the lead-in. Keep only the measured route.
  const lead = route.leadInDistance * 1000;
  const start = lead > 0 && Math.abs(end - length - lead) < Math.abs(end - length) ? lead : 0;
  if (Math.abs(end - start - length) > length * 0.05) continue;
  const count = Math.ceil(length / 25);
  const data = Buffer.alloc((count + 1) * 6);
  const [lat, lon] = latlng[0];
  const scale = 111195 * Math.cos((lat * Math.PI) / 180);
  let i = 1;
  for (let n = 0; n <= count; n++) {
    const at = start + ((end - start) * n) / count;
    while (i < distance.length - 1 && distance[i] < at) i++;
    const f = Math.max(0, Math.min(1, (at - distance[i - 1]) / (distance[i] - distance[i - 1] || 1)));
    const mix = (a, b) => a + (b - a) * f;
    const x = (mix(latlng[i - 1][1], latlng[i][1]) - lon) * scale;
    const y = (lat - mix(latlng[i - 1][0], latlng[i][0])) * 111195;
    const z = mix(altitude[i - 1], altitude[i]);
    if (![x, y, z].every(Number.isFinite)) throw Error(route.name);
    data.writeInt16LE(Math.round(x), n * 6);
    data.writeInt16LE(Math.round(y), n * 6 + 2);
    data.writeInt16LE(Math.round(z * 10), n * 6 + 4);
  }
  // Named KOMs and sprints, in metres from the start line (after the lead-in).
  const marks = (route.segmentsOnRoute ?? [])
    .map(({ from, to, segment }) => [Math.round(from * 1000), Math.round(to * 1000), segments[segment]])
    .filter(([from, to, s]) => s && (s.type === "climb" || s.type === "sprint") && from >= 0 && to > from && to <= length + 50)
    .map(([from, to, s]) => [from, Math.min(to, length), s.type === "climb" ? "c" : "s", s.name]);
  catalog[route.name] = [length, data.toString("base64"), route.id, marks];
}
writeFileSync("web/routes.json", JSON.stringify(catalog, null, 1) + "\n");
copyFileSync(require.resolve(pkg + "LICENSE"), "web/zwift-data.LICENSE");
console.log(Object.keys(catalog).length, "routes");
