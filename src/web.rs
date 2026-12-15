//! Servidor HTTP + WebSocket (Axum) que serve a interface moderna embutida no executável.

use crate::bridge::{Bridge, SettingsUpdate};
use crate::config::ControlMode;
use crate::tui::TuiLogBuffer;
use axum::extract::State;
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::http::header;
use axum::response::IntoResponse;
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::{Deserialize, Serialize};
use std::net::SocketAddr;

const INDEX_HTML: &str = include_str!("../web/index.html");
const STYLES_CSS: &str = include_str!("../web/styles.css");
const APP_JS: &str = include_str!("../web/app.js");

#[derive(Clone)]
pub struct WebState {
    pub bridge: Bridge,
    pub log_buffer: TuiLogBuffer,
}

pub fn router(state: WebState) -> Router {
    Router::new()
        .route("/", get(serve_index))
        .route("/styles.css", get(serve_css))
        .route("/app.js", get(serve_js))
        .route("/ws", get(ws_handler))
        .route("/api/state", get(api_state))
        .route("/api/logs", get(api_logs))
        .route("/api/gear-factor", post(api_gear_factor))
        .route("/api/weight", post(api_weight))
        .route("/api/settings", post(api_settings))
        .route("/api/control-mode", post(api_control_mode))
        .route("/api/simulator", post(api_simulator))
        .route("/api/hrm", post(api_hrm))
        .route("/api/shift", post(api_shift))
        .route("/api/gear", post(api_set_gear))
        .route("/api/ant/rescan", post(api_ant_rescan))
        .route("/api/recording/toggle", post(api_recording_toggle))
        .route("/api/ble/connect", post(api_ble_connect))
        .route("/api/ble/disconnect", post(api_ble_disconnect))
        .with_state(state)
}

pub async fn start_web_server(bridge: Bridge, log_buffer: TuiLogBuffer) -> anyhow::Result<u16> {
    let app = router(WebState { bridge, log_buffer });
    // Porta padrão 7878; se estiver ocupada, escolhe automaticamente
    let listener = match tokio::net::TcpListener::bind(SocketAddr::from(([127, 0, 0, 1], 7878))).await
    {
        Ok(l) => l,
        Err(_) => tokio::net::TcpListener::bind(SocketAddr::from(([127, 0, 0, 1], 0))).await?,
    };
    let port = listener.local_addr()?.port();

    tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });

    Ok(port)
}

async fn serve_index() -> impl IntoResponse {
    (
        [
            (header::CONTENT_TYPE, "text/html; charset=utf-8"),
            (header::CACHE_CONTROL, "no-store"),
        ],
        INDEX_HTML,
    )
}

async fn serve_css() -> impl IntoResponse {
    (
        [
            (header::CONTENT_TYPE, "text/css; charset=utf-8"),
            (header::CACHE_CONTROL, "no-store"),
        ],
        STYLES_CSS,
    )
}

async fn serve_js() -> impl IntoResponse {
    (
        [
            (header::CONTENT_TYPE, "application/javascript; charset=utf-8"),
            (header::CACHE_CONTROL, "no-store"),
        ],
        APP_JS,
    )
}

async fn api_state(State(state): State<WebState>) -> impl IntoResponse {
    Json(state.bridge.snapshot().await)
}

#[derive(Serialize)]
struct LogsResp {
    lines: Vec<String>,
}

async fn api_logs(State(state): State<WebState>) -> impl IntoResponse {
    Json(LogsResp {
        lines: state.log_buffer.snapshot(),
    })
}

#[derive(Deserialize)]
struct GearFactorReq {
    gear_factor: f64,
}

async fn api_gear_factor(
    State(state): State<WebState>,
    Json(req): Json<GearFactorReq>,
) -> impl IntoResponse {
    Json(state.bridge.set_gear_factor(req.gear_factor).await)
}

#[derive(Deserialize)]
struct WeightReq {
    #[serde(default)]
    rider_weight_kg: Option<f64>,
    #[serde(default)]
    bike_weight_kg: Option<f64>,
    #[serde(default = "default_true")]
    use_custom_weight: bool,
}

fn default_true() -> bool {
    true
}

async fn api_weight(
    State(state): State<WebState>,
    Json(req): Json<WeightReq>,
) -> impl IntoResponse {
    Json(
        state
            .bridge
            .set_weights(
                req.rider_weight_kg,
                req.bike_weight_kg,
                req.use_custom_weight,
            )
            .await,
    )
}

#[derive(Deserialize)]
struct SettingsReq {
    #[serde(default)]
    min_grade_pct: Option<f64>,
    #[serde(default)]
    max_grade_pct: Option<f64>,
    #[serde(default)]
    advertised_name: Option<String>,
    #[serde(default)]
    preferred_ant_device_id: Option<u16>,
    #[serde(default)]
    preferred_hrm_device_id: Option<u16>,
}

async fn api_settings(
    State(state): State<WebState>,
    Json(req): Json<SettingsReq>,
) -> impl IntoResponse {
    Json(
        state
            .bridge
            .update_settings(SettingsUpdate {
                min_grade_pct: req.min_grade_pct,
                max_grade_pct: req.max_grade_pct,
                advertised_name: req.advertised_name,
                preferred_ant_device_id: req.preferred_ant_device_id,
                preferred_hrm_device_id: req.preferred_hrm_device_id,
            })
            .await,
    )
}

#[derive(Deserialize)]
struct ControlModeReq {
    control_mode: ControlMode,
}

async fn api_control_mode(
    State(state): State<WebState>,
    Json(req): Json<ControlModeReq>,
) -> impl IntoResponse {
    Json(state.bridge.set_control_mode(req.control_mode).await)
}

#[derive(Deserialize)]
struct SimulatorReq {
    enabled: bool,
}

async fn api_simulator(
    State(state): State<WebState>,
    Json(req): Json<SimulatorReq>,
) -> impl IntoResponse {
    Json(state.bridge.set_simulator_mode(req.enabled).await)
}

#[derive(Deserialize)]
struct HrmReq {
    enabled: bool,
}

async fn api_hrm(
    State(state): State<WebState>,
    Json(req): Json<HrmReq>,
) -> impl IntoResponse {
    Json(state.bridge.set_hrm_enabled(req.enabled).await)
}

#[derive(Deserialize)]
struct ShiftReq {
    delta: i8,
}

async fn api_shift(
    State(state): State<WebState>,
    Json(req): Json<ShiftReq>,
) -> impl IntoResponse {
    Json(state.bridge.shift_manual(req.delta).await)
}

#[derive(Deserialize)]
struct SetGearReq {
    gear: u8,
}

async fn api_set_gear(
    State(state): State<WebState>,
    Json(req): Json<SetGearReq>,
) -> impl IntoResponse {
    Json(state.bridge.set_manual_gear(req.gear).await)
}

async fn api_ant_rescan(State(state): State<WebState>) -> impl IntoResponse {
    state.bridge.trigger_ant_rescan();
    Json(state.bridge.snapshot().await)
}

async fn api_recording_toggle(State(state): State<WebState>) -> impl IntoResponse {
    Json(state.bridge.toggle_recording().await)
}

async fn api_ble_connect(State(state): State<WebState>) -> impl IntoResponse {
    Json(state.bridge.connect_ble_controller().await)
}

async fn api_ble_disconnect(State(state): State<WebState>) -> impl IntoResponse {
    Json(state.bridge.disconnect_ble_controller().await)
}

async fn ws_handler(ws: WebSocketUpgrade, State(state): State<WebState>) -> impl IntoResponse {
    ws.on_upgrade(move |socket| handle_ws(socket, state.bridge))
}

async fn handle_ws(mut socket: WebSocket, bridge: Bridge) {
    // Envia estado inicial imediato
    if let Ok(json) = serde_json::to_string(&bridge.snapshot().await)
        && socket.send(Message::Text(json.into())).await.is_err() {
            return;
        }

    let mut rx = bridge.subscribe_ui();
    loop {
        tokio::select! {
            res = rx.recv() => {
                match res {
                    Ok(snap) => {
                        if let Ok(json) = serde_json::to_string(&snap)
                            && socket.send(Message::Text(json.into())).await.is_err() {
                                break;
                            }
                    }
                    Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                    Err(_) => break,
                }
            }
            msg = socket.recv() => {
                match msg {
                    Some(Ok(Message::Close(_))) | None => break,
                    _ => {}
                }
            }
        }
    }
}
