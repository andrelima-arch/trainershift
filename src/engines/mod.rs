//! Motores de plataforma 100% isolados entre si:
//! - `engines::zwift`: DirCon FTMS + Marcha Virtual nativa da Zwift (`FC82`)
//! - `engines::mywhoosh`: OpenBikeControl (`_openbikecontrol._tcp`) + DirCon FTMS opcional
//!
//! Os dois módulos nunca se importam mutuamente; o `Bridge` atua apenas como host/switcher
//! sobre o núcleo compartilhado de hardware (ANT+ FE-C, BLE Zwift Play, física e logs).

pub mod mywhoosh;
pub mod zwift;

use crate::config::{AppConfig, PlatformMode};
use crate::dircon::{DirConEvent, TelemetryFrame};
use crate::openbikecontrol::{ObcDeviceStatus, ObcEvent, ObcOutboundFrame};
use std::sync::Arc;
use tokio::sync::{RwLock, broadcast, mpsc};

/// Handles de rede/protocolo do motor atualmente ativo.
pub enum ActiveEngineHandles {
    None,
    Zwift(zwift::ZwiftEngineHandles),
    Mywhoosh(mywhoosh::MyWhooshEngineHandles),
}

impl ActiveEngineHandles {
    /// Fecha clientes ativos, libera portas TCP e desregistra mDNS do motor atual.
    pub fn stop(&mut self) {
        match std::mem::replace(self, Self::None) {
            Self::None => {}
            Self::Zwift(h) => h.stop(),
            Self::Mywhoosh(h) => h.stop(),
        }
    }

    /// Reanuncia os serviços mDNS do motor ativo (usado em rescan manual).
    pub fn reannounce_mdns(&self) {
        match self {
            Self::None => {}
            Self::Zwift(h) => h.reannounce_mdns(),
            Self::Mywhoosh(h) => h.reannounce_mdns(),
        }
    }
}

/// Resumo de inicialização de um motor para atualizar estado/logs no `Bridge`.
#[derive(Debug, Clone)]
pub struct EngineStartInfo {
    pub advertised_dircon_name: String,
    pub obc_advertised_name: String,
    pub obc_port: u16,
    pub dircon_ftms_active: bool,
    pub startup_log: String,
}

/// Inicia o motor correspondente à plataforma configurada.
#[allow(clippy::too_many_arguments)]
pub async fn start_engine(
    config: &AppConfig,
    dircon_ev_tx: mpsc::UnboundedSender<DirConEvent>,
    dircon_tel_tx: broadcast::Sender<TelemetryFrame>,
    obc_ev_tx: mpsc::UnboundedSender<ObcEvent>,
    obc_out_tx: broadcast::Sender<ObcOutboundFrame>,
    obc_status: Arc<RwLock<ObcDeviceStatus>>,
    enable_mdns: bool,
) -> anyhow::Result<(ActiveEngineHandles, EngineStartInfo)> {
    match config.platform_mode {
        PlatformMode::Zwift => {
            let handles = zwift::start_zwift_engine(
                config.advertised_name.clone(),
                dircon_ev_tx,
                dircon_tel_tx,
                enable_mdns,
            )
            .await?;
            let dircon_name = handles.dircon.advertised_name.clone();
            let info = EngineStartInfo {
                advertised_dircon_name: dircon_name.clone(),
                obc_advertised_name: config.mywhoosh_obc_name.clone(),
                obc_port: 0,
                dircon_ftms_active: false,
                startup_log: format!(
                    "Motor Zwift ativo como '{}' — abra o Zwift e pareie via rede/Wi-Fi.",
                    dircon_name
                ),
            };
            Ok((ActiveEngineHandles::Zwift(handles), info))
        }
        PlatformMode::Mywhoosh => {
            let handles = mywhoosh::start_mywhoosh_engine(
                config.mywhoosh_obc_name.clone(),
                config.mywhoosh_dircon_enabled,
                config.advertised_name.clone(),
                dircon_ev_tx,
                dircon_tel_tx,
                obc_ev_tx,
                obc_out_tx,
                obc_status,
                enable_mdns,
            )
            .await?;
            let obc_name = handles.obc.advertised_name.clone();
            let obc_port = handles.obc.port;
            let dircon_active = handles.dircon_ftms.is_some();
            let dircon_name = handles
                .dircon_ftms
                .as_ref()
                .map(|d| d.advertised_name.clone())
                .unwrap_or_else(|| config.advertised_name.clone());
            let startup_log = if dircon_active {
                format!(
                    "Motor MyWhoosh ativo: OpenBikeControl '{}' (porta {}) + Rolo DirCon FTMS '{}'.",
                    obc_name, obc_port, dircon_name
                )
            } else {
                format!(
                    "Motor MyWhoosh ativo: OpenBikeControl '{}' (porta {}, somente controle).",
                    obc_name, obc_port
                )
            };
            let info = EngineStartInfo {
                advertised_dircon_name: dircon_name,
                obc_advertised_name: obc_name,
                obc_port,
                dircon_ftms_active: dircon_active,
                startup_log,
            };
            Ok((ActiveEngineHandles::Mywhoosh(handles), info))
        }
    }
}
