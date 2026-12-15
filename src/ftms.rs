//! Encoders e Decoders dos serviços padrão BLE GATT expostos ao Zwift via Direct Connect:
//! - FTMS (0x1826): Fitness Machine Service (Indoor Bike Data, Control Point, Features, Status)
//! - CPS (0x1818): Cycling Power Service (Cycling Power Measurement, Feature, Sensor Location)
//! - DIS (0x180A): Device Information Service

use uuid::Uuid;

// Helper para UUID padrão Bluetooth SIG 16-bit
pub const fn bt_uuid(short: u16) -> Uuid {
    Uuid::from_bytes([
        0x00,
        0x00,
        (short >> 8) as u8,
        (short & 0xFF) as u8,
        0x00,
        0x00,
        0x10,
        0x00,
        0x80,
        0x00,
        0x00,
        0x80,
        0x5F,
        0x9B,
        0x34,
        0xFB,
    ])
}

// Serviços
pub const SVC_DEVICE_INFO: Uuid = bt_uuid(0x180A);
pub const SVC_HEART_RATE: Uuid = bt_uuid(0x180D);
pub const SVC_CYCLING_POWER: Uuid = bt_uuid(0x1818);
pub const SVC_FTMS: Uuid = bt_uuid(0x1826);
pub const SVC_ZWIFT_FC82: Uuid = bt_uuid(0xFC82);
pub const SVC_ZWIFT_CUSTOM: Uuid = Uuid::from_bytes([
    0x00, 0x00, 0x00, 0x01, 0x19, 0xCA, 0x46, 0x51, 0x86, 0xE5, 0xFA, 0x29, 0xDC, 0xDD, 0x09, 0xD1,
]);

// Características Device Info (0x180A)
pub const CHAR_MODEL_NUMBER: Uuid = bt_uuid(0x2A24);
pub const CHAR_SERIAL_NUMBER: Uuid = bt_uuid(0x2A25);
pub const CHAR_FIRMWARE_REV: Uuid = bt_uuid(0x2A26);
pub const CHAR_HARDWARE_REV: Uuid = bt_uuid(0x2A27);
pub const CHAR_MANUFACTURER: Uuid = bt_uuid(0x2A29);

// Características Heart Rate (0x180D)
pub const CHAR_HR_MEASUREMENT: Uuid = bt_uuid(0x2A37);
pub const CHAR_BODY_SENSOR_LOCATION: Uuid = bt_uuid(0x2A38);

// Características Cycling Power (0x1818)
pub const CHAR_CP_MEASUREMENT: Uuid = bt_uuid(0x2A63);
pub const CHAR_CP_FEATURE: Uuid = bt_uuid(0x2A65);
pub const CHAR_SENSOR_LOCATION: Uuid = bt_uuid(0x2A5D);

// Características FTMS (0x1826)
pub const CHAR_FTMS_FEATURE: Uuid = bt_uuid(0x2ACC);
pub const CHAR_INDOOR_BIKE_DATA: Uuid = bt_uuid(0x2AD2);
pub const CHAR_SUPPORTED_RESISTANCE_RANGE: Uuid = bt_uuid(0x2AD6);
pub const CHAR_SUPPORTED_POWER_RANGE: Uuid = bt_uuid(0x2AD8);
pub const CHAR_FTMS_CONTROL_POINT: Uuid = bt_uuid(0x2AD9);
pub const CHAR_FTMS_STATUS: Uuid = bt_uuid(0x2ADA);

// Características Zwift Custom Virtual Shifting
pub const CHAR_ZWIFT_ASYNC: Uuid = Uuid::from_bytes([
    0x00, 0x00, 0x00, 0x02, 0x19, 0xCA, 0x46, 0x51, 0x86, 0xE5, 0xFA, 0x29, 0xDC, 0xDD, 0x09, 0xD1,
]);
pub const CHAR_ZWIFT_SYNC_RX: Uuid = Uuid::from_bytes([
    0x00, 0x00, 0x00, 0x03, 0x19, 0xCA, 0x46, 0x51, 0x86, 0xE5, 0xFA, 0x29, 0xDC, 0xDD, 0x09, 0xD1,
]);
pub const CHAR_ZWIFT_SYNC_TX: Uuid = Uuid::from_bytes([
    0x00, 0x00, 0x00, 0x04, 0x19, 0xCA, 0x46, 0x51, 0x86, 0xE5, 0xFA, 0x29, 0xDC, 0xDD, 0x09, 0xD1,
]);
pub const CHAR_ZWIFT_EXTRA: Uuid = Uuid::from_bytes([
    0x00, 0x00, 0x00, 0x06, 0x19, 0xCA, 0x46, 0x51, 0x86, 0xE5, 0xFA, 0x29, 0xDC, 0xDD, 0x09, 0xD1,
]);

/// Fitness Machine Feature (0x2ACC): 8 bytes
/// - Bytes 0..4: Machine Features -> Cadence (bit 1), Power Measurement (bit 14) => 0x00004002
/// - Bytes 4..8: Target Setting Features -> Resistance Target (bit 2), Indoor Bike Simulation (bit 13) => 0x00002004
/// (Sem bit de ERG/Power Target, mantendo apenas Simulação + Resistência!)
pub fn ftms_feature_bytes() -> [u8; 8] {
    let machine_features: u32 = (1 << 1) | (1 << 14);
    let target_features: u32 = (1 << 2) | (1 << 13);
    let mut out = [0u8; 8];
    out[0..4].copy_from_slice(&machine_features.to_le_bytes());
    out[4..8].copy_from_slice(&target_features.to_le_bytes());
    out
}

/// Supported Resistance Level Range (0x2AD6): min=0, max=1000 (0.1 resolution = 100.0), inc=5 (0.5)
pub fn supported_resistance_range_bytes() -> [u8; 6] {
    let mut out = [0u8; 6];
    out[0..2].copy_from_slice(&0i16.to_le_bytes());
    out[2..4].copy_from_slice(&1000i16.to_le_bytes());
    out[4..6].copy_from_slice(&5u16.to_le_bytes());
    out
}

/// Supported Power Range (0x2AD8): min=0W, max=2000W, inc=1W
pub fn supported_power_range_bytes() -> [u8; 6] {
    let mut out = [0u8; 6];
    out[0..2].copy_from_slice(&0i16.to_le_bytes());
    out[2..4].copy_from_slice(&2000i16.to_le_bytes());
    out[4..6].copy_from_slice(&1u16.to_le_bytes());
    out
}

/// Cycling Power Feature (0x2A65): Crank Revolution Data Supported (bit 3) = 0x00000008
pub fn cp_feature_bytes() -> [u8; 4] {
    (1u32 << 3).to_le_bytes()
}

/// Indoor Bike Data (0x2AD2):
/// Flags: bit 0 = 0 (Instantaneous Speed present), bit 2 = 1 (Instantaneous Cadence present), bit 6 = 1 (Instantaneous Power present)
/// -> flags = 0x0044
pub fn encode_indoor_bike_data(speed_kmh: f64, cadence_rpm: f64, power_watts: i16) -> Vec<u8> {
    let flags: u16 = 0x0044;
    let speed_raw = (speed_kmh.max(0.0) * 100.0).round().min(u16::MAX as f64) as u16;
    let cadence_raw = (cadence_rpm.max(0.0) * 2.0).round().min(u16::MAX as f64) as u16;

    let mut out = Vec::with_capacity(8);
    out.extend_from_slice(&flags.to_le_bytes());
    out.extend_from_slice(&speed_raw.to_le_bytes());
    out.extend_from_slice(&cadence_raw.to_le_bytes());
    out.extend_from_slice(&power_watts.to_le_bytes());
    out
}

/// Heart Rate Measurement (0x2A37):
/// Flags = 0x00 (UINT8 BPM, formato universal aceito por Zwift, MyWhoosh, ROUVY, etc.)
pub fn encode_heart_rate_measurement(bpm: u8) -> [u8; 2] {
    [0x00, bpm]
}

/// Cycling Power Measurement (0x2A63):
/// Flags: bit 5 = 1 (Crank Revolution Data Present) -> 0x0020
pub fn encode_cycling_power_measurement(
    power_watts: i16,
    cum_crank_revs: u16,
    last_crank_event_time_1024: u16,
) -> Vec<u8> {
    let flags: u16 = 0x0020;
    let mut out = Vec::with_capacity(8);
    out.extend_from_slice(&flags.to_le_bytes());
    out.extend_from_slice(&power_watts.to_le_bytes());
    out.extend_from_slice(&cum_crank_revs.to_le_bytes());
    out.extend_from_slice(&last_crank_event_time_1024.to_le_bytes());
    out
}

/// Comandos recebidos no FTMS Control Point (0x2AD9)
#[derive(Debug, Clone, PartialEq)]
pub enum FtmsCommand {
    RequestControl,
    Reset,
    StartOrResume,
    StopOrPause,
    SetTargetResistance(f64),
    SetIndoorBikeSimulation {
        wind_mps: f64,
        grade_pct: f64,
        crr: f64,
        cw: f64,
    },
    Unsupported(u8),
}

pub fn decode_ftms_control_point(data: &[u8]) -> Option<FtmsCommand> {
    let opcode = *data.first()?;
    match opcode {
        0x00 => Some(FtmsCommand::RequestControl),
        0x01 => Some(FtmsCommand::Reset),
        0x04 if data.len() >= 3 => {
            let raw = i16::from_le_bytes([data[1], data[2]]);
            Some(FtmsCommand::SetTargetResistance((raw as f64 * 0.1).max(0.0)))
        }
        0x04 if data.len() >= 2 => {
            let raw = data[1];
            Some(FtmsCommand::SetTargetResistance(raw as f64 * 0.1))
        }
        0x07 => Some(FtmsCommand::StartOrResume),
        0x08 => Some(FtmsCommand::StopOrPause),
        0x11 if data.len() >= 7 => {
            let wind = i16::from_le_bytes([data[1], data[2]]) as f64 * 0.001;
            let grade = i16::from_le_bytes([data[3], data[4]]) as f64 * 0.01;
            let crr = data[5] as f64 * 0.0001;
            let cw = data[6] as f64 * 0.01;
            Some(FtmsCommand::SetIndoorBikeSimulation {
                wind_mps: wind,
                grade_pct: grade,
                crr,
                cw,
            })
        }
        other => Some(FtmsCommand::Unsupported(other)),
    }
}

/// Resposta padrão FTMS Control Point Indication: `[0x80, req_opcode, result_code]`
/// Result codes: `0x01` = Success, `0x02` = Op Code Not Supported
pub fn encode_ftms_response(request_opcode: u8, success: bool) -> [u8; 3] {
    [0x80, request_opcode, if success { 0x01 } else { 0x02 }]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn indoor_bike_data_layout() {
        let pkt = encode_indoor_bike_data(32.5, 90.0, 220);
        assert_eq!(pkt.len(), 8);
        assert_eq!(u16::from_le_bytes([pkt[0], pkt[1]]), 0x0044);
        assert_eq!(u16::from_le_bytes([pkt[2], pkt[3]]), 3250);
        assert_eq!(u16::from_le_bytes([pkt[4], pkt[5]]), 180);
        assert_eq!(i16::from_le_bytes([pkt[6], pkt[7]]), 220);
    }

    #[test]
    fn decode_simulation_parameters() {
        // wind = 0, grade = +4.50% (450 = 0x01C2), crr = 0.004 (40), cw = 0.51 (51)
        let pkt = [0x11, 0x00, 0x00, 0xC2, 0x01, 40, 51];
        let cmd = decode_ftms_control_point(&pkt).unwrap();
        match cmd {
            FtmsCommand::SetIndoorBikeSimulation {
                wind_mps,
                grade_pct,
                crr,
                cw,
            } => {
                assert!((wind_mps - 0.0).abs() < 1e-6);
                assert!((grade_pct - 4.50).abs() < 1e-6);
                assert!((crr - 0.004).abs() < 1e-6);
                assert!((cw - 0.51).abs() < 1e-6);
            }
            _ => panic!("expected simulation params"),
        }
    }

    #[test]
    fn heart_rate_and_resistance_encoding() {
        assert_eq!(encode_heart_rate_measurement(148), [0x00, 148]);
        assert_eq!(
            decode_ftms_control_point(&[0x04, 200]),
            Some(FtmsCommand::SetTargetResistance(20.0))
        );
        assert_eq!(
            decode_ftms_control_point(&[0x04, 0xF4, 0x01]),
            Some(FtmsCommand::SetTargetResistance(50.0))
        );
    }
}
