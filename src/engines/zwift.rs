//! Motor isolado do Zwift (Direct Connect FTMS + Marcha Virtual nativa `FC82`).
//!
//! Este módulo não importa `openbikecontrol` nem `engines::mywhoosh`, mantendo o
//! protocolo do Zwift completamente isolado.

use crate::dircon::{
    DirConEvent, DirConHandle, DirConProfile, TelemetryFrame, start_dircon_server_with_profile,
};
use tokio::sync::{broadcast, mpsc};

/// Handles de rede mantidos enquanto o motor Zwift está ativo.
pub struct ZwiftEngineHandles {
    pub dircon: DirConHandle,
}

impl ZwiftEngineHandles {
    pub fn stop(self) {
        self.dircon.close_clients();
        drop(self.dircon);
    }

    pub fn reannounce_mdns(&self) {
        self.dircon.reannounce_mdns();
    }
}

/// Sobe o servidor DirCon completo do Zwift (`DirConProfile::ZwiftVirtualShifting`).
pub async fn start_zwift_engine(
    advertised_name: String,
    dircon_ev_tx: mpsc::UnboundedSender<DirConEvent>,
    dircon_tel_tx: broadcast::Sender<TelemetryFrame>,
    enable_mdns: bool,
) -> anyhow::Result<ZwiftEngineHandles> {
    let dircon = start_dircon_server_with_profile(
        advertised_name,
        dircon_ev_tx,
        dircon_tel_tx,
        enable_mdns,
        DirConProfile::ZwiftVirtualShifting,
    )
    .await?;
    Ok(ZwiftEngineHandles { dircon })
}
