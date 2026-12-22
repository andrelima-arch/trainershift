// Regenerates the README screenshots in docs/images from the simulated preview
// (no trainer, dongle or Zwift needed) using headless Chrome or Edge.
//
//   node scripts/build-pages.mjs          # refresh _site/demo first
//   node scripts/capture-docs.mjs         # all images
//   node scripts/capture-docs.mjs hud,signal
//
// Sets: cockpit, step1, step3, signal (Logs tab) and hud (HUD bar + route panels).
// Set TRAINERSHIFT_BROWSER to use a specific chrome.exe / msedge.exe.
import { spawn } from "node:child_process";
import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import http from "node:http";
import os from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";

const ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const OUT = path.join(ROOT, "docs", "images");
const ONLY = process.argv[2];

function browser() {
  const candidates = [
    process.env.TRAINERSHIFT_BROWSER,
    "C:/Program Files/Google/Chrome/Application/chrome.exe",
    "C:/Program Files (x86)/Google/Chrome/Application/chrome.exe",
    "C:/Program Files (x86)/Microsoft/Edge/Application/msedge.exe",
    "C:/Program Files/Microsoft/Edge/Application/msedge.exe",
  ];
  const found = candidates.find((c) => c && existsSync(c));
  if (!found) throw new Error("Chrome or Edge not found; set TRAINERSHIFT_BROWSER");
  return found;
}

// Static files: the built preview (_site) on one port, the raw web/ folder (HUD, route panels) on another.
const TYPES = { ".html": "text/html", ".js": "text/javascript", ".css": "text/css", ".json": "application/json", ".svg": "image/svg+xml", ".png": "image/png" };
function serve(dir) {
  const server = http.createServer((req, res) => {
    const file = path.join(dir, decodeURIComponent(new URL(req.url, "http://x").pathname));
    if (!file.startsWith(dir) || !existsSync(file)) return res.writeHead(404).end();
    res.writeHead(200, { "content-type": TYPES[path.extname(file)] ?? "application/octet-stream" });
    res.end(readFileSync(file));
  });
  return new Promise((resolve) => server.listen(0, "127.0.0.1", () => resolve(server)));
}
if (!existsSync(path.join(ROOT, "_site", "demo", "index.html"))) throw new Error("run node scripts/build-pages.mjs first");
const site = await serve(path.join(ROOT, "_site"));
const web = await serve(path.join(ROOT, "web"));
const DEMO = `http://127.0.0.1:${site.address().port}/demo/index.html`;
const WEB = `http://127.0.0.1:${web.address().port}`;
const PORT = 9339;

async function launch(profileDir) {
  mkdirSync(profileDir, { recursive: true });
  const proc = spawn(browser(), [
    "--headless=new", `--remote-debugging-port=${PORT}`, `--user-data-dir=${profileDir}`,
    "--no-first-run", "--hide-scrollbars", "--force-color-profile=srgb", "--font-render-hinting=none",
    "about:blank",
  ], { stdio: "ignore" });
  for (let i = 0; i < 50; i++) {
    try {
      await (await fetch(`http://127.0.0.1:${PORT}/json/version`)).json();
      return proc;
    } catch { await sleep(200); }
  }
  throw new Error("chrome did not start");
}

const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

async function page() {
  const target = await (await fetch(`http://127.0.0.1:${PORT}/json/new?about:blank`, { method: "PUT" })).json();
  const ws = new WebSocket(target.webSocketDebuggerUrl);
  await new Promise((r, j) => { ws.onopen = r; ws.onerror = j; });
  let id = 0;
  const pending = new Map();
  const listeners = [];
  ws.onmessage = (e) => {
    const msg = JSON.parse(e.data);
    if (msg.id && pending.has(msg.id)) {
      const { resolve, reject } = pending.get(msg.id);
      pending.delete(msg.id);
      msg.error ? reject(new Error(JSON.stringify(msg.error))) : resolve(msg.result);
    } else if (msg.method) listeners.forEach((l) => l(msg));
  };
  const send = (method, params = {}) => new Promise((resolve, reject) => {
    const n = ++id;
    pending.set(n, { resolve, reject });
    ws.send(JSON.stringify({ id: n, method, params }));
  });
  await send("Page.enable");
  await send("Runtime.enable");
  listeners.push((m) => {
    if (m.method === "Runtime.exceptionThrown") console.error("page error:", m.params.exceptionDetails.exception?.description ?? m.params.exceptionDetails.text);
  });
  const api = {
    send,
    async viewport(width, height, scale = 1, dark = false) {
      await send("Emulation.setDeviceMetricsOverride", { width, height, deviceScaleFactor: scale, mobile: false });
      await send("Emulation.setEmulatedMedia", { features: [{ name: "prefers-color-scheme", value: dark ? "dark" : "light" }] });
    },
    async init(source) { await send("Page.addScriptToEvaluateOnNewDocument", { source }); },
    async goto(url) {
      const loaded = new Promise((r) => listeners.push((m) => m.method === "Page.loadEventFired" && r()));
      await send("Page.navigate", { url });
      await loaded;
    },
    async eval(expression) {
      const res = await send("Runtime.evaluate", { expression, awaitPromise: true, returnByValue: true });
      if (res.exceptionDetails) throw new Error(res.exceptionDetails.exception?.description ?? res.exceptionDetails.text);
      return res.result.value;
    },
    async shot(file, clip) {
      const params = { format: "png", captureBeyondViewport: false };
      if (clip) params.clip = { ...clip, scale: 1 };
      const { data } = await send("Page.captureScreenshot", params);
      writeFileSync(file, Buffer.from(data, "base64"));
      console.log("wrote", path.relative(ROOT, file));
    },
    close() { ws.close(); },
  };
  return api;
}

const WIDTH = 1280;
const SCALE = 1.5;
const HEIGHT = 945;

const TEXT = {
  pt: {
    step1: [
      ["1. Verifique o ANT+ USB e o rolo", "Pontos verdes confirmam o dongle e o rolo FE-C"],
      ["2. Pronto para o Zwift", "Pareie \u201cKICKR CORE 0001\u201d via Wi-Fi / Rede no Zwift"],
      ["3. Opcional: Simulador", "Teste a ponte inteira sem pedalar"],
    ],
    step3: [
      ["1. Troque entre 24 marchas", "Zwift Play no jogo, teclas [ / ] ou controle"],
      ["2. Calibre o fator de gear ratio", "Ajuste as 24 marchas à marcha física da bike"],
      ["3. Resistência em tempo real", "Inclinação + ajuste da marcha enviados ao rolo"],
      ["4. Zonas de potência e FC", "Cores pelo FTP e pela FC máxima (Configurações)"],
    ],
    ant: "ANT USB-m Stick (0x0FCF:0x1009)",
  },
  en: {
    step1: [
      ["1. Verify ANT+ USB & trainer", "Green dots confirm the dongle and FE-C trainer"],
      ["2. Ready for Zwift", "Pair \u201cKICKR CORE 0001\u201d via Wi-Fi / Network in Zwift"],
      ["3. Optional: Simulator", "Test the full bridge without pedaling"],
    ],
    step3: [
      ["1. Shift through 24 gears", "Zwift Play in game, [ / ] keys or a gamepad"],
      ["2. Calibrate the gear ratio factor", "Match the 24 gears to your bike's real gear"],
      ["3. Real-time resistance", "Grade + gear offset sent to the trainer"],
      ["4. Power & heart-rate zones", "Colours from FTP and max HR (Settings)"],
    ],
    ant: "ANT USB-m Stick (0x0FCF:0x1009)",
  },
};

const want = (name) => !ONLY || ONLY.split(",").includes(name);

// Craft a realistic live state on top of the frozen demo and render it.
const craft = (patch) => `(() => {
  const s = TRAINERSHIFT_DEMO_BACKEND.getState();
  const p = ${JSON.stringify(patch)};
  Object.assign(s.config, p.config || {});
  Object.assign(s.devices, p.devices || {});
  Object.assign(s.telemetry, p.telemetry || {});
  if (p.flat) s.telemetry.power_history = s.telemetry.power_history.map(() => 0);
  render(s);
  return true;
})()`;

async function openDemo(p, lang, dark) {
  await p.init(`localStorage.setItem("zwiftant-lang", ${JSON.stringify(lang)});
    localStorage.setItem("zwiftant-theme", ${JSON.stringify(dark ? "dark" : "light")});`);
  await p.viewport(WIDTH, HEIGHT, SCALE, dark);
  await p.goto(DEMO);
  await sleep(7000); // let the simulated ride fill the power chart
  await p.eval(`(() => {
    for (let i = 1; i < 100000; i++) { clearInterval(i); clearTimeout(i); }
    document.querySelector(".demo-ribbon")?.remove();
    return true;
  })()`);
  await sleep(3500); // empty the 3 s zone smoother
}

async function shell(p) {
  return p.eval(`(() => {
    const r = document.querySelector(".app-shell").getBoundingClientRect();
    return { x: 0, y: 0, width: ${WIDTH}, height: Math.min(${HEIGHT}, Math.ceil(r.bottom + 18)) };
  })()`);
}

// Callouts: highlight boxes + dark labels with numbered badges and dashed connectors.
function overlayScript(items, dim) {
  return `(() => {
    const items = ${JSON.stringify(items)};
    const dim = ${JSON.stringify(dim)};
    for (const sel of dim) document.querySelectorAll(sel).forEach((n) => (n.style.opacity = "0.42"));
    const layer = document.createElement("div");
    layer.style.cssText = "position:absolute;left:0;top:0;width:100%;height:" + document.documentElement.scrollHeight + "px;pointer-events:none;z-index:9999";
    const svg = document.createElementNS("http://www.w3.org/2000/svg", "svg");
    svg.setAttribute("width", "100%");
    svg.setAttribute("height", "100%");
    svg.style.cssText = "position:absolute;inset:0;overflow:visible";
    layer.append(svg);
    document.body.append(layer);
    const rect = (sel) => {
      const nodes = [...document.querySelectorAll(sel)];
      const rs = nodes.map((n) => n.getBoundingClientRect());
      const x = Math.min(...rs.map((r) => r.left)), y = Math.min(...rs.map((r) => r.top));
      return { x, y, w: Math.max(...rs.map((r) => r.right)) - x, h: Math.max(...rs.map((r) => r.bottom)) - y };
    };
    for (const it of items) {
      const b = rect(it.target);
      const pad = it.pad ?? 6;
      const box = document.createElement("div");
      box.style.cssText = "position:absolute;border:3px solid " + it.color + ";border-radius:" + (it.radius ?? 18) + "px;box-shadow:0 0 0 4px " + it.color + "22,0 0 24px " + it.color + "55;" +
        "left:" + (b.x - pad) + "px;top:" + (b.y - pad) + "px;width:" + (b.w + 2 * pad) + "px;height:" + (b.h + 2 * pad) + "px";
      layer.append(box);
      const card = document.createElement("div");
      card.style.cssText = "position:absolute;display:flex;gap:12px;align-items:center;padding:12px 16px 12px 12px;border-radius:12px;" +
        "background:#141f33;border:1.5px solid " + it.color + "aa;box-shadow:0 10px 30px #0006;color:#fff;font:700 14px 'Segoe UI',system-ui,sans-serif;max-width:" + (it.max ?? 380) + "px";
      card.innerHTML = '<span style="flex:none;display:grid;place-items:center;width:30px;height:30px;border-radius:50%;background:' + it.color + ';color:#fff;font-size:14px">' + it.n + '</span>' +
        '<span><span style="display:block">' + it.title + '</span><span style="display:block;font-weight:500;font-size:12.5px;color:#c9d6e8;margin-top:3px">' + it.sub + '</span></span>';
      layer.append(card);
      const at = it.at; // [anchor of the box: "left"|"right"|"top"|"bottom", dx, dy] position of the card
      const cw = card.offsetWidth, ch = card.offsetHeight;
      let cx = b.x + it.dx, cy = it.below != null ? b.y + b.h + it.below : b.y + it.dy;
      card.style.left = cx + "px";
      card.style.top = cy + "px";
      if (it.line) {
        // Connector from the card edge to the box edge.
        const [sx, sy] = it.line.from === "right" ? [cx + cw, cy + ch / 2] : it.line.from === "left" ? [cx, cy + ch / 2] : it.line.from === "top" ? [cx + cw / 2, cy] : [cx + cw / 2, cy + ch];
        const [ex, ey] = it.line.to === "left" ? [b.x - pad, b.y + b.h / 2] : it.line.to === "right" ? [b.x + b.w + pad, b.y + b.h / 2] : it.line.to === "top" ? [b.x + b.w / 2 + (it.line.tx ?? 0), b.y - pad] : [b.x + b.w / 2, b.y + b.h + pad];
        const l = document.createElementNS("http://www.w3.org/2000/svg", "line");
        Object.entries({ x1: sx, y1: sy, x2: ex, y2: ey, stroke: it.color, "stroke-width": 2.5, "stroke-dasharray": "5 5" }).forEach(([k, v]) => l.setAttribute(k, v));
        const c = document.createElementNS("http://www.w3.org/2000/svg", "circle");
        Object.entries({ cx: ex, cy: ey, r: 5, fill: it.color }).forEach(([k, v]) => c.setAttribute(k, v));
        svg.append(l, c);
      }
    }
    return true;
  })()`;
}

// A healthy 30 s window, as the real /api/signal reports it.
const SIGNAL = `(() => {
  const link = (packets, missed, rate, quality) => ({ packets, missed, rate_hz: rate, loss_pct: missed * 100 / (packets + missed), quality });
  renderSignal({
    fec: link(119, 1, 3.97, "good"), hrm: link(118, 2, 3.93, "good"),
    last_packet_s: 0.2, searches: 0, stick_restarts: 0,
    tx_acked: 42, tx_failed: 0, ack_ms: 31, ack_ms_max: 64, shift_ms: 260,
    zero_filtered: 1, accum_recovered: 3, frozen: 0,
  }, "live");
})();`;

const LIVE = {
  config: { simulator_mode: false, gear_factor: 1.0 },
  devices: { ant_stick_name: "ANT USB-m Stick (0x0FCF:0x1009)", trainer_device_id: 42815, hrm_device_id: 18432 },
  telemetry: {
    power_watts: 228, cadence_rpm: 86, heart_rate_bpm: 148, speed_kmh: 28.4, virtual_gear: 13,
    zwift_gear_ratio: 2.61, effective_gear_ratio: 2.61, gear_source: "Zwift Play",
    zwift_grade_pct: 1.2, gear_grade_offset_pct: 1.2, trainer_grade_pct: 2.4,
  },
};

const profile = mkdtempSync(path.join(os.tmpdir(), "trainershift-capture-"));
const chrome = await launch(profile);
try {
  for (const lang of ["en", "pt"]) {
    for (const dark of [false, true]) {
      const theme = dark ? "dark" : "light";
      if (want("cockpit")) {
        const p = await page();
        await openDemo(p, lang, dark);
        await p.eval(craft(LIVE));
        await p.eval(craft(LIVE));
        await p.eval(SIGNAL + "true");
        await sleep(400);
        await p.shot(`${OUT}/cockpit-${lang}-${theme}.png`, await shell(p));
        p.close();
      }
      if (want("step1")) {
        const p = await page();
        await openDemo(p, lang, dark);
        const idle = {
          config: { simulator_mode: false, gear_factor: 1.0 },
          devices: { ...LIVE.devices, zwift_connected: false, zwift_virtual_shifting_active: false },
          telemetry: { power_watts: 0, cadence_rpm: 0, heart_rate_bpm: 72, speed_kmh: 0, virtual_gear: 11,
            zwift_gear_ratio: 2.22, effective_gear_ratio: 2.22, gear_source: "Default",
            zwift_grade_pct: 0, gear_grade_offset_pct: 0, trainer_grade_pct: 0 },
          flat: true,
        };
        await p.eval(craft(idle));
        await p.eval(craft(idle));
        await sleep(300);
        const [a, b, c] = TEXT[lang].step1;
        await p.eval(overlayScript([
          { n: 1, color: "#22c55e", title: a[0], sub: a[1], target: ".device-stack > .device-row:nth-child(-n+2)", dx: -430, dy: 20, line: { from: "right", to: "left" } },
          { n: 2, color: "#f59e0b", title: b[0], sub: b[1], target: ".device-stack > .device-row:nth-child(4)", dx: -430, dy: 4, line: { from: "right", to: "left" } },
          { n: 3, color: "#3b82f6", title: c[0], sub: c[1], target: ".card-devices .neu-switch", dx: -330, dy: -110, line: { from: "bottom", to: "top" }, pad: 8 },
        ], [".card-gear", ".card-factor", ".card-telemetry"]));
        await p.shot(`${OUT}/tutorial-step1-${lang}-${theme}.png`, await shell(p));
        p.close();
      }
      if (want("step3")) {
        const p = await page();
        await openDemo(p, lang, dark);
        const ride = { ...LIVE, config: { simulator_mode: false, gear_factor: 1.25 },
          telemetry: { ...LIVE.telemetry, effective_gear_ratio: 3.26, gear_grade_offset_pct: 2.5, trainer_grade_pct: 3.7 } };
        await p.eval(craft(ride));
        await p.eval(craft(ride));
        await sleep(300);
        const [a, b, c, d] = TEXT[lang].step3;
        await p.eval(overlayScript([
          { n: 1, color: "#3b82f6", title: a[0], sub: a[1], target: ".gear-stage", dx: 150, dy: 9999, below: 62 },
          { n: 2, color: "#3b82f6", title: b[0], sub: b[1], target: ".preset-grid, .neu-slider-box", dx: 150, dy: 9999, below: 112 },
          { n: 3, color: "#22c55e", title: c[0], sub: c[1], target: ".grade-bar", dx: 770, dy: 2, line: { from: "left", to: "right" } },
          { n: 4, color: "#a855f7", title: d[0], sub: d[1], target: ".card-telemetry .metric-tile:has(#valPower), .card-telemetry .metric-tile:has(#valHeartRate)", dx: 150, dy: 130, line: { from: "top", to: "bottom" } },
        ], [".card-devices"]));
        await p.shot(`${OUT}/tutorial-step3-${lang}-${theme}.png`, await shell(p));
        p.close();
      }
      if (want("signal")) {
        const p = await page();
        await openDemo(p, lang, dark);
        await p.eval(craft(LIVE));
        await p.eval(`(() => {
          document.getElementById("tabLogs").click();
          ${SIGNAL}
          return true;
        })()`);
        await sleep(300);
        const clip = await p.eval(`(() => {
          const r = document.getElementById("signalCard").getBoundingClientRect();
          return { x: r.left - 12, y: r.top - 6, width: r.width + 24, height: r.height + 18 };
        })()`);
        await p.shot(`${OUT}/signal-${lang}-${theme}.png`, clip);
        p.close();
      }
    }
    if (want("hud")) {
      const p = await page();
      const fields = [true, true, true, true, true, true];
      const panels = { map: { enabled: true, zoom: 1 }, profile: { enabled: true }, climb: { enabled: true } };
      await p.init(`
        localStorage.setItem("zwiftant-lang", ${JSON.stringify(lang)});
        localStorage.setItem("zwiftant-hud", ${JSON.stringify(JSON.stringify({ fields, alpha: 55 }))});
        localStorage.setItem("zwiftant-routes-v1", ${JSON.stringify(JSON.stringify(panels))});
        window.WebSocket = function () {
          const socket = {};
          setTimeout(() => socket.onmessage?.({ data: JSON.stringify({
            devices: { trainer_connected: true, hrm_connected: true, zwift_connected: true },
            telemetry: { power_watts: 241, cadence_rpm: 84, heart_rate_bpm: 158, virtual_gear: 6, zwift_grade_pct: 9.2, rider_weight_kg: 77 },
            config: { ftp_w: 256, max_hr_bpm: 190 },
          }) }), 100);
          return socket;
        };`);
      await p.viewport(1280, 760, SCALE, true);
      await p.goto(`${WEB}/route-panel.html`);
      await p.eval(`(() => {
        document.open();
        document.write(\`<!doctype html><style>
          html,body{margin:0;height:100%}
          body{background:radial-gradient(ellipse at 30% 10%,#9cc3dc 0%,#6d93ad 35%,#3d5a6e 70%,#24343f 100%);font-family:Segoe UI}
          iframe{position:absolute;border:0;background:transparent}
        </style>
        <iframe id="hud" src="/hud.html" style="left:40px;top:36px;width:760px;height:90px"></iframe>
        <iframe id="p1" src="/route-panel.html?id=1" style="left:40px;top:160px;width:400px;height:400px"></iframe>
        <iframe id="p2" src="/route-panel.html?id=2" style="left:450px;top:160px;width:400px;height:400px"></iframe>
        <iframe id="p3" src="/route-panel.html?id=3" style="left:860px;top:160px;width:400px;height:560px"></iframe>\`);
        document.close();
        return true;
      })()`);
      await sleep(2500);
      await p.eval(`(() => {
        new BroadcastChannel("trainershift-route").postMessage({ slot: 0, fix: {
          name: "Road to Sky", phase: "route", progress: 0.55, lap: 1, modelled: true,
          power: 241, mass: 86, gear: 6, rate: 0.0003 } });
        return true;
      })()`);
      await sleep(800);
      const box = await p.eval(`(() => {
        const out = {};
        let x = 40;
        for (const id of ["hud", "p1", "p2", "p3"]) {
          const f = document.getElementById(id);
          const r = f.contentDocument.querySelector("main").getBoundingClientRect();
          f.style.width = Math.ceil(r.width) + 2 + "px";
          f.style.height = Math.ceil(r.height) + 2 + "px";
          if (id !== "hud") { f.style.left = x + "px"; x += Math.ceil(r.width) + 22; }
        }
        let right = 0, bottom = 0;
        for (const f of document.querySelectorAll("iframe")) {
          const r = f.getBoundingClientRect();
          right = Math.max(right, r.right); bottom = Math.max(bottom, r.bottom);
        }
        return { x: 0, y: 0, width: Math.ceil(right + 40), height: Math.ceil(bottom + 36) };
      })()`);
      await sleep(300);
      await p.shot(`${OUT}/hud-${lang}.png`, box);
      p.close();
    }
  }
} finally {
  chrome.kill();
  site.close();
  web.close();
  await sleep(500);
  rmSync(profile, { recursive: true, force: true });
}
