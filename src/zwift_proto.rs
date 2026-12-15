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
        // O 10º byte (shift 63) só pode carregar 1 bit; o resto não cabe em u64.
        if shift == 63 && (byte & 0x7F) > 1 {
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

/// Bytes que ainda restam a partir de `pos` (0 se `pos` já passou do fim).
#[inline]
fn remaining(buf: &[u8], pos: usize) -> usize {
    buf.len().saturating_sub(pos)
}

/// Avança `pos` em `n` bytes se couberem no buffer.
#[inline]
fn advance(buf: &[u8], pos: &mut usize, n: usize) -> bool {
    if n <= remaining(buf, *pos) {
        *pos += n;
        true
    } else {
        false
    }
}

/// Lê um campo length-delimited (wire type 2) e devolve o seu conteúdo.
/// `None` se o tamanho não cabe em `usize` ou passa do fim do buffer (sem estouro de `pos + len`).
fn read_len_delimited<'a>(buf: &'a [u8], pos: &mut usize) -> Option<&'a [u8]> {
    let len = usize::try_from(decode_varint(buf, pos)?).ok()?;
    if len > remaining(buf, *pos) {
        return None;
    }
    let start = *pos;
    *pos += len;
    Some(&buf[start..start + len])
}

/// Pula um campo desconhecido. `false` para wire type inválido (3/4 = grupos obsoletos,
/// 6/7 = não existem) ou campo truncado: nos dois casos a mensagem está corrompida.
fn skip_field(wire_type: u64, buf: &[u8], pos: &mut usize) -> bool {
    match wire_type {
        0 => decode_varint(buf, pos).is_some(),
        1 => advance(buf, pos, 8),
        2 => read_len_delimited(buf, pos).is_some(),
        5 => advance(buf, pos, 4),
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
                    data_object_id = u32::try_from(decode_varint(body, &mut pos)?).ok()?;
                } else if !skip_field(wire_type, body, &mut pos) {
                    return None;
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
                let sub = read_len_delimited(buf, &mut pos)?;
                cmd.simulation = Some(decode_simulation_param(sub)?);
            }
            (5, 2) => {
                let sub = read_len_delimited(buf, &mut pos)?;
                cmd.physical = Some(decode_physical_param(sub)?);
            }
            _ => {
                if !skip_field(wire_type, buf, &mut pos) {
                    return None;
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
                    return None;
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
                // Valor que não cabe em u32 é lixo: o campo fica ausente em vez de truncado.
                let raw = decode_varint(buf, &mut pos)?;
                phys.gear_ratio_x10000 = u32::try_from(raw).ok();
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
                    return None;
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

/// Casos de limite do decodificador (fase 1 do plano de melhorias).
///
/// Os casos de pânico e de wire type inválido foram corrigidos na fase 2.
#[cfg(test)]
mod edge_case_tests {
    use super::*;
    use proptest::prelude::*;

    /// Varint de 10 bytes que decodifica para `u64::MAX`.
    const VARINT_U64_MAX: [u8; 10] = [0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0x01];

    fn varint(v: u64) -> Vec<u8> {
        let mut out = Vec::new();
        encode_varint(v, &mut out);
        out
    }

    // --- Primitivas -------------------------------------------------------

    #[test]
    fn varint_decodes_u64_max_and_advances_position() {
        let mut pos = 0;
        assert_eq!(decode_varint(&VARINT_U64_MAX, &mut pos), Some(u64::MAX));
        assert_eq!(pos, 10);
    }

    #[test]
    fn varint_truncated_returns_none() {
        for buf in [&[][..], &[0x80][..], &[0xFF, 0xFF][..]] {
            let mut pos = 0;
            assert_eq!(decode_varint(buf, &mut pos), None, "buf={buf:02x?}");
        }
    }

    #[test]
    fn varint_longer_than_10_bytes_returns_none() {
        let buf = [0x80u8; 11];
        let mut pos = 0;
        assert_eq!(decode_varint(&buf, &mut pos), None);
    }

    #[test]
    fn varint_tenth_byte_above_one_is_rejected() {
        let mut buf = VARINT_U64_MAX;
        buf[9] = 0x02;
        let mut pos = 0;
        assert_eq!(decode_varint(&buf, &mut pos), None);
    }

    #[test]
    fn zigzag_known_values() {
        assert_eq!(zigzag_decode(0), 0);
        assert_eq!(zigzag_decode(1), -1);
        assert_eq!(zigzag_decode(2), 1);
        assert_eq!(zigzag_decode(u64::MAX), i64::MIN);
        assert_eq!(zigzag_decode(u64::MAX - 1), i64::MAX);
    }

    // --- decode_zwift_rx: comportamento atual que deve ser preservado -------

    #[test]
    fn empty_input_returns_none() {
        assert_eq!(decode_zwift_rx(&[]), None);
    }

    #[test]
    fn unknown_opcode_is_reported_not_rejected() {
        assert_eq!(decode_zwift_rx(&[0x7E, 0x01]), Some(ZwiftRxMessage::Unknown(0x7E)));
    }

    #[test]
    fn hub_request_with_and_without_id() {
        assert_eq!(
            decode_zwift_rx(&[OPCODE_HUB_REQUEST, 0x08, 0x05]),
            Some(ZwiftRxMessage::HubRequest { data_object_id: 5 })
        );
        assert_eq!(
            decode_zwift_rx(&[OPCODE_HUB_REQUEST]),
            Some(ZwiftRxMessage::HubRequest { data_object_id: 0 })
        );
    }

    #[test]
    fn hub_request_truncated_varint_returns_none() {
        assert_eq!(decode_zwift_rx(&[OPCODE_HUB_REQUEST, 0x08, 0x80]), None);
    }

    #[test]
    fn command_with_length_past_end_returns_none() {
        // field 5 (PhysicalParam), len 10, mas só 2 bytes seguem
        assert_eq!(decode_zwift_rx(&[OPCODE_HUB_COMMAND, 0x2A, 0x0A, 0x10, 0x01]), None);
    }

    #[test]
    fn command_with_empty_physical_param_is_empty() {
        assert_eq!(
            decode_zwift_rx(&[OPCODE_HUB_COMMAND, 0x2A, 0x00]),
            Some(ZwiftRxMessage::Command(HubCommand {
                simulation: None,
                physical: Some(PhysicalParam::default()),
            }))
        );
    }

    #[test]
    fn unknown_fields_are_skipped_for_forward_compatibility() {
        // Campos desconhecidos de todos os wire types válidos antes do PhysicalParam:
        // f1 varint, f6 fixed64, f7 bytes, f9 fixed32, depois f5 { gear_ratio = 22200 }.
        let mut buf = vec![OPCODE_HUB_COMMAND];
        buf.extend_from_slice(&[0x08, 0x2A]);
        buf.push(0x31);
        buf.extend_from_slice(&[0; 8]);
        buf.extend_from_slice(&[0x3A, 0x03, 0xAA, 0xBB, 0xCC]);
        buf.push(0x4D);
        buf.extend_from_slice(&[0; 4]);
        let mut phys = vec![0x10];
        phys.extend(varint(22200));
        buf.push(0x2A);
        buf.extend(varint(phys.len() as u64));
        buf.extend(phys);

        let Some(ZwiftRxMessage::Command(cmd)) = decode_zwift_rx(&buf) else {
            panic!("esperava Command");
        };
        assert_eq!(cmd.physical.and_then(|p| p.gear_ratio_x10000), Some(22200));
    }

    #[test]
    fn negative_incline_and_wind_decode_via_zigzag() {
        // SimulationParam { wind = -1.50 m/s (zz 299), incline = -4.25% (zz 849) }
        let mut sim = vec![0x08];
        sim.extend(varint(zigzag_encode(-150)));
        sim.push(0x10);
        sim.extend(varint(zigzag_encode(-425)));
        let mut buf = vec![OPCODE_HUB_COMMAND, 0x22];
        buf.extend(varint(sim.len() as u64));
        buf.extend(sim);

        let Some(ZwiftRxMessage::Command(cmd)) = decode_zwift_rx(&buf) else {
            panic!("esperava Command");
        };
        let sim = cmd.simulation.expect("simulation");
        assert_eq!(sim.wind_mps, Some(-1.5));
        assert_eq!(sim.incline_pct, Some(-4.25));
    }

    #[test]
    fn repeated_field_last_value_wins() {
        let buf = [OPCODE_HUB_COMMAND, 0x2A, 0x02, 0x10, 0x01, 0x2A, 0x02, 0x10, 0x02];
        let Some(ZwiftRxMessage::Command(cmd)) = decode_zwift_rx(&buf) else {
            panic!("esperava Command");
        };
        assert_eq!(cmd.physical.and_then(|p| p.gear_ratio_x10000), Some(2));
    }

    // --- Bugs conhecidos (fase 2) ------------------------------------------

    #[test]
    fn command_with_huge_length_does_not_panic() {
        for field_tag in [0x22u8, 0x2A] {
            let mut buf = vec![OPCODE_HUB_COMMAND, field_tag];
            buf.extend_from_slice(&VARINT_U64_MAX);
            let res = std::panic::catch_unwind(|| decode_zwift_rx(&buf));
            assert_eq!(res.ok(), Some(None), "tag 0x{field_tag:02X}");
        }
    }

    #[test]
    fn unknown_bytes_field_with_huge_length_does_not_panic() {
        // field 7 wire 2 (0x3A) desconhecido, tamanho u64::MAX
        let mut buf = vec![OPCODE_HUB_COMMAND, 0x3A];
        buf.extend_from_slice(&VARINT_U64_MAX);
        let res = std::panic::catch_unwind(|| decode_zwift_rx(&buf));
        assert!(res.is_ok(), "entrou em pânico");
        assert_eq!(res.unwrap(), None);
    }

    #[test]
    fn invalid_wire_types_reject_the_command() {
        for wire in [3u8, 4, 6, 7] {
            let buf = [OPCODE_HUB_COMMAND, 0x2A, 0x02, 0x10, 0x01, (1 << 3) | wire];
            assert_eq!(decode_zwift_rx(&buf), None, "wire type {wire}");
        }
    }

    #[test]
    fn zero_length_unknown_bytes_field_is_skipped() {
        let buf = [OPCODE_HUB_COMMAND, 0x3A, 0x00, 0x2A, 0x02, 0x10, 0x07];
        let Some(ZwiftRxMessage::Command(cmd)) = decode_zwift_rx(&buf) else {
            panic!("esperava Command");
        };
        assert_eq!(cmd.physical.and_then(|p| p.gear_ratio_x10000), Some(7));
    }

    #[test]
    fn truncated_unknown_fixed_fields_reject_the_command() {
        // fixed64 (0x31) com 7 bytes e fixed32 (0x4D) com 3 bytes.
        assert_eq!(decode_zwift_rx(&[OPCODE_HUB_COMMAND, 0x31, 0, 0, 0, 0, 0, 0, 0]), None);
        assert_eq!(decode_zwift_rx(&[OPCODE_HUB_COMMAND, 0x4D, 0, 0, 0]), None);
    }

    #[test]
    fn gear_ratio_that_does_not_fit_u32_is_dropped_not_truncated() {
        // 2^32 + 22200 truncado em u32 viraria 22200 (2.22), uma marcha "válida" falsa.
        let mut phys = vec![0x10];
        phys.extend(varint((1u64 << 32) + 22200));
        let mut buf = vec![OPCODE_HUB_COMMAND, 0x2A];
        buf.extend(varint(phys.len() as u64));
        buf.extend(phys);
        let Some(ZwiftRxMessage::Command(cmd)) = decode_zwift_rx(&buf) else {
            panic!("esperava Command");
        };
        assert_eq!(cmd.physical, Some(PhysicalParam::default()));
    }

    #[test]
    fn hub_request_id_that_does_not_fit_u32_is_rejected() {
        let mut buf = vec![OPCODE_HUB_REQUEST, 0x08];
        buf.extend(varint(u64::from(u32::MAX) + 1));
        assert_eq!(decode_zwift_rx(&buf), None);
    }

    #[test]
    fn varint_tenth_byte_equal_to_one_is_still_accepted() {
        let mut pos = 0;
        assert_eq!(decode_varint(&VARINT_U64_MAX, &mut pos), Some(u64::MAX));
    }

    // --- Propriedades -------------------------------------------------------

    proptest! {
        #[test]
        fn varint_roundtrip(v in any::<u64>()) {
            let buf = varint(v);
            prop_assert!(buf.len() <= 10);
            let mut pos = 0;
            prop_assert_eq!(decode_varint(&buf, &mut pos), Some(v));
            prop_assert_eq!(pos, buf.len());
        }

        #[test]
        fn zigzag_roundtrip(v in any::<i64>()) {
            prop_assert_eq!(zigzag_decode(zigzag_encode(v)), v);
        }

        #[test]
        fn gear_ratio_ack_always_starts_with_hub_response(v in any::<u32>()) {
            let out = encode_gear_ratio_ack(v);
            prop_assert_eq!(out[0], OPCODE_HUB_RESPONSE);
        }
    }

    proptest! {
        // Gera comandos com tag de bytes (campos 4, 5 ou desconhecido) seguida de um
        // tamanho arbitrário de 64 bits: o caso que hoje causa pânico.
        #[test]
        fn decode_never_panics_on_structured_garbage(
            tag in prop::sample::select(vec![0x22u8, 0x2A, 0x3A]),
            // Metade dos casos perto de u64::MAX, onde `pos + len` estoura.
            len in prop_oneof![any::<u64>(), (u64::MAX - 64)..=u64::MAX],
            tail in prop::collection::vec(any::<u8>(), 0..32),
        ) {
            let mut buf = vec![OPCODE_HUB_COMMAND, tag];
            buf.extend(varint(len));
            buf.extend(tail);
            prop_assert!(std::panic::catch_unwind(|| decode_zwift_rx(&buf)).is_ok());
        }

        // Bytes totalmente aleatórios quase nunca formam um tamanho perto de u64::MAX,
        // então esta propriedade já vale hoje e protege contra outros pânicos.
        #[test]
        fn decode_never_panics_on_random_bytes(buf in prop::collection::vec(any::<u8>(), 0..64)) {
            prop_assert!(std::panic::catch_unwind(|| decode_zwift_rx(&buf)).is_ok());
        }
    }
}
