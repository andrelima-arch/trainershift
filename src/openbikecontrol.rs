//! Servidor OpenBikeControl (mDNS `_openbikecontrol._tcp.local.` + TCP binário).
//!
//! Implementa o protocolo aberto OpenBikeControl (`OpenBikeControl/openbikecontrol-protocol`)
//! suportado nativamente pelo MyWhoosh (v5.7+) e outros apps de ciclismo indoor para
//! receber comandos de marcha virtual, direção, freio, navegação e câmera em tempo real.
//!
//! Mensagens binárias suportadas:
//! - `0x01` Button State (Dispositivo -> App): `[0x01, button_id_1, state_1, ...]`
//! - `0x02` Device Status (Dispositivo -> App, 3 bytes): `[0x02, battery, connected]`
//! - `0x03` Haptic Feedback (App -> Dispositivo, 4 bytes): `[0x03, pattern, intensity, duration]`
//! - `0x04` App Information (App -> Dispositivo, variável): versão, app_id, app_version, botões

use mdns_sd::{ServiceDaemon, ServiceInfo};
use serde::Serialize;
use std::net::SocketAddr;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{RwLock, broadcast, mpsc, oneshot};
use tracing::{debug, info, warn};

/// UUID principal do serviço OpenBikeControl (anunciado nos TXT records de mDNS).
pub const OBC_SERVICE_UUID: &str = "d273f680-d548-419d-b9d1-fa0472345229";
pub const OBC_PROTOCOL_VERSION: u8 = 0x01;

// Tipos de mensagem binária OpenBikeControl
pub const MSG_BUTTON_STATE: u8 = 0x01;
pub const MSG_DEVICE_STATUS: u8 = 0x02;
pub const MSG_HAPTIC_FEEDBACK: u8 = 0x03;
pub const MSG_APP_INFO: u8 = 0x04;

/// Valor especial de bateria quando desconhecida / não disponível.
pub const BATTERY_UNKNOWN: u8 = 0xFF;

/// Limite máximo do buffer de recepção TCP para proteção contra streams malformados.
const MAX_RX_BUFFER_BYTES: usize = 4096;
/// Intervalo de heartbeat periódico `0x02` (spec OpenBikeControl recomenda 30–60 s).
pub const OBC_STATUS_HEARTBEAT_INTERVAL: Duration = Duration::from_secs(20);
const OBC_WRITE_TIMEOUT: Duration = Duration::from_secs(3);

/// IDs padronizados de botões no protocolo OpenBikeControl.
pub mod button_id {
    // Marchas (0x01 - 0x0F)
    pub const SHIFT_UP: u8 = 0x01;
    pub const SHIFT_DOWN: u8 = 0x02;
    pub const GEAR_SET: u8 = 0x03;
    pub const CHAINRING_SET: u8 = 0x04;
    pub const CASSETTE_SET: u8 = 0x05;

    // Navegação / Direção / Freio (0x10 - 0x1F)
    pub const NAV_UP: u8 = 0x10;
    pub const NAV_DOWN: u8 = 0x11;
    pub const NAV_LEFT: u8 = 0x12;
    pub const NAV_RIGHT: u8 = 0x13;
    pub const SELECT: u8 = 0x14;
    pub const BACK: u8 = 0x15;
    pub const STEER_LEFT: u8 = 0x18;
    pub const STEER_RIGHT: u8 = 0x19;
    pub const BRAKE: u8 = 0x1A;
    pub const STEER_ANGLE: u8 = 0x1B;

    // Social (0x20 - 0x2F)
    pub const EMOTE: u8 = 0x20;
    pub const PUSH_TO_TALK: u8 = 0x21;
    pub const SCREENSHOT: u8 = 0x22;

    // Treino (0x30 - 0x3F)
    pub const DIFFICULTY: u8 = 0x30;
    pub const SKIP_INTERVAL: u8 = 0x31;
    pub const PAUSE: u8 = 0x32;
    pub const LAP: u8 = 0x33;
    pub const CRUISE_CONTROL: u8 = 0x3C;

    // Câmera / UI (0x40 - 0x4F)
    pub const CAMERA_VIEW: u8 = 0x40;
    pub const HUD_TOGGLE: u8 = 0x41;
    pub const MAP_TOGGLE: u8 = 0x42;
    pub const SPECTATE: u8 = 0x43;

    /// Nome legível curto para logs e UI.
    pub fn display_name(id: u8) -> &'static str {
        match id {
            SHIFT_UP => "Shift Up",
            SHIFT_DOWN => "Shift Down",
            GEAR_SET => "Gear Set",
            CHAINRING_SET => "Chainring",
            CASSETTE_SET => "Cassette",
            NAV_UP => "Up",
            NAV_DOWN => "Down",
            NAV_LEFT => "Left",
            NAV_RIGHT => "Right",
            SELECT => "Select",
            BACK => "Back",
            STEER_LEFT => "Steer Left",
            STEER_RIGHT => "Steer Right",
            BRAKE => "Brake",
            STEER_ANGLE => "Steer Angle",
            EMOTE => "Emote",
            PUSH_TO_TALK => "Push to Talk",
            SCREENSHOT => "Screenshot",
            DIFFICULTY => "Difficulty",
            SKIP_INTERVAL => "Skip Interval",
            PAUSE => "Pause",
            LAP => "Lap",
            CRUISE_CONTROL => "Cruise Control",
            CAMERA_VIEW => "Camera",
            HUD_TOGGLE => "HUD",
            MAP_TOGGLE => "Map",
            SPECTATE => "Spectate",
            _ => "Custom",
        }
    }
}

/// Estado de um botão ou eixo analógico para envio na mensagem `0x01`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ButtonStateUpdate {
    pub button_id: u8,
    /// `0x00` = solto, `0x01` = pressionado, `0x02..=0xFF` = valor analógico.
    pub state: u8,
}

impl ButtonStateUpdate {
    pub const fn digital(button_id: u8, pressed: bool) -> Self {
        Self {
            button_id,
            state: if pressed { 0x01 } else { 0x00 },
        }
    }

    /// Converte uma intensidade analógica `0..=100` para o intervalo OpenBikeControl
    /// (`0x00` = solto, `0x02..=0xFF` = proporcional).
    pub fn analog_percent(button_id: u8, percent: u8) -> Self {
        if percent == 0 {
            Self {
                button_id,
                state: 0x00,
            }
        } else {
            let clamped = percent.min(100) as u16;
            let mapped = 2 + ((clamped * 253 + 50) / 100).min(253);
            Self {
                button_id,
                state: mapped as u8,
            }
        }
    }
}

/// Estado do dispositivo enviado em `0x02` (Device Status).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ObcDeviceStatus {
    /// Nível de bateria `0..=100`, ou `None` (`0xFF` no fio).
    pub battery_pct: Option<u8>,
    /// `true` quando o controle físico (ex.: Zwift Play) está conectado e pronto.
    pub connected: bool,
}

/// Informações do app conectado recebidas na mensagem `0x04` (App Information).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ObcAppInfo {
    pub version: u8,
    pub app_id: String,
    pub app_version: String,
    /// Lista de IDs de botão suportados; vazio (`button_count == 0`) significa todos suportados.
    pub supported_buttons: Vec<u8>,
}

/// Comando de feedback tátil recebido na mensagem `0x03` (Haptic Feedback).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ObcHapticFeedback {
    pub pattern: u8,
    pub intensity: u8,
    pub duration_10ms: u8,
}

/// Mensagem recebida do app (MyWhoosh) pelo stream TCP.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ObcInboundMessage {
    HapticFeedback(ObcHapticFeedback),
    AppInfo(ObcAppInfo),
}

/// Frame binário pronto para broadcast a todos os clientes OpenBikeControl conectados.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ObcOutboundFrame(pub Vec<u8>);

/// Eventos emitidos pelo servidor OpenBikeControl para o motor MyWhoosh.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ObcEvent {
    ClientConnected {
        client_id: u64,
        addr: SocketAddr,
    },
    ClientDisconnected {
        client_id: u64,
    },
    AppInfoReceived {
        client_id: u64,
        info: ObcAppInfo,
    },
    HapticFeedback {
        client_id: u64,
        haptic: ObcHapticFeedback,
    },
}

/// Codifica mensagem `0x01` (Button State). Retorna `None` se `updates` estiver vazio.
pub fn encode_button_state(updates: &[ButtonStateUpdate]) -> Option<Vec<u8>> {
    if updates.is_empty() {
        return None;
    }
    let mut out = Vec::with_capacity(1 + updates.len() * 2);
    out.push(MSG_BUTTON_STATE);
    for u in updates {
        out.push(u.button_id);
        out.push(u.state);
    }
    Some(out)
}

/// Codifica mensagem `0x02` (Device Status — sempre 3 bytes).
pub fn encode_device_status(status: ObcDeviceStatus) -> [u8; 3] {
    let battery = match status.battery_pct {
        Some(pct) if pct <= 100 => pct,
        _ => BATTERY_UNKNOWN,
    };
    let connected = if status.connected { 0x01 } else { 0x00 };
    [MSG_DEVICE_STATUS, battery, connected]
}

/// Codifica mensagem `0x04` (App Information) — útil em testes de integração e clientes simulados.
pub fn encode_app_info(info: &ObcAppInfo) -> Vec<u8> {
    let id_bytes = info.app_id.as_bytes();
    let id_len = id_bytes.len().min(u8::MAX as usize);
    let ver_bytes = info.app_version.as_bytes();
    let ver_len = ver_bytes.len().min(u8::MAX as usize);
    let btn_count = info.supported_buttons.len().min(u8::MAX as usize);

    let mut out = Vec::with_capacity(5 + id_len + ver_len + btn_count);
    out.push(MSG_APP_INFO);
    out.push(info.version);
    out.push(id_len as u8);
    out.extend_from_slice(&id_bytes[..id_len]);
    out.push(ver_len as u8);
    out.extend_from_slice(&ver_bytes[..ver_len]);
    out.push(btn_count as u8);
    out.extend_from_slice(&info.supported_buttons[..btn_count]);
    out
}

/// Parser incremental de stream TCP para mensagens App → Dispositivo (`0x03` e `0x04`).
///
/// Resiliente a fragmentação arbitrária (até 1 byte por leitura), múltiplos frames
/// concatenados e bytes desconhecidos no início do stream.
#[derive(Debug, Default)]
pub struct ObcStreamParser {
    buf: Vec<u8>,
}

impl ObcStreamParser {
    pub fn new() -> Self {
        Self { buf: Vec::new() }
    }

    /// Alimenta bytes recebidos do socket TCP e retorna todas as mensagens completas decodificadas.
    pub fn feed(&mut self, chunk: &[u8]) -> Vec<ObcInboundMessage> {
        if chunk.is_empty() {
            return Vec::new();
        }
        if self.buf.len().saturating_add(chunk.len()) > MAX_RX_BUFFER_BYTES {
            warn!(
                "Buffer OpenBikeControl excedeu {} bytes; descartando dados pendentes",
                MAX_RX_BUFFER_BYTES
            );
            self.buf.clear();
            let start = chunk.len().saturating_sub(MAX_RX_BUFFER_BYTES);
            self.buf.extend_from_slice(&chunk[start..]);
        } else {
            self.buf.extend_from_slice(chunk);
        }

        let mut out = Vec::new();
        while let Some(&msg_type) = self.buf.first() {
            match msg_type {
                MSG_HAPTIC_FEEDBACK => {
                    if self.buf.len() < 4 {
                        break;
                    }
                    let haptic = ObcHapticFeedback {
                        pattern: self.buf[1],
                        intensity: self.buf[2],
                        duration_10ms: self.buf[3],
                    };
                    self.buf.drain(..4);
                    out.push(ObcInboundMessage::HapticFeedback(haptic));
                }
                MSG_APP_INFO => {
                    // [0x04][ver][id_len][id...][ver_len][ver...][btn_count][btns...]
                    if self.buf.len() < 3 {
                        break;
                    }
                    let version = self.buf[1];
                    let id_len = self.buf[2] as usize;
                    let ver_len_pos = 3 + id_len;
                    if self.buf.len() <= ver_len_pos {
                        break;
                    }
                    let ver_len = self.buf[ver_len_pos] as usize;
                    let btn_count_pos = ver_len_pos + 1 + ver_len;
                    if self.buf.len() <= btn_count_pos {
                        break;
                    }
                    let btn_count = self.buf[btn_count_pos] as usize;
                    let total_len = btn_count_pos + 1 + btn_count;
                    if self.buf.len() < total_len {
                        break;
                    }

                    let app_id = String::from_utf8_lossy(&self.buf[3..3 + id_len]).into_owned();
                    let app_version = String::from_utf8_lossy(
                        &self.buf[ver_len_pos + 1..ver_len_pos + 1 + ver_len],
                    )
                    .into_owned();
                    let supported_buttons = self.buf[btn_count_pos + 1..total_len].to_vec();
                    self.buf.drain(..total_len);

                    out.push(ObcInboundMessage::AppInfo(ObcAppInfo {
                        version,
                        app_id,
                        app_version,
                        supported_buttons,
                    }));
                }
                other => {
                    debug!(
                        "OpenBikeControl: descartando byte desconhecido 0x{:02X} no stream RX",
                        other
                    );
                    self.buf.drain(..1);
                }
            }
        }
        out
    }

    pub fn buffered_len(&self) -> usize {
        self.buf.len()
    }
}

#[allow(dead_code)]
enum ObcMdnsAdvertiser {
    #[cfg(target_os = "windows")]
    Bonjour(crate::bonjour_win::BonjourRegistration),
    MdnsSd(ServiceDaemon),
}

/// Handle do servidor OpenBikeControl.
///
/// Descartá-lo encerra o listener TCP, fecha clientes conectados e desregistra o mDNS.
pub struct OpenBikeControlHandle {
    pub port: u16,
    pub advertised_name: String,
    pub mdns_backend: Option<&'static str>,
    _listener_shutdown: oneshot::Sender<()>,
    clients_shutdown: broadcast::Sender<()>,
    reannounce_tx: mpsc::UnboundedSender<()>,
}

impl OpenBikeControlHandle {
    /// Força um ciclo de despedida (`TTL=0`) + novo anúncio mDNS para que clientes
    /// (ex.: MyWhoosh) voltem a listar o controle imediatamente após desconectar.
    pub fn reannounce_mdns(&self) {
        let _ = self.reannounce_tx.send(());
    }
}

impl Drop for OpenBikeControlHandle {
    fn drop(&mut self) {
        let _ = self.clients_shutdown.send(());
    }
}

/// Inicia o servidor OpenBikeControl (TCP + anúncio mDNS `_openbikecontrol._tcp`).
pub async fn start_openbikecontrol_server(
    advertised_name: String,
    event_tx: mpsc::UnboundedSender<ObcEvent>,
    outbound_tx: broadcast::Sender<ObcOutboundFrame>,
    current_status: Arc<RwLock<ObcDeviceStatus>>,
    enable_mdns: bool,
) -> anyhow::Result<OpenBikeControlHandle> {
    let listener = TcpListener::bind(("0.0.0.0", 0)).await?;
    let port = listener.local_addr()?.port();

    let (mut mdns, mdns_backend) = if enable_mdns {
        match register_obc_mdns(&advertised_name, port) {
            Ok((adv, backend)) => {
                info!(
                    "OpenBikeControl mDNS ativo ({}): '{}' em _openbikecontrol._tcp.local. porta {}",
                    backend, advertised_name, port
                );
                (Some(adv), Some(backend))
            }
            Err(err) => {
                warn!(
                    "Falha ao registrar mDNS OpenBikeControl (TCP continua ativo na porta {}): {}",
                    port, err
                );
                (None, None)
            }
        }
    } else {
        (None, None)
    };

    let next_client_id = Arc::new(AtomicU64::new(1));
    let active_clients = Arc::new(AtomicUsize::new(0));
    let (listener_shutdown_tx, mut listener_shutdown_rx) = oneshot::channel::<()>();
    let (clients_shutdown_tx, _) = broadcast::channel::<()>(4);
    let (reannounce_tx, mut reannounce_rx) = mpsc::unbounded_channel::<()>();
    let clients_shutdown_loop = clients_shutdown_tx.clone();
    let reannounce_loop_tx = reannounce_tx.clone();
    let adv_name_loop = advertised_name.clone();

    tokio::spawn(async move {
        loop {
            tokio::select! {
                biased;
                _ = &mut listener_shutdown_rx => {
                    drop(mdns);
                    info!("Servidor OpenBikeControl encerrado (porta {} liberada)", port);
                    break;
                }
                Some(()) = reannounce_rx.recv() => {
                    while reannounce_rx.try_recv().is_ok() {}
                    if !enable_mdns || active_clients.load(Ordering::Relaxed) > 0 {
                        continue;
                    }
                    // Desregistra primeiro (goodbye TTL=0) para o Bonjour emitir novo evento Add ao MyWhoosh
                    mdns = None;
                    let cancelled = tokio::select! {
                        biased;
                        _ = &mut listener_shutdown_rx => true,
                        _ = tokio::time::sleep(Duration::from_millis(250)) => false,
                    };
                    if cancelled {
                        info!("Servidor OpenBikeControl encerrado (porta {} liberada)", port);
                        break;
                    }
                    if active_clients.load(Ordering::Relaxed) == 0 {
                        match register_obc_mdns(&adv_name_loop, port) {
                            Ok((adv, backend)) => {
                                mdns = Some(adv);
                                info!(
                                    "OpenBikeControl mDNS reanunciado ({}): '{}' porta {}",
                                    backend, adv_name_loop, port
                                );
                            }
                            Err(err) => {
                                warn!("Falha ao reanunciar mDNS OpenBikeControl: {}", err);
                            }
                        }
                    }
                }
                res = listener.accept() => {
                    match res {
                        Ok((stream, addr)) => {
                            let client_id = next_client_id.fetch_add(1, Ordering::Relaxed);
                            active_clients.fetch_add(1, Ordering::Relaxed);
                            info!("OpenBikeControl cliente #{} conectado de {}", client_id, addr);
                            let _ = stream.set_nodelay(true);
                            let _ = event_tx.send(ObcEvent::ClientConnected { client_id, addr });
                            let ev_tx = event_tx.clone();
                            let out_rx = outbound_tx.subscribe();
                            let status_ref = Arc::clone(&current_status);
                            let shutdown_rx = clients_shutdown_loop.subscribe();
                            let active_ref = Arc::clone(&active_clients);
                            let reann_tx = reannounce_loop_tx.clone();

                            tokio::spawn(async move {
                                let _disconnect = ClientDisconnectGuard {
                                    client_id,
                                    addr,
                                    event_tx: ev_tx.clone(),
                                    active_clients: active_ref,
                                    reannounce_tx: reann_tx,
                                };
                                handle_client(
                                    client_id,
                                    stream,
                                    ev_tx,
                                    out_rx,
                                    status_ref,
                                    shutdown_rx,
                                )
                                .await;
                            });
                        }
                        Err(err) => {
                            warn!("Erro ao aceitar conexão OpenBikeControl: {}", err);
                            tokio::time::sleep(Duration::from_millis(200)).await;
                        }
                    }
                }
            }
        }
    });

    Ok(OpenBikeControlHandle {
        port,
        advertised_name,
        mdns_backend,
        _listener_shutdown: listener_shutdown_tx,
        clients_shutdown: clients_shutdown_tx,
        reannounce_tx,
    })
}

fn register_obc_mdns(
    instance_name: &str,
    port: u16,
) -> anyhow::Result<(ObcMdnsAdvertiser, &'static str)> {
    let id = stable_device_id(instance_name);
    let props = [
        ("version", "1"),
        ("id", id.as_str()),
        ("name", instance_name),
        ("service-uuids", OBC_SERVICE_UUID),
        ("manufacturer", "TrainerShift"),
        ("model", "ZwiftPlayBridge"),
    ];

    #[cfg(target_os = "windows")]
    {
        match crate::bonjour_win::BonjourRegistration::register(
            instance_name,
            "_openbikecontrol._tcp",
            port,
            &props,
        ) {
            Ok(reg) => return Ok((ObcMdnsAdvertiser::Bonjour(reg), "Bonjour/dnssd.dll")),
            Err(err) => {
                debug!(
                    "Bonjour/dnssd.dll indisponível para OpenBikeControl ({}), usando mdns-sd...",
                    err
                );
            }
        }
    }

    let mdns = ServiceDaemon::new()?;
    let service_type = "_openbikecontrol._tcp.local.";
    let host_label: String = instance_name
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect();
    let trimmed_host = host_label.trim_matches('-');
    let host_name = if trimmed_host.is_empty() {
        "trainershift-obc.local.".to_string()
    } else {
        format!("{}-obc.local.", trimmed_host)
    };

    let ip = local_ip_address::local_ip()
        .map(|ip| ip.to_string())
        .unwrap_or_else(|_| "127.0.0.1".to_string());

    let service_info = ServiceInfo::new(
        service_type,
        instance_name,
        &host_name,
        &ip,
        port,
        &props[..],
    )?
    .enable_addr_auto();

    mdns.register(service_info)?;
    Ok((ObcMdnsAdvertiser::MdnsSd(mdns), "mdns-sd"))
}

// O prefixo antigo faz parte do ID que o MyWhoosh já conhece; trocar exigiria parear de novo.
fn stable_device_id(instance_name: &str) -> String {
    let mut hash: u32 = 0x811C_9DC5;
    for b in instance_name.as_bytes() {
        hash ^= *b as u32;
        hash = hash.wrapping_mul(0x0100_0193);
    }
    format!("zwiftant-{:08x}", hash)
}

struct ClientDisconnectGuard {
    client_id: u64,
    addr: SocketAddr,
    event_tx: mpsc::UnboundedSender<ObcEvent>,
    active_clients: Arc<AtomicUsize>,
    reannounce_tx: mpsc::UnboundedSender<()>,
}

impl Drop for ClientDisconnectGuard {
    fn drop(&mut self) {
        let prev = self.active_clients.fetch_sub(1, Ordering::Relaxed);
        if prev == 1 {
            let _ = self.reannounce_tx.send(());
        }
        let _ = self.event_tx.send(ObcEvent::ClientDisconnected {
            client_id: self.client_id,
        });
        if std::thread::panicking() {
            warn!(
                "OpenBikeControl cliente #{} encerrado por pânico: {}",
                self.client_id, self.addr
            );
        } else {
            info!(
                "OpenBikeControl cliente #{} desconectado ({})",
                self.client_id, self.addr
            );
        }
    }
}

async fn write_frame_with_timeout(stream: &mut TcpStream, bytes: &[u8]) -> bool {
    matches!(
        tokio::time::timeout(OBC_WRITE_TIMEOUT, stream.write_all(bytes)).await,
        Ok(Ok(()))
    )
}

async fn handle_client(
    client_id: u64,
    mut stream: TcpStream,
    event_tx: mpsc::UnboundedSender<ObcEvent>,
    mut outbound_rx: broadcast::Receiver<ObcOutboundFrame>,
    current_status: Arc<RwLock<ObcDeviceStatus>>,
    mut shutdown_rx: broadcast::Receiver<()>,
) {
    // Envia status inicial (0x02) com connected=0x01: a ponte OpenBikeControl está ativa e pronta
    // mesmo que o Zwift Play BLE seja acordado segundos depois pelo ciclista.
    let initial = *current_status.read().await;
    let init_bytes = encode_device_status(ObcDeviceStatus {
        battery_pct: initial.battery_pct,
        connected: true,
    });
    if !write_frame_with_timeout(&mut stream, &init_bytes).await {
        return;
    }

    let mut parser = ObcStreamParser::new();
    let mut rx_buf = [0u8; 512];
    let mut heartbeat = tokio::time::interval_at(
        tokio::time::Instant::now() + OBC_STATUS_HEARTBEAT_INTERVAL,
        OBC_STATUS_HEARTBEAT_INTERVAL,
    );

    loop {
        tokio::select! {
            biased;
            _ = shutdown_rx.recv() => {
                let _ = stream.shutdown().await;
                break;
            }
            _ = heartbeat.tick() => {
                let st = *current_status.read().await;
                let hb_bytes = encode_device_status(ObcDeviceStatus {
                    battery_pct: st.battery_pct,
                    connected: true,
                });
                if !write_frame_with_timeout(&mut stream, &hb_bytes).await {
                    debug!("OpenBikeControl cliente #{} falhou no heartbeat TCP", client_id);
                    break;
                }
            }
            read_res = stream.read(&mut rx_buf) => {
                match read_res {
                    Ok(0) => break,
                    Ok(n) => {
                        for msg in parser.feed(&rx_buf[..n]) {
                            match msg {
                                ObcInboundMessage::AppInfo(info) => {
                                    let _ = event_tx.send(ObcEvent::AppInfoReceived { client_id, info });
                                }
                                ObcInboundMessage::HapticFeedback(haptic) => {
                                    let _ = event_tx.send(ObcEvent::HapticFeedback { client_id, haptic });
                                }
                            }
                        }
                    }
                    Err(err) => {
                        debug!("OpenBikeControl cliente #{} erro leitura: {}", client_id, err);
                        break;
                    }
                }
            }
            out_res = outbound_rx.recv() => {
                match out_res {
                    Ok(ObcOutboundFrame(bytes)) => {
                        if !bytes.is_empty() && !write_frame_with_timeout(&mut stream, &bytes).await {
                            break;
                        }
                    }
                    Err(broadcast::error::RecvError::Lagged(skipped)) => {
                        debug!(
                            "OpenBikeControl cliente #{} pulou {} frames atrasados",
                            client_id, skipped
                        );
                    }
                    Err(broadcast::error::RecvError::Closed) => break,
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    #[test]
    fn encode_button_state_single_multiple_and_empty() {
        assert_eq!(encode_button_state(&[]), None);

        let single = encode_button_state(&[ButtonStateUpdate::digital(button_id::SHIFT_UP, true)])
            .expect("encodes single");
        assert_eq!(single, vec![0x01, 0x01, 0x01]);

        let multi = encode_button_state(&[
            ButtonStateUpdate::digital(button_id::SHIFT_UP, true),
            ButtonStateUpdate::digital(button_id::SHIFT_DOWN, false),
            ButtonStateUpdate::analog_percent(button_id::BRAKE, 100),
        ])
        .expect("encodes multiple");
        assert_eq!(multi, vec![0x01, 0x01, 0x01, 0x02, 0x00, 0x1A, 0xFF]);
    }

    #[test]
    fn analog_percent_maps_zero_to_released_and_nonzero_to_analog_range() {
        assert_eq!(ButtonStateUpdate::analog_percent(button_id::BRAKE, 0).state, 0x00);
        let low = ButtonStateUpdate::analog_percent(button_id::BRAKE, 1).state;
        assert!(low >= 0x02);
        let mid = ButtonStateUpdate::analog_percent(button_id::BRAKE, 50).state;
        assert!(mid > low && mid < 0xFF);
        assert_eq!(ButtonStateUpdate::analog_percent(button_id::BRAKE, 100).state, 0xFF);
        // Acima de 100 satura em 0xFF
        assert_eq!(ButtonStateUpdate::analog_percent(button_id::BRAKE, 250).state, 0xFF);
    }

    #[test]
    fn encode_device_status_handles_valid_and_unknown_battery() {
        assert_eq!(
            encode_device_status(ObcDeviceStatus {
                battery_pct: Some(85),
                connected: true
            }),
            [0x02, 85, 0x01]
        );
        assert_eq!(
            encode_device_status(ObcDeviceStatus {
                battery_pct: None,
                connected: false
            }),
            [0x02, 0xFF, 0x00]
        );
        assert_eq!(
            encode_device_status(ObcDeviceStatus {
                battery_pct: Some(150),
                connected: true
            }),
            [0x02, 0xFF, 0x01]
        );
    }

    #[test]
    fn stream_parser_handles_byte_by_byte_fragmentation_and_concatenation() {
        let app_info = ObcAppInfo {
            version: 1,
            app_id: "mywhoosh".into(),
            app_version: "5.7.2".into(),
            supported_buttons: vec![
                button_id::SHIFT_UP,
                button_id::SHIFT_DOWN,
                button_id::STEER_LEFT,
                button_id::STEER_RIGHT,
            ],
        };
        let mut wire = encode_app_info(&app_info);
        wire.extend_from_slice(&[0x03, 0x02, 0x80, 0x0A]);
        // Adiciona lixo desconhecido entre mensagens para testar resync
        wire.extend_from_slice(&[0x99, 0xFE]);
        let app_info_all = ObcAppInfo {
            version: 1,
            app_id: "tpv".into(),
            app_version: "1.0".into(),
            supported_buttons: vec![],
        };
        wire.extend_from_slice(&encode_app_info(&app_info_all));

        let mut parser = ObcStreamParser::new();
        let mut decoded = Vec::new();
        for b in wire {
            decoded.extend(parser.feed(&[b]));
        }

        assert_eq!(parser.buffered_len(), 0);
        assert_eq!(
            decoded,
            vec![
                ObcInboundMessage::AppInfo(app_info),
                ObcInboundMessage::HapticFeedback(ObcHapticFeedback {
                    pattern: 0x02,
                    intensity: 0x80,
                    duration_10ms: 0x0A,
                }),
                ObcInboundMessage::AppInfo(app_info_all),
            ]
        );
    }

    #[test]
    fn stream_parser_bounds_memory_on_oversized_garbage() {
        let mut parser = ObcStreamParser::new();
        // Simula cabeçalho 0x04 com muitos bytes + sobrecarga acima de MAX_RX_BUFFER_BYTES
        let big = vec![0x77; MAX_RX_BUFFER_BYTES * 2];
        let msgs = parser.feed(&big);
        assert!(msgs.is_empty());
        assert!(parser.buffered_len() <= MAX_RX_BUFFER_BYTES);
    }

    proptest! {
        #[test]
        fn stream_parser_never_panics_on_arbitrary_bytes(data in proptest::collection::vec(any::<u8>(), 0..512)) {
            let mut parser = ObcStreamParser::new();
            let _ = parser.feed(&data);
            prop_assert!(parser.buffered_len() <= MAX_RX_BUFFER_BYTES);
        }
    }

    #[tokio::test]
    async fn tcp_loopback_handshake_button_delivery_and_clean_shutdown() {
        let (ev_tx, mut ev_rx) = mpsc::unbounded_channel();
        let (out_tx, _) = broadcast::channel(32);
        let status = Arc::new(RwLock::new(ObcDeviceStatus {
            battery_pct: Some(92),
            connected: true,
        }));

        let handle = start_openbikecontrol_server(
            "TrainerShift Play Test".into(),
            ev_tx,
            out_tx.clone(),
            status,
            false,
        )
        .await
        .expect("server starts");

        let mut client = TcpStream::connect(("127.0.0.1", handle.port))
            .await
            .expect("client connects");

        // 1. Cliente recebe 0x02 Device Status inicial automaticamente
        let mut init_buf = [0u8; 3];
        tokio::time::timeout(Duration::from_secs(2), client.read_exact(&mut init_buf))
            .await
            .expect("reads init status")
            .expect("exact 3 bytes");
        assert_eq!(init_buf, [0x02, 92, 0x01]);

        // 2. Servidor emitiu ClientConnected
        let ev1 = tokio::time::timeout(Duration::from_secs(2), ev_rx.recv())
            .await
            .expect("event arrives")
            .expect("channel open");
        let client_id = match ev1 {
            ObcEvent::ClientConnected { client_id, .. } => client_id,
            other => panic!("unexpected event: {:?}", other),
        };

        // 3. Cliente (MyWhoosh) envia 0x04 AppInfo
        let mywhoosh_info = ObcAppInfo {
            version: 1,
            app_id: "mywhoosh".into(),
            app_version: "5.7.0".into(),
            supported_buttons: vec![button_id::SHIFT_UP, button_id::SHIFT_DOWN],
        };
        client
            .write_all(&encode_app_info(&mywhoosh_info))
            .await
            .expect("writes app info");

        let ev2 = tokio::time::timeout(Duration::from_secs(2), ev_rx.recv())
            .await
            .expect("app info event")
            .expect("channel open");
        assert_eq!(
            ev2,
            ObcEvent::AppInfoReceived {
                client_id,
                info: mywhoosh_info,
            }
        );

        // 4. Servidor envia Button State (Shift Up pressionado)
        let frame = encode_button_state(&[ButtonStateUpdate::digital(button_id::SHIFT_UP, true)])
            .unwrap();
        let _ = out_tx.send(ObcOutboundFrame(frame.clone()));

        let mut rx_btn = [0u8; 3];
        tokio::time::timeout(Duration::from_secs(2), client.read_exact(&mut rx_btn))
            .await
            .expect("reads button frame")
            .expect("3 bytes");
        assert_eq!(rx_btn.as_slice(), frame.as_slice());

        // 5. Descartar o handle fecha a conexão ativa e libera a porta
        let port = handle.port;
        drop(handle);

        let mut eof_buf = [0u8; 4];
        let eof = tokio::time::timeout(Duration::from_secs(2), client.read(&mut eof_buf))
            .await
            .expect("client sees EOF on shutdown");
        assert!(matches!(eof, Ok(0) | Err(_)));

        let ev3 = tokio::time::timeout(Duration::from_secs(2), ev_rx.recv())
            .await
            .expect("disconnect event")
            .expect("channel open");
        assert_eq!(ev3, ObcEvent::ClientDisconnected { client_id });

        // Nova tentativa de conexão na porta antiga deve falhar
        tokio::time::sleep(Duration::from_millis(50)).await;
        assert!(TcpStream::connect(("127.0.0.1", port)).await.is_err());
    }

    #[tokio::test]
    async fn client_can_reconnect_after_disconnect_and_reannounce_trigger() {
        let (ev_tx, mut ev_rx) = mpsc::unbounded_channel();
        let (out_tx, _) = broadcast::channel(16);
        let status = Arc::new(RwLock::new(ObcDeviceStatus {
            battery_pct: Some(80),
            connected: true,
        }));

        let handle = start_openbikecontrol_server(
            "TrainerShift Play Reconnect".into(),
            ev_tx,
            out_tx,
            status,
            false,
        )
        .await
        .expect("server starts");

        // Primeira conexão -> desconecta (dispara ciclo de reanúncio)
        let mut c1 = TcpStream::connect(("127.0.0.1", handle.port))
            .await
            .expect("first connect");
        let mut buf = [0u8; 3];
        c1.read_exact(&mut buf).await.expect("init status 1");
        assert_eq!(buf, [0x02, 80, 0x01]);
        drop(c1);

        // Espera o evento de desconexão e aciona reannounce manual
        let mut saw_disconnect = false;
        for _ in 0..4 {
            if let Ok(Some(ObcEvent::ClientDisconnected { .. })) =
                tokio::time::timeout(Duration::from_secs(2), ev_rx.recv()).await
            {
                saw_disconnect = true;
                break;
            }
        }
        assert!(saw_disconnect);
        handle.reannounce_mdns();

        // Segunda conexão no mesmo listener continua funcionando normalmente
        let mut c2 = TcpStream::connect(("127.0.0.1", handle.port))
            .await
            .expect("second connect");
        c2.read_exact(&mut buf).await.expect("init status 2");
        assert_eq!(buf, [0x02, 80, 0x01]);
        drop(c2);
        drop(handle);
    }

    #[tokio::test]
    async fn initial_status_always_reports_bridge_connected_even_before_ble_controller() {
        let (ev_tx, _ev_rx) = mpsc::unbounded_channel();
        let (out_tx, _) = broadcast::channel(8);
        // Mesmo com ObcDeviceStatus::default() (BLE ainda idle), a ponte OBC está pronta (0x01)
        let status = Arc::new(RwLock::new(ObcDeviceStatus::default()));

        let handle = start_openbikecontrol_server(
            "TrainerShift Play Bridge".into(),
            ev_tx,
            out_tx,
            status,
            false,
        )
        .await
        .expect("server starts");

        let mut client = TcpStream::connect(("127.0.0.1", handle.port))
            .await
            .expect("connects");
        let mut init = [0u8; 3];
        tokio::time::timeout(Duration::from_secs(2), client.read_exact(&mut init))
            .await
            .expect("reads init")
            .expect("3 bytes");
        assert_eq!(init, [0x02, BATTERY_UNKNOWN, 0x01]);
        drop(client);
        drop(handle);
    }
}
