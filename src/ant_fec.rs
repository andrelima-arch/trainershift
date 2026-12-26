//! Driver USB ANT+ FE-C em Rust (`rusb` / `libusb0`) para Smart Trainers via ANT USB Stick 2 / USB-m,
//! além de um Modo Simulador integrado para testes sem pedalar.
//!
//! Suporta:
//! - Detecção automática de dongles Dynastream ANT+ (`VID 0x0FCF`, `PID 0x1008` / `0x1009`)
//! - Recepção FE-C Page `0x10` (General FE Data: velocidade) e Page `0x19` (Bike Data: potência e cadência)
//! - Detecção automática do ANT+ Device ID via mensagens estendidas (`0x66`)
//! - Envio de comandos FE-C Page `0x33` (Track Resistance / inclinação), `0x32` (Wind), `0x37` (User Config) e `0x30` (Basic Resistance)

use crate::config::ControlMode;
use rusb::{Context, DeviceHandle, Direction, TransferType, UsbContext};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::{mpsc, watch};
use tracing::{debug, info, warn};

const ANT_VID: u16 = 0x0FCF;
const ANT_PID_USB2: u16 = 0x1008;
const ANT_PID_USBM: u16 = 0x1009;

const ANT_SYNC: u8 = 0xA4;
/// Maior payload de uma mensagem ANT (MESG_MAX_SIZE_VALUE = 41 na biblioteca ANT, que já
/// inclui sync, tamanho, id e checksum; o payload em si é menor). Acima disto é lixo.
const MAX_ANT_PAYLOAD: usize = 41;
const ANTPLUS_NETWORK_KEY: [u8; 8] = [0xB9, 0xA5, 0x21, 0xFB, 0xBD, 0x72, 0xC3, 0x45];

// ANT Message IDs
const MSG_CHANNEL_EVENT: u8 = 0x40;
const MSG_ASSIGN_CHANNEL: u8 = 0x42;
const MSG_SET_CHANNEL_PERIOD: u8 = 0x43;
const MSG_SET_SEARCH_TIMEOUT: u8 = 0x44;
const MSG_SET_RF_FREQ: u8 = 0x45;
const MSG_SET_NETWORK_KEY: u8 = 0x46;
const MSG_SYSTEM_RESET: u8 = 0x4A;
const MSG_OPEN_CHANNEL: u8 = 0x4B;
const MSG_CLOSE_CHANNEL: u8 = 0x4C;
const MSG_BROADCAST_DATA: u8 = 0x4E;
const MSG_ACKNOWLEDGED_DATA: u8 = 0x4F;
const MSG_SET_CHANNEL_ID: u8 = 0x51;
const MSG_SET_LP_SEARCH_TIMEOUT: u8 = 0x63;
const MSG_ENABLE_EXT_RX: u8 = 0x66;
const MSG_STARTUP: u8 = 0x6F;
const MSG_REQUEST: u8 = 0x4D;
const MSG_CHANNEL_STATUS: u8 = 0x52;

// ANT Channel Event Codes (quando msg_id == 0x40 e payload[1] == 0x01)
const EVENT_RX_SEARCH_TIMEOUT: u8 = 0x01;
/// Pacote esperado no período do canal não chegou (perda de pacote).
const EVENT_RX_FAIL: u8 = 0x02;
const EVENT_TRANSFER_TX_COMPLETED: u8 = 0x05;
const EVENT_TRANSFER_TX_FAILED: u8 = 0x06;
const EVENT_CHANNEL_CLOSED: u8 = 0x07;
const EVENT_RX_FAIL_GO_TO_SEARCH: u8 = 0x08;
const EVENT_CHANNEL_COLLISION: u8 = 0x09;
// ANT Response Codes (quando msg_id == 0x40 e payload[1] == MSG_ACKNOWLEDGED_DATA)
const RESPONSE_NO_ERROR: u8 = 0x00;
const RESPONSE_TRANSFER_IN_PROGRESS: u8 = 0x1F;
/// CHANNEL_IN_WRONG_STATE: o canal já está no estado pedido (ex.: já atribuído/aberto).
const RESPONSE_CHANNEL_IN_WRONG_STATE: u8 = 0x15;

const CH_FEC: u8 = 0x00;
const CH_HRM: u8 = 0x01;

const FEC_DEVICE_TYPE: u8 = 17; // 0x11 = Fitness Equipment
const FEC_CHANNEL_PERIOD: u16 = 8192; // 4 Hz
const FEC_RF_FREQ: u8 = 57; // 2457 MHz

/// Busca em alta prioridade do rolo: 4 × 2,5 s = 10 s por ciclo.
const FEC_HP_SEARCH: u8 = 4;

/// Tempo de busca em baixa prioridade do canal do rolo (unidades de 2,5 s).
///
/// O dongle busca primeiro em baixa prioridade, que cede o rádio aos outros canais, e só
/// passa para a alta quando esse tempo acaba. Com `0xFF` (infinito) a alta nunca começa e,
/// com a cinta ativa, o rolo levava de 2 a 48 s para voltar depois de uma falha curta.
/// `0` pula a baixa prioridade. Se um ciclo inteiro não achou o rolo (desligado ou
/// dormindo), o próximo dá 5 s de folga para a cinta cardíaca não ficar sem rádio.
fn fec_lp_search(previous_cycle_failed: bool) -> u8 {
    if previous_cycle_failed { 2 } else { 0 }
}

const HRM_DEVICE_TYPE: u8 = 120; // 0x78 = Heart Rate Monitor (cintas e relógios ANT+)
const HRM_CHANNEL_PERIOD: u16 = 8070; // ~4.06 Hz padrão ANT+ HRM
const HRM_RF_FREQ: u8 = 57; // 2457 MHz

/// Estado de conexão do dongle ANT+, Smart Trainer FE-C e Monitor Cardíaco (HRM).
#[derive(Debug, Clone)]
pub enum AntEvent {
    StickStatus {
        detected: bool,
        name: String,
        error: Option<String>,
    },
    TrainerConnected {
        device_id: u16,
    },
    TrainerDisconnected,
    Telemetry {
        power_watts: u16,
        raw_power_watts: u16,
        cadence_rpm: u8,
        speed_kmh: f64,
        /// Instante da última leitura válida de velocidade física (FE-C Page 0x10).
        /// `None` quando não há leitura válida recente ou o rolo enviou `0xFFFF`.
        speed_updated_at: Option<Instant>,
        /// `true` quando a Page 0x19 trouxe avanço real (event_count, potência ou cadência);
        /// `false` quando o pacote apenas repetiu o buffer congelado do rolo.
        page19_progressed: bool,
    },
    HrmConnected {
        device_id: u16,
    },
    HrmDisconnected,
    HeartRate {
        bpm: u8,
    },
    /// O canal do rolo perdeu a sincronia e voltou depois de `gap` sem pacotes.
    TrainerResynced {
        gap: Duration,
    },
}

/// Comando de resistência enviado pelo orquestrador para o rolo ANT+ FE-C.
#[derive(Debug, Clone, Copy)]
pub struct TrainerResistanceCommand {
    pub mode: ControlMode,
    pub grade_pct: f64,
    pub crr: f64,
    pub cwa: f64,
    pub basic_resistance_pct: f64,
    pub wind_mps: f64,
    pub rider_weight_kg: f64,
    pub bike_weight_kg: f64,
    /// Revisão incrementada em mudanças urgentes (troca de marcha, inclinação do Zwift,
    /// fator de marcha, limites ou peso). Oscilações puras de cadência mantêm o valor.
    pub urgent_rev: u64,
}

#[derive(Debug, Clone, Copy)]
enum PendingTx {
    Resistance(TrainerResistanceCommand),
    UserConfig { rider_kg: f64, bike_kg: f64 },
    Wind { cwa: f64, wind_mps: f64 },
    /// Transferência antiga ainda em andamento no dongle (após 0x1F):
    /// absorve o próximo EVENT_TRANSFER_TX_COMPLETED/FAILED sem creditar ACK ao pacote rejeitado.
    Stale,
}

/// Escalonador determinístico de 1 pacote ACKNOWLEDGED_DATA em voo no Canal 0 FE-C (4 Hz).
struct FecTxScheduler {
    tx_in_flight: Option<(PendingTx, Instant)>,
    next_tx_allowed: Instant,
    last_res_ack_time: Instant,
    last_res_acked: Option<TrainerResistanceCommand>,
    last_user_ack_time: Instant,
    last_user_acked: Option<(f64, f64)>,
    last_wind_ack_time: Instant,
    last_wind_acked: Option<(f64, f64)>,
    consecutive_res_tx: u8,
}

// Cada recepção FE-C libera no máximo um envio no período de 4 Hz.
// A conexão lógica dura 6 s, mas não há slot de TX garantido durante a busca.
#[derive(Default)]
struct FecTxSlot(Option<Instant>);

impl FecTxSlot {
    fn available(&self, now: Instant) -> bool {
        self.0.is_some_and(|rx| now.duration_since(rx) < Duration::from_millis(250))
    }
}

impl FecTxScheduler {
    fn new(now: Instant) -> Self {
        Self {
            tx_in_flight: None,
            next_tx_allowed: now,
            last_res_ack_time: now - Duration::from_secs(10),
            last_res_acked: None,
            last_user_ack_time: now - Duration::from_secs(30),
            last_user_acked: None,
            last_wind_ack_time: now - Duration::from_secs(30),
            last_wind_acked: None,
            consecutive_res_tx: 0,
        }
    }

    fn reset_on_connect(&mut self, now: Instant) {
        self.last_res_acked = None;
        self.last_user_acked = None;
        self.last_wind_acked = None;
        self.tx_in_flight = None;
        self.next_tx_allowed = now;
        self.consecutive_res_tx = 0;
    }

    fn clear_in_flight(&mut self) {
        self.tx_in_flight = None;
    }

    fn on_tx_completed(&mut self, now: Instant) {
        if let Some((kind, _)) = self.tx_in_flight.take() {
            match kind {
                PendingTx::Resistance(c) => {
                    self.last_res_acked = Some(c);
                    self.last_res_ack_time = now;
                    self.consecutive_res_tx = self.consecutive_res_tx.saturating_add(1);
                }
                PendingTx::UserConfig { rider_kg, bike_kg } => {
                    self.last_user_acked = Some((rider_kg, bike_kg));
                    self.last_user_ack_time = now;
                    self.consecutive_res_tx = 0;
                }
                PendingTx::Wind { cwa, wind_mps } => {
                    self.last_wind_acked = Some((cwa, wind_mps));
                    self.last_wind_ack_time = now;
                    self.consecutive_res_tx = 0;
                }
                PendingTx::Stale => {
                    // Transferência anterior terminou no dongle — não credita ACK ao pacote rejeitado.
                }
            }
            self.next_tx_allowed = now + Duration::from_millis(60);
        }
    }

    fn on_tx_failed(&mut self, now: Instant) {
        if self.tx_in_flight.take().is_some() {
            self.next_tx_allowed = now + Duration::from_millis(250);
        }
    }

    fn on_tx_response(&mut self, code: u8, now: Instant) {
        if code == RESPONSE_NO_ERROR {
            return;
        }
        if code == RESPONSE_TRANSFER_IN_PROGRESS {
            // O dongle rejeitou o pacote recém-enviado porque o anterior ainda está em voo.
            // Marca como Stale para que o ACK do pacote anterior não seja creditado ao novo!
            self.tx_in_flight = Some((PendingTx::Stale, now));
            self.next_tx_allowed = now + Duration::from_millis(220);
        } else {
            // Rejeição imediata sem transferência ativa no dongle: libera slot para reenvio
            self.tx_in_flight = None;
            self.next_tx_allowed = now + Duration::from_millis(220);
        }
    }

    fn on_send_started(&mut self, kind: PendingTx, now: Instant) {
        self.tx_in_flight = Some((kind, now));
        self.next_tx_allowed = now + Duration::from_millis(220);
    }

    fn on_send_error(&mut self, now: Instant) {
        self.next_tx_allowed = now + Duration::from_millis(250);
    }

    fn select_next(
        &mut self,
        cmd: TrainerResistanceCommand,
        now: Instant,
    ) -> Option<(PendingTx, [u8; 8])> {
        // Libera trava de segurança com breve cooldown (150ms) para drenar ACK atrasado sem falso positivo
        if let Some((kind, sent_at)) = self.tx_in_flight {
            let timeout = match kind {
                PendingTx::Stale => Duration::from_millis(500),
                _ => Duration::from_millis(750),
            };
            if now.duration_since(sent_at) >= timeout {
                self.tx_in_flight = None;
                self.next_tx_allowed = self.next_tx_allowed.max(now + Duration::from_millis(150));
            }
        }

        if self.tx_in_flight.is_some() || now < self.next_tx_allowed {
            return None;
        }

        let user_changed_now = self.last_user_acked.is_none_or(|(rw, bw)| {
            (cmd.rider_weight_kg - rw).abs() >= 0.05 || (cmd.bike_weight_kg - bw).abs() >= 0.05
        });
        let user_dirty = user_changed_now
            || now.duration_since(self.last_user_ack_time) >= Duration::from_secs(15);

        let res_changed = match self.last_res_acked {
            None => true,
            Some(prev) => {
                let urgent = cmd.urgent_rev != prev.urgent_rev;
                let cadence_cooldown_ok =
                    now.duration_since(self.last_res_ack_time) >= Duration::from_millis(500);
                cmd.mode != prev.mode
                    || match cmd.mode {
                        ControlMode::SimulationGrade => {
                            let grade_diff = (cmd.grade_pct - prev.grade_pct).abs();
                            (cmd.crr - prev.crr).abs() >= 0.0002
                                || if urgent || grade_diff >= 0.50 {
                                    grade_diff >= 0.05
                                } else {
                                    grade_diff >= 0.20 && cadence_cooldown_ok
                                }
                        }
                        ControlMode::BasicResistance => {
                            let res_diff =
                                (cmd.basic_resistance_pct - prev.basic_resistance_pct).abs();
                            if urgent || res_diff >= 2.0 {
                                res_diff >= 0.5
                            } else {
                                res_diff >= 1.0 && cadence_cooldown_ok
                            }
                        }
                    }
            }
        };
        let res_keepalive = now.duration_since(self.last_res_ack_time) >= Duration::from_millis(1000);

        let wind_changed_now = cmd.mode == ControlMode::SimulationGrade
            && self.last_wind_acked.is_none_or(|(cwa, w)| {
                (cmd.cwa - cwa).abs() >= 0.02 || (cmd.wind_mps - w).abs() >= 0.2
            });
        let wind_dirty = cmd.mode == ControlMode::SimulationGrade
            && (wind_changed_now
                || now.duration_since(self.last_wind_ack_time) >= Duration::from_secs(15));

        let build_res_page = |c: TrainerResistanceCommand| match c.mode {
            ControlMode::SimulationGrade => build_fec_track_resistance_page(c.grade_pct, c.crr),
            ControlMode::BasicResistance => {
                build_fec_basic_resistance_page(c.basic_resistance_pct)
            }
        };

        // Prioridade com proteção contra starvation de Vento/Peso durante oscilações contínuas:
        // 1) Mudança imediata de peso (Page 0x37)
        // 2) Mudança real de vento/Cwa após 2 pacotes seguidos de resistência (evita starvation de drafting)
        // 3) Keepalive de peso após 6 pacotes seguidos de resistência
        // 4) Mudança imediata de resistência/inclinação (Page 0x33 / 0x30)
        // 5) Vento/Cwa (mudança ou refresh 15s)
        // 6) Peso (refresh 15s)
        // 7) Keepalive periódico de resistência (1s)
        if user_changed_now {
            Some((
                PendingTx::UserConfig {
                    rider_kg: cmd.rider_weight_kg,
                    bike_kg: cmd.bike_weight_kg,
                },
                build_fec_user_config_page(cmd.rider_weight_kg, cmd.bike_weight_kg),
            ))
        } else if wind_changed_now && self.consecutive_res_tx >= 2 {
            Some((
                PendingTx::Wind {
                    cwa: cmd.cwa,
                    wind_mps: cmd.wind_mps,
                },
                build_fec_wind_resistance_page(cmd.cwa, cmd.wind_mps),
            ))
        } else if user_dirty && self.consecutive_res_tx >= 6 {
            Some((
                PendingTx::UserConfig {
                    rider_kg: cmd.rider_weight_kg,
                    bike_kg: cmd.bike_weight_kg,
                },
                build_fec_user_config_page(cmd.rider_weight_kg, cmd.bike_weight_kg),
            ))
        } else if res_changed {
            Some((PendingTx::Resistance(cmd), build_res_page(cmd)))
        } else if wind_dirty {
            Some((
                PendingTx::Wind {
                    cwa: cmd.cwa,
                    wind_mps: cmd.wind_mps,
                },
                build_fec_wind_resistance_page(cmd.cwa, cmd.wind_mps),
            ))
        } else if user_dirty {
            Some((
                PendingTx::UserConfig {
                    rider_kg: cmd.rider_weight_kg,
                    bike_kg: cmd.bike_weight_kg,
                },
                build_fec_user_config_page(cmd.rider_weight_kg, cmd.bike_weight_kg),
            ))
        } else if res_keepalive {
            Some((PendingTx::Resistance(cmd), build_res_page(cmd)))
        } else {
            None
        }
    }
}

impl Default for TrainerResistanceCommand {
    fn default() -> Self {
        Self {
            mode: ControlMode::SimulationGrade,
            grade_pct: 0.0,
            crr: 0.004,
            cwa: 0.51,
            basic_resistance_pct: 20.0,
            wind_mps: 0.0,
            rider_weight_kg: 75.0,
            bike_weight_kg: 9.0,
            urgent_rev: 0,
        }
    }
}

/// Codifica um frame serial/USB ANT+ com sync byte `0xA4` e checksum XOR.
pub fn encode_ant_frame(msg_id: u8, payload: &[u8]) -> Vec<u8> {
    let mut frame = Vec::with_capacity(payload.len() + 4);
    frame.push(ANT_SYNC);
    frame.push(payload.len() as u8);
    frame.push(msg_id);
    frame.extend_from_slice(payload);
    let checksum = frame.iter().fold(0u8, |acc, &b| acc ^ b);
    frame.push(checksum);
    frame
}

/// FE-C Page 0x33 (51): Track Resistance (Grade % + Crr)
pub fn build_fec_track_resistance_page(grade_pct: f64, crr: f64) -> [u8; 8] {
    let grade_clamped = grade_pct.clamp(-200.0, 200.0);
    let grade_raw = ((grade_clamped + 200.0) / 0.01).round().clamp(0.0, 40000.0) as u16;
    let crr_raw = (crr.clamp(0.0, 0.0127) / 0.00005).round().clamp(0.0, 254.0) as u8;
    let [g_lo, g_hi] = grade_raw.to_le_bytes();
    [0x33, 0xFF, 0xFF, 0xFF, 0xFF, g_lo, g_hi, crr_raw]
}

/// FE-C Page 0x30 (48): Basic Resistance (0.0% .. 100.0% em passos de 0.5%)
pub fn build_fec_basic_resistance_page(resistance_pct: f64) -> [u8; 8] {
    let raw = (resistance_pct.clamp(0.0, 100.0) * 2.0).round() as u8;
    [0x30, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, raw]
}

/// FE-C Page 0x32 (50): Wind Resistance (`cwa` em kg/m, resolução 0.01; `wind_mps` convertido p/ km/h)
pub fn build_fec_wind_resistance_page(cwa: f64, wind_mps: f64) -> [u8; 8] {
    let cwa_raw = (cwa.clamp(0.0, 1.86) * 100.0).round().clamp(0.0, 186.0) as u8;
    let wind_kmh = (wind_mps * 3.6).clamp(-127.0, 127.0);
    let wind_raw = (wind_kmh + 127.0).round().clamp(0.0, 254.0) as u8;
    [0x32, 0xFF, 0xFF, 0xFF, 0xFF, cwa_raw, wind_raw, 100] // drafting factor 1.00
}

/// FE-C Page 0x37 (55): User Configuration (peso ciclista + bike)
pub fn build_fec_user_config_page(rider_kg: f64, bike_kg: f64) -> [u8; 8] {
    let user_raw = (rider_kg.clamp(30.0, 250.0) * 100.0).round() as u16;
    let bike_raw = (bike_kg.clamp(2.0, 50.0) / 0.05).round().clamp(0.0, 1000.0) as u16;
    let [u_lo, u_hi] = user_raw.to_le_bytes();
    let byte4 = ((bike_raw & 0x0F) as u8) << 4 | 0x0F; // wheel offset invalid (0xF) + bike low nibble
    let byte5 = ((bike_raw >> 4) & 0xFF) as u8;
    [0x37, u_lo, u_hi, 0xFF, byte4, byte5, 70, 0xFF] // wheel diameter 0.70m
}

/// Campos comuns a todas as páginas do perfil ANT+ HRM (0..7).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HrmPage {
    pub bpm: u8,
    pub beat_count: u8,
    pub beat_time_1024: u16,
}

/// Decodifica BPM, contador de batimentos e timestamp de batimento (1/1024 s) de qualquer página ANT+ HRM.
pub fn decode_ant_hrm_page_full(data: &[u8]) -> Option<HrmPage> {
    if data.len() < 8 {
        return None;
    }
    let beat_time_1024 = u16::from_le_bytes([data[4], data[5]]);
    let beat_count = data[6];
    let raw_bpm = data[7];
    let bpm = if (1..=254).contains(&raw_bpm) {
        raw_bpm
    } else {
        0
    };
    Some(HrmPage {
        bpm,
        beat_count,
        beat_time_1024,
    })
}

/// Decodifica batimentos por minuto (BPM) e contador de batimentos de qualquer página ANT+ HRM.
/// Em todas as páginas do perfil ANT+ HRM (0..7), `data[6]` é o Beat Count e `data[7]` é o Computed HR.
pub fn decode_ant_hrm_page(data: &[u8]) -> Option<(u8, u8)> {
    decode_ant_hrm_page_full(data).map(|p| (p.bpm, p.beat_count))
}

/// Rastreia batimentos ANT+ HRM e zera o BPM quando o sensor congela `beat_count` ou
/// `beat_time_1024` por mais de 8 s (ex.: cinta retirada do peito ainda em standby).
#[derive(Debug, Clone)]
pub struct HrmTracker {
    last_beat_count: Option<u8>,
    last_beat_time: Option<u16>,
    seen_nonzero_beat_time: bool,
    last_beat_change: Instant,
}

impl HrmTracker {
    pub const STALE_AFTER: Duration = Duration::from_secs(8);

    pub fn new(now: Instant) -> Self {
        Self {
            last_beat_count: None,
            last_beat_time: None,
            seen_nonzero_beat_time: false,
            last_beat_change: now,
        }
    }

    pub fn reset(&mut self, now: Instant) {
        self.last_beat_count = None;
        self.last_beat_time = None;
        self.seen_nonzero_beat_time = false;
        self.last_beat_change = now;
    }

    pub fn update(&mut self, page: HrmPage, now: Instant) -> u8 {
        if page.beat_time_1024 != 0 {
            self.seen_nonzero_beat_time = true;
        }
        let progressed = match self.last_beat_count {
            None => true,
            Some(prev_count) => {
                prev_count != page.beat_count
                    && (!self.seen_nonzero_beat_time
                        || self.last_beat_time != Some(page.beat_time_1024))
            }
        };
        if progressed {
            self.last_beat_count = Some(page.beat_count);
            self.last_beat_time = Some(page.beat_time_1024);
            self.last_beat_change = now;
            page.bpm
        } else if now.duration_since(self.last_beat_change) > Self::STALE_AFTER {
            0
        } else {
            page.bpm
        }
    }
}

/// Device Number da extensão "flagged" de uma mensagem de dados ANT+
/// (`[canal, 8 bytes de dados, flag, dev_lo, dev_hi, dev_type, trans_type]`).
/// Devolve `None` sem extensão, com flag sem o bit 0x80 ou com ID 0 (curinga).
pub fn extended_device_id(payload: &[u8]) -> Option<u16> {
    if payload.len() >= 14 && (payload[9] & 0x80) != 0 {
        let id = u16::from_le_bytes([payload[10], payload[11]]);
        (id != 0).then_some(id)
    } else {
        None
    }
}

/// Página FE-C 0x10 (General FE Data): velocidade instantânea em km/h.
/// `None` quando o rolo marca o campo como inválido (`0xFFFF`).
pub fn decode_fec_page10_speed_kmh(data: &[u8; 8]) -> Option<f64> {
    let speed_raw = u16::from_le_bytes([data[4], data[5]]);
    // 0.001 m/s -> km/h (* 3.6 / 1000)
    (speed_raw != 0xFFFF).then_some((speed_raw as f64) * 0.0036)
}

/// Campos da página FE-C 0x19 (Specific Trainer Data).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FecPage19 {
    pub event_count: u8,
    /// `None` quando o rolo marca a cadência como inválida (`0xFF`).
    pub cadence_rpm: Option<u8>,
    /// Potência acumulada em watts (bytes 3..4 LE, wrap em 65536 W).
    pub accumulated_power: u16,
    /// `None` quando o rolo marca a potência como inválida (`0x0FFF`).
    pub power_watts: Option<u16>,
}

pub fn decode_fec_page19(data: &[u8; 8]) -> FecPage19 {
    let accumulated_power = u16::from_le_bytes([data[3], data[4]]);
    let power_raw = (data[5] as u16) | (((data[6] & 0x0F) as u16) << 8);
    FecPage19 {
        event_count: data[1],
        cadence_rpm: (data[2] != 0xFF).then_some(data[2]),
        accumulated_power,
        power_watts: (power_raw != 0x0FFF).then_some(power_raw),
    }
}

/// Mantém a última potência/cadência válidas da página 0x19, usa `accumulated_power`
/// conforme a spec ANT+ FE-C quando há perda de pacotes ou zero espúrio com energia acumulada,
/// filtra no máximo 1 pacote isolado de 0 W com cadência ativa (sem criar "sticky watts"),
/// e zera os valores quando o rolo congela o buffer por mais de 5 s.
#[derive(Debug, Clone)]
pub struct Page19Tracker {
    last_event_count: Option<u8>,
    last_accum_power: u16,
    last_change: Instant,
    /// Últimos valores válidos vistos no pacote (o que o rolo está mandando).
    packet_power_watts: u16,
    packet_cadence_rpm: u8,
    /// Potência instantânea bruta para diagnóstico/log (zerada se buffer congelar).
    raw_power_watts: u16,
    /// Último instante com potência positiva real (limita janela do filtro de glitch).
    last_nonzero_power_at: Option<Instant>,
    /// Último instante em que um glitch isolado de 0 W foi filtrado (evita inflar potência).
    last_zero_glitch_at: Option<Instant>,
    /// `true` quando estamos segurando a potência anterior sobre 1 único pacote 0 W.
    zero_glitch_held: bool,
    /// Valores reportados (zerados quando o buffer congela).
    power_watts: u16,
    cadence_rpm: u8,
    /// `true` se o último `update()` trouxe pacote novo real (não repetição de buffer).
    last_progressed: bool,
    /// O que o último `update()` fez (só diagnóstico; não altera o cálculo).
    last_filters: Page19Filters,
}

/// Filtros que atuaram no último pacote da Page 0x19 (painel de saúde do sinal).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Page19Filters {
    /// Glitch isolado de 0 W segurado (com cadência ativa).
    pub zero_filtered: bool,
    /// Potência recuperada por `accumulated_power` (perda de pacote ou 0 W com energia).
    pub accum_recovered: bool,
    /// Buffer congelado: potência e cadência zeradas após 5 s sem mudança.
    pub frozen: bool,
}

impl Page19Tracker {
    pub const STALE_AFTER: Duration = Duration::from_secs(5);
    /// Acima de 16 eventos perdidos (~4 s), descarta o delta de potência acumulada (evita wrap múltiplo).
    pub const MAX_ACCUM_EVENT_GAP: u8 = 16;
    /// Teto plausível para média via `accumulated_power` (protege contra reset de contador no rolo).
    pub const MAX_PLAUSIBLE_AVG_POWER: u16 = 2500;
    /// Janela máxima para segurar 1 único pacote 0 W isolado com cadência ativa (anti sticky watts).
    pub const ZERO_GLITCH_MAX_HOLD: Duration = Duration::from_millis(600);
    /// Intervalo mínimo entre dois filtramentos de 0 W isolado (evita inflar oscilação 500/0/500).
    pub const ZERO_GLITCH_COOLDOWN: Duration = Duration::from_secs(3);

    pub fn new(now: Instant) -> Self {
        Self {
            last_event_count: None,
            last_accum_power: 0,
            last_change: now,
            packet_power_watts: 0,
            packet_cadence_rpm: 0,
            raw_power_watts: 0,
            last_nonzero_power_at: None,
            last_zero_glitch_at: None,
            zero_glitch_held: false,
            power_watts: 0,
            cadence_rpm: 0,
            last_progressed: false,
            last_filters: Page19Filters::default(),
        }
    }

    /// Filtros que atuaram no último `update()`.
    pub fn last_filters(&self) -> Page19Filters {
        self.last_filters
    }

    /// Última potência instantânea bruta recebida na Page 0x19 (0 se congelada).
    pub fn raw_power_watts(&self) -> u16 {
        self.raw_power_watts
    }

    /// Indica se o último pacote Page 0x19 representou leitura nova real (não repetição).
    pub fn last_progressed(&self) -> bool {
        self.last_progressed
    }

    /// Aplica um pacote e devolve `(potência, cadência)` a reportar.
    pub fn update(&mut self, page: FecPage19, now: Instant) -> (u16, u8) {
        // Campo inválido (0xFF / 0x0FFF) mantém o último valor válido do rolo.
        let pkt_cad = page.cadence_rpm.unwrap_or(self.packet_cadence_rpm);
        let pkt_pow = page.power_watts.unwrap_or(self.packet_power_watts);
        let prev_event_count = self.last_event_count;
        let prev_accum_power = self.last_accum_power;
        self.last_filters = Page19Filters::default();

        // Compara com o último *pacote*, não com o valor reportado: depois de zerar um
        // buffer congelado, o mesmo pacote repetido não pode contar como mudança.
        let progressed = prev_event_count != Some(page.event_count)
            || pkt_pow != self.packet_power_watts
            || pkt_cad != self.packet_cadence_rpm;
        self.last_progressed = progressed;
        if progressed {
            let mut resolved_power = pkt_pow;

            // Spec ANT+ FE-C (Page 0x19): `0x0FFF` invalida instantânea E acumulada;
            // quando válida e o contador avançou, Δaccum / Δevents recupera potência real
            // em perda de pacotes (Δevents > 1) ou se o instantâneo zerou apesar de energia acumulada.
            if page.power_watts.is_some()
                && let Some(prev_ev) = prev_event_count
            {
                let delta_events = page.event_count.wrapping_sub(prev_ev);
                if (1..=Self::MAX_ACCUM_EVENT_GAP).contains(&delta_events) {
                    let delta_accum = page.accumulated_power.wrapping_sub(prev_accum_power);
                    if delta_accum > 0 {
                        let avg = ((delta_accum as u32 + (delta_events as u32 / 2))
                            / delta_events as u32) as u16;
                        if avg <= Self::MAX_PLAUSIBLE_AVG_POWER
                            && (delta_events > 1 || pkt_pow == 0)
                        {
                            self.last_filters.accum_recovered = avg != pkt_pow;
                            resolved_power = avg;
                        }
                    }
                }
            }

            // Proteção estrita contra glitch isolado de 1 pacote 0 W enquanto o rolo ainda
            // reporta cadência > 0 (sem "sticky watts" em paradas reais e sem inflar oscilações):
            // - cadência == 0: zera IMEDIATAMENTE.
            // - 2º pacote 0 W seguido ou > 600 ms desde última potência > 0: zera IMEDIATAMENTE.
            // - cooldown de 3 s impede transformar alternância 500/0/500 em 500 contínuo.
            let can_bridge_zero = resolved_power == 0
                && self.power_watts > 0
                && pkt_cad > 0
                && !self.zero_glitch_held
                && self
                    .last_nonzero_power_at
                    .is_some_and(|t| now.duration_since(t) <= Self::ZERO_GLITCH_MAX_HOLD)
                && self
                    .last_zero_glitch_at
                    .is_none_or(|t| now.duration_since(t) >= Self::ZERO_GLITCH_COOLDOWN);

            let reported_power = if can_bridge_zero {
                self.last_filters.zero_filtered = true;
                self.zero_glitch_held = true;
                self.last_zero_glitch_at = Some(now);
                self.power_watts
            } else {
                self.zero_glitch_held = false;
                if resolved_power > 0 {
                    self.last_nonzero_power_at = Some(now);
                }
                resolved_power
            };

            self.last_event_count = Some(page.event_count);
            if page.power_watts.is_some() {
                self.last_accum_power = page.accumulated_power;
            }
            self.last_change = now;
            self.packet_power_watts = pkt_pow;
            self.packet_cadence_rpm = pkt_cad;
            self.raw_power_watts = pkt_pow;
            self.power_watts = reported_power;
            self.cadence_rpm = pkt_cad;
        } else if self.zero_glitch_held
            && self
                .last_nonzero_power_at
                .is_none_or(|t| now.duration_since(t) > Self::ZERO_GLITCH_MAX_HOLD)
        {
            // Se o buffer congelou logo em cima de um 0 W que estava em observação,
            // zera assim que passa a janela curta (600 ms) em vez de esperar 5 s.
            self.power_watts = 0;
            self.raw_power_watts = 0;
            self.zero_glitch_held = false;
        } else if now.duration_since(self.last_change) > Self::STALE_AFTER {
            // Proteção contra buffer congelado quando o ciclista para de pedalar
            self.last_filters.frozen = self.power_watts > 0 || self.cadence_rpm > 0;
            self.power_watts = 0;
            self.raw_power_watts = 0;
            self.cadence_rpm = 0;
            self.zero_glitch_held = false;
        }
        (self.power_watts, self.cadence_rpm)
    }

    /// Chamado quando o sinal do rolo é perdido: o próximo pacote conta como novo.
    pub fn forget_event_count(&mut self) {
        self.last_event_count = None;
        self.zero_glitch_held = false;
        self.last_progressed = false;
    }
}

/// O que fazer com o dongle neste instante (ver [`StickWatchdog`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StickCheck {
    Idle,
    /// Pedir o status do canal 0 para ver se o dongle ainda responde.
    SendProbe,
    /// O dongle não respondeu às sondas: encerrar a sessão e reabrir o USB.
    Unresponsive,
}

/// Detecta um dongle que parou de responder sem dar erro de USB.
///
/// Silêncio sozinho não basta: enquanto o canal procura o rolo, o dongle pode ficar sem
/// mandar nada. Por isso, depois de `SILENCE_BEFORE_PROBE` sem frames, manda uma sonda
/// (`MSG_REQUEST` de Channel Status, que é um comando local ao dongle e não ocupa o rádio)
/// e só desiste depois de `MAX_UNANSWERED` sondas sem resposta.
#[derive(Debug, Clone)]
pub struct StickWatchdog {
    last_frame: Instant,
    probe_sent_at: Option<Instant>,
    unanswered: u8,
}

impl StickWatchdog {
    pub const SILENCE_BEFORE_PROBE: Duration = Duration::from_secs(5);
    pub const PROBE_TIMEOUT: Duration = Duration::from_secs(1);
    pub const MAX_UNANSWERED: u8 = 2;

    pub fn new(now: Instant) -> Self {
        Self {
            last_frame: now,
            probe_sent_at: None,
            unanswered: 0,
        }
    }

    /// Qualquer frame válido do dongle prova que ele está vivo.
    pub fn on_frame(&mut self, now: Instant) {
        self.last_frame = now;
        self.probe_sent_at = None;
        self.unanswered = 0;
    }

    pub fn poll(&mut self, now: Instant) -> StickCheck {
        match self.probe_sent_at {
            Some(sent) if now.duration_since(sent) < Self::PROBE_TIMEOUT => StickCheck::Idle,
            Some(_) => {
                self.unanswered = self.unanswered.saturating_add(1);
                if self.unanswered >= Self::MAX_UNANSWERED {
                    StickCheck::Unresponsive
                } else {
                    self.probe_sent_at = Some(now);
                    StickCheck::SendProbe
                }
            }
            None if now.duration_since(self.last_frame) >= Self::SILENCE_BEFORE_PROBE => {
                self.probe_sent_at = Some(now);
                StickCheck::SendProbe
            }
            None => StickCheck::Idle,
        }
    }
}

/// Decodificador incremental de frames ANT+ vindos do USB bulk IN.
struct AntFrameParser {
    buf: Vec<u8>,
}

impl AntFrameParser {
    fn new() -> Self {
        Self {
            buf: Vec::with_capacity(256),
        }
    }

    fn feed(&mut self, data: &[u8]) -> Vec<(u8, Vec<u8>)> {
        self.buf.extend_from_slice(data);
        let mut frames = Vec::new();

        loop {
            let Some(sync_pos) = self.buf.iter().position(|&b| b == ANT_SYNC) else {
                self.buf.clear();
                break;
            };
            if sync_pos > 0 {
                self.buf.drain(0..sync_pos);
            }
            if self.buf.len() < 4 {
                break;
            }
            let payload_len = self.buf[1] as usize;
            if payload_len > MAX_ANT_PAYLOAD {
                // Nenhuma mensagem ANT tem esse tamanho: é um 0xA4 perdido no meio de lixo.
                // Descarta já, em vez de esperar até 259 bytes e segurar os frames válidos.
                self.buf.remove(0);
                continue;
            }
            let total_len = payload_len + 4;
            if self.buf.len() < total_len {
                break;
            }
            let checksum = self.buf[..total_len - 1]
                .iter()
                .fold(0u8, |acc, &b| acc ^ b);
            if checksum == self.buf[total_len - 1] {
                let msg_id = self.buf[2];
                let payload = self.buf[3..3 + payload_len].to_vec();
                frames.push((msg_id, payload));
                self.buf.drain(0..total_len);
            } else {
                // Descarta apenas o sync inválido e tenta resincronizar
                self.buf.remove(0);
            }
        }

        frames
    }
}

/// Inicia a thread dedicada do driver ANT+ (Canal 0 FE-C + Canal 1 HRM, ou simulador).
#[allow(clippy::too_many_arguments)]
pub fn spawn_ant_worker(
    event_tx: mpsc::UnboundedSender<AntEvent>,
    cmd_rx: watch::Receiver<TrainerResistanceCommand>,
    simulator_flag: Arc<AtomicBool>,
    rescan_flag: Arc<AtomicBool>,
    hrm_enabled_flag: Arc<AtomicBool>,
    release_usb_flag: Arc<AtomicBool>,
    preferred_device_id: u16,
    preferred_hrm_device_id: u16,
) {
    std::thread::Builder::new()
        .name("ant-fec-worker".into())
        .spawn(move || {
            ant_worker_loop(
                event_tx,
                cmd_rx,
                simulator_flag,
                rescan_flag,
                hrm_enabled_flag,
                release_usb_flag,
                preferred_device_id,
                preferred_hrm_device_id,
            );
        })
        .expect("failed to spawn ANT+ worker thread");
}

enum AntUsbTransport {
    #[cfg(target_os = "windows")]
    LibUsb0(crate::libusb0_win::LibUsb0Device),
    Rusb {
        handle: DeviceHandle<Context>,
        iface: u8,
        in_ep: u8,
        out_ep: u8,
        name: String,
    },
}

impl AntUsbTransport {
    fn name(&self) -> &str {
        match self {
            #[cfg(target_os = "windows")]
            Self::LibUsb0(d) => &d.name,
            Self::Rusb { name, .. } => name,
        }
    }

    fn write(&self, data: &[u8], timeout: Duration) -> anyhow::Result<()> {
        match self {
            #[cfg(target_os = "windows")]
            Self::LibUsb0(d) => d
                .write_bulk(data, timeout)
                .map(|_| ())
                .map_err(|e| anyhow::anyhow!(e)),
            Self::Rusb { handle, out_ep, .. } => {
                handle.write_bulk(*out_ep, data, timeout)?;
                Ok(())
            }
        }
    }

    /// Retorna `Ok(0)` em caso de timeout normal.
    fn read(&self, buf: &mut [u8], timeout: Duration) -> anyhow::Result<usize> {
        match self {
            #[cfg(target_os = "windows")]
            Self::LibUsb0(d) => d.read_bulk(buf, timeout).map_err(|e| anyhow::anyhow!(e)),
            Self::Rusb { handle, in_ep, .. } => match handle.read_bulk(*in_ep, buf, timeout) {
                Ok(n) => Ok(n),
                Err(rusb::Error::Timeout) => Ok(0),
                Err(e) => Err(anyhow::anyhow!(e)),
            },
        }
    }

    fn close_channel_best_effort(&self) {
        let _ = send_ant(self, MSG_CLOSE_CHANNEL, &[CH_FEC]);
        let _ = send_ant(self, MSG_CLOSE_CHANNEL, &[CH_HRM]);
    }

    fn clear_and_drain(&self) {
        match self {
            #[cfg(target_os = "windows")]
            Self::LibUsb0(d) => d.clear_endpoints(),
            Self::Rusb {
                handle,
                in_ep,
                out_ep,
                ..
            } => {
                let _ = handle.clear_halt(*in_ep);
                let _ = handle.clear_halt(*out_ep);
            }
        }
        let mut drain = [0u8; 64];
        for _ in 0..16 {
            match self.read(&mut drain, Duration::from_millis(20)) {
                Ok(0) | Err(_) => break,
                Ok(_) => {}
            }
        }
    }

    fn reset_usb(&self) {
        match self {
            #[cfg(target_os = "windows")]
            Self::LibUsb0(d) => d.reset_device(),
            Self::Rusb { handle, .. } => {
                let _ = handle.reset();
            }
        }
    }
}

impl Drop for AntUsbTransport {
    fn drop(&mut self) {
        if let Self::Rusb { handle, iface, .. } = self {
            let _ = handle.release_interface(*iface);
        }
    }
}

/// Espera antes de reabrir o dongle depois de `consecutive_failures` sessões seguidas
/// que falharam: 2 s, 2 s, 4 s, 8 s e depois 10 s.
///
/// A 1ª nova tentativa fica em 2 s de propósito: é ela que recupera um canal deixado
/// aberto por um processo anterior (resposta `0x15`). Dongle ausente não entra na conta
/// (continua sendo procurado a cada 2 s, para detectar logo quando for reconectado).
pub fn ant_retry_delay(consecutive_failures: u32) -> Duration {
    let secs = match consecutive_failures {
        0 | 1 => 2,
        2 => 4,
        3 => 8,
        _ => 10,
    };
    Duration::from_secs(secs)
}

/// Uma sessão que durou pelo menos isto é considerada saudável e zera a contagem de falhas.
const HEALTHY_SESSION: Duration = Duration::from_secs(30);

#[allow(clippy::too_many_arguments)]
fn ant_worker_loop(
    event_tx: mpsc::UnboundedSender<AntEvent>,
    cmd_rx: watch::Receiver<TrainerResistanceCommand>,
    simulator_flag: Arc<AtomicBool>,
    rescan_flag: Arc<AtomicBool>,
    hrm_enabled_flag: Arc<AtomicBool>,
    release_usb_flag: Arc<AtomicBool>,
    preferred_device_id: u16,
    preferred_hrm_device_id: u16,
) {
    let mut sim_phase: f64 = 0.0;
    let mut consecutive_failures: u32 = 0;

    loop {
        if simulator_flag.load(Ordering::Relaxed) {
            let _ = event_tx.send(AntEvent::StickStatus {
                detected: true,
                name: "Simulador Virtual ANT+ FE-C".into(),
                error: None,
            });
            let _ = event_tx.send(AntEvent::TrainerConnected { device_id: 2026 });
            let mut sim_hrm_on = false;

            while simulator_flag.load(Ordering::Relaxed) {
                sim_phase += 0.25;
                let cmd = *cmd_rx.borrow();
                // Gera potência/cadência realista que responde à inclinação enviada ao rolo
                let cadence = (84.0 + (sim_phase * 0.4).sin() * 4.0).round() as u8;
                let base_power = 185.0 + cmd.grade_pct * 12.0 + (sim_phase * 0.7).sin() * 8.0;
                let power = base_power.clamp(60.0, 650.0).round() as u16;
                let speed = (28.0 - cmd.grade_pct * 1.1).clamp(8.0, 55.0);

                let _ = event_tx.send(AntEvent::Telemetry {
                    power_watts: power,
                    raw_power_watts: power,
                    cadence_rpm: cadence,
                    speed_kmh: speed,
                    speed_updated_at: Some(Instant::now()),
                    page19_progressed: true,
                });

                let want_hrm = hrm_enabled_flag.load(Ordering::Relaxed);
                if want_hrm && !sim_hrm_on {
                    sim_hrm_on = true;
                    let _ = event_tx.send(AntEvent::HrmConnected { device_id: 2027 });
                } else if !want_hrm && sim_hrm_on {
                    sim_hrm_on = false;
                    let _ = event_tx.send(AntEvent::HrmDisconnected);
                }
                if sim_hrm_on {
                    let sim_bpm = (132.0 + cmd.grade_pct * 2.2 + (sim_phase * 0.25).sin() * 5.0)
                        .clamp(95.0, 185.0)
                        .round() as u8;
                    let _ = event_tx.send(AntEvent::HeartRate { bpm: sim_bpm });
                }

                std::thread::sleep(Duration::from_millis(250));
            }
            if sim_hrm_on {
                let _ = event_tx.send(AntEvent::HrmDisconnected);
            }
            let _ = event_tx.send(AntEvent::TrainerDisconnected);
            continue;
        }

        // Quando o modo MyWhoosh opera sem Ponte Rolo ANT+ (DirCon), liberamos o dongle USB
        // completamente para que o MyWhoosh pareie Rolo + Monitor Cardíaco nativamente por ANT+.
        if release_usb_flag.load(Ordering::Relaxed) {
            consecutive_failures = 0;
            let _ = event_tx.send(AntEvent::TrainerDisconnected);
            let _ = event_tx.send(AntEvent::HrmDisconnected);
            let _ = event_tx.send(AntEvent::StickStatus {
                detected: false,
                name: "ANT+ liberado para o MyWhoosh (Rolo + HRM nativos)".into(),
                error: None,
            });
            while release_usb_flag.load(Ordering::Relaxed)
                && !simulator_flag.load(Ordering::Relaxed)
            {
                let _ = rescan_flag.swap(false, Ordering::Relaxed);
                std::thread::sleep(Duration::from_millis(100));
            }
            continue;
        }

        // Modo Hardware Real: tenta libusb0.dll (driver oficial Windows) e fallback para rusb/WinUSB
        match open_ant_usb_stick() {
            Ok(transport) => {
                let stick_name = transport.name().to_string();
                info!("ANT+ USB conectado: {}", stick_name);
                let _ = event_tx.send(AntEvent::StickStatus {
                    detected: true,
                    name: stick_name.clone(),
                    error: None,
                });

                let session_start = Instant::now();
                let result = run_ant_session(
                    &transport,
                    &event_tx,
                    &cmd_rx,
                    &simulator_flag,
                    &rescan_flag,
                    &hrm_enabled_flag,
                    &release_usb_flag,
                    preferred_device_id,
                    preferred_hrm_device_id,
                );
                consecutive_failures = match &result {
                    Ok(()) => 0,
                    Err(_) if session_start.elapsed() >= HEALTHY_SESSION => 1,
                    Err(_) => consecutive_failures.saturating_add(1),
                };
                if let Err(err) = result {
                    crate::signal::record(|s| s.stick_restarts = s.stick_restarts.saturating_add(1));
                    warn!("Sessão ANT+ encerrada: {}", err);
                    let _ = event_tx.send(AntEvent::TrainerDisconnected);
                    let _ = event_tx.send(AntEvent::HrmDisconnected);
                    let _ = event_tx.send(AntEvent::StickStatus {
                        detected: false,
                        name: stick_name,
                        error: Some(err.to_string()),
                    });
                }

                transport.close_channel_best_effort();
                drop(transport);
                if release_usb_flag.load(Ordering::Relaxed) {
                    info!("ANT+ USB liberado (interface fechada para uso nativo no MyWhoosh)");
                    continue;
                }
            }
            Err(err) => {
                // Dongle ausente: procura a cada 2 s, sem herdar a espera de falhas anteriores.
                consecutive_failures = 0;
                debug!("ANT+ USB indisponível: {}", err);
                let _ = event_tx.send(AntEvent::StickStatus {
                    detected: false,
                    name: "Nenhum dongle ANT+ conectado".into(),
                    error: Some(err.to_string()),
                });
                let _ = event_tx.send(AntEvent::TrainerDisconnected);
                let _ = event_tx.send(AntEvent::HrmDisconnected);
            }
        }

        // Aguarda antes de tentar reconectar (interrompe imediatamente se entrar em simulador
        // ou rescan; o rescan manual também zera a contagem de falhas).
        let delay = ant_retry_delay(consecutive_failures);
        if consecutive_failures >= 2 {
            info!(
                "ANT+: {} falhas seguidas, nova tentativa em {} s",
                consecutive_failures,
                delay.as_secs()
            );
        }
        let wait_until = Instant::now() + delay;
        while Instant::now() < wait_until {
            if simulator_flag.load(Ordering::Relaxed) || release_usb_flag.load(Ordering::Relaxed) {
                break;
            }
            if rescan_flag.swap(false, Ordering::Relaxed) {
                consecutive_failures = 0;
                break;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    }
}

fn open_ant_usb_stick() -> anyhow::Result<AntUsbTransport> {
    #[cfg(target_os = "windows")]
    {
        match crate::libusb0_win::LibUsb0Device::open_ant(ANT_VID, &[ANT_PID_USB2, ANT_PID_USBM]) {
            Ok(dev) => return Ok(AntUsbTransport::LibUsb0(dev)),
            Err(err) => {
                let msg = err.to_string();
                if msg.contains("ocupado") {
                    return Err(err);
                }
                debug!("libusb0 indisponível ({}), tentando rusb/WinUSB...", msg);
            }
        }
    }

    let context = Context::new()?;
    for device in context.devices()?.iter() {
        let desc = match device.device_descriptor() {
            Ok(d) => d,
            Err(_) => continue,
        };
        if desc.vendor_id() != ANT_VID
            || (desc.product_id() != ANT_PID_USB2 && desc.product_id() != ANT_PID_USBM)
        {
            continue;
        }

        let name = if desc.product_id() == ANT_PID_USB2 {
            "ANT USB Stick 2 (WinUSB)".to_string()
        } else {
            "ANT USB-m Stick (WinUSB)".to_string()
        };

        let config = device.active_config_descriptor()?;
        let mut found_ep = None;
        for iface in config.interfaces() {
            for iface_desc in iface.descriptors() {
                let mut in_ep = None;
                let mut out_ep = None;
                for ep in iface_desc.endpoint_descriptors() {
                    if ep.transfer_type() == TransferType::Bulk {
                        match ep.direction() {
                            Direction::In => in_ep = Some(ep.address()),
                            Direction::Out => out_ep = Some(ep.address()),
                        }
                    }
                }
                if let (Some(i), Some(o)) = (in_ep, out_ep) {
                    found_ep = Some((iface_desc.interface_number(), i, o));
                    break;
                }
            }
            if found_ep.is_some() {
                break;
            }
        }

        let (iface_num, in_ep, out_ep) =
            found_ep.ok_or_else(|| anyhow::anyhow!("Endpoints bulk ANT+ não encontrados"))?;

        let handle = device.open().map_err(|e| {
            if e == rusb::Error::Access {
                anyhow::anyhow!(
                    "Dongle ANT+ sem permissão ou em uso por outro app (feche MyWhoosh/QZ/Garmin/ANT+ no Zwift)"
                )
            } else {
                anyhow::anyhow!("Erro ao abrir ANT+ USB: {}", e)
            }
        })?;
        let _ = handle.set_active_configuration(1);
        handle.claim_interface(iface_num)?;
        return Ok(AntUsbTransport::Rusb {
            handle,
            iface: iface_num,
            in_ep,
            out_ep,
            name,
        });
    }

    Err(anyhow::anyhow!(
        "Plugue o ANT USB Stick 2 (ou ative o Modo Simulador na tela)"
    ))
}

fn send_ant(transport: &AntUsbTransport, msg_id: u8, payload: &[u8]) -> anyhow::Result<()> {
    let frame = encode_ant_frame(msg_id, payload);
    transport.write(&frame, Duration::from_millis(1000))
}

/// Envia um comando de configuração ANT+ e aguarda a resposta `0x40` correspondente do dongle.
/// Resultado da confirmação (channel response) de um comando de configuração ANT+.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AckResult {
    /// Código devolvido pelo rádio (`0x00` = sucesso).
    Code(u8),
    /// Nenhuma confirmação em 600 ms.
    Timeout,
}

impl std::fmt::Display for AckResult {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            AckResult::Code(c) => write!(f, "{c:02X}"),
            AckResult::Timeout => write!(f, "--"),
        }
    }
}

/// Decide se um comando de configuração deu certo, dada a primeira tentativa e a
/// eventual repetição depois de um timeout.
///
/// Só se repete depois de timeout. Na repetição, `0x15` (CHANNEL_IN_WRONG_STATE) conta
/// como sucesso para ASSIGN e OPEN: a confirmação da 1ª tentativa pode ter se perdido
/// depois de o comando ser aplicado. Na 1ª tentativa, `0x15` é falha: indica um canal
/// deixado aberto por um processo anterior, e a sessão precisa recomeçar com reset.
pub fn ack_accepted(msg_id: u8, first: AckResult, retry: Option<AckResult>) -> bool {
    let idempotent_on_retry = msg_id == MSG_ASSIGN_CHANNEL || msg_id == MSG_OPEN_CHANNEL;
    match (first, retry) {
        (AckResult::Code(RESPONSE_NO_ERROR), _) => true,
        (AckResult::Timeout, Some(AckResult::Code(RESPONSE_NO_ERROR))) => true,
        (AckResult::Timeout, Some(AckResult::Code(RESPONSE_CHANNEL_IN_WRONG_STATE))) => {
            idempotent_on_retry
        }
        _ => false,
    }
}

fn send_ant_cmd(
    transport: &AntUsbTransport,
    parser: &mut AntFrameParser,
    msg_id: u8,
    payload: &[u8],
) -> anyhow::Result<AckResult> {
    let expected_ch = payload.first().copied().unwrap_or(0x00);
    send_ant(transport, msg_id, payload)?;
    let deadline = Instant::now() + Duration::from_millis(600);
    let mut buf = [0u8; 64];

    while Instant::now() < deadline {
        match transport.read(&mut buf, Duration::from_millis(50)) {
            Ok(n) if n > 0 => {
                for (rx_id, rx_payload) in parser.feed(&buf[..n]) {
                    if rx_id == MSG_CHANNEL_EVENT
                        && rx_payload.len() >= 3
                        && rx_payload[1] == msg_id
                        && (msg_id == MSG_SET_NETWORK_KEY
                            || msg_id == MSG_ENABLE_EXT_RX
                            || rx_payload[0] == expected_ch)
                    {
                        let code = rx_payload[2];
                        debug!(
                            "ANT+ ch={} cmd 0x{:02X} -> resp 0x{:02X}",
                            rx_payload[0], msg_id, code
                        );
                        return Ok(AckResult::Code(code));
                    }
                }
            }
            Ok(_) => {}
            Err(err) => return Err(err),
        }
    }
    debug!("ANT+ cmd 0x{:02X} sem ACK explícito em 600ms", msg_id);
    Ok(AckResult::Timeout)
}

/// Envia um comando de configuração e repete uma vez se não houver confirmação.
/// Devolve o resultado final e se ele foi aceito (ver [`ack_accepted`]).
fn send_ant_cmd_confirmed(
    transport: &AntUsbTransport,
    parser: &mut AntFrameParser,
    name: &str,
    msg_id: u8,
    payload: &[u8],
) -> anyhow::Result<(AckResult, bool)> {
    let first = send_ant_cmd(transport, parser, msg_id, payload)?;
    let retry = if first == AckResult::Timeout {
        warn!("ANT+ {name}: sem confirmação, repetindo o comando...");
        Some(send_ant_cmd(transport, parser, msg_id, payload)?)
    } else {
        None
    };
    let last = retry.unwrap_or(first);
    Ok((last, ack_accepted(msg_id, first, retry)))
}

/// Comando sem o qual a sessão não funciona: falha encerra a sessão (o laço externo
/// reabre o dongle com reset).
fn require_ant_cmd(
    transport: &AntUsbTransport,
    parser: &mut AntFrameParser,
    name: &str,
    msg_id: u8,
    payload: &[u8],
) -> anyhow::Result<AckResult> {
    let (result, ok) = send_ant_cmd_confirmed(transport, parser, name, msg_id, payload)?;
    if ok {
        Ok(result)
    } else {
        Err(anyhow::anyhow!(
            "ANT+ {name} falhou (resposta {result}), reiniciando a sessão..."
        ))
    }
}

/// Comando útil mas dispensável: falha só gera aviso no log.
fn optional_ant_cmd(
    transport: &AntUsbTransport,
    parser: &mut AntFrameParser,
    name: &str,
    msg_id: u8,
    payload: &[u8],
) -> anyhow::Result<AckResult> {
    let (result, ok) = send_ant_cmd_confirmed(transport, parser, name, msg_id, payload)?;
    if !ok {
        warn!("ANT+ {name} sem sucesso (resposta {result}); seguindo sem ele");
    }
    Ok(result)
}

/// Configura o canal 1 (HRM). Devolve `Ok(false)` se algum comando essencial falhou:
/// nesse caso a sessão segue sem cinta. Só erro de USB vira `Err`.
fn configure_hrm_channel(
    transport: &AntUsbTransport,
    parser: &mut AntFrameParser,
    preferred_hrm_device_id: u16,
) -> anyhow::Result<bool> {
    let [hdev_lo, hdev_hi] = preferred_hrm_device_id.to_le_bytes();
    let [hper_lo, hper_hi] = HRM_CHANNEL_PERIOD.to_le_bytes();
    let steps: [(&str, u8, Vec<u8>); 4] = [
        ("assign canal HRM", MSG_ASSIGN_CHANNEL, vec![CH_HRM, 0x00, 0x00]),
        (
            "channel ID HRM",
            MSG_SET_CHANNEL_ID,
            vec![CH_HRM, hdev_lo, hdev_hi, HRM_DEVICE_TYPE, 0x00],
        ),
        ("período HRM", MSG_SET_CHANNEL_PERIOD, vec![CH_HRM, hper_lo, hper_hi]),
        ("frequência HRM", MSG_SET_RF_FREQ, vec![CH_HRM, HRM_RF_FREQ]),
    ];
    for (name, msg_id, payload) in steps {
        let (rc, ok) = send_ant_cmd_confirmed(transport, parser, name, msg_id, &payload)?;
        if !ok {
            warn!("ANT+ {name} falhou (resposta {rc}); monitor cardíaco desativado nesta sessão");
            return Ok(false);
        }
    }
    optional_ant_cmd(transport, parser, "search timeout HRM", MSG_SET_SEARCH_TIMEOUT, &[CH_HRM, 2])?; // 5s HP
    optional_ant_cmd(
        transport,
        parser,
        "LP search timeout HRM",
        MSG_SET_LP_SEARCH_TIMEOUT,
        &[CH_HRM, 0xFF], // infinito em background LP
    )?;
    Ok(true)
}

#[allow(clippy::too_many_arguments)]
fn run_ant_session(
    transport: &AntUsbTransport,
    event_tx: &mpsc::UnboundedSender<AntEvent>,
    cmd_rx: &watch::Receiver<TrainerResistanceCommand>,
    simulator_flag: &Arc<AtomicBool>,
    rescan_flag: &Arc<AtomicBool>,
    hrm_enabled_flag: &Arc<AtomicBool>,
    release_usb_flag: &Arc<AtomicBool>,
    preferred_device_id: u16,
    preferred_hrm_device_id: u16,
) -> anyhow::Result<()> {
    // 0. Limpa stall e drena pacotes antigos do FIFO IN antes de enviar Reset
    // (no ANT USB Stick 2, o buffer IN cheio bloqueia o bulk OUT!)
    transport.clear_and_drain();

    let mut parser = AntFrameParser::new();

    // 1. Reset do rádio ANT+ (se travar por estado anterior do stick, faz USB reset e reabre)
    if let Err(first_err) = send_ant(transport, MSG_SYSTEM_RESET, &[0x00]) {
        warn!(
            "Reset ANT+ falhou ({}), executando USB reset do dongle para recuperar...",
            first_err
        );
        transport.reset_usb();
        std::thread::sleep(Duration::from_millis(1500));
        return Err(anyhow::anyhow!(
            "Dongle ANT+ reiniciado após timeout — reconectando automaticamente..."
        ));
    }

    // Aguarda mensagem MSG_STARTUP (0x6F) até 800ms
    let startup_deadline = Instant::now() + Duration::from_millis(800);
    let mut read_buf = [0u8; 64];
    while Instant::now() < startup_deadline {
        if let Ok(n) = transport.read(&mut read_buf, Duration::from_millis(50))
            && n > 0 {
                let frames = parser.feed(&read_buf[..n]);
                if frames.iter().any(|(id, _)| *id == MSG_STARTUP) {
                    debug!("ANT+ MSG_STARTUP (0x6F) recebido!");
                    break;
                }
            }
    }

    // 2. Configura Network Key ANT+ padrão (rede 0)
    let mut net_payload = [0u8; 9];
    net_payload[0] = 0x00;
    net_payload[1..9].copy_from_slice(&ANTPLUS_NETWORK_KEY);
    let rc_net = require_ant_cmd(transport, &mut parser, "network key", MSG_SET_NETWORK_KEY, &net_payload)?;

    // 3. Mensagens estendidas trazem o Device ID real do rolo; sem elas o rolo ainda funciona.
    let rc_ext = optional_ant_cmd(transport, &mut parser, "ext RX", MSG_ENABLE_EXT_RX, &[0x00, 0x01])?;

    // 4. Configura Canal 0 como Slave RX para Smart Trainer FE-C (Device Type 17)
    let rc_assign = require_ant_cmd(
        transport,
        &mut parser,
        "assign canal FE-C",
        MSG_ASSIGN_CHANNEL,
        &[0x00, 0x00, 0x00],
    )?;

    let [dev_lo, dev_hi] = preferred_device_id.to_le_bytes();
    let rc_id = require_ant_cmd(
        transport,
        &mut parser,
        "channel ID FE-C",
        MSG_SET_CHANNEL_ID,
        &[0x00, dev_lo, dev_hi, FEC_DEVICE_TYPE, 0x00],
    )?;

    let [per_lo, per_hi] = FEC_CHANNEL_PERIOD.to_le_bytes();
    let rc_per = require_ant_cmd(
        transport,
        &mut parser,
        "período FE-C",
        MSG_SET_CHANNEL_PERIOD,
        &[0x00, per_lo, per_hi],
    )?;

    let rc_rf = require_ant_cmd(transport, &mut parser, "frequência FE-C", MSG_SET_RF_FREQ, &[0x00, FEC_RF_FREQ])?;

    // Busca direto em alta prioridade (ver `fec_lp_search`); ao fim do ciclo o canal fecha e é reaberto.
    optional_ant_cmd(transport, &mut parser, "search timeout FE-C", MSG_SET_SEARCH_TIMEOUT, &[CH_FEC, FEC_HP_SEARCH])?;
    optional_ant_cmd(
        transport,
        &mut parser,
        "LP search timeout FE-C",
        MSG_SET_LP_SEARCH_TIMEOUT,
        &[CH_FEC, fec_lp_search(false)],
    )?;

    let rc_open = require_ant_cmd(transport, &mut parser, "abrir canal FE-C", MSG_OPEN_CHANNEL, &[CH_FEC])?;
    info!(
        "Canal 0 ANT+ FE-C aberto (acks: net={} ext={} assign={} id={} per={} rf={} open={}) — procurando Smart Trainer ANT+ FE-C...",
        rc_net, rc_ext, rc_assign, rc_id, rc_per, rc_rf, rc_open
    );

    // 5. Configura Canal 1 como Slave RX para Monitor Cardíaco ANT+ HRM (Device Type 120)
    // Usa High-Priority curto (5s) + Low-Priority infinito (0xFF) para nunca interferir no Canal 0 do rolo!
    // Falha no HRM não encerra a sessão: o rolo continua funcionando sem a cinta.
    let mut hrm_configured = configure_hrm_channel(transport, &mut parser, preferred_hrm_device_id)?;

    let mut hrm_channel_open = false;
    if hrm_configured && hrm_enabled_flag.load(Ordering::Relaxed) {
        let (rc_h_open, ok) =
            send_ant_cmd_confirmed(transport, &mut parser, "abrir canal HRM", MSG_OPEN_CHANNEL, &[CH_HRM])?;
        hrm_channel_open = ok;
        if ok {
            info!("Canal 1 ANT+ HRM aberto (open={rc_h_open}) — procurando sensor cardíaco ANT+...");
        } else {
            // Desativa HRM nesta sessão para o loop principal não reabrir o canal sem confirmação logo em seguida.
            hrm_configured = false;
            warn!("Canal 1 ANT+ HRM não abriu (resposta {rc_h_open}); seguindo só com o rolo");
        }
    }

    let mut trainer_connected = false;
    let mut trainer_device_id: u16 = preferred_device_id;
    let mut last_rx_time = Instant::now();
    // O canal 0 voltou para busca depois de já ter recebido o rolo.
    let mut fec_resyncing = false;
    // O canal 0 está com a folga de baixa prioridade (ciclo de busca anterior falhou).
    let mut fec_lp_relaxed = false;

    let mut hrm_connected = false;
    let mut hrm_device_id: u16 = preferred_hrm_device_id;
    let mut last_hrm_rx_time = Instant::now();
    let mut last_hrm_bpm: u8 = 0;
    let mut hrm_tracker = HrmTracker::new(Instant::now());
    let mut last_hrm_emit = Instant::now() - Duration::from_secs(5);

    // Estado da fila TX de 1 pacote em voo (Canal 0 FE-C, respeita o slot de 4 Hz / 250 ms do ANT+)
    let mut tx_sched = FecTxScheduler::new(Instant::now());
    let mut tx_slot = FecTxSlot::default();

    let mut page19 = Page19Tracker::new(Instant::now());
    let mut latest_speed_kmh: f64 = 0.0;
    let mut latest_speed_updated_at: Option<Instant> = None;
    let mut stick_watchdog = StickWatchdog::new(Instant::now());
    // Comando urgente (marcha, inclinação...) ainda não confirmado pelo rolo: (rev, desde).
    let mut last_urgent_rev = cmd_rx.borrow().urgent_rev;
    let mut urgent_since: Option<(u64, Instant)> = None;

    while !simulator_flag.load(Ordering::Relaxed) && !release_usb_flag.load(Ordering::Relaxed) {
        if rescan_flag.swap(false, Ordering::Relaxed) {
            info!("Reiniciando busca ANT+ (FE-C + HRM)...");
            return Ok(());
        }

        // Liga/desliga dinamicamente o Canal 1 (HRM) sem interromper o Canal 0 (rolo).
        // Se a configuração do canal 1 falhou nesta sessão, não abre um canal sem configurar.
        let want_hrm = hrm_enabled_flag.load(Ordering::Relaxed);
        if want_hrm && !hrm_channel_open && hrm_configured {
            if let Err(err) = send_ant(transport, MSG_OPEN_CHANNEL, &[CH_HRM]) {
                debug!("Aviso ao abrir canal ANT+ HRM: {}", err);
            } else {
                hrm_channel_open = true;
                info!("Canal 1 ANT+ HRM ativado — procurando sensor cardíaco...");
            }
        } else if !want_hrm && hrm_channel_open {
            let _ = send_ant(transport, MSG_CLOSE_CHANNEL, &[CH_HRM]);
            hrm_channel_open = false;
            if hrm_connected {
                hrm_connected = false;
                hrm_device_id = preferred_hrm_device_id;
                last_hrm_bpm = 0;
                hrm_tracker.reset(Instant::now());
                let _ = event_tx.send(AntEvent::HrmDisconnected);
            }
            info!("Canal 1 ANT+ HRM desativado");
        }

        let urgent_rev = cmd_rx.borrow().urgent_rev;
        if urgent_rev != last_urgent_rev {
            last_urgent_rev = urgent_rev;
            // Mantém o instante do primeiro pedido ainda pendente (trocas em sequência).
            let since = urgent_since.map_or_else(Instant::now, |(_, t)| t);
            urgent_since = Some((urgent_rev, since));
        }

        // Leitura não-bloqueante (timeout curto de 35ms para resposta rápida nas trocas de marcha)
        match transport.read(&mut read_buf, Duration::from_millis(35)) {
            Ok(n) if n > 0 => {
                let frames = parser.feed(&read_buf[..n]);
                if !frames.is_empty() {
                    stick_watchdog.on_frame(Instant::now());
                }
                for (msg_id, payload) in frames {
                    // Trata eventos e respostas de canal ANT+ (separados por número do canal!)
                    if msg_id == MSG_CHANNEL_EVENT && payload.len() >= 3 {
                        let ch = payload[0];
                        let ref_msg = payload[1];
                        let code = payload[2];

                        if ref_msg == 0x01 {
                            if ch == CH_FEC {
                                if matches!(code, EVENT_RX_SEARCH_TIMEOUT | EVENT_CHANNEL_CLOSED | EVENT_RX_FAIL_GO_TO_SEARCH) {
                                    tx_slot = FecTxSlot::default();
                                    tx_sched.clear_in_flight();
                                }
                                match code {
                                    EVENT_RX_SEARCH_TIMEOUT => {
                                        info!("Busca ANT+ FE-C atingiu timeout — reabrindo canal...");
                                    }
                                    EVENT_CHANNEL_CLOSED => {
                                        info!("Canal 0 ANT+ FE-C fechou — reabrindo automaticamente...");
                                        fec_lp_relaxed = true;
                                        let _ = send_ant(
                                            transport,
                                            MSG_SET_LP_SEARCH_TIMEOUT,
                                            &[CH_FEC, fec_lp_search(true)],
                                        );
                                        let _ = send_ant(transport, MSG_OPEN_CHANNEL, &[CH_FEC]);
                                    }
                                    EVENT_RX_FAIL_GO_TO_SEARCH => {
                                        fec_resyncing = true;
                                        crate::signal::record(|s| s.searches = s.searches.saturating_add(1));
                                        debug!("ANT+ FE-C perdeu sincronia com o rolo — voltando para busca...");
                                    }
                                    EVENT_RX_FAIL => {
                                        crate::signal::record(|s| s.fec.add(Instant::now(), 0, 1));
                                    }
                                    EVENT_TRANSFER_TX_COMPLETED => {
                                        let now = Instant::now();
                                        if let Some((kind, sent)) = tx_sched.tx_in_flight {
                                            let shift = match (kind, urgent_since) {
                                                (PendingTx::Resistance(c), Some((rev, since)))
                                                    if c.urgent_rev >= rev =>
                                                {
                                                    urgent_since = None;
                                                    Some(now.duration_since(since))
                                                }
                                                _ => None,
                                            };
                                            if !matches!(kind, PendingTx::Stale) {
                                                crate::signal::record(|s| {
                                                    s.tx_acked(now, now.duration_since(sent));
                                                    if let Some(latency) = shift {
                                                        s.shift_acked(latency);
                                                    }
                                                });
                                            }
                                        }
                                        tx_sched.on_tx_completed(now);
                                    }
                                    EVENT_TRANSFER_TX_FAILED | EVENT_CHANNEL_COLLISION => {
                                        crate::signal::record(|s| s.tx.add(Instant::now(), 0, 1));
                                        debug!(
                                            "ANT+ TX falhou/colidiu (0x{:02X}) — reagendando no próximo slot",
                                            code
                                        );
                                        tx_sched.on_tx_failed(Instant::now());
                                    }
                                    _ => {
                                        debug!("ANT+ ch0 event: 0x{:02X}", code);
                                    }
                                }
                            } else if ch == CH_HRM {
                                match code {
                                    EVENT_CHANNEL_CLOSED => {
                                        if hrm_channel_open {
                                            debug!("Canal 1 ANT+ HRM fechou — reabrindo busca...");
                                            let _ = send_ant(transport, MSG_OPEN_CHANNEL, &[CH_HRM]);
                                        }
                                    }
                                    EVENT_RX_SEARCH_TIMEOUT | EVENT_RX_FAIL_GO_TO_SEARCH => {
                                        debug!("ANT+ HRM em busca (event 0x{:02X})", code);
                                    }
                                    EVENT_RX_FAIL if hrm_connected => {
                                        crate::signal::record(|s| s.hrm.add(Instant::now(), 0, 1));
                                    }
                                    _ => {
                                        debug!("ANT+ ch1 event: 0x{:02X}", code);
                                    }
                                }
                            }
                            continue;
                        } else if ch == CH_FEC && ref_msg == MSG_ACKNOWLEDGED_DATA {
                            if code != RESPONSE_NO_ERROR {
                                debug!(
                                    "ANT+ resposta TX 0x{:02X} — ajustando fila sem falso ACK",
                                    code
                                );
                                tx_sched.on_tx_response(code, Instant::now());
                            }
                            continue;
                        }
                    }

                    if (msg_id == MSG_BROADCAST_DATA || msg_id == MSG_ACKNOWLEDGED_DATA)
                        && payload.len() >= 9
                    {
                        let ch = payload[0];
                        let data = &payload[1..9];

                        if ch == CH_FEC {
                            let gap = last_rx_time.elapsed();
                            last_rx_time = Instant::now();
                            if fec_resyncing {
                                fec_resyncing = false;
                                let _ = event_tx.send(AntEvent::TrainerResynced { gap });
                            }
                            if fec_lp_relaxed {
                                // Rolo de volta: a próxima falha busca direto em alta prioridade.
                                fec_lp_relaxed = false;
                                let _ = send_ant(
                                    transport,
                                    MSG_SET_LP_SEARCH_TIMEOUT,
                                    &[CH_FEC, fec_lp_search(false)],
                                );
                            }
                            tx_slot = FecTxSlot(Some(last_rx_time));
                            crate::signal::record(|s| {
                                s.fec.add(last_rx_time, 1, 0);
                                s.last_packet = Some(last_rx_time);
                            });

                            // Extrai Device ID da extensão se presente (flag bit 7 = 0x80)
                            if let Some(id) = extended_device_id(&payload)
                                && id != trainer_device_id {
                                    trainer_device_id = id;
                                    latest_speed_kmh = 0.0;
                                    latest_speed_updated_at = None;
                                    if trainer_connected {
                                        let _ = event_tx.send(AntEvent::TrainerConnected {
                                            device_id: trainer_device_id,
                                        });
                                    }
                                }

                            if !trainer_connected {
                                trainer_connected = true;
                                // Força envio imediato de peso, resistência e vento ao conectar
                                tx_sched.reset_on_connect(Instant::now());
                                info!("Smart Trainer ANT+ FE-C detectado! ID={}", trainer_device_id);
                                let _ = event_tx.send(AntEvent::TrainerConnected {
                                    device_id: trainer_device_id,
                                });
                            }

                            // `data` sempre tem 8 bytes (payload.len() >= 9 acima).
                            let Ok(page) = <&[u8; 8]>::try_from(data) else {
                                continue;
                            };
                            match page[0] {
                                // Page 0x10 (16): General FE Data
                                0x10 => {
                                    if let Some(kmh) = decode_fec_page10_speed_kmh(page) {
                                        latest_speed_kmh = kmh;
                                        latest_speed_updated_at = Some(last_rx_time);
                                    } else {
                                        latest_speed_kmh = 0.0;
                                        latest_speed_updated_at = None;
                                    }
                                }
                                // Page 0x19 (25): Specific Trainer / Stationary Bike Data
                                0x19 => {
                                    let now = Instant::now();
                                    let decoded = decode_fec_page19(page);
                                    let (power_watts, cadence_rpm) = page19.update(decoded, now);
                                    let raw_power_watts = page19.raw_power_watts();
                                    let page19_progressed = page19.last_progressed();
                                    let filters = page19.last_filters();
                                    if filters != Page19Filters::default() {
                                        crate::signal::record(|s| {
                                            s.zero_filtered += u32::from(filters.zero_filtered);
                                            s.accum_recovered += u32::from(filters.accum_recovered);
                                            s.frozen += u32::from(filters.frozen);
                                        });
                                    }
                                    let _ = event_tx.send(AntEvent::Telemetry {
                                        power_watts,
                                        raw_power_watts,
                                        cadence_rpm,
                                        speed_kmh: latest_speed_kmh,
                                        speed_updated_at: latest_speed_updated_at,
                                        page19_progressed,
                                    });
                                }
                                _ => {}
                            }
                        } else if ch == CH_HRM && hrm_channel_open {
                            let now = Instant::now();
                            last_hrm_rx_time = now;
                            crate::signal::record(|s| s.hrm.add(now, 1, 0));

                            if let Some(id) = extended_device_id(&payload)
                                && id != hrm_device_id {
                                    hrm_device_id = id;
                                    if hrm_connected {
                                        let _ = event_tx.send(AntEvent::HrmConnected {
                                            device_id: hrm_device_id,
                                        });
                                    }
                                }

                            if !hrm_connected {
                                hrm_connected = true;
                                info!("Sensor Cardíaco ANT+ HRM detectado! ID={}", hrm_device_id);
                                let _ = event_tx.send(AntEvent::HrmConnected {
                                    device_id: hrm_device_id,
                                });
                            }

                            if let Some(hrm_page) = decode_ant_hrm_page_full(data) {
                                let bpm = hrm_tracker.update(hrm_page, now);
                                if bpm != last_hrm_bpm
                                    || now.duration_since(last_hrm_emit) >= Duration::from_secs(1)
                                {
                                    last_hrm_bpm = bpm;
                                    last_hrm_emit = now;
                                    let _ = event_tx.send(AntEvent::HeartRate { bpm });
                                }
                            }
                        }
                    }
                }
            }
            Ok(_) => {}
            Err(err) => {
                return Err(anyhow::anyhow!("Erro USB ANT+: {}", err));
            }
        }

        // Dongle travado sem erro de USB: sonda e, sem resposta, reabre a sessão.
        match stick_watchdog.poll(Instant::now()) {
            StickCheck::Idle => {}
            StickCheck::SendProbe => {
                debug!("ANT+ sem frames do dongle há algum tempo — sondando status do canal...");
                if let Err(err) = send_ant(transport, MSG_REQUEST, &[CH_FEC, MSG_CHANNEL_STATUS]) {
                    return Err(anyhow::anyhow!("Erro USB ANT+ ao sondar o dongle: {}", err));
                }
            }
            StickCheck::Unresponsive => {
                return Err(anyhow::anyhow!(
                    "Dongle ANT+ parou de responder — reabrindo a conexão USB..."
                ));
            }
        }

        // Detecta desconexão se passar > 6s sem pacotes do rolo
        if trainer_connected && last_rx_time.elapsed() > Duration::from_secs(6) {
            trainer_connected = false;
            latest_speed_kmh = 0.0;
            latest_speed_updated_at = None;
            tx_sched.clear_in_flight();
            page19.forget_event_count();
            warn!("Sinal do rolo ANT+ perdido (timeout 6s)");
            let _ = event_tx.send(AntEvent::TrainerDisconnected);
        }

        // Detecta desconexão do sensor cardíaco ANT+ se passar > 6s sem pacotes
        if hrm_connected && last_hrm_rx_time.elapsed() > Duration::from_secs(6) {
            hrm_connected = false;
            hrm_device_id = preferred_hrm_device_id;
            last_hrm_bpm = 0;
            hrm_tracker.reset(Instant::now());
            warn!("Sinal do sensor cardíaco ANT+ perdido (timeout 6s)");
            let _ = event_tx.send(AntEvent::HrmDisconnected);
        }

        // Escalonador TX ANT+ (1 pacote ACKNOWLEDGED_DATA por vez — sem colisões no canal 4 Hz)
        let now = Instant::now();
        if trainer_connected && tx_slot.available(now) {
            let cmd = *cmd_rx.borrow();
            if let Some((kind, page)) = tx_sched.select_next(cmd, now) {
                tx_slot = FecTxSlot::default();
                let mut tx_payload = [0u8; 9];
                tx_payload[0] = 0x00; // Canal 0
                tx_payload[1..9].copy_from_slice(&page);
                if let Err(err) = send_ant(transport, MSG_ACKNOWLEDGED_DATA, &tx_payload) {
                    debug!("Aviso ao enviar comando FE-C: {}", err);
                    tx_sched.on_send_error(now);
                } else {
                    tx_sched.on_send_started(kind, now);
                }
            }
        }
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fec_tx_requires_fresh_reception_even_before_disconnect_timeout() {
        let now = Instant::now();
        assert!(!FecTxSlot::default().available(now));
        let slot = FecTxSlot(Some(now));
        assert!(slot.available(now + Duration::from_millis(249)));
        assert!(!slot.available(now + Duration::from_millis(250)));
        assert!(!slot.available(now + Duration::from_secs(5)));
        let recovered = now + Duration::from_secs(5);
        assert!(FecTxSlot(Some(recovered)).available(recovered));
    }

    #[test]
    fn trainer_search_always_reaches_high_priority() {
        // 0xFF em baixa prioridade impede a busca em alta e prende o rolo atrás da cinta.
        assert_eq!(fec_lp_search(false), 0);
        assert!((1..=4).contains(&fec_lp_search(true)));
        // Alta prioridade finita: com o rolo desligado, a cinta volta a ter vez.
        assert!((1..0xFF).contains(&FEC_HP_SEARCH));
    }

    #[test]
    fn ant_frame_checksum_and_parser_roundtrip() {
        let frame = encode_ant_frame(MSG_OPEN_CHANNEL, &[0x00]);
        assert_eq!(frame, vec![0xA4, 0x01, 0x4B, 0x00, 0xEE]);

        let mut parser = AntFrameParser::new();
        let parsed = parser.feed(&frame);
        assert_eq!(parsed.len(), 1);
        assert_eq!(parsed[0], (MSG_OPEN_CHANNEL, vec![0x00]));
    }

    #[test]
    fn fec_track_resistance_zero_and_positive_grade() {
        let p0 = build_fec_track_resistance_page(0.0, 0.004);
        assert_eq!(p0[0], 0x33);
        assert_eq!(u16::from_le_bytes([p0[5], p0[6]]), 20000);
        assert_eq!(p0[7], 80);

        let p5 = build_fec_track_resistance_page(5.5, 0.004);
        assert_eq!(u16::from_le_bytes([p5[5], p5[6]]), 20550);
    }

    #[test]
    fn fec_basic_resistance_half_percent_steps() {
        let p = build_fec_basic_resistance_page(42.5);
        assert_eq!(p[0], 0x30);
        assert_eq!(p[7], 85);
    }

    #[test]
    fn fec_wind_and_user_config_pages_encode_values_accurately() {
        let wind = build_fec_wind_resistance_page(0.42, 5.0);
        assert_eq!(wind[0], 0x32);
        assert_eq!(wind[5], 42); // 0.42 kg/m
        assert_eq!(wind[6], 145); // 5.0 m/s = 18 km/h -> 18 + 127 = 145
        assert_eq!(wind[7], 100);

        let user = build_fec_user_config_page(82.5, 9.5);
        assert_eq!(user[0], 0x37);
        assert_eq!(u16::from_le_bytes([user[1], user[2]]), 8250);
        let bike_raw = (((user[5] as u16) << 4) | ((user[4] >> 4) as u16)) as f64 * 0.05;
        assert!((bike_raw - 9.5).abs() < 1e-6);
    }

    #[test]
    fn ant_hrm_page_decodes_bpm_and_ignores_invalid_values() {
        // Página 4 (com toggle bit 0x80): beat_count=42, bpm=156
        assert_eq!(
            decode_ant_hrm_page(&[0x84, 0xFF, 0x10, 0x20, 0x30, 0x40, 42, 156]),
            Some((156, 42))
        );
        // 0 e 255 são inválidos -> retorna 0 bpm
        assert_eq!(
            decode_ant_hrm_page(&[0x00, 0xFF, 0xFF, 0xFF, 0x00, 0x00, 10, 0xFF]),
            Some((0, 10))
        );
        assert_eq!(decode_ant_hrm_page(&[0x00, 0x01]), None);
    }

    #[test]
    fn tx_scheduler_does_not_false_ack_on_transfer_in_progress() {
        let t0 = Instant::now();
        let mut sched = FecTxScheduler::new(t0);
        let mut cmd = TrainerResistanceCommand::default();

        // 1. Primeiro envia UserConfig e confirma
        let (kind, page) = sched.select_next(cmd, t0).expect("initial user config");
        assert_eq!(page[0], 0x37);
        sched.on_send_started(kind, t0);
        let t1 = t0 + Duration::from_millis(100);
        sched.on_tx_completed(t1);

        // 2. Envia resistência inicial (0%) e recebe 0x1F (TRANSFER_IN_PROGRESS)
        let t2 = t1 + Duration::from_millis(100);
        cmd.grade_pct = 6.0;
        let (kind2, page2) = sched.select_next(cmd, t2).expect("resistance tx");
        assert_eq!(page2[0], 0x33);
        sched.on_send_started(kind2, t2);
        sched.on_tx_response(RESPONSE_TRANSFER_IN_PROGRESS, t2 + Duration::from_millis(5));

        // 3. ACK do pacote anterior chega logo depois — NÃO pode marcar +6% como confirmado!
        let t3 = t2 + Duration::from_millis(40);
        sched.on_tx_completed(t3);
        assert!(sched.last_res_acked.is_none());

        // 4. Após o cooldown de 60ms, o escalonador reenvia imediatamente o +6%
        let t4 = t3 + Duration::from_millis(70);
        let (_, retry_page) = sched.select_next(cmd, t4).expect("must retry +6% grade");
        assert_eq!(retry_page[0], 0x33);
        assert_eq!(u16::from_le_bytes([retry_page[5], retry_page[6]]), 20600);
    }

    #[test]
    fn tx_scheduler_prevents_wind_starvation_and_avoids_basic_resistance_spam() {
        let t0 = Instant::now();
        let mut sched = FecTxScheduler::new(t0);
        let mut cmd = TrainerResistanceCommand::default();

        // Consome UserConfig, Resistance inicial e Wind inicial
        let mut t = t0;
        for _ in 0..3 {
            let (kind, _) = sched.select_next(cmd, t).expect("init packet");
            sched.on_send_started(kind, t);
            t += Duration::from_millis(80);
            sched.on_tx_completed(t);
            t += Duration::from_millis(80);
        }

        // Muda vento E inclinação continuamente — após 2 pacotes de resistência, Vento (0x32) fura a fila
        cmd.wind_mps = 4.0;
        cmd.grade_pct = 1.0;
        let (k1, p1) = sched.select_next(cmd, t).unwrap();
        assert_eq!(p1[0], 0x33);
        sched.on_send_started(k1, t);
        t += Duration::from_millis(80);
        sched.on_tx_completed(t);
        t += Duration::from_millis(80);

        cmd.grade_pct = 2.0;
        let (k2, p2) = sched.select_next(cmd, t).unwrap();
        assert_eq!(p2[0], 0x33);
        sched.on_send_started(k2, t);
        t += Duration::from_millis(80);
        sched.on_tx_completed(t);
        t += Duration::from_millis(80);

        cmd.grade_pct = 3.0;
        let (k3, p3) = sched.select_next(cmd, t).unwrap();
        assert_eq!(p3[0], 0x32, "Wind não deve sofrer starvation durante oscilações de inclinação");
        sched.on_send_started(k3, t);
        t += Duration::from_millis(80);
        sched.on_tx_completed(t);
        t += Duration::from_millis(80);

        // Em modo BasicResistance, variação apenas de grade_pct não dispara spam de Page 0x30
        cmd.mode = ControlMode::BasicResistance;
        cmd.basic_resistance_pct = 40.0;
        let (kb, pb) = sched.select_next(cmd, t).unwrap();
        assert_eq!(pb[0], 0x30);
        sched.on_send_started(kb, t);
        t += Duration::from_millis(80);
        sched.on_tx_completed(t);
        t += Duration::from_millis(80);

        cmd.grade_pct = 8.0; // grade muda, mas basic_resistance_pct continua 40.0
        assert!(sched.select_next(cmd, t).is_none());
    }
}

/// Casos de limite do ANT+ FE-C (fase 1 do plano de melhorias).
#[cfg(test)]
mod edge_case_tests {
    use super::*;
    use proptest::prelude::*;

    fn page19(event_count: u8, cadence: u8, power: u16) -> [u8; 8] {
        [0x19, event_count, cadence, 0x00, 0x00, (power & 0xFF) as u8, ((power >> 8) & 0x0F) as u8 | 0x30, 0x00]
    }

    // --- Parser de frames ---------------------------------------------------

    #[test]
    fn parser_resyncs_after_garbage_and_bad_checksum() {
        let good = encode_ant_frame(0x4E, &[0x00, 1, 2, 3, 4, 5, 6, 7, 8]);
        let mut bad = good.clone();
        *bad.last_mut().unwrap() ^= 0xFF;

        let mut stream = vec![0x00, 0x13, 0x37];
        stream.extend(&bad);
        stream.extend(&good);

        let mut parser = AntFrameParser::new();
        let frames = parser.feed(&stream);
        assert_eq!(frames, vec![(0x4E, good[3..good.len() - 1].to_vec())]);
    }

    #[test]
    fn parser_reassembles_frame_split_across_reads() {
        let frame = encode_ant_frame(0x40, &[0x00, 0x01, 0x07]);
        let mut parser = AntFrameParser::new();
        for &b in &frame[..frame.len() - 1] {
            assert!(parser.feed(&[b]).is_empty());
        }
        assert_eq!(parser.feed(&frame[frame.len() - 1..]), vec![(0x40, vec![0x00, 0x01, 0x07])]);
    }

    #[test]
    fn parser_returns_two_frames_from_one_read() {
        let mut both = encode_ant_frame(0x4E, &[0x00; 9]);
        both.extend(encode_ant_frame(0x40, &[0x01, 0x01, 0x05]));
        let frames = AntFrameParser::new().feed(&both);
        assert_eq!(frames.len(), 2);
        assert_eq!(frames[1].0, 0x40);
    }

    #[test]
    fn parser_accepts_zero_length_payload() {
        let frame = encode_ant_frame(0x4A, &[]);
        assert_eq!(AntFrameParser::new().feed(&frame), vec![(0x4A, vec![])]);
    }

    #[test]
    fn fake_sync_with_large_length_does_not_delay_valid_frames() {
        // 0xA4 perdido no meio de lixo, com byte de tamanho 0xF0.
        let mut stream = vec![ANT_SYNC, 0xF0, 0x4E];
        let good = encode_ant_frame(0x4E, &[0x00, 1, 2, 3, 4, 5, 6, 7, 8]);
        stream.extend(&good);
        let frames = AntFrameParser::new().feed(&stream);
        assert_eq!(frames.len(), 1, "o frame válido deveria sair na mesma leitura");
    }

    proptest! {
        #[test]
        fn parser_never_panics_and_roundtrips_valid_frames(
            garbage in prop::collection::vec(any::<u8>(), 0..40),
            msg_id in any::<u8>(),
            payload in prop::collection::vec(any::<u8>(), 0..14),
        ) {
            let mut parser = AntFrameParser::new();
            let _ = parser.feed(&garbage);
            // Depois do lixo, um frame válido sozinho em um parser novo sempre sai igual.
            let frame = encode_ant_frame(msg_id, &payload);
            prop_assert_eq!(AntFrameParser::new().feed(&frame), vec![(msg_id, payload)]);
        }
    }

    #[test]
    fn parser_accepts_payload_at_size_limit_and_rejects_above() {
        let at_limit = encode_ant_frame(0x4E, &[0x11; MAX_ANT_PAYLOAD]);
        assert_eq!(AntFrameParser::new().feed(&at_limit).len(), 1);

        // Tamanho acima do limite com checksum "certo": mesmo assim não é ANT.
        let above = encode_ant_frame(0x4E, &[0x11; MAX_ANT_PAYLOAD + 1]);
        assert!(AntFrameParser::new().feed(&above).is_empty());
    }

    #[test]
    fn parser_buffer_stays_bounded_with_garbage() {
        let mut parser = AntFrameParser::new();
        for _ in 0..1000 {
            parser.feed(&[ANT_SYNC, 0xFF, 0x00, 0xA4, 0x30]);
        }
        assert!(parser.buf.len() <= MAX_ANT_PAYLOAD + 4, "buf={}", parser.buf.len());
    }

    // --- Confirmações de comandos (ack_accepted) --------------------------------

    #[test]
    fn ack_success_and_failure_codes() {
        use AckResult::*;
        assert!(ack_accepted(MSG_SET_NETWORK_KEY, Code(0x00), None));
        assert!(!ack_accepted(MSG_SET_NETWORK_KEY, Code(0x28), None));
        assert!(!ack_accepted(MSG_SET_RF_FREQ, Timeout, Some(Timeout)));
        assert!(ack_accepted(MSG_SET_RF_FREQ, Timeout, Some(Code(0x00))));
    }

    #[test]
    fn wrong_state_on_first_try_is_a_failure() {
        // Canal deixado aberto por processo morto: a sessão precisa recomeçar com reset.
        use AckResult::*;
        assert!(!ack_accepted(MSG_ASSIGN_CHANNEL, Code(RESPONSE_CHANNEL_IN_WRONG_STATE), None));
        assert!(!ack_accepted(MSG_OPEN_CHANNEL, Code(RESPONSE_CHANNEL_IN_WRONG_STATE), None));
    }

    #[test]
    fn wrong_state_after_timeout_is_accepted_only_for_assign_and_open() {
        // A confirmação da 1ª tentativa se perdeu, mas o comando foi aplicado.
        use AckResult::*;
        let ws = Some(Code(RESPONSE_CHANNEL_IN_WRONG_STATE));
        assert!(ack_accepted(MSG_ASSIGN_CHANNEL, Timeout, ws));
        assert!(ack_accepted(MSG_OPEN_CHANNEL, Timeout, ws));
        assert!(!ack_accepted(MSG_SET_CHANNEL_ID, Timeout, ws));
        assert!(!ack_accepted(MSG_SET_NETWORK_KEY, Timeout, ws));
    }

    #[test]
    fn ack_display_shows_timeout_distinctly() {
        assert_eq!(AckResult::Code(0x00).to_string(), "00");
        assert_eq!(AckResult::Code(0x15).to_string(), "15");
        assert_eq!(AckResult::Timeout.to_string(), "--");
    }

    // --- StickWatchdog ------------------------------------------------------------

    #[test]
    fn watchdog_idle_while_frames_arrive() {
        let t0 = Instant::now();
        let mut w = StickWatchdog::new(t0);
        for s in 1..20 {
            w.on_frame(t0 + Duration::from_secs(s));
            assert_eq!(w.poll(t0 + Duration::from_secs(s)), StickCheck::Idle);
        }
    }

    #[test]
    fn watchdog_probes_after_silence_and_recovers_on_answer() {
        let t0 = Instant::now();
        let mut w = StickWatchdog::new(t0);
        assert_eq!(w.poll(t0 + Duration::from_millis(4_900)), StickCheck::Idle);
        assert_eq!(w.poll(t0 + Duration::from_secs(5)), StickCheck::SendProbe);
        // Enquanto espera a resposta, não manda outra sonda.
        assert_eq!(w.poll(t0 + Duration::from_millis(5_500)), StickCheck::Idle);
        // Resposta chegou: volta ao normal.
        w.on_frame(t0 + Duration::from_millis(5_600));
        assert_eq!(w.poll(t0 + Duration::from_secs(9)), StickCheck::Idle);
        assert_eq!(w.poll(t0 + Duration::from_millis(10_600)), StickCheck::SendProbe);
    }

    #[test]
    fn watchdog_gives_up_after_two_unanswered_probes() {
        let t0 = Instant::now();
        let mut w = StickWatchdog::new(t0);
        assert_eq!(w.poll(t0 + Duration::from_secs(5)), StickCheck::SendProbe);
        assert_eq!(w.poll(t0 + Duration::from_secs(6)), StickCheck::SendProbe);
        assert_eq!(w.poll(t0 + Duration::from_millis(6_500)), StickCheck::Idle);
        assert_eq!(w.poll(t0 + Duration::from_secs(7)), StickCheck::Unresponsive);
    }

    #[test]
    fn watchdog_searching_silence_with_answered_probes_never_gives_up() {
        // Canal procurando o rolo: o dongle fica quieto, mas responde às sondas.
        let t0 = Instant::now();
        let mut w = StickWatchdog::new(t0);
        let mut t = t0;
        for _ in 0..50 {
            t += Duration::from_millis(500);
            match w.poll(t) {
                StickCheck::SendProbe => w.on_frame(t + Duration::from_millis(20)),
                StickCheck::Unresponsive => panic!("desistiu com o dongle respondendo"),
                StickCheck::Idle => {}
            }
        }
    }

    // --- Espera entre tentativas --------------------------------------------------

    #[test]
    fn retry_delay_first_retry_is_fast_then_backs_off_to_cap() {
        let secs: Vec<u64> = (0..7).map(|n| ant_retry_delay(n).as_secs()).collect();
        assert_eq!(secs, vec![2, 2, 4, 8, 10, 10, 10]);
        assert_eq!(ant_retry_delay(u32::MAX).as_secs(), 10);
    }

    // --- Device ID da extensão ------------------------------------------------

    #[test]
    fn extended_device_id_cases() {
        let mut payload = vec![0x00; 9];
        payload.extend_from_slice(&[0x80, 0x39, 0x30, 17, 0x05]);
        assert_eq!(extended_device_id(&payload), Some(12345));

        let mut no_flag = payload.clone();
        no_flag[9] = 0x00;
        assert_eq!(extended_device_id(&no_flag), None, "sem bit 0x80");

        let mut wildcard = payload.clone();
        wildcard[10] = 0;
        wildcard[11] = 0;
        assert_eq!(extended_device_id(&wildcard), None, "ID 0 é curinga");

        assert_eq!(extended_device_id(&payload[..13]), None, "extensão truncada");
        assert_eq!(extended_device_id(&[]), None);
    }

    // --- Páginas 0x10 e 0x19 ----------------------------------------------------

    #[test]
    fn page10_speed_conversion_and_invalid_marker() {
        // 9722 * 0.001 m/s = 9.722 m/s = 35.0 km/h
        let mut data = [0x10, 0x19, 0, 0, 0, 0, 0, 0];
        data[4..6].copy_from_slice(&9722u16.to_le_bytes());
        let kmh = decode_fec_page10_speed_kmh(&data).unwrap();
        assert!((kmh - 34.9992).abs() < 1e-9, "kmh={kmh}");

        data[4..6].copy_from_slice(&0xFFFFu16.to_le_bytes());
        assert_eq!(decode_fec_page10_speed_kmh(&data), None);

        data[4..6].copy_from_slice(&0u16.to_le_bytes());
        assert_eq!(decode_fec_page10_speed_kmh(&data), Some(0.0));
    }

    #[test]
    fn page19_decodes_12_bit_power_ignoring_status_nibble() {
        let p = decode_fec_page19(&page19(7, 92, 0x0ABC));
        assert_eq!(
            p,
            FecPage19 {
                event_count: 7,
                cadence_rpm: Some(92),
                accumulated_power: 0,
                power_watts: Some(0x0ABC),
            }
        );
    }

    #[test]
    fn page19_invalid_markers() {
        let mut data = page19(1, 0xFF, 0);
        data[5] = 0xFF;
        data[6] = 0x3F; // nibble baixo 0xF + bits de status
        let p = decode_fec_page19(&data);
        assert_eq!(p.cadence_rpm, None);
        assert_eq!(p.power_watts, None);
    }

    // --- Page19Tracker ------------------------------------------------------------

    #[test]
    fn tracker_keeps_last_valid_values_when_fields_are_invalid() {
        let t0 = Instant::now();
        let mut t = Page19Tracker::new(t0);
        assert_eq!(t.update(decode_fec_page19(&page19(1, 90, 200)), t0), (200, 90));
        let mut invalid = page19(2, 0xFF, 0);
        invalid[5] = 0xFF;
        invalid[6] = 0x0F;
        assert_eq!(t.update(decode_fec_page19(&invalid), t0), (200, 90));
    }

    #[test]
    fn tracker_zeroes_frozen_buffer_after_5s() {
        let t0 = Instant::now();
        let mut t = Page19Tracker::new(t0);
        let frozen = decode_fec_page19(&page19(9, 85, 210));
        assert_eq!(t.update(frozen, t0), (210, 85));
        assert_eq!(t.update(frozen, t0 + Duration::from_secs(4)), (210, 85));
        assert_eq!(t.update(frozen, t0 + Duration::from_millis(5_100)), (0, 0));
    }

    #[test]
    fn tracker_stays_zero_while_buffer_remains_frozen() {
        let t0 = Instant::now();
        let mut t = Page19Tracker::new(t0);
        let frozen = decode_fec_page19(&page19(9, 85, 210));
        t.update(frozen, t0);
        assert_eq!(t.update(frozen, t0 + Duration::from_millis(5_100)), (0, 0));
        for ms in [5_350, 5_600, 7_000, 12_000] {
            assert_eq!(t.update(frozen, t0 + Duration::from_millis(ms)), (0, 0), "t={ms}ms");
        }
        // Volta a pedalar: o contador de eventos muda e os valores reaparecem.
        assert_eq!(t.update(decode_fec_page19(&page19(10, 80, 150)), t0 + Duration::from_secs(13)), (150, 80));
    }

    #[test]
    fn tracker_invalid_fields_while_frozen_do_not_unfreeze() {
        let t0 = Instant::now();
        let mut t = Page19Tracker::new(t0);
        t.update(decode_fec_page19(&page19(4, 80, 190)), t0);
        assert_eq!(t.update(decode_fec_page19(&page19(4, 80, 190)), t0 + Duration::from_millis(5_100)), (0, 0));
        let mut invalid = page19(4, 0xFF, 0);
        invalid[5] = 0xFF;
        invalid[6] = 0x0F;
        assert_eq!(t.update(decode_fec_page19(&invalid), t0 + Duration::from_secs(6)), (0, 0));
    }

    #[test]
    fn tracker_value_change_with_same_event_count_unfreezes() {
        let t0 = Instant::now();
        let mut t = Page19Tracker::new(t0);
        t.update(decode_fec_page19(&page19(4, 80, 190)), t0);
        t.update(decode_fec_page19(&page19(4, 80, 190)), t0 + Duration::from_millis(5_100));
        assert_eq!(t.update(decode_fec_page19(&page19(4, 82, 195)), t0 + Duration::from_secs(6)), (195, 82));
    }

    #[test]
    fn tracker_event_count_wraparound_counts_as_progress() {
        let t0 = Instant::now();
        let mut t = Page19Tracker::new(t0);
        t.update(decode_fec_page19(&page19(255, 90, 200)), t0);
        let after = t0 + Duration::from_secs(6);
        assert_eq!(t.update(decode_fec_page19(&page19(0, 90, 200)), after), (200, 90));
    }

    #[test]
    fn tracker_forget_event_count_accepts_same_packet_after_reconnect() {
        let t0 = Instant::now();
        let mut t = Page19Tracker::new(t0);
        let pkt = decode_fec_page19(&page19(3, 88, 180));
        t.update(pkt, t0);
        t.forget_event_count();
        // Mesmo pacote 10 s depois: depois de esquecer o contador, conta como novo.
        assert_eq!(t.update(pkt, t0 + Duration::from_secs(10)), (180, 88));
    }

    fn page19_accum(event_count: u8, cadence: u8, accum_power: u16, power: u16) -> [u8; 8] {
        let [a_lo, a_hi] = accum_power.to_le_bytes();
        [
            0x19,
            event_count,
            cadence,
            a_lo,
            a_hi,
            (power & 0xFF) as u8,
            ((power >> 8) & 0x0F) as u8 | 0x30,
            0x00,
        ]
    }

    #[test]
    fn page19_decodes_accumulated_power_little_endian() {
        let p = decode_fec_page19(&page19_accum(12, 85, 0xABCD, 500));
        assert_eq!(p.accumulated_power, 0xABCD);
        assert_eq!(p.power_watts, Some(500));
    }

    #[test]
    fn tracker_uses_accumulated_power_across_dropped_packets_and_wraparound() {
        let t0 = Instant::now();
        let mut t = Page19Tracker::new(t0);
        assert_eq!(t.update(decode_fec_page19(&page19_accum(10, 85, 1000, 500)), t0), (500, 85));

        // 2 pacotes perdidos (Δev = 3, Δaccum = 1000) com instantâneo 0 no ponto morto -> média 333 W
        let t1 = t0 + Duration::from_millis(750);
        assert_eq!(t.update(decode_fec_page19(&page19_accum(13, 80, 2000, 0)), t1), (333, 80));
        assert_eq!(t.raw_power_watts(), 0);

        // Wraparound de u8 (255 -> 1) e u16 (65400 -> 864 => Δaccum = 1000, Δev = 2 => 500 W)
        let mut t_wrap = Page19Tracker::new(t0);
        assert_eq!(t_wrap.update(decode_fec_page19(&page19_accum(255, 85, 65400, 400)), t0), (400, 85));
        assert_eq!(
            t_wrap.update(decode_fec_page19(&page19_accum(1, 85, 864, 0)), t0 + Duration::from_millis(500)),
            (500, 85)
        );
    }

    #[test]
    fn tracker_rejects_implausible_accum_jump_and_large_event_gap() {
        let t0 = Instant::now();
        let mut t = Page19Tracker::new(t0);
        t.update(decode_fec_page19(&page19_accum(1, 85, 1000, 200)), t0);
        // Salto absurdo (> 2500 W/evento): usa instantâneo
        assert_eq!(
            t.update(decode_fec_page19(&page19_accum(2, 85, 5000, 210)), t0 + Duration::from_millis(250)),
            (210, 85)
        );
        // Gap > MAX_ACCUM_EVENT_GAP (20 eventos): usa instantâneo
        assert_eq!(
            t.update(decode_fec_page19(&page19_accum(22, 85, 9000, 180)), t0 + Duration::from_secs(5)),
            (180, 85)
        );
    }

    #[test]
    fn tracker_zeroes_immediately_when_cadence_is_zero_no_sticky_watts() {
        let t0 = Instant::now();
        let mut t = Page19Tracker::new(t0);
        assert_eq!(t.update(decode_fec_page19(&page19(10, 85, 500)), t0), (500, 85));
        // Parada real com cadência 0: vai para 0 W no mesmo instante (0 ms de sticky watts)
        assert_eq!(
            t.update(decode_fec_page19(&page19(11, 0, 0)), t0 + Duration::from_millis(250)),
            (0, 0)
        );
    }

    #[test]
    fn tracker_bridges_one_isolated_zero_glitch_with_cadence_but_never_sticks() {
        let t0 = Instant::now();
        let mut t = Page19Tracker::new(t0);
        assert_eq!(t.update(decode_fec_page19(&page19(10, 85, 500)), t0), (500, 85));
        // 1º pacote 0 W com cadência ativa (82 rpm) -> segura 1 único pacote
        assert_eq!(
            t.update(decode_fec_page19(&page19(11, 82, 0)), t0 + Duration::from_millis(250)),
            (500, 82)
        );
        assert_eq!(t.raw_power_watts(), 0);
        // 2º pacote 0 W seguido (parada real com atraso na cadência) -> zera imediatamente!
        assert_eq!(
            t.update(decode_fec_page19(&page19(12, 70, 0)), t0 + Duration::from_millis(500)),
            (0, 70)
        );
    }

    #[test]
    fn tracker_frozen_buffer_on_zero_glitch_zeroes_after_600ms_not_5s() {
        let t0 = Instant::now();
        let mut t = Page19Tracker::new(t0);
        assert_eq!(t.update(decode_fec_page19(&page19(10, 85, 500)), t0), (500, 85));
        let glitch = decode_fec_page19(&page19(11, 82, 0));
        assert_eq!(t.update(glitch, t0 + Duration::from_millis(250)), (500, 82));
        // Buffer congelado no mesmo pacote de glitch: após 600 ms zera (sem esperar 5 s!)
        assert_eq!(t.update(glitch, t0 + Duration::from_millis(700)), (0, 82));
    }

    #[test]
    fn tracker_zero_glitch_cooldown_prevents_inflating_alternating_500_0_500() {
        let t0 = Instant::now();
        let mut t = Page19Tracker::new(t0);
        assert_eq!(t.update(decode_fec_page19(&page19(10, 85, 500)), t0), (500, 85));
        assert_eq!(
            t.update(decode_fec_page19(&page19(11, 82, 0)), t0 + Duration::from_millis(250)),
            (500, 82)
        );
        assert_eq!(
            t.update(decode_fec_page19(&page19(12, 85, 500)), t0 + Duration::from_millis(500)),
            (500, 85)
        );
        // Novo 0 W dentro do cooldown de 3 s: NÃO filtra, evitando inflar média real
        assert_eq!(
            t.update(decode_fec_page19(&page19(13, 82, 0)), t0 + Duration::from_millis(750)),
            (0, 82)
        );
        // Depois de 3 s, um glitch isolado volta a ser protegido
        assert_eq!(
            t.update(decode_fec_page19(&page19(14, 85, 500)), t0 + Duration::from_millis(3500)),
            (500, 85)
        );
        assert_eq!(
            t.update(decode_fec_page19(&page19(15, 82, 0)), t0 + Duration::from_millis(3750)),
            (500, 82)
        );
    }

    #[test]
    fn hrm_tracker_zeroes_frozen_beat_count_or_beat_time_and_allows_zero_beat_time_sensors() {
        let t0 = Instant::now();
        let mut h = HrmTracker::new(t0);
        assert_eq!(h.update(HrmPage { bpm: 150, beat_count: 1, beat_time_1024: 1000 }, t0), 150);
        assert_eq!(
            h.update(HrmPage { bpm: 151, beat_count: 2, beat_time_1024: 1410 }, t0 + Duration::from_secs(1)),
            151
        );
        // beat_count congelado por > 8 s -> zera
        assert_eq!(
            h.update(HrmPage { bpm: 151, beat_count: 2, beat_time_1024: 1410 }, t0 + Duration::from_secs(10)),
            0
        );
        // beat_count muda mas beat_time não-zero continua congelado -> continua 0
        assert_eq!(
            h.update(HrmPage { bpm: 151, beat_count: 3, beat_time_1024: 1410 }, t0 + Duration::from_secs(11)),
            0
        );
        // Batimento real (ambos avançam) -> recupera
        assert_eq!(
            h.update(HrmPage { bpm: 148, beat_count: 4, beat_time_1024: 2000 }, t0 + Duration::from_secs(12)),
            148
        );

        // Sensor simples que sempre envia beat_time == 0 ainda funciona via beat_count
        let mut simple = HrmTracker::new(t0);
        assert_eq!(simple.update(HrmPage { bpm: 140, beat_count: 1, beat_time_1024: 0 }, t0), 140);
        assert_eq!(
            simple.update(HrmPage { bpm: 142, beat_count: 2, beat_time_1024: 0 }, t0 + Duration::from_secs(10)),
            142
        );
    }

    #[test]
    fn tx_scheduler_throttles_cadence_jitter_but_sends_urgent_shifts_immediately() {
        let t0 = Instant::now();
        let mut sched = FecTxScheduler::new(t0);
        let mut cmd = TrainerResistanceCommand::default();
        let mut t = t0;
        for _ in 0..3 {
            let (kind, _) = sched.select_next(cmd, t).expect("init packet");
            sched.on_send_started(kind, t);
            t += Duration::from_millis(80);
            sched.on_tx_completed(t);
            t += Duration::from_millis(80);
        }

        // Micro-oscilação de cadência (+0.12% sem mudar urgent_rev) não dispara spam em 4 Hz
        cmd.grade_pct = 0.12;
        assert!(sched.select_next(cmd, t).is_none());

        // Oscilação moderada de cadência (+0.25%) espera cooldown de 500 ms
        cmd.grade_pct = 0.25;
        assert!(sched.select_next(cmd, t).is_none());
        let t_cool = t + Duration::from_millis(500);
        let (k_cad, p_cad) = sched.select_next(cmd, t_cool).expect("cadence update after 500ms");
        assert_eq!(p_cad[0], 0x33);
        sched.on_send_started(k_cad, t_cool);
        let t_ack = t_cool + Duration::from_millis(80);
        sched.on_tx_completed(t_ack);

        // Troca de marcha / mudança urgente (+0.12% com urgent_rev++) envia imediatamente após 60 ms
        cmd.grade_pct = 0.37;
        cmd.urgent_rev = 1;
        let t_shift = t_ack + Duration::from_millis(70);
        let (_, p_shift) = sched.select_next(cmd, t_shift).expect("urgent shift sends immediately");
        assert_eq!(p_shift[0], 0x33);
    }

    #[test]
    fn page19_tracker_reports_last_progressed_false_on_repeated_packet() {
        let t0 = Instant::now();
        let mut tracker = Page19Tracker::new(t0);
        let pkt = decode_fec_page19(&page19(10, 90, 220));
        let (p1, c1) = tracker.update(pkt, t0);
        assert_eq!((p1, c1), (220, 90));
        assert!(tracker.last_progressed());

        // Pacote repetido (buffer congelado do rolo) → last_progressed() = false
        let (p2, c2) = tracker.update(pkt, t0 + Duration::from_millis(500));
        assert_eq!((p2, c2), (220, 90));
        assert!(!tracker.last_progressed());

        // Novo event_count → last_progressed() = true
        let pkt2 = decode_fec_page19(&page19(11, 90, 220));
        let _ = tracker.update(pkt2, t0 + Duration::from_millis(1000));
        assert!(tracker.last_progressed());
    }
    #[test]
    fn page19_filters_are_reported_once_without_changing_the_result() {
        let t0 = Instant::now();
        let ms = |n| t0 + Duration::from_millis(n);
        let none = Page19Filters::default();
        let mut t = Page19Tracker::new(t0);
        assert_eq!(t.update(decode_fec_page19(&page19_accum(10, 85, 1000, 500)), t0), (500, 85));
        assert_eq!(t.last_filters(), none);

        // Perda de 2 pacotes: potência recuperada pela energia acumulada.
        assert_eq!(t.update(decode_fec_page19(&page19_accum(13, 80, 2000, 0)), ms(750)), (333, 80));
        assert_eq!(t.last_filters(), Page19Filters { accum_recovered: true, ..none });
        // Pacote seguinte normal (Δaccum coerente com o instantâneo): nada sinalizado.
        assert_eq!(t.update(decode_fec_page19(&page19_accum(14, 80, 2300, 300)), ms(1000)), (300, 80));
        assert_eq!(t.last_filters(), none);

        // Glitch isolado de 0 W com cadência (sem energia acumulada): segurado uma vez.
        let mut g = Page19Tracker::new(t0);
        g.update(decode_fec_page19(&page19(10, 85, 500)), t0);
        assert_eq!(g.update(decode_fec_page19(&page19(11, 82, 0)), ms(250)), (500, 82));
        assert_eq!(g.last_filters(), Page19Filters { zero_filtered: true, ..none });
        assert_eq!(g.update(decode_fec_page19(&page19(12, 82, 0)), ms(500)), (0, 82));
        assert_eq!(g.last_filters(), none);

        // Buffer congelado: sinaliza só na transição para zero.
        let mut f = Page19Tracker::new(t0);
        let frozen = decode_fec_page19(&page19(10, 85, 250));
        f.update(frozen, t0);
        f.update(frozen, ms(3000));
        assert_eq!(f.last_filters(), none);
        assert_eq!(f.update(frozen, ms(5100)), (0, 0));
        assert_eq!(f.last_filters(), Page19Filters { frozen: true, ..none });
        assert_eq!(f.update(frozen, ms(6000)), (0, 0));
        assert_eq!(f.last_filters(), none);
    }
}
