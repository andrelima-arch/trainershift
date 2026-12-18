//! Motor isolado do MyWhoosh (OpenBikeControl mDNS/TCP + DirCon FTMS opcional).
//!
//! Este módulo não importa `zwift_proto` nem `engines::zwift`: traduz os eventos brutos
//! do controle Zwift Play (`ZwiftControllerState`) para o protocolo aberto OpenBikeControl
//! e evita dupla marcha virtual quando `MyShift` está ativo no MyWhoosh.

use crate::ble_shifter::{AnalogAxisHysteresis, AnalogDirection, ZwiftControllerState};
use crate::config::MyWhooshShiftMode;
use crate::dircon::{
    DirConEvent, DirConHandle, DirConProfile, TelemetryFrame, start_dircon_server_with_profile,
};
use crate::openbikecontrol::{
    ButtonStateUpdate, ObcAppInfo, ObcDeviceStatus, ObcEvent, ObcOutboundFrame,
    OpenBikeControlHandle, button_id, start_openbikecontrol_server,
};
use serde::Serialize;
use std::collections::HashSet;
use std::sync::Arc;
use tokio::sync::{RwLock, broadcast, mpsc};

/// Handles de rede mantidos enquanto o motor MyWhoosh está ativo.
pub struct MyWhooshEngineHandles {
    pub obc: OpenBikeControlHandle,
    pub dircon_ftms: Option<DirConHandle>,
}

impl MyWhooshEngineHandles {
    pub fn stop(self) {
        if let Some(dircon) = self.dircon_ftms {
            dircon.close_clients();
            drop(dircon);
        }
        drop(self.obc);
    }

    pub fn reannounce_mdns(&self) {
        self.obc.reannounce_mdns();
        if let Some(ref dircon) = self.dircon_ftms {
            dircon.reannounce_mdns();
        }
    }
}

/// Sobe o servidor OpenBikeControl e, opcionalmente, o DirCon FTMS puro (sem `FC82`).
#[allow(clippy::too_many_arguments)]
pub async fn start_mywhoosh_engine(
    obc_advertised_name: String,
    dircon_enabled: bool,
    dircon_advertised_name: String,
    dircon_ev_tx: mpsc::UnboundedSender<DirConEvent>,
    dircon_tel_tx: broadcast::Sender<TelemetryFrame>,
    obc_ev_tx: mpsc::UnboundedSender<ObcEvent>,
    obc_out_tx: broadcast::Sender<ObcOutboundFrame>,
    obc_status: Arc<RwLock<ObcDeviceStatus>>,
    enable_mdns: bool,
) -> anyhow::Result<MyWhooshEngineHandles> {
    let obc = start_openbikecontrol_server(
        obc_advertised_name,
        obc_ev_tx,
        obc_out_tx,
        obc_status,
        enable_mdns,
    )
    .await?;

    let dircon_ftms = if dircon_enabled {
        Some(
            start_dircon_server_with_profile(
                dircon_advertised_name,
                dircon_ev_tx,
                dircon_tel_tx,
                enable_mdns,
                DirConProfile::FtmsOnly,
            )
            .await?,
        )
    } else {
        None
    };

    Ok(MyWhooshEngineHandles { obc, dircon_ftms })
}

/// Snapshot serializado na UI para o modo MyWhoosh.
#[derive(Debug, Clone, Default, Serialize)]
pub struct MyWhooshSnapshot {
    pub obc_advertised_name: String,
    pub obc_port: u16,
    pub obc_connected: bool,
    pub obc_app_name: Option<String>,
    pub obc_last_action: Option<String>,
    pub dircon_ftms_active: bool,
    pub dircon_ftms_connected: bool,
    pub controller_battery_pct: Option<u8>,
    pub controller_state: ZwiftControllerState,
}

/// Saída produzida ao mapear um novo estado do Zwift Play no motor MyWhoosh.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MappedControllerOutput {
    /// Mudanças de estado de botão/eixo para enviar em um frame `0x01` OpenBikeControl.
    pub obc_updates: Vec<ButtonStateUpdate>,
    /// Delta de marcha local (`+1` / `-1`) quando `MyWhooshShiftMode::LocalGears` está ativo.
    pub local_shift_delta: i8,
    /// Rótulo amigável da última ação disparada (ex.: `"Shift Up"`, `"Steer Left"`, `"Brake"`).
    pub action_label: Option<String>,
}

/// Estado lógico normalizado já mapeado para IDs OpenBikeControl (usado para diff).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct MappedObcState {
    shift_up: bool,
    shift_down: bool,
    nav_up: bool,
    nav_down: bool,
    nav_left: bool,
    nav_right: bool,
    select: bool,
    back: bool,
    camera: bool,
    emote: bool,
    steer_left: bool,
    steer_right: bool,
    brake_state: u8,
}

/// Traduz `ZwiftControllerState` → comandos OpenBikeControl com histerese e supressão de duplicatas.
#[derive(Debug, Default)]
pub struct MyWhooshControllerMapper {
    left_axis: AnalogAxisHysteresis,
    right_axis: AnalogAxisHysteresis,
    prev_obc: MappedObcState,
    prev_raw_shift_up: bool,
    prev_raw_shift_down: bool,
}

impl MyWhooshControllerMapper {
    pub fn reset(&mut self) {
        self.left_axis = AnalogAxisHysteresis::default();
        self.right_axis = AnalogAxisHysteresis::default();
        self.prev_obc = MappedObcState::default();
        self.prev_raw_shift_up = false;
        self.prev_raw_shift_down = false;
    }

    /// Processa um novo `ZwiftControllerState` conforme o `shift_mode` atual.
    pub fn map(
        &mut self,
        ctrl: ZwiftControllerState,
        shift_mode: MyWhooshShiftMode,
    ) -> MappedControllerOutput {
        let left_dir = self.left_axis.update(ctrl.analog_left);
        let right_dir = self.right_axis.update(ctrl.analog_right);

        // Paddles analógicos: empurrar para fora (+) = direção; puxar para dentro (-) = freio proporcional
        let steer_left = left_dir == AnalogDirection::Positive;
        let steer_right = right_dir == AnalogDirection::Positive;

        let brake_pct = {
            let l = if left_dir == AnalogDirection::Negative {
                ctrl.analog_left.unsigned_abs().min(100) as u8
            } else {
                0
            };
            let r = if right_dir == AnalogDirection::Negative {
                ctrl.analog_right.unsigned_abs().min(100) as u8
            } else {
                0
            };
            l.max(r)
        };
        let brake_state = ButtonStateUpdate::analog_percent(button_id::BRAKE, brake_pct).state;

        let raw_shift_up = ctrl.shift_up();
        let raw_shift_down = ctrl.shift_down();

        let (obc_shift_up, obc_shift_down, local_shift_delta) = match shift_mode {
            MyWhooshShiftMode::Myshift => (raw_shift_up, raw_shift_down, 0),
            MyWhooshShiftMode::LocalGears => {
                let mut delta: i8 = 0;
                if raw_shift_up && !self.prev_raw_shift_up {
                    delta += 1;
                }
                if raw_shift_down && !self.prev_raw_shift_down {
                    delta -= 1;
                }
                (false, false, delta)
            }
        };

        self.prev_raw_shift_up = raw_shift_up;
        self.prev_raw_shift_down = raw_shift_down;

        let next = MappedObcState {
            shift_up: obc_shift_up,
            shift_down: obc_shift_down,
            nav_up: ctrl.dpad_up,
            nav_down: ctrl.dpad_down,
            nav_left: ctrl.dpad_left,
            nav_right: ctrl.dpad_right,
            select: ctrl.button_a,
            back: ctrl.button_b,
            camera: ctrl.button_y,
            emote: ctrl.button_z,
            steer_left,
            steer_right,
            brake_state,
        };

        let mut obc_updates = Vec::new();
        let mut action_label: Option<String> = None;

        let mut push_digital = |id: u8, prev: bool, curr: bool| {
            if prev != curr {
                obc_updates.push(ButtonStateUpdate::digital(id, curr));
                if curr {
                    action_label = Some(button_id::display_name(id).to_string());
                }
            }
        };

        push_digital(button_id::SHIFT_UP, self.prev_obc.shift_up, next.shift_up);
        push_digital(button_id::SHIFT_DOWN, self.prev_obc.shift_down, next.shift_down);
        push_digital(button_id::NAV_UP, self.prev_obc.nav_up, next.nav_up);
        push_digital(button_id::NAV_DOWN, self.prev_obc.nav_down, next.nav_down);
        push_digital(button_id::NAV_LEFT, self.prev_obc.nav_left, next.nav_left);
        push_digital(button_id::NAV_RIGHT, self.prev_obc.nav_right, next.nav_right);
        push_digital(button_id::SELECT, self.prev_obc.select, next.select);
        push_digital(button_id::BACK, self.prev_obc.back, next.back);
        push_digital(button_id::CAMERA_VIEW, self.prev_obc.camera, next.camera);
        push_digital(button_id::EMOTE, self.prev_obc.emote, next.emote);
        push_digital(button_id::STEER_LEFT, self.prev_obc.steer_left, next.steer_left);
        push_digital(button_id::STEER_RIGHT, self.prev_obc.steer_right, next.steer_right);

        if self.prev_obc.brake_state != next.brake_state {
            obc_updates.push(ButtonStateUpdate {
                button_id: button_id::BRAKE,
                state: next.brake_state,
            });
            if next.brake_state > 0 {
                action_label = Some(format!("Brake {}%", brake_pct));
            }
        }

        if action_label.is_none() && local_shift_delta != 0 {
            action_label = Some(if local_shift_delta > 0 {
                "Local Shift Up".into()
            } else {
                "Local Shift Down".into()
            });
        }

        self.prev_obc = next;

        MappedControllerOutput {
            obc_updates,
            local_shift_delta,
            action_label,
        }
    }
}

/// Estado de sessão do motor MyWhoosh mantido pelo `Bridge`.
#[derive(Debug, Default)]
pub struct MyWhooshSessionState {
    pub obc_advertised_name: String,
    pub obc_port: u16,
    pub dircon_ftms_active: bool,
    pub connected_obc_clients: HashSet<u64>,
    pub app_info: Option<ObcAppInfo>,
    pub last_action: Option<String>,
    pub controller_battery_pct: Option<u8>,
    pub controller_state: ZwiftControllerState,
    pub mapper: MyWhooshControllerMapper,
}

impl MyWhooshSessionState {
    pub fn reset_network_session(&mut self) {
        self.connected_obc_clients.clear();
        self.app_info = None;
        self.last_action = None;
        self.mapper.reset();
    }

    pub fn on_controller_disconnected(&mut self) {
        self.controller_battery_pct = None;
        self.controller_state = ZwiftControllerState::default();
        self.mapper.reset();
    }

    pub fn app_display_name(&self) -> Option<String> {
        let info = self.app_info.as_ref()?;
        let id = info.app_id.trim();
        let ver = info.app_version.trim();
        match (id.is_empty(), ver.is_empty()) {
            (true, true) => None,
            (false, true) => Some(id.to_string()),
            (true, false) => Some(ver.to_string()),
            (false, false) => Some(format!("{} {}", id, ver)),
        }
    }

    pub fn snapshot(&self, dircon_ftms_connected: bool) -> MyWhooshSnapshot {
        MyWhooshSnapshot {
            obc_advertised_name: self.obc_advertised_name.clone(),
            obc_port: self.obc_port,
            obc_connected: !self.connected_obc_clients.is_empty(),
            obc_app_name: self.app_display_name(),
            obc_last_action: self.last_action.clone(),
            dircon_ftms_active: self.dircon_ftms_active,
            dircon_ftms_connected,
            controller_battery_pct: self.controller_battery_pct,
            controller_state: self.controller_state,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn myshift_mode_forwards_shifts_to_obc_without_local_shift() {
        let mut mapper = MyWhooshControllerMapper::default();
        let pressed = ZwiftControllerState {
            shift_up_right: true,
            ..Default::default()
        };
        let out = mapper.map(pressed, MyWhooshShiftMode::Myshift);
        assert_eq!(out.local_shift_delta, 0);
        assert_eq!(
            out.obc_updates,
            vec![ButtonStateUpdate::digital(button_id::SHIFT_UP, true)]
        );
        assert_eq!(out.action_label.as_deref(), Some("Shift Up"));

        // Pacote repetido idêntico não gera spam no TCP
        let repeat = mapper.map(pressed, MyWhooshShiftMode::Myshift);
        assert!(repeat.obc_updates.is_empty());
        assert_eq!(repeat.local_shift_delta, 0);

        // Soltar emite estado 0x00
        let released = mapper.map(ZwiftControllerState::default(), MyWhooshShiftMode::Myshift);
        assert_eq!(
            released.obc_updates,
            vec![ButtonStateUpdate::digital(button_id::SHIFT_UP, false)]
        );
    }

    #[test]
    fn local_gears_mode_intercepts_shifts_and_still_forwards_nav_steer_brake() {
        let mut mapper = MyWhooshControllerMapper::default();
        let ctrl = ZwiftControllerState {
            shift_up_right: true,
            button_a: true,
            button_y: true,
            dpad_up: true,
            analog_left: 60,
            ..Default::default()
        };

        let out = mapper.map(ctrl, MyWhooshShiftMode::LocalGears);
        assert_eq!(out.local_shift_delta, 1);
        assert!(
            !out.obc_updates
                .iter()
                .any(|u| u.button_id == button_id::SHIFT_UP || u.button_id == button_id::SHIFT_DOWN),
            "LocalGears não pode enviar Shift Up/Down ao MyWhoosh"
        );
        assert!(out
            .obc_updates
            .contains(&ButtonStateUpdate::digital(button_id::SELECT, true)));
        assert!(out
            .obc_updates
            .contains(&ButtonStateUpdate::digital(button_id::CAMERA_VIEW, true)));
        assert!(out
            .obc_updates
            .contains(&ButtonStateUpdate::digital(button_id::NAV_UP, true)));
        assert!(out
            .obc_updates
            .contains(&ButtonStateUpdate::digital(button_id::STEER_LEFT, true)));

        // Segurar o botão não repete troca local (somente borda de subida)
        let held = mapper.map(ctrl, MyWhooshShiftMode::LocalGears);
        assert_eq!(held.local_shift_delta, 0);
        assert!(held.obc_updates.is_empty());
    }

    #[test]
    fn switching_shift_mode_while_button_held_releases_obc_shift() {
        let mut mapper = MyWhooshControllerMapper::default();
        let held = ZwiftControllerState {
            shift_up_left: true,
            ..Default::default()
        };

        let first = mapper.map(held, MyWhooshShiftMode::Myshift);
        assert_eq!(
            first.obc_updates,
            vec![ButtonStateUpdate::digital(button_id::SHIFT_DOWN, true)]
        );

        // Troca de modo com botão ainda pressionado solta SHIFT_DOWN no OBC para não travar no MyWhoosh
        let switched = mapper.map(held, MyWhooshShiftMode::LocalGears);
        assert_eq!(
            switched.obc_updates,
            vec![ButtonStateUpdate::digital(button_id::SHIFT_DOWN, false)]
        );
        assert_eq!(switched.local_shift_delta, 0);
    }

    #[test]
    fn analog_paddles_map_steer_and_proportional_brake_with_hysteresis() {
        let mut mapper = MyWhooshControllerMapper::default();

        // Abaixo do limiar: neutro
        let quiet = mapper.map(
            ZwiftControllerState {
                analog_left: 20,
                analog_right: -20,
                ..Default::default()
            },
            MyWhooshShiftMode::Myshift,
        );
        assert!(quiet.obc_updates.is_empty());

        // Direita positivo >= 25 → Steer Right; Esquerda negativo <= -25 → Brake proporcional
        let active = mapper.map(
            ZwiftControllerState {
                analog_left: -80,
                analog_right: 50,
                ..Default::default()
            },
            MyWhooshShiftMode::Myshift,
        );
        assert!(active
            .obc_updates
            .contains(&ButtonStateUpdate::digital(button_id::STEER_RIGHT, true)));
        assert!(active
            .obc_updates
            .contains(&ButtonStateUpdate::analog_percent(button_id::BRAKE, 80)));

        // Retorna ao repouso -> solta Steer Right e Brake (0x00)
        let release = mapper.map(ZwiftControllerState::default(), MyWhooshShiftMode::Myshift);
        assert!(release
            .obc_updates
            .contains(&ButtonStateUpdate::digital(button_id::STEER_RIGHT, false)));
        assert!(release.obc_updates.contains(&ButtonStateUpdate {
            button_id: button_id::BRAKE,
            state: 0x00,
        }));
    }
}
