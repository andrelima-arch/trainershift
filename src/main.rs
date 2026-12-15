use zwift_ant::bridge::Bridge;
use zwift_ant::config::AppConfig;
use zwift_ant::tui::TuiLogBuffer;
use tracing::{error, info};
use zwift_ant::{desktop, tui, web};
use tracing_subscriber::EnvFilter;

fn main() -> anyhow::Result<()> {
    let args: Vec<String> = std::env::args().collect();
    let headless = args
        .iter()
        .any(|a| a == "--headless" || a == "--no-tui" || a == "--web");
    let use_tui = args.iter().any(|a| a == "--tui");

    let log_buffer = TuiLogBuffer::new();
    let env_filter =
        EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info"));

    if headless {
        tracing_subscriber::fmt().with_env_filter(env_filter).init();
    } else {
        tracing_subscriber::fmt()
            .with_env_filter(env_filter)
            .with_ansi(false)
            .with_writer(log_buffer.make_writer())
            .init();
    }

    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()?;

    let config = AppConfig::load();

    let (bridge, ui_port) = rt.block_on(async {
        info!("Iniciando ZwiftANT...");
        let bridge = Bridge::start(config).await?;
        let ui_port = web::start_web_server(bridge.clone(), log_buffer.clone()).await?;
        info!("Interface Web / API ativa em http://127.0.0.1:{}", ui_port);
        anyhow::Ok((bridge, ui_port))
    })?;

    if headless {
        rt.block_on(async {
            println!("\n============================================================");
            println!("  ZwiftANT — Modo Headless / Web");
            println!("  Interface gráfica: http://127.0.0.1:{}", ui_port);
            println!("  Pressione Ctrl+C para encerrar.");
            println!("============================================================\n");
            let _ = tokio::signal::ctrl_c().await;
        });
    } else if use_tui {
        rt.block_on(async { tui::run_tui(bridge.clone(), log_buffer).await })?;
    } else if let Err(err) = desktop::run_desktop_window(ui_port) {
        error!("Não foi possível abrir a janela desktop ({err}); abrindo fallback TUI...");
        rt.block_on(async { tui::run_tui(bridge.clone(), log_buffer).await })?;
    }

    rt.block_on(async {
        bridge.shutdown_on_exit().await;
        info!("Encerrando ZwiftANT...");
    });
    Ok(())
}
