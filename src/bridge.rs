//! Orquestrador central do TrainerShift.
//!
//! Mantém o estado unificado em tempo real entre:
//! - Rolo Smart Trainer ANT+ FE-C (ou Simulador)
//! - Ponte automática Direct Connect / Marcha Virtual para o Zwift local
//! - Motor de Física de Marcha Virtual (com um único multiplicador `gear_factor`)
//! - Controle BLE opcional (Zwift Play / Zwift Click)
//! - Interface Cockpit WebSocket

use crate::ant_fec::{AntEvent, TrainerResistanceCommand, spawn_ant_worker};
use crate::ble_shifter::{BleShifterCommand, BleShifterEvent, spawn_ble_shifter_task};
use crate::cadence_filter::{CadencePhysicsFilter, CadenceSampleInput};
use crate::config::{
    AppConfig, ControlMode, GlobalShiftConfig, MyWhooshShiftMode, PlatformMode, sanitize_advertised_name,
    sanitize_obc_name,
};
use crate::dircon::{DirConEvent, TelemetryFrame};
use crate::engines::{
    self, ActiveEngineHandles,
    mywhoosh::{MyWhooshSessionState, MyWhooshSnapshot},
};
use crate::openbikecontrol::{
    ObcDeviceStatus, ObcEvent, ObcOutboundFrame, encode_button_state, encode_device_status,
};
use crate::physics::{
    NEUTRAL_PHYSICAL_RATIO, PhysicsInput, clamp_gear, compute_trainer_target,
    ratio_from_gear_index, shifted_gear,
};
use crate::session_log::{RecordingSnapshot, SampleRecord, SessionRecorder};
use serde::Serialize;
use std::collections::{HashSet, VecDeque};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;
use tokio::sync::{Mutex, RwLock, broadcast, mpsc, oneshot, watch};
use tracing::{debug, info, warn};

const MAX_LOG_LINES: usize = 60;

#[derive(Debug, Clone, Serialize)]
pub struct DeviceSnapshot {
    pub ant_stick_detected: bool,
    pub ant_stick_name: String,
    pub ant_stick_error: Option<String>,
    pub trainer_connected: bool,
    pub trainer_device_id: u16,
    pub hrm_connected: bool,
    pub hrm_device_id: u16,
    pub zwift_connected: bool,
    pub zwift_virtual_shifting_active: bool,
    pub zwift_advertised_name: String,
    pub ble_controller_state: String,
    pub ble_controller_name: Option<String>,
    pub ble_controller_error: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct TelemetrySnapshot {
    pub power_watts: u16,
    pub cadence_rpm: u8,
    pub heart_rate_bpm: u8,
    pub speed_kmh: f64,
    pub zwift_grade_pct: f64,
    pub gear_grade_offset_pct: f64,
    pub trainer_grade_pct: f64,
    pub trainer_basic_resistance_pct: f64,
    pub virtual_gear: u8,
    pub zwift_gear_ratio: f64,
    pub effective_gear_ratio: f64,
    pub gear_source: String,
    pub rider_weight_kg: f64,
    pub bike_weight_kg: f64,
    pub weight_source: String,
    pub power_history: Vec<u16>,
}

#[derive(Debug, Clone, Default)]
pub struct SettingsUpdate {
    pub min_grade_pct: Option<f64>,
    pub max_grade_pct: Option<f64>,
    pub advertised_name: Option<String>,
    pub preferred_ant_device_id: Option<u16>,
    pub preferred_hrm_device_id: Option<u16>,
}

#[derive(Debug, Clone, Default)]
pub struct MyWhooshSettingsUpdate {
    pub shift_mode: Option<MyWhooshShiftMode>,
    pub dircon_enabled: Option<bool>,
    pub obc_name: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct UiStateSnapshot {
    pub app_version: String,
    pub config: AppConfig,
    pub devices: DeviceSnapshot,
    pub mywhoosh: MyWhooshSnapshot,
    pub telemetry: TelemetrySnapshot,
    pub recording: RecordingSnapshot,
    pub logs: Vec<String>,
    pub restart_required: bool,
}

struct InternalState {
    config: AppConfig,
    // Dispositivos
    ant_stick_detected: bool,
    ant_stick_name: String,
    ant_stick_error: Option<String>,
    trainer_connected: bool,
    trainer_device_id: u16,
    hrm_connected: bool,
    hrm_device_id: u16,
    connected_dircon_clients: HashSet<u64>,
    active_vs_client: Option<u64>,
    zwift_virtual_shifting_active: bool,
    zwift_advertised_name: String,
    startup_preferred_ant_id: u16,
    startup_preferred_hrm_id: u16,
    ble_controller_state: String,
    ble_controller_name: Option<String>,
    ble_controller_error: Option<String>,
    mywhoosh: MyWhooshSessionState,
    // Telemetria e Física (peso/vento/crr/inclinação recebidos do app ou configurados)
    power_watts: u16,
    raw_power_watts: u16,
    cadence_rpm: u8,
    heart_rate_bpm: u8,
    smoothed_cadence_rpm: f64,
    cadence_filter: CadencePhysicsFilter,
    last_power_drop_log: Option<Instant>,
    last_cadence_diag_log: Option<Instant>,
    urgent_tx_rev: u64,
    trainer_speed_kmh: f64,
    trainer_speed_updated_at: Option<Instant>,
    zwift_grade_pct: f64,
    wind_mps: f64,
    crr: f64,
    cwa: f64,
    rider_weight_kg: f64,
    bike_weight_kg: f64,
    weight_source: String,
    last_zwift_rider_weight: Option<f64>,
    last_zwift_bike_weight: Option<f64>,
    zwift_gear_ratio: f64,
    gear_source: String,
    // Contadores para Cycling Power Measurement (0x2A63)
    cum_crank_revs: u16,
    crank_rev_accum: f64,
    last_crank_event_1024: u16,
    last_tel_instant: Instant,
    // Último cálculo físico
    virtual_gear: u8,
    effective_gear_ratio: f64,
    gear_grade_offset_pct: f64,
    trainer_grade_pct: f64,
    trainer_basic_resistance_pct: f64,
    ftms_basic_override_pct: Option<f64>,
    virtual_speed_kmh: f64,
    // Histórico de potência (últimos 60s para sparkline) e gravador de treino
    power_history: VecDeque<u16>,
    recorder: SessionRecorder,
    // Logs recentes
    logs: VecDeque<String>,
}

impl InternalState {
    fn new(config: AppConfig, advertised_name: String) -> Self {
        let initial_rider_kg = config.rider_weight_kg;
        let initial_bike_kg = config.bike_weight_kg;
        let startup_preferred_ant_id = config.preferred_ant_device_id;
        let startup_preferred_hrm_id = config.preferred_hrm_device_id;
        let initial_weight_src = if config.use_custom_weight {
            "Manual".to_string()
        } else {
            "Auto".to_string()
        };
        let mut s = Self {
            config,
            ant_stick_detected: false,
            ant_stick_name: "Procurando ANT+ USB...".into(),
            ant_stick_error: None,
            trainer_connected: false,
            trainer_device_id: 0,
            hrm_connected: false,
            hrm_device_id: 0,
            connected_dircon_clients: HashSet::new(),
            active_vs_client: None,
            zwift_virtual_shifting_active: false,
            zwift_advertised_name: advertised_name,
            startup_preferred_ant_id,
            startup_preferred_hrm_id,
            ble_controller_state: "idle".into(),
            ble_controller_name: None,
            ble_controller_error: None,
            mywhoosh: MyWhooshSessionState {
                obc_advertised_name: String::new(),
                ..Default::default()
            },
            power_watts: 0,
            raw_power_watts: 0,
            cadence_rpm: 0,
            heart_rate_bpm: 0,
            smoothed_cadence_rpm: CadencePhysicsFilter::NEUTRAL_CADENCE_RPM,
            cadence_filter: CadencePhysicsFilter::new(Instant::now()),
            last_power_drop_log: None,
            last_cadence_diag_log: None,
            urgent_tx_rev: 0,
            trainer_speed_kmh: 0.0,
            trainer_speed_updated_at: None,
            zwift_grade_pct: 0.0,
            wind_mps: 0.0,
            crr: 0.004,
            cwa: 0.51,
            rider_weight_kg: initial_rider_kg,
            bike_weight_kg: initial_bike_kg,
            weight_source: initial_weight_src,
            last_zwift_rider_weight: None,
            last_zwift_bike_weight: None,
            zwift_gear_ratio: NEUTRAL_PHYSICAL_RATIO,
            gear_source: "Default".into(),
            cum_crank_revs: 0,
            crank_rev_accum: 0.0,
            last_crank_event_1024: 0,
            last_tel_instant: Instant::now(),
            virtual_gear: 11,
            effective_gear_ratio: NEUTRAL_PHYSICAL_RATIO,
            gear_grade_offset_pct: 0.0,
            trainer_grade_pct: 0.0,
            trainer_basic_resistance_pct: 20.0,
            ftms_basic_override_pct: None,
            virtual_speed_kmh: 0.0,
            power_history: VecDeque::from(vec![0u16; 60]),
            recorder: SessionRecorder::default(),
            logs: VecDeque::with_capacity(MAX_LOG_LINES),
        };
        s.recompute_physics();
        s
    }

    fn push_log(&mut self, msg: impl Into<String>) {
        let msg = msg.into();
        self.recorder.record_event(&msg);
        self.push_log_line(msg);
        self.report_recording_error();
    }

    fn push_log_line(&mut self, msg: String) {
        if self.logs.len() >= MAX_LOG_LINES {
            self.logs.pop_front();
        }
        self.logs.push_back(msg);
    }

    /// Mostra uma vez o primeiro erro de escrita da gravação (sem tentar gravá-lo).
    fn report_recording_error(&mut self) {
        if let Some(err) = self.recorder.take_new_error() {
            self.push_log_line(format!(
                "Erro ao gravar o treino ({}); gravação parada de escrever — pare e inicie de novo",
                err
            ));
        }
    }

    fn record_second_tick(&mut self) {
        if self.power_history.len() >= 60 {
            self.power_history.pop_front();
        }
        self.power_history.push_back(self.power_watts);

        if self.recorder.is_active() {
            let speed = if self.virtual_speed_kmh > 0.1 {
                self.virtual_speed_kmh
            } else {
                self.trainer_speed_kmh
            };
            let trainer_speed_age_ms = self.trainer_speed_updated_at.map(|ts| {
                ts.elapsed()
                    .as_millis()
                    .min(u32::MAX as u128) as u32
            });
            self.recorder.record_sample(SampleRecord {
                kind: "sample",
                t_sec: 0.0,
                power: self.power_watts,
                raw_power: self.raw_power_watts,
                cadence: self.cadence_rpm,
                physics_cadence_rpm: (self.smoothed_cadence_rpm * 10.0).round() / 10.0,
                cadence_filter_state: self.cadence_filter.state(),
                heart_rate_bpm: self.heart_rate_bpm,
                hrm_connected: self.hrm_connected,
                speed_kmh: (speed * 10.0).round() / 10.0,
                trainer_speed_kmh: (self.trainer_speed_kmh * 10.0).round() / 10.0,
                trainer_speed_age_ms,
                virtual_gear: self.virtual_gear,
                zwift_ratio: (self.zwift_gear_ratio * 100.0).round() / 100.0,
                gear_factor: (self.config.gear_factor * 100.0).round() / 100.0,
                effective_ratio: (self.effective_gear_ratio * 100.0).round() / 100.0,
                zwift_grade_pct: (self.zwift_grade_pct * 100.0).round() / 100.0,
                gear_offset_pct: (self.gear_grade_offset_pct * 100.0).round() / 100.0,
                trainer_grade_pct: (self.trainer_grade_pct * 100.0).round() / 100.0,
                trainer_basic_pct: (self.trainer_basic_resistance_pct * 10.0).round() / 10.0,
                control_mode: self.config.control_mode,
                trainer_connected: self.trainer_connected,
                fec_loss_pct: crate::signal::snapshot()
                    .fec
                    .loss_pct
                    .map(|p| (p * 10.0).round() / 10.0),
                zwift_connected: !self.connected_dircon_clients.is_empty(),
                zwift_vs_active: self.zwift_virtual_shifting_active,
            });
            self.report_recording_error();
        }
    }

    /// Processa pesos recebidos do Zwift (`PhysicalParam`).
    /// Retorna `(ui_changed, config_changed)`:
    /// - Em modo Manual (`use_custom_weight == true`), apenas memoriza os últimos valores do Zwift
    ///   sem alterar o peso ativo nem o arquivo de configuração.
    /// - Em modo Auto (`use_custom_weight == false`), sincroniza o peso ativo e atualiza o peso
    ///   salvo em `config` para evitar queda de volta ao padrão (75+9) em reconexões ou ao reiniciar.
    fn apply_zwift_weights(
        &mut self,
        rider_kg: Option<f64>,
        bike_kg: Option<f64>,
    ) -> (bool, bool) {
        let mut seen_valid = false;
        let mut weight_changed = false;

        if let Some(bw) = bike_kg
            && bw.is_finite() && (2.0..=50.0).contains(&bw) {
                let bw = (bw * 10.0).round() / 10.0;
                self.last_zwift_bike_weight = Some(bw);
                seen_valid = true;
                if !self.config.use_custom_weight && (self.bike_weight_kg - bw).abs() >= 0.05 {
                    self.bike_weight_kg = bw;
                    self.config.bike_weight_kg = bw;
                    weight_changed = true;
                }
            }

        if let Some(rw) = rider_kg
            && rw.is_finite() && (30.0..=250.0).contains(&rw) {
                let rw = (rw * 10.0).round() / 10.0;
                self.last_zwift_rider_weight = Some(rw);
                seen_valid = true;
                if !self.config.use_custom_weight && (self.rider_weight_kg - rw).abs() >= 0.05 {
                    self.rider_weight_kg = rw;
                    self.config.rider_weight_kg = rw;
                    weight_changed = true;
                }
            }

        let mut ui_changed = weight_changed;
        if !self.config.use_custom_weight && seen_valid && self.weight_source != "Zwift" {
            self.weight_source = "Zwift".into();
            ui_changed = true;
        }

        (ui_changed, weight_changed)
    }

    /// Alterna entre modo Manual e Auto Zwift (e opcionalmente atualiza valores manuais).
    fn apply_weight_setting(
        &mut self,
        rider_weight_kg: Option<f64>,
        bike_weight_kg: Option<f64>,
        use_custom_weight: bool,
    ) {
        self.config.use_custom_weight = use_custom_weight;

        if use_custom_weight {
            let rw = rider_weight_kg
                .filter(|v| v.is_finite())
                .unwrap_or(self.rider_weight_kg)
                .clamp(30.0, 250.0);
            let bw = bike_weight_kg
                .filter(|v| v.is_finite())
                .unwrap_or(self.bike_weight_kg)
                .clamp(2.0, 50.0);
            let rw = (rw * 10.0).round() / 10.0;
            let bw = (bw * 10.0).round() / 10.0;

            self.config.rider_weight_kg = rw;
            self.config.bike_weight_kg = bw;
            self.rider_weight_kg = rw;
            self.bike_weight_kg = bw;
            self.weight_source = "Manual".into();
        } else {
            let rw = self
                .last_zwift_rider_weight
                .unwrap_or(self.config.rider_weight_kg);
            let bw = self
                .last_zwift_bike_weight
                .unwrap_or(self.config.bike_weight_kg);
            self.rider_weight_kg = rw;
            self.bike_weight_kg = bw;
            self.config.rider_weight_kg = rw;
            self.config.bike_weight_kg = bw;
            self.weight_source = if self.last_zwift_rider_weight.is_some()
                || self.last_zwift_bike_weight.is_some()
            {
                "Zwift".into()
            } else {
                "Auto".into()
            };
        }
    }

    /// Aplica ajustes de configuração (limites de inclinação em tempo real + rede/IDs ANT+ ao reiniciar).
    /// Retorna `(grade_changed, restart_fields_changed)`.
    fn apply_settings(&mut self, upd: SettingsUpdate) -> (bool, bool) {
        let prev_min = self.config.min_grade_pct;
        let prev_max = self.config.max_grade_pct;
        let prev_name = self.config.advertised_name.clone();
        let prev_ant = self.config.preferred_ant_device_id;
        let prev_hrm = self.config.preferred_hrm_device_id;

        if let Some(min_g) = upd.min_grade_pct
            && min_g.is_finite()
        {
            let v = (min_g.clamp(-25.0, 0.0) * 10.0).round() / 10.0;
            self.config.min_grade_pct = if v == 0.0 { 0.0 } else { v };
        }
        if let Some(max_g) = upd.max_grade_pct
            && max_g.is_finite()
        {
            self.config.max_grade_pct = (max_g.clamp(2.0, 30.0) * 10.0).round() / 10.0;
        }
        if let Some(name) = upd.advertised_name {
            self.config.advertised_name = sanitize_advertised_name(&name);
        }
        if let Some(id) = upd.preferred_ant_device_id {
            self.config.preferred_ant_device_id = id;
        }
        if let Some(id) = upd.preferred_hrm_device_id {
            self.config.preferred_hrm_device_id = id;
        }

        self.config.sanitize();

        let grade_changed = (self.config.min_grade_pct - prev_min).abs() >= 0.05
            || (self.config.max_grade_pct - prev_max).abs() >= 0.05;
        let restart_fields_changed = self.config.advertised_name != prev_name
            || self.config.preferred_ant_device_id != prev_ant
            || self.config.preferred_hrm_device_id != prev_hrm;

        (grade_changed, restart_fields_changed)
    }

    fn restart_required(&self) -> bool {
        self.config.advertised_name != self.zwift_advertised_name
            || self.config.preferred_ant_device_id != self.startup_preferred_ant_id
            || self.config.preferred_hrm_device_id != self.startup_preferred_hrm_id
    }

    /// Ao desconectar o app de treino, mantém o último peso conhecido (sem voltar ao padrão 75+9),
    /// mas relaxa inclinação/vento para 0% para não deixar o rolo travado na última subida.
    fn on_training_app_disconnected(&mut self) {
        self.zwift_virtual_shifting_active = false;
        self.active_vs_client = None;
        self.last_zwift_rider_weight = None;
        self.last_zwift_bike_weight = None;
        self.zwift_grade_pct = 0.0;
        self.wind_mps = 0.0;
        self.crr = 0.004;
        self.cwa = 0.51;
        self.ftms_basic_override_pct = None;
        if !self.config.use_custom_weight {
            self.weight_source = "Auto".into();
        }
    }

    /// Aplica comando FTMS Simulation somente quando o protocolo nativo Zwift Virtual Shifting
    /// NÃO está ativo (evita disputa entre FTMS 0x11 e Zwift HubCommand 0x04).
    fn apply_ftms_simulation(
        &mut self,
        wind_mps: f64,
        grade_pct: f64,
        crr: f64,
        cw: f64,
    ) -> bool {
        if self.zwift_virtual_shifting_active {
            debug!(
                "Ignorando FTMS Simulation ({:+.1}%) pois Zwift Virtual Shifting (0x04) está ativo",
                grade_pct
            );
            return false;
        }
        self.ftms_basic_override_pct = None;
        self.wind_mps = wind_mps;
        self.zwift_grade_pct = grade_pct;
        if crr > 0.0005 {
            self.crr = crr;
        }
        if cw > 0.05 {
            self.cwa = cw;
        }
        true
    }

    /// Aplica comando FTMS Basic Resistance (0x04) preservando o valor através de `recompute_physics()`
    /// quando o protocolo nativo Zwift Virtual Shifting NÃO está ativo.
    fn apply_ftms_basic_resistance(&mut self, level: f64) -> bool {
        if self.zwift_virtual_shifting_active {
            debug!(
                "Ignorando FTMS Basic Resistance ({:.1}%) pois Zwift Virtual Shifting (0x04) está ativo",
                level
            );
            return false;
        }
        self.ftms_basic_override_pct = Some(level.clamp(0.0, 100.0));
        true
    }

    fn apply_ble_status(
        &mut self,
        state: String,
        device_name: Option<String>,
        error: Option<String>,
    ) {
        let prev_state = std::mem::replace(&mut self.ble_controller_state, state);
        self.ble_controller_name = device_name.clone();
        self.ble_controller_error = error.clone();

        match self.ble_controller_state.as_str() {
            "connected" => {
                if let Some(name) = device_name {
                    self.push_log(format!("Controle BLE conectado: {}", name));
                }
                if self.config.platform_mode == PlatformMode::Zwift
                    && !self.connected_dircon_clients.is_empty()
                {
                    self.push_log(
                        "Aviso: controle BLE preso no TrainerShift enquanto o Zwift está conectado — o Zwift não conseguirá parear este controle.",
                    );
                }
            }
            "idle" => {
                self.mywhoosh.on_controller_disconnected();
                if let Some(err) = error {
                    self.push_log(format!("Controle BLE: {}", err));
                } else if prev_state != "idle" {
                    if self.config.platform_mode == PlatformMode::Zwift {
                        self.push_log(
                            "Controle BLE desconectado — Bluetooth liberado para o Zwift.",
                        );
                    } else {
                        self.push_log("Controle BLE desconectado.");
                    }
                }
            }
            _ => {}
        }
    }

    fn apply_ble_shift(&mut self, delta: i8) -> bool {
        if self.ble_controller_state != "connected" {
            return false;
        }
        let next = shifted_gear(self.virtual_gear, delta);
        self.zwift_gear_ratio = ratio_from_gear_index(next);
        self.gear_source = "BLE".into();
        true
    }

    fn mark_urgent_tx(&mut self) {
        self.urgent_tx_rev = self.urgent_tx_rev.wrapping_add(1);
    }

    #[allow(clippy::too_many_arguments)]
    fn apply_ant_telemetry(
        &mut self,
        power_watts: u16,
        raw_power_watts: u16,
        cadence_rpm: u8,
        speed_kmh: f64,
        speed_updated_at: Option<Instant>,
        page19_progressed: bool,
        now: Instant,
    ) -> TrainerResistanceCommand {
        let prev_raw = self.raw_power_watts;
        let dt = now
            .saturating_duration_since(self.last_tel_instant)
            .as_secs_f64()
            .clamp(0.0, 2.0);
        self.last_tel_instant = now;
        self.power_watts = power_watts;
        self.raw_power_watts = raw_power_watts;
        // Cadência transmitida ao Zwift/MyWhoosh/UI permanece 100% fiel ao sensor (sem alterar).
        self.cadence_rpm = cadence_rpm;
        self.trainer_speed_kmh = speed_kmh;
        self.trainer_speed_updated_at = speed_updated_at;

        // Diagnóstico discreto no .jsonl para quedas abruptas (ex.: 500 W → 0 W)
        if prev_raw >= 250
            && raw_power_watts == 0
            && self.last_power_drop_log.is_none_or(|t| {
                now.saturating_duration_since(t) >= std::time::Duration::from_secs(5)
            })
        {
            self.last_power_drop_log = Some(now);
            let diag = format!(
                "diag: queda abrupta de potência bruta {}W→0W (reportada={}W, cad={}rpm, vel={:.1}km/h, grade={:+.1}%)",
                prev_raw, power_watts, cadence_rpm, speed_kmh, self.trainer_grade_pct
            );
            debug!("{}", diag);
            self.recorder.record_event(&diag);
            self.report_recording_error();
        }

        // Proteção de cadência exclusiva da malha de resistência física (4 estados).
        let filter_out = self.cadence_filter.update(CadenceSampleInput {
            raw_cadence_rpm: cadence_rpm,
            power_watts,
            trainer_speed_kmh: speed_kmh,
            speed_updated_at,
            page19_progressed,
            now,
        });
        self.smoothed_cadence_rpm = filter_out.physics_cadence_rpm;

        if let Some(reason) = filter_out.transition_reason {
            let cooldown_ok = reason == "recuperacao_confirmada"
                || self.last_cadence_diag_log.is_none_or(|t| {
                    now.saturating_duration_since(t) >= std::time::Duration::from_secs(10)
                });
            if cooldown_ok {
                self.last_cadence_diag_log = Some(now);
                let age_str = speed_updated_at
                    .map(|ts| format!("{}ms", now.saturating_duration_since(ts).as_millis()))
                    .unwrap_or_else(|| "none".into());
                let diag = format!(
                    "diag: filtro cadência física → {} ({}, raw={}rpm, phys={:.1}rpm, P={}W, vel={:.1}km/h@{})",
                    filter_out.state.as_str(),
                    reason,
                    cadence_rpm,
                    filter_out.physics_cadence_rpm,
                    power_watts,
                    speed_kmh,
                    age_str
                );
                debug!("{}", diag);
                self.recorder.record_event(&diag);
                self.report_recording_error();
            }
        }

        if cadence_rpm > 0 {
            self.crank_rev_accum += (cadence_rpm as f64 / 60.0) * dt;
            let whole = self.crank_rev_accum.floor() as u16;
            if whole > 0 {
                self.crank_rev_accum -= whole as f64;
                self.cum_crank_revs = self.cum_crank_revs.wrapping_add(whole);
                let ticks =
                    ((whole as f64 / (cadence_rpm as f64 / 60.0)) * 1024.0).round() as u16;
                self.last_crank_event_1024 = self.last_crank_event_1024.wrapping_add(ticks);
            }
        }

        self.recompute_physics()
    }

    fn recompute_physics(&mut self) -> TrainerResistanceCommand {
        // No modo MyWhoosh + MyShift, o próprio MyWhoosh aplica as marchas virtuais
        // antes de enviar a simulação FTMS: mantemos o offset interno neutro para evitar dupla marcha.
        let myshift_passthrough = self.config.platform_mode == PlatformMode::Mywhoosh
            && self.config.mywhoosh_shift_mode == MyWhooshShiftMode::Myshift;
        let (input_gear_ratio, input_gear_factor) = if myshift_passthrough {
            (NEUTRAL_PHYSICAL_RATIO, 1.0)
        } else {
            (self.zwift_gear_ratio, self.config.gear_factor)
        };

        let out = compute_trainer_target(&PhysicsInput {
            zwift_grade_pct: self.zwift_grade_pct,
            wind_mps: self.wind_mps,
            crr: self.crr,
            cwa: self.cwa,
            rider_weight_kg: self.rider_weight_kg,
            bike_weight_kg: self.bike_weight_kg,
            zwift_gear_ratio: input_gear_ratio,
            gear_factor: input_gear_factor,
            cadence_rpm: self.cadence_rpm as f64,
            smoothed_cadence_rpm: self.smoothed_cadence_rpm,
            control_mode: self.config.control_mode,
            min_trainer_grade_pct: self.config.min_grade_pct,
            max_trainer_grade_pct: self.config.max_grade_pct,
        });

        let basic_pct = self
            .ftms_basic_override_pct
            .unwrap_or(out.target_basic_resistance_pct);

        self.virtual_gear = out.virtual_gear;
        self.effective_gear_ratio = out.effective_gear_ratio;
        self.gear_grade_offset_pct = out.gear_grade_offset_pct;
        self.trainer_grade_pct = out.target_grade_pct;
        self.trainer_basic_resistance_pct = basic_pct;
        self.virtual_speed_kmh = out.virtual_speed_kmh;

        TrainerResistanceCommand {
            mode: self.config.control_mode,
            grade_pct: out.target_grade_pct,
            crr: self.crr,
            cwa: self.cwa,
            basic_resistance_pct: basic_pct,
            wind_mps: self.wind_mps,
            rider_weight_kg: self.rider_weight_kg,
            bike_weight_kg: self.bike_weight_kg,
            urgent_rev: self.urgent_tx_rev,
        }
    }

    fn snapshot(&self) -> UiStateSnapshot {
        UiStateSnapshot {
            app_version: env!("CARGO_PKG_VERSION").to_string(),
            config: self.config.clone(),
            devices: DeviceSnapshot {
                ant_stick_detected: self.ant_stick_detected,
                ant_stick_name: self.ant_stick_name.clone(),
                ant_stick_error: self.ant_stick_error.clone(),
                trainer_connected: self.trainer_connected,
                trainer_device_id: self.trainer_device_id,
                hrm_connected: self.hrm_connected,
                hrm_device_id: self.hrm_device_id,
                zwift_connected: !self.connected_dircon_clients.is_empty(),
                zwift_virtual_shifting_active: self.zwift_virtual_shifting_active,
                zwift_advertised_name: self.zwift_advertised_name.clone(),
                ble_controller_state: self.ble_controller_state.clone(),
                ble_controller_name: self.ble_controller_name.clone(),
                ble_controller_error: self.ble_controller_error.clone(),
            },
            mywhoosh: self.mywhoosh.snapshot(
                self.config.platform_mode == PlatformMode::Mywhoosh
                    && self.mywhoosh.dircon_ftms_active
                    && !self.connected_dircon_clients.is_empty(),
            ),
            telemetry: TelemetrySnapshot {
                power_watts: self.power_watts,
                cadence_rpm: self.cadence_rpm,
                heart_rate_bpm: self.heart_rate_bpm,
                speed_kmh: if self.virtual_speed_kmh > 0.1 {
                    self.virtual_speed_kmh
                } else {
                    self.trainer_speed_kmh
                },
                zwift_grade_pct: self.zwift_grade_pct,
                gear_grade_offset_pct: self.gear_grade_offset_pct,
                trainer_grade_pct: self.trainer_grade_pct,
                trainer_basic_resistance_pct: self.trainer_basic_resistance_pct,
                virtual_gear: self.virtual_gear,
                zwift_gear_ratio: self.zwift_gear_ratio,
                effective_gear_ratio: self.effective_gear_ratio,
                gear_source: self.gear_source.clone(),
                rider_weight_kg: self.rider_weight_kg,
                bike_weight_kg: self.bike_weight_kg,
                weight_source: self.weight_source.clone(),
                power_history: self.power_history.iter().copied().collect(),
            },
            recording: self.recorder.snapshot(),
            logs: self.logs.iter().cloned().collect(),
            restart_required: self.restart_required(),
        }
    }
}

/// Aplica uma atualização parcial de configurações do MyWhoosh mantendo invariantes
/// entre `mywhoosh_shift_mode` e `mywhoosh_dircon_enabled`.
/// Retorna `(shift_changed, net_changed)`.
pub(crate) fn apply_mywhoosh_settings_update(
    config: &mut AppConfig,
    upd: MyWhooshSettingsUpdate,
) -> (bool, bool) {
    let prev_shift = config.mywhoosh_shift_mode;
    let prev_dircon = config.mywhoosh_dircon_enabled;
    let prev_obc_name = config.mywhoosh_obc_name.clone();

    if let Some(sm) = upd.shift_mode {
        config.mywhoosh_shift_mode = sm;
        // Marchas Locais (24v) exigem que o TrainerShift controle o rolo ANT+ via DirCon FTMS.
        if sm == MyWhooshShiftMode::LocalGears && upd.dircon_enabled.is_none() {
            config.mywhoosh_dircon_enabled = true;
        }
    }
    if let Some(de) = upd.dircon_enabled {
        config.mywhoosh_dircon_enabled = de;
        // Sem Ponte Rolo ANT+, o MyWhoosh assume o rolo diretamente -> usa MyShift.
        if !de && config.mywhoosh_shift_mode == MyWhooshShiftMode::LocalGears {
            config.mywhoosh_shift_mode = MyWhooshShiftMode::Myshift;
        }
    }
    if let Some(name) = upd.obc_name {
        config.mywhoosh_obc_name = sanitize_obc_name(&name);
    }
    config.sanitize();

    let shift_changed = config.mywhoosh_shift_mode != prev_shift;
    let net_changed =
        config.mywhoosh_dircon_enabled != prev_dircon || config.mywhoosh_obc_name != prev_obc_name;
    (shift_changed, net_changed)
}

/// Indica se o worker ANT+ USB deve liberar o dongle (fechando a interface USB)
/// para que o MyWhoosh use o ANT+ nativamente (Rolo FE-C + Monitor Cardíaco HRM).
pub fn should_release_ant_usb(config: &AppConfig) -> bool {
    config.platform_mode == PlatformMode::Mywhoosh && !config.mywhoosh_dircon_enabled
}

#[derive(Clone)]
pub struct Bridge {
    state: Arc<RwLock<InternalState>>,
    ant_cmd_tx: watch::Sender<TrainerResistanceCommand>,
    simulator_flag: Arc<AtomicBool>,
    rescan_flag: Arc<AtomicBool>,
    hrm_enabled_flag: Arc<AtomicBool>,
    ant_release_flag: Arc<AtomicBool>,
    ble_cmd_tx: mpsc::UnboundedSender<BleShifterCommand>,
    ui_tx: broadcast::Sender<UiStateSnapshot>,
    active_engine: Arc<Mutex<ActiveEngineHandles>>,
    dircon_ev_tx: mpsc::UnboundedSender<DirConEvent>,
    dircon_tel_tx: broadcast::Sender<TelemetryFrame>,
    obc_ev_tx: mpsc::UnboundedSender<ObcEvent>,
    obc_out_tx: broadcast::Sender<ObcOutboundFrame>,
    obc_status: Arc<RwLock<ObcDeviceStatus>>,
    enable_mdns: bool,
}

impl Bridge {
    pub async fn start(config: AppConfig) -> anyhow::Result<Self> {
        Self::start_with_mdns(config, true).await
    }

    pub(crate) async fn start_with_mdns(
        mut config: AppConfig,
        enable_mdns: bool,
    ) -> anyhow::Result<Self> {
        config.sanitize();
        let (dircon_ev_tx, mut dircon_ev_rx) = mpsc::unbounded_channel::<DirConEvent>();
        let (dircon_tel_tx, _) = broadcast::channel::<TelemetryFrame>(32);
        let (obc_ev_tx, mut obc_ev_rx) = mpsc::unbounded_channel::<ObcEvent>();
        let (obc_out_tx, _) = broadcast::channel::<ObcOutboundFrame>(64);
        let obc_status = Arc::new(RwLock::new(ObcDeviceStatus::default()));
        let (ant_ev_tx, mut ant_ev_rx) = mpsc::unbounded_channel::<AntEvent>();
        let (ble_cmd_tx, ble_cmd_rx) = mpsc::unbounded_channel::<BleShifterCommand>();
        let (ble_ev_tx, mut ble_ev_rx) = mpsc::unbounded_channel::<BleShifterEvent>();
        let (ui_tx, _) = broadcast::channel::<UiStateSnapshot>(32);

        let (engine_handles, engine_info) = engines::start_engine(
            &config,
            dircon_ev_tx.clone(),
            dircon_tel_tx.clone(),
            obc_ev_tx.clone(),
            obc_out_tx.clone(),
            Arc::clone(&obc_status),
            enable_mdns,
        )
        .await?;

        let simulator_flag = Arc::new(AtomicBool::new(config.simulator_mode));
        let rescan_flag = Arc::new(AtomicBool::new(false));
        let hrm_enabled_flag = Arc::new(AtomicBool::new(config.hrm_enabled));
        let ant_release_flag = Arc::new(AtomicBool::new(should_release_ant_usb(&config)));

        let mut initial = InternalState::new(
            config.clone(),
            engine_info.advertised_dircon_name.clone(),
        );
        initial.mywhoosh.obc_advertised_name = engine_info.obc_advertised_name;
        initial.mywhoosh.obc_port = engine_info.obc_port;
        initial.mywhoosh.dircon_ftms_active = engine_info.dircon_ftms_active;
        let initial_cmd = initial.recompute_physics();
        // Inicia gravação automática de 1 arquivo de log por abertura do aplicativo
        match initial.recorder.start(
            initial.config.gear_factor,
            initial.rider_weight_kg,
            initial.bike_weight_kg,
            initial.config.control_mode,
            initial.trainer_device_id,
            &initial.zwift_advertised_name,
        ) {
            Ok(path) => {
                info!("Log automático da sessão iniciado em: {}", path);
                initial.push_log_line(format!("Gravando log da sessão → {}", path));
            }
            Err(err) => {
                warn!("Falha ao iniciar log automático da sessão: {}", err);
                initial.push_log_line(format!(
                    "Aviso: não foi possível iniciar o log automático ({})",
                    err
                ));
            }
        }
        initial.push_log(engine_info.startup_log);

        let (ant_cmd_tx, ant_cmd_rx) = watch::channel(initial_cmd);
        let state = Arc::new(RwLock::new(initial));
        let active_engine = Arc::new(Mutex::new(engine_handles));

        // Inicia worker ANT+ USB (Canal 0 FE-C + Canal 1 HRM em thread dedicada)
        spawn_ant_worker(
            ant_ev_tx,
            ant_cmd_rx,
            Arc::clone(&simulator_flag),
            Arc::clone(&rescan_flag),
            Arc::clone(&hrm_enabled_flag),
            Arc::clone(&ant_release_flag),
            config.preferred_ant_device_id,
            config.preferred_hrm_device_id,
        );

        // Inicia task BLE opcional para Zwift Play / Click
        spawn_ble_shifter_task(ble_cmd_rx, ble_ev_tx);

        // Task central de eventos (ANT+ <-> DirCon <-> OpenBikeControl <-> BLE <-> UI)
        let state_loop = Arc::clone(&state);
        let ant_cmd_loop = ant_cmd_tx.clone();
        let ui_tx_loop = ui_tx.clone();
        let dircon_tel_loop = dircon_tel_tx.clone();
        let obc_out_loop = obc_out_tx.clone();
        let obc_status_loop = Arc::clone(&obc_status);

        tokio::spawn(async move {
            let mut ui_tick = tokio::time::interval(std::time::Duration::from_millis(250));
            let mut dircon_tick = tokio::time::interval(std::time::Duration::from_millis(250));
            let mut one_sec_tick = tokio::time::interval(std::time::Duration::from_secs(1));

            loop {
                tokio::select! {
                    Some(ev) = ant_ev_rx.recv() => {
                        let mut s = state_loop.write().await;
                        match ev {
                            AntEvent::StickStatus { detected, name, error } => {
                                let changed = s.ant_stick_detected != detected || s.ant_stick_name != name;
                                s.ant_stick_detected = detected;
                                s.ant_stick_name = name.clone();
                                s.ant_stick_error = error.clone();
                                if changed {
                                    if detected {
                                        s.push_log(format!("ANT+ pronto: {}", name));
                                    } else if let Some(err) = error {
                                        s.push_log(format!("ANT+: {}", err));
                                    }
                                }
                            }
                            AntEvent::TrainerConnected { device_id } => {
                                let switched_trainer =
                                    s.trainer_device_id != 0 && s.trainer_device_id != device_id;
                                s.trainer_connected = true;
                                s.trainer_device_id = device_id;
                                if switched_trainer {
                                    let now = Instant::now();
                                    s.cadence_filter.reset(now);
                                    s.smoothed_cadence_rpm = s.cadence_filter.physics_cadence_rpm();
                                    s.trainer_speed_kmh = 0.0;
                                    s.trainer_speed_updated_at = None;
                                }
                                s.push_log(format!("Smart Trainer ANT+ FE-C conectado (ID {})", device_id));
                                s.mark_urgent_tx();
                                let cmd = s.recompute_physics();
                                let _ = ant_cmd_loop.send(cmd);
                            }
                            AntEvent::TrainerDisconnected => {
                                if s.trainer_connected {
                                    s.push_log("Smart Trainer ANT+ desconectado");
                                }
                                s.trainer_connected = false;
                                s.power_watts = 0;
                                s.raw_power_watts = 0;
                                s.cadence_rpm = 0;
                                s.trainer_speed_kmh = 0.0;
                                s.trainer_speed_updated_at = None;
                                s.cadence_filter.reset(Instant::now());
                                s.smoothed_cadence_rpm = s.cadence_filter.physics_cadence_rpm();
                            }
                            AntEvent::Telemetry {
                                power_watts,
                                raw_power_watts,
                                cadence_rpm,
                                speed_kmh,
                                speed_updated_at,
                                page19_progressed,
                            } => {
                                let now = Instant::now();
                                let cmd = s.apply_ant_telemetry(
                                    power_watts,
                                    raw_power_watts,
                                    cadence_rpm,
                                    speed_kmh,
                                    speed_updated_at,
                                    page19_progressed,
                                    now,
                                );
                                let _ = ant_cmd_loop.send(cmd);
                                // Telemetria periódica já é enviada à UI pelo ui_tick (250ms),
                                // evitando flood de serialização JSON no WebSocket.
                                continue;
                            }
                            AntEvent::TrainerResynced { gap } => {
                                s.push_log(format!(
                                    "diag: sinal do rolo falhou e voltou após {:.1} s",
                                    gap.as_secs_f64()
                                ));
                            }
                            AntEvent::HrmConnected { device_id } => {
                                let was_connected = s.hrm_connected;
                                let prev_id = s.hrm_device_id;
                                s.hrm_connected = true;
                                s.hrm_device_id = device_id;
                                if !was_connected {
                                    s.push_log(format!(
                                        "Monitor Cardíaco ANT+ HRM conectado (ID {})",
                                        device_id
                                    ));
                                } else if prev_id != device_id && device_id != 0 {
                                    s.push_log(format!(
                                        "Monitor Cardíaco ANT+ HRM trocou de sensor (ID {} → {})",
                                        prev_id, device_id
                                    ));
                                }
                            }
                            AntEvent::HrmDisconnected => {
                                if s.hrm_connected {
                                    s.push_log("Monitor Cardíaco ANT+ HRM desconectado");
                                }
                                s.hrm_connected = false;
                                s.heart_rate_bpm = 0;
                            }
                            AntEvent::HeartRate { bpm } => {
                                s.heart_rate_bpm = bpm;
                                continue;
                            }
                        }
                        let _ = ui_tx_loop.send(s.snapshot());
                    }

                    Some(ev) = dircon_ev_rx.recv() => {
                        let mut s = state_loop.write().await;
                        let mut push_ui_now = true;
                        match ev {
                            DirConEvent::ClientConnected { client_id, addr } => {
                                s.connected_dircon_clients.insert(client_id);
                                s.push_log(format!("App de treino conectado ({})", addr.ip()));
                            }
                            DirConEvent::ClientDisconnected { client_id } => {
                                s.connected_dircon_clients.remove(&client_id);
                                if s.connected_dircon_clients.is_empty() {
                                    s.on_training_app_disconnected();
                                    s.mark_urgent_tx();
                                    let reset_cmd = s.recompute_physics();
                                    let _ = ant_cmd_loop.send(reset_cmd);
                                    s.push_log("App de treino desconectado (inclinação relaxada para 0%)");
                                } else if s.active_vs_client == Some(client_id) {
                                    s.active_vs_client = None;
                                    s.zwift_virtual_shifting_active = false;
                                }
                            }
                            DirConEvent::ZwiftHandshakeCompleted { client_id } => {
                                if s.config.platform_mode != PlatformMode::Zwift {
                                    continue;
                                }
                                s.active_vs_client = Some(client_id);
                                s.zwift_virtual_shifting_active = true;
                                s.ftms_basic_override_pct = None;
                                s.gear_source = "Zwift".into();
                                s.push_log("Marcha Virtual nativa do Zwift ativada!");
                                if s.ble_controller_state != "idle" {
                                    s.push_log(
                                        "Aviso: controle BLE ativo no TrainerShift — desconecte-o aqui para o Zwift enxergar o Zwift Play.",
                                    );
                                }
                            }
                            DirConEvent::ZwiftCommand { client_id, cmd } => {
                                if s.config.platform_mode != PlatformMode::Zwift {
                                    continue;
                                }
                                // Se outro cliente mais antigo mandar comando após novo handshake, ignora
                                if let Some(active_id) = s.active_vs_client
                                    && active_id != client_id && s.connected_dircon_clients.contains(&active_id) {
                                        debug!(
                                            "Ignorando ZwiftCommand de cliente antigo #{} (ativo #{})",
                                            client_id, active_id
                                        );
                                        continue;
                                    }
                                let mut discrete_change = false;
                                if let Some(sim) = cmd.simulation {
                                    s.ftms_basic_override_pct = None;
                                    if let Some(g) = sim.incline_pct { s.zwift_grade_pct = g; }
                                    if let Some(w) = sim.wind_mps { s.wind_mps = w; }
                                    if let Some(c) = sim.cwa && c > 0.05 { s.cwa = c; }
                                    if let Some(r) = sim.crr && r > 0.0005 { s.crr = r; }
                                }
                                let mut gear_ratio_changed = false;
                                let prev_gear = s.virtual_gear;
                                if let Some(phys) = cmd.physical {
                                    if let Some(gr) = phys.gear_ratio_x10000 {
                                        let ratio = gr as f64 / 10000.0;
                                        if (ratio - s.zwift_gear_ratio).abs() > 0.001 {
                                            s.zwift_gear_ratio = ratio;
                                            s.active_vs_client = Some(client_id);
                                            s.zwift_virtual_shifting_active = true;
                                            s.gear_source = "Zwift".into();
                                            gear_ratio_changed = true;
                                            discrete_change = true;
                                        }
                                    }
                                    let (ui_w_changed, cfg_w_changed) =
                                        s.apply_zwift_weights(phys.rider_weight_kg, phys.bike_weight_kg);
                                    if ui_w_changed {
                                        discrete_change = true;
                                    }
                                    if cfg_w_changed {
                                        s.config.save();
                                        let msg = format!(
                                            "Peso sincronizado do Zwift: {:.1} kg ciclista + {:.1} kg bike (total {:.1} kg)",
                                            s.rider_weight_kg,
                                            s.bike_weight_kg,
                                            s.rider_weight_kg + s.bike_weight_kg
                                        );
                                        s.push_log(msg);
                                    }
                                }
                                s.mark_urgent_tx();
                                let new_cmd = s.recompute_physics();
                                let _ = ant_cmd_loop.send(new_cmd);
                                if gear_ratio_changed && s.virtual_gear != prev_gear {
                                    let msg = format!(
                                        "Zwift mudou marcha → {} (ratio {:.2} × {:.2} = {:.2})",
                                        s.virtual_gear,
                                        s.zwift_gear_ratio,
                                        s.config.gear_factor,
                                        s.effective_gear_ratio
                                    );
                                    s.push_log(msg);
                                }
                                push_ui_now = discrete_change;
                            }
                            DirConEvent::FtmsSimulation { client_id, wind_mps, grade_pct, crr, cw } => {
                                let is_latest = s.connected_dircon_clients.iter().copied().max()
                                    .is_none_or(|max_id| client_id >= max_id);
                                if is_latest && s.apply_ftms_simulation(wind_mps, grade_pct, crr, cw) {
                                    s.mark_urgent_tx();
                                    let new_cmd = s.recompute_physics();
                                    let _ = ant_cmd_loop.send(new_cmd);
                                }
                                push_ui_now = false;
                            }
                            DirConEvent::FtmsBasicResistance { client_id, level } => {
                                let is_latest = s.connected_dircon_clients.iter().copied().max()
                                    .is_none_or(|max_id| client_id >= max_id);
                                if is_latest && s.apply_ftms_basic_resistance(level) {
                                    s.mark_urgent_tx();
                                    let new_cmd = s.recompute_physics();
                                    let _ = ant_cmd_loop.send(new_cmd);
                                }
                                push_ui_now = false;
                            }
                        }
                        if push_ui_now {
                            let _ = ui_tx_loop.send(s.snapshot());
                        }
                    }

                    Some(ev) = obc_ev_rx.recv() => {
                        let mut s = state_loop.write().await;
                        if s.config.platform_mode != PlatformMode::Mywhoosh {
                            continue;
                        }
                        match ev {
                            ObcEvent::ClientConnected { client_id, addr } => {
                                s.mywhoosh.connected_obc_clients.insert(client_id);
                                s.push_log(format!(
                                    "MyWhoosh/OpenBikeControl conectado ({})",
                                    addr.ip()
                                ));
                            }
                            ObcEvent::ClientDisconnected { client_id } => {
                                s.mywhoosh.connected_obc_clients.remove(&client_id);
                                if s.mywhoosh.connected_obc_clients.is_empty() {
                                    s.mywhoosh.app_info = None;
                                    s.mywhoosh.last_action = None;
                                    s.push_log("MyWhoosh/OpenBikeControl desconectado");
                                }
                            }
                            ObcEvent::AppInfoReceived { info, .. } => {
                                s.mywhoosh.app_info = Some(info);
                                if let Some(label) = s.mywhoosh.app_display_name() {
                                    s.push_log(format!("OpenBikeControl app identificado: {}", label));
                                }
                            }
                            ObcEvent::HapticFeedback { haptic, .. } => {
                                debug!("OpenBikeControl haptic recebido: {:?}", haptic);
                                continue;
                            }
                        }
                        let _ = ui_tx_loop.send(s.snapshot());
                    }

                    Some(ev) = ble_ev_rx.recv() => {
                        let mut s = state_loop.write().await;
                        match ev {
                            BleShifterEvent::Status { state: st, device_name, error } => {
                                s.apply_ble_status(st, device_name, error);
                                // A ponte OpenBikeControl permanece online (`connected: true`) para
                                // que o MyWhoosh não derrube a sessão quando o BLE é reconectado.
                                let new_status = ObcDeviceStatus {
                                    battery_pct: s.mywhoosh.controller_battery_pct,
                                    connected: true,
                                };
                                *obc_status_loop.write().await = new_status;
                                if s.config.platform_mode == PlatformMode::Mywhoosh {
                                    let _ = obc_out_loop.send(ObcOutboundFrame(
                                        encode_device_status(new_status).to_vec(),
                                    ));
                                }
                            }
                            BleShifterEvent::BatteryLevel(pct) => {
                                s.mywhoosh.controller_battery_pct = Some(pct);
                                let new_status = ObcDeviceStatus {
                                    battery_pct: Some(pct),
                                    connected: true,
                                };
                                *obc_status_loop.write().await = new_status;
                                if s.config.platform_mode == PlatformMode::Mywhoosh {
                                    let _ = obc_out_loop.send(ObcOutboundFrame(
                                        encode_device_status(new_status).to_vec(),
                                    ));
                                }
                            }
                            BleShifterEvent::ControllerState(ctrl_state) => {
                                s.mywhoosh.controller_state = ctrl_state;
                                if s.config.platform_mode != PlatformMode::Mywhoosh {
                                    continue;
                                }
                                let shift_mode = s.config.mywhoosh_shift_mode;
                                let mapped = s.mywhoosh.mapper.map(ctrl_state, shift_mode);
                                if let Some(frame) = encode_button_state(&mapped.obc_updates) {
                                    let _ = obc_out_loop.send(ObcOutboundFrame(frame));
                                }
                                if mapped.local_shift_delta != 0
                                    && s.apply_ble_shift(mapped.local_shift_delta)
                                {
                                    s.mark_urgent_tx();
                                    let new_cmd = s.recompute_physics();
                                    let _ = ant_cmd_loop.send(new_cmd);
                                    let gear_now = s.virtual_gear;
                                    let arrow = if mapped.local_shift_delta > 0 { "↑" } else { "↓" };
                                    s.push_log(format!("BLE {} Marcha local {}", arrow, gear_now));
                                }
                                if let Some(label) = mapped.action_label {
                                    if !label.starts_with("Brake") {
                                        s.push_log(format!("OBC → {}", label));
                                    }
                                    s.mywhoosh.last_action = Some(label);
                                }
                            }
                            BleShifterEvent::ShiftUp => {
                                if s.config.platform_mode == PlatformMode::Zwift
                                    && s.apply_ble_shift(1)
                                {
                                    s.mark_urgent_tx();
                                    let new_cmd = s.recompute_physics();
                                    let _ = ant_cmd_loop.send(new_cmd);
                                    let gear_now = s.virtual_gear;
                                    s.push_log(format!("BLE ↑ Marcha {}", gear_now));
                                }
                            }
                            BleShifterEvent::ShiftDown => {
                                if s.config.platform_mode == PlatformMode::Zwift
                                    && s.apply_ble_shift(-1)
                                {
                                    s.mark_urgent_tx();
                                    let new_cmd = s.recompute_physics();
                                    let _ = ant_cmd_loop.send(new_cmd);
                                    let gear_now = s.virtual_gear;
                                    s.push_log(format!("BLE ↓ Marcha {}", gear_now));
                                }
                            }
                        }
                        let _ = ui_tx_loop.send(s.snapshot());
                    }

                    _ = dircon_tick.tick() => {
                        let s = state_loop.read().await;
                        if !s.connected_dircon_clients.is_empty() {
                            let frame = TelemetryFrame {
                                power_watts: s.power_watts,
                                cadence_rpm: s.cadence_rpm,
                                speed_kmh: if s.virtual_speed_kmh > 0.1 { s.virtual_speed_kmh } else { s.trainer_speed_kmh },
                                heart_rate_bpm: if s.config.hrm_enabled { s.heart_rate_bpm } else { 0 },
                                cum_crank_revs: s.cum_crank_revs,
                                last_crank_event_1024: s.last_crank_event_1024,
                            };
                            let _ = dircon_tel_loop.send(frame);
                        }
                    }

                    _ = one_sec_tick.tick() => {
                        let mut s = state_loop.write().await;
                        s.record_second_tick();
                    }

                    _ = ui_tick.tick() => {
                        let s = state_loop.read().await;
                        let _ = ui_tx_loop.send(s.snapshot());
                    }
                }
            }
        });

        info!("TrainerShift bridge iniciado com sucesso.");

        Ok(Self {
            state,
            ant_cmd_tx,
            simulator_flag,
            rescan_flag,
            hrm_enabled_flag,
            ant_release_flag,
            ble_cmd_tx,
            ui_tx,
            active_engine,
            dircon_ev_tx,
            dircon_tel_tx,
            obc_ev_tx,
            obc_out_tx,
            obc_status,
            enable_mdns,
        })
    }

    pub async fn snapshot(&self) -> UiStateSnapshot {
        self.state.read().await.snapshot()
    }

    pub fn subscribe_ui(&self) -> broadcast::Receiver<UiStateSnapshot> {
        self.ui_tx.subscribe()
    }

    pub async fn set_gear_factor(&self, factor: f64) -> UiStateSnapshot {
        if !factor.is_finite() {
            return self.snapshot().await;
        }
        let mut s = self.state.write().await;
        s.config.gear_factor = factor.clamp(0.25, 4.00);
        s.config.save();
        s.mark_urgent_tx();
        let cmd = s.recompute_physics();
        let _ = self.ant_cmd_tx.send(cmd);
        let msg = format!(
            "Fator de Gear Ratio ajustado para {:.2}x (efetivo {:.2})",
            s.config.gear_factor, s.effective_gear_ratio
        );
        s.push_log(msg);
        let snap = s.snapshot();
        let _ = self.ui_tx.send(snap.clone());
        snap
    }

    pub async fn set_weights(
        &self,
        rider_weight_kg: Option<f64>,
        bike_weight_kg: Option<f64>,
        use_custom_weight: bool,
    ) -> UiStateSnapshot {
        if rider_weight_kg.is_some_and(|v| !v.is_finite())
            || bike_weight_kg.is_some_and(|v| !v.is_finite())
        {
            return self.snapshot().await;
        }
        let mut s = self.state.write().await;
        s.apply_weight_setting(rider_weight_kg, bike_weight_kg, use_custom_weight);
        s.config.save();

        s.mark_urgent_tx();
        let cmd = s.recompute_physics();
        let _ = self.ant_cmd_tx.send(cmd);
        let msg = if use_custom_weight {
            format!(
                "Peso fixado manualmente: {:.1} kg ciclista + {:.1} kg bike (total {:.1} kg)",
                s.rider_weight_kg,
                s.bike_weight_kg,
                s.rider_weight_kg + s.bike_weight_kg
            )
        } else {
            format!(
                "Peso em modo Auto Zwift ({}): {:.1} kg + {:.1} kg bike",
                s.weight_source, s.rider_weight_kg, s.bike_weight_kg
            )
        };
        s.push_log(msg);
        let snap = s.snapshot();
        let _ = self.ui_tx.send(snap.clone());
        snap
    }

    pub async fn update_settings(&self, upd: SettingsUpdate) -> UiStateSnapshot {
        let mut s = self.state.write().await;
        let (grade_changed, restart_fields_changed) = s.apply_settings(upd);

        if grade_changed || restart_fields_changed {
            s.config.save();
        }
        if grade_changed {
            s.mark_urgent_tx();
            let cmd = s.recompute_physics();
            let _ = self.ant_cmd_tx.send(cmd);
            let msg = format!(
                "Limites de inclinação do rolo atualizados: {:.1}% a {:+.1}%",
                s.config.min_grade_pct, s.config.max_grade_pct
            );
            s.push_log(msg);
        }
        if restart_fields_changed {
            let msg = format!(
                "Configurações de rede/ANT+ salvas ('{}', rolo #{}, HRM #{}) — reinicie o TrainerShift para aplicar.",
                s.config.advertised_name,
                s.config.preferred_ant_device_id,
                s.config.preferred_hrm_device_id
            );
            s.push_log(msg);
        }

        let snap = s.snapshot();
        let _ = self.ui_tx.send(snap.clone());
        snap
    }

    pub async fn toggle_recording(&self) -> UiStateSnapshot {
        let mut s = self.state.write().await;
        if s.recorder.is_active() {
            if let Some(path) = s.recorder.stop() {
                if let Some(err) = s.recorder.take_new_error() {
                    warn!("Erro ao finalizar log de treino em {}: {}", path, err);
                    s.push_log_line(format!("Erro ao finalizar gravação em {} ({})", path, err));
                } else {
                    info!("Log de treino salvo em: {}", path);
                    s.push_log(format!("Gravação finalizada → {}", path));
                }
            }
        } else {
            let gf = s.config.gear_factor;
            let rw = s.rider_weight_kg;
            let bw = s.bike_weight_kg;
            let cm = s.config.control_mode;
            let tid = s.trainer_device_id;
            let adv = s.zwift_advertised_name.clone();
            match s.recorder.start(gf, rw, bw, cm, tid, &adv) {
                Ok(path) => {
                    info!("Gravando log de treino em: {}", path);
                    s.push_log(format!("Gravando treino → {}", path));
                }
                Err(err) => {
                    s.push_log(format!("Erro ao iniciar gravação de log: {}", err));
                }
            }
        }
        let snap = s.snapshot();
        let _ = self.ui_tx.send(snap.clone());
        snap
    }

    pub async fn stop_recording_on_exit(&self) {
        let mut s = self.state.write().await;
        if let Some(path) = s.recorder.stop() {
            if let Some(err) = s.recorder.take_new_error() {
                warn!("Erro ao finalizar log de treino ao sair ({}): {}", path, err);
            } else {
                info!("Log de treino finalizado ao sair: {}", path);
            }
        }
    }

    pub async fn shutdown_on_exit(&self) {
        self.stop_recording_on_exit().await;
        {
            let mut engine = self.active_engine.lock().await;
            engine.stop();
        }
        let (done_tx, done_rx) = oneshot::channel();
        if self
            .ble_cmd_tx
            .send(BleShifterCommand::Shutdown(done_tx))
            .is_ok()
        {
            let _ = tokio::time::timeout(std::time::Duration::from_secs(3), done_rx).await;
        }
    }

    /// Alterna o motor de plataforma ativo em runtime (`Zwift` ↔ `MyWhoosh`) sem
    /// derrubar o dongle ANT+ USB nem o log de sessão.
    pub async fn switch_platform(&self, target: PlatformMode) -> UiStateSnapshot {
        let mut engine_guard = self.active_engine.lock().await;

        let current_mode = self.state.read().await.config.platform_mode;
        if current_mode == target {
            return self.snapshot().await;
        }

        // 1. Encerra handles de rede/mDNS do motor anterior
        engine_guard.stop();

        // 2. Reseta estado transitório de rede/pista e salva novo modo
        let cfg_clone = {
            let mut s = self.state.write().await;
            s.connected_dircon_clients.clear();
            s.on_training_app_disconnected();
            s.mywhoosh.reset_network_session();
            s.config.platform_mode = target;
            s.config.save();
            s.mark_urgent_tx();
            let reset_cmd = s.recompute_physics();
            let _ = self.ant_cmd_tx.send(reset_cmd);
            s.config.clone()
        };

        // Sincroniza posse do dongle ANT+ USB (libera no MyWhoosh sem ponte DirCon)
        let want_release = should_release_ant_usb(&cfg_clone);
        let prev_release = self.ant_release_flag.swap(want_release, Ordering::Relaxed);
        if prev_release && !want_release {
            self.rescan_flag.store(true, Ordering::Relaxed);
        }

        // 3. Sobe o novo motor isolado
        match engines::start_engine(
            &cfg_clone,
            self.dircon_ev_tx.clone(),
            self.dircon_tel_tx.clone(),
            self.obc_ev_tx.clone(),
            self.obc_out_tx.clone(),
            Arc::clone(&self.obc_status),
            self.enable_mdns,
        )
        .await
        {
            Ok((new_handles, info)) => {
                *engine_guard = new_handles;
                let mut s = self.state.write().await;
                s.zwift_advertised_name = info.advertised_dircon_name;
                s.mywhoosh.obc_advertised_name = info.obc_advertised_name;
                s.mywhoosh.obc_port = info.obc_port;
                s.mywhoosh.dircon_ftms_active = info.dircon_ftms_active;
                s.push_log(info.startup_log);
                let snap = s.snapshot();
                let _ = self.ui_tx.send(snap.clone());
                snap
            }
            Err(err) => {
                warn!("Falha ao iniciar motor {:?}: {}", target, err);
                let mut s = self.state.write().await;
                s.push_log(format!("Erro ao trocar para {:?}: {}", target, err));
                let snap = s.snapshot();
                let _ = self.ui_tx.send(snap.clone());
                snap
            }
        }
    }

    /// Atualiza configurações específicas do motor MyWhoosh em tempo real.
    pub async fn update_mywhoosh_settings(&self, upd: MyWhooshSettingsUpdate) -> UiStateSnapshot {
        let mut engine_guard = self.active_engine.lock().await;

        let (restart_mywhoosh_net, shift_mode_changed, cfg_clone, obc_release_frame) = {
            let mut s = self.state.write().await;
            let (shift_changed, net_changed) = apply_mywhoosh_settings_update(&mut s.config, upd);
            s.config.save();

            let release_frame = if shift_changed && s.config.platform_mode == PlatformMode::Mywhoosh
            {
                let ctrl = s.mywhoosh.controller_state;
                let sm = s.config.mywhoosh_shift_mode;
                let mapped = s.mywhoosh.mapper.map(ctrl, sm);
                s.mark_urgent_tx();
                let cmd = s.recompute_physics();
                let _ = self.ant_cmd_tx.send(cmd);
                let label = match sm {
                    MyWhooshShiftMode::Myshift => "MyShift (MyWhoosh — offset local neutro)",
                    MyWhooshShiftMode::LocalGears => "Marchas Locais (24v TrainerShift)",
                };
                s.push_log(format!("MyWhoosh modo de marcha alterado para {}", label));
                encode_button_state(&mapped.obc_updates)
            } else {
                None
            };

            (
                net_changed && s.config.platform_mode == PlatformMode::Mywhoosh,
                shift_changed,
                s.config.clone(),
                release_frame,
            )
        };

        if let Some(frame) = obc_release_frame {
            let _ = self.obc_out_tx.send(ObcOutboundFrame(frame));
        }

        // Sincroniza posse do dongle ANT+ USB (libera quando Ponte Rolo ANT+ é desativada no MyWhoosh)
        let want_release = should_release_ant_usb(&cfg_clone);
        let prev_release = self.ant_release_flag.swap(want_release, Ordering::Relaxed);
        if want_release && !prev_release {
            let mut s = self.state.write().await;
            s.push_log(
                "Dongle ANT+ USB liberado — pareie Rolo + Monitor Cardíaco diretamente por ANT+ no MyWhoosh.",
            );
        } else if !want_release && prev_release {
            self.rescan_flag.store(true, Ordering::Relaxed);
            let mut s = self.state.write().await;
            s.push_log("Reassumindo dongle ANT+ USB para a Ponte Rolo DirCon FTMS...");
        }

        if restart_mywhoosh_net {
            engine_guard.stop();
            {
                let mut s = self.state.write().await;
                s.connected_dircon_clients.clear();
                s.on_training_app_disconnected();
                s.mywhoosh.reset_network_session();
            }
            match engines::start_engine(
                &cfg_clone,
                self.dircon_ev_tx.clone(),
                self.dircon_tel_tx.clone(),
                self.obc_ev_tx.clone(),
                self.obc_out_tx.clone(),
                Arc::clone(&self.obc_status),
                self.enable_mdns,
            )
            .await
            {
                Ok((new_handles, info)) => {
                    *engine_guard = new_handles;
                    let mut s = self.state.write().await;
                    s.zwift_advertised_name = info.advertised_dircon_name;
                    s.mywhoosh.obc_advertised_name = info.obc_advertised_name;
                    s.mywhoosh.obc_port = info.obc_port;
                    s.mywhoosh.dircon_ftms_active = info.dircon_ftms_active;
                    s.push_log(info.startup_log);
                }
                Err(err) => {
                    warn!("Falha ao reiniciar motor MyWhoosh: {}", err);
                    let mut s = self.state.write().await;
                    s.push_log(format!("Erro ao atualizar rede MyWhoosh: {}", err));
                }
            }
        } else if !shift_mode_changed {
            // Apenas atualizou nome/toggle enquanto estava no modo Zwift
            let mut s = self.state.write().await;
            s.mywhoosh.obc_advertised_name = cfg_clone.mywhoosh_obc_name;
        }

        let snap = self.snapshot().await;
        let _ = self.ui_tx.send(snap.clone());
        snap
    }

    pub async fn set_control_mode(&self, mode: ControlMode) -> UiStateSnapshot {
        let mut s = self.state.write().await;
        s.config.control_mode = mode;
        s.config.save();
        s.mark_urgent_tx();
        let cmd = s.recompute_physics();
        let _ = self.ant_cmd_tx.send(cmd);
        s.push_log(format!("Modo de resistência ANT+ alterado para {:?}", mode));
        let snap = s.snapshot();
        let _ = self.ui_tx.send(snap.clone());
        snap
    }

    pub async fn set_simulator_mode(&self, enabled: bool) -> UiStateSnapshot {
        let mut s = self.state.write().await;
        s.config.simulator_mode = enabled;
        s.config.save();
        self.simulator_flag.store(enabled, Ordering::Relaxed);
        s.push_log(if enabled {
            "Modo Simulador ativado (gerando potência/cadência virtual)"
        } else {
            "Modo Hardware ANT+ real ativado"
        });
        let snap = s.snapshot();
        let _ = self.ui_tx.send(snap.clone());
        snap
    }

    pub async fn set_hrm_enabled(&self, enabled: bool) -> UiStateSnapshot {
        let mut s = self.state.write().await;
        s.config.hrm_enabled = enabled;
        s.config.save();
        self.hrm_enabled_flag.store(enabled, Ordering::Relaxed);
        if !enabled {
            s.hrm_connected = false;
            s.heart_rate_bpm = 0;
        }
        s.push_log(if enabled {
            "Frequência Cardíaca ANT+ (HRM) ativada — transmitindo via rede ao Zwift"
        } else {
            "Frequência Cardíaca ANT+ (HRM) desativada"
        });
        let snap = s.snapshot();
        let _ = self.ui_tx.send(snap.clone());
        snap
    }

    pub async fn set_zones(&self, ftp_w: u16, max_hr_bpm: u8) -> UiStateSnapshot {
        let mut s = self.state.write().await;
        s.config.ftp_w = crate::config::sanitize_ftp(ftp_w);
        s.config.max_hr_bpm = crate::config::sanitize_max_hr(max_hr_bpm);
        s.config.save();
        let snap = s.snapshot();
        let _ = self.ui_tx.send(snap.clone());
        snap
    }

    pub async fn set_global_shift(&self, mut cfg: GlobalShiftConfig) -> UiStateSnapshot {
        cfg.sanitize();
        crate::global_shift::configure(cfg.clone());
        let mut s = self.state.write().await;
        s.config.global_shift = cfg;
        s.config.save();
        let snap = s.snapshot();
        let _ = self.ui_tx.send(snap.clone());
        snap
    }

    pub async fn shift_manual(&self, delta: i8) -> UiStateSnapshot {
        let mut s = self.state.write().await;
        let next = shifted_gear(s.virtual_gear, delta);
        s.zwift_gear_ratio = ratio_from_gear_index(next);
        s.gear_source = "Manual".into();
        s.mark_urgent_tx();
        let cmd = s.recompute_physics();
        let _ = self.ant_cmd_tx.send(cmd);
        let snap = s.snapshot();
        let _ = self.ui_tx.send(snap.clone());
        snap
    }

    pub async fn set_manual_gear(&self, gear: u8) -> UiStateSnapshot {
        let mut s = self.state.write().await;
        let clamped = clamp_gear(gear);
        s.zwift_gear_ratio = ratio_from_gear_index(clamped);
        s.gear_source = "Manual".into();
        s.mark_urgent_tx();
        let cmd = s.recompute_physics();
        let _ = self.ant_cmd_tx.send(cmd);
        let snap = s.snapshot();
        let _ = self.ui_tx.send(snap.clone());
        snap
    }

    pub fn trigger_ant_rescan(&self) {
        self.rescan_flag.store(true, Ordering::Relaxed);
        if let Ok(engine) = self.active_engine.try_lock() {
            engine.reannounce_mdns();
        }
    }

    pub async fn connect_ble_controller(&self) -> UiStateSnapshot {
        let mut s = self.state.write().await;
        if s.ble_controller_state != "idle" {
            return s.snapshot();
        }
        if self.ble_cmd_tx.send(BleShifterCommand::Connect).is_ok() {
            s.ble_controller_state = "scanning".into();
            s.ble_controller_name = None;
            s.ble_controller_error = None;
        } else {
            s.ble_controller_error = Some("Serviço BLE indisponível".into());
        }
        let snap = s.snapshot();
        let _ = self.ui_tx.send(snap.clone());
        snap
    }

    pub async fn disconnect_ble_controller(&self) -> UiStateSnapshot {
        let mut s = self.state.write().await;
        if s.ble_controller_state == "idle" || s.ble_controller_state == "disconnecting" {
            return s.snapshot();
        }
        if self.ble_cmd_tx.send(BleShifterCommand::Disconnect).is_ok() {
            s.ble_controller_state = "disconnecting".into();
            s.ble_controller_error = None;
        } else {
            s.ble_controller_state = "idle".into();
            s.ble_controller_name = None;
            s.ble_controller_error = None;
        }
        let snap = s.snapshot();
        let _ = self.ui_tx.send(snap.clone());
        snap
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_state(use_custom_weight: bool, rider: f64, bike: f64) -> InternalState {
        let cfg = AppConfig {
            use_custom_weight,
            rider_weight_kg: rider,
            bike_weight_kg: bike,
            ..AppConfig::default()
        };
        InternalState::new(cfg, "KICKR CORE 0001".into())
    }

    #[test]
    fn auto_mode_syncs_zwift_weight_and_keeps_it_on_disconnect() {
        let mut s = make_state(false, 75.0, 9.0);
        assert_eq!(s.weight_source, "Auto");

        let (ui_changed, cfg_changed) = s.apply_zwift_weights(Some(92.4), Some(8.2));
        assert!(ui_changed);
        assert!(cfg_changed);
        assert_eq!(s.rider_weight_kg, 92.4);
        assert_eq!(s.bike_weight_kg, 8.2);
        assert_eq!(s.config.rider_weight_kg, 92.4);
        assert_eq!(s.config.bike_weight_kg, 8.2);
        assert_eq!(s.weight_source, "Zwift");

        // Repetição do mesmo peso não dispara gravação nem log extra
        let (ui_changed2, cfg_changed2) = s.apply_zwift_weights(Some(92.4), Some(8.2));
        assert!(!ui_changed2);
        assert!(!cfg_changed2);

        // Desconexão do Zwift mantém o último peso real sem voltar para 75+9
        s.on_training_app_disconnected();
        assert_eq!(s.rider_weight_kg, 92.4);
        assert_eq!(s.bike_weight_kg, 8.2);
        assert_eq!(s.weight_source, "Auto");
    }

    #[test]
    fn auto_mode_marks_zwift_source_even_when_matching_default_and_ignores_invalid() {
        let mut s = make_state(false, 75.0, 9.0);

        // Valores fora da faixa (0 ou 0xFFFF = 655.35) são ignorados
        let (ui_bad, cfg_bad) = s.apply_zwift_weights(Some(655.35), Some(0.0));
        assert!(!ui_bad);
        assert!(!cfg_bad);
        assert_eq!(s.rider_weight_kg, 75.0);
        assert_eq!(s.bike_weight_kg, 9.0);
        assert_eq!(s.weight_source, "Auto");

        // Peso igual ao salvo ainda confirma origem Zwift sem regravar disco
        let (ui_same, cfg_same) = s.apply_zwift_weights(Some(75.0), Some(9.0));
        assert!(ui_same);
        assert!(!cfg_same);
        assert_eq!(s.weight_source, "Zwift");
    }

    #[test]
    fn manual_mode_never_overwritten_by_zwift_and_auto_restores_cached_zwift() {
        let mut s = make_state(true, 88.0, 9.5);
        assert_eq!(s.weight_source, "Manual");

        // Zwift envia outro peso, mas modo Manual ignora completamente
        let (ui_changed, cfg_changed) = s.apply_zwift_weights(Some(81.0), Some(7.8));
        assert!(!ui_changed);
        assert!(!cfg_changed);
        assert_eq!(s.rider_weight_kg, 88.0);
        assert_eq!(s.bike_weight_kg, 9.5);
        assert_eq!(s.config.rider_weight_kg, 88.0);
        assert_eq!(s.config.bike_weight_kg, 9.5);
        assert_eq!(s.weight_source, "Manual");

        // Quando o usuário escolhe explicitamente Auto Zwift, aplica imediatamente o valor em cache
        s.apply_weight_setting(None, None, false);
        assert!(!s.config.use_custom_weight);
        assert_eq!(s.rider_weight_kg, 81.0);
        assert_eq!(s.bike_weight_kg, 7.8);
        assert_eq!(s.weight_source, "Zwift");

        // Voltar para Manual sem digitar valores trava no peso atual sem pulo
        s.apply_weight_setting(None, None, true);
        assert!(s.config.use_custom_weight);
        assert_eq!(s.rider_weight_kg, 81.0);
        assert_eq!(s.bike_weight_kg, 7.8);
        assert_eq!(s.weight_source, "Manual");
    }

    #[test]
    fn switching_manual_to_auto_while_disconnected_keeps_saved_weight() {
        let mut s = make_state(true, 90.0, 8.5);
        s.apply_weight_setting(None, None, false);
        assert!(!s.config.use_custom_weight);
        assert_eq!(s.rider_weight_kg, 90.0);
        assert_eq!(s.bike_weight_kg, 8.5);
        assert_eq!(s.weight_source, "Auto");
    }

    #[test]
    fn ble_shift_ignored_when_not_connected_and_warns_when_zwift_active() {
        let mut s = make_state(false, 75.0, 9.0);
        s.connected_dircon_clients.insert(1);
        let initial_gear = s.virtual_gear;

        // Shift BLE enquanto está idle ou disconnecting deve ser ignorado
        assert!(!s.apply_ble_shift(1));
        assert_eq!(s.virtual_gear, initial_gear);

        s.apply_ble_status(
            "connected".into(),
            Some("Zwift Play FB21".into()),
            None,
        );
        assert!(
            s.logs.iter().any(|l| l.contains("Zwift está conectado")),
            "deve registrar aviso de conflito quando Zwift já está conectado"
        );
        assert!(s.apply_ble_shift(1));
        s.recompute_physics();
        assert_eq!(s.virtual_gear, initial_gear + 1);
        assert_eq!(s.gear_source, "BLE");

        // Ao iniciar desconexão, eventos residuais de shift não alteram marcha
        s.apply_ble_status("disconnecting".into(), None, None);
        assert!(!s.apply_ble_shift(1));

        // Ao concluir desconexão sem erro, registra liberação do Bluetooth
        s.apply_ble_status("idle".into(), None, None);
        assert!(
            s.logs.iter().any(|l| l.contains("Bluetooth liberado")),
            "deve registrar liberação do Bluetooth ao desconectar"
        );
    }

    #[test]
    fn ftms_is_ignored_when_zwift_virtual_shifting_active_and_basic_resistance_persists() {
        let mut s = make_state(false, 75.0, 9.0);

        // Sem Zwift Virtual Shifting: FTMS Basic Resistance persiste após recompute_physics()
        assert!(s.apply_ftms_basic_resistance(67.5));
        let cmd1 = s.recompute_physics();
        assert!((cmd1.basic_resistance_pct - 67.5).abs() < 1e-6);
        assert!((s.trainer_basic_resistance_pct - 67.5).abs() < 1e-6);

        // FTMS Simulation limpa override de Basic Resistance e aplica inclinação
        assert!(s.apply_ftms_simulation(1.5, 5.5, 0.005, 0.45));
        let cmd2 = s.recompute_physics();
        assert!((s.zwift_grade_pct - 5.5).abs() < 1e-6);
        assert!((cmd2.grade_pct - 5.5).abs() < 0.05);

        // Com Zwift Virtual Shifting ativo: FTMS Simulation e Basic Resistance são ignorados
        s.zwift_virtual_shifting_active = true;
        assert!(!s.apply_ftms_simulation(0.0, 0.0, 0.004, 0.51));
        assert!(!s.apply_ftms_basic_resistance(10.0));
        assert!((s.zwift_grade_pct - 5.5).abs() < 1e-6);

        // Ao desconectar app de treino, relaxa inclinação e vento para 0% mantendo o peso
        s.on_training_app_disconnected();
        let cmd3 = s.recompute_physics();
        assert_eq!(s.zwift_grade_pct, 0.0);
        assert_eq!(s.wind_mps, 0.0);
        assert!(cmd3.grade_pct.abs() < 0.05);
    }

    #[test]
    fn apply_settings_updates_grade_limits_live_and_tracks_restart_required() {
        let mut s = make_state(false, 75.0, 9.0);
        assert!(!s.restart_required());

        // Alterar apenas limites de inclinação não exige reinício e recalcula física imediatamente
        s.zwift_grade_pct = 12.0;
        let (grade_changed, restart_changed) = s.apply_settings(SettingsUpdate {
            min_grade_pct: Some(-8.0),
            max_grade_pct: Some(7.0),
            ..Default::default()
        });
        assert!(grade_changed);
        assert!(!restart_changed);
        assert!(!s.restart_required());
        assert_eq!(s.config.min_grade_pct, -8.0);
        assert_eq!(s.config.max_grade_pct, 7.0);
        let cmd = s.recompute_physics();
        assert!(cmd.grade_pct <= 7.0 + 1e-6);

        // Alterar nome anunciado ou IDs ANT+ marca restart_required
        let (grade_changed2, restart_changed2) = s.apply_settings(SettingsUpdate {
            advertised_name: Some("  KICKR CORE 9999  ".into()),
            preferred_ant_device_id: Some(12345),
            preferred_hrm_device_id: Some(54321),
            ..Default::default()
        });
        assert!(!grade_changed2);
        assert!(restart_changed2);
        assert!(s.restart_required());
        assert_eq!(s.config.advertised_name, "KICKR CORE 9999");
        assert_eq!(s.config.preferred_ant_device_id, 12345);
        assert_eq!(s.config.preferred_hrm_device_id, 54321);

        // Voltar aos valores originais da sessão limpa restart_required
        let (_, restart_changed3) = s.apply_settings(SettingsUpdate {
            advertised_name: Some("   ".into()),
            preferred_ant_device_id: Some(0),
            preferred_hrm_device_id: Some(0),
            ..Default::default()
        });
        assert!(restart_changed3);
        assert_eq!(s.config.advertised_name, "KICKR CORE 0001");
        assert!(!s.restart_required());

        // Valores não-finitos e nomes inválidos para mDNS são ignorados/sanitizados com segurança
        let (grade_bad, restart_bad) = s.apply_settings(SettingsUpdate {
            min_grade_pct: Some(f64::NAN),
            max_grade_pct: Some(f64::INFINITY),
            advertised_name: Some("...---...".into()),
            ..Default::default()
        });
        assert!(!grade_bad);
        assert!(!restart_bad);
        assert_eq!(s.config.min_grade_pct, -8.0);
        assert_eq!(s.config.max_grade_pct, 7.0);
        assert_eq!(s.config.advertised_name, "KICKR CORE 0001");

        // -0.0 nunca vira sinal negativo
        s.apply_settings(SettingsUpdate {
            min_grade_pct: Some(-0.0),
            ..Default::default()
        });
        assert_eq!(s.config.min_grade_pct, 0.0);
        assert!(!s.config.min_grade_pct.is_sign_negative());
    }

    #[test]
    fn mywhoosh_myshift_mode_prevents_double_shifting_and_local_gears_reapplies_offset() {
        let mut s = make_state(false, 75.0, 9.0);
        s.config.platform_mode = PlatformMode::Mywhoosh;
        s.config.mywhoosh_shift_mode = MyWhooshShiftMode::Myshift;
        s.config.gear_factor = 1.40;
        s.zwift_gear_ratio = ratio_from_gear_index(20);
        assert!(s.apply_ftms_simulation(0.0, 6.0, 0.004, 0.51));

        // Em MyShift: offset de marcha local deve permanecer rigorosamente 0% (passthrough)
        let cmd_myshift = s.recompute_physics();
        assert_eq!(s.gear_grade_offset_pct, 0.0);
        assert!((cmd_myshift.grade_pct - 6.0).abs() < 0.05);

        // Em LocalGears: volta a aplicar a marcha virtual local + gear_factor
        s.config.mywhoosh_shift_mode = MyWhooshShiftMode::LocalGears;
        let cmd_local = s.recompute_physics();
        assert!(s.gear_grade_offset_pct > 1.0);
        assert!(cmd_local.grade_pct > cmd_myshift.grade_pct + 1.0);
    }

    #[test]
    fn mywhoosh_mode_does_not_warn_about_ble_blocking_zwift() {
        let mut s = make_state(false, 75.0, 9.0);
        s.config.platform_mode = PlatformMode::Mywhoosh;
        s.connected_dircon_clients.insert(1);

        s.apply_ble_status("connected".into(), Some("Zwift Play".into()), None);
        assert!(
            !s.logs
                .iter()
                .any(|l| l.contains("não conseguirá parear")),
            "No modo MyWhoosh, parear BLE no app não deve gerar aviso de bloqueio do Zwift"
        );

        // No modo Zwift, o aviso continua ativo
        let mut z = make_state(false, 75.0, 9.0);
        z.config.platform_mode = PlatformMode::Zwift;
        z.connected_dircon_clients.insert(1);
        z.apply_ble_status("connected".into(), Some("Zwift Play".into()), None);
        assert!(z.logs.iter().any(|l| l.contains("não conseguirá parear")));
    }

    #[test]
    fn ant_usb_is_released_only_in_mywhoosh_without_dircon_bridge() {
        let mut cfg = AppConfig {
            platform_mode: PlatformMode::Zwift,
            mywhoosh_dircon_enabled: true,
            ..AppConfig::default()
        };
        assert!(!should_release_ant_usb(&cfg));
        cfg.mywhoosh_dircon_enabled = false;
        assert!(!should_release_ant_usb(&cfg));

        cfg.platform_mode = PlatformMode::Mywhoosh;
        cfg.mywhoosh_dircon_enabled = true;
        assert!(!should_release_ant_usb(&cfg));
        cfg.mywhoosh_dircon_enabled = false;
        assert!(should_release_ant_usb(&cfg));
    }

    #[test]
    fn mywhoosh_settings_couple_local_gears_and_dircon_bridge() {
        let mut cfg = AppConfig {
            platform_mode: PlatformMode::Mywhoosh,
            mywhoosh_shift_mode: MyWhooshShiftMode::LocalGears,
            mywhoosh_dircon_enabled: true,
            ..AppConfig::default()
        };

        // Desligar Ponte Rolo ANT+ volta automaticamente para MyShift e libera o dongle USB
        let (shift_changed, net_changed) = apply_mywhoosh_settings_update(
            &mut cfg,
            MyWhooshSettingsUpdate {
                shift_mode: None,
                dircon_enabled: Some(false),
                obc_name: None,
            },
        );
        assert!(shift_changed);
        assert!(net_changed);
        assert_eq!(cfg.mywhoosh_shift_mode, MyWhooshShiftMode::Myshift);
        assert!(!cfg.mywhoosh_dircon_enabled);
        assert!(should_release_ant_usb(&cfg));

        // Escolher Marcha Local (24v) reativa automaticamente a Ponte Rolo ANT+ e reassume o USB
        let (shift_changed, net_changed) = apply_mywhoosh_settings_update(
            &mut cfg,
            MyWhooshSettingsUpdate {
                shift_mode: Some(MyWhooshShiftMode::LocalGears),
                dircon_enabled: None,
                obc_name: None,
            },
        );
        assert!(shift_changed);
        assert!(net_changed);
        assert_eq!(cfg.mywhoosh_shift_mode, MyWhooshShiftMode::LocalGears);
        assert!(cfg.mywhoosh_dircon_enabled);
        assert!(!should_release_ant_usb(&cfg));
    }

    #[tokio::test]
    async fn engine_switch_between_zwift_and_mywhoosh_starts_and_releases_cleanly() {
        let (dircon_ev_tx, _dircon_ev_rx) = mpsc::unbounded_channel();
        let (dircon_tel_tx, _) = broadcast::channel(8);
        let (obc_ev_tx, _obc_ev_rx) = mpsc::unbounded_channel();
        let (obc_out_tx, _) = broadcast::channel(8);
        let obc_status = Arc::new(RwLock::new(ObcDeviceStatus::default()));

        // 1. Sobe motor Zwift (sem mDNS em teste)
        let mut cfg = AppConfig {
            platform_mode: PlatformMode::Zwift,
            ..AppConfig::default()
        };
        let (mut active, z_info) = engines::start_engine(
            &cfg,
            dircon_ev_tx.clone(),
            dircon_tel_tx.clone(),
            obc_ev_tx.clone(),
            obc_out_tx.clone(),
            Arc::clone(&obc_status),
            false,
        )
        .await
        .expect("zwift engine starts");
        assert_eq!(z_info.obc_port, 0);
        assert!(!z_info.dircon_ftms_active);

        // 2. Troca para MyWhoosh (OBC + DirCon FTMS)
        active.stop();
        cfg.platform_mode = PlatformMode::Mywhoosh;
        cfg.mywhoosh_dircon_enabled = true;
        let (mut active_mw, mw_info) = engines::start_engine(
            &cfg,
            dircon_ev_tx.clone(),
            dircon_tel_tx.clone(),
            obc_ev_tx.clone(),
            obc_out_tx.clone(),
            Arc::clone(&obc_status),
            false,
        )
        .await
        .expect("mywhoosh engine starts");
        assert!(mw_info.obc_port > 0);
        assert!(mw_info.dircon_ftms_active);

        // Confirma que a porta TCP do OpenBikeControl aceita conexão
        let client = tokio::net::TcpStream::connect(("127.0.0.1", mw_info.obc_port))
            .await
            .expect("obc tcp reachable");
        drop(client);

        // 3. Para MyWhoosh e confirma liberação da porta OBC
        let old_obc_port = mw_info.obc_port;
        active_mw.stop();
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        assert!(
            tokio::net::TcpStream::connect(("127.0.0.1", old_obc_port))
                .await
                .is_err()
        );
    }

    #[test]
    fn cadence_filter_preserves_transmitted_telemetry_and_immediate_gear_grade_response() {
        use crate::cadence_filter::CadenceFilterState;
        use std::time::Duration;

        let mut cfg = AppConfig {
            gear_factor: 0.60,
            rider_weight_kg: 86.0,
            bike_weight_kg: 5.7,
            ..AppConfig::default()
        };
        cfg.use_custom_weight = true;
        let mut s = InternalState::new(cfg, "KICKR CORE 0001".into());
        s.zwift_gear_ratio = ratio_from_gear_index(5);
        s.zwift_grade_pct = 0.0;
        let _ = s.recompute_physics();

        let t0 = Instant::now();
        s.last_tel_instant = t0;
        s.cadence_filter.reset(t0);

        // Referência de crank_revs calculada de forma independente com a cadência bruta
        let mut expected_crank_accum = 0.0_f64;
        let mut expected_cum_cranks = 0_u16;
        let mut expected_last_event = 0_u16;

        let mut step = |s: &mut InternalState,
                        dt_ms: u64,
                        t: &mut Instant,
                        power: u16,
                        raw_power: u16,
                        cad: u8,
                        spd: f64,
                        spd_fresh: bool| {
            let dt = (dt_ms as f64 / 1000.0).clamp(0.0, 2.0);
            *t += Duration::from_millis(dt_ms);
            if cad > 0 {
                expected_crank_accum += (cad as f64 / 60.0) * dt;
                let whole = expected_crank_accum.floor() as u16;
                if whole > 0 {
                    expected_crank_accum -= whole as f64;
                    expected_cum_cranks = expected_cum_cranks.wrapping_add(whole);
                    let ticks = ((whole as f64 / (cad as f64 / 60.0)) * 1024.0).round() as u16;
                    expected_last_event = expected_last_event.wrapping_add(ticks);
                }
            }
            let spd_at = spd_fresh.then_some(*t);
            let cmd = s.apply_ant_telemetry(power, raw_power, cad, spd, spd_at, true, *t);
            // Garantia absoluta: potência, cadência e revoluções transmitidas permanecem idênticas
            assert_eq!(s.power_watts, power);
            assert_eq!(s.raw_power_watts, raw_power);
            assert_eq!(s.cadence_rpm, cad);
            assert_eq!(s.cum_crank_revs, expected_cum_cranks);
            assert_eq!(s.last_crank_event_1024, expected_last_event);
            cmd
        };

        let mut t = t0;
        // 10 s de pedalada normal a 94 rpm / 200 W / 54.5 km/h
        for _ in 0..10 {
            step(&mut s, 1000, &mut t, 200, 200, 94, 54.5, true);
        }
        assert_eq!(s.cadence_filter.state(), CadenceFilterState::Normal);
        let normal_grade = s.trainer_grade_pct;

        // Pico anômalo 202 rpm → telemetria transmitida reporta 202 (sem fabricar), mas física segura ~94 rpm
        step(&mut s, 1000, &mut t, 204, 200, 202, 54.5, true);
        assert_eq!(s.cadence_filter.state(), CadenceFilterState::Suspect);
        assert!((s.trainer_grade_pct - normal_grade).abs() < 0.3);

        // Queda para 0 rpm sob 350 W → Fault, sem parede de +5%
        for _ in 0..5 {
            step(&mut s, 1000, &mut t, 350, 350, 0, 54.5, true);
        }
        assert_eq!(s.cadence_filter.state(), CadenceFilterState::Fault);
        assert!((s.trainer_grade_pct - normal_grade).abs() < 0.4);

        // Mesmo durante Fault, troca de marcha virtual e mudança de inclinação respondem IMEDIATAMENTE!
        let rev_before = s.urgent_tx_rev;
        let grade_g5 = s.trainer_grade_pct;
        s.zwift_gear_ratio = ratio_from_gear_index(14);
        s.mark_urgent_tx();
        let cmd_shift = s.recompute_physics();
        assert_eq!(cmd_shift.urgent_rev, rev_before + 1);
        assert!(
            cmd_shift.grade_pct > grade_g5 + 1.5,
            "gear shift must respond immediately during Fault: {grade_g5} -> {}",
            cmd_shift.grade_pct
        );

        let grade_flat = cmd_shift.grade_pct;
        s.zwift_grade_pct = 5.0;
        s.mark_urgent_tx();
        let cmd_climb = s.recompute_physics();
        assert_eq!(cmd_climb.urgent_rev, rev_before + 2);
        assert!(
            cmd_climb.grade_pct > grade_flat + 3.0,
            "grade change must respond immediately during Fault: {grade_flat} -> {}",
            cmd_climb.grade_pct
        );
    }
}
