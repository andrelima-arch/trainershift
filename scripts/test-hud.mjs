import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { test } from "node:test";
import { runInNewContext } from "node:vm";

const html = readFileSync(new URL("../web/hud.html", import.meta.url), "utf8");
const script = html.match(/<script>([\s\S]*?)<\/script>/)[1];

function mount(options) {
  const children = Array.from({ length: 6 }, () => ({
    firstElementChild: {}, lastElementChild: {},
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
  return { main, messages, socket, values: () => children.map(c => c.lastElementChild.textContent) };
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
