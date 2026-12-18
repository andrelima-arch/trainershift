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
    waiting: ["Aguardando checkpoint", "Waiting for checkpoint"],
    missing: ["Rota sem perfil local", "No local route profile"],
    empty: ["Sem checkpoints recentes", "No recent checkpoints"],
    estimated: ["Estimativa por volta", "Estimated per lap"],
    flat: ["Fora de subida", "Outside a climb"],
    active: ["Subida atual", "Current climb"],
    source: ["Fonte de posição", "Position source"],
    settings: ["Opções", "Options"],
    hint: [
      "Ative os painéis e abra o HUD. Posições e inclinações são estimadas.",
      "Enable panels and show the HUD. Position and grades are estimated.",
    ],
  };
  const fields = {
    map: ["graph", "done", "left"],
    profile: ["graph", "gain", "ahead"],
    climb: ["graph", "grade", "avg", "max", "length", "summit", "rise", "eta", "next"],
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
          enabled: false,
          ...saved?.[id],
        },
      ]),
    );
  }

  function decode([length, encoded]) {
    const bytes = Uint8Array.from(atob(encoded), (c) => c.charCodeAt(0));
    const view = new DataView(bytes.buffer);
    const points = Array.from({ length: bytes.length / 6 }, (_, i) => ({
      x: view.getInt16(i * 6, true),
      y: view.getInt16(i * 6 + 2, true),
      z: view.getInt16(i * 6 + 4, true) / 10,
    }));
    return analyze(points, length);
  }

  // Smooth elevation over ~75 m. A climb needs >=250 m, >=10 m gain and
  // >=2% average. Bridge short flat spots, stop at a sustained crest.
  function analyze(points, length) {
    const last = points.length - 1,
      step = length / last;
    const height = (i) => points[clamp(i, 0, last)].z;
    const z = points.map((p, i) => (i && i < last ? (height(i - 1) + 2 * p.z + height(i + 1)) / 4 : p.z));
    let start = null,
      peak = 0,
      gain = 0;
    const climbs = [];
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
      if (span >= 250 && rise >= 10 && rise / span >= 0.02) {
        climbs.push({
          start,
          end: peak,
          length: span,
          avg: (100 * rise) / span,
          max: Math.max(...points.slice(start, peak + 1).map((p) => p.grade)),
        });
      }
      start = null;
    }
    return { points, length, step, climbs };
  }

  function timeline(points) {
    let offset = 0;
    return points.map((p, i) => {
      if (i && p.time < points[i - 1].time - 43200) offset += 86400;
      return { ...p, time: p.time + offset };
    });
  }

  function locate(points, time) {
    const i = points.findLastIndex((p) => p.time <= time);
    if (i < 0) return null;
    const p = points[i],
      prev = points[i - 1],
      age = time - p.time;
    if (age > 90 || !p.total || p.index > p.total) return null;
    const dt =
      prev && prev.name === p.name && prev.total === p.total && prev.index + 1 === p.index
        ? p.time - prev.time
        : 0;
    const valid = dt >= 2 && dt <= 60;
    const moving = valid && age < 2 * dt;
    const fraction = valid ? Math.min(age / dt, 0.98) : 0;
    return {
      name: p.name,
      progress: clamp((p.index + fraction) / p.total, 0, 1),
      rate: moving ? 1 / (dt * p.total) : 0,
    };
  }

  if (typeof module !== "undefined") {
    module.exports = { analyze, decode, timeline, locate };
    return;
  }

  const channel = new BroadcastChannel("zwiftant-route");
  if (window.zwiftAntDesktop) {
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
          ${slider("size", 75, 125, 5)}${slider("opacity", 0, 100, 5)}${id === "map" ? slider("zoom", 1, 6, 1) : ""}</div></details>`;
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

    // One polling loop shared by every visible window. Replay never feeds the bridge.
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
            replay = timeline(log.points);
            started = performance.now();
          }
          if (slot && replay.length) {
            const duration = replay.at(-1).time - replay[0].time + 10;
            fix = locate(replay, replay[0].time + (((performance.now() - started) / 100) % duration));
          } else if (!slot) {
            const log = await (await fetch("/api/route-log/0", { cache: "no-store" })).json();
            const now = new Date(),
              list = timeline(log.points);
            let time = now.getHours() * 3600 + now.getMinutes() * 60 + now.getSeconds();
            while (list.length && time < list.at(-1).time - 43200) time += 86400;
            if (Math.abs(now.getTime() / 1000 - log.modified) < 120) fix = locate(list, time);
          }
        } catch {
          /* A missing or rotated log clears the previous estimate. */
        }
        if (token !== generation) return;
        channel.postMessage({ fix, slot });
        timer = setTimeout(tick, slot ? 250 : 1000);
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
  let catalog, route, current, fix, slot, locked, lastFit;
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

  const color = (g) =>
    g < 0 ? "#4ab7ff" : g < 3 ? "#44e5c1" : g < 6 ? "#ffdb65" : g < 9 ? "#ff9348" : "#ff586e";
  function draw(points, index, zoom) {
    const w = 560,
      h = id === "map" ? 316 : 156,
      pad = 18;
    canvas.width = w;
    canvas.height = h;
    const ctx = canvas.getContext("2d");
    const xs = points.map((p) => (id === "map" ? p.x : p.distance)),
      ys = points.map((p) => (id === "map" ? p.y : -p.z));
    const x0 = Math.min(...xs),
      y0 = Math.min(...ys);
    const dx = Math.max(1, Math.max(...xs) - x0),
      dy = Math.max(1, Math.max(...ys) - y0);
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
    $("header span").textContent = tr(id);
    $("small").textContent = slot ? tr("replay") + " · 10×" : tr("estimated");
    $("h1").textContent = fix?.name || tr(slot ? "empty" : "waiting");
    $("article").replaceChildren();
    canvas.hidden = true;
    $("footer").textContent = "";
    if (fix && catalog && current !== fix.name) {
      current = fix.name;
      route = Object.hasOwn(catalog, current) ? decode(catalog[current]) : null;
    }
    if (!fix || !catalog || !route) {
      if (fix && catalog) $("footer").textContent = tr("missing");
      resize();
      return;
    }
    const { points, length, step, climbs } = route;
    const distance = length * fix.progress,
      index = Math.round(distance / step),
      p = points[index];
    const active = climbs.find((c) => distance >= c.start * step && distance < c.end * step);
    const next = climbs.find((c) => c.start * step > distance);
    const num = (x, d) => x.toFixed(d).replace(".", pt() ? "," : ".");
    const meters = (x) => Math.round(x) + " m";
    const km = (x) => (x < 1000 ? meters(x) : num(x / 1000, 2) + " km");
    const pct = (x) => num(x, 1) + "%";
    const values = {
      done: km(distance),
      left: km(length - distance),
      gain: meters(p.gain),
      ahead: meters(points.at(-1).gain - p.gain),
      grade: pct(p.grade),
      next: next ? km(next.start * step - distance) : "—",
    };
    if (active) {
      const left = active.end * step - distance;
      const seconds = fix.rate ? Math.round(left / (fix.rate * length)) : null;
      Object.assign(values, {
        avg: pct(active.avg),
        max: pct(active.max),
        length: km(active.length),
        summit: km(left),
        rise: meters(points[active.end].gain - p.gain),
        eta: seconds === null ? "—" : Math.floor(seconds / 60) + ":" + String(seconds % 60).padStart(2, "0"),
      });
    }
    if (id === "climb") $("footer").textContent = tr(active ? "active" : "flat");
    if (o.graph !== false && (id !== "climb" || active)) {
      canvas.hidden = false;
      if (id === "climb") draw(points.slice(active.start, active.end + 1), index - active.start, 1);
      else draw(points, index, o.zoom);
    }
    for (const f of fields[id]) {
      if (o[f] === false || values[f] === undefined) continue;
      const cell = document.createElement("div"),
        value = document.createElement("b");
      cell.textContent = tr(f);
      value.textContent = values[f];
      if (f === "grade") value.style.color = color(p.grade);
      cell.append(value);
      $("article").append(cell);
    }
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
  fetch("/routes.json")
    .then((r) => r.json())
    .then((data) => {
      catalog = data;
      render();
    });
})();
