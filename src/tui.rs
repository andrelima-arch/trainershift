//! Interface TUI moderna em Rust (`ratatui` + `crossterm`), inspirada em cockpits modernos
//! (`btop` / Hammerhead Karoo / Zwift HUD).
//!
//! Tudo em uma única janela do Windows Terminal / PowerShell / CMD:
//! - Aba `1 Cockpit`: dígitos grandes (Marcha Virtual + Potência), gráfico sparkline 60s,
//!   breakdown claro de inclinação (Zwift + Ajuste Marcha = Alvo Rolo), Fator de Gear Ratio
//!   até 4.00× com entrada numérica customizada (`[G]`), gravador de treino (`[L]`) e dispositivos.
//! - Aba `2 Logs`: stream completo de logs ao vivo com rolagem e destaque colorido por nível.

use crate::bridge::{Bridge, UiStateSnapshot};
use crate::config::ControlMode;
use crate::physics::{MAX_GEAR, MIN_GEAR};
use crossterm::ExecutableCommand;
use crossterm::event::{
    self, DisableMouseCapture, EnableMouseCapture, Event, KeyCode, KeyEventKind, KeyModifiers,
    MouseButton, MouseEventKind,
};
use ratatui::Frame;
use ratatui::layout::{Alignment, Constraint, Direction, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{
    Block, BorderType, Borders, Clear, Gauge, Padding, Paragraph, Sparkline, Wrap,
};
use std::collections::VecDeque;
use std::io::{self, Write};
use std::sync::{Arc, Mutex};
use std::time::Duration;

const MAX_TUI_LOGS: usize = 600;
const PRESET_FACTORS: [f64; 6] = [0.75, 1.00, 1.25, 1.50, 2.00, 3.00];

// Paleta moderna dark slate + laranja Zwift
const C_BG: Color = Color::Rgb(11, 15, 23);
const C_CARD: Color = Color::Rgb(18, 24, 36);
const C_CARD_ALT: Color = Color::Rgb(24, 32, 48);
const C_BORDER: Color = Color::Rgb(42, 54, 78);
const C_BORDER_HI: Color = Color::Rgb(252, 103, 25);
const C_ORANGE: Color = Color::Rgb(252, 103, 25);
const C_ORANGE_SOFT: Color = Color::Rgb(255, 154, 92);
const C_GREEN: Color = Color::Rgb(52, 211, 153);
const C_YELLOW: Color = Color::Rgb(251, 191, 36);
const C_RED: Color = Color::Rgb(248, 113, 113);
const C_REC_BG: Color = Color::Rgb(185, 28, 28);
const C_CYAN: Color = Color::Rgb(56, 189, 248);
const C_TEXT: Color = Color::Rgb(241, 245, 249);
const C_MUTED: Color = Color::Rgb(138, 153, 179);
const C_DIM: Color = Color::Rgb(66, 79, 105);

/// Buffer compartilhado que recebe os logs do `tracing_subscriber` sem poluir a tela TUI.
#[derive(Clone, Default)]
pub struct TuiLogBuffer {
    lines: Arc<Mutex<VecDeque<String>>>,
}

impl TuiLogBuffer {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn push_line(&self, line: String) {
        if let Ok(mut guard) = self.lines.lock() {
            if guard.len() >= MAX_TUI_LOGS {
                guard.pop_front();
            }
            guard.push_back(line);
        }
    }

    pub fn snapshot(&self) -> Vec<String> {
        self.lines
            .lock()
            .map(|g| g.iter().cloned().collect())
            .unwrap_or_default()
    }

    pub fn make_writer(&self) -> TuiLogMakeWriter {
        TuiLogMakeWriter { buf: self.clone() }
    }
}

#[derive(Clone)]
pub struct TuiLogMakeWriter {
    buf: TuiLogBuffer,
}

pub struct TuiLogWriter {
    buf: TuiLogBuffer,
    pending: Vec<u8>,
}

impl<'a> tracing_subscriber::fmt::MakeWriter<'a> for TuiLogMakeWriter {
    type Writer = TuiLogWriter;

    fn make_writer(&'a self) -> Self::Writer {
        TuiLogWriter {
            buf: self.buf.clone(),
            pending: Vec::with_capacity(128),
        }
    }
}

impl Write for TuiLogWriter {
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        self.pending.extend_from_slice(data);
        Ok(data.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl Drop for TuiLogWriter {
    fn drop(&mut self) {
        if !self.pending.is_empty() {
            let text = String::from_utf8_lossy(&self.pending);
            for line in text.lines() {
                let clean = line.trim_end();
                if !clean.is_empty() {
                    self.buf.push_line(clean.to_string());
                }
            }
        }
    }
}

#[derive(Default)]
struct HitAreas {
    tab_cockpit: Rect,
    tab_logs: Rect,
    btn_record: Rect,
    btn_gear_down: Rect,
    btn_gear_up: Rect,
    btn_custom_factor: Rect,
    preset_rects: [Rect; 6],
}

pub async fn run_tui(bridge: Bridge, log_buffer: TuiLogBuffer) -> anyhow::Result<()> {
    let mut terminal = ratatui::init();
    let _ = io::stdout().execute(EnableMouseCapture);

    let prev_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let _ = io::stdout().execute(DisableMouseCapture);
        prev_hook(info);
    }));

    let result = run_loop(&mut terminal, bridge, log_buffer).await;

    let _ = io::stdout().execute(DisableMouseCapture);
    ratatui::restore();
    result
}

async fn run_loop(
    terminal: &mut ratatui::DefaultTerminal,
    bridge: Bridge,
    log_buffer: TuiLogBuffer,
) -> anyhow::Result<()> {
    let mut active_tab: usize = 0; // 0 = Cockpit, 1 = Logs
    let mut log_scroll_from_bottom: usize = 0;
    let mut hits = HitAreas::default();

    // Estado do modal inline para digitar qualquer valor customizado de Gear Ratio
    let mut editing_factor = false;
    let mut factor_input = String::new();
    let mut factor_error: Option<String> = None;

    let mut ui_rx = bridge.subscribe_ui();
    let mut state = bridge.snapshot().await;

    loop {
        while let Ok(new_snap) = ui_rx.try_recv() {
            state = new_snap;
        }

        let log_lines = log_buffer.snapshot();
        terminal.draw(|frame| {
            hits = render_ui(
                frame,
                &state,
                &log_lines,
                active_tab,
                log_scroll_from_bottom,
                editing_factor,
                &factor_input,
                factor_error.as_deref(),
            );
        })?;

        if event::poll(Duration::from_millis(50))? {
            match event::read()? {
                Event::Key(key) if key.kind == KeyEventKind::Press => {
                    if key.code == KeyCode::Char('c')
                        && key.modifiers.contains(KeyModifiers::CONTROL)
                    {
                        break;
                    }

                    // Modo de digitação de Gear Ratio customizado
                    if editing_factor {
                        match key.code {
                            KeyCode::Esc => {
                                editing_factor = false;
                                factor_error = None;
                            }
                            KeyCode::Enter => {
                                let normalized = factor_input.trim().replace(',', ".");
                                match normalized.parse::<f64>() {
                                    Ok(v) if (0.25..=4.00).contains(&v) => {
                                        state = bridge.set_gear_factor(v).await;
                                        editing_factor = false;
                                        factor_error = None;
                                    }
                                    _ => {
                                        factor_error = Some("Digite um valor entre 0.25 e 4.00".into());
                                    }
                                }
                            }
                            KeyCode::Backspace => {
                                factor_input.pop();
                                factor_error = None;
                            }
                            KeyCode::Char(ch)
                                if (ch.is_ascii_digit() || ch == '.' || ch == ',')
                                && factor_input.len() < 6 => {
                                    factor_input.push(ch);
                                    factor_error = None;
                                }
                            _ => {}
                        }
                        continue;
                    }

                    match key.code {
                        KeyCode::Char('q') | KeyCode::Char('Q') => break,
                        KeyCode::Tab => active_tab = (active_tab + 1) % 2,
                        KeyCode::Char('1') => active_tab = 0,
                        KeyCode::Char('2') => active_tab = 1,

                        // Gravar / Parar log de treino
                        KeyCode::Char('l') | KeyCode::Char('L') => {
                            state = bridge.toggle_recording().await;
                        }

                        // Abrir popup para definir valor customizado do Fator de Gear Ratio
                        KeyCode::Char('g') | KeyCode::Char('G') => {
                            editing_factor = true;
                            factor_input = format!("{:.2}", state.config.gear_factor);
                            factor_error = None;
                        }

                        // Troca de marcha
                        KeyCode::Right | KeyCode::Char(']') => {
                            state = bridge.shift_manual(1).await;
                        }
                        KeyCode::Left | KeyCode::Char('[') => {
                            state = bridge.shift_manual(-1).await;
                        }

                        // Ajuste fino de fator ou rolagem de log
                        KeyCode::Up => {
                            if active_tab == 1 {
                                log_scroll_from_bottom = log_scroll_from_bottom.saturating_add(1);
                            } else {
                                let next =
                                    ((state.config.gear_factor + 0.05) * 100.0).round() / 100.0;
                                state = bridge.set_gear_factor(next).await;
                            }
                        }
                        KeyCode::Down => {
                            if active_tab == 1 {
                                log_scroll_from_bottom = log_scroll_from_bottom.saturating_sub(1);
                            } else {
                                let next =
                                    ((state.config.gear_factor - 0.05) * 100.0).round() / 100.0;
                                state = bridge.set_gear_factor(next).await;
                            }
                        }
                        KeyCode::PageUp if active_tab == 1 => {
                            log_scroll_from_bottom = log_scroll_from_bottom.saturating_add(10);
                        }
                        KeyCode::PageDown if active_tab == 1 => {
                            log_scroll_from_bottom = log_scroll_from_bottom.saturating_sub(10);
                        }
                        KeyCode::End if active_tab == 1 => {
                            log_scroll_from_bottom = 0;
                        }

                        KeyCode::Char('+') | KeyCode::Char('=') => {
                            let next =
                                ((state.config.gear_factor + 0.05) * 100.0).round() / 100.0;
                            state = bridge.set_gear_factor(next).await;
                        }
                        KeyCode::Char('-') | KeyCode::Char('_') => {
                            let next =
                                ((state.config.gear_factor - 0.05) * 100.0).round() / 100.0;
                            state = bridge.set_gear_factor(next).await;
                        }

                        // Presets F1..F6
                        KeyCode::F(n) if (1..=6).contains(&n) => {
                            state = bridge.set_gear_factor(PRESET_FACTORS[(n - 1) as usize]).await;
                        }

                        // Modo ANT+ / Simulador / Rescan / BLE
                        KeyCode::Char('m') | KeyCode::Char('M') => {
                            let next_mode = match state.config.control_mode {
                                ControlMode::SimulationGrade => ControlMode::BasicResistance,
                                ControlMode::BasicResistance => ControlMode::SimulationGrade,
                            };
                            state = bridge.set_control_mode(next_mode).await;
                        }
                        KeyCode::Char('s') | KeyCode::Char('S') => {
                            let next = !state.config.simulator_mode;
                            state = bridge.set_simulator_mode(next).await;
                        }
                        KeyCode::Char('r') | KeyCode::Char('R') => {
                            bridge.trigger_ant_rescan();
                        }
                        KeyCode::Char('b') | KeyCode::Char('B') => {
                            match state.devices.ble_controller_state.as_str() {
                                "idle" => {
                                    state = bridge.connect_ble_controller().await;
                                }
                                "disconnecting" => {}
                                _ => {
                                    state = bridge.disconnect_ble_controller().await;
                                }
                            }
                        }
                        _ => {}
                    }
                }
                Event::Mouse(mouse) if !editing_factor => match mouse.kind {
                    MouseEventKind::Down(MouseButton::Left) => {
                        let (x, y) = (mouse.column, mouse.row);
                        if contains(hits.tab_cockpit, x, y) {
                            active_tab = 0;
                        } else if contains(hits.tab_logs, x, y) {
                            active_tab = 1;
                        } else if contains(hits.btn_record, x, y) {
                            state = bridge.toggle_recording().await;
                        } else if active_tab == 0 {
                            if contains(hits.btn_gear_down, x, y) {
                                state = bridge.shift_manual(-1).await;
                            } else if contains(hits.btn_gear_up, x, y) {
                                state = bridge.shift_manual(1).await;
                            } else if contains(hits.btn_custom_factor, x, y) {
                                editing_factor = true;
                                factor_input = format!("{:.2}", state.config.gear_factor);
                                factor_error = None;
                            } else {
                                for (i, rect) in hits.preset_rects.iter().enumerate() {
                                    if contains(*rect, x, y) {
                                        state = bridge.set_gear_factor(PRESET_FACTORS[i]).await;
                                        break;
                                    }
                                }
                            }
                        }
                    }
                    MouseEventKind::ScrollUp if active_tab == 1 => {
                        log_scroll_from_bottom = log_scroll_from_bottom.saturating_add(3);
                    }
                    MouseEventKind::ScrollDown if active_tab == 1 => {
                        log_scroll_from_bottom = log_scroll_from_bottom.saturating_sub(3);
                    }
                    _ => {}
                },
                _ => {}
            }
        }
    }

    Ok(())
}

fn contains(r: Rect, x: u16, y: u16) -> bool {
    x >= r.x && x < r.x.saturating_add(r.width) && y >= r.y && y < r.y.saturating_add(r.height)
}

#[allow(clippy::too_many_arguments)]
fn render_ui(
    frame: &mut Frame,
    state: &UiStateSnapshot,
    logs: &[String],
    active_tab: usize,
    log_scroll_from_bottom: usize,
    editing_factor: bool,
    factor_input: &str,
    factor_error: Option<&str>,
) -> HitAreas {
    let mut hits = HitAreas::default();
    let area = frame.area();

    // Fundo escuro uniforme moderno
    frame.render_widget(Block::default().style(Style::default().bg(C_BG)), area);

    let root = Layout::default()
        .direction(Direction::Vertical)
        .margin(1)
        .constraints([
            Constraint::Length(2), // Top bar limpa sem bordas pesadas
            Constraint::Min(18),   // Conteúdo principal
            Constraint::Length(1), // Barra de atalhos discreta
        ])
        .split(area);

    render_topbar(frame, root[0], state, logs.len(), active_tab, &mut hits);

    if active_tab == 0 {
        render_cockpit_tab(frame, root[1], state, &mut hits);
    } else {
        render_logs_tab(frame, root[1], logs, log_scroll_from_bottom);
    }

    render_footer(frame, root[2], active_tab);

    if editing_factor {
        render_custom_factor_modal(frame, area, factor_input, factor_error);
    }

    hits
}

fn render_topbar(
    frame: &mut Frame,
    area: Rect,
    state: &UiStateSnapshot,
    log_count: usize,
    active_tab: usize,
    hits: &mut HitAreas,
) {
    let cols = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([
            Constraint::Length(18), // Brand
            Constraint::Length(28), // Tabs
            Constraint::Min(16),    // Status global
            Constraint::Length(24), // Botão REC treino
        ])
        .split(area);

    // Brand
    let brand = Paragraph::new(Line::from(vec![
        Span::styled(
            " Z ",
            Style::default()
                .bg(C_ORANGE)
                .fg(Color::White)
                .add_modifier(Modifier::BOLD),
        ),
        Span::styled(
            " ZwiftANT",
            Style::default().fg(C_TEXT).add_modifier(Modifier::BOLD),
        ),
    ]));
    frame.render_widget(brand, cols[0]);

    // Pills de Abas (sem caixas pesadas)
    let tab1_style = if active_tab == 0 {
        Style::default()
            .bg(C_ORANGE)
            .fg(Color::White)
            .add_modifier(Modifier::BOLD)
    } else {
        Style::default().bg(C_CARD_ALT).fg(C_MUTED)
    };
    let tab2_style = if active_tab == 1 {
        Style::default()
            .bg(C_ORANGE)
            .fg(Color::White)
            .add_modifier(Modifier::BOLD)
    } else {
        Style::default().bg(C_CARD_ALT).fg(C_MUTED)
    };
    let tabs = Paragraph::new(Line::from(vec![
        Span::styled(" 1 Cockpit ", tab1_style),
        Span::raw(" "),
        Span::styled(format!(" 2 Logs ({}) ", log_count), tab2_style),
    ]));
    frame.render_widget(tabs, cols[1]);
    hits.tab_cockpit = Rect::new(cols[1].x, cols[1].y, 11, 1);
    hits.tab_logs = Rect::new(cols[1].x + 12, cols[1].y, 16, 1);

    // Status global
    let d = &state.devices;
    let (st_txt, st_col) = if d.zwift_connected && d.zwift_virtual_shifting_active && d.trainer_connected {
        ("● Marcha Virtual Ativa", C_GREEN)
    } else if d.zwift_connected && d.trainer_connected {
        ("● Zwift + Rolo Conectados", C_GREEN)
    } else if d.trainer_connected {
        ("● Rolo OK · Aguardando Zwift", C_YELLOW)
    } else if d.ant_stick_detected {
        ("● ANT+ OK · Buscando Rolo", C_YELLOW)
    } else {
        ("● Aguardando ANT+ USB", C_RED)
    };
    frame.render_widget(
        Paragraph::new(Span::styled(
            st_txt,
            Style::default().fg(st_col).add_modifier(Modifier::BOLD),
        ))
        .alignment(Alignment::Center),
        cols[2],
    );

    // Botão / Indicador de Gravação de Log de Treino [L]
    let rec = &state.recording;
    let rec_widget = if rec.active && rec.error.is_some() {
        Paragraph::new(Span::styled(
            " ! REC ERRO [L] ",
            Style::default()
                .bg(C_YELLOW)
                .fg(C_BG)
                .add_modifier(Modifier::BOLD),
        ))
        .alignment(Alignment::Right)
    } else if rec.active {
        let mins = rec.elapsed_sec / 60;
        let secs = rec.elapsed_sec % 60;
        Paragraph::new(Span::styled(
            format!(" ● REC {:02}:{:02} [L] ", mins, secs),
            Style::default()
                .bg(C_REC_BG)
                .fg(Color::White)
                .add_modifier(Modifier::BOLD),
        ))
        .alignment(Alignment::Right)
    } else {
        Paragraph::new(Span::styled(
            " ○ Gravar Treino [L] ",
            Style::default().bg(C_CARD_ALT).fg(C_TEXT),
        ))
        .alignment(Alignment::Right)
    };
    frame.render_widget(rec_widget, cols[3]);
    hits.btn_record = cols[3];
}

fn card_block(title: &str, highlight: bool) -> Block<'static> {
    let border_col = if highlight { C_BORDER_HI } else { C_BORDER };
    Block::default()
        .title(Span::styled(
            format!(" {} ", title),
            Style::default().fg(C_MUTED).add_modifier(Modifier::BOLD),
        ))
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(Style::default().fg(border_col))
        .style(Style::default().bg(C_CARD))
        .padding(Padding::horizontal(1))
}

fn render_cockpit_tab(
    frame: &mut Frame,
    area: Rect,
    state: &UiStateSnapshot,
    hits: &mut HitAreas,
) {
    let cols = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Percentage(55), Constraint::Percentage(45)])
        .spacing(1)
        .split(area);

    // Esquerda: Hero Marcha (com dígitos grandes!) + Potência/Sparkline + Inclinação breakdown
    let left_rows = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(12), // Marcha Virtual Big Digits + Cassete
            Constraint::Min(10),    // Telemetria + Sparkline + Inclinação clara
        ])
        .spacing(1)
        .split(cols[0]);

    render_gear_hero(frame, left_rows[0], state, hits);
    render_telemetry_panel(frame, left_rows[1], state);

    // Direita: Fator Gear Ratio (com presets amplos + [G] custom) + Dispositivos + Log status
    let right_rows = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(11), // Fator de Gear Ratio
            Constraint::Min(11),    // Dispositivos & Log salvo
        ])
        .spacing(1)
        .split(cols[1]);

    render_factor_panel(frame, right_rows[0], state, hits);
    render_devices_panel(frame, right_rows[1], state);
}

fn render_gear_hero(frame: &mut Frame, area: Rect, state: &UiStateSnapshot, hits: &mut HitAreas) {
    let t = &state.telemetry;
    let c = &state.config;

    let block = Block::default()
        .title(Line::from(vec![
            Span::styled(
                " MARCHA VIRTUAL ",
                Style::default().fg(C_MUTED).add_modifier(Modifier::BOLD),
            ),
            Span::styled(
                format!(" {} ", t.gear_source.to_uppercase()),
                Style::default()
                    .bg(C_CARD_ALT)
                    .fg(C_ORANGE_SOFT)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::raw(" "),
        ]))
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(Style::default().fg(C_BORDER))
        .style(Style::default().bg(C_CARD))
        .padding(Padding::horizontal(1));

    let inner = block.inner(area);
    frame.render_widget(block, area);

    let rows = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(5), // Dígitos grandes + botões − / +
            Constraint::Length(1), // Fórmula clara de Ratio
            Constraint::Length(3), // Barra visual de 24 marchas
        ])
        .split(inner);

    let hero_cols = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([
            Constraint::Length(8),
            Constraint::Min(18),
            Constraint::Length(8),
        ])
        .split(rows[0]);

    // Botão −
    let minus_btn = Paragraph::new(vec![Line::from(""), Line::from("  −  ")])
        .alignment(Alignment::Center)
        .style(Style::default().fg(C_TEXT).bg(C_CARD_ALT).add_modifier(Modifier::BOLD))
        .block(
            Block::default()
                .borders(Borders::ALL)
                .border_type(BorderType::Rounded)
                .border_style(Style::default().fg(C_BORDER)),
        );
    frame.render_widget(minus_btn, hero_cols[0]);
    hits.btn_gear_down = hero_cols[0];

    // Dígitos grandes (3 linhas block-art) da marcha atual
    let big_gear = render_big_number(&format!("{:02}", t.virtual_gear), C_ORANGE);
    let mut gear_lines = Vec::with_capacity(5);
    gear_lines.push(Line::from(""));
    for (idx, line) in big_gear.into_iter().enumerate() {
        let mut spans = line.spans;
        if idx == 2 {
            spans.push(Span::styled(
                "  / 24",
                Style::default().fg(C_MUTED).add_modifier(Modifier::BOLD),
            ));
        }
        gear_lines.push(Line::from(spans));
    }
    frame.render_widget(
        Paragraph::new(gear_lines).alignment(Alignment::Center),
        hero_cols[1],
    );

    // Botão +
    let plus_btn = Paragraph::new(vec![Line::from(""), Line::from("  +  ")])
        .alignment(Alignment::Center)
        .style(Style::default().fg(C_TEXT).bg(C_CARD_ALT).add_modifier(Modifier::BOLD))
        .block(
            Block::default()
                .borders(Borders::ALL)
                .border_type(BorderType::Rounded)
                .border_style(Style::default().fg(C_BORDER)),
        );
    frame.render_widget(plus_btn, hero_cols[2]);
    hits.btn_gear_up = hero_cols[2];

    // Linha de Gear Ratio
    let ratio_line = Paragraph::new(Line::from(vec![
        Span::styled("Zwift ", Style::default().fg(C_MUTED)),
        Span::styled(
            format!("{:.2}", t.zwift_gear_ratio),
            Style::default().fg(C_TEXT).add_modifier(Modifier::BOLD),
        ),
        Span::styled(" × Fator ", Style::default().fg(C_MUTED)),
        Span::styled(
            format!("{:.2}", c.gear_factor),
            Style::default().fg(C_CYAN).add_modifier(Modifier::BOLD),
        ),
        Span::styled(" = Relação ", Style::default().fg(C_MUTED)),
        Span::styled(
            format!("{:.2}", t.effective_gear_ratio),
            Style::default().fg(C_ORANGE_SOFT).add_modifier(Modifier::BOLD),
        ),
        Span::styled("  (neutro 2.22)", Style::default().fg(C_DIM)),
    ]))
    .alignment(Alignment::Center);
    frame.render_widget(ratio_line, rows[1]);

    // Cassete visual 24v
    let mut bar_top = Vec::with_capacity(MAX_GEAR as usize);
    let mut bar_bot = Vec::with_capacity(MAX_GEAR as usize);
    for g in MIN_GEAR..=MAX_GEAR {
        let active = g == t.virtual_gear;
        let passed = g < t.virtual_gear;
        if active {
            bar_top.push(Span::styled("██", Style::default().fg(C_ORANGE)));
            bar_bot.push(Span::styled("▀▀", Style::default().fg(C_ORANGE_SOFT)));
        } else if passed {
            bar_top.push(Span::styled("▄▄", Style::default().fg(Color::Rgb(67, 86, 118))));
            bar_bot.push(Span::styled("──", Style::default().fg(C_DIM)));
        } else {
            bar_top.push(Span::styled("▄▄", Style::default().fg(Color::Rgb(34, 44, 64))));
            bar_bot.push(Span::styled("──", Style::default().fg(Color::Rgb(34, 44, 64))));
        }
    }
    let cassette = Paragraph::new(vec![Line::from(""), Line::from(bar_top), Line::from(bar_bot)])
        .alignment(Alignment::Center);
    frame.render_widget(cassette, rows[2]);
}

fn render_telemetry_panel(frame: &mut Frame, area: Rect, state: &UiStateSnapshot) {
    let t = &state.telemetry;
    let c = &state.config;

    let block = card_block("TELEMETRIA & RESISTÊNCIA", false);
    let inner = block.inner(area);
    frame.render_widget(block, area);

    let rows = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(4), // Potência grande + Cadência + Velocidade
            Constraint::Length(3), // Sparkline de potência 60s
            Constraint::Min(3),    // Breakdown transparente de Inclinação (Zwift + Marcha = Rolo)
        ])
        .split(inner);

    // Linha 1: 3 métricas limpas sem caixas extras
    let metric_cols = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([
            Constraint::Percentage(42),
            Constraint::Percentage(29),
            Constraint::Percentage(29),
        ])
        .split(rows[0]);

    let pwr_big = render_big_number(&format!("{}", t.power_watts), C_ORANGE_SOFT);
    let mut pwr_lines = Vec::with_capacity(4);
    for (i, l) in pwr_big.into_iter().enumerate() {
        let mut sp = l.spans;
        if i == 2 {
            sp.push(Span::styled(" W", Style::default().fg(C_MUTED).add_modifier(Modifier::BOLD)));
        }
        pwr_lines.push(Line::from(sp));
    }
    frame.render_widget(Paragraph::new(pwr_lines), metric_cols[0]);

    frame.render_widget(
        Paragraph::new(vec![
            Line::from(Span::styled("CADÊNCIA", Style::default().fg(C_MUTED))),
            Line::from(vec![
                Span::styled(
                    format!("{}", t.cadence_rpm),
                    Style::default().fg(C_CYAN).add_modifier(Modifier::BOLD),
                ),
                Span::styled(" rpm", Style::default().fg(C_MUTED)),
            ]),
        ])
        .alignment(Alignment::Center),
        metric_cols[1],
    );

    frame.render_widget(
        Paragraph::new(vec![
            Line::from(Span::styled("VELOCIDADE", Style::default().fg(C_MUTED))),
            Line::from(vec![
                Span::styled(
                    format!("{:.1}", t.speed_kmh),
                    Style::default().fg(C_TEXT).add_modifier(Modifier::BOLD),
                ),
                Span::styled(" km/h", Style::default().fg(C_MUTED)),
            ]),
        ])
        .alignment(Alignment::Center),
        metric_cols[2],
    );

    // Linha 2: Sparkline dos últimos 60s de potência
    let spark_data: Vec<u64> = t.power_history.iter().map(|&w| w as u64).collect();
    let max_w = spark_data.iter().copied().max().unwrap_or(100).max(150);
    let spark = Sparkline::default()
        .data(&spark_data)
        .max(max_w)
        .style(Style::default().fg(C_ORANGE).bg(C_CARD_ALT));
    frame.render_widget(spark, rows[1]);

    // Linha 3: Breakdown claro de Inclinação -> Resistência do rolo FE-C
    let offset = t.gear_grade_offset_pct;
    let (offset_tag, offset_col) = if offset.abs() < 0.05 {
        ("neutro", C_MUTED)
    } else if offset > 0.0 {
        ("peso", C_ORANGE_SOFT)
    } else {
        ("alívio", C_CYAN)
    };

    let target_str = match c.control_mode {
        ControlMode::SimulationGrade => format!("{:+.1}%", t.trainer_grade_pct),
        ControlMode::BasicResistance => format!("{:.0}% res", t.trainer_basic_resistance_pct),
    };

    let breakdown = Paragraph::new(vec![
        Line::from(""),
        Line::from(vec![
            Span::styled("Pista Zwift ", Style::default().fg(C_MUTED)),
            Span::styled(
                format!("{:+.1}%", t.zwift_grade_pct),
                Style::default().fg(C_TEXT).add_modifier(Modifier::BOLD),
            ),
            Span::styled("   +   Marcha ", Style::default().fg(C_MUTED)),
            Span::styled(
                format!("{:+.1}% ({})", offset, offset_tag),
                Style::default().fg(offset_col).add_modifier(Modifier::BOLD),
            ),
            Span::styled("   =   Rolo ", Style::default().fg(C_MUTED)),
            Span::styled(
                target_str,
                Style::default().fg(C_ORANGE).add_modifier(Modifier::BOLD),
            ),
        ]),
    ])
    .alignment(Alignment::Center);
    frame.render_widget(breakdown, rows[2]);
}

fn render_factor_panel(
    frame: &mut Frame,
    area: Rect,
    state: &UiStateSnapshot,
    hits: &mut HitAreas,
) {
    let c = &state.config;
    let block = Block::default()
        .title(Line::from(vec![
            Span::styled(
                " FATOR DE GEAR RATIO ",
                Style::default().fg(C_MUTED).add_modifier(Modifier::BOLD),
            ),
            Span::styled(
                format!(" {:.2}× ", c.gear_factor),
                Style::default()
                    .bg(C_ORANGE)
                    .fg(Color::White)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::raw(" "),
        ]))
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(Style::default().fg(C_BORDER))
        .style(Style::default().bg(C_CARD))
        .padding(Padding::horizontal(1));

    let inner = block.inner(area);
    frame.render_widget(block, area);

    let rows = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(3), // 6 presets (0.75 .. 3.00)
            Constraint::Length(2), // Gauge 0.25 .. 4.00
            Constraint::Length(1), // Espaço
            Constraint::Length(2), // Botão [G] Definir valor + Modo ANT+
        ])
        .split(inner);

    let preset_cols = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([
            Constraint::Ratio(1, 6),
            Constraint::Ratio(1, 6),
            Constraint::Ratio(1, 6),
            Constraint::Ratio(1, 6),
            Constraint::Ratio(1, 6),
            Constraint::Ratio(1, 6),
        ])
        .split(rows[0]);

    for (i, &val) in PRESET_FACTORS.iter().enumerate() {
        let active = (val - c.gear_factor).abs() < 0.015;
        let (fg, bg, bcol) = if active {
            (Color::White, C_ORANGE, C_ORANGE)
        } else {
            (C_TEXT, C_CARD_ALT, C_BORDER)
        };
        let btn = Paragraph::new(format!("{:.2}", val))
            .alignment(Alignment::Center)
            .style(Style::default().fg(fg).bg(bg).add_modifier(Modifier::BOLD))
            .block(
                Block::default()
                    .borders(Borders::ALL)
                    .border_type(BorderType::Rounded)
                    .border_style(Style::default().fg(bcol)),
            );
        frame.render_widget(btn, preset_cols[i]);
        hits.preset_rects[i] = preset_cols[i];
    }

    let ratio = ((c.gear_factor - 0.25) / (4.00 - 0.25)).clamp(0.0, 1.0);
    let gauge = Gauge::default()
        .gauge_style(Style::default().fg(C_ORANGE).bg(C_CARD_ALT))
        .ratio(ratio)
        .label(format!("0.25× ◀   {:.2}×   ▶ 4.00×  (↑/↓)", c.gear_factor));
    frame.render_widget(gauge, rows[1]);

    // Linha de ações: [G] Definir valor + Modo ANT+
    let action_cols = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Length(21), Constraint::Min(18)])
        .split(rows[3]);

    let custom_btn = Paragraph::new(Span::styled(
        " [G] Definir valor ",
        Style::default()
            .bg(C_CARD_ALT)
            .fg(C_CYAN)
            .add_modifier(Modifier::BOLD),
    ));
    frame.render_widget(custom_btn, action_cols[0]);
    hits.btn_custom_factor = action_cols[0];

    let mode_txt = match c.control_mode {
        ControlMode::SimulationGrade => "Simulação (%)",
        ControlMode::BasicResistance => "Resist. Básica",
    };
    let sim_span = if c.simulator_mode {
        Span::styled(
            " · SIM",
            Style::default().fg(C_YELLOW).add_modifier(Modifier::BOLD),
        )
    } else {
        Span::raw("")
    };
    frame.render_widget(
        Paragraph::new(Line::from(vec![
            Span::styled("ANT+ [M]: ", Style::default().fg(C_MUTED)),
            Span::styled(mode_txt, Style::default().fg(C_TEXT).add_modifier(Modifier::BOLD)),
            sim_span,
        ]))
        .alignment(Alignment::Right),
        action_cols[1],
    );
}

fn render_devices_panel(frame: &mut Frame, area: Rect, state: &UiStateSnapshot) {
    let d = &state.devices;
    let c = &state.config;
    let rec = &state.recording;

    let (ant_col, ant_txt) = if d.ant_stick_detected {
        (C_GREEN, d.ant_stick_name.clone())
    } else {
        (
            C_RED,
            d.ant_stick_error
                .clone()
                .unwrap_or_else(|| "Dongle ANT+ não detectado".into()),
        )
    };

    let (tr_col, tr_txt) = if d.trainer_connected {
        let label = if c.simulator_mode {
            "Simulador Virtual (ID #2026)".into()
        } else {
            format!("Smart Trainer FE-C (ID #{})", d.trainer_device_id)
        };
        (C_GREEN, label)
    } else if d.ant_stick_detected {
        (C_YELLOW, "Buscando sinal ANT+ FE-C...".into())
    } else {
        (C_DIM, "Aguardando dongle ANT+".into())
    };

    let (zw_col, zw_txt) = if d.zwift_connected {
        let label = if d.zwift_virtual_shifting_active {
            format!("Marcha Virtual ativa ({})", d.zwift_advertised_name)
        } else {
            format!("Conectado ({})", d.zwift_advertised_name)
        };
        (C_GREEN, label)
    } else {
        (
            C_YELLOW,
            format!("Pareie \"{}\" (Wi-Fi/Rede)", d.zwift_advertised_name),
        )
    };

    let (ble_col, ble_txt) = match d.ble_controller_state.as_str() {
        "connected" => {
            let name = d
                .ble_controller_name
                .as_deref()
                .unwrap_or("Zwift Controller");
            if d.zwift_connected {
                (
                    C_YELLOW,
                    format!("BLE: {} (bloqueia no Zwift · [B] desconectar)", name),
                )
            } else {
                (C_GREEN, format!("BLE: {}", name))
            }
        }
        "scanning" => (C_YELLOW, "Escaneando Zwift Play/Click... ([B] cancelar)".into()),
        "disconnecting" => (C_YELLOW, "Desconectando e liberando Bluetooth...".into()),
        _ => (C_MUTED, "Pareie direto no Zwift (ou [B] BLE p/ outros apps)".into()),
    };

    let (log_col, log_txt) = if rec.active {
        if let Some(ref err) = rec.error {
            (
                C_YELLOW,
                format!("Erro ao gravar ({}) — pare [L] e inicie de novo", err),
            )
        } else {
            (
                C_RED,
                format!(
                    "Gravando {} ({} amostras)",
                    rec.file_path.as_deref().unwrap_or("logs/treino.jsonl"),
                    rec.samples
                ),
            )
        }
    } else if let Some(ref last) = rec.last_saved_file {
        (C_GREEN, format!("Último salvo: {}", last))
    } else {
        (C_MUTED, "Aperte [L] para gravar log do treino".into())
    };

    let lines = vec![
        device_row(ant_col, "ANT+ USB   ", &ant_txt),
        device_row(tr_col, "Rolo FE-C  ", &tr_txt),
        device_row(zw_col, "Zwift      ", &zw_txt),
        device_row(ble_col, "Zwift Play ", &ble_txt),
        Line::from(Span::styled(
            "────────────────────────────────────────",
            Style::default().fg(C_BORDER),
        )),
        device_row(log_col, "Log Treino ", &log_txt),
    ];

    let p = Paragraph::new(lines)
        .wrap(Wrap { trim: true })
        .block(card_block("DISPOSITIVOS & GRAVAÇÃO", false));
    frame.render_widget(p, area);
}

fn device_row(dot_color: Color, label: &str, value: &str) -> Line<'static> {
    Line::from(vec![
        Span::styled("● ", Style::default().fg(dot_color)),
        Span::styled(
            label.to_string(),
            Style::default().fg(C_MUTED).add_modifier(Modifier::BOLD),
        ),
        Span::styled(value.to_string(), Style::default().fg(C_TEXT)),
    ])
}

fn render_logs_tab(
    frame: &mut Frame,
    area: Rect,
    logs: &[String],
    scroll_from_bottom: usize,
) {
    let block = card_block("LOGS EM TEMPO REAL (↑/↓ rolar · End fim)", false);
    let inner_height = block.inner(area).height as usize;
    let total = logs.len();
    let max_offset = total.saturating_sub(inner_height);
    let clamped_from_bottom = scroll_from_bottom.min(max_offset);
    let end = total.saturating_sub(clamped_from_bottom);
    let start = end.saturating_sub(inner_height);

    let styled_lines: Vec<Line> = logs[start..end]
        .iter()
        .map(|line| {
            let color = if line.contains(" ERROR ") {
                C_RED
            } else if line.contains(" WARN ") {
                C_YELLOW
            } else if line.contains(" INFO ") {
                C_GREEN
            } else {
                C_MUTED
            };
            Line::from(Span::styled(line.clone(), Style::default().fg(color)))
        })
        .collect();

    let p = Paragraph::new(styled_lines)
        .block(block)
        .wrap(Wrap { trim: false });
    frame.render_widget(p, area);
}

fn render_custom_factor_modal(
    frame: &mut Frame,
    area: Rect,
    input: &str,
    error: Option<&str>,
) {
    let popup = centered_rect(46, 9, area);
    frame.render_widget(Clear, popup);

    let mut lines = vec![
        Line::from(Span::styled(
            "Digite o novo Fator de Gear Ratio (0.25 a 4.00):",
            Style::default().fg(C_MUTED),
        )),
        Line::from(""),
        Line::from(vec![
            Span::styled("  Valor: ", Style::default().fg(C_MUTED)),
            Span::styled(
                format!(" {}_ ", input),
                Style::default()
                    .bg(C_CARD_ALT)
                    .fg(C_ORANGE_SOFT)
                    .add_modifier(Modifier::BOLD),
            ),
        ]),
        Line::from(""),
    ];

    if let Some(err) = error {
        lines.push(Line::from(Span::styled(err, Style::default().fg(C_RED))));
    } else {
        lines.push(Line::from(Span::styled(
            "[Enter] Aplicar   ·   [Esc] Cancelar",
            Style::default().fg(C_DIM),
        )));
    }

    let modal = Paragraph::new(lines)
        .alignment(Alignment::Center)
        .block(card_block("DEFINIR FATOR DE GEAR RATIO", true));
    frame.render_widget(modal, popup);
}

fn centered_rect(width: u16, height: u16, area: Rect) -> Rect {
    let w = width.min(area.width.saturating_sub(2));
    let h = height.min(area.height.saturating_sub(2));
    let x = area.x + (area.width.saturating_sub(w)) / 2;
    let y = area.y + (area.height.saturating_sub(h)) / 2;
    Rect::new(x, y, w, h)
}

fn render_footer(frame: &mut Frame, area: Rect, active_tab: usize) {
    let help = if active_tab == 0 {
        Line::from(vec![
            key_span("Tab/1-2"),
            Span::raw(" Abas  "),
            key_span("←/→"),
            Span::raw(" Marcha  "),
            key_span("↑/↓"),
            Span::raw(" Fator  "),
            key_span("G"),
            Span::raw(" Digitar valor  "),
            key_span("L"),
            Span::raw(" Gravar Log  "),
            key_span("M"),
            Span::raw(" Modo  "),
            key_span("S"),
            Span::raw(" Sim  "),
            key_span("R"),
            Span::raw(" Rebuscar  "),
            key_span("Q"),
            Span::raw(" Sair"),
        ])
    } else {
        Line::from(vec![
            key_span("Tab/1-2"),
            Span::raw(" Abas  "),
            key_span("↑/↓ · PgUp/PgDn"),
            Span::raw(" Rolar  "),
            key_span("End"),
            Span::raw(" Fim  "),
            key_span("L"),
            Span::raw(" Gravar Log  "),
            key_span("Q"),
            Span::raw(" Sair"),
        ])
    };

    frame.render_widget(
        Paragraph::new(help)
            .alignment(Alignment::Center)
            .style(Style::default().fg(C_MUTED)),
        area,
    );
}

fn key_span(k: &str) -> Span<'static> {
    Span::styled(
        format!("[{}]", k),
        Style::default().fg(C_ORANGE).add_modifier(Modifier::BOLD),
    )
}

/// Renderiza dígitos grandes (3 linhas em blocos Unicode) para leitura fácil de longe na bike.
fn render_big_number(text: &str, color: Color) -> [Line<'static>; 3] {
    let mut rows = [String::new(), String::new(), String::new()];
    for ch in text.chars() {
        let glyph = match ch {
            '0' => ["█▀█ ", "█ █ ", "▀▀▀ "],
            '1' => ["▀█  ", " █  ", "▀▀▀ "],
            '2' => ["▀▀█ ", "█▀▀ ", "▀▀▀ "],
            '3' => ["▀▀█ ", " ▀█ ", "▀▀▀ "],
            '4' => ["█ █ ", "▀▀█ ", "  ▀ "],
            '5' => ["█▀▀ ", "▀▀█ ", "▀▀▀ "],
            '6' => ["█▀▀ ", "█▀█ ", "▀▀▀ "],
            '7' => ["▀▀█ ", "  █ ", "  ▀ "],
            '8' => ["█▀█ ", "█▀█ ", "▀▀▀ "],
            '9' => ["█▀█ ", "▀▀█ ", "▀▀▀ "],
            _ => ["    ", "    ", "    "],
        };
        for i in 0..3 {
            rows[i].push_str(glyph[i]);
        }
    }
    let style = Style::default().fg(color).add_modifier(Modifier::BOLD);
    [
        Line::from(Span::styled(rows[0].clone(), style)),
        Line::from(Span::styled(rows[1].clone(), style)),
        Line::from(Span::styled(rows[2].clone(), style)),
    ]
}
