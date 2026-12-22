//! Listener BLE opcional (`btleplug` / WinRT) para parear um Zwift Play ou Zwift Click
//! diretamente no aplicativo (apenas para apps que não suportam o controle nativamente).
//!
//! Nota: Zwift Play / Click possuem apenas rádio BLE (1 conexão ativa por vez).
//! Quando estiver usando o Zwift, pareie o Zwift Play diretamente no Zwift (Controls)
//! para manter direção, freio, menus e HUD de marcha — o Zwift envia o GearRatio ao
//! TrainerShift automaticamente via Direct Connect.
//!
//! Este módulo só escaneia quando o usuário solicita explicitamente e faz cancelamento
//! cooperativo com `stop_scan()` + `unsubscribe()` + `disconnect()` para liberar o
//! Bluetooth imediatamente ao desconectar ou fechar o aplicativo.

use crate::ftms::{CHAR_ZWIFT_ASYNC, CHAR_ZWIFT_SYNC_RX, SVC_ZWIFT_CUSTOM, bt_uuid};
use crate::zwift_proto::{RIDE_ON, decode_varint, zigzag_decode};
use btleplug::api::{Central, Characteristic, Manager as _, Peripheral as _, ScanFilter, WriteType};
use btleplug::platform::{Manager, Peripheral};
use futures::StreamExt;
use serde::Serialize;
use std::future::Future;
use std::time::{Duration, Instant};
use tokio::sync::{mpsc, oneshot, watch};
use tracing::{debug, info, warn};
use uuid::Uuid;

const SVC_ZWIFT_FC82: Uuid = bt_uuid(0xFC82);
const CHAR_BATTERY_LEVEL: Uuid = bt_uuid(0x2A19);
const ZWIFT_MANUFACTURER_ID: u16 = 0x094A;

/// Limiar padrão de ativação dos paddles analógicos (escala típica -100..=100).
pub const ANALOG_PADDLE_THRESHOLD: i16 = 25;
/// Limiar de desativação (histerese) para evitar trepidação na borda do paddle.
pub const ANALOG_PADDLE_RELEASE_THRESHOLD: i16 = 15;

const BLE_OP_TIMEOUT: Duration = Duration::from_secs(2);
const BLE_CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
const SESSION_SHUTDOWN_TIMEOUT: Duration = Duration::from_secs(4);

/// Estado completo decodificado de um controle Zwift Play / Ride / Click.
///
/// Mantém todos os botões digitais (máscara active-low do pacote `0x23` ou botões
/// `+`/`-` do Click V1 `0x37`) e os 4 canais analógicos (`field 3` / `0x1A`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
pub struct ZwiftControllerState {
    // D-pad (controle esquerdo)
    pub dpad_left: bool,
    pub dpad_up: bool,
    pub dpad_right: bool,
    pub dpad_down: bool,
    // Botões de ação (controle direito)
    pub button_a: bool,
    pub button_b: bool,
    pub button_y: bool,
    pub button_z: bool,
    // Trocas de marcha (esquerda / direita)
    pub shift_up_left: bool,
    pub shift_down_left: bool,
    pub shift_up_right: bool,
    pub shift_down_right: bool,
    // Botões auxiliares (powerup / energia)
    pub powerup_left: bool,
    pub onoff_left: bool,
    pub powerup_right: bool,
    pub onoff_right: bool,
    // Paddles analógicos (Location 0..=3, escala típica -100..=100; 0 = repouso)
    pub analog_left: i16,
    pub analog_right: i16,
    pub analog_aux0: i16,
    pub analog_aux1: i16,
}

impl ZwiftControllerState {
    /// Convenção Zwift: paddles/botões de troca da direita sobem marcha.
    pub fn shift_up(&self) -> bool {
        self.shift_up_right || self.shift_down_right
    }

    /// Convenção Zwift: paddles/botões de troca da esquerda descem marcha.
    pub fn shift_down(&self) -> bool {
        self.shift_up_left || self.shift_down_left
    }

    /// Indica se qualquer botão digital ou paddle acima do limiar está ativo.
    pub fn any_active(&self) -> bool {
        self.dpad_left
            || self.dpad_up
            || self.dpad_right
            || self.dpad_down
            || self.button_a
            || self.button_b
            || self.button_y
            || self.button_z
            || self.shift_up_left
            || self.shift_down_left
            || self.shift_up_right
            || self.shift_down_right
            || self.powerup_left
            || self.onoff_left
            || self.powerup_right
            || self.onoff_right
            || self.analog_left.unsigned_abs() >= ANALOG_PADDLE_THRESHOLD as u16
            || self.analog_right.unsigned_abs() >= ANALOG_PADDLE_THRESHOLD as u16
            || self.analog_aux0.unsigned_abs() >= ANALOG_PADDLE_THRESHOLD as u16
            || self.analog_aux1.unsigned_abs() >= ANALOG_PADDLE_THRESHOLD as u16
    }
}

/// Direção lógica de um eixo analógico com histerese (evita oscilação na borda).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum AnalogDirection {
    #[default]
    Neutral,
    Positive,
    Negative,
}

/// Filtro de histerese para converter valores analógicos (`-100..=100`) em estados estáveis.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AnalogAxisHysteresis {
    engage: i16,
    release: i16,
    state: AnalogDirection,
}

impl Default for AnalogAxisHysteresis {
    fn default() -> Self {
        Self::new(ANALOG_PADDLE_THRESHOLD, ANALOG_PADDLE_RELEASE_THRESHOLD)
    }
}

impl AnalogAxisHysteresis {
    pub fn new(engage: i16, release: i16) -> Self {
        let engage = engage.max(1);
        let release = release.clamp(0, engage);
        Self {
            engage,
            release,
            state: AnalogDirection::Neutral,
        }
    }

    pub fn state(&self) -> AnalogDirection {
        self.state
    }

    pub fn update(&mut self, value: i16) -> AnalogDirection {
        self.state = match self.state {
            AnalogDirection::Neutral => {
                if value >= self.engage {
                    AnalogDirection::Positive
                } else if value <= -self.engage {
                    AnalogDirection::Negative
                } else {
                    AnalogDirection::Neutral
                }
            }
            AnalogDirection::Positive => {
                if value <= -self.engage {
                    AnalogDirection::Negative
                } else if value < self.release {
                    AnalogDirection::Neutral
                } else {
                    AnalogDirection::Positive
                }
            }
            AnalogDirection::Negative => {
                if value >= self.engage {
                    AnalogDirection::Positive
                } else if value > -self.release {
                    AnalogDirection::Neutral
                } else {
                    AnalogDirection::Negative
                }
            }
        };
        self.state
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BleShifterEvent {
    Status {
        state: String,
        device_name: Option<String>,
        error: Option<String>,
    },
    /// Nível de bateria lido via GATT Battery Service (`0x2A19`), 0..=100%.
    BatteryLevel(u8),
    /// Estado completo atualizado do controle Zwift Play / Ride / Click.
    ControllerState(ZwiftControllerState),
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
                    if let Some(ref session) = active_session
                        && !session.handle.is_finished() {
                            debug!("Ignorando Connect BLE duplicado (sessão já ativa)");
                            continue;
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
    if let Some(mut session) = active_session.take()
        && !session.handle.is_finished() {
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

    // Leitura opcional de bateria (Battery Service 0x2A19); nunca bloqueia a conexão se ausente.
    if let Some(battery_char) = chars.iter().find(|c| c.uuid == CHAR_BATTERY_LEVEL).cloned()
        && let Some(Ok(Ok(bytes))) = await_or_cancel(
            tokio::time::timeout(BLE_OP_TIMEOUT, peripheral.read(&battery_char)),
            &mut cancel_rx,
        )
        .await
        && let Some(&pct) = bytes.first()
        && pct <= 100
    {
        debug!("Bateria do controle BLE '{}': {}%", target_name, pct);
        let _ = event_tx.send(BleShifterEvent::BatteryLevel(pct));
    }

    if *cancel_rx.borrow() {
        cleanup_peripheral(&peripheral, Some(&async_char)).await;
        return Ok(SessionEnd::Cancelled);
    }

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

    let mut prev_state = ZwiftControllerState::default();
    let mut last_rx = Instant::now();
    let mut watchdog = tokio::time::interval(Duration::from_secs(10));
    watchdog.tick().await;

    loop {
        tokio::select! {
            biased;
            _ = wait_for_cancel(&mut cancel_rx) => {
                cleanup_peripheral(&peripheral, Some(&async_char)).await;
                return Ok(SessionEnd::Cancelled);
            }
            _ = watchdog.tick() => {
                // Zwift Play envia keepalive 0x15 a cada ~1-2s; em silêncio >= 15s, checa se
                // o link WinRT BLE caiu sem fechar o stream de notificações.
                if last_rx.elapsed() >= Duration::from_secs(15) {
                    match tokio::time::timeout(BLE_OP_TIMEOUT, peripheral.is_connected()).await {
                        Ok(Ok(false)) => {
                            warn!(
                                "Controle BLE '{}' desconectou silenciosamente (watchdog WinRT)",
                                target_name
                            );
                            break;
                        }
                        Ok(Err(err)) => {
                            debug!("Watchdog BLE is_connected erro: {}", err);
                        }
                        Err(_) => {
                            warn!("Timeout no watchdog BLE is_connected() para '{}'", target_name);
                        }
                        Ok(Ok(true)) => {}
                    }
                }
            }
            maybe_data = notifications.next() => {
                let Some(data) = maybe_data else {
                    break;
                };
                if data.uuid != CHAR_ZWIFT_ASYNC || data.value.is_empty() {
                    continue;
                }
                last_rx = Instant::now();
                debug!("BLE Zwift RX: {:02x?}", data.value);

                // Decodifica notificação completa de Zwift Click (opcode 0x37) ou Play/Ride (0x23)
                if let Some(ctrl_state) = decode_controller_state(&data.value) {
                    if ctrl_state != prev_state {
                        let _ = event_tx.send(BleShifterEvent::ControllerState(ctrl_state));
                    }
                    if ctrl_state.shift_up() && !prev_state.shift_up() {
                        let _ = event_tx.send(BleShifterEvent::ShiftUp);
                    }
                    if ctrl_state.shift_down() && !prev_state.shift_down() {
                        let _ = event_tx.send(BleShifterEvent::ShiftDown);
                    }
                    prev_state = ctrl_state;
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

/// Pula um campo protobuf desconhecido conforme o wire type.
fn skip_protobuf_field(buf: &[u8], pos: &mut usize, wire: u64) -> Option<()> {
    match wire {
        0 => {
            decode_varint(buf, pos)?;
            Some(())
        }
        1 => {
            if buf.len().saturating_sub(*pos) < 8 {
                return None;
            }
            *pos += 8;
            Some(())
        }
        2 => {
            let len = usize::try_from(decode_varint(buf, pos)?).ok()?;
            if buf.len().saturating_sub(*pos) < len {
                return None;
            }
            *pos += len;
            Some(())
        }
        5 => {
            if buf.len().saturating_sub(*pos) < 4 {
                return None;
            }
            *pos += 4;
            Some(())
        }
        _ => None,
    }
}

/// Decodifica uma mensagem `RideAnalogKeyPress { field 1: Location, field 2: sint32 AnalogValue }`
/// e também aceita o wrapper `RideAnalogKeyGroup { repeated field 1: RideAnalogKeyPress }`.
fn decode_analog_entry(sub: &[u8], state: &mut ZwiftControllerState) -> Option<()> {
    let mut pos = 0;
    let mut loc: Option<u64> = None;
    let mut val: Option<i16> = None;

    while pos < sub.len() {
        let tag = decode_varint(sub, &mut pos)?;
        let field = tag >> 3;
        let wire = tag & 0x07;
        match (field, wire) {
            (1, 0) => {
                loc = Some(decode_varint(sub, &mut pos)?);
            }
            (2, 0) => {
                let raw = decode_varint(sub, &mut pos)?;
                let signed = zigzag_decode(raw);
                val = Some(signed.clamp(i16::MIN as i64, i16::MAX as i64) as i16);
            }
            // Wrapper `RideAnalogKeyGroup`: field 1 (wire 2) contém submensagens `RideAnalogKeyPress`
            (1, 2) => {
                let len = usize::try_from(decode_varint(sub, &mut pos)?).ok()?;
                if sub.len().saturating_sub(pos) < len {
                    return None;
                }
                let nested = &sub[pos..pos + len];
                pos += len;
                decode_analog_entry(nested, state)?;
            }
            _ => {
                skip_protobuf_field(sub, &mut pos, wire)?;
            }
        }
    }

    if let (Some(l), Some(v)) = (loc, val) {
        match l {
            0 => state.analog_left = v,
            1 => state.analog_right = v,
            2 => state.analog_aux0 = v,
            3 => state.analog_aux1 = v,
            _ => {}
        }
    }

    Some(())
}

/// Decodifica o estado completo de botões e paddles analógicos em pacotes não-criptografados
/// de Zwift Click V1 (`0x37`) e Zwift Play / Ride / Click V2 (`0x23`).
pub fn decode_controller_state(data: &[u8]) -> Option<ZwiftControllerState> {
    let opcode = *data.first()?;
    let body = &data[1..];
    match opcode {
        // Zwift Click V1: 0x37 + protobuf { field 1 (plus): 0=pressed, 1=released; field 2 (minus): 0=pressed, 1=released }
        0x37 => {
            let mut pos = 0;
            let mut state = ZwiftControllerState::default();
            while pos < body.len() {
                let tag = decode_varint(body, &mut pos)?;
                let field = tag >> 3;
                let wire = tag & 0x07;
                if wire == 0 {
                    let val = decode_varint(body, &mut pos)?;
                    if field == 1 && val == 0 {
                        state.shift_up_right = true;
                    } else if field == 2 && val == 0 {
                        state.shift_up_left = true;
                    }
                } else {
                    break;
                }
            }
            Some(state)
        }
        // Zwift Play / Ride / Click V2 (0x23):
        // - field 1 (varint): máscara active-low de 32 bits (bit em zero = apertado)
        // - field 3 (len-delimited, repetido): RideAnalogKeyPress ou RideAnalogKeyGroup
        0x23 => {
            let mut pos = 0;
            let mut button_map: Option<u32> = None;
            let mut state = ZwiftControllerState::default();

            while pos < body.len() {
                let tag = decode_varint(body, &mut pos)?;
                let field = tag >> 3;
                let wire = tag & 0x07;
                match (field, wire) {
                    (1, 0) => {
                        let raw = decode_varint(body, &mut pos)?;
                        button_map = Some(u32::try_from(raw).ok()?);
                    }
                    (3, 2) => {
                        let len = usize::try_from(decode_varint(body, &mut pos)?).ok()?;
                        if body.len().saturating_sub(pos) < len {
                            return None;
                        }
                        let sub = &body[pos..pos + len];
                        pos += len;
                        decode_analog_entry(sub, &mut state)?;
                    }
                    _ => {
                        skip_protobuf_field(body, &mut pos, wire)?;
                    }
                }
            }

            let mask = button_map?;
            let pressed = !mask;
            if pressed == u32::MAX {
                return None; // máscara 0 = "tudo apertado": lixo
            }

            state.dpad_left = pressed & 0x0001 != 0;
            state.dpad_up = pressed & 0x0002 != 0;
            state.dpad_right = pressed & 0x0004 != 0;
            state.dpad_down = pressed & 0x0008 != 0;
            state.button_a = pressed & 0x0010 != 0;
            state.button_b = pressed & 0x0020 != 0;
            state.button_y = pressed & 0x0040 != 0;
            state.button_z = pressed & 0x0080 != 0;
            state.shift_up_left = pressed & 0x0100 != 0;
            state.shift_down_left = pressed & 0x0200 != 0;
            state.powerup_left = pressed & 0x0400 != 0;
            state.onoff_left = pressed & 0x0800 != 0;
            state.shift_up_right = pressed & 0x1000 != 0;
            state.shift_down_right = pressed & 0x2000 != 0;
            state.powerup_right = pressed & 0x4000 != 0;
            state.onoff_right = pressed & 0x8000 != 0;

            Some(state)
        }
        _ => None,
    }
}

/// Decodifica botões `+` / `-` (ou paddle direito/esquerdo) em pacotes não-criptografados
/// de Zwift Click (`0x37`) e Zwift Play/Click V2 (`0x23`).
#[cfg(test)]
fn decode_button_press(data: &[u8]) -> Option<(bool, bool)> {
    let state = decode_controller_state(data)?;
    Some((state.shift_up(), state.shift_down()))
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
        let mask = !bit;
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
            let _ = decode_controller_state(&PLAY_LEFT_SHIFT[..len]);
        }
    }

    /// Constrói um pacote `0x23` completo com máscara de botões e canais analógicos (`sint32` zigzag).
    fn build_play_packet(pressed_bits: u32, analogs: &[(u64, i64)]) -> Vec<u8> {
        let mask = !pressed_bits;
        let mut out = vec![0x23, 0x08];
        crate::zwift_proto::encode_varint(mask as u64, &mut out);
        for &(loc, val) in analogs {
            let mut sub = Vec::new();
            sub.push(0x08);
            crate::zwift_proto::encode_varint(loc, &mut sub);
            sub.push(0x10);
            crate::zwift_proto::encode_varint(crate::zwift_proto::zigzag_encode(val), &mut sub);
            out.push(0x1A);
            crate::zwift_proto::encode_varint(sub.len() as u64, &mut out);
            out.extend_from_slice(&sub);
        }
        out
    }

    #[test]
    fn decode_full_state_from_real_captures() {
        let idle = decode_controller_state(PLAY_IDLE).expect("idle decodes");
        assert_eq!(idle, ZwiftControllerState::default());
        assert!(!idle.any_active());

        let left_shift = decode_controller_state(PLAY_LEFT_SHIFT).expect("left shift decodes");
        assert!(left_shift.shift_up_left);
        assert!(left_shift.shift_down());
        assert!(!left_shift.shift_up());
        assert!(left_shift.any_active());

        let up = decode_controller_state(PLAY_DPAD_UP).expect("dpad up decodes");
        assert!(up.dpad_up);
        assert!(!up.dpad_down);
        assert!(!up.shift_up() && !up.shift_down());

        let down = decode_controller_state(PLAY_DPAD_DOWN).expect("dpad down decodes");
        assert!(down.dpad_down);
        assert!(!down.dpad_up);
    }

    #[test]
    fn decode_all_digital_buttons_and_combinations() {
        let pkt = build_play_packet(
            0x0001 | 0x0004 | 0x0010 | 0x0020 | 0x0040 | 0x0080 | 0x0400 | 0x0800 | 0x4000 | 0x8000,
            &[],
        );
        let st = decode_controller_state(&pkt).expect("combo decodes");
        assert!(st.dpad_left);
        assert!(!st.dpad_up);
        assert!(st.dpad_right);
        assert!(!st.dpad_down);
        assert!(st.button_a);
        assert!(st.button_b);
        assert!(st.button_y);
        assert!(st.button_z);
        assert!(st.powerup_left);
        assert!(st.onoff_left);
        assert!(st.powerup_right);
        assert!(st.onoff_right);
        assert!(!st.shift_up());
        assert!(!st.shift_down());
    }

    #[test]
    fn decode_analog_paddles_positive_and_negative_zigzag() {
        let pkt = build_play_packet(0x0010, &[(0, -80), (1, 65), (2, -30), (3, 100)]);
        let st = decode_controller_state(&pkt).expect("analog decodes");
        assert!(st.button_a);
        assert_eq!(st.analog_left, -80);
        assert_eq!(st.analog_right, 65);
        assert_eq!(st.analog_aux0, -30);
        assert_eq!(st.analog_aux1, 100);
        assert!(st.any_active());

        // Somente paddle abaixo do limiar não marca `any_active`
        let quiet = build_play_packet(0, &[(0, 10), (1, -24)]);
        let quiet_st = decode_controller_state(&quiet).expect("quiet decodes");
        assert_eq!(quiet_st.analog_left, 10);
        assert_eq!(quiet_st.analog_right, -24);
        assert!(!quiet_st.any_active());
    }

    #[test]
    fn decode_wrapped_analog_key_group() {
        // RideAnalogKeyGroup: field 3 -> { field 1 (0x0A): RideAnalogKeyPress, field 1 (0x0A): ... }
        let mut entry0 = vec![0x08, 0x00, 0x10];
        crate::zwift_proto::encode_varint(crate::zwift_proto::zigzag_encode(-55), &mut entry0);
        let mut entry1 = vec![0x08, 0x01, 0x10];
        crate::zwift_proto::encode_varint(crate::zwift_proto::zigzag_encode(72), &mut entry1);

        let mut group = Vec::new();
        group.push(0x0A);
        crate::zwift_proto::encode_varint(entry0.len() as u64, &mut group);
        group.extend_from_slice(&entry0);
        group.push(0x0A);
        crate::zwift_proto::encode_varint(entry1.len() as u64, &mut group);
        group.extend_from_slice(&entry1);

        let mut pkt = vec![0x23, 0x08];
        crate::zwift_proto::encode_varint(u32::MAX as u64, &mut pkt);
        pkt.push(0x1A);
        crate::zwift_proto::encode_varint(group.len() as u64, &mut pkt);
        pkt.extend_from_slice(&group);

        let st = decode_controller_state(&pkt).expect("wrapped group decodes");
        assert_eq!(st.analog_left, -55);
        assert_eq!(st.analog_right, 72);
    }

    #[test]
    fn malformed_analog_submessage_is_rejected() {
        // Submensagem 0x1A declara comprimento 20 mas só há 2 bytes
        let mut bad_len = vec![0x23, 0x08];
        crate::zwift_proto::encode_varint(u32::MAX as u64, &mut bad_len);
        bad_len.extend_from_slice(&[0x1A, 20, 0x08, 0x00]);
        assert_eq!(decode_controller_state(&bad_len), None);

        // Wire type inválido (3 = start group deprecated)
        let mut bad_wire = vec![0x23, 0x08];
        crate::zwift_proto::encode_varint(u32::MAX as u64, &mut bad_wire);
        bad_wire.push((4 << 3) | 3);
        assert_eq!(decode_controller_state(&bad_wire), None);
    }

    #[test]
    fn analog_hysteresis_prevents_boundary_chatter() {
        let mut axis = AnalogAxisHysteresis::default();
        assert_eq!(axis.state(), AnalogDirection::Neutral);
        assert_eq!(axis.update(24), AnalogDirection::Neutral);
        assert_eq!(axis.update(25), AnalogDirection::Positive);
        // Oscilação entre release (15) e engage (25) mantém estado ativo
        assert_eq!(axis.update(20), AnalogDirection::Positive);
        assert_eq!(axis.update(15), AnalogDirection::Positive);
        // Só solta abaixo do release threshold
        assert_eq!(axis.update(14), AnalogDirection::Neutral);
        // Lado negativo simétrico
        assert_eq!(axis.update(-24), AnalogDirection::Neutral);
        assert_eq!(axis.update(-25), AnalogDirection::Negative);
        assert_eq!(axis.update(-15), AnalogDirection::Negative);
        // Inversão direta sem travar
        assert_eq!(axis.update(30), AnalogDirection::Positive);
        assert_eq!(axis.update(-30), AnalogDirection::Negative);
        assert_eq!(axis.update(-10), AnalogDirection::Neutral);
    }
}
