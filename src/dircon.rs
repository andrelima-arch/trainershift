//! Servidor Wahoo Direct Connect (DirCon / WFTNP v1) + anúncio mDNS `_wahoo-fitness-tnp._tcp.local.`.
//!
//! Encapsula os serviços GATT (FTMS, Cycling Power, Device Info e Serviço de Marcha Virtual da Zwift)
//! sobre TCP local para que o Zwift rodando no mesmo PC Windows reconheça o rolo automaticamente
//! com suporte nativo a Marcha Virtual — sem exigir Bluetooth extra nem configuração manual de rede.

use crate::ftms::*;
use crate::zwift_proto::{self, HubCommand, HubRidingData, ZwiftRxMessage};
use mdns_sd::{ServiceDaemon, ServiceInfo};
use std::collections::{HashMap, HashSet};
use std::net::SocketAddr;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{RwLock, broadcast, mpsc, oneshot, watch};
use tracing::{debug, info, warn};
use uuid::Uuid;

pub const DIRCON_VERSION: u8 = 0x01;
pub const DIRCON_DEFAULT_PORT: u16 = 36866;
/// Número de série puramente numérico (10 dígitos no padrão Wahoo KICKR) para evitar
/// `FormatException` em clientes DirCon estritos como o `WahooDirconManager` do MyWhoosh (`UInt64.Parse`).
pub const DIRCON_SERIAL_NUMBER: &str = "1942000001";
/// Endereço MAC no formato IEEE separado por `:` (compatível com Zwift e MyWhoosh).
pub const DIRCON_MAC_ADDRESS: &str = "AA:BB:CC:DD:EE:01";

// Opcodes WFTNP v1
pub const MSG_DISCOVER_SERVICES: u8 = 0x01;
pub const MSG_DISCOVER_CHARACTERISTICS: u8 = 0x02;
pub const MSG_READ_CHARACTERISTIC: u8 = 0x03;
pub const MSG_WRITE_CHARACTERISTIC: u8 = 0x04;
pub const MSG_ENABLE_NOTIFICATIONS: u8 = 0x05;
pub const MSG_UNSOLICITED_NOTIFICATION: u8 = 0x06;

// Response codes WFTNP v1
pub const RESP_SUCCESS: u8 = 0x00;
pub const RESP_UNKNOWN_MSG: u8 = 0x01;
pub const RESP_SERVICE_NOT_FOUND: u8 = 0x03;
pub const RESP_CHAR_NOT_FOUND: u8 = 0x04;

// Flags de propriedade de característica no WFTNP
pub const PROP_READ: u8 = 0x01;
pub const PROP_WRITE: u8 = 0x02;
pub const PROP_NOTIFY: u8 = 0x04;

/// Eventos emitidos pelo servidor DirCon para o orquestrador central (`bridge.rs`).
#[derive(Debug, Clone)]
pub enum DirConEvent {
    ClientConnected {
        client_id: u64,
        addr: SocketAddr,
    },
    ClientDisconnected {
        client_id: u64,
    },
    ZwiftHandshakeCompleted {
        client_id: u64,
    },
    ZwiftCommand {
        client_id: u64,
        cmd: HubCommand,
    },
    FtmsSimulation {
        client_id: u64,
        wind_mps: f64,
        grade_pct: f64,
        crr: f64,
        cw: f64,
    },
    FtmsBasicResistance {
        client_id: u64,
        level: f64,
    },
}

/// Telemetria enviada pelo orquestrador para todos os clientes Zwift/FTMS conectados via DirCon.
#[derive(Debug, Clone, Default)]
pub struct TelemetryFrame {
    pub power_watts: u16,
    pub cadence_rpm: u8,
    pub speed_kmh: f64,
    pub heart_rate_bpm: u8,
    pub cum_crank_revs: u16,
    pub last_crank_event_1024: u16,
}

#[derive(Debug, Clone)]
struct CharDef {
    uuid: Uuid,
    props: u8,
    read_value: Vec<u8>,
}

#[derive(Debug, Clone)]
struct ServiceDef {
    uuid: Uuid,
    chars: Vec<CharDef>,
}

struct GattTable {
    profile: DirConProfile,
    services: Vec<ServiceDef>,
    char_map: HashMap<Uuid, CharDef>,
}

/// Perfil GATT exposto pelo servidor DirCon.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DirConProfile {
    /// Perfil completo do Zwift: inclui serviços proprietários `FC82` / `SVC_ZWIFT_CUSTOM`.
    #[default]
    ZwiftVirtualShifting,
    /// Perfil FTMS padrão (sem `FC82`), usado no modo MyWhoosh para expor o rolo ANT+
    /// sem anunciar o protocolo proprietário de marcha virtual da Zwift.
    FtmsOnly,
}

impl GattTable {
    fn build(advertised_name: &str, profile: DirConProfile) -> Self {
        let model = advertised_name
            .split_whitespace()
            .take(2)
            .collect::<Vec<_>>()
            .join(" ");
        let model = if model.is_empty() {
            "KICKR CORE".to_string()
        } else {
            model
        };

        let mut services = vec![
            ServiceDef {
                uuid: SVC_DEVICE_INFO,
                chars: vec![
                    CharDef {
                        uuid: CHAR_MANUFACTURER,
                        props: PROP_READ,
                        read_value: b"Wahoo Fitness".to_vec(),
                    },
                    CharDef {
                        uuid: CHAR_MODEL_NUMBER,
                        props: PROP_READ,
                        read_value: model.into_bytes(),
                    },
                    CharDef {
                        uuid: CHAR_SERIAL_NUMBER,
                        props: PROP_READ,
                        read_value: DIRCON_SERIAL_NUMBER.as_bytes().to_vec(),
                    },
                    CharDef {
                        uuid: CHAR_FIRMWARE_REV,
                        props: PROP_READ,
                        read_value: b"1.5.36".to_vec(),
                    },
                    CharDef {
                        uuid: CHAR_HARDWARE_REV,
                        props: PROP_READ,
                        read_value: b"1".to_vec(),
                    },
                ],
            },
            ServiceDef {
                uuid: SVC_CYCLING_POWER,
                chars: vec![
                    CharDef {
                        uuid: CHAR_CP_MEASUREMENT,
                        props: PROP_NOTIFY,
                        read_value: vec![],
                    },
                    CharDef {
                        uuid: CHAR_CP_FEATURE,
                        props: PROP_READ,
                        read_value: cp_feature_bytes().to_vec(),
                    },
                    CharDef {
                        uuid: CHAR_SENSOR_LOCATION,
                        props: PROP_READ,
                        read_value: vec![13], // Rear Hub
                    },
                ],
            },
            ServiceDef {
                uuid: SVC_HEART_RATE,
                chars: vec![
                    CharDef {
                        uuid: CHAR_HR_MEASUREMENT,
                        props: PROP_NOTIFY,
                        read_value: vec![],
                    },
                    CharDef {
                        uuid: CHAR_BODY_SENSOR_LOCATION,
                        props: PROP_READ,
                        read_value: vec![1], // Chest (Body Sensor Location)
                    },
                ],
            },
            ServiceDef {
                uuid: SVC_FTMS,
                chars: vec![
                    CharDef {
                        uuid: CHAR_FTMS_FEATURE,
                        props: PROP_READ,
                        read_value: match profile {
                            DirConProfile::ZwiftVirtualShifting => ftms_feature_bytes().to_vec(),
                            DirConProfile::FtmsOnly => ftms_feature_bytes_with_hr().to_vec(),
                        },
                    },
                    CharDef {
                        uuid: CHAR_INDOOR_BIKE_DATA,
                        props: PROP_NOTIFY,
                        read_value: vec![],
                    },
                    CharDef {
                        uuid: CHAR_SUPPORTED_RESISTANCE_RANGE,
                        props: PROP_READ,
                        read_value: supported_resistance_range_bytes().to_vec(),
                    },
                    CharDef {
                        uuid: CHAR_SUPPORTED_POWER_RANGE,
                        props: PROP_READ,
                        read_value: supported_power_range_bytes().to_vec(),
                    },
                    CharDef {
                        uuid: CHAR_FTMS_CONTROL_POINT,
                        props: PROP_WRITE | PROP_NOTIFY,
                        read_value: vec![],
                    },
                    CharDef {
                        uuid: CHAR_FTMS_STATUS,
                        props: PROP_NOTIFY,
                        read_value: vec![0x04], // Started / Resumed by user
                    },
                ],
            },
        ];

        if profile == DirConProfile::ZwiftVirtualShifting {
            services.push(ServiceDef {
                uuid: SVC_ZWIFT_FC82,
                chars: vec![
                    CharDef {
                        uuid: CHAR_ZWIFT_ASYNC,
                        props: PROP_NOTIFY,
                        read_value: vec![],
                    },
                    CharDef {
                        uuid: CHAR_ZWIFT_SYNC_RX,
                        props: PROP_WRITE,
                        read_value: vec![],
                    },
                    CharDef {
                        uuid: CHAR_ZWIFT_SYNC_TX,
                        props: PROP_READ | PROP_NOTIFY,
                        read_value: zwift_proto::RIDE_ON.to_vec(),
                    },
                    CharDef {
                        uuid: CHAR_ZWIFT_EXTRA,
                        props: PROP_READ | PROP_WRITE | PROP_NOTIFY,
                        read_value: vec![],
                    },
                ],
            });
            services.push(ServiceDef {
                uuid: SVC_ZWIFT_CUSTOM,
                chars: vec![
                    CharDef {
                        uuid: CHAR_ZWIFT_ASYNC,
                        props: PROP_NOTIFY,
                        read_value: vec![],
                    },
                    CharDef {
                        uuid: CHAR_ZWIFT_SYNC_RX,
                        props: PROP_WRITE,
                        read_value: vec![],
                    },
                    CharDef {
                        uuid: CHAR_ZWIFT_SYNC_TX,
                        props: PROP_READ | PROP_NOTIFY,
                        read_value: zwift_proto::RIDE_ON.to_vec(),
                    },
                    CharDef {
                        uuid: CHAR_ZWIFT_EXTRA,
                        props: PROP_READ | PROP_WRITE | PROP_NOTIFY,
                        read_value: vec![],
                    },
                ],
            });
        }

        let mut char_map = HashMap::new();
        for svc in &services {
            for ch in &svc.chars {
                char_map.insert(ch.uuid, ch.clone());
            }
        }

        Self {
            profile,
            services,
            char_map,
        }
    }
}

/// Constrói um pacote binário WFTNP v1 (header de 6 bytes + payload).
pub fn build_packet(msg_id: u8, seq: u8, resp_code: u8, payload: &[u8]) -> Vec<u8> {
    let len = payload.len() as u16;
    let mut pkt = Vec::with_capacity(6 + payload.len());
    pkt.push(DIRCON_VERSION);
    pkt.push(msg_id);
    pkt.push(seq);
    pkt.push(resp_code);
    pkt.extend_from_slice(&len.to_be_bytes());
    pkt.extend_from_slice(payload);
    pkt
}

pub fn build_notification(char_uuid: Uuid, value: &[u8]) -> Vec<u8> {
    let mut payload = Vec::with_capacity(16 + value.len());
    payload.extend_from_slice(char_uuid.as_bytes());
    payload.extend_from_slice(value);
    build_packet(MSG_UNSOLICITED_NOTIFICATION, 0x00, RESP_SUCCESS, &payload)
}

#[allow(dead_code)]
enum MdnsAdvertiser {
    #[cfg(target_os = "windows")]
    Bonjour(crate::bonjour_win::BonjourRegistration),
    MdnsSd(ServiceDaemon),
}

pub struct DirConHandle {
    #[allow(dead_code)]
    pub port: u16,
    pub advertised_name: String,
    pub profile: DirConProfile,
    /// Descartar o handle fecha este canal e encerra o laço de `accept` (o listener é
    /// liberado). Clientes já conectados continuam até desconectarem, salvo se
    /// `close_clients()` for chamado explicitamente (ex.: troca de plataforma).
    _shutdown: oneshot::Sender<()>,
    clients_shutdown: watch::Sender<bool>,
    reannounce_tx: mpsc::UnboundedSender<()>,
}

impl DirConHandle {
    /// Encerra imediatamente todas as conexões TCP DirCon ativas (usado ao trocar de motor).
    pub fn close_clients(&self) {
        let _ = self.clients_shutdown.send(true);
    }

    /// Força um ciclo de despedida (`TTL=0`) + novo anúncio mDNS para que MyWhoosh/Zwift
    /// voltem a exibir o rolo imediatamente após desconectar.
    pub fn reannounce_mdns(&self) {
        let _ = self.reannounce_tx.send(());
    }
}

/// Inicia o servidor DirCon no perfil padrão do Zwift (FTMS + Marcha Virtual `FC82`).
pub async fn start_dircon_server(
    advertised_name: String,
    event_tx: mpsc::UnboundedSender<DirConEvent>,
    telemetry_tx: broadcast::Sender<TelemetryFrame>,
    enable_mdns: bool,
) -> anyhow::Result<DirConHandle> {
    start_dircon_server_with_profile(
        advertised_name,
        event_tx,
        telemetry_tx,
        enable_mdns,
        DirConProfile::ZwiftVirtualShifting,
    )
    .await
}

/// Inicia o servidor DirCon (TCP + mDNS automático via Bonjour no Windows ou mdns-sd)
/// com o perfil GATT escolhido (`ZwiftVirtualShifting` ou `FtmsOnly`).
pub async fn start_dircon_server_with_profile(
    advertised_name: String,
    event_tx: mpsc::UnboundedSender<DirConEvent>,
    telemetry_tx: broadcast::Sender<TelemetryFrame>,
    enable_mdns: bool,
    profile: DirConProfile,
) -> anyhow::Result<DirConHandle> {
    // Tenta porta padrão 36866; se estiver em uso, escolhe porta livre automaticamente
    let listener = match TcpListener::bind(("0.0.0.0", DIRCON_DEFAULT_PORT)).await {
        Ok(l) => l,
        Err(_) => TcpListener::bind(("0.0.0.0", 0)).await?,
    };
    let port = listener.local_addr()?.port();
    let gatt = Arc::new(GattTable::build(&advertised_name, profile));

    let mut mdns = if enable_mdns {
        match register_mdns(&advertised_name, port, profile) {
            Ok((adv, backend)) => {
                info!(
                    "DirCon mDNS ativo ({}, {:?}): '{}' em _wahoo-fitness-tnp._tcp.local. porta {}",
                    backend, profile, advertised_name, port
                );
                Some(adv)
            }
            Err(err) => {
                warn!(
                    "Falha ao registrar mDNS DirCon (TCP continua ativo na porta {}): {}",
                    port, err
                );
                None
            }
        }
    } else {
        None
    };

    let next_client_id = Arc::new(AtomicU64::new(1));
    let active_clients = Arc::new(AtomicUsize::new(0));
    let (shutdown_tx, mut shutdown_rx) = oneshot::channel::<()>();
    let (clients_shutdown_tx, clients_shutdown_rx) = watch::channel(false);
    let (reannounce_tx, mut reannounce_rx) = mpsc::unbounded_channel::<()>();
    let reannounce_loop_tx = reannounce_tx.clone();
    let adv_name_loop = advertised_name.clone();

    tokio::spawn(async move {
        loop {
            tokio::select! {
                biased;
                // Resolve com Err quando o DirConHandle é descartado.
                _ = &mut shutdown_rx => {
                    drop(mdns);
                    info!("Servidor DirCon encerrado (porta {} liberada)", port);
                    break;
                }
                Some(()) = reannounce_rx.recv() => {
                    while reannounce_rx.try_recv().is_ok() {}
                    if !enable_mdns || active_clients.load(Ordering::Relaxed) > 0 {
                        continue;
                    }
                    // Desregistra (goodbye TTL=0) e reanuncia após 250ms para reaparecer no MyWhoosh/Zwift
                    mdns = None;
                    let cancelled = tokio::select! {
                        biased;
                        _ = &mut shutdown_rx => true,
                        _ = tokio::time::sleep(Duration::from_millis(250)) => false,
                    };
                    if cancelled {
                        info!("Servidor DirCon encerrado (porta {} liberada)", port);
                        break;
                    }
                    if active_clients.load(Ordering::Relaxed) == 0 {
                        match register_mdns(&adv_name_loop, port, profile) {
                            Ok((adv, backend)) => {
                                mdns = Some(adv);
                                info!(
                                    "DirCon mDNS reanunciado ({}, {:?}): '{}' porta {}",
                                    backend, profile, adv_name_loop, port
                                );
                            }
                            Err(err) => {
                                warn!("Falha ao reanunciar mDNS DirCon: {}", err);
                            }
                        }
                    }
                }
                res = listener.accept() => {
                    match res {
                        Ok((stream, addr)) => {
                            let client_id = next_client_id.fetch_add(1, Ordering::Relaxed);
                            active_clients.fetch_add(1, Ordering::Relaxed);
                            info!("DirCon #{} conectado de {}", client_id, addr);
                            let _ = stream.set_nodelay(true);
                            let _ = event_tx.send(DirConEvent::ClientConnected { client_id, addr });
                            let gatt = Arc::clone(&gatt);
                            let ev_tx = event_tx.clone();
                            let tel_rx = telemetry_tx.subscribe();
                            let c_shutdown_rx = clients_shutdown_rx.clone();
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
                                    addr,
                                    gatt,
                                    ev_tx,
                                    tel_rx,
                                    c_shutdown_rx,
                                )
                                .await;
                            });
                        }
                        Err(e) => {
                            warn!("Erro ao aceitar conexão DirCon: {}", e);
                            tokio::time::sleep(Duration::from_millis(200)).await;
                        }
                    }
                }
            }
        }
    });

    Ok(DirConHandle {
        port,
        advertised_name,
        profile,
        _shutdown: shutdown_tx,
        clients_shutdown: clients_shutdown_tx,
        reannounce_tx,
    })
}

fn register_mdns(
    instance_name: &str,
    port: u16,
    profile: DirConProfile,
) -> anyhow::Result<(MdnsAdvertiser, &'static str)> {
    let uuids = match profile {
        DirConProfile::ZwiftVirtualShifting => "1826,1818,180D,180A,FC82",
        DirConProfile::FtmsOnly => "1826,1818,180D,180A",
    };
    let props = [
        ("serial-number", DIRCON_SERIAL_NUMBER),
        ("mac-address", DIRCON_MAC_ADDRESS),
        ("ble-service-uuids", uuids),
    ];

    // No Windows, prioriza o serviço nativo Apple Bonjour (dnssd.dll) usado pelo Zwift
    #[cfg(target_os = "windows")]
    {
        match crate::bonjour_win::BonjourRegistration::register(
            instance_name,
            "_wahoo-fitness-tnp._tcp",
            port,
            &props,
        ) {
            Ok(reg) => return Ok((MdnsAdvertiser::Bonjour(reg), "Bonjour/dnssd.dll")),
            Err(err) => {
                debug!("Bonjour/dnssd.dll indisponível ({}), usando mdns-sd...", err);
            }
        }
    }

    let mdns = ServiceDaemon::new()?;
    let service_type = "_wahoo-fitness-tnp._tcp.local.";
    let host_label: String = instance_name
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect();
    let trimmed_host = host_label.trim_matches('-');
    let host_name = if trimmed_host.is_empty() {
        "trainershift.local.".to_string()
    } else {
        format!("{}.local.", trimmed_host)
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
    Ok((MdnsAdvertiser::MdnsSd(mdns), "mdns-sd"))
}

/// FTMS e Cycling Power usam sint16: acima de 32767 W satura em vez de virar negativo.
#[inline]
fn clamp_power_i16(watts: u16) -> i16 {
    i16::try_from(watts).unwrap_or(i16::MAX)
}

/// Avisa o bridge que o cliente saiu quando é descartado, inclusive se a tarefa do
/// cliente terminar em pânico (o `Drop` roda durante o unwinding). Com `panic = "abort"`
/// no perfil, o processo inteiro morre e isto não importa.
struct ClientDisconnectGuard {
    client_id: u64,
    addr: SocketAddr,
    event_tx: mpsc::UnboundedSender<DirConEvent>,
    active_clients: Arc<AtomicUsize>,
    reannounce_tx: mpsc::UnboundedSender<()>,
}

impl Drop for ClientDisconnectGuard {
    fn drop(&mut self) {
        let prev = self.active_clients.fetch_sub(1, Ordering::Relaxed);
        if prev == 1 {
            let _ = self.reannounce_tx.send(());
        }
        // Síncrono e sem bloquear: só um send num canal sem limite. Se o bridge já
        // encerrou, o erro é irrelevante.
        let _ = self.event_tx.send(DirConEvent::ClientDisconnected {
            client_id: self.client_id,
        });
        if std::thread::panicking() {
            warn!(
                "Zwift/DirCon #{} encerrado por pânico: {}",
                self.client_id, self.addr
            );
        } else {
            info!("Zwift/DirCon #{} desconectado: {}", self.client_id, self.addr);
        }
    }
}

/// Aborta a tarefa quando descartado, para as tarefas auxiliares de um cliente não
/// sobreviverem a ele (retorno normal, erro ou pânico).
struct AbortOnDrop(tokio::task::JoinHandle<()>);

impl Drop for AbortOnDrop {
    fn drop(&mut self) {
        self.0.abort();
    }
}

async fn wait_for_explicit_close(rx: &mut watch::Receiver<bool>) {
    if *rx.borrow() {
        return;
    }
    while rx.changed().await.is_ok() {
        if *rx.borrow() {
            return;
        }
    }
    // Sender foi descartado sem chamar `close_clients()`: mantém cliente vivo.
    std::future::pending::<()>().await;
}

async fn handle_client(
    client_id: u64,
    stream: TcpStream,
    addr: SocketAddr,
    gatt: Arc<GattTable>,
    event_tx: mpsc::UnboundedSender<DirConEvent>,
    mut telemetry_rx: broadcast::Receiver<TelemetryFrame>,
    mut clients_shutdown_rx: watch::Receiver<bool>,
) {
    let (mut reader, mut writer) = stream.into_split();
    let subscribed = Arc::new(RwLock::new(HashSet::<Uuid>::new()));
    let (out_tx, mut out_rx) = mpsc::unbounded_channel::<Vec<u8>>();
    let (writer_dead_tx, mut writer_dead_rx) = oneshot::channel::<()>();

    // Task de escrita serializada no socket TCP (com timeout para detectar socket meio-aberto)
    let _writer_task = AbortOnDrop(tokio::spawn(async move {
        while let Some(pkt) = out_rx.recv().await {
            match tokio::time::timeout(Duration::from_secs(3), writer.write_all(&pkt)).await {
                Ok(Ok(())) => {}
                Ok(Err(_)) | Err(_) => break,
            }
        }
        let _ = writer_dead_tx.send(());
    }));

    // Task de envio de notificações periódicas (FTMS, Cycling Power, Heart Rate, Zwift HubRidingData)
    let sub_clone = Arc::clone(&subscribed);
    let notify_tx = out_tx.clone();
    let profile = gatt.profile;
    let _telemetry_task = AbortOnDrop(tokio::spawn(async move {
        let mut unknown1_counter: u32 = 0;
        let mut hr_tick_div: u8 = 0;
        let mut last_sent_hr: Option<u8> = None;
        loop {
            match telemetry_rx.recv().await {
                Ok(frame) => {
                    let subs = sub_clone.read().await;
                    if subs.contains(&CHAR_INDOOR_BIKE_DATA) {
                        let hr_in_ftms = if profile == DirConProfile::FtmsOnly
                            && frame.heart_rate_bpm > 0
                        {
                            Some(frame.heart_rate_bpm)
                        } else {
                            None
                        };
                        let data = encode_indoor_bike_data_with_hr(
                            frame.speed_kmh,
                            frame.cadence_rpm as f64,
                            clamp_power_i16(frame.power_watts),
                            hr_in_ftms,
                        );
                        if notify_tx
                            .send(build_notification(CHAR_INDOOR_BIKE_DATA, &data))
                            .is_err()
                        {
                            break;
                        }
                    }
                    if subs.contains(&CHAR_CP_MEASUREMENT) {
                        let data = encode_cycling_power_measurement(
                            clamp_power_i16(frame.power_watts),
                            frame.cum_crank_revs,
                            frame.last_crank_event_1024,
                        );
                        if notify_tx
                            .send(build_notification(CHAR_CP_MEASUREMENT, &data))
                            .is_err()
                        {
                            break;
                        }
                    }
                    if subs.contains(&CHAR_HR_MEASUREMENT) {
                        hr_tick_div = hr_tick_div.wrapping_add(1);
                        if hr_tick_div.is_multiple_of(4) || last_sent_hr != Some(frame.heart_rate_bpm)
                        {
                            last_sent_hr = Some(frame.heart_rate_bpm);
                            let data = encode_heart_rate_measurement(frame.heart_rate_bpm);
                            if notify_tx
                                .send(build_notification(CHAR_HR_MEASUREMENT, &data))
                                .is_err()
                            {
                                break;
                            }
                        }
                    }
                    if subs.contains(&CHAR_ZWIFT_ASYNC) {
                        unknown1_counter = unknown1_counter.wrapping_add(1);
                        let riding = HubRidingData {
                            power: frame.power_watts as u32,
                            cadence: frame.cadence_rpm as u32,
                            speed_x100: (frame.speed_kmh.max(0.0) * 100.0).round() as u32,
                            hr: frame.heart_rate_bpm as u32,
                            unknown1: unknown1_counter,
                            unknown2: 32972,
                        };
                        if notify_tx
                            .send(build_notification(CHAR_ZWIFT_ASYNC, &riding.encode()))
                            .is_err()
                        {
                            break;
                        }
                    }
                }
                Err(broadcast::error::RecvError::Lagged(_)) => continue,
                Err(broadcast::error::RecvError::Closed) => break,
            }
        }
    }));

    // Loop de leitura de pacotes WFTNP v1 vindos do Zwift
    // Encerra imediatamente se o writer detectar queda/timeout (socket meio-aberto).
    let mut header = [0u8; 6];
    loop {
        let read_hdr_ok = tokio::select! {
            biased;
            _ = wait_for_explicit_close(&mut clients_shutdown_rx) => false,
            _ = &mut writer_dead_rx => false,
            res = reader.read_exact(&mut header) => res.is_ok(),
        };
        if !read_hdr_ok {
            break;
        }
        let version = header[0];
        let msg_id = header[1];
        let seq = header[2];
        let payload_len = u16::from_be_bytes([header[4], header[5]]) as usize;

        if version != DIRCON_VERSION || payload_len > 4096 {
            warn!(
                "Pacote DirCon inválido de {} (ver={}, len={})",
                addr, version, payload_len
            );
            break;
        }

        let mut payload = vec![0u8; payload_len];
        if payload_len > 0 {
            let read_body_ok = tokio::select! {
                biased;
                _ = wait_for_explicit_close(&mut clients_shutdown_rx) => false,
                _ = &mut writer_dead_rx => false,
                res = reader.read_exact(&mut payload) => res.is_ok(),
            };
            if !read_body_ok {
                break;
            }
        }

        debug!(
            "DirCon RX from {} msg={} seq={} len={}",
            addr, msg_id, seq, payload_len
        );

        match msg_id {
            MSG_DISCOVER_SERVICES => {
                let mut resp = Vec::with_capacity(gatt.services.len() * 16);
                for svc in &gatt.services {
                    resp.extend_from_slice(svc.uuid.as_bytes());
                }
                let _ = out_tx.send(build_packet(MSG_DISCOVER_SERVICES, seq, RESP_SUCCESS, &resp));
            }
            MSG_DISCOVER_CHARACTERISTICS => {
                if payload.len() < 16 {
                    let _ = out_tx.send(build_packet(
                        MSG_DISCOVER_CHARACTERISTICS,
                        seq,
                        RESP_SERVICE_NOT_FOUND,
                        &[],
                    ));
                    continue;
                }
                let svc_uuid = Uuid::from_slice(&payload[0..16]).unwrap();
                if let Some(svc) = gatt.services.iter().find(|s| s.uuid == svc_uuid) {
                    let mut resp = Vec::with_capacity(16 + svc.chars.len() * 17);
                    resp.extend_from_slice(svc.uuid.as_bytes());
                    for ch in &svc.chars {
                        resp.extend_from_slice(ch.uuid.as_bytes());
                        resp.push(ch.props);
                    }
                    let _ = out_tx.send(build_packet(
                        MSG_DISCOVER_CHARACTERISTICS,
                        seq,
                        RESP_SUCCESS,
                        &resp,
                    ));
                } else {
                    let _ = out_tx.send(build_packet(
                        MSG_DISCOVER_CHARACTERISTICS,
                        seq,
                        RESP_SERVICE_NOT_FOUND,
                        svc_uuid.as_bytes(),
                    ));
                }
            }
            MSG_READ_CHARACTERISTIC => {
                if payload.len() < 16 {
                    let _ = out_tx.send(build_packet(
                        MSG_READ_CHARACTERISTIC,
                        seq,
                        RESP_CHAR_NOT_FOUND,
                        &[],
                    ));
                    continue;
                }
                let char_uuid = Uuid::from_slice(&payload[0..16]).unwrap();
                if let Some(ch) = gatt.char_map.get(&char_uuid) {
                    let mut resp = Vec::with_capacity(16 + ch.read_value.len());
                    resp.extend_from_slice(char_uuid.as_bytes());
                    resp.extend_from_slice(&ch.read_value);
                    let _ = out_tx.send(build_packet(
                        MSG_READ_CHARACTERISTIC,
                        seq,
                        RESP_SUCCESS,
                        &resp,
                    ));
                } else {
                    let _ = out_tx.send(build_packet(
                        MSG_READ_CHARACTERISTIC,
                        seq,
                        RESP_CHAR_NOT_FOUND,
                        char_uuid.as_bytes(),
                    ));
                }
            }
            MSG_WRITE_CHARACTERISTIC => {
                if payload.len() < 16 {
                    let _ = out_tx.send(build_packet(
                        MSG_WRITE_CHARACTERISTIC,
                        seq,
                        RESP_CHAR_NOT_FOUND,
                        &[],
                    ));
                    continue;
                }
                let char_uuid = Uuid::from_slice(&payload[0..16]).unwrap();
                let value = &payload[16..];

                if !gatt.char_map.contains_key(&char_uuid) {
                    let _ = out_tx.send(build_packet(
                        MSG_WRITE_CHARACTERISTIC,
                        seq,
                        RESP_CHAR_NOT_FOUND,
                        char_uuid.as_bytes(),
                    ));
                    continue;
                }

                // Responde ACK do Write DirCon
                let _ = out_tx.send(build_packet(
                    MSG_WRITE_CHARACTERISTIC,
                    seq,
                    RESP_SUCCESS,
                    &payload,
                ));

                // Processa lógica específica da característica escrita
                if char_uuid == CHAR_FTMS_CONTROL_POINT {
                    handle_ftms_write(client_id, value, &out_tx, &event_tx);
                } else if char_uuid == CHAR_ZWIFT_SYNC_RX {
                    handle_zwift_write(client_id, value, &out_tx, &event_tx);
                }
            }
            MSG_ENABLE_NOTIFICATIONS => {
                if payload.len() < 17 {
                    let _ = out_tx.send(build_packet(
                        MSG_ENABLE_NOTIFICATIONS,
                        seq,
                        RESP_CHAR_NOT_FOUND,
                        &[],
                    ));
                    continue;
                }
                let char_uuid = Uuid::from_slice(&payload[0..16]).unwrap();
                let enable = payload[16] != 0;
                if gatt.char_map.contains_key(&char_uuid) {
                    let mut subs = subscribed.write().await;
                    if enable {
                        subs.insert(char_uuid);
                    } else {
                        subs.remove(&char_uuid);
                    }
                    let _ = out_tx.send(build_packet(
                        MSG_ENABLE_NOTIFICATIONS,
                        seq,
                        RESP_SUCCESS,
                        char_uuid.as_bytes(),
                    ));
                } else {
                    let _ = out_tx.send(build_packet(
                        MSG_ENABLE_NOTIFICATIONS,
                        seq,
                        RESP_CHAR_NOT_FOUND,
                        char_uuid.as_bytes(),
                    ));
                }
            }
            _ => {
                let _ = out_tx.send(build_packet(msg_id, seq, RESP_UNKNOWN_MSG, &[]));
            }
        }
    }

    // `_telemetry_task` e `_writer_task` são abortadas ao sair do escopo (AbortOnDrop).
}

fn handle_ftms_write(
    client_id: u64,
    value: &[u8],
    out_tx: &mpsc::UnboundedSender<Vec<u8>>,
    event_tx: &mpsc::UnboundedSender<DirConEvent>,
) {
    let Some(cmd) = decode_ftms_control_point(value) else {
        return;
    };
    let req_opcode = value[0];
    let ok = match cmd {
        FtmsCommand::RequestControl
        | FtmsCommand::Reset
        | FtmsCommand::StartOrResume
        | FtmsCommand::StopOrPause => true,
        FtmsCommand::SetTargetResistance(level) => {
            let _ = event_tx.send(DirConEvent::FtmsBasicResistance { client_id, level });
            true
        }
        FtmsCommand::SetIndoorBikeSimulation {
            wind_mps,
            grade_pct,
            crr,
            cw,
        } => {
            let _ = event_tx.send(DirConEvent::FtmsSimulation {
                client_id,
                wind_mps,
                grade_pct,
                crr,
                cw,
            });
            true
        }
        FtmsCommand::Unsupported(_) => false,
    };

    let resp = encode_ftms_response(req_opcode, ok);
    let _ = out_tx.send(build_notification(CHAR_FTMS_CONTROL_POINT, &resp));
}

fn handle_zwift_write(
    client_id: u64,
    value: &[u8],
    out_tx: &mpsc::UnboundedSender<Vec<u8>>,
    event_tx: &mpsc::UnboundedSender<DirConEvent>,
) {
    let Some(msg) = zwift_proto::decode_zwift_rx(value) else {
        return;
    };

    match msg {
        ZwiftRxMessage::Handshake => {
            info!("Handshake Zwift Virtual Shifting (RideOn) concluído!");
            let _ = out_tx.send(build_notification(CHAR_ZWIFT_SYNC_TX, zwift_proto::RIDE_ON));
            let _ = event_tx.send(DirConEvent::ZwiftHandshakeCompleted { client_id });
        }
        ZwiftRxMessage::HubRequest { data_object_id } => {
            let resp = zwift_proto::encode_hub_request_response(data_object_id);
            let _ = out_tx.send(build_notification(CHAR_ZWIFT_SYNC_TX, &resp));
        }
        ZwiftRxMessage::Command(cmd) => {
            if let Some(ref phys) = cmd.physical
                && let Some(ratio_x10000) = phys.gear_ratio_x10000 {
                    let ack = zwift_proto::encode_gear_ratio_ack(ratio_x10000);
                    let _ = out_tx.send(build_notification(CHAR_ZWIFT_SYNC_TX, &ack));
                }
            let _ = event_tx.send(DirConEvent::ZwiftCommand { client_id, cmd });
        }
        ZwiftRxMessage::Unknown(op) => {
            debug!("Opcode Zwift desconhecido: 0x{:02x}", op);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn dircon_end_to_end_zwift_virtual_shifting_handshake() {
        let (ev_tx, mut ev_rx) = mpsc::unbounded_channel();
        let (tel_tx, _) = broadcast::channel(16);

        let handle = start_dircon_server("KICKR CORE TEST".into(), ev_tx, tel_tx, false)
            .await
            .expect("server starts");

        let mut client = TcpStream::connect(("127.0.0.1", handle.port))
            .await
            .expect("connects");

        // 1. Discover Services
        let req = build_packet(MSG_DISCOVER_SERVICES, 1, 0, &[]);
        client.write_all(&req).await.unwrap();
        let mut hdr = [0u8; 6];
        client.read_exact(&mut hdr).await.unwrap();
        assert_eq!(hdr[1], MSG_DISCOVER_SERVICES);
        assert_eq!(hdr[3], RESP_SUCCESS);
        let len = u16::from_be_bytes([hdr[4], hdr[5]]) as usize;
        assert_eq!(len, 6 * 16);
        let mut body = vec![0u8; len];
        client.read_exact(&mut body).await.unwrap();
        assert!(body.as_chunks::<16>().0.iter().any(|c| c == SVC_ZWIFT_CUSTOM.as_bytes()));
        assert!(body.as_chunks::<16>().0.iter().any(|c| c == SVC_ZWIFT_FC82.as_bytes()));
        assert!(body.as_chunks::<16>().0.iter().any(|c| c == SVC_HEART_RATE.as_bytes()));

        // 2. Enable notifications on SYNC_TX
        let mut enable_payload = Vec::new();
        enable_payload.extend_from_slice(CHAR_ZWIFT_SYNC_TX.as_bytes());
        enable_payload.push(1);
        client
            .write_all(&build_packet(MSG_ENABLE_NOTIFICATIONS, 2, 0, &enable_payload))
            .await
            .unwrap();
        client.read_exact(&mut hdr).await.unwrap();
        let len = u16::from_be_bytes([hdr[4], hdr[5]]) as usize;
        let mut skip = vec![0u8; len];
        client.read_exact(&mut skip).await.unwrap();

        // 3. Send RideOn handshake on SYNC_RX
        let mut hs_payload = Vec::new();
        hs_payload.extend_from_slice(CHAR_ZWIFT_SYNC_RX.as_bytes());
        hs_payload.extend_from_slice(b"RideOn");
        client
            .write_all(&build_packet(MSG_WRITE_CHARACTERISTIC, 3, 0, &hs_payload))
            .await
            .unwrap();

        // Read Write ACK + RideOn notification
        let mut saw_ride_on = false;
        for _ in 0..2 {
            client.read_exact(&mut hdr).await.unwrap();
            let len = u16::from_be_bytes([hdr[4], hdr[5]]) as usize;
            let mut b = vec![0u8; len];
            client.read_exact(&mut b).await.unwrap();
            if hdr[1] == MSG_UNSOLICITED_NOTIFICATION && &b[16..] == b"RideOn" {
                saw_ride_on = true;
            }
        }
        assert!(saw_ride_on);

        // 4. Send GearRatio 2.22 (22200)
        let mut gear_payload = Vec::new();
        gear_payload.extend_from_slice(CHAR_ZWIFT_SYNC_RX.as_bytes());
        gear_payload.extend_from_slice(&[0x04, 0x2a, 0x04, 0x10, 0xb8, 0xad, 0x01]);
        client
            .write_all(&build_packet(MSG_WRITE_CHARACTERISTIC, 4, 0, &gear_payload))
            .await
            .unwrap();

        let mut saw_gear_ack = false;
        for _ in 0..2 {
            client.read_exact(&mut hdr).await.unwrap();
            let len = u16::from_be_bytes([hdr[4], hdr[5]]) as usize;
            let mut b = vec![0u8; len];
            client.read_exact(&mut b).await.unwrap();
            if hdr[1] == MSG_UNSOLICITED_NOTIFICATION
                && b[16..]
                    == [0x3c, 0x08, 0x88, 0x04, 0x12, 0x06, 0x0a, 0x04, 0x40, 0xb8, 0xad, 0x01]
            {
                saw_gear_ack = true;
            }
        }
        assert!(saw_gear_ack);

        // Verify event reached bridge
        let mut got_gear_event = false;
        // `Ok(None)` (canal fechado) encerra o laço; antes ele girava sem parar.
        while let Ok(Some(ev)) =
            tokio::time::timeout(std::time::Duration::from_millis(200), ev_rx.recv()).await
        {
            if let DirConEvent::ZwiftCommand { cmd, .. } = ev
                && cmd.physical.and_then(|p| p.gear_ratio_x10000) == Some(22200) {
                    got_gear_event = true;
                    break;
                }
        }
        assert!(got_gear_event);
    }
}

/// Casos de limite do servidor DirCon (fase 1 do plano de melhorias).
///
/// Toda leitura tem timeout: uma regressão faz o teste falhar em vez de travar a suíte.
#[cfg(test)]
mod edge_case_tests {
    use super::*;

    const IO_TIMEOUT: Duration = Duration::from_secs(2);

    struct TestClient {
        _handle: DirConHandle,
        stream: TcpStream,
        events: mpsc::UnboundedReceiver<DirConEvent>,
        telemetry: broadcast::Sender<TelemetryFrame>,
    }

    async fn connect() -> TestClient {
        let (ev_tx, events) = mpsc::unbounded_channel();
        let (telemetry, _) = broadcast::channel(16);
        let handle = start_dircon_server("KICKR CORE TEST".into(), ev_tx, telemetry.clone(), false)
            .await
            .expect("servidor inicia");
        let stream = tokio::time::timeout(IO_TIMEOUT, TcpStream::connect(("127.0.0.1", handle.port)))
            .await
            .expect("timeout ao conectar")
            .expect("conecta");
        TestClient { _handle: handle, stream, events, telemetry }
    }

    /// Lê um pacote completo: `(header, payload)`.
    async fn read_packet(stream: &mut TcpStream) -> ([u8; 6], Vec<u8>) {
        let mut hdr = [0u8; 6];
        tokio::time::timeout(IO_TIMEOUT, stream.read_exact(&mut hdr))
            .await
            .expect("timeout lendo header")
            .expect("lê header");
        let len = u16::from_be_bytes([hdr[4], hdr[5]]) as usize;
        let mut body = vec![0u8; len];
        tokio::time::timeout(IO_TIMEOUT, stream.read_exact(&mut body))
            .await
            .expect("timeout lendo payload")
            .expect("lê payload");
        (hdr, body)
    }

    /// Lê pacotes até achar um com `msg_id`, descartando os outros (ex.: notificações).
    async fn read_until(stream: &mut TcpStream, msg_id: u8) -> ([u8; 6], Vec<u8>) {
        for _ in 0..16 {
            let pkt = read_packet(stream).await;
            if pkt.0[1] == msg_id {
                return pkt;
            }
        }
        panic!("msg 0x{msg_id:02X} não chegou");
    }

    /// Espera o servidor fechar a conexão (EOF ou reset).
    async fn assert_closed_by_server(stream: &mut TcpStream) {
        let mut buf = [0u8; 64];
        loop {
            match tokio::time::timeout(IO_TIMEOUT, stream.read(&mut buf)).await {
                Ok(Ok(0)) | Ok(Err(_)) => return,
                Ok(Ok(_)) => continue,
                Err(_) => panic!("servidor não fechou a conexão"),
            }
        }
    }

    async fn next_event<F: Fn(&DirConEvent) -> bool>(
        events: &mut mpsc::UnboundedReceiver<DirConEvent>,
        pred: F,
    ) -> Option<DirConEvent> {
        let deadline = tokio::time::Instant::now() + IO_TIMEOUT;
        loop {
            match tokio::time::timeout_at(deadline, events.recv()).await {
                Ok(Some(ev)) if pred(&ev) => return Some(ev),
                Ok(Some(_)) => continue,
                Ok(None) | Err(_) => return None,
            }
        }
    }

    fn write_char(seq: u8, char_uuid: Uuid, value: &[u8]) -> Vec<u8> {
        let mut payload = char_uuid.as_bytes().to_vec();
        payload.extend_from_slice(value);
        build_packet(MSG_WRITE_CHARACTERISTIC, seq, 0, &payload)
    }

    fn enable_notify(seq: u8, char_uuid: Uuid) -> Vec<u8> {
        let mut payload = char_uuid.as_bytes().to_vec();
        payload.push(1);
        build_packet(MSG_ENABLE_NOTIFICATIONS, seq, 0, &payload)
    }

    // --- Framing ------------------------------------------------------------

    #[test]
    fn build_packet_header_layout() {
        let pkt = build_packet(MSG_READ_CHARACTERISTIC, 7, RESP_SUCCESS, &[0xAA, 0xBB, 0xCC]);
        assert_eq!(pkt, vec![DIRCON_VERSION, MSG_READ_CHARACTERISTIC, 7, 0, 0x00, 0x03, 0xAA, 0xBB, 0xCC]);
    }

    #[tokio::test]
    async fn two_messages_in_one_write_get_two_responses_in_order() {
        let mut c = connect().await;
        let mut both = build_packet(MSG_DISCOVER_SERVICES, 1, 0, &[]);
        both.extend(build_packet(MSG_DISCOVER_SERVICES, 2, 0, &[]));
        c.stream.write_all(&both).await.unwrap();
        let (h1, _) = read_packet(&mut c.stream).await;
        let (h2, _) = read_packet(&mut c.stream).await;
        assert_eq!((h1[1], h1[2]), (MSG_DISCOVER_SERVICES, 1));
        assert_eq!((h2[1], h2[2]), (MSG_DISCOVER_SERVICES, 2));
    }

    #[tokio::test]
    async fn message_split_byte_by_byte_is_reassembled() {
        let mut c = connect().await;
        let pkt = build_packet(MSG_DISCOVER_CHARACTERISTICS, 9, 0, SVC_FTMS.as_bytes());
        for b in pkt {
            c.stream.write_all(&[b]).await.unwrap();
            c.stream.flush().await.unwrap();
            tokio::task::yield_now().await;
        }
        let (hdr, body) = read_packet(&mut c.stream).await;
        assert_eq!((hdr[1], hdr[2], hdr[3]), (MSG_DISCOVER_CHARACTERISTICS, 9, RESP_SUCCESS));
        assert_eq!(&body[..16], SVC_FTMS.as_bytes());
    }

    #[tokio::test]
    async fn wrong_version_closes_connection_and_reports_disconnect() {
        let mut c = connect().await;
        let mut pkt = build_packet(MSG_DISCOVER_SERVICES, 1, 0, &[]);
        pkt[0] = 0x02;
        c.stream.write_all(&pkt).await.unwrap();
        assert_closed_by_server(&mut c.stream).await;
        assert!(
            next_event(&mut c.events, |e| matches!(e, DirConEvent::ClientDisconnected { .. })).await.is_some()
        );
    }

    #[tokio::test]
    async fn oversized_length_closes_connection() {
        let mut c = connect().await;
        let mut hdr = build_packet(MSG_WRITE_CHARACTERISTIC, 1, 0, &[]);
        hdr[4..6].copy_from_slice(&4097u16.to_be_bytes());
        c.stream.write_all(&hdr).await.unwrap();
        assert_closed_by_server(&mut c.stream).await;
    }

    #[tokio::test]
    async fn unknown_opcode_is_answered_and_connection_stays_open() {
        let mut c = connect().await;
        c.stream.write_all(&build_packet(0x7F, 3, 0, &[1, 2, 3])).await.unwrap();
        let (hdr, body) = read_packet(&mut c.stream).await;
        assert_eq!((hdr[1], hdr[2], hdr[3]), (0x7F, 3, RESP_UNKNOWN_MSG));
        assert!(body.is_empty());

        c.stream.write_all(&build_packet(MSG_DISCOVER_SERVICES, 4, 0, &[])).await.unwrap();
        let (hdr, _) = read_packet(&mut c.stream).await;
        assert_eq!((hdr[1], hdr[2]), (MSG_DISCOVER_SERVICES, 4));
    }

    #[tokio::test]
    async fn short_uuid_payloads_get_error_codes_not_panics() {
        let mut c = connect().await;
        let cases = [
            (MSG_DISCOVER_CHARACTERISTICS, RESP_SERVICE_NOT_FOUND),
            (MSG_READ_CHARACTERISTIC, RESP_CHAR_NOT_FOUND),
            (MSG_WRITE_CHARACTERISTIC, RESP_CHAR_NOT_FOUND),
            (MSG_ENABLE_NOTIFICATIONS, RESP_CHAR_NOT_FOUND),
        ];
        for (seq, (msg, expected)) in cases.into_iter().enumerate() {
            // 15 bytes: um a menos que o UUID (e dois a menos que o enable notifications).
            c.stream.write_all(&build_packet(msg, seq as u8, 0, &[0u8; 15])).await.unwrap();
            let (hdr, _) = read_packet(&mut c.stream).await;
            assert_eq!((hdr[1], hdr[3]), (msg, expected), "msg 0x{msg:02X}");
        }
        // Enable notifications com UUID completo mas sem o byte de flag (16 bytes).
        c.stream
            .write_all(&build_packet(MSG_ENABLE_NOTIFICATIONS, 9, 0, CHAR_INDOOR_BIKE_DATA.as_bytes()))
            .await
            .unwrap();
        let (hdr, _) = read_packet(&mut c.stream).await;
        assert_eq!(hdr[3], RESP_CHAR_NOT_FOUND);
    }

    #[tokio::test]
    async fn unknown_characteristic_is_rejected() {
        let mut c = connect().await;
        let bogus = Uuid::from_u128(0xDEAD_BEEF);
        c.stream.write_all(&write_char(1, bogus, &[0x01])).await.unwrap();
        let (hdr, body) = read_packet(&mut c.stream).await;
        assert_eq!(hdr[3], RESP_CHAR_NOT_FOUND);
        assert_eq!(body, bogus.as_bytes());
    }

    // --- Ciclo de vida ------------------------------------------------------

    #[tokio::test]
    async fn client_close_reports_disconnect_with_same_id() {
        let mut c = connect().await;
        let Some(DirConEvent::ClientConnected { client_id, .. }) =
            next_event(&mut c.events, |e| matches!(e, DirConEvent::ClientConnected { .. })).await
        else {
            panic!("sem ClientConnected");
        };
        drop(c.stream);
        let ev = next_event(&mut c.events, |e| matches!(e, DirConEvent::ClientDisconnected { .. })).await;
        assert!(matches!(ev, Some(DirConEvent::ClientDisconnected { client_id: id }) if id == client_id));
    }

    #[tokio::test]
    async fn two_clients_get_distinct_ids() {
        let mut c = connect().await;
        let port = c._handle.port;
        let _second = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
        let mut ids = Vec::new();
        for _ in 0..2 {
            if let Some(DirConEvent::ClientConnected { client_id, .. }) =
                next_event(&mut c.events, |e| matches!(e, DirConEvent::ClientConnected { .. })).await
            {
                ids.push(client_id);
            }
        }
        assert_eq!(ids.len(), 2);
        assert_ne!(ids[0], ids[1]);
    }

    #[tokio::test]
    async fn malformed_zwift_command_does_not_leave_a_ghost_client() {
        let mut c = connect().await;
        let mut value = vec![zwift_proto::OPCODE_HUB_COMMAND, 0x2A];
        value.extend_from_slice(&[0xFF; 9]);
        value.push(0x01);
        c.stream.write_all(&write_char(1, CHAR_ZWIFT_SYNC_RX, &value)).await.unwrap();
        // O servidor pode responder ou fechar; o que importa é o estado do bridge ficar certo.
        drop(c.stream);
        assert!(
            next_event(&mut c.events, |e| matches!(e, DirConEvent::ClientDisconnected { .. })).await.is_some(),
            "cliente fantasma: ClientDisconnected nunca chegou"
        );
    }

    #[tokio::test]
    async fn disconnect_guard_fires_when_task_panics() {
        let (tx, mut rx) = mpsc::unbounded_channel();
        let (re_tx, mut re_rx) = mpsc::unbounded_channel();
        let active = Arc::new(AtomicUsize::new(1));
        let addr: SocketAddr = "127.0.0.1:1".parse().unwrap();
        let task = tokio::spawn(async move {
            let _guard = ClientDisconnectGuard {
                client_id: 42,
                addr,
                event_tx: tx,
                active_clients: active,
                reannounce_tx: re_tx,
            };
            panic!("pânico simulado no handler");
        });
        assert!(task.await.unwrap_err().is_panic());
        let ev = tokio::time::timeout(IO_TIMEOUT, rx.recv()).await.expect("timeout");
        assert!(matches!(ev, Some(DirConEvent::ClientDisconnected { client_id: 42 })));
        assert!(re_rx.try_recv().is_ok(), "último cliente deve disparar reanúncio mDNS");
    }

    #[tokio::test]
    async fn disconnect_guard_tolerates_closed_bridge() {
        let (tx, rx) = mpsc::unbounded_channel();
        let (re_tx, re_rx) = mpsc::unbounded_channel();
        drop(rx);
        drop(re_rx);
        let addr: SocketAddr = "127.0.0.1:1".parse().unwrap();
        drop(ClientDisconnectGuard {
            client_id: 1,
            addr,
            event_tx: tx,
            active_clients: Arc::new(AtomicUsize::new(1)),
            reannounce_tx: re_tx,
        });
    }

    #[tokio::test]
    async fn abort_on_drop_cancels_helper_task() {
        let (done_tx, done_rx) = oneshot::channel::<()>();
        let guard = AbortOnDrop(tokio::spawn(async move {
            tokio::time::sleep(Duration::from_secs(60)).await;
            let _ = done_tx.send(());
        }));
        drop(guard);
        // Tarefa abortada: o sender é descartado sem enviar.
        let res = tokio::time::timeout(IO_TIMEOUT, done_rx).await.expect("timeout");
        assert!(res.is_err());
    }

    #[tokio::test]
    async fn disconnect_is_reported_exactly_once() {
        let mut c = connect().await;
        drop(c.stream);
        assert!(next_event(&mut c.events, |e| matches!(e, DirConEvent::ClientDisconnected { .. })).await.is_some());
        let second = tokio::time::timeout(Duration::from_millis(300), async {
            loop {
                match c.events.recv().await {
                    Some(DirConEvent::ClientDisconnected { .. }) => return true,
                    Some(_) => continue,
                    None => return false,
                }
            }
        })
        .await;
        assert!(!matches!(second, Ok(true)), "ClientDisconnected duplicado");
    }

    #[tokio::test]
    async fn dropping_handle_stops_accepting_connections() {
        let (ev_tx, _ev_rx) = mpsc::unbounded_channel();
        let (tel_tx, _) = broadcast::channel(4);
        let handle = start_dircon_server("KICKR CORE TEST".into(), ev_tx, tel_tx, false).await.unwrap();
        let port = handle.port;
        drop(handle);
        // O listener é liberado de forma assíncrona; tenta por até 2 s.
        let deadline = tokio::time::Instant::now() + IO_TIMEOUT;
        loop {
            match TcpStream::connect(("127.0.0.1", port)).await {
                Err(_) => break,
                Ok(_) if tokio::time::Instant::now() < deadline => {
                    tokio::time::sleep(Duration::from_millis(20)).await;
                }
                Ok(_) => panic!("porta {port} ainda aceita conexões depois do drop"),
            }
        }
    }

    #[tokio::test]
    async fn existing_client_keeps_working_after_server_shutdown() {
        let TestClient { _handle, mut stream, .. } = connect().await;
        // Garante que a conexão já foi aceita antes de desligar o servidor.
        stream.write_all(&build_packet(MSG_DISCOVER_SERVICES, 1, 0, &[])).await.unwrap();
        read_packet(&mut stream).await;
        drop(_handle);
        stream.write_all(&build_packet(MSG_DISCOVER_SERVICES, 2, 0, &[])).await.unwrap();
        let (hdr, _) = read_packet(&mut stream).await;
        assert_eq!((hdr[1], hdr[2]), (MSG_DISCOVER_SERVICES, 2));
    }

    // --- FTMS e telemetria ----------------------------------------------------

    #[tokio::test]
    async fn ftms_simulation_write_emits_event_and_success_indication() {
        let mut c = connect().await;
        let sim = [0x11, 0x00, 0x00, 0xC2, 0x01, 40, 51];
        c.stream.write_all(&write_char(5, CHAR_FTMS_CONTROL_POINT, &sim)).await.unwrap();
        let (ack, _) = read_until(&mut c.stream, MSG_WRITE_CHARACTERISTIC).await;
        assert_eq!(ack[3], RESP_SUCCESS);
        let (_, ind) = read_until(&mut c.stream, MSG_UNSOLICITED_NOTIFICATION).await;
        assert_eq!(&ind[..16], CHAR_FTMS_CONTROL_POINT.as_bytes());
        assert_eq!(&ind[16..], &[0x80, 0x11, 0x01]);
        let ev = next_event(&mut c.events, |e| matches!(e, DirConEvent::FtmsSimulation { .. })).await;
        assert!(matches!(ev, Some(DirConEvent::FtmsSimulation { grade_pct, .. }) if (grade_pct - 4.5).abs() < 1e-9));
    }

    #[tokio::test]
    async fn ftms_unsupported_opcode_gets_not_supported_indication() {
        let mut c = connect().await;
        c.stream.write_all(&write_char(5, CHAR_FTMS_CONTROL_POINT, &[0x05, 0x64, 0x00])).await.unwrap();
        let (_, ind) = read_until(&mut c.stream, MSG_UNSOLICITED_NOTIFICATION).await;
        assert_eq!(&ind[16..], &[0x80, 0x05, 0x02]);
    }

    /// Assina `char_uuid` e manda frames de telemetria até chegar uma notificação dela.
    async fn first_notification(c: &mut TestClient, char_uuid: Uuid, frame: TelemetryFrame) -> Vec<u8> {
        c.stream.write_all(&enable_notify(1, char_uuid)).await.unwrap();
        read_until(&mut c.stream, MSG_ENABLE_NOTIFICATIONS).await;
        for _ in 0..20 {
            let _ = c.telemetry.send(frame.clone());
            let mut hdr = [0u8; 6];
            if let Ok(Ok(_)) =
                tokio::time::timeout(Duration::from_millis(100), c.stream.read_exact(&mut hdr)).await
            {
                let len = u16::from_be_bytes([hdr[4], hdr[5]]) as usize;
                let mut body = vec![0u8; len];
                c.stream.read_exact(&mut body).await.unwrap();
                if hdr[1] == MSG_UNSOLICITED_NOTIFICATION && &body[..16] == char_uuid.as_bytes() {
                    return body[16..].to_vec();
                }
            }
        }
        panic!("notificação de {char_uuid} não chegou");
    }

    #[tokio::test]
    async fn telemetry_reaches_subscribed_indoor_bike_data() {
        let mut c = connect().await;
        let frame = TelemetryFrame { power_watts: 250, cadence_rpm: 90, speed_kmh: 33.3, ..Default::default() };
        let value = first_notification(&mut c, CHAR_INDOOR_BIKE_DATA, frame).await;
        assert_eq!(value, encode_indoor_bike_data(33.3, 90.0, 250));
    }

    #[tokio::test]
    async fn power_above_i16_range_is_clamped_not_wrapped() {
        let mut c = connect().await;
        let frame = TelemetryFrame { power_watts: 40_000, ..Default::default() };
        let value = first_notification(&mut c, CHAR_INDOOR_BIKE_DATA, frame).await;
        assert_eq!(i16::from_le_bytes([value[6], value[7]]), i16::MAX);
    }

    #[tokio::test]
    async fn hr_disconnect_sends_zero_bpm_no_contact_notification() {
        let mut c = connect().await;
        let active = TelemetryFrame { heart_rate_bpm: 150, ..Default::default() };
        let v1 = first_notification(&mut c, CHAR_HR_MEASUREMENT, active).await;
        assert_eq!(v1, vec![0x06, 150]);

        // Monitor cardíaco desligado: heart_rate_bpm cai para 0 e deve notificar contato perdido.
        let mut saw_zero = false;
        for _ in 0..10 {
            let _ = c.telemetry.send(TelemetryFrame { heart_rate_bpm: 0, ..Default::default() });
            let mut hdr = [0u8; 6];
            if let Ok(Ok(_)) =
                tokio::time::timeout(Duration::from_millis(100), c.stream.read_exact(&mut hdr)).await
            {
                let len = u16::from_be_bytes([hdr[4], hdr[5]]) as usize;
                let mut body = vec![0u8; len];
                c.stream.read_exact(&mut body).await.unwrap();
                if hdr[1] == MSG_UNSOLICITED_NOTIFICATION
                    && &body[..16] == CHAR_HR_MEASUREMENT.as_bytes()
                    && body[16..] == [0x04, 0x00]
                {
                    saw_zero = true;
                    break;
                }
            }
        }
        assert!(saw_zero, "Zwift deveria receber [0x04, 0x00] ao desligar o HRM");
    }

    #[tokio::test]
    async fn hr_subscribed_while_disconnected_sends_no_contact() {
        let mut c = connect().await;
        let v = first_notification(&mut c, CHAR_HR_MEASUREMENT, TelemetryFrame::default()).await;
        assert_eq!(v, vec![0x04, 0x00]);
    }

    #[test]
    fn ftms_only_profile_excludes_zwift_services() {
        let ftms_only = GattTable::build("MyWhoosh Trainer", DirConProfile::FtmsOnly);
        let uuids: Vec<Uuid> = ftms_only.services.iter().map(|s| s.uuid).collect();
        assert!(uuids.contains(&SVC_DEVICE_INFO));
        assert!(uuids.contains(&SVC_CYCLING_POWER));
        assert!(uuids.contains(&SVC_HEART_RATE));
        assert!(uuids.contains(&SVC_FTMS));
        assert!(!uuids.contains(&SVC_ZWIFT_FC82));
        assert!(!uuids.contains(&SVC_ZWIFT_CUSTOM));

        let zwift = GattTable::build("KICKR CORE 0001", DirConProfile::ZwiftVirtualShifting);
        let z_uuids: Vec<Uuid> = zwift.services.iter().map(|s| s.uuid).collect();
        assert!(z_uuids.contains(&SVC_ZWIFT_FC82));
        assert!(z_uuids.contains(&SVC_ZWIFT_CUSTOM));
    }

    #[test]
    fn dircon_mdns_identifiers_are_valid_for_strict_parsers() {
        // MyWhoosh (WahooDirconManager.PairDevice) converte identificadores via UInt64.Parse
        assert!(
            DIRCON_SERIAL_NUMBER.parse::<u64>().is_ok(),
            "serial-number deve ser puramente numérico"
        );
        let octets: Vec<&str> = DIRCON_MAC_ADDRESS.split(':').collect();
        assert_eq!(octets.len(), 6, "mac-address deve usar separador ':'");
        assert!(
            u64::from_str_radix(&DIRCON_MAC_ADDRESS.replace(':', ""), 16).is_ok(),
            "mac-address sem ':' deve ser hex válido para UInt64.Parse"
        );

        let table = GattTable::build("KICKR CORE 0001", DirConProfile::FtmsOnly);
        let serial_char = table.char_map.get(&CHAR_SERIAL_NUMBER).expect("serial char");
        assert_eq!(serial_char.read_value, DIRCON_SERIAL_NUMBER.as_bytes());
    }
}
