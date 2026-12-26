//! Gravador de log de treino em JSONL (`logs/treino_YYYYMMDD_HHMMSS.jsonl`).
//!
//! Registra a telemetria a 1 Hz (potência, cadência, velocidade, marcha virtual, gear ratio,
//! fator, inclinação do Zwift, ajuste da marcha, alvo enviado ao rolo FE-C) e todos os
//! eventos relevantes (trocas de marcha, comandos Zwift/DirCon, status ANT+) para análise
//! posterior de calibragem e melhorias.

use crate::cadence_filter::CadenceFilterState;
use crate::config::ControlMode;
use serde::Serialize;
use std::fs::{self, File, OpenOptions};
use std::io::{self, BufWriter, Write};
use std::path::Path;
use std::time::{Instant, SystemTime, UNIX_EPOCH};
use tracing::warn;

#[derive(Debug, Clone, Serialize, Default)]
pub struct RecordingSnapshot {
    pub active: bool,
    pub file_path: Option<String>,
    pub elapsed_sec: u64,
    pub samples: u64,
    pub last_saved_file: Option<String>,
    /// Primeiro erro de escrita da gravação atual (disco cheio, pasta removida…).
    pub error: Option<String>,
}

#[derive(Serialize)]
struct SessionStartRecord<'a> {
    #[serde(rename = "type")]
    kind: &'static str,
    started_unix: u64,
    gear_factor: f64,
    rider_weight_kg: f64,
    bike_weight_kg: f64,
    control_mode: ControlMode,
    trainer_device_id: u16,
    advertised_name: &'a str,
}

#[derive(Serialize)]
pub struct SampleRecord {
    #[serde(rename = "type")]
    pub kind: &'static str,
    pub t_sec: f64,
    pub power: u16,
    pub raw_power: u16,
    pub cadence: u8,
    pub physics_cadence_rpm: f64,
    pub cadence_filter_state: CadenceFilterState,
    pub heart_rate_bpm: u8,
    pub hrm_connected: bool,
    pub speed_kmh: f64,
    pub trainer_speed_kmh: f64,
    pub trainer_speed_age_ms: Option<u32>,
    pub virtual_gear: u8,
    pub zwift_ratio: f64,
    pub gear_factor: f64,
    pub effective_ratio: f64,
    pub zwift_grade_pct: f64,
    pub gear_offset_pct: f64,
    pub trainer_grade_pct: f64,
    pub trainer_basic_pct: f64,
    pub control_mode: ControlMode,
    pub trainer_connected: bool,
    /// Perda de pacotes do rolo nos últimos 30 s (%).
    pub fec_loss_pct: Option<f64>,
    pub zwift_connected: bool,
    pub zwift_vs_active: bool,
}

#[derive(Serialize)]
struct EventRecord<'a> {
    #[serde(rename = "type")]
    kind: &'static str,
    t_sec: f64,
    msg: &'a str,
}

#[derive(Serialize)]
struct SessionEndRecord {
    #[serde(rename = "type")]
    kind: &'static str,
    duration_sec: u64,
    samples: u64,
}

struct ActiveSession {
    file_path: String,
    writer: BufWriter<File>,
    started_at: Instant,
    samples: u64,
    /// Depois do primeiro erro de escrita a sessão para de escrever (evita um erro por segundo).
    error: Option<String>,
}

impl ActiveSession {
    fn write_line(&mut self, line: &str) -> io::Result<()> {
        writeln!(self.writer, "{}", line)
    }

    /// Escreve uma linha. `Err(Some(e))` só no primeiro erro (para reportar uma vez);
    /// depois dele as escritas são ignoradas com `Err(None)`.
    fn write_record(&mut self, line: &str, flush: bool) -> Result<(), Option<String>> {
        if self.error.is_some() {
            return Err(None);
        }
        let res = self
            .write_line(line)
            .and_then(|_| if flush { self.writer.flush() } else { Ok(()) });
        res.map_err(|err| {
            warn!("Gravação do treino falhou em {}: {}", self.file_path, err);
            self.error = Some(err.to_string());
            self.error.clone()
        })
    }
}

#[derive(Default)]
pub struct SessionRecorder {
    active: Option<ActiveSession>,
    last_saved_file: Option<String>,
    /// Erro novo ainda não mostrado ao usuário (ver [`SessionRecorder::take_new_error`]).
    unreported_error: Option<String>,
}

/// Cria o arquivo sem sobrescrever: se o nome já existe (duas gravações no mesmo
/// segundo), tenta `_2`, `_3`…
fn create_unique(dir: &Path, stem: &str) -> io::Result<(String, File)> {
    for n in 1..=100u32 {
        let name = if n == 1 {
            format!("{}.jsonl", stem)
        } else {
            format!("{}_{}.jsonl", stem, n)
        };
        let path = dir.join(&name);
        match OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(file) => return Ok((path.to_string_lossy().replace('\\', "/"), file)),
            Err(err) if err.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(err) => return Err(err),
        }
    }
    Err(io::Error::new(
        io::ErrorKind::AlreadyExists,
        format!("100 arquivos {}*.jsonl já existem", stem),
    ))
}

impl SessionRecorder {
    pub fn start(
        &mut self,
        gear_factor: f64,
        rider_weight_kg: f64,
        bike_weight_kg: f64,
        control_mode: ControlMode,
        trainer_device_id: u16,
        advertised_name: &str,
    ) -> anyhow::Result<String> {
        let logs_dir = crate::config::logs_dir();
        self.start_in(
            &logs_dir,
            gear_factor,
            rider_weight_kg,
            bike_weight_kg,
            control_mode,
            trainer_device_id,
            advertised_name,
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn start_in(
        &mut self,
        dir: &Path,
        gear_factor: f64,
        rider_weight_kg: f64,
        bike_weight_kg: f64,
        control_mode: ControlMode,
        trainer_device_id: u16,
        advertised_name: &str,
    ) -> anyhow::Result<String> {
        if let Some(sess) = &self.active {
            return Ok(sess.file_path.clone());
        }

        fs::create_dir_all(dir)?;
        let now_unix = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();
        let stamp = format_timestamp_utc(now_unix);
        let (file_path, file) = create_unique(dir, &format!("treino_{}", stamp))?;
        let mut writer = BufWriter::new(file);
        let header = SessionStartRecord {
            kind: "session_start",
            started_unix: now_unix,
            gear_factor,
            rider_weight_kg,
            bike_weight_kg,
            control_mode,
            trainer_device_id,
            advertised_name,
        };
        writeln!(writer, "{}", serde_json::to_string(&header)?)?;
        writer.flush()?;

        self.active = Some(ActiveSession {
            file_path: file_path.clone(),
            writer,
            started_at: Instant::now(),
            samples: 0,
            error: None,
        });
        self.unreported_error = None;

        Ok(file_path)
    }

    pub fn stop(&mut self) -> Option<String> {
        let mut sess = self.active.take()?;
        let footer = SessionEndRecord {
            kind: "session_end",
            duration_sec: sess.started_at.elapsed().as_secs(),
            samples: sess.samples,
        };
        if let Ok(line) = serde_json::to_string(&footer)
            && let Err(Some(err)) = sess.write_record(&line, true) {
                self.unreported_error = Some(err);
            }
        let saved = sess.file_path;
        self.last_saved_file = Some(saved.clone());
        Some(saved)
    }

    pub fn is_active(&self) -> bool {
        self.active.is_some()
    }

    pub fn record_event(&mut self, msg: &str) {
        if let Some(sess) = self.active.as_mut() {
            let rec = EventRecord {
                kind: "event",
                t_sec: (sess.started_at.elapsed().as_secs_f64() * 100.0).round() / 100.0,
                msg,
            };
            if let Ok(line) = serde_json::to_string(&rec)
                && let Err(Some(err)) = sess.write_record(&line, true) {
                    self.unreported_error = Some(err);
                }
        }
    }

    pub fn record_sample(&mut self, mut sample: SampleRecord) {
        if let Some(sess) = self.active.as_mut() {
            sample.t_sec = (sess.started_at.elapsed().as_secs_f64() * 100.0).round() / 100.0;
            if let Ok(line) = serde_json::to_string(&sample) {
                let flush = (sess.samples + 1) % 5 == 0;
                match sess.write_record(&line, flush) {
                    Ok(()) => sess.samples += 1,
                    Err(Some(err)) => self.unreported_error = Some(err),
                    Err(None) => {}
                }
            }
        }
    }

    /// Erro de escrita ainda não mostrado ao usuário; devolve uma vez por gravação.
    pub fn take_new_error(&mut self) -> Option<String> {
        self.unreported_error.take()
    }

    pub fn snapshot(&self) -> RecordingSnapshot {
        match &self.active {
            Some(sess) => RecordingSnapshot {
                active: true,
                file_path: Some(sess.file_path.clone()),
                elapsed_sec: sess.started_at.elapsed().as_secs(),
                samples: sess.samples,
                last_saved_file: self.last_saved_file.clone(),
                error: sess.error.clone(),
            },
            None => RecordingSnapshot {
                active: false,
                file_path: None,
                elapsed_sec: 0,
                samples: 0,
                last_saved_file: self.last_saved_file.clone(),
                error: None,
            },
        }
    }
}

/// Converte UNIX seconds em `AAAAMMDD_HHMMSS` **em UTC** (sem fuso horário local),
/// sem depender de `chrono`. No Brasil (UTC-3) o nome fica 3 h à frente do relógio.
fn format_timestamp_utc(unix_secs: u64) -> String {
    // Algoritmo de Howard Hinnant (days_from_civil inverso)
    let secs_of_day = unix_secs % 86400;
    let z = (unix_secs / 86400) as i64 + 719468;
    let era = if z >= 0 { z } else { z - 146096 } / 146097;
    let doe = (z - era * 146097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = (yoe as i64) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if m <= 2 { y + 1 } else { y };

    let hour = secs_of_day / 3600;
    let min = (secs_of_day % 3600) / 60;
    let sec = secs_of_day % 60;

    format!(
        "{:04}{:02}{:02}_{:02}{:02}{:02}",
        year, m, d, hour, min, sec
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(tag: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "trainershift_session_log_{}_{}_{}",
            tag,
            std::process::id(),
            SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos()
        ));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn start(rec: &mut SessionRecorder, dir: &Path) -> String {
        rec.start_in(dir, 1.0, 75.0, 9.0, ControlMode::default(), 1, "KICKR")
            .unwrap()
    }

    #[test]
    fn timestamp_is_utc() {
        assert_eq!(format_timestamp_utc(0), "19700101_000000");
        // 2026-12-15 12:48:44 UTC
        assert_eq!(format_timestamp_utc(1_797_338_924), "20261215_124844");
        // 29/02 em ano bissexto
        assert_eq!(format_timestamp_utc(951_782_400), "20000229_000000");
    }

    #[test]
    fn create_unique_never_overwrites() {
        let dir = temp_dir("unique");
        let (a, _) = create_unique(&dir, "treino_x").unwrap();
        let (b, _) = create_unique(&dir, "treino_x").unwrap();
        let (c, _) = create_unique(&dir, "treino_x").unwrap();
        assert!(a.ends_with("treino_x.jsonl"));
        assert!(b.ends_with("treino_x_2.jsonl"));
        assert!(c.ends_with("treino_x_3.jsonl"));
        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn two_recordings_in_the_same_second_keep_both_files() {
        let dir = temp_dir("same_second");
        let mut rec = SessionRecorder::default();
        let first = start(&mut rec, &dir);
        rec.record_event("primeira");
        assert_eq!(rec.stop().as_deref(), Some(first.as_str()));
        let second = start(&mut rec, &dir);
        rec.stop();
        // Pode virar o segundo entre as duas; o que importa é não sobrescrever.
        assert_ne!(first, second);
        let first_text = fs::read_to_string(&first).unwrap();
        assert!(first_text.contains("primeira"));
        assert!(first_text.contains("session_end"));
        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn start_while_active_returns_same_file() {
        let dir = temp_dir("active");
        let mut rec = SessionRecorder::default();
        let a = start(&mut rec, &dir);
        let b = start(&mut rec, &dir);
        assert_eq!(a, b);
        rec.stop();
        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn write_error_is_reported_once_and_stops_writing() {
        let dir = temp_dir("error");
        let mut rec = SessionRecorder::default();
        start(&mut rec, &dir);
        // Simula disco com erro: troca o arquivo por um somente-leitura.
        let ro = OpenOptions::new()
            .read(true)
            .open(&rec.active.as_ref().unwrap().file_path)
            .unwrap();
        rec.active.as_mut().unwrap().writer = BufWriter::with_capacity(0, ro);

        rec.record_event("falha 1");
        let err = rec.take_new_error();
        assert!(err.is_some(), "primeiro erro deve ser reportado");
        assert!(rec.snapshot().error.is_some());
        rec.record_event("falha 2");
        rec.record_event("falha 3");
        assert_eq!(rec.take_new_error(), None, "erro não se repete");
        assert!(rec.stop().is_some());
        assert_eq!(rec.take_new_error(), None);
        assert_eq!(rec.snapshot().error, None);
        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn samples_count_only_successful_writes() {
        let dir = temp_dir("count");
        let mut rec = SessionRecorder::default();
        let path = start(&mut rec, &dir);
        rec.record_event("ok");
        assert_eq!(rec.snapshot().samples, 0);
        // Eventos dão flush imediato para não se perderem em encerramento abrupto.
        let flushed = fs::read_to_string(&path).unwrap();
        assert!(flushed.contains("\"ok\""));

        rec.record_sample(SampleRecord {
            kind: "sample",
            t_sec: 1.0,
            power: 333,
            raw_power: 0,
            cadence: 80,
            physics_cadence_rpm: 80.5,
            cadence_filter_state: CadenceFilterState::Normal,
            heart_rate_bpm: 148,
            hrm_connected: true,
            speed_kmh: 32.0,
            trainer_speed_kmh: 45.2,
            trainer_speed_age_ms: Some(250),
            virtual_gear: 14,
            zwift_ratio: 2.82,
            gear_factor: 1.0,
            effective_ratio: 2.82,
            zwift_grade_pct: 1.0,
            gear_offset_pct: 1.5,
            trainer_grade_pct: 2.5,
            trainer_basic_pct: 48.0,
            control_mode: ControlMode::SimulationGrade,
            trainer_connected: true,
            fec_loss_pct: Some(3.2),
            zwift_connected: true,
            zwift_vs_active: true,
        });
        assert_eq!(rec.snapshot().samples, 1);

        rec.stop();
        assert!(!rec.is_active());
        assert_eq!(rec.stop(), None);
        let text = fs::read_to_string(&path).unwrap();
        assert!(text.contains("\"raw_power\":0"));
        assert!(text.contains("\"hrm_connected\":true"));
        assert!(text.contains("\"physics_cadence_rpm\":80.5"));
        assert!(text.contains("\"cadence_filter_state\":\"normal\""));
        assert!(text.contains("\"trainer_speed_kmh\":45.2"));
        assert!(text.contains("\"trainer_speed_age_ms\":250"));
        fs::remove_dir_all(&dir).ok();
    }
}
