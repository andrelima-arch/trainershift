import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { createRequire } from "node:module";
import { test } from "node:test";
import { runInNewContext } from "node:vm";

const html = readFileSync(new URL("../web/hud.html", import.meta.url), "utf8");
const zones = createRequire(import.meta.url)("../web/zones.js");
const script = html.match(/<script>([\s\S]*?)<\/script>/)[1];

function mount(options) {
  const children = Array.from({ length: 6 }, () => ({
    firstElementChild: {}, lastElementChild: { style: {} },
  }));
  const main = {
    children,
    offsetWidth: 506, offsetHeight: 72,
    classList: { toggle: (key, active) => { main[key] = active; } },
    style: { setProperty: (_, alpha) => { main.alpha = alpha; } },
  };
  const socket = {};
  const messages = [];
  runInNewContext(script, {
    location: { host: "127.0.0.1:9999" },
    document: { querySelector: () => main },
    window: {
      ipc: { postMessage: message => messages.push(JSON.parse(message)) },
      addEventListener() {},
      trainerShiftZones: zones,
    },
    ResizeObserver: class {
      constructor(callback) { main.resize = callback; }
      observe() {}
    },
    localStorage: { getItem: key => key === "zwiftant-hud" ? options : "pt" },
    WebSocket: function (url) {
      assert.equal(url, "ws://127.0.0.1:9999/ws");
      return socket;
    },
    setTimeout() {},
  });
  return {
    main, messages, socket,
    values: () => children.map(c => c.lastElementChild.textContent),
    colors: () => children.map(c => c.lastElementChild.style.color),
    labels: () => children.map(c => c.firstElementChild.textContent),
  };
}

test("HUD distinguishes zero watts from missing sensors and clears disconnected values", () => {
  const { socket, values } = mount("invalid");
  const devices = { trainer_connected: true, hrm_connected: false, zwift_connected: true };
  const telemetry = { power_watts: 0, cadence_rpm: 0, virtual_gear: 24,
    heart_rate_bpm: 158, zwift_grade_pct: -2, rider_weight_kg: 75 };
  const send = () => socket.onmessage({ data: JSON.stringify({ devices, telemetry }) });
  send();
  assert.deepEqual(values(), [0, 0, "—", 24, "-2.0", "0.00"]);
  telemetry.virtual_gear = 25;
  telemetry.rider_weight_kg = 0;
  devices.zwift_connected = false;
  send();
  assert.deepEqual(values(), [0, 0, "—", "—", "—", "—"]);
  socket.onclose();
  assert.deepEqual(values(), Array(6).fill("—"));
});

test("HUD fits content and accepts only unlocked left-button drags", () => {
  const { main, messages } = mount(null);
  const left = { button: 0, preventDefault() {} };
  assert.deepEqual(messages, [{ action: "fit", width: 506, height: 72, locked: false }]);
  main.resize();
  main.onmousedown({ button: 2 });
  assert.equal(messages.length, 1);
  main.onmousedown(left);
  assert.deepEqual(messages.pop(), { action: "drag" });
  main.offsetWidth = 212;
  main.offsetHeight = 184;
  main.resize();
  assert.deepEqual(messages.pop(), { action: "fit", width: 212, height: 184, locked: false });
  const locked = mount('{"locked":true}');
  locked.main.onmousedown(left);
  assert.equal(locked.messages.length, 1);
  assert.equal(locked.messages[0].locked, true);
});

test("compact layout preserves fully transparent background and selected fields", () => {
  const fields = [true, false, false, true, false, false];
  const { main } = mount(JSON.stringify({ layout: "compact", alpha: 0, fields }));
  assert.equal(main.compact, true);
  assert.equal(main.alpha, "0%");
  assert.deepEqual(main.children.map(c => !c.hidden), fields);
});

test("global shift settings match the Rust config and survive a missing field", () => {
  const index = readFileSync(new URL("../web/index.html", import.meta.url), "utf8");
  const config = readFileSync(new URL("../src/config.rs", import.meta.url), "utf8");
  const app = readFileSync(new URL("../web/app.js", import.meta.url), "utf8");
  const variants = config
    .match(/pub enum PadButton \{([^}]*)\}/)[1]
    .split(",")
    .map((v) => v.trim())
    .filter(Boolean)
    .map((v) => v.replace(/[A-Z]/g, (c, i) => (i ? "_" : "") + c.toLowerCase()));
  for (const id of ["gsPadUp", "gsPadDown"]) {
    const select = index.match(new RegExp(`<select id="${id}"[^>]*>(.*?)</select>`))[1];
    const values = [...select.matchAll(/value="([^"]+)"/g)].map((m) => m[1]);
    assert.deepEqual(values, variants);
  }
  // Defaults on both sides: `]` up, `[` down, RB up, LB down, game only.
  assert.match(config, /DEFAULT_SHIFT_UP_KEY: u16 = 0xDD/);
  assert.match(config, /DEFAULT_SHIFT_DOWN_KEY: u16 = 0xDB/);
  const defaults = app.match(/const GS_DEFAULT = (\{[\s\S]*?\});/)[1];
  assert.deepEqual(JSON.parse(JSON.stringify(runInNewContext(`(${defaults})`))), {
    keyboard: true, up_key: 0xdd, down_key: 0xdb, game_only: true,
    gamepad: true, pad_up: "rb", pad_down: "lb",
  });
  for (const id of ["gsKeyboard", "gsGamepad", "gsGameOnly", "gsUpKey", "gsDownKey", "gsStatus"]) {
    assert.match(index, new RegExp(`id="${id}"`));
  }
});

test("signal health panel: every element exists and every label is translated", () => {
  const index = readFileSync(new URL("../web/index.html", import.meta.url), "utf8");
  const app = readFileSync(new URL("../web/app.js", import.meta.url), "utf8");
  const ids = new Set([...app.matchAll(/el\("(sig[A-Za-z]+|btnSignalReset)"\)/g)].map((m) => m[1]));
  assert.ok(ids.size >= 8, [...ids].join());
  for (const id of ids) assert.match(index, new RegExp(`id="${id}"`), id);
  const keys = new Set([
    ...[...app.matchAll(/\["(sig[A-Za-z]+)", [^"]/g)].map((m) => m[1]),
    ...[...index.matchAll(/data-i18n="((?:sig|titleSignal|eyebrowSignal|btnSignal)[A-Za-z]*)"/g)].map((m) => m[1]),
  ]);
  const dicts = app.match(/const I18N = \{\s*pt: \{([\s\S]*?)\n  \},\s*en: \{([\s\S]*?)\n  \},/);
  assert.ok(dicts, "I18N pt/en blocks");
  for (const key of keys) {
    for (const dict of [dicts[1], dicts[2]]) assert.match(dict, new RegExp(`\\n    ${key}:`), key);
  }
});

test("power zones follow Zwift's six bands of FTP", () => {
  const cases = [[0, 1], [149, 1], [150, 2], [189, 2], [190, 3], [224, 3], [225, 4],
    [262, 4], [263, 5], [297, 5], [298, 6], [2000, 6]];
  for (const [watts, zone] of cases) assert.equal(zones.powerZone(watts, 250), zone, `${watts} W`);
  assert.equal(zones.powerZone(200, 0), null);
  assert.equal(zones.powerZone(200, undefined), null);
  assert.equal(zones.powerZone(NaN, 250), null);
  assert.equal(zones.powerZone(-5, 250), null);
  assert.equal(zones.powerColor(null), null);
  assert.equal(zones.powerColor(6), zones.POWER_COLORS[5]);
});

test("heart rate zones use five bands of max HR and need a reading", () => {
  const cases = [[1, 1], [119, 1], [120, 2], [139, 2], [140, 3], [159, 3], [160, 4],
    [179, 4], [180, 5], [230, 5]];
  for (const [bpm, zone] of cases) assert.equal(zones.hrZone(bpm, 200), zone, `${bpm} bpm`);
  assert.equal(zones.hrZone(0, 200), null);
  assert.equal(zones.hrZone(150, 0), null);
  assert.equal(zones.hrColor(5), zones.HR_COLORS[4]);
});

test("zone smoother averages the last seconds and resets on a gap", () => {
  const smooth = zones.createSmoother(3);
  assert.equal(smooth(100, 0), 100);
  assert.equal(smooth(200, 1), 150);
  assert.equal(smooth(300, 2), 200);
  assert.equal(smooth(400, 3), 300); // the sample at t=0 left the window
  assert.equal(smooth(NaN, 4), null);
  assert.equal(smooth(50, 5), 50);
});

test("HUD colours power and heart rate by zone only when configured", () => {
  const { socket, values, colors, labels } = mount(null);
  const devices = { trainer_connected: true, hrm_connected: true, zwift_connected: true };
  const telemetry = { power_watts: 240, cadence_rpm: 90, virtual_gear: 12,
    heart_rate_bpm: 170, zwift_grade_pct: 1, rider_weight_kg: 80 };
  const send = (config) => socket.onmessage({ data: JSON.stringify({ devices, telemetry, config }) });
  send({ ftp_w: 0, max_hr_bpm: 0 });
  assert.deepEqual(colors(), Array(6).fill(""));
  assert.equal(labels()[0], "Potência");
  send({ ftp_w: 250, max_hr_bpm: 190 });
  assert.equal(values()[0], 240);
  const c = colors();
  assert.equal(c[0], zones.POWER_COLORS[3]); // 240 W of 250 → Z4
  assert.equal(c[5], zones.POWER_COLORS[3]);
  assert.equal(c[2], zones.HR_COLORS[3]); // 170 of 190 bpm → Z4
  assert.deepEqual([c[1], c[3], c[4]], ["", "", ""]);
  assert.equal(labels()[0], "Potência · Z4");
  assert.equal(labels()[2], "FC · Z4");
  devices.hrm_connected = false;
  devices.trainer_connected = false;
  send({ ftp_w: 250, max_hr_bpm: 190 });
  assert.deepEqual(colors(), Array(6).fill(""));
  assert.equal(labels()[0], "Potência");
});

test("zone settings exist in the page and are translated", () => {
  const index = readFileSync(new URL("../web/index.html", import.meta.url), "utf8");
  const app = readFileSync(new URL("../web/app.js", import.meta.url), "utf8");
  for (const id of ["zonePower", "zoneHr", "setFtp", "setMaxHr", "btnUseZwiftFtp", "zoneSettings"]) {
    assert.match(index, new RegExp(`id="${id}"`), id);
  }
  assert.match(index, /<script src="\.\/zones\.js"><\/script>\s*<script src="\.\/app\.js">/);
  for (const key of ["secZones", "hintZones", "lblFtp", "lblMaxHr", "useZwiftFtp"]) {
    assert.equal(app.match(new RegExp(`\\b${key}:`, "g"))?.length, 2, key);
  }
  for (const key of ["secZones", "hintZones", "lblFtp", "lblMaxHr"]) {
    assert.match(index, new RegExp(`data-i18n="${key}"`), key);
  }
  const config = readFileSync(new URL("../src/config.rs", import.meta.url), "utf8");
  assert.match(config, /pub ftp_w: u16/);
  assert.match(config, /pub max_hr_bpm: u8/);
});

test("settings are split into tabs without losing any field", () => {
  const index = readFileSync(new URL("../web/index.html", import.meta.url), "utf8");
  const app = readFileSync(new URL("../web/app.js", import.meta.url), "utf8");
  const tabs = [...index.matchAll(/data-settings-tab="(\w+)" aria-controls="(\w+)"/g)];
  const panels = index.split(/(?=<div id="setPanel)/).slice(1);
  assert.deepEqual(tabs.map((m) => m[1]), ["trainer", "zones", "shifting", "hud", "connection"]);
  const fields = {
    trainer: ["setMinGrade", "setMaxGrade", "gradePresetRow"],
    zones: ["setFtp", "setMaxHr"],
    shifting: ["gsKeyboard", "gsUpKey", "gsPadDown", "gsStatus"],
    hud: ["hudSettings", "hudLayout", "hudAlpha"],
    connection: ["setAdvertisedName", "setAntTrainerId", "setAntHrmId"],
  };
  assert.equal(panels.length, tabs.length);
  tabs.forEach(([, name, panelId], i) => {
    assert.ok(panels[i].startsWith(`<div id="${panelId}"`) && panels[i].includes(`data-settings-panel="${name}"`));
    for (const id of fields[name]) assert.ok(panels[i].includes(`id="${id}"`), `${name}: ${id}`);
  });
  // The HUD tab only appears in the desktop window, which has the HUD.
  assert.match(index, /id="setTabHud" class="seg-pill hidden"/);
  for (const key of ["setTabTrainer", "setTabZones", "setTabShifting", "setTabConnection"]) {
    assert.equal(app.match(new RegExp(`\\b${key}:`, "g"))?.length, 2, key);
    assert.match(index, new RegExp(`data-i18n="${key}"`), key);
  }

  const source = app.match(/function settingsTabForKey[\s\S]*?\n}/)[0];
  const next = runInNewContext(`(${source})`);
  const visible = ["trainer", "zones", "connection"];
  assert.equal(next(visible, "zones", "ArrowRight"), "connection");
  assert.equal(next(visible, "connection", "ArrowRight"), "trainer");
  assert.equal(next(visible, "trainer", "ArrowLeft"), "connection");
  assert.equal(next(visible, "zones", "Home"), "trainer");
  assert.equal(next(visible, "zones", "End"), "connection");
  assert.equal(next(visible, "zones", "Tab"), null);
});
