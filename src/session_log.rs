//! Gravador de log de treino em JSONL (`logs/treino_YYYYMMDD_HHMMSS.jsonl`).
//!
//! Registra a telemetria a 1 Hz (potência, cadência, velocidade, marcha virtual, gear ratio,
//! fator, inclinação do Zwift, ajuste da marcha, alvo enviado ao ThinkRider X2Max) e todos os
//! eventos relevantes (trocas de marcha, comandos Zwift/DirCon, status ANT+) para análise
//! posterior de calibragem e melhorias.

use crate::config::ControlMode;
use serde::Serialize;
use std::fs::{self, File};
use std::io::{BufWriter, Write};
use std::path::Path;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

#[derive(Debug, Clone, Serialize, Default)]
pub struct RecordingSnapshot {
    pub active: bool,
    pub file_path: Option<String>,
    pub elapsed_sec: u64,
    pub samples: u64,
    pub last_saved_file: Option<String>,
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
    pub cadence: u8,
    pub heart_rate_bpm: u8,
    pub speed_kmh: f64,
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
}

#[derive(Default)]
pub struct SessionRecorder {
    active: Option<ActiveSession>,
    last_saved_file: Option<String>,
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
        if self.active.is_some() {
            return Ok(self.active.as_ref().unwrap().file_path.clone());
        }

        fs::create_dir_all(Path::new("logs"))?;
        let now_unix = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();
        let stamp = format_timestamp_utc(now_unix);
        let file_path = format!("logs/treino_{}.jsonl", stamp);

        let file = File::create(&file_path)?;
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
        });

        Ok(file_path)
    }

    pub fn stop(&mut self) -> Option<String> {
        let mut sess = self.active.take()?;
        let footer = SessionEndRecord {
            kind: "session_end",
            duration_sec: sess.started_at.elapsed().as_secs(),
            samples: sess.samples,
        };
        if let Ok(line) = serde_json::to_string(&footer) {
            let _ = writeln!(sess.writer, "{}", line);
        }
        let _ = sess.writer.flush();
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
            if let Ok(line) = serde_json::to_string(&rec) {
                let _ = writeln!(sess.writer, "{}", line);
            }
        }
    }

    pub fn record_sample(&mut self, mut sample: SampleRecord) {
        if let Some(sess) = self.active.as_mut() {
            sample.t_sec = (sess.started_at.elapsed().as_secs_f64() * 100.0).round() / 100.0;
            if let Ok(line) = serde_json::to_string(&sample) {
                let _ = writeln!(sess.writer, "{}", line);
                sess.samples += 1;
                if sess.samples % 5 == 0 {
                    let _ = sess.writer.flush();
                }
            }
        }
    }

    pub fn snapshot(&self) -> RecordingSnapshot {
        match &self.active {
            Some(sess) => RecordingSnapshot {
                active: true,
                file_path: Some(sess.file_path.clone()),
                elapsed_sec: sess.started_at.elapsed().as_secs(),
                samples: sess.samples,
                last_saved_file: self.last_saved_file.clone(),
            },
            None => RecordingSnapshot {
                active: false,
                file_path: None,
                elapsed_sec: 0,
                samples: 0,
                last_saved_file: self.last_saved_file.clone(),
            },
        }
    }
}

/// Conversão civil leve de UNIX seconds (UTC-3 aproximado para nome de arquivo legível) sem depender de `chrono`.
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
