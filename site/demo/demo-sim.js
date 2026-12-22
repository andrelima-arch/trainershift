/* ==========================================================================
   TrainerShift — Simulador 100% Browser (Pure JS Port de src/physics.rs)
   Fornece `window.TRAINERSHIFT_DEMO_BACKEND` consumido por `web/app.js`.
   ========================================================================== */

(function () {
  const ZWIFT_24_GEAR_RATIOS = [
    0.75, 0.87, 0.99, 1.11, 1.23, 1.38, 1.53, 1.68, 1.86, 2.04, 2.22, 2.40,
    2.61, 2.82, 3.03, 3.24, 3.49, 3.74, 3.99, 4.24, 4.54, 4.84, 5.14, 5.49,
  ];
  const NEUTRAL_PHYSICAL_RATIO = 2.22;
  const GRAVITY = 9.80665;
  const WHEEL_CIRCUMFERENCE_M = 2.105;
  const SOFT_LIMIT_KNEE_PCT = 2.0;

  function clamp(v, lo, hi) {
    return Math.min(hi, Math.max(lo, v));
  }

  function finiteOr(v, fallback) {
    return Number.isFinite(v) ? v : fallback;
  }

  function softClamp(value, lo, hi, knee) {
    if (value > hi - knee) {
      return hi - knee + knee * Math.tanh((value - (hi - knee)) / knee);
    }
    if (value < lo + knee) {
      return lo + knee + knee * Math.tanh((value - (lo + knee)) / knee);
    }
    return value;
  }

  function clampGear(g) {
    return Math.round(clamp(Number(g) || 11, 1, 24));
  }

  function ratioFromGearIndex(g) {
    return ZWIFT_24_GEAR_RATIOS[clampGear(g) - 1];
  }

  function gearIndexFromRatio(ratio) {
    let bestIdx = 0;
    let bestDiff = Infinity;
    for (let i = 0; i < ZWIFT_24_GEAR_RATIOS.length; i++) {
      const diff = Math.abs(ZWIFT_24_GEAR_RATIOS[i] - ratio);
      if (diff < bestDiff) {
        bestDiff = diff;
        bestIdx = i;
      }
    }
    return bestIdx + 1;
  }

  function computeTrainerTarget(inp) {
    const riderKg = finiteOr(inp.rider_weight_kg, 75.0);
    const bikeKg = finiteOr(inp.bike_weight_kg, 9.0);
    const totalMass = clamp(riderKg + bikeKg, 40.0, 200.0);
    const mg = totalMass * GRAVITY;
    const crr = clamp(finiteOr(inp.crr, 0.004), 0.001, 0.02);
    const cw = clamp(finiteOr(inp.cwa, 0.51), 0.15, 1.2);
    const gearFactor = clamp(finiteOr(inp.gear_factor, 1.0), 0.25, 4.0);
    const rVirt = clamp(finiteOr(inp.zwift_gear_ratio, NEUTRAL_PHYSICAL_RATIO), 0.4, 7.0);
    const wind = clamp(finiteOr(inp.wind_mps, 0.0), -25.0, 25.0);
    const rawCadence = Math.max(0, finiteOr(inp.cadence_rpm, 0.0));
    const smoothCadence = Math.max(0, finiteOr(inp.smoothed_cadence_rpm, 0.0));

    const rPhys = NEUTRAL_PHYSICAL_RATIO / gearFactor;
    const effectiveRatio = clamp(rVirt * gearFactor, 0.2, 16.0);
    const k = rVirt / rPhys;

    const cadForAero = smoothCadence > 0 ? smoothCadence : rawCadence;
    const refRpm = cadForAero < 1.0 ? 70.0 : clamp(cadForAero, 45.0, 125.0);

    const vP = (refRpm / 60.0) * rPhys * WHEEL_CIRCUMFERENCE_M;
    const vV = (refRpm / 60.0) * rVirt * WHEEL_CIRCUMFERENCE_M;

    const vaP = vP + wind;
    const vaV = vV + wind;
    const fAeroP = 0.5 * cw * vaP * Math.abs(vaP);
    const fAeroV = 0.5 * cw * vaV * Math.abs(vaV);

    const zwiftGrade = clamp(finiteOr(inp.zwift_grade_pct, 0.0), -20.0, 25.0);
    const gDec = zwiftGrade / 100.0;

    let rawTargetGrade = (k * gDec + (k - 1.0) * crr + (k * fAeroV - fAeroP) / mg) * 100.0;

    const aeroCoeffP = 0.5 * cw * vP * vP;
    if (gDec + crr < 0.0 && aeroCoeffP > 1e-6) {
      const kMin = Math.sqrt((-(gDec + crr) * mg) / (3.0 * aeroCoeffP));
      if (k < kMin && Number.isFinite(kMin) && kMin > 0) {
        const vMin = kMin * vP;
        const vaMin = vMin + wind;
        const fAeroMin = 0.5 * cw * vaMin * Math.abs(vaMin);
        const floorGrade =
          (kMin * gDec + (kMin - 1.0) * crr + (kMin * fAeroMin - fAeroP) / mg) * 100.0;
        if (floorGrade < rawTargetGrade) {
          rawTargetGrade = floorGrade;
        }
      }
    }

    const minGrade = clamp(finiteOr(inp.min_trainer_grade_pct, -10.0), -25.0, 0.0);
    const maxGrade = clamp(finiteOr(inp.max_trainer_grade_pct, 16.0), 2.0, 30.0);
    const knee = Math.min(SOFT_LIMIT_KNEE_PCT, (maxGrade - minGrade) * 0.25);

    const targetGradePct = softClamp(rawTargetGrade, minGrade, maxGrade, knee);
    const gearGradeOffsetPct = targetGradePct - zwiftGrade;
    const basicPct = clamp(((targetGradePct - minGrade) / (maxGrade - minGrade)) * 100.0, 0.0, 100.0);
    const virtualSpeedKmh =
      rawCadence > 1.0 ? (rawCadence / 60.0) * rVirt * WHEEL_CIRCUMFERENCE_M * 3.6 : 0.0;

    return {
      effective_gear_ratio: effectiveRatio,
      virtual_gear: gearIndexFromRatio(rVirt),
      gear_grade_offset_pct: gearGradeOffsetPct,
      target_grade_pct: targetGradePct,
      target_basic_resistance_pct: basicPct,
      virtual_speed_kmh: virtualSpeedKmh,
    };
  }

  // --------------------------------------------------------------------------
  // Estado interno do simulador browser
  // --------------------------------------------------------------------------

  const listeners = new Set();
  const initialStartupName = "KICKR CORE 0001";
  let tickCount = 0;
  let courseProfile = "rolling";

  const state = {
    config: {
      platform_mode: "zwift",
      mywhoosh_shift_mode: "myshift",
      mywhoosh_dircon_enabled: true,
      mywhoosh_obc_name: "TrainerShift Play",
      gear_factor: 1.0,
      control_mode: "simulation_grade",
      simulator_mode: true,
      hrm_enabled: true,
      rider_weight_kg: 75.0,
      bike_weight_kg: 9.0,
      use_custom_weight: false,
      min_grade_pct: -10.0,
      max_grade_pct: 16.0,
      advertised_name: initialStartupName,
      preferred_ant_device_id: 0,
      preferred_hrm_device_id: 0,
      ftp_w: 250,
      max_hr_bpm: 190,
      global_shift: {
        keyboard: true,
        up_key: 0xdd,
        down_key: 0xdb,
        game_only: true,
        gamepad: true,
        pad_up: "rb",
        pad_down: "lb",
      },
    },
    devices: {
      ant_stick_detected: true,
      ant_stick_name: "Browser Virtual Simulator (Demo Mode)",
      ant_stick_error: null,
      trainer_connected: true,
      trainer_device_id: 2026,
      hrm_connected: true,
      hrm_device_id: 2027,
      zwift_connected: true,
      zwift_virtual_shifting_active: true,
      zwift_advertised_name: initialStartupName,
      ble_controller_state: "idle",
      ble_controller_name: null,
      ble_controller_error: null,
    },
    mywhoosh: {
      obc_advertised_name: "TrainerShift Play",
      obc_port: 0,
      obc_connected: false,
      obc_app_name: null,
      obc_last_action: null,
      dircon_ftms_active: false,
      dircon_ftms_connected: false,
      controller_battery_pct: 92,
      controller_state: {
        dpad_left: false,
        dpad_up: false,
        dpad_right: false,
        dpad_down: false,
        button_a: false,
        button_b: false,
        button_y: false,
        button_z: false,
        shift_up_left: false,
        shift_down_left: false,
        shift_up_right: false,
        shift_down_right: false,
        powerup_left: false,
        onoff_left: false,
        powerup_right: false,
        onoff_right: false,
        analog_left: 0,
        analog_right: 0,
        analog_aux0: 0,
        analog_aux1: 0,
      },
    },
    telemetry: {
      power_watts: 205,
      cadence_rpm: 86,
      heart_rate_bpm: 146,
      speed_kmh: 34.1,
      zwift_grade_pct: 1.2,
      gear_grade_offset_pct: 0.0,
      trainer_grade_pct: 1.2,
      trainer_basic_resistance_pct: 43.0,
      virtual_gear: 11,
      zwift_gear_ratio: NEUTRAL_PHYSICAL_RATIO,
      effective_gear_ratio: NEUTRAL_PHYSICAL_RATIO,
      gear_source: "Demo",
      rider_weight_kg: 75.0,
      bike_weight_kg: 9.0,
      weight_source: "Auto",
      power_history: [],
    },
    recording: {
      active: false,
      elapsed_sec: 0,
      samples: 0,
      file_path: null,
      last_saved_file: null,
      error: null,
    },
    logs: [],
    restart_required: false,
  };

  function nowTime() {
    const d = new Date();
    return d.toTimeString().slice(0, 8);
  }

  function pushLog(level, msg) {
    state.logs.push(`[${nowTime()}] ${level} ${msg}`);
    if (state.logs.length > 80) {
      state.logs.shift();
    }
  }

  function computeCourseGrade(tick) {
    if (courseProfile === "flat") return 0.0;
    if (courseProfile === "climb") return 6.0;
    if (courseProfile === "steep") return 10.0;
    if (courseProfile === "descent") return -4.0;
    // rolling Watopia-like wave (-2.5% .. +5.5%)
    return Math.round((1.5 + 3.4 * Math.sin(tick * 0.09) + 1.1 * Math.cos(tick * 0.045)) * 10) / 10;
  }

  function recompute(updateSeries) {
    const cfg = state.config;
    const tel = state.telemetry;

    if (cfg.simulator_mode) {
      tel.zwift_grade_pct = computeCourseGrade(tickCount);
      const gearOffset = (tel.virtual_gear - 11) * 0.12;
      const baseCad = 86 + Math.round(4 * Math.sin(tickCount * 0.22) - gearOffset * 3.5);
      tel.cadence_rpm = Math.round(clamp(baseCad, 64, 108));

      const myshiftPassthrough =
        cfg.platform_mode === "mywhoosh" && cfg.mywhoosh_shift_mode === "myshift";
      const out = computeTrainerTarget({
        zwift_grade_pct: tel.zwift_grade_pct,
        wind_mps: 0.0,
        crr: 0.004,
        cwa: 0.51,
        rider_weight_kg: tel.rider_weight_kg,
        bike_weight_kg: tel.bike_weight_kg,
        zwift_gear_ratio: myshiftPassthrough ? NEUTRAL_PHYSICAL_RATIO : tel.zwift_gear_ratio,
        gear_factor: myshiftPassthrough ? 1.0 : cfg.gear_factor,
        cadence_rpm: tel.cadence_rpm,
        smoothed_cadence_rpm: tel.cadence_rpm,
        min_trainer_grade_pct: cfg.min_grade_pct,
        max_trainer_grade_pct: cfg.max_grade_pct,
      });

      tel.effective_gear_ratio = out.effective_gear_ratio;
      tel.virtual_gear = out.virtual_gear;
      tel.gear_grade_offset_pct = out.gear_grade_offset_pct;
      tel.trainer_grade_pct = out.target_grade_pct;
      tel.trainer_basic_resistance_pct = out.target_basic_resistance_pct;
      tel.speed_kmh = out.virtual_speed_kmh;

      // Potência realista derivada de velocidade + resistência efetiva + ritmo orgânico
      const mass = tel.rider_weight_kg + tel.bike_weight_kg;
      const vMs = Math.max(2.5, tel.speed_kmh / 3.6);
      const aeroW = 0.5 * 0.51 * vMs * vMs * vMs;
      const rollW = mass * GRAVITY * 0.004 * vMs;
      const climbW = mass * GRAVITY * (tel.trainer_grade_pct / 100.0) * (vMs * 0.58);
      const rawWatts = 75 + aeroW * 0.52 + rollW + climbW * 0.42 + 10 * Math.sin(tickCount * 0.35);
      tel.power_watts = Math.round(clamp(rawWatts, 75, 540));

      if (cfg.hrm_enabled) {
        const targetHr = clamp(118 + (tel.power_watts - 90) * 0.16, 112, 184);
        tel.heart_rate_bpm = Math.round(tel.heart_rate_bpm * 0.8 + targetHr * 0.2);
      } else {
        tel.heart_rate_bpm = 0;
      }
    } else {
      tel.cadence_rpm = 0;
      tel.power_watts = 0;
      tel.speed_kmh = 0;
      tel.heart_rate_bpm = cfg.hrm_enabled ? 68 : 0;
      const myshiftPassthrough =
        cfg.platform_mode === "mywhoosh" && cfg.mywhoosh_shift_mode === "myshift";
      const out = computeTrainerTarget({
        zwift_grade_pct: tel.zwift_grade_pct,
        wind_mps: 0.0,
        crr: 0.004,
        cwa: 0.51,
        rider_weight_kg: tel.rider_weight_kg,
        bike_weight_kg: tel.bike_weight_kg,
        zwift_gear_ratio: myshiftPassthrough ? NEUTRAL_PHYSICAL_RATIO : tel.zwift_gear_ratio,
        gear_factor: myshiftPassthrough ? 1.0 : cfg.gear_factor,
        cadence_rpm: 0,
        smoothed_cadence_rpm: 70,
        min_trainer_grade_pct: cfg.min_grade_pct,
        max_trainer_grade_pct: cfg.max_grade_pct,
      });
      tel.effective_gear_ratio = out.effective_gear_ratio;
      tel.virtual_gear = out.virtual_gear;
      tel.gear_grade_offset_pct = out.gear_grade_offset_pct;
      tel.trainer_grade_pct = out.target_grade_pct;
      tel.trainer_basic_resistance_pct = out.target_basic_resistance_pct;
    }

    if (updateSeries) {
      tel.power_history.push(tel.power_watts);
      while (tel.power_history.length > 60) {
        tel.power_history.shift();
      }
      if (state.recording.active) {
        state.recording.elapsed_sec += 1;
        state.recording.samples += 1;
      }
    }
  }

  function cloneSnapshot() {
    return JSON.parse(
      JSON.stringify({
        app_version: "0.2.1-demo",
        config: state.config,
        devices: state.devices,
        mywhoosh: state.mywhoosh,
        telemetry: state.telemetry,
        recording: state.recording,
        logs: state.logs,
        restart_required: state.restart_required,
      })
    );
  }

  function broadcast() {
    const snap = cloneSnapshot();
    listeners.forEach((fn) => {
      try {
        fn(snap);
      } catch (_) {}
    });
  }

  // Pré-popula 60s de histórico suave para o gráfico já abrir preenchido e vivo
  for (let i = 0; i < 60; i++) {
    tickCount = i;
    recompute(true);
  }
  pushLog("INFO", "Browser Demo Simulator started (100% client-side JS, no backend).");
  pushLog("INFO", "Virtual Shifting active: try shifting 1..24 with arrows or cassette bar.");

  setInterval(() => {
    tickCount += 1;
    recompute(true);
    broadcast();
  }, 1000);

  function handlePost(path, body = {}) {
    const cfg = state.config;
    const tel = state.telemetry;

    switch (path) {
      case "/api/shift": {
        const next = clampGear(tel.virtual_gear + Number(body.delta || 0));
        tel.virtual_gear = next;
        tel.zwift_gear_ratio = ratioFromGearIndex(next);
        tel.gear_source = "Demo";
        recompute(false);
        pushLog("INFO", `Virtual gear -> ${next}/24 (ratio ${tel.zwift_gear_ratio.toFixed(2)})`);
        break;
      }
      case "/api/zones": {
        const ftp = Math.round(Number(body.ftp_w) || 0);
        const hr = Math.round(Number(body.max_hr_bpm) || 0);
        cfg.ftp_w = ftp >= 50 && ftp <= 600 ? ftp : 0;
        cfg.max_hr_bpm = hr >= 100 && hr <= 230 ? hr : 0;
        break;
      }
      case "/api/global-shift": {
        cfg.global_shift = { ...cfg.global_shift, ...body };
        break;
      }
      case "/api/gear": {
        const next = clampGear(body.gear);
        tel.virtual_gear = next;
        tel.zwift_gear_ratio = ratioFromGearIndex(next);
        tel.gear_source = "Demo";
        recompute(false);
        pushLog("INFO", `Virtual gear set to ${next}/24`);
        break;
      }
      case "/api/gear-factor": {
        const f = clamp(Number(body.gear_factor || 1.0), 0.25, 4.0);
        cfg.gear_factor = Math.round(f * 100) / 100;
        recompute(false);
        pushLog("INFO", `Gear Ratio Factor -> ${cfg.gear_factor.toFixed(2)}x`);
        break;
      }
      case "/api/control-mode": {
        if (body.control_mode === "basic_resistance" || body.control_mode === "simulation_grade") {
          cfg.control_mode = body.control_mode;
          recompute(false);
          pushLog("INFO", `ANT+ FE-C control mode -> ${cfg.control_mode}`);
        }
        break;
      }
      case "/api/weight": {
        const useCustom = Boolean(body.use_custom_weight);
        cfg.use_custom_weight = useCustom;
        if (useCustom) {
          if (typeof body.rider_weight_kg === "number") {
            cfg.rider_weight_kg = clamp(body.rider_weight_kg, 30, 250);
            tel.rider_weight_kg = cfg.rider_weight_kg;
          }
          if (typeof body.bike_weight_kg === "number") {
            cfg.bike_weight_kg = clamp(body.bike_weight_kg, 2, 50);
            tel.bike_weight_kg = cfg.bike_weight_kg;
          }
          tel.weight_source = "Manual";
        } else {
          tel.rider_weight_kg = 75.0;
          tel.bike_weight_kg = 9.0;
          tel.weight_source = "Auto";
        }
        recompute(false);
        pushLog("INFO", `Weight mode -> ${tel.weight_source} (${(tel.rider_weight_kg + tel.bike_weight_kg).toFixed(1)} kg)`);
        break;
      }
      case "/api/settings": {
        if (typeof body.min_grade_pct === "number") {
          cfg.min_grade_pct = clamp(body.min_grade_pct, -25, 0);
        }
        if (typeof body.max_grade_pct === "number") {
          cfg.max_grade_pct = clamp(body.max_grade_pct, 2, 30);
        }
        if (typeof body.advertised_name === "string" && body.advertised_name.trim()) {
          cfg.advertised_name = body.advertised_name.trim().slice(0, 48);
        }
        if (typeof body.preferred_ant_device_id === "number") {
          cfg.preferred_ant_device_id = clamp(Math.round(body.preferred_ant_device_id), 0, 65535);
        }
        if (typeof body.preferred_hrm_device_id === "number") {
          cfg.preferred_hrm_device_id = clamp(Math.round(body.preferred_hrm_device_id), 0, 65535);
        }
        state.restart_required =
          cfg.advertised_name !== initialStartupName ||
          cfg.preferred_ant_device_id !== 0 ||
          cfg.preferred_hrm_device_id !== 0;
        recompute(false);
        pushLog("INFO", `Trainer grade limits updated: ${cfg.min_grade_pct.toFixed(1)}% .. +${cfg.max_grade_pct.toFixed(1)}%`);
        break;
      }
      case "/api/simulator": {
        cfg.simulator_mode = Boolean(body.enabled);
        state.devices.trainer_connected = cfg.simulator_mode;
        recompute(false);
        pushLog("INFO", `Demo simulator ${cfg.simulator_mode ? "enabled" : "paused"}`);
        break;
      }
      case "/api/hrm": {
        cfg.hrm_enabled = Boolean(body.enabled);
        state.devices.hrm_connected = cfg.hrm_enabled;
        recompute(false);
        pushLog("INFO", `Demo HRM ${cfg.hrm_enabled ? "enabled" : "disabled"}`);
        break;
      }
      case "/api/ant/rescan": {
        pushLog("INFO", "Demo mode: ANT+ hardware rescan simulated (no physical USB accessed).");
        break;
      }
      case "/api/recording/toggle": {
        if (state.recording.active) {
          state.recording.active = false;
          state.recording.last_saved_file = "demo-session (memory only)";
          state.recording.file_path = null;
          pushLog("INFO", `Demo recording stopped (${state.recording.samples} simulated samples).`);
        } else {
          state.recording.active = true;
          state.recording.elapsed_sec = 0;
          state.recording.samples = 0;
          state.recording.file_path = "demo-session (memory only)";
          pushLog("INFO", "Demo recording started (in-memory only, nothing written to disk).");
        }
        break;
      }
      case "/api/ble/connect": {
        state.devices.ble_controller_state = "connected";
        state.devices.ble_controller_name = "Zwift Play (Demo)";
        pushLog("WARN", "Demo BLE controller simulated — in Zwift, pair controllers directly in-game.");
        break;
      }
      case "/api/ble/disconnect": {
        state.devices.ble_controller_state = "idle";
        state.devices.ble_controller_name = null;
        pushLog("INFO", "Demo BLE controller disconnected.");
        break;
      }
      case "/api/platform": {
        const nextMode = body.mode === "mywhoosh" ? "mywhoosh" : "zwift";
        cfg.platform_mode = nextMode;
        if (nextMode === "mywhoosh") {
          state.mywhoosh.obc_port = 51789;
          state.mywhoosh.obc_connected = true;
          state.mywhoosh.obc_app_name = "MyWhoosh 5.7 (Demo)";
          state.mywhoosh.dircon_ftms_active = cfg.mywhoosh_dircon_enabled;
          state.mywhoosh.dircon_ftms_connected = cfg.mywhoosh_dircon_enabled;
          pushLog("INFO", "Demo switched to MyWhoosh engine (OpenBikeControl active).");
        } else {
          state.mywhoosh.obc_port = 0;
          state.mywhoosh.obc_connected = false;
          state.mywhoosh.obc_app_name = null;
          state.mywhoosh.dircon_ftms_active = false;
          state.mywhoosh.dircon_ftms_connected = false;
          pushLog("INFO", "Demo switched to Zwift engine (DirCon + Virtual Shifting).");
        }
        recompute(false);
        break;
      }
      case "/api/mywhoosh/settings": {
        if (body.shift_mode === "myshift" || body.shift_mode === "local_gears") {
          cfg.mywhoosh_shift_mode = body.shift_mode;
          if (body.shift_mode === "local_gears" && typeof body.dircon_enabled !== "boolean") {
            cfg.mywhoosh_dircon_enabled = true;
          }
        }
        if (typeof body.dircon_enabled === "boolean") {
          cfg.mywhoosh_dircon_enabled = body.dircon_enabled;
          if (!body.dircon_enabled && cfg.mywhoosh_shift_mode === "local_gears") {
            cfg.mywhoosh_shift_mode = "myshift";
          }
        }
        state.mywhoosh.dircon_ftms_active =
          cfg.platform_mode === "mywhoosh" && cfg.mywhoosh_dircon_enabled;
        state.mywhoosh.dircon_ftms_connected = state.mywhoosh.dircon_ftms_active;
        if (typeof body.obc_name === "string" && body.obc_name.trim()) {
          cfg.mywhoosh_obc_name = body.obc_name.trim().slice(0, 48);
          state.mywhoosh.obc_advertised_name = cfg.mywhoosh_obc_name;
        }
        recompute(false);
        pushLog(
          "INFO",
          `Demo MyWhoosh settings updated (shift=${cfg.mywhoosh_shift_mode}, dircon=${cfg.mywhoosh_dircon_enabled}).`
        );
        break;
      }
      default:
        break;
    }

    const snap = cloneSnapshot();
    broadcast();
    return snap;
  }

  window.TRAINERSHIFT_DEMO_BACKEND = {
    getState: () => cloneSnapshot(),
    getLogs: () => state.logs.slice(),
    post: handlePost,
    subscribe: (fn) => {
      listeners.add(fn);
      fn(cloneSnapshot());
      return () => listeners.delete(fn);
    },
    setCourseProfile: (profile) => {
      courseProfile = profile;
      recompute(false);
      pushLog("INFO", `Demo course profile -> ${profile} (${state.telemetry.zwift_grade_pct.toFixed(1)}%)`);
      broadcast();
    },
  };

  // --------------------------------------------------------------------------
  // Barra interativa de perfil de pista (injetada logo abaixo da topbar)
  // --------------------------------------------------------------------------

  const DEMO_COPY = {
    en: {
      badge: "SIMULATION PREVIEW",
      hint: "Browser preview only (no real trainer/HRM) — download trainershift.exe to ride:",
      flat: "Flat 0%",
      rolling: "Rolling",
      climb: "Climb +6%",
      steep: "Alpe +10%",
      descent: "Descent -4%",
      download: "Download .exe",
      home: "← Home",
    },
    pt: {
      badge: "PRÉVIA SIMULADA",
      hint: "Apenas simulação (não conecta hardware real) — baixe o trainershift.exe para pedalar:",
      flat: "Plano 0%",
      rolling: "Ondulado",
      climb: "Subida +6%",
      steep: "Alpe +10%",
      descent: "Descida -4%",
      download: "Baixar .exe",
      home: "← Início",
    },
  };

  function getLang() {
    return (document.documentElement.lang || "").toLowerCase().startsWith("pt") ? "pt" : "en";
  }

  function mountDemoRibbon() {
    const topbar = document.querySelector(".topbar");
    if (!topbar || document.getElementById("demoRibbon")) return;

    const section = document.createElement("section");
    section.id = "demoRibbon";
    section.className = "neu-card demo-ribbon";
    section.innerHTML = `
      <div class="demo-ribbon-left">
        <span id="demoBadgeLbl" class="demo-pill-badge"></span>
        <span id="demoHintLbl" class="demo-hint-text"></span>
      </div>
      <div class="demo-ribbon-controls">
        <div class="demo-course-group neu-inset" role="group" aria-label="Course grade">
          <button type="button" class="demo-course-btn" data-course="flat"></button>
          <button type="button" class="demo-course-btn active" data-course="rolling"></button>
          <button type="button" class="demo-course-btn" data-course="climb"></button>
          <button type="button" class="demo-course-btn" data-course="steep"></button>
          <button type="button" class="demo-course-btn" data-course="descent"></button>
        </div>
        <div class="demo-nav-links">
          <a id="demoDownloadLink" class="soft-action-btn demo-nav-link" href="https://github.com/andrelima-arch/trainershift/releases/latest/download/trainershift.exe" rel="noopener noreferrer"></a>
          <a id="demoHomeLink" class="soft-action-btn btn-muted demo-nav-link" href="../"></a>
        </div>
      </div>
    `;
    topbar.insertAdjacentElement("afterend", section);

    function syncRibbonText() {
      const copy = DEMO_COPY[getLang()] || DEMO_COPY.en;
      const badge = document.getElementById("demoBadgeLbl");
      const hint = document.getElementById("demoHintLbl");
      const dl = document.getElementById("demoDownloadLink");
      const home = document.getElementById("demoHomeLink");
      if (badge) badge.textContent = copy.badge;
      if (hint) hint.textContent = copy.hint;
      if (dl) dl.textContent = copy.download;
      if (home) home.textContent = copy.home;
      section.querySelectorAll(".demo-course-btn").forEach((btn) => {
        const key = btn.dataset.course;
        if (copy[key]) btn.textContent = copy[key];
      });
    }

    section.querySelectorAll(".demo-course-btn").forEach((btn) => {
      btn.addEventListener("click", () => {
        const nextCourse = btn.dataset.course || "rolling";
        section.querySelectorAll(".demo-course-btn").forEach((b) => {
          b.classList.toggle("active", b === btn);
        });
        window.TRAINERSHIFT_DEMO_BACKEND.setCourseProfile(nextCourse);
        btn.blur();
      });
    });

    syncRibbonText();
    new MutationObserver(syncRibbonText).observe(document.documentElement, {
      attributes: true,
      attributeFilter: ["lang"],
    });
  }

  if (document.readyState === "loading") {
    document.addEventListener("DOMContentLoaded", mountDemoRibbon);
  } else {
    mountDemoRibbon();
  }
})();
