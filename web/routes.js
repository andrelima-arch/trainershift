// Read-only route HUD. No controls, trainer state or writes to the bridge.
(() => {
  const LICENSE =
    'MIT License\n\nCopyright (c) 2021 Andi Pätzold\n\nPermission is hereby granted, free of charge, to any person obtaining a copy\nof this software and associated documentation files (the "Software"), to deal\nin the Software without restriction, including without limitation the rights\nto use, copy, modify, merge, publish, distribute, sublicense, and/or sell\ncopies of the Software, and to permit persons to whom the Software is\nfurnished to do so, subject to the following conditions:\n\nThe above copyright notice and this permission notice shall be included in all\ncopies or substantial portions of the Software.\n\nTHE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR\nIMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,\nFITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE\nAUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER\nLIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,\nOUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE\nSOFTWARE.\n';
  const clamp = (x, min, max) => Math.max(min, Math.min(x, max));
  const key = "zwiftant-routes-v1";
  const names = ["map", "profile", "climb"];
  const labels = {
    map: ["Mapa", "Map"],
    profile: ["Altimetria", "Elevation"],
    climb: ["Subida", "Climb"],
    graph: ["Gráfico", "Chart"],
    done: ["Percorrido", "Distance"],
    left: ["Restante", "Remaining"],
    gain: ["Ganho acumulado", "Ascent"],
    ahead: ["Ganho restante", "Ascent left"],
    total: ["Ganho da rota", "Route ascent"],
    grade: ["Inclinação local", "Local grade"],
    avg: ["Média", "Average"],
    max: ["Máxima", "Maximum"],
    length: ["Extensão", "Length"],
    summit: ["Até o topo", "To summit"],
    rise: ["Desnível restante", "Ascent left"],
    eta: ["Tempo até o topo", "Time to summit"],
    next: ["Próxima subida", "Next climb"],
    size: ["Tamanho", "Size"],
    opacity: ["Opacidade", "Opacity"],
    zoom: ["Zoom", "Zoom"],
    title: ["Percurso · HUD", "Route · HUD"],
    live: ["Ao vivo", "Live"],
    replay: ["Reprodução", "Replay"],
    waiting: ["Aguardando rota no Zwift", "Waiting for a Zwift route"],
    missing: ["Rota sem perfil local", "No local route profile"],
    empty: ["Sem checkpoints recentes", "No recent checkpoints"],
    estimated: ["Estimativa", "Estimated"],
    modelled: ["Potência + checkpoints", "Power + checkpoints"],
    flat: ["Fora de subida", "Outside a climb"],
    next500: ["Próximos 500 m", "Next 500 m"],
    gear: ["Marcha sugerida", "Suggested gear"],
    now: ["agora", "now"],
    cadence: ["Cadência alvo", "Target cadence"],
    active: ["Subida atual", "Current climb"],
    lap: ["Volta", "Lap"],
    leadin: ["Lead-in até a largada", "Lead-in to the start"],
    approach: ["A caminho da rota", "Heading to the route"],
    joining: ["Entrando junto de outro ciclista", "Joining another rider"],
    off: ["Rota desligada · fora do percurso", "Route off · off course"],
    stopped: ["Sem checkpoint recente", "No recent checkpoint"],
    source: ["Fonte de posição", "Position source"],
    settings: ["Opções", "Options"],
    hint: [
      "Ative os painéis e abra o HUD. A rota é reconhecida ao ser escolhida no Zwift; posição e inclinações são estimadas.",
      "Enable panels and show the HUD. The route is recognised when chosen in Zwift; position and grades are estimated.",
    ],
  };
  const fields = {
    map: ["graph", "done", "left"],
    profile: ["graph", "gain", "ahead"],
    climb: ["graph", "grade", "next500", "gear", "avg", "max", "length", "summit", "rise", "eta", "next"],
  };
  const pt = () => localStorage.getItem("zwiftant-lang") === "pt";
  const tr = (id) => labels[id][pt() ? 0 : 1];
  function options() {
    let saved;
    try {
      saved = JSON.parse(localStorage.getItem(key));
    } catch {}
    return Object.fromEntries(
      names.map((id) => [
        id,
        {
          size: 100,
          opacity: 85,
          zoom: 1,
          cadence: 90,
          enabled: false,
          ...saved?.[id],
        },
      ]),
    );
  }

  // Catalog entry: [length m, base64 int16 x/y/z*10 triplets, routeHash, [[from m, to m, "c"|"s", name]]].
  function decode([length, encoded, id, marks = []]) {
    const bytes = Uint8Array.from(atob(encoded), (c) => c.charCodeAt(0));
    const view = new DataView(bytes.buffer);
    const points = Array.from({ length: bytes.length / 6 }, (_, i) => ({
      x: view.getInt16(i * 6, true),
      y: view.getInt16(i * 6 + 2, true),
      z: view.getInt16(i * 6 + 4, true) / 10,
    }));
    return { ...analyze(points, length, marks), id };
  }

  // Smooth elevation over ~75 m. Named KOMs from the catalog come first. Other
  // climbs need >=250 m, >=10 m gain and >=2% average; short flat spots are
  // bridged and a sustained crest ends them.
  function analyze(points, length, marks = []) {
    const last = points.length - 1,
      step = length / last;
    const height = (i) => points[clamp(i, 0, last)].z;
    const z = points.map((p, i) => (i && i < last ? (height(i - 1) + 2 * p.z + height(i + 1)) / 4 : p.z));
    let start = null,
      peak = 0,
      gain = 0;
    const found = [];
    for (let i = 0; i <= last; i++) {
      const a = Math.max(0, i - 2),
        b = Math.min(last, i + 2);
      const grade = (100 * (z[b] - z[a])) / ((b - a) * step);
      if (i) gain += Math.max(0, z[i] - z[i - 1]);
      Object.assign(points[i], { grade, gain, distance: i * step });
      if (start === null && grade >= 2) start = peak = i;
      if (start === null) continue;
      if (z[i] >= z[peak]) peak = i;
      if (i < last && (i - peak) * step < 125 && z[peak] - z[i] < 4) continue;
      const span = (peak - start) * step,
        rise = z[peak] - z[start];
      if (span >= 250 && rise >= 10 && rise / span >= 0.02) found.push({ start, end: peak });
      start = null;
    }
    const climb = ({ start, end, name }) => {
      const span = (end - start) * step;
      return {
        start,
        end,
        name,
        length: span,
        avg: (100 * (z[end] - z[start])) / span,
        max: Math.max(...points.slice(start, end + 1).map((p) => p.grade)),
      };
    };
    const named = marks
      .filter((m) => m[2] === "c")
      .map(([from, to, , name]) => ({
        start: clamp(Math.round(from / step), 0, last),
        end: clamp(Math.round(to / step), 0, last),
        name,
      }))
      .filter((c) => c.end > c.start && z[c.end] > z[c.start])
      .map(climb);
    const overlaps = (c) => named.some((n) => c.start < n.end && c.end > n.start);
    const climbs = [...named, ...found.filter((c) => !overlaps(c)).map(climb)].sort((a, b) => a.start - b.start);
    return { points, length, step, climbs };
  }

  function timeline(events) {
    let offset = 0;
    return events.map((p, i) => {
      if (i && p.time < events[i - 1].time - 43200) offset += 86400;
      return { ...p, time: p.time + offset };
    });
  }

  // Checkpoint 1 is the start line after the lead-in and the last checkpoint is
  // the finish, which is also checkpoint 1 of the next lap.
  function locate(events, time) {
    const seen = events.filter((e) => e.time <= time);
    const lastEvent = seen.at(-1);
    if (!lastEvent || lastEvent.kind === "end") return null;
    const r = seen.findLastIndex((e) => e.kind === "route");
    let route = r >= 0 ? seen[r] : null;
    const after = seen.slice(r + 1);
    // Checkpoints of another route with no route change logged: follow them.
    const latest = after.findLast((e) => e.kind === "checkpoint");
    if (latest && route && latest.name !== route.name) route = null;
    const name = route?.name ?? latest?.name;
    const checkpoints = after.filter((e) => e.kind === "checkpoint" && e.name === name);
    const p = checkpoints.at(-1);
    const stats = route?.length ? { length: route.length, lead: route.lead, ascent: route.ascent } : null;
    const base = { name, hash: route?.hash ?? null, stats };
    // A drop-in logs its LateJoin just before the route change it causes.
    const join = seen.findLast((e) => e.kind === "join");
    const joining = join && route && join.time >= route.time - 5 && (!p || p.time < join.time);
    const off = after.findLast((e) => e.kind === "off");
    const waiting = (phase, since) => ({
      ...base,
      phase,
      lap: joining ? join.lap : 1,
      index: 0,
      total: 0,
      progress: 0,
      rate: 0,
      stale: false,
      since: time - since,
    });
    if (off && (!p || p.time < off.time)) return name ? waiting("off", off.time) : null;
    // A drop-in names the checkpoint already passed: with the route's checkpoint
    // count the position is known at once, before the next checkpoint arrives.
    const total = route?.checkpoints;
    if (joining && join.index > 0 && total > 1 && join.index <= total) {
      const age = time - join.time;
      return {
        ...base,
        phase: "route",
        lap: join.lap ?? 1,
        index: join.index,
        total,
        progress: clamp((join.index - 1) / (total - 1), 0, 1),
        rate: 0,
        stale: age > 90,
        since: age,
      };
    }
    if (joining) return waiting("joining", join.time);
    if (!p) {
      if (!route) return null;
      return waiting(route.start === false ? "approach" : "leadin", route.time);
    }
    const age = time - p.time,
      stale = age > 90;
    if (stale && !route) return null;
    const prev = checkpoints.at(-2);
    const dt = prev && prev.lap === p.lap && prev.index + 1 === p.index ? p.time - prev.time : 0;
    const valid = !stale && dt >= 2 && dt <= 60;
    const moving = valid && age < 2 * dt;
    const gaps = Math.max(1, p.total - 1);
    const fraction = valid && p.index < p.total ? Math.min(age / dt, 0.98) : 0;
    return {
      ...base,
      phase: "route",
      lap: p.lap ?? 1,
      index: p.index,
      total: p.total,
      progress: clamp((p.index - 1 + fraction) / gaps, 0, 1),
      rate: moving ? 1 / (dt * gaps) : 0,
      stale,
      since: age,
    };
  }

  // Steady-state road speed (m/s) for a power, rider+bike mass and grade. The
  // absolute value is only a shape: checkpoints calibrate it (draft, CdA, bike).
  function speed(power, mass, grade) {
    const theta = Math.atan(grade / 100);
    const resist = 9.81 * mass * (0.004 * Math.cos(theta) + Math.sin(theta));
    const f = (v) => 0.5 * 1.2 * 0.3 * v ** 3 + resist * v - 0.975 * Math.max(0, power);
    let lo = 0.01,
      hi = 30;
    if (f(lo) >= 0) return 0;
    for (let i = 0; i < 50; i++) {
      const mid = (lo + hi) / 2;
      if (f(mid) < 0) lo = mid;
      else hi = mid;
    }
    return lo;
  }

  // Live refinement between checkpoints: integrate the power model, scaled by a
  // factor learned from the real spacing of consecutive checkpoints, and never
  // run past the next checkpoint before Zwift reports it.
  function createTracker() {
    let last = null,
      model = 0,
      k = 1,
      power = null;
    return function update(fix, ride, route, time) {
      if (!fix) {
        last = null;
        return fix;
      }
      const id = `${fix.hash ?? fix.name}|${fix.phase}|${fix.lap}|${fix.index}`;
      const dt = last ? clamp(time - last.time, 0, 2) : 0;
      if (!last || id !== last.id) {
        const consecutive =
          last &&
          last.phase === "route" &&
          fix.phase === "route" &&
          last.name === fix.name &&
          fix.lap === last.lap &&
          fix.index === last.index + 1;
        const length = route?.length ?? fix.stats?.length;
        if (consecutive && length && model > 20) k = clamp(0.7 * k + (0.3 * length) / (fix.total - 1) / model, 0.5, 2);
        else if (!last || last.name !== fix.name) k = 1;
        model = 0;
      }
      last = { id, time, name: fix.name, phase: fix.phase, lap: fix.lap, index: fix.index, total: fix.total };
      const watts = Number(ride?.power);
      if (!Number.isFinite(watts) || !(ride?.mass > 0)) return fix;
      power = power === null ? watts : power + (watts - power) * Math.min(1, dt / 5);
      const out = { ...fix, k, power };
      if (fix.phase === "leadin") {
        model += speed(watts, ride.mass, 0) * dt;
        if (fix.stats?.lead) out.leadLeft = Math.max(0, fix.stats.lead - k * model);
        return out;
      }
      const length = route?.length ?? fix.stats?.length;
      if (!length || fix.stale || fix.total < 2) return out;
      const spacing = length / (fix.total - 1),
        start = (fix.index - 1) * spacing;
      const grade = route
        ? route.points[clamp(Math.round((start + k * model) / route.step), 0, route.points.length - 1)].grade
        : 0;
      const v = speed(watts, ride.mass, grade);
      model += v * dt;
      if (fix.index >= fix.total) return out;
      out.progress = clamp((start + Math.min(k * model, 0.98 * spacing)) / length, 0, 1);
      out.rate = (k * v) / length;
      out.modelled = true;
      return out;
    };
  }

  // Same table and wheel as src/physics.rs (checked by scripts/test-routes.mjs).
  const GEARS = [
    0.75, 0.87, 0.99, 1.11, 1.23, 1.38, 1.53, 1.68, 1.86, 2.04, 2.22, 2.4, 2.61, 2.82, 3.03, 3.24, 3.49, 3.74, 3.99,
    4.24, 4.54, 4.84, 5.14, 5.49,
  ];
  const WHEEL_M = 2.105;

  // Points and average grade from `index` to `metres` ahead (clamped to the finish).
  function ahead(route, index, metres = 500) {
    const last = route.points.length - 1,
      from = clamp(index, 0, last),
      to = clamp(from + Math.round(metres / route.step), 0, last);
    if (to <= from) return null;
    return { from, to, avg: (100 * (route.points[to].z - route.points[from].z)) / ((to - from) * route.step) };
  }

  // Virtual gear (1-24) that holds `cadence` rpm at the speed the rider's power
  // gives on the next ~200 m; null without power data.
  function suggestGear(route, index, fix, cadence = 90) {
    const span = ahead(route, index, 200);
    if (!span || !(fix?.power > 0) || !(fix.mass > 0) || !(cadence > 0)) return null;
    const v = (fix.k ?? 1) * speed(fix.power, fix.mass, span.avg);
    if (v < 1) return null;
    const ratio = v / ((cadence / 60) * WHEEL_M);
    let best = 0;
    GEARS.forEach((r, i) => {
      if (Math.abs(r - ratio) < Math.abs(GEARS[best] - ratio)) best = i;
    });
    return best + 1;
  }

  // Seconds to cover route points [from, to] at a steady power, or null.
  function climbTime(route, from, to, fix) {
    if (!(fix?.power > 0) || !(fix.mass > 0)) return null;
    let t = 0;
    for (let i = Math.max(from, 0); i < to; i++) {
      const v = (fix.k ?? 1) * speed(fix.power, fix.mass, route.points[i].grade);
      if (v < 0.5) return null;
      t += route.step / v;
    }
    return Math.round(t);
  }

  if (typeof module !== "undefined") {
    module.exports = {
      analyze,
      decode,
      timeline,
      locate,
      speed,
      createTracker,
      climbTime,
      ahead,
      suggestGear,
      GEARS,
      WHEEL_M,
    };
    return;
  }

  let catalogPromise;
  const decoded = new Map();
  function catalog() {
    catalogPromise ??= fetch("/routes.json")
      .then((r) => r.json())
      .then((data) => {
        const byHash = new Map(Object.entries(data).map(([name, entry]) => [entry[2], name]));
        return { data, byHash };
      });
    return catalogPromise;
  }
  // Zwift's routeHash is the catalog id; the name is the fallback.
  function routeFor(cat, fix) {
    const name =
      (fix.hash != null && cat.byHash.get(fix.hash)) || (Object.hasOwn(cat.data, fix.name) ? fix.name : null);
    if (!name) return null;
    if (!decoded.has(name)) decoded.set(name, decode(cat.data[name]));
    return decoded.get(name);
  }

  const channel = new BroadcastChannel("trainershift-route");
  if (window.trainerShiftDesktop && document.getElementById("hudSettings")) {
    const host = document.createElement("div");
    host.className = "settings-section";
    document.getElementById("hudSettings").after(host);
    const prefs = options();
    let slot = 0,
      replay = null,
      started = 0,
      generation = 0,
      timer;
    const mask = () => names.reduce((m, id, i) => m | (prefs[id].enabled ? 1 << i : 0), 0);
    function save() {
      localStorage.setItem(key, JSON.stringify(prefs));
      window.ipc.postMessage("hud:panels:" + mask());
    }
    function settings() {
      const expanded = [...host.querySelectorAll("details")].map((d) => d.open);
      host.innerHTML = `<div class="settings-section-head"><span class="micro-label">${tr("title")}</span></div>
        <div style="font-size:12px">${tr("hint")}</div>
        <details style="font-size:11px"><summary>zwift-data 2.2.1 · MIT</summary><div style="white-space:pre-wrap"></div></details>
        <label class="hud-options">${tr("source")} <select style="padding:5px;border-radius:8px">
        <option value="0">${tr("live")}</option>
        ${Array.from({ length: 9 }, (_, i) => `<option value="${i + 1}">${tr("replay")} · Log ${i + 1} · 10×</option>`).join("")}</select></label>`;
      host.querySelector("details div").textContent = LICENSE;
      const source = host.querySelector("select");
      source.value = slot;
      source.onchange = () => {
        slot = Number(source.value);
        replay = null;
        window.updateRouteHud();
      };
      names.forEach((id, i) => {
        const item = document.createElement("div"),
          o = prefs[id];
        const checkbox = (f) =>
          `<label><input type="checkbox" data-field="${f}" ${o[f] !== false ? "checked" : ""}>${tr(f === "enabled" ? id : f)}</label>`;
        const slider = (f, min, max, step) =>
          `<label>${tr(f)} <input type="range" min="${min}" max="${max}" step="${step}" value="${o[f]}" data-field="${f}"></label>`;
        item.innerHTML = `<div class="hud-options">${checkbox("enabled")}</div>
          <details style="font-size:13px;margin-top:5px" ${expanded[i + 1] ? "open" : ""}><summary style="cursor:pointer">${tr("settings")} · ${tr(id)}</summary>
          <div class="hud-options" style="padding-top:10px">${fields[id].map(checkbox).join("")}
          ${slider("size", 75, 125, 5)}${slider("opacity", 0, 100, 5)}${id === "map" ? slider("zoom", 1, 6, 1) : ""}${id === "climb" ? slider("cadence", 70, 110, 5) : ""}</div></details>`;
        item.oninput = ({ target }) => {
          const f = target.dataset.field;
          o[f] = target.type === "range" ? Number(target.value) : target.checked;
          if (!fields[id].some((k) => o[k] !== false)) target.checked = o[f] = true;
          save();
        };
        host.append(item);
      });
    }
    new MutationObserver(settings).observe(document.documentElement, {
      attributes: true,
      attributeFilter: ["lang"],
    });
    settings();

    // Live rider data for the power model. Replay never feeds the bridge or uses it.
    function rider() {
      const s = window.trainerShiftState,
        t = s?.telemetry;
      if (!s?.devices?.trainer_connected || !t) return null;
      return {
        power: t.power_watts,
        mass: (t.rider_weight_kg || 75) + (t.bike_weight_kg || 8),
        gear: t.virtual_gear >= 1 && t.virtual_gear <= 24 ? t.virtual_gear : null,
      };
    }

    // One polling loop shared by every visible window. Replay never feeds the bridge.
    const track = createTracker();
    window.updateRouteHud = () => {
      clearTimeout(timer);
      const token = ++generation;
      if (!window.routeHudVisible || !mask()) return;
      async function tick() {
        let fix = null;
        try {
          if (slot && !replay) {
            const log = await (await fetch("/api/route-log/" + slot, { cache: "no-store" })).json();
            if (token !== generation) return;
            replay = timeline(log.events);
            started = performance.now();
          }
          if (slot && replay.length) {
            const duration = replay.at(-1).time - replay[0].time + 10;
            fix = locate(replay, replay[0].time + (((performance.now() - started) / 100) % duration));
          } else if (!slot) {
            const log = await (await fetch("/api/route-log/0", { cache: "no-store" })).json();
            const now = new Date(),
              list = timeline(log.events);
            let time = now.getHours() * 3600 + now.getMinutes() * 60 + now.getSeconds() + now.getMilliseconds() / 1000;
            while (list.length && time < list.at(-1).time - 43200) time += 86400;
            if (Math.abs(now.getTime() / 1000 - log.modified) < 120) fix = locate(list, time);
            const ride = rider();
            const route = fix && ride ? routeFor(await catalog(), fix) : null;
            if (token !== generation) return;
            fix = track(fix, ride, route, performance.now() / 1000);
            if (fix && ride) Object.assign(fix, { mass: ride.mass, gear: ride.gear });
          }
        } catch {
          /* A missing or rotated log clears the previous estimate. */
        }
        if (token !== generation) return;
        channel.postMessage({ fix, slot });
        timer = setTimeout(tick, slot ? 250 : 500);
      }
      tick();
    };
    save();
    return;
  }

  const id = names[Number(new URLSearchParams(location.search).get("id")) - 1];
  if (!id) return;
  const $ = (selector) => document.querySelector(selector);
  const main = $("main"),
    canvas = $("canvas");
  let cat, route, fix, slot, locked, lastFit;
  function resize() {
    const size = main.getBoundingClientRect();
    const message = JSON.stringify({
      action: "fit",
      width: Math.ceil(size.width),
      height: Math.ceil(size.height),
      locked,
    });
    if (lastFit !== message) window.ipc?.postMessage(message);
    lastFit = message;
  }
  main.onmousedown = (e) => {
    if (!locked && e.button === 0) {
      e.preventDefault();
      window.ipc?.postMessage(JSON.stringify({ action: "drag" }));
    }
  };

  const color = (g) => (g < 0 ? "#4ab7ff" : g < 3 ? "#44e5c1" : g < 6 ? "#ffdb65" : g < 9 ? "#ff9348" : "#ff586e");
  function draw(points, index, zoom, climbs = [], minRise = 1) {
    const w = 560,
      h = id === "map" ? 316 : 156,
      pad = 18;
    canvas.width = w;
    canvas.height = h;
    const ctx = canvas.getContext("2d");
    const xs = points.map((p) => (id === "map" ? p.x : p.distance)),
      ys = points.map((p) => (id === "map" ? p.y : -p.z));
    const x0 = Math.min(...xs),
      dx = Math.max(1, Math.max(...xs) - x0);
    // A short flat preview keeps a minimum height range so 1% does not look like a wall.
    const rise = Math.max(...ys) - Math.min(...ys),
      dy = Math.max(1, minRise, rise),
      y0 = Math.min(...ys) - (dy - Math.max(1, rise));
    const scale = Math.min((w - 2 * pad) / dx, (h - 2 * pad) / dy) * zoom;
    const x = (i) =>
      id === "map"
        ? w / 2 + (xs[i] - (zoom > 1 ? xs[index] : x0 + dx / 2)) * scale
        : pad + ((xs[i] - x0) * (w - 2 * pad)) / dx;
    const y = (i) =>
      id === "map"
        ? h / 2 + (ys[i] - (zoom > 1 ? ys[index] : y0 + dy / 2)) * scale
        : pad + ((ys[i] - y0) * (h - 2 * pad)) / dy;
    ctx.lineCap = "round";
    if (id === "map") {
      for (const end of [points.length - 1, index]) {
        ctx.beginPath();
        for (let i = 0; i <= end; i++) ctx.lineTo(x(i), y(i));
        ctx.strokeStyle = end === index ? "#46e5ce" : "#869cb7";
        ctx.lineWidth = 6;
        ctx.stroke();
      }
      const j = Math.min(index + 1, points.length - 1),
        k = Math.max(0, index - 1);
      ctx.translate(x(index), y(index));
      ctx.rotate(Math.atan2(y(j) - y(k), x(j) - x(k)));
      ctx.beginPath();
      ctx.moveTo(16, 0);
      ctx.lineTo(-10, 10);
      ctx.lineTo(-5, 0);
      ctx.lineTo(-10, -10);
      ctx.closePath();
      ctx.fillStyle = "#fff";
      ctx.strokeStyle = "#071827";
      ctx.lineWidth = 4;
      ctx.stroke();
      ctx.fill();
    } else {
      // Named climbs: a light band and their name above the profile.
      ctx.font = "600 17px Segoe UI";
      for (const c of climbs) {
        ctx.fillStyle = "#ffffff14";
        ctx.fillRect(x(c.start), 0, x(c.end) - x(c.start), h);
        if (c.name) {
          ctx.fillStyle = "#ffffffb0";
          ctx.fillText(c.name, clamp(x(c.start) + 3, 2, w - ctx.measureText(c.name).width - 2), 16);
        }
      }
      for (let i = 1; i < points.length; i++) {
        ctx.fillStyle = color(points[i].grade);
        ctx.globalAlpha = i < index ? 0.42 : 0.9;
        ctx.beginPath();
        ctx.moveTo(x(i - 1), h - 6);
        ctx.lineTo(x(i - 1), y(i - 1));
        ctx.lineTo(x(i) + 0.5, y(i));
        ctx.lineTo(x(i) + 0.5, h - 6);
        ctx.fill();
      }
      ctx.globalAlpha = 1;
      ctx.strokeStyle = "#fff";
      ctx.lineWidth = 3;
      ctx.beginPath();
      ctx.moveTo(x(index), 5);
      ctx.lineTo(x(index), h);
      ctx.stroke();
      ctx.fillStyle = "#fff";
      ctx.beginPath();
      ctx.arc(x(index), y(index), 7, 0, 2 * Math.PI);
      ctx.fill();
    }
  }

  function render() {
    const o = options()[id];
    try {
      locked = JSON.parse(localStorage.getItem("zwiftant-hud"))?.locked === true;
    } catch {
      locked = false;
    }
    main.style.zoom = o.size / 100;
    main.style.setProperty("--opacity", o.opacity + "%");
    const num = (x, d) => x.toFixed(d).replace(".", pt() ? "," : ".");
    const meters = (x) => Math.round(x) + " m";
    const km = (x) => (x < 1000 ? meters(x) : num(x / 1000, 2) + " km");
    const pct = (x) => num(x, 1) + "%";
    const clock = (s) => Math.floor(s / 60) + ":" + String(s % 60).padStart(2, "0");
    $("header span").textContent = tr(id);
    $("small").textContent = slot
      ? tr("replay") + " · 10×"
      : [fix?.lap > 1 ? `${tr("lap")} ${fix.lap}` : "", tr(fix?.modelled ? "modelled" : "estimated")]
          .filter(Boolean)
          .join(" · ");
    $("h1").textContent = fix?.name || tr(slot ? "empty" : "waiting");
    $("article").replaceChildren();
    canvas.hidden = true;
    $("footer").textContent = "";
    route = fix && cat ? routeFor(cat, fix) : null;
    const cells = (values) => {
      for (const f of fields[id]) {
        if (o[f] === false || values[f] === undefined) continue;
        const cell = document.createElement("div"),
          value = document.createElement("b");
        cell.textContent = tr(f);
        value.textContent = values[f];
        if (f === "grade" && values.gradeColor !== undefined) value.style.color = color(values.gradeColor);
        cell.append(value);
        $("article").append(cell);
      }
    };
    if (!fix) return resize();
    if (fix.phase !== "route") {
      const lead = fix.phase === "leadin" ? (fix.leadLeft ?? fix.stats?.lead) : null;
      $("footer").textContent = tr(fix.phase) + (lead ? " · " + km(lead) : "");
      return resize();
    }
    if (fix.stale) $("footer").textContent = tr("stopped");
    if (!route) {
      // Not in the offline catalog: Zwift's own route stats still give totals.
      const length = fix.stats?.length;
      if (length) {
        const distance = length * fix.progress;
        cells({ done: km(distance), left: km(length - distance), gain: undefined, ahead: undefined });
        if (id === "profile" && fix.stats.ascent != null) {
          const cell = document.createElement("div"),
            value = document.createElement("b");
          cell.textContent = tr("total");
          value.textContent = meters(fix.stats.ascent);
          cell.append(value);
          $("article").append(cell);
        }
      }
      if (cat) $("footer").textContent = tr("missing");
      return resize();
    }
    const { points, length, step, climbs } = route;
    const distance = length * fix.progress,
      index = clamp(Math.round(distance / step), 0, points.length - 1),
      p = points[index];
    const active = climbs.find((c) => distance >= c.start * step && distance < c.end * step);
    const next = climbs.find((c) => c.start * step > distance);
    const soon = ahead(route, index);
    const gear = suggestGear(route, index, fix, o.cadence);
    const values = {
      next500: soon ? pct(soon.avg) : undefined,
      gear: gear === null ? "—" : gear + (fix.gear ? ` · ${tr("now")} ${fix.gear}` : ""),
      done: km(distance),
      left: km(length - distance),
      gain: meters(p.gain),
      ahead: meters(points.at(-1).gain - p.gain),
      grade: pct(p.grade),
      gradeColor: p.grade,
      next: next ? (next.name ? next.name + " · " : "") + km(next.start * step - distance) : "—",
    };
    if (active) {
      const left = active.end * step - distance;
      const modelled = climbTime(route, index, active.end, fix);
      const seconds = modelled ?? (fix.rate ? Math.round(left / (fix.rate * length)) : null);
      Object.assign(values, {
        avg: pct(active.avg),
        max: pct(active.max),
        length: km(active.length),
        summit: km(left),
        rise: meters(points[active.end].gain - p.gain),
        eta: seconds === null ? "—" : clock(seconds),
      });
    }
    if (id === "climb" && !fix.stale)
      $("footer").textContent = active ? active.name || tr("active") : `${tr("flat")} · ${tr("next500")}`;
    if (o.graph !== false && (id !== "climb" || active || soon)) {
      canvas.hidden = false;
      if (id === "climb" && active) draw(points.slice(active.start, active.end + 1), index - active.start, 1);
      else if (id === "climb") draw(points.slice(soon.from, soon.to + 1), 0, 1, [], 25);
      else draw(points, index, o.zoom, id === "profile" ? climbs.filter((c) => c.name) : []);
    }
    cells(values);
    resize();
  }
  let expiry;
  channel.onmessage = (event) => {
    ({ fix, slot } = event.data);
    clearTimeout(expiry);
    expiry = setTimeout(() => {
      fix = null;
      render();
    }, 6000);
    render();
  };
  window.addEventListener("storage", render);
  render();
  catalog().then((data) => {
    cat = data;
    render();
  });
})();
