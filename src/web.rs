//! Servidor HTTP + WebSocket (Axum) que serve a interface moderna embutida no executável.

use crate::bridge::{Bridge, MyWhooshSettingsUpdate, SettingsUpdate};
use crate::config::{ControlMode, GlobalShiftConfig, MyWhooshShiftMode, PlatformMode};
use crate::tui::TuiLogBuffer;
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::{Request, State};
use axum::http::{HeaderMap, HeaderName, HeaderValue, Method, StatusCode, header};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::{Deserialize, Serialize};
use std::net::SocketAddr;
mod route_logs;

const INDEX_HTML: &str = include_str!("../web/index.html");
const STYLES_CSS: &str = include_str!("../web/styles.css");
const APP_JS: &str = include_str!("../web/app.js");

const HEADER_AC_ALLOW_PNA: HeaderName =
    HeaderName::from_static("access-control-allow-private-network");

#[derive(Clone)]
pub struct WebState {
    pub bridge: Bridge,
    pub log_buffer: TuiLogBuffer,
}

pub fn router(state: WebState) -> Router {
    Router::new()
        .route("/", get(serve_index))
        .route(
            "/hud",
            get(|| async { axum::response::Html(include_str!("../web/hud.html")) }),
        )
        .route("/styles.css", get(serve_css))
        .route("/app.js", get(serve_js))
        .route(
            "/routes.js",
            get(|| async {
                (
                    [(header::CONTENT_TYPE, "application/javascript; charset=utf-8")],
                    include_str!("../web/routes.js"),
                )
            }),
        )
        .route(
            "/routes.json",
            get(|| async {
                (
                    [(header::CONTENT_TYPE, "application/json")],
                    include_str!("../web/routes.json"),
                )
            }),
        )
        .route(
            "/route-panel",
            get(|| async { axum::response::Html(include_str!("../web/route-panel.html")) }),
        )
        .route("/api/route-log/{slot}", get(route_logs::timeline))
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
        .route("/api/global-shift", post(api_global_shift))
        .route("/api/zones", post(api_zones))
        .route(
            "/zones.js",
            get(|| async {
                (
                    [(header::CONTENT_TYPE, "application/javascript; charset=utf-8")],
                    include_str!("../web/zones.js"),
                )
            }),
        )
        .route(
            "/api/signal",
            get(|| async { Json(crate::signal::snapshot()) }),
        )
        .route(
            "/api/signal/reset",
            post(|| async {
                crate::signal::reset();
                Json(crate::signal::snapshot())
            }),
        )
        .route(
            "/api/global-shift/status",
            get(|| async { Json(crate::global_shift::status()) }),
        )
        .route("/api/ant/rescan", post(api_ant_rescan))
        .route("/api/recording/toggle", post(api_recording_toggle))
        .route("/api/ble/connect", post(api_ble_connect))
        .route("/api/ble/disconnect", post(api_ble_disconnect))
        .route("/api/platform", post(api_platform))
        .route("/api/mywhoosh/settings", post(api_mywhoosh_settings))
        .with_state(state)
        .layer(middleware::from_fn(cors_middleware))
}

/// Verifica se o cabeçalho `Origin` pertence a uma origem local de loopback
/// (`127.0.0.1`, `localhost`, `[::1]`).
pub fn is_allowed_origin(origin: &str) -> bool {
    let Some(rest) = origin.strip_prefix("http://") else {
        return false;
    };

    if matches!(rest, "127.0.0.1" | "localhost" | "[::1]") {
        return true;
    }

    let port_str = rest
        .strip_prefix("127.0.0.1:")
        .or_else(|| rest.strip_prefix("localhost:"))
        .or_else(|| rest.strip_prefix("[::1]:"));

    let Some(port_str) = port_str else {
        return false;
    };

    !port_str.is_empty()
        && !port_str.starts_with('0')
        && port_str.bytes().all(|b| b.is_ascii_digit())
        && port_str.parse::<u16>().is_ok()
}

fn ws_origin_allowed(headers: &HeaderMap) -> bool {
    match headers.get(header::ORIGIN) {
        None => true,
        Some(val) => val.to_str().ok().is_some_and(is_allowed_origin),
    }
}

async fn cors_middleware(req: Request, next: Next) -> Response {
    let origin = req
        .headers()
        .get(header::ORIGIN)
        .and_then(|v| v.to_str().ok())
        .map(str::to_owned);

    let allowed_origin = origin
        .as_deref()
        .filter(|o| is_allowed_origin(o))
        .and_then(|o| HeaderValue::from_str(o).ok());

    if req.method() == Method::OPTIONS {
        if let Some(orig_hdr) = allowed_origin {
            let mut resp = StatusCode::NO_CONTENT.into_response();
            let h = resp.headers_mut();
            h.insert(header::ACCESS_CONTROL_ALLOW_ORIGIN, orig_hdr);
            h.insert(
                header::VARY,
                HeaderValue::from_static("Origin, Access-Control-Request-Private-Network"),
            );
            h.insert(
                header::ACCESS_CONTROL_ALLOW_METHODS,
                HeaderValue::from_static("GET, POST, OPTIONS"),
            );
            h.insert(
                header::ACCESS_CONTROL_ALLOW_HEADERS,
                HeaderValue::from_static("Content-Type"),
            );
            h.insert(header::ACCESS_CONTROL_MAX_AGE, HeaderValue::from_static("600"));
            h.insert(HEADER_AC_ALLOW_PNA, HeaderValue::from_static("true"));
            return resp;
        }

        if origin.is_some() {
            let mut resp = StatusCode::FORBIDDEN.into_response();
            resp.headers_mut().insert(
                header::VARY,
                HeaderValue::from_static("Origin, Access-Control-Request-Private-Network"),
            );
            return resp;
        }

        return StatusCode::NO_CONTENT.into_response();
    }

    let mut resp = next.run(req).await;
    if let Some(orig_hdr) = allowed_origin {
        let h = resp.headers_mut();
        h.insert(header::ACCESS_CONTROL_ALLOW_ORIGIN, orig_hdr);
        h.insert(
            header::VARY,
            HeaderValue::from_static("Origin, Access-Control-Request-Private-Network"),
        );
        h.insert(HEADER_AC_ALLOW_PNA, HeaderValue::from_static("true"));
    }
    resp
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
struct ZonesReq {
    #[serde(default)]
    ftp_w: u16,
    #[serde(default)]
    max_hr_bpm: u8,
}

async fn api_zones(State(state): State<WebState>, Json(req): Json<ZonesReq>) -> impl IntoResponse {
    Json(state.bridge.set_zones(req.ftp_w, req.max_hr_bpm).await)
}

async fn api_global_shift(
    State(state): State<WebState>,
    Json(req): Json<GlobalShiftConfig>,
) -> impl IntoResponse {
    Json(state.bridge.set_global_shift(req).await)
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

#[derive(Deserialize)]
struct PlatformReq {
    mode: PlatformMode,
}

async fn api_platform(
    State(state): State<WebState>,
    Json(req): Json<PlatformReq>,
) -> impl IntoResponse {
    Json(state.bridge.switch_platform(req.mode).await)
}

#[derive(Deserialize)]
struct MyWhooshSettingsReq {
    #[serde(default)]
    shift_mode: Option<MyWhooshShiftMode>,
    #[serde(default)]
    dircon_enabled: Option<bool>,
    #[serde(default)]
    obc_name: Option<String>,
}

async fn api_mywhoosh_settings(
    State(state): State<WebState>,
    Json(req): Json<MyWhooshSettingsReq>,
) -> impl IntoResponse {
    Json(
        state
            .bridge
            .update_mywhoosh_settings(MyWhooshSettingsUpdate {
                shift_mode: req.shift_mode,
                dircon_enabled: req.dircon_enabled,
                obc_name: req.obc_name,
            })
            .await,
    )
}

async fn ws_handler(
    headers: HeaderMap,
    ws: WebSocketUpgrade,
    State(state): State<WebState>,
) -> Response {
    if !ws_origin_allowed(&headers) {
        return (StatusCode::FORBIDDEN, "Origin not allowed").into_response();
    }
    ws.on_upgrade(move |socket| handle_ws(socket, state.bridge))
        .into_response()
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

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::{TcpListener, TcpStream};

    async fn send_raw_http(addr: SocketAddr, request: &str) -> String {
        let mut stream = TcpStream::connect(addr).await.unwrap();
        stream.write_all(request.as_bytes()).await.unwrap();
        stream.flush().await.unwrap();
        let mut buf = Vec::new();
        stream.read_to_end(&mut buf).await.unwrap();
        String::from_utf8_lossy(&buf).into_owned()
    }

    async fn spawn_test_cors_server() -> SocketAddr {
        let app = Router::new()
            .route("/api/state", get(|| async { Json(serde_json::json!({"ok": true})) }))
            .route(
                "/ws",
                get(|headers: HeaderMap| async move {
                    if !ws_origin_allowed(&headers) {
                        return (StatusCode::FORBIDDEN, "Origin not allowed").into_response();
                    }
                    StatusCode::OK.into_response()
                }),
            )
            .layer(middleware::from_fn(cors_middleware));

        let listener = TcpListener::bind(SocketAddr::from(([127, 0, 0, 1], 0)))
            .await
            .unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            let _ = axum::serve(listener, app).await;
        });
        addr
    }

    #[test]
    fn allowed_origin_validation_is_strict() {
        assert!(is_allowed_origin("http://127.0.0.1"));
        assert!(is_allowed_origin("http://127.0.0.1:7878"));
        assert!(is_allowed_origin("http://localhost"));
        assert!(is_allowed_origin("http://localhost:8080"));
        assert!(is_allowed_origin("http://[::1]:7878"));

        assert!(!is_allowed_origin("https://andrelima-arch.github.io"));
        assert!(!is_allowed_origin("http://andrelima-arch.github.io"));
        assert!(!is_allowed_origin("https://evil.example"));
        assert!(!is_allowed_origin("http://127.0.0.1:0"));
        assert!(!is_allowed_origin("http://127.0.0.1:07878"));
        assert!(!is_allowed_origin("http://127.0.0.1:70000"));
        assert!(!is_allowed_origin("http://localhost.evil.com"));
        assert!(!is_allowed_origin("null"));
        assert!(!is_allowed_origin(""));
    }

    #[tokio::test]
    async fn cors_preflight_allows_loopback_and_blocks_external_origins() {
        let addr = spawn_test_cors_server().await;

        let allowed_req = format!(
            "OPTIONS /api/state HTTP/1.1\r\nHost: {addr}\r\nOrigin: http://127.0.0.1:7878\r\nAccess-Control-Request-Method: POST\r\nAccess-Control-Request-Headers: Content-Type\r\nConnection: close\r\n\r\n"
        );
        let allowed_resp = send_raw_http(addr, &allowed_req).await;
        assert!(allowed_resp.starts_with("HTTP/1.1 204"), "resp={allowed_resp}");
        let lower = allowed_resp.to_ascii_lowercase();
        assert!(lower.contains("access-control-allow-origin: http://127.0.0.1:7878"));
        assert!(lower.contains("access-control-allow-methods: get, post, options"));
        assert!(lower.contains("vary: origin, access-control-request-private-network"));

        let blocked_req = format!(
            "OPTIONS /api/state HTTP/1.1\r\nHost: {addr}\r\nOrigin: https://evil.example\r\nAccess-Control-Request-Method: POST\r\nConnection: close\r\n\r\n"
        );
        let blocked_resp = send_raw_http(addr, &blocked_req).await;
        assert!(blocked_resp.starts_with("HTTP/1.1 403"), "resp={blocked_resp}");
        assert!(!blocked_resp.to_ascii_lowercase().contains("access-control-allow-origin"));
    }

    #[tokio::test]
    async fn cors_get_and_ws_origin_rules_work_as_expected() {
        let addr = spawn_test_cors_server().await;

        let local_get = send_raw_http(
            addr,
            &format!(
                "GET /api/state HTTP/1.1\r\nHost: {addr}\r\nOrigin: http://localhost:7878\r\nConnection: close\r\n\r\n"
            ),
        )
        .await;
        assert!(local_get.starts_with("HTTP/1.1 200"), "resp={local_get}");
        assert!(
            local_get
                .to_ascii_lowercase()
                .contains("access-control-allow-origin: http://localhost:7878")
        );

        let evil_get = send_raw_http(
            addr,
            &format!(
                "GET /api/state HTTP/1.1\r\nHost: {addr}\r\nOrigin: https://evil.example\r\nConnection: close\r\n\r\n"
            ),
        )
        .await;
        assert!(evil_get.starts_with("HTTP/1.1 200"), "resp={evil_get}");
        assert!(!evil_get.to_ascii_lowercase().contains("access-control-allow-origin"));

        let ws_no_origin = send_raw_http(
            addr,
            &format!("GET /ws HTTP/1.1\r\nHost: {addr}\r\nConnection: close\r\n\r\n"),
        )
        .await;
        assert!(ws_no_origin.starts_with("HTTP/1.1 200"), "resp={ws_no_origin}");

        let ws_evil = send_raw_http(
            addr,
            &format!(
                "GET /ws HTTP/1.1\r\nHost: {addr}\r\nOrigin: https://evil.example\r\nConnection: close\r\n\r\n"
            ),
        )
        .await;
        assert!(ws_evil.starts_with("HTTP/1.1 403"), "resp={ws_evil}");
    }
}
