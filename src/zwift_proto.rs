//! Codec Protobuf leve (sem dependências externas) para o Serviço de Marcha Virtual da Zwift
//! (UUID `00000001-19ca-4651-86e5-fa29dcdd09d1` / `0000fc82-0000-1000-8000-00805f9b34fb`).
//!
//! Baseado na engenharia reversa de pacotes reais do Wahoo KICKR CORE / Zwift Hub:
//! - Handshake: `RideOn` (`52 69 64 65 4f 6e`)
//! - Opcode `0x03` (ASYNC Notify -> Zwift): `HubRidingData`
//! - Opcode `0x04` (SYNC_RX Write <- Zwift): `HubCommand` (`SimulationParam` + `PhysicalParam.GearRatioX10000`)
//! - Opcode `0x3c` (SYNC_TX Indicate -> Zwift): `HubNotification` / ACK de comando

pub const RIDE_ON: &[u8] = b"RideOn";

pub const OPCODE_HUB_REQUEST: u8 = 0x00;
pub const OPCODE_HUB_RIDING_DATA: u8 = 0x03;
pub const OPCODE_HUB_COMMAND: u8 = 0x04;
pub const OPCODE_HUB_RESPONSE: u8 = 0x3C;

/// Dados de pedalada enviados do rolo emulado para o Zwift (Opcode `0x03`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct HubRidingData {
    pub power: u32,
    pub cadence: u32,
    pub speed_x100: u32,
    pub hr: u32,
    pub unknown1: u32,
    pub unknown2: u32,
}

/// Parâmetros de simulação da pista enviados pelo Zwift (Field 4 de `HubCommand`).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SimulationParam {
    /// Velocidade do vento em m/s (valor no fio = m/s * 100, sint32 zigzag)
    pub wind_mps: Option<f64>,
    /// Inclinação da pista em % (valor no fio = grade% * 100, sint32 zigzag)
    pub incline_pct: Option<f64>,
    /// Coeficiente aerodinâmico CWa (valor no fio = CWa * 10000)
    pub cwa: Option<f64>,
    /// Coeficiente de resistência ao rolamento Crr (valor no fio = Crr * 100000)
    pub crr: Option<f64>,
}

/// Parâmetros físicos enviados pelo Zwift (Field 5 de `HubCommand`).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PhysicalParam {
    /// Relação de marcha virtual atual (valor no fio = ratio * 10000, ex: 22200 -> 2.22)
    pub gear_ratio_x10000: Option<u32>,
    /// Peso da bicicleta em kg (valor no fio = kg * 100)
    pub bike_weight_kg: Option<f64>,
    /// Peso do ciclista em kg (valor no fio = kg * 100)
    pub rider_weight_kg: Option<f64>,
}

/// Comando completo `HubCommand` recebido do Zwift (Opcode `0x04`).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct HubCommand {
    pub simulation: Option<SimulationParam>,
    pub physical: Option<PhysicalParam>,
}

/// Resultado da decodificação de um pacote escrito na característica SYNC_RX (`00000003-...`).
#[derive(Debug, Clone, PartialEq)]
pub enum ZwiftRxMessage {
    Handshake,
    HubRequest { data_object_id: u32 },
    Command(HubCommand),
    Unknown(u8),
}

// ---------------------------------------------------------------------------
// Primitivas Protobuf (varint, zigzag, tags)
// ---------------------------------------------------------------------------

pub fn encode_varint(mut value: u64, out: &mut Vec<u8>) {
    loop {
        let mut byte = (value & 0x7F) as u8;
        value >>= 7;
        if value != 0 {
            byte |= 0x80;
            out.push(byte);
        } else {
            out.push(byte);
            break;
        }
    }
}

pub fn decode_varint(buf: &[u8], pos: &mut usize) -> Option<u64> {
    let mut result: u64 = 0;
    let mut shift: u32 = 0;
    while *pos < buf.len() {
        let byte = buf[*pos];
        *pos += 1;
        if shift >= 64 {
            return None;
        }
        result |= ((byte & 0x7F) as u64) << shift;
        if (byte & 0x80) == 0 {
            return Some(result);
        }
        shift += 7;
    }
    None
}

#[inline]
pub fn zigzag_decode(n: u64) -> i64 {
    ((n >> 1) as i64) ^ (-((n & 1) as i64))
}

#[allow(dead_code)]
#[inline]
pub fn zigzag_encode(n: i64) -> u64 {
    ((n << 1) ^ (n >> 63)) as u64
}

fn push_varint_field(field_num: u32, val: u64, out: &mut Vec<u8>) {
    encode_varint(((field_num as u64) << 3) | 0, out);
    encode_varint(val, out);
}

fn push_bytes_field(field_num: u32, data: &[u8], out: &mut Vec<u8>) {
    encode_varint(((field_num as u64) << 3) | 2, out);
    encode_varint(data.len() as u64, out);
    out.extend_from_slice(data);
}

fn skip_field(wire_type: u64, buf: &[u8], pos: &mut usize) -> bool {
    match wire_type {
        0 => decode_varint(buf, pos).is_some(),
        1 => {
            if *pos + 8 <= buf.len() {
                *pos += 8;
                true
            } else {
                false
            }
        }
        2 => {
            if let Some(len) = decode_varint(buf, pos) {
                let len = len as usize;
                if *pos + len <= buf.len() {
                    *pos += len;
                    return true;
                }
            }
            false
        }
        5 => {
            if *pos + 4 <= buf.len() {
                *pos += 4;
                true
            } else {
                false
            }
        }
        _ => false,
    }
}

// ---------------------------------------------------------------------------
// Encoders / Decoders Zwift Virtual Shifting
// ---------------------------------------------------------------------------

impl HubRidingData {
    /// Codifica pacote `0x03` para notificação na característica ASYNC (`00000002-...`).
    pub fn encode(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(24);
        out.push(OPCODE_HUB_RIDING_DATA);
        push_varint_field(1, self.power as u64, &mut out);
        push_varint_field(2, self.cadence as u64, &mut out);
        push_varint_field(3, self.speed_x100 as u64, &mut out);
        push_varint_field(4, self.hr as u64, &mut out);
        push_varint_field(5, self.unknown1 as u64, &mut out);
        push_varint_field(6, self.unknown2 as u64, &mut out);
        out
    }
}

/// Constrói resposta `0x3c` de confirmação de troca de marcha (`GearRatioX10000`),
/// idêntica à captura real do KICKR CORE (`3c 08 88 04 12 06 0a 04 40 <varint>`).
pub fn encode_gear_ratio_ack(gear_ratio_x10000: u32) -> Vec<u8> {
    let mut inner = Vec::with_capacity(8);
    // Tag 0x40 = field 8 varint (eco do GearRatioX10000)
    push_varint_field(8, gear_ratio_x10000 as u64, &mut inner);

    let mut payload = Vec::with_capacity(12);
    push_bytes_field(1, &inner, &mut payload);

    let mut out = Vec::with_capacity(20);
    out.push(OPCODE_HUB_RESPONSE);
    // Field 1 = 520 (0x0208 -> 88 04 em varint, ID de resposta do Hub)
    push_varint_field(1, 520, &mut out);
    push_bytes_field(2, &payload, &mut out);
    out
}

/// Constrói resposta genérica `0x3c` para `HubRequest` (0x00).
pub fn encode_hub_request_response(data_object_id: u32) -> Vec<u8> {
    let mut out = Vec::with_capacity(16);
    out.push(OPCODE_HUB_RESPONSE);
    push_varint_field(1, data_object_id as u64, &mut out);
    // Para pedidos comuns de info/capacidades, envia payload mínimo válido
    match data_object_id {
        0 => {
            // Firmware/protocolo básico
            push_bytes_field(2, b"1.5.36", &mut out);
        }
        _ => {
            push_bytes_field(2, &[0x08, 0x01], &mut out);
        }
    }
    out
}

/// Decodifica escrita recebida na característica SYNC_RX (`00000003-...`).
pub fn decode_zwift_rx(data: &[u8]) -> Option<ZwiftRxMessage> {
    if data.is_empty() {
        return None;
    }

    if data.starts_with(RIDE_ON) {
        return Some(ZwiftRxMessage::Handshake);
    }

    let opcode = data[0];
    let body = &data[1..];

    match opcode {
        OPCODE_HUB_REQUEST => {
            let mut pos = 0;
            let mut data_object_id = 0u32;
            while pos < body.len() {
                let tag = decode_varint(body, &mut pos)?;
                let field_num = (tag >> 3) as u32;
                let wire_type = tag & 0x07;
                if field_num == 1 && wire_type == 0 {
                    data_object_id = decode_varint(body, &mut pos)? as u32;
                } else if !skip_field(wire_type, body, &mut pos) {
                    break;
                }
            }
            Some(ZwiftRxMessage::HubRequest { data_object_id })
        }
        OPCODE_HUB_COMMAND => {
            let cmd = decode_hub_command(body)?;
            Some(ZwiftRxMessage::Command(cmd))
        }
        other => Some(ZwiftRxMessage::Unknown(other)),
    }
}

fn decode_hub_command(buf: &[u8]) -> Option<HubCommand> {
    let mut cmd = HubCommand::default();
    let mut pos = 0;
    while pos < buf.len() {
        let tag = decode_varint(buf, &mut pos)?;
        let field_num = (tag >> 3) as u32;
        let wire_type = tag & 0x07;

        match (field_num, wire_type) {
            // Field 3 (PowerTarget / ERG) ignorado propositalmente conforme requisito
            (4, 2) => {
                let len = decode_varint(buf, &mut pos)? as usize;
                if pos + len > buf.len() {
                    return None;
                }
                let sub = &buf[pos..pos + len];
                pos += len;
                cmd.simulation = Some(decode_simulation_param(sub)?);
            }
            (5, 2) => {
                let len = decode_varint(buf, &mut pos)? as usize;
                if pos + len > buf.len() {
                    return None;
                }
                let sub = &buf[pos..pos + len];
                pos += len;
                cmd.physical = Some(decode_physical_param(sub)?);
            }
            _ => {
                if !skip_field(wire_type, buf, &mut pos) {
                    break;
                }
            }
        }
    }
    Some(cmd)
}

fn decode_simulation_param(buf: &[u8]) -> Option<SimulationParam> {
    // Em Protobuf 3, campos com valor padrão 0 são omitidos na serialização;
    // um subpacote SimulationParam explicitamente presente porém vazio (`04 22 00`)
    // indica retorno para plano (0.0% de inclinação e 0.0 m/s de vento) sem zerar cwa/crr.
    if buf.is_empty() {
        return Some(SimulationParam {
            wind_mps: Some(0.0),
            incline_pct: Some(0.0),
            cwa: None,
            crr: None,
        });
    }

    let mut sim = SimulationParam::default();
    let mut pos = 0;
    while pos < buf.len() {
        let tag = decode_varint(buf, &mut pos)?;
        let field_num = (tag >> 3) as u32;
        let wire_type = tag & 0x07;

        match (field_num, wire_type) {
            (1, 0) => {
                let raw = decode_varint(buf, &mut pos)?;
                sim.wind_mps = Some(zigzag_decode(raw) as f64 / 100.0);
            }
            (2, 0) => {
                let raw = decode_varint(buf, &mut pos)?;
                sim.incline_pct = Some(zigzag_decode(raw) as f64 / 100.0);
            }
            (3, 0) => {
                let raw = decode_varint(buf, &mut pos)?;
                sim.cwa = Some(raw as f64 / 10000.0);
            }
            (4, 0) => {
                let raw = decode_varint(buf, &mut pos)?;
                sim.crr = Some(raw as f64 / 100000.0);
            }
            _ => {
                if !skip_field(wire_type, buf, &mut pos) {
                    break;
                }
            }
        }
    }
    Some(sim)
}

fn decode_physical_param(buf: &[u8]) -> Option<PhysicalParam> {
    let mut phys = PhysicalParam::default();
    let mut pos = 0;
    while pos < buf.len() {
        let tag = decode_varint(buf, &mut pos)?;
        let field_num = (tag >> 3) as u32;
        let wire_type = tag & 0x07;

        match (field_num, wire_type) {
            (2, 0) => {
                let raw = decode_varint(buf, &mut pos)? as u32;
                phys.gear_ratio_x10000 = Some(raw);
            }
            (4, 0) => {
                let raw = decode_varint(buf, &mut pos)?;
                phys.bike_weight_kg = Some(raw as f64 / 100.0);
            }
            (5, 0) => {
                let raw = decode_varint(buf, &mut pos)?;
                phys.rider_weight_kg = Some(raw as f64 / 100.0);
            }
            _ => {
                if !skip_field(wire_type, buf, &mut pos) {
                    break;
                }
            }
        }
    }
    Some(phys)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decode_real_kickr_core_gear_ratio_packets() {
        // Captura real do KickrCoreTest.kt: "04 2a 04 10 b8 ad 01" -> GearRatioX10000 = 22200 (2.22)
        let pkt1 = [0x04, 0x2a, 0x04, 0x10, 0xb8, 0xad, 0x01];
        let msg1 = decode_zwift_rx(&pkt1).expect("should decode gear packet 1");
        match msg1 {
            ZwiftRxMessage::Command(cmd) => {
                let phys = cmd.physical.expect("physical param");
                assert_eq!(phys.gear_ratio_x10000, Some(22200));
            }
            other => panic!("unexpected: {:?}", other),
        }

        // Captura real: "04 2a 04 10 b0 9f 01" -> GearRatioX10000 = 20400 (2.04)
        let pkt2 = [0x04, 0x2a, 0x04, 0x10, 0xb0, 0x9f, 0x01];
        let msg2 = decode_zwift_rx(&pkt2).expect("should decode gear packet 2");
        match msg2 {
            ZwiftRxMessage::Command(cmd) => {
                assert_eq!(cmd.physical.unwrap().gear_ratio_x10000, Some(20400));
            }
            other => panic!("unexpected: {:?}", other),
        }
    }

    #[test]
    fn decode_real_kickr_core_incline_packet() {
        // Captura real do KickrCoreTest.kt: "04 22 02 10 11" -> InclineX100 = zigzag(17) = -9 (-0.09%)
        let pkt = [0x04, 0x22, 0x02, 0x10, 0x11];
        let msg = decode_zwift_rx(&pkt).expect("should decode incline packet");
        match msg {
            ZwiftRxMessage::Command(cmd) => {
                let sim = cmd.simulation.expect("simulation param");
                assert!((sim.incline_pct.unwrap() - (-0.09)).abs() < 1e-6);
            }
            other => panic!("unexpected: {:?}", other),
        }
    }

    #[test]
    fn encode_gear_ratio_ack_matches_real_capture() {
        // Captura real do KickrCoreTest.kt: "3c 08 88 04 12 06 0a 04 40 b8 ad 01"
        let ack = encode_gear_ratio_ack(22200);
        assert_eq!(
            ack,
            vec![0x3c, 0x08, 0x88, 0x04, 0x12, 0x06, 0x0a, 0x04, 0x40, 0xb8, 0xad, 0x01]
        );
    }

    #[test]
    fn encode_riding_data_matches_capture_format() {
        let data = HubRidingData {
            power: 118,
            cadence: 58,
            speed_x100: 798,
            hr: 0,
            unknown1: 23141,
            unknown2: 32972,
        };
        let encoded = data.encode();
        assert_eq!(
            encoded,
            vec![
                0x03, 0x08, 0x76, 0x10, 0x3a, 0x18, 0x9e, 0x06, 0x20, 0x00, 0x28, 0xe5, 0xb4, 0x01,
                0x30, 0xcc, 0x81, 0x02
            ]
        );
    }

    #[test]
    fn decode_ride_on_handshake() {
        let pkt = [0x52, 0x69, 0x64, 0x65, 0x4f, 0x6e, 0x00, 0x09];
        assert_eq!(decode_zwift_rx(&pkt), Some(ZwiftRxMessage::Handshake));
    }

    #[test]
    fn decode_empty_simulation_param_resets_incline_to_zero_without_clobbering_partial_updates() {
        // Subpacote vazio `04 22 00`: proto3 omitindo incline=0 e wind=0
        let empty_sim = [0x04, 0x22, 0x00];
        match decode_zwift_rx(&empty_sim).expect("should decode empty simulation param") {
            ZwiftRxMessage::Command(cmd) => {
                let sim = cmd.simulation.expect("simulation present");
                assert_eq!(sim.incline_pct, Some(0.0));
                assert_eq!(sim.wind_mps, Some(0.0));
                assert_eq!(sim.cwa, None);
                assert_eq!(sim.crr, None);
            }
            other => panic!("unexpected: {:?}", other),
        }

        // Atualização parcial contendo apenas Cwa (field 3 = 5100 -> 0.51) não deve zerar inclinação
        let cwa_only = [0x04, 0x22, 0x03, 0x18, 0xec, 0x27];
        match decode_zwift_rx(&cwa_only).expect("should decode cwa-only simulation param") {
            ZwiftRxMessage::Command(cmd) => {
                let sim = cmd.simulation.expect("simulation present");
                assert_eq!(sim.incline_pct, None);
                assert_eq!(sim.wind_mps, None);
                assert!((sim.cwa.unwrap() - 0.51).abs() < 1e-6);
            }
            other => panic!("unexpected: {:?}", other),
        }
    }
}
