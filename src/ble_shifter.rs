//! Listener BLE opcional (`btleplug` / WinRT) para parear um Zwift Play ou Zwift Click
//! diretamente no aplicativo (apenas para apps que não suportam o controle nativamente).
//!
//! Nota: Zwift Play / Click possuem apenas rádio BLE (1 conexão ativa por vez).
//! Quando estiver usando o Zwift, pareie o Zwift Play diretamente no Zwift (Controls)
//! para manter direção, freio, menus e HUD de marcha — o Zwift envia o GearRatio ao
//! ZwiftANT automaticamente via Direct Connect.
//!
//! Este módulo só escaneia quando o usuário solicita explicitamente e faz cancelamento
//! cooperativo com `stop_scan()` + `unsubscribe()` + `disconnect()` para liberar o
//! Bluetooth imediatamente ao desconectar ou fechar o aplicativo.

use crate::ftms::{CHAR_ZWIFT_ASYNC, CHAR_ZWIFT_SYNC_RX, SVC_ZWIFT_CUSTOM, bt_uuid};
use crate::zwift_proto::{RIDE_ON, decode_varint};
use btleplug::api::{Central, Characteristic, Manager as _, Peripheral as _, ScanFilter, WriteType};
use btleplug::platform::{Manager, Peripheral};
use futures::StreamExt;
use std::future::Future;
use std::time::Duration;
use tokio::sync::{mpsc, oneshot, watch};
use tracing::{debug, info, warn};
use uuid::Uuid;

const SVC_ZWIFT_FC82: Uuid = bt_uuid(0xFC82);
const ZWIFT_MANUFACTURER_ID: u16 = 0x094A;

const BLE_OP_TIMEOUT: Duration = Duration::from_secs(2);
const BLE_CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
const SESSION_SHUTDOWN_TIMEOUT: Duration = Duration::from_secs(4);

#[derive(Debug, Clone)]
pub enum BleShifterEvent {
    Status {
        state: String,
        device_name: Option<String>,
        error: Option<String>,
    },
    ShiftUp,
    ShiftDown,
}

#[derive(Debug)]
pub enum BleShifterCommand {
    Connect,
    Disconnect,
    Shutdown(oneshot::Sender<()>),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SessionEnd {
    Cancelled,
    Disconnected,
}

struct ActiveSession {
    cancel_tx: watch::Sender<bool>,
    handle: tokio::task::JoinHandle<()>,
}

pub fn spawn_ble_shifter_task(
    mut cmd_rx: mpsc::UnboundedReceiver<BleShifterCommand>,
    event_tx: mpsc::UnboundedSender<BleShifterEvent>,
) {
    tokio::spawn(async move {
        let mut active_session: Option<ActiveSession> = None;

        loop {
            let cmd_opt = if let Some(session) = active_session.as_mut() {
                tokio::select! {
                    cmd = cmd_rx.recv() => cmd,
                    _ = &mut session.handle => {
                        active_session = None;
                        continue;
                    }
                }
            } else {
                cmd_rx.recv().await
            };

            let Some(cmd) = cmd_opt else {
                stop_active_session(&mut active_session, &event_tx, false).await;
                break;
            };

            match cmd {
                BleShifterCommand::Connect => {
                    if let Some(ref session) = active_session {
                        if !session.handle.is_finished() {
                            debug!("Ignorando Connect BLE duplicado (sessão já ativa)");
                            continue;
                        }
                    }

                    let (cancel_tx, cancel_rx) = watch::channel(false);
                    let tx = event_tx.clone();
                    let handle = tokio::spawn(async move {
                        let res = run_ble_connect_and_listen(tx.clone(), cancel_rx.clone()).await;
                        let was_cancelled = *cancel_rx.borrow();
                        match res {
                            Ok(SessionEnd::Cancelled) => {
                                debug!("Sessão BLE encerrada por cancelamento do usuário");
                            }
                            Ok(SessionEnd::Disconnected) => {
                                if !was_cancelled {
                                    let _ = tx.send(BleShifterEvent::Status {
                                        state: "idle".into(),
                                        device_name: None,
                                        error: Some("Controle BLE desconectado".into()),
                                    });
                                }
                            }
                            Err(err) => {
                                if !was_cancelled {
                                    warn!("BLE Zwift Play/Click encerrado: {}", err);
                                    let _ = tx.send(BleShifterEvent::Status {
                                        state: "idle".into(),
                                        device_name: None,
                                        error: Some(err.to_string()),
                                    });
                                }
                            }
                        }
                    });
                    active_session = Some(ActiveSession { cancel_tx, handle });
                }
                BleShifterCommand::Disconnect => {
                    stop_active_session(&mut active_session, &event_tx, true).await;
                }
                BleShifterCommand::Shutdown(done_tx) => {
                    stop_active_session(&mut active_session, &event_tx, true).await;
                    let _ = done_tx.send(());
                    break;
                }
            }
        }
    });
}

async fn stop_active_session(
    active_session: &mut Option<ActiveSession>,
    event_tx: &mpsc::UnboundedSender<BleShifterEvent>,
    emit_idle: bool,
) {
    if let Some(mut session) = active_session.take() {
        if !session.handle.is_finished() {
            let _ = event_tx.send(BleShifterEvent::Status {
                state: "disconnecting".into(),
                device_name: None,
                error: None,
            });
            let _ = session.cancel_tx.send(true);
            if tokio::time::timeout(SESSION_SHUTDOWN_TIMEOUT, &mut session.handle)
                .await
                .is_err()
            {
                warn!("Timeout ao encerrar sessão BLE; abortando task de fallback");
                session.handle.abort();
            }
        }
    }

    if emit_idle {
        let _ = event_tx.send(BleShifterEvent::Status {
            state: "idle".into(),
            device_name: None,
            error: None,
        });
    }
}

async fn await_or_cancel<T, F>(fut: F, cancel_rx: &mut watch::Receiver<bool>) -> Option<T>
where
    F: Future<Output = T>,
{
    if *cancel_rx.borrow() {
        return None;
    }
    tokio::select! {
        biased;
        _ = wait_for_cancel(cancel_rx) => None,
        val = fut => Some(val),
    }
}

async fn wait_for_cancel(cancel_rx: &mut watch::Receiver<bool>) {
    if *cancel_rx.borrow() {
        return;
    }
    while cancel_rx.changed().await.is_ok() {
        if *cancel_rx.borrow() {
            return;
        }
    }
}

async fn cleanup_peripheral(peripheral: &Peripheral, async_char: Option<&Characteristic>) {
    if let Some(ch) = async_char {
        let _ = tokio::time::timeout(BLE_OP_TIMEOUT, peripheral.unsubscribe(ch)).await;
    }
    match tokio::time::timeout(BLE_OP_TIMEOUT, peripheral.disconnect()).await {
        Ok(Ok(())) => info!("Controle BLE desconectado e Bluetooth liberado"),
        Ok(Err(err)) => debug!("Cleanup peripheral.disconnect retornou aviso: {}", err),
        Err(_) => warn!("Timeout ao chamar peripheral.disconnect() no WinRT BLE"),
    }
}

async fn run_ble_connect_and_listen(
    event_tx: mpsc::UnboundedSender<BleShifterEvent>,
    mut cancel_rx: watch::Receiver<bool>,
) -> anyhow::Result<SessionEnd> {
    if *cancel_rx.borrow() {
        return Ok(SessionEnd::Cancelled);
    }

    let _ = event_tx.send(BleShifterEvent::Status {
        state: "scanning".into(),
        device_name: None,
        error: None,
    });

    let Some(manager_res) = await_or_cancel(Manager::new(), &mut cancel_rx).await else {
        return Ok(SessionEnd::Cancelled);
    };
    let manager = manager_res?;

    let Some(adapters_res) = await_or_cancel(manager.adapters(), &mut cancel_rx).await else {
        return Ok(SessionEnd::Cancelled);
    };
    let adapters = adapters_res?;
    let central = adapters
        .into_iter()
        .next()
        .ok_or_else(|| anyhow::anyhow!("Nenhum adaptador Bluetooth encontrado no Windows"))?;

    let Some(scan_res) =
        await_or_cancel(central.start_scan(ScanFilter::default()), &mut cancel_rx).await
    else {
        return Ok(SessionEnd::Cancelled);
    };
    scan_res?;
    info!("Escaneando BLE por Zwift Play / Zwift Click...");

    let mut target: Option<Peripheral> = None;
    let mut target_name = String::new();
    let mut unnamed_fallback: Option<Peripheral> = None;
    let mut cancelled_during_scan = false;

    for tick in 0..24 {
        if await_or_cancel(tokio::time::sleep(Duration::from_millis(500)), &mut cancel_rx)
            .await
            .is_none()
        {
            cancelled_during_scan = true;
            break;
        }

        let Some(peripherals_res) = await_or_cancel(central.peripherals(), &mut cancel_rx).await
        else {
            cancelled_during_scan = true;
            break;
        };
        let peripherals = peripherals_res?;

        for p in peripherals {
            let Ok(Some(props)) = p.properties().await else {
                continue;
            };
            let name = props.local_name.clone().unwrap_or_default();
            let is_zwift_mfr = props.manufacturer_data.contains_key(&ZWIFT_MANUFACTURER_ID);
            let has_zwift_svc = props
                .services
                .iter()
                .any(|u| *u == SVC_ZWIFT_CUSTOM || *u == SVC_ZWIFT_FC82);

            if !is_zwift_controller_candidate(&name, is_zwift_mfr, has_zwift_svc) {
                continue;
            }

            if !name.trim().is_empty() {
                target_name = name;
                target = Some(p);
                break;
            } else if unnamed_fallback.is_none() {
                unnamed_fallback = Some(p);
            }
        }

        if target.is_some() {
            break;
        }
        // Se após 2s só apareceu um candidato sem nome (mfr Zwift), usa como fallback
        if tick >= 3 && unnamed_fallback.is_some() {
            target_name = "Zwift Controller".into();
            target = unnamed_fallback.take();
            break;
        }
    }

    let _ = tokio::time::timeout(BLE_OP_TIMEOUT, central.stop_scan()).await;

    if cancelled_during_scan || *cancel_rx.borrow() {
        return Ok(SessionEnd::Cancelled);
    }

    let peripheral = target.ok_or_else(|| {
        anyhow::anyhow!("Nenhum Zwift Play/Click encontrado em 12s (aperte um botão para acordá-lo)")
    })?;

    info!("Conectando ao controle BLE: {}", target_name);
    match await_or_cancel(
        tokio::time::timeout(BLE_CONNECT_TIMEOUT, peripheral.connect()),
        &mut cancel_rx,
    )
    .await
    {
        None => {
            cleanup_peripheral(&peripheral, None).await;
            return Ok(SessionEnd::Cancelled);
        }
        Some(Err(_)) => {
            cleanup_peripheral(&peripheral, None).await;
            return Err(anyhow::anyhow!(
                "Tempo esgotado ao conectar ao controle BLE '{}'",
                target_name
            ));
        }
        Some(Ok(Err(err))) => {
            cleanup_peripheral(&peripheral, None).await;
            return Err(err.into());
        }
        Some(Ok(Ok(()))) => {}
    }

    if *cancel_rx.borrow() {
        cleanup_peripheral(&peripheral, None).await;
        return Ok(SessionEnd::Cancelled);
    }

    match await_or_cancel(
        tokio::time::timeout(BLE_CONNECT_TIMEOUT, peripheral.discover_services()),
        &mut cancel_rx,
    )
    .await
    {
        None => {
            cleanup_peripheral(&peripheral, None).await;
            return Ok(SessionEnd::Cancelled);
        }
        Some(Err(_)) => {
            cleanup_peripheral(&peripheral, None).await;
            return Err(anyhow::anyhow!(
                "Tempo esgotado ao descobrir serviços GATT de '{}'",
                target_name
            ));
        }
        Some(Ok(Err(err))) => {
            cleanup_peripheral(&peripheral, None).await;
            return Err(err.into());
        }
        Some(Ok(Ok(()))) => {}
    }

    let chars = peripheral.characteristics();
    let async_char = match chars
        .iter()
        .find(|c| c.uuid == CHAR_ZWIFT_ASYNC)
        .cloned()
    {
        Some(c) => c,
        None => {
            cleanup_peripheral(&peripheral, None).await;
            return Err(anyhow::anyhow!(
                "Característica Zwift ASYNC não encontrada"
            ));
        }
    };
    let rx_char = match chars
        .iter()
        .find(|c| c.uuid == CHAR_ZWIFT_SYNC_RX)
        .cloned()
    {
        Some(c) => c,
        None => {
            cleanup_peripheral(&peripheral, None).await;
            return Err(anyhow::anyhow!(
                "Característica Zwift SYNC_RX não encontrada"
            ));
        }
    };

    match await_or_cancel(
        tokio::time::timeout(BLE_CONNECT_TIMEOUT, peripheral.subscribe(&async_char)),
        &mut cancel_rx,
    )
    .await
    {
        None => {
            cleanup_peripheral(&peripheral, Some(&async_char)).await;
            return Ok(SessionEnd::Cancelled);
        }
        Some(Err(_)) => {
            cleanup_peripheral(&peripheral, Some(&async_char)).await;
            return Err(anyhow::anyhow!(
                "Tempo esgotado ao assinar notificações BLE"
            ));
        }
        Some(Ok(Err(err))) => {
            cleanup_peripheral(&peripheral, Some(&async_char)).await;
            return Err(err.into());
        }
        Some(Ok(Ok(()))) => {}
    }

    if *cancel_rx.borrow() {
        cleanup_peripheral(&peripheral, Some(&async_char)).await;
        return Ok(SessionEnd::Cancelled);
    }

    // Handshake unencrypted RideOn (compatível com Zwift Click / Play)
    let mut start_cmd = Vec::with_capacity(8);
    start_cmd.extend_from_slice(RIDE_ON);
    start_cmd.extend_from_slice(&[0x02, 0x03]);
    let _ = await_or_cancel(
        tokio::time::timeout(
            BLE_OP_TIMEOUT,
            peripheral.write(&rx_char, &start_cmd, WriteType::WithoutResponse),
        ),
        &mut cancel_rx,
    )
    .await;

    if *cancel_rx.borrow() {
        cleanup_peripheral(&peripheral, Some(&async_char)).await;
        return Ok(SessionEnd::Cancelled);
    }

    let _ = event_tx.send(BleShifterEvent::Status {
        state: "connected".into(),
        device_name: Some(target_name.clone()),
        error: None,
    });

    let mut notifications = match await_or_cancel(
        tokio::time::timeout(BLE_OP_TIMEOUT, peripheral.notifications()),
        &mut cancel_rx,
    )
    .await
    {
        None => {
            cleanup_peripheral(&peripheral, Some(&async_char)).await;
            return Ok(SessionEnd::Cancelled);
        }
        Some(Err(_)) => {
            cleanup_peripheral(&peripheral, Some(&async_char)).await;
            return Err(anyhow::anyhow!(
                "Tempo esgotado ao abrir stream de notificações BLE"
            ));
        }
        Some(Ok(Err(err))) => {
            cleanup_peripheral(&peripheral, Some(&async_char)).await;
            return Err(err.into());
        }
        Some(Ok(Ok(stream))) => stream,
    };

    let mut prev_plus = false;
    let mut prev_minus = false;

    loop {
        tokio::select! {
            biased;
            _ = wait_for_cancel(&mut cancel_rx) => {
                cleanup_peripheral(&peripheral, Some(&async_char)).await;
                return Ok(SessionEnd::Cancelled);
            }
            maybe_data = notifications.next() => {
                let Some(data) = maybe_data else {
                    break;
                };
                if data.uuid != CHAR_ZWIFT_ASYNC || data.value.is_empty() {
                    continue;
                }
                debug!("BLE Zwift RX: {:02x?}", data.value);

                // Decodifica notificação de botões Zwift Click (opcode 0x37) ou Play/Ride (0x23)
                if let Some((plus_pressed, minus_pressed)) = decode_button_press(&data.value) {
                    if plus_pressed && !prev_plus {
                        let _ = event_tx.send(BleShifterEvent::ShiftUp);
                    }
                    if minus_pressed && !prev_minus {
                        let _ = event_tx.send(BleShifterEvent::ShiftDown);
                    }
                    prev_plus = plus_pressed;
                    prev_minus = minus_pressed;
                }
            }
        }
    }

    cleanup_peripheral(&peripheral, Some(&async_char)).await;
    Ok(SessionEnd::Disconnected)
}

/// Filtra candidatos BLE para aceitar apenas controles Zwift Play / Click / Ride
/// e evitar falsos positivos com smart trainers que também anunciam `FC82` (KICKR, Zwift Hub, etc.).
pub(crate) fn is_zwift_controller_candidate(
    local_name: &str,
    is_zwift_mfr: bool,
    has_zwift_svc: bool,
) -> bool {
    let trimmed = local_name.trim();
    let lower = trimmed.to_lowercase();

    // Rejeita explicitamente smart trainers conhecidos que podem expor serviço Zwift FC82
    const TRAINER_KEYWORDS: &[&str] = &[
        "kickr",
        "zwift hub",
        "thinkrider",
        "tacx",
        "elite",
        "saris",
        "jetblack",
        "wahoo",
        "directo",
        "suito",
        "flux",
        "neo ",
    ];
    if TRAINER_KEYWORDS.iter().any(|kw| lower.contains(kw)) {
        return false;
    }

    if lower.contains("zwift play")
        || lower.contains("zwift click")
        || lower.contains("zwift ride")
    {
        return true;
    }

    // Dispositivo sem nome no pacote ADV inicial só é aceito se tiver Manufacturer ID da Zwift
    // ou serviço Zwift explícito (evitando parear sensores aleatórios).
    trimmed.is_empty() && (is_zwift_mfr || has_zwift_svc)
}

/// Decodifica botões `+` / `-` (ou paddle direito/esquerdo) em pacotes não-criptografados
/// de Zwift Click (`0x37`) e Zwift Play/Click V2 (`0x23`).
fn decode_button_press(data: &[u8]) -> Option<(bool, bool)> {
    let opcode = *data.first()?;
    let body = &data[1..];
    match opcode {
        // Zwift Click V1: 0x37 + protobuf { field 1 (plus): 0=pressed, 1=released; field 2 (minus): 0=pressed, 1=released }
        0x37 => {
            let mut pos = 0;
            let mut plus = false;
            let mut minus = false;
            while pos < body.len() {
                let tag = decode_varint(body, &mut pos)?;
                let field = tag >> 3;
                let wire = tag & 0x07;
                if wire == 0 {
                    let val = decode_varint(body, &mut pos)?;
                    if field == 1 && val == 0 {
                        plus = true;
                    } else if field == 2 && val == 0 {
                        minus = true;
                    }
                } else {
                    break;
                }
            }
            Some((plus, minus))
        }
        // Zwift Play / Ride / Click V2 (0x23): campo 1 = máscara de 32 bits invertida
        // (bit em zero = apertado). O Play com firmware novo repassa os dois lados por
        // um só controle. Convenção do Zwift: trocas da esquerda descem, da direita sobem.
        0x23 => {
            let mut pos = 0;
            if decode_varint(body, &mut pos)? != 0x08 {
                return None;
            }
            let mask = u32::try_from(decode_varint(body, &mut pos)?).ok()?;
            let pressed = !mask;
            if pressed == u32::MAX {
                return None; // máscara 0 = "tudo apertado": lixo
            }
            const LEFT_SHIFT: u32 = 0x0100 | 0x0200;
            const RIGHT_SHIFT: u32 = 0x1000 | 0x2000;
            Some((pressed & RIGHT_SHIFT != 0, pressed & LEFT_SHIFT != 0))
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn controller_filter_accepts_controllers_and_rejects_trainers() {
        assert!(is_zwift_controller_candidate("Zwift Play FB21", true, true));
        assert!(is_zwift_controller_candidate("Zwift Click", true, true));
        assert!(is_zwift_controller_candidate("Zwift Ride", false, false));
        assert!(is_zwift_controller_candidate("", true, false));
        assert!(is_zwift_controller_candidate("   ", false, true));

        // Smart trainers com serviço FC82 / Zwift devem ser rejeitados
        assert!(!is_zwift_controller_candidate("KICKR CORE 0001", false, true));
        assert!(!is_zwift_controller_candidate("Zwift Hub 1234", true, true));
        assert!(!is_zwift_controller_candidate("ThinkRider X2Max", false, true));
        assert!(!is_zwift_controller_candidate("Garmin Instinct 2", false, false));
        assert!(!is_zwift_controller_candidate("", false, false));
    }

    #[test]
    fn decode_click_v1_buttons() {
        // field 1 = 0 (plus pressed), field 2 = 1 (minus released)
        assert_eq!(decode_button_press(&[0x37, 0x08, 0x00, 0x10, 0x01]), Some((true, false)));
        // field 1 = 1 (plus released), field 2 = 0 (minus pressed)
        assert_eq!(decode_button_press(&[0x37, 0x08, 0x01, 0x10, 0x00]), Some((false, true)));
        // empty
        assert_eq!(decode_button_press(&[]), None);
    }

    #[tokio::test]
    async fn disconnect_when_idle_emits_idle_and_shutdown_completes() {
        let (cmd_tx, cmd_rx) = mpsc::unbounded_channel();
        let (ev_tx, mut ev_rx) = mpsc::unbounded_channel();
        spawn_ble_shifter_task(cmd_rx, ev_tx);

        // Disconnect quando já está idle ainda precisa emitir "idle" para destravar estado "disconnecting"
        cmd_tx.send(BleShifterCommand::Disconnect).unwrap();
        let ev = tokio::time::timeout(Duration::from_secs(2), ev_rx.recv())
            .await
            .expect("receives idle event")
            .expect("channel open");
        match ev {
            BleShifterEvent::Status {
                state,
                device_name,
                error,
            } => {
                assert_eq!(state, "idle");
                assert!(device_name.is_none());
                assert!(error.is_none());
            }
            other => panic!("unexpected event: {:?}", other),
        }

        // Shutdown conclui imediatamente com confirmação via oneshot
        let (done_tx, done_rx) = oneshot::channel();
        cmd_tx.send(BleShifterCommand::Shutdown(done_tx)).unwrap();
        tokio::time::timeout(Duration::from_secs(2), done_rx)
            .await
            .expect("shutdown completes cleanly")
            .expect("oneshot resolved");
    }
}

/// Pacotes reais capturados de um Zwift Play (controle esquerdo) em 2026-12-14,
/// durante o teste de referência da fase 1 do plano de melhorias.
#[cfg(test)]
mod real_capture_tests {
    use super::*;

    /// Nenhum botão pressionado (máscara 0xFFFFFFFF, lógica invertida).
    const PLAY_IDLE: &[u8] = &[
        0x23, 0x08, 0xFF, 0xFF, 0xFF, 0xFF, 0x0F, 0x1A, 0x04, 0x08, 0x00, 0x10, 0x00, 0x1A, 0x04,
        0x08, 0x01, 0x10, 0x00, 0x1A, 0x04, 0x08, 0x02, 0x10, 0x00, 0x1A, 0x04, 0x08, 0x03, 0x10,
        0x00,
    ];
    /// Botão de troca do controle esquerdo (bit 0x100 em zero).
    const PLAY_LEFT_SHIFT: &[u8] = &[
        0x23, 0x08, 0xFF, 0xFD, 0xFF, 0xFF, 0x0F, 0x1A, 0x04, 0x08, 0x00, 0x10, 0x00, 0x1A, 0x04,
        0x08, 0x01, 0x10, 0x00, 0x1A, 0x04, 0x08, 0x02, 0x10, 0x00, 0x1A, 0x04, 0x08, 0x03, 0x10,
        0x00,
    ];
    /// Direcional para cima (bit 0x002 em zero).
    const PLAY_DPAD_UP: &[u8] = &[
        0x23, 0x08, 0xFD, 0xFF, 0xFF, 0xFF, 0x0F, 0x1A, 0x04, 0x08, 0x00, 0x10, 0x00, 0x1A, 0x04,
        0x08, 0x01, 0x10, 0x00, 0x1A, 0x04, 0x08, 0x02, 0x10, 0x00, 0x1A, 0x04, 0x08, 0x03, 0x10,
        0x00,
    ];
    /// Direcional para baixo (bit 0x008 em zero).
    const PLAY_DPAD_DOWN: &[u8] = &[
        0x23, 0x08, 0xF7, 0xFF, 0xFF, 0xFF, 0x0F, 0x1A, 0x04, 0x08, 0x00, 0x10, 0x00, 0x1A, 0x04,
        0x08, 0x01, 0x10, 0x00, 0x1A, 0x04, 0x08, 0x02, 0x10, 0x00, 0x1A, 0x04, 0x08, 0x03, 0x10,
        0x00,
    ];

    /// Mesmo pacote com só o bit `bit` em zero.
    fn play_with_bit_pressed(bit: u32) -> Vec<u8> {
        let mask = 0xFFFF_FFFFu32 & !bit;
        let mut out = vec![0x23, 0x08];
        crate::zwift_proto::encode_varint(mask as u64, &mut out);
        out.extend_from_slice(&PLAY_IDLE[7..]);
        out
    }

    #[test]
    fn idle_packet_presses_nothing() {
        assert_eq!(decode_button_press(PLAY_IDLE), Some((false, false)));
    }

    #[test]
    fn helper_rebuilds_real_captures() {
        assert_eq!(play_with_bit_pressed(0x100), PLAY_LEFT_SHIFT);
        assert_eq!(play_with_bit_pressed(0x002), PLAY_DPAD_UP);
        assert_eq!(play_with_bit_pressed(0x008), PLAY_DPAD_DOWN);
    }

    #[test]
    fn dpad_does_not_shift() {
        assert_eq!(decode_button_press(PLAY_DPAD_UP), Some((false, false)));
        assert_eq!(decode_button_press(PLAY_DPAD_DOWN), Some((false, false)));
    }

    #[test]
    fn keepalive_and_battery_packets_are_not_buttons() {
        assert_eq!(decode_button_press(&[0x15]), None);
        assert_eq!(decode_button_press(&[0x19, 0x10, 0x56]), None);
        assert_eq!(decode_button_press(&[]), None);
    }

    #[test]
    fn left_controller_shift_goes_down() {
        assert_eq!(decode_button_press(PLAY_LEFT_SHIFT), Some((false, true)));
    }

    /// Captura de 2026-12-15: troca do direito (0x1000) e Y (0x40) chegaram pelo
    /// mesmo controle que manda a troca do esquerdo.
    #[test]
    fn right_controller_shift_goes_up() {
        assert_eq!(decode_button_press(&play_with_bit_pressed(0x1000)), Some((true, false)));
        assert_eq!(decode_button_press(&play_with_bit_pressed(0x2000)), Some((true, false)));
        assert_eq!(decode_button_press(&play_with_bit_pressed(0x0200)), Some((false, true)));
        assert_eq!(decode_button_press(&play_with_bit_pressed(0x0040)), Some((false, false)));
    }

    #[test]
    fn malformed_play_masks_are_rejected() {
        assert_eq!(decode_button_press(&[0x23, 0x08, 0x00]), None);
        let mut big = vec![0x23, 0x08];
        crate::zwift_proto::encode_varint(1u64 << 33, &mut big);
        assert_eq!(decode_button_press(&big), None);
        assert_eq!(decode_button_press(&[0x23, 0x10, 0xFF, 0xFF, 0xFF, 0xFF, 0x0F]), None);
    }

    #[test]
    fn truncated_play_packets_do_not_panic() {
        for len in 0..PLAY_LEFT_SHIFT.len() {
            let _ = decode_button_press(&PLAY_LEFT_SHIFT[..len]);
        }
    }
}
