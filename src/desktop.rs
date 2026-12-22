//! Camada de janela desktop nativa (Windows WebView2 via `tao` + `wry`).
//!
//! Abre a interface gráfica moderna (Neumorphic Soft-UI) em uma janela nativa
//! independente, mantendo o aplicativo como um único executável sem depender de
//! janelas de navegador ou das limitações visuais do PowerShell/CMD.

use anyhow::{Context, Result};
use std::path::PathBuf;
use tao::dpi::LogicalSize;
use tao::event::{Event, WindowEvent};
use tao::event_loop::{ControlFlow, EventLoopBuilder, EventLoopProxy, EventLoopWindowTarget};
use tao::platform::run_return::EventLoopExtRunReturn;
use tao::window::{Icon, Window, WindowBuilder, WindowId};
use wry::{WebContext, WebViewBuilder};

#[cfg(target_os = "windows")]
mod win_console {
    use std::ffi::c_void;

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetConsoleWindow() -> *mut c_void;
        fn GetConsoleProcessList(lpdw_process_list: *mut u32, dw_process_count: u32) -> u32;
    }

    #[link(name = "user32")]
    unsafe extern "system" {
        fn ShowWindow(h_wnd: *mut c_void, n_cmd_show: i32) -> i32;
    }

    /// Se o executável foi aberto por duplo clique no Explorer (console dedicado apenas
    /// a este processo), oculta a janela preta de console para deixar somente a UI moderna.
    /// Se foi iniciado dentro do PowerShell / Windows Terminal, mantém o terminal intocado.
    pub fn hide_owned_console_if_standalone() {
        unsafe {
            let mut pids = [0u32; 4];
            let count = GetConsoleProcessList(pids.as_mut_ptr(), pids.len() as u32);
            if count <= 1 {
                let hwnd = GetConsoleWindow();
                if !hwnd.is_null() {
                    const SW_HIDE: i32 = 0;
                    ShowWindow(hwnd, SW_HIDE);
                }
            }
        }
    }
}

/// Gera um ícone RGBA 64x64 procedural (quadrado arredondado azul-índigo com duas setas de marcha brancas)
/// para a barra de título e barra de tarefas do Windows, sem depender de arquivos externos.
fn build_app_icon() -> Option<Icon> {
    const SIZE: usize = 64;
    let mut rgba = vec![0u8; SIZE * SIZE * 4];
    let radius = 15.0_f32;
    let size_f = SIZE as f32;

    for y in 0..SIZE {
        for x in 0..SIZE {
            let fx = x as f32 + 0.5;
            let fy = y as f32 + 0.5;

            // Distância SDF para retângulo arredondado
            let half = size_f * 0.5 - 2.0;
            let cx = (fx - size_f * 0.5).abs() - (half - radius);
            let cy = (fy - size_f * 0.5).abs() - (half - radius);
            let outside = cx.max(0.0).hypot(cy.max(0.0));
            let inside = cx.max(cy).min(0.0);
            let dist = outside + inside - radius;

            let alpha = (0.7 - dist).clamp(0.0, 1.0);
            if alpha <= 0.001 {
                continue;
            }

            // Gradiente azul vibrante (#38BDF8 -> #2563EB -> #4338CA)
            let t = ((fx + fy) / (2.0 * size_f)).clamp(0.0, 1.0);
            let (r, g, b) = if t < 0.5 {
                let k = t * 2.0;
                (
                    56.0 + (37.0 - 56.0) * k,
                    189.0 + (99.0 - 189.0) * k,
                    248.0 + (235.0 - 248.0) * k,
                )
            } else {
                let k = (t - 0.5) * 2.0;
                (
                    37.0 + (67.0 - 37.0) * k,
                    99.0 + (56.0 - 99.0) * k,
                    235.0 + (202.0 - 235.0) * k,
                )
            };

            // Duas setas "subir marcha" brancas, com os vértices em (32, 17) e (32, 33)
            let dx = (fx - size_f * 0.5).abs();
            let is_mark = dx <= 16.0
                && [17.0, 33.0]
                    .iter()
                    .any(|apex| (fy - apex - dx).abs() <= 3.25 * std::f32::consts::SQRT_2);

            let idx = (y * SIZE + x) * 4;
            if is_mark {
                rgba[idx] = 255;
                rgba[idx + 1] = 255;
                rgba[idx + 2] = 255;
            } else {
                rgba[idx] = r.round() as u8;
                rgba[idx + 1] = g.round() as u8;
                rgba[idx + 2] = b.round() as u8;
            }
            rgba[idx + 3] = (alpha * 255.0).round() as u8;
        }
    }

    Icon::from_rgba(rgba, SIZE as u32, SIZE as u32).ok()
}

// Pasta da época do ZwiftANT, mantida porque guarda as preferências da interface
// (idioma, tema, HUD e painéis de rota) no localStorage do WebView2.
fn webview_data_dir() -> PathBuf {
    if let Ok(local_app_data) = std::env::var("LOCALAPPDATA") {
        let dir = PathBuf::from(local_app_data)
            .join("ZwiftANT")
            .join("WebView2");
        let _ = std::fs::create_dir_all(&dir);
        return dir;
    }
    std::env::temp_dir().join("ZwiftANT-WebView2")
}

pub const WINDOW_TITLE: &str = "TrainerShift — Virtual Shifting";

/// Oculta a janela de console preta se o executável foi aberto por duplo clique no Explorer.
pub fn hide_console_if_standalone() {
    #[cfg(target_os = "windows")]
    win_console::hide_owned_console_if_standalone();
}

/// Abre a janela nativa do TrainerShift apontando para o servidor HTTP/WebSocket local.
/// Bloqueia a thread principal até o usuário fechar a janela e então retorna com segurança.
pub fn run_desktop_window(ui_port: u16) -> Result<()> {
    hide_console_if_standalone();

    let mut event_loop = EventLoopBuilder::<HudCommand>::with_user_event().build();
    let proxy = event_loop.create_proxy();

    let mut builder = WindowBuilder::new()
        .with_title(WINDOW_TITLE)
        .with_inner_size(LogicalSize::new(1240.0, 820.0))
        .with_min_inner_size(LogicalSize::new(940.0, 680.0))
        .with_resizable(true);

    if let Some(icon) = build_app_icon() {
        builder = builder.with_window_icon(Some(icon));
    }

    let window = builder
        .build(&event_loop)
        .context("Falha ao criar janela desktop nativa")?;

    let mut web_context = WebContext::new(Some(webview_data_dir()));
    let url = format!("http://127.0.0.1:{}", ui_port);

    let webview = WebViewBuilder::new_with_web_context(&mut web_context)
        .with_url(&url)
        .with_initialization_script("window.trainerShiftDesktop = true;")
        .with_ipc_handler(move |request| {
            if let Some(command) = hud_command(&request.uri().to_string(), ui_port, request.body())
            {
                let _ = proxy.send_event(command);
            }
        })
        .with_background_color((228, 235, 245, 255))
        .with_devtools(cfg!(debug_assertions))
        .build(&window)
        .context("Falha ao inicializar WebView2 para a interface gráfica")?;

    // Index zero is the original metrics bar. Route panels have no bridge handle.
    let mut overlays: [Option<(wry::WebView, Window)>; 4] = Default::default();
    let mut enabled = [true, false, false, false];
    let positions_path = webview_data_dir().join("route-positions.json");
    let mut positions: [Option<(i32, i32)>; 4] = std::fs::read(&positions_path)
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default();
    let mut visible = false;
    let hud_proxy = event_loop.create_proxy();
    event_loop.run_return(move |event, target, control_flow| {
        *control_flow = ControlFlow::Wait;
        let command = match event {
            Event::UserEvent(command) => command,
            Event::WindowEvent {
                window_id,
                event: WindowEvent::CloseRequested,
                ..
            } => {
                if window_id == window.id() {
                    save_positions(&overlays, &mut positions, &positions_path);
                    overlays.iter_mut().for_each(|entry| *entry = None);
                    *control_flow = ControlFlow::Exit;
                    return;
                }
                if !overlays.iter().flatten().any(|(_, w)| w.id() == window_id) {
                    return;
                }
                HudCommand::Hide
            }
            _ => return,
        };
        let mut failed = false;
        match command {
            HudCommand::Show => visible = true,
            HudCommand::Hide => visible = false,
            HudCommand::Panels(mask) => {
                for (i, value) in enabled.iter_mut().enumerate().skip(1) {
                    *value = mask & (1 << (i - 1)) != 0;
                }
            }
            HudCommand::Overlay(id, action) => {
                if let Some((i, (_, overlay))) = overlays
                    .iter()
                    .enumerate()
                    .filter_map(|(i, o)| o.as_ref().map(|pair| (i, pair)))
                    .find(|(_, (_, w))| w.id() == id)
                {
                    match action {
                        OverlayAction::Drag => {
                            let _ = overlay.drag_window();
                        }
                        OverlayAction::Fit {
                            width,
                            height,
                            locked,
                        } => {
                            let saved =
                                positions[i].map(|(x, y)| tao::dpi::PhysicalPosition::new(x, y));
                            fit_hud(overlay, width, height, locked, saved, i);
                        }
                    }
                }
                return;
            }
            HudCommand::Status => {}
        }
        if overlays
            .iter()
            .enumerate()
            .any(|(i, o)| o.is_some() && (!visible || !enabled[i]))
        {
            save_positions(&overlays, &mut positions, &positions_path);
        }
        for (i, entry) in overlays.iter_mut().enumerate() {
            if !visible || !enabled[i] {
                *entry = None;
            } else if entry.is_none() {
                match open_hud(
                    target,
                    &window,
                    &mut web_context,
                    &url,
                    hud_proxy.clone(),
                    i,
                ) {
                    Ok(pair) => *entry = Some(pair),
                    Err(error) => {
                        tracing::warn!("HUD {i}: {error:#}");
                        failed = true;
                    }
                }
            }
        }
        visible = overlays.iter().any(Option::is_some);
        let _ = webview.evaluate_script(&format!("window.setHudState?.({}, {failed})", visible));
    });

    Ok(())
}

#[derive(Debug, PartialEq)]
enum HudCommand {
    Show,
    Hide,
    Status,
    Panels(u8),
    Overlay(WindowId, OverlayAction),
}

#[derive(Debug, PartialEq, serde::Deserialize)]
#[serde(tag = "action", rename_all = "lowercase")]
enum OverlayAction {
    Drag,
    Fit {
        width: u32,
        height: u32,
        locked: bool,
    },
}

fn overlay_action(body: &str) -> Option<OverlayAction> {
    let action = serde_json::from_str(body).ok()?;
    if let OverlayAction::Fit { width, height, .. } = action
        && (!(1..=1200).contains(&width) || !(1..=500).contains(&height))
    {
        return None;
    }
    Some(action)
}

fn hud_command(origin: &str, port: u16, body: &str) -> Option<HudCommand> {
    if origin.trim_end_matches('/') != format!("http://127.0.0.1:{port}") {
        return None;
    }
    match body {
        "hud:show" => Some(HudCommand::Show),
        "hud:hide" => Some(HudCommand::Hide),
        "hud:status" => Some(HudCommand::Status),
        _ if body.starts_with("hud:panels:") => body
            .strip_prefix("hud:panels:")?
            .parse::<u8>()
            .ok()
            .filter(|m| *m < 8)
            .map(HudCommand::Panels),
        _ => None,
    }
}

fn save_positions(
    overlays: &[Option<(wry::WebView, Window)>],
    positions: &mut [Option<(i32, i32)>; 4],
    path: &std::path::Path,
) {
    for (i, entry) in overlays.iter().enumerate() {
        if let Some((_, w)) = entry
            && w.is_visible()
            && let Ok(p) = w.outer_position()
        {
            positions[i] = Some((p.x, p.y));
        }
    }
    if let Ok(data) = serde_json::to_vec(&positions) {
        let _ = std::fs::write(path, data);
    }
}

fn open_hud(
    target: &EventLoopWindowTarget<HudCommand>,
    main: &Window,
    context: &mut WebContext,
    url: &str,
    proxy: EventLoopProxy<HudCommand>,
    panel: usize,
) -> Result<(wry::WebView, Window)> {
    let monitor = main
        .current_monitor()
        .or_else(|| main.primary_monitor())
        .context("Monitor indisponível")?;
    let scale = monitor.scale_factor();
    let size = monitor.size().to_logical::<f64>(scale);
    let pos = monitor.position().to_logical::<f64>(scale);
    let builder = hud_window_builder(tao::dpi::LogicalPosition::new(
        pos.x + size.width / 2.,
        pos.y + size.height - 300.,
    ));
    let window = builder.build(target)?;
    #[cfg(windows)]
    remove_hud_frame(&window);
    let id = window.id();
    let page = if panel == 0 {
        format!("{url}/hud")
    } else {
        format!("{url}/route-panel?id={panel}")
    };
    let view = WebViewBuilder::new_with_web_context(context)
        .with_url(&page)
        .with_ipc_handler(move |req| {
            if req.uri() == page.as_str()
                && let Some(action) = overlay_action(req.body())
            {
                let _ = proxy.send_event(HudCommand::Overlay(id, action));
            }
        })
        .with_transparent(true)
        .with_focused(false)
        .build(&window)?;
    Ok((view, window))
}

// The overlay keeps no GDI redirection bitmap. With one, Windows leaves a stale
// copy of the old backdrop behind the transparent WebView2 after a drag, which
// shows up as opaque white corners and a ghost frame around the panel.
fn hud_window_builder(position: tao::dpi::LogicalPosition<f64>) -> WindowBuilder {
    let builder = WindowBuilder::new()
        .with_title("")
        .with_decorations(false)
        .with_transparent(true)
        .with_always_on_top(true)
        .with_focused(false)
        .with_focusable(false)
        .with_resizable(false)
        .with_visible(false)
        .with_inner_size(LogicalSize::new(100., 60.))
        .with_position(position);
    #[cfg(target_os = "windows")]
    let builder = {
        use tao::platform::windows::WindowBuilderExtWindows;
        builder
            .with_skip_taskbar(true)
            .with_undecorated_shadow(false)
            .with_no_redirection_bitmap(true)
    };
    builder
}

fn fit_hud(
    window: &Window,
    width: u32,
    height: u32,
    locked: bool,
    saved: Option<tao::dpi::PhysicalPosition<i32>>,
    panel: usize,
) {
    let first = !window.is_visible();
    let scale = window.scale_factor();
    let size = LogicalSize::new(width, height).to_physical::<i32>(scale);
    let position = if first {
        saved
    } else {
        window.outer_position().ok()
    };
    let previous = position.and_then(|p| {
        window.available_monitors().find(|m| {
            let origin = m.position();
            p.x >= origin.x
                && p.y >= origin.y
                && p.x < origin.x + m.size().width as i32
                && p.y < origin.y + m.size().height as i32
        })
    });
    let restore = previous.is_some();
    if let Some(m) = previous.or_else(|| window.current_monitor()) {
        let origin = m.position();
        let dx = (m.size().width as i32 - size.width).max(0);
        let dy = (m.size().height as i32 - size.height).max(0);
        let mut p = position
            .filter(|_| restore)
            .unwrap_or(tao::dpi::PhysicalPosition::new(
                origin.x
                    + match panel {
                        1 => 20,
                        2 => dx / 2,
                        3 => dx - 20,
                        _ => dx / 2,
                    },
                origin.y
                    + if panel == 0 {
                        dy - (70. * scale) as i32
                    } else {
                        30
                    },
            ));
        p.x = p.x.clamp(origin.x, origin.x + dx);
        p.y = p.y.clamp(origin.y, origin.y + dy);
        window.set_outer_position(p);
    }
    window.set_inner_size(size);
    #[cfg(windows)]
    show_hud(window, locked);
    #[cfg(not(windows))]
    {
        let _ = window.set_ignore_cursor_events(locked);
        if first {
            window.set_visible(true);
        }
    }
}

// Tao rewrites WS_CAPTION when toggling visibility or mouse input. Even a
// temporary caption can leave pixels behind the transparent WebView2 surface.
// Strip the frame before creating the WebView and change only the input flags.
#[cfg(windows)]
fn hud_input_style(style: u32, locked: bool) -> u32 {
    use windows_sys::Win32::UI::WindowsAndMessaging::*;
    let click_through = WS_EX_TRANSPARENT | WS_EX_LAYERED;
    if locked {
        style | click_through
    } else {
        style & !click_through
    }
}

#[cfg(windows)]
fn show_hud(window: &Window, locked: bool) {
    use tao::platform::windows::WindowExtWindows;
    use windows_sys::Win32::UI::WindowsAndMessaging::*;
    let hwnd = window.hwnd() as *mut _;
    unsafe {
        let style = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32;
        let next = hud_input_style(style, locked);
        if style != next {
            SetWindowLongW(hwnd, GWL_EXSTYLE, next as i32);
        }
        if !window.is_visible() {
            ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        }
    }
}

#[cfg(windows)]
#[test]
fn locking_and_unlocking_only_changes_hud_input_flags() {
    use windows_sys::Win32::UI::WindowsAndMessaging::*;
    let base = WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW;
    let locked = hud_input_style(base, true);
    assert_eq!(locked, base | WS_EX_LAYERED | WS_EX_TRANSPARENT);
    assert_eq!(hud_input_style(locked, true), locked);
    assert_eq!(hud_input_style(locked, false), base);
    assert_eq!(hud_input_style(base, false), base);
}

#[cfg(windows)]
fn remove_hud_frame(window: &Window) {
    use tao::platform::windows::WindowExtWindows;
    use windows_sys::Win32::{Graphics::Dwm::*, UI::WindowsAndMessaging::*};
    let hwnd = window.hwnd() as *mut _;
    // Keep the overlay out of Alt+Tab without making it owned by the main window.
    unsafe {
        let style = GetWindowLongW(hwnd, GWL_STYLE) as u32;
        let ex = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32;
        SetWindowLongW(
            hwnd,
            GWL_STYLE,
            ((style & !WS_OVERLAPPEDWINDOW) | WS_POPUP) as i32,
        );
        SetWindowLongW(
            hwnd,
            GWL_EXSTYLE,
            ((ex & !(WS_EX_APPWINDOW | WS_EX_WINDOWEDGE)) | WS_EX_TOOLWINDOW) as i32,
        );
        let border = DWMWA_COLOR_NONE;
        DwmSetWindowAttribute(
            hwnd,
            DWMWA_BORDER_COLOR as u32,
            std::ptr::from_ref(&border).cast(),
            std::mem::size_of_val(&border) as u32,
        );
        SetWindowPos(
            hwnd,
            std::ptr::null_mut(),
            0,
            0,
            0,
            0,
            SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOZORDER,
        );
    }
}

#[cfg(windows)]
#[test]
fn hud_window_has_no_caption_or_redirection_surface_to_resurface_on_drag() {
    use tao::platform::windows::{EventLoopBuilderExtWindows, WindowExtWindows};
    use windows_sys::Win32::UI::WindowsAndMessaging::*;
    let event_loop = EventLoopBuilder::<()>::with_user_event()
        .with_any_thread(true)
        .build();
    let window = hud_window_builder(tao::dpi::LogicalPosition::new(-4000., -4000.))
        .build(&event_loop)
        .unwrap();
    remove_hud_frame(&window);
    let hwnd = window.hwnd() as *mut _;
    let (style, ex) = unsafe {
        (
            GetWindowLongW(hwnd, GWL_STYLE) as u32,
            GetWindowLongW(hwnd, GWL_EXSTYLE) as u32,
        )
    };
    assert_ne!(ex & WS_EX_NOREDIRECTIONBITMAP, 0);
    assert_ne!(ex & WS_EX_NOACTIVATE, 0);
    assert_eq!(ex & (WS_EX_APPWINDOW | WS_EX_WINDOWEDGE), 0);
    assert_ne!(style & WS_POPUP, 0);
    assert_eq!(style & (WS_CAPTION | WS_THICKFRAME | WS_SYSMENU), 0);
}

#[test]
fn overlay_rejects_invalid_dimensions_and_unknown_actions() {
    assert_eq!(
        overlay_action(r#"{"action":"drag"}"#),
        Some(OverlayAction::Drag)
    );
    for (w, h) in [(0, 70), (500, 0), (1201, 60), (300, 501)] {
        let request = serde_json::json!({"action":"fit","width":w,"height":h,"locked":false});
        assert_eq!(overlay_action(&request.to_string()), None);
    }
    assert_eq!(overlay_action(r#"{"action":"shift"}"#), None);
}

#[test]
fn hud_only_accepts_desktop_commands_from_current_local_page() {
    let root = "http://127.0.0.1:7878/";
    assert_eq!(hud_command(root, 7878, "hud:show"), Some(HudCommand::Show));
    assert_eq!(hud_command(root, 7878, "hud:hide"), Some(HudCommand::Hide));
    assert_eq!(
        hud_command(root, 7878, "hud:status"),
        Some(HudCommand::Status)
    );
    assert_eq!(
        hud_command(root, 7878, "hud:panels:7"),
        Some(HudCommand::Panels(7))
    );
    assert_eq!(hud_command(root, 7878, "hud:panels:8"), None);
    assert_eq!(hud_command(root, 7879, "hud:show"), None);
    assert_eq!(hud_command(root, 7878, "shift"), None);
    assert_eq!(hud_command("https://example.org", 7878, "hud:show"), None);
}
