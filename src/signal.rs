//! Saúde do sinal ANT+: perda de pacotes do rolo (FE-C) e do monitor cardíaco,
//! confirmação dos comandos enviados ao rolo e quantas vezes os filtros de potência
//! atuaram. Só observa: nada aqui altera potência, cadência ou comandos.
//!
//! O worker ANT+ grava em [`record`]; a interface lê [`snapshot`] via `/api/signal`.

use serde::Serialize;
use std::collections::VecDeque;
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// Janela deslizante das taxas e perdas.
pub const WINDOW: Duration = Duration::from_secs(30);
const LATENCY_SAMPLES: usize = 20;

/// Contagens de sucesso/falha em baldes de 1 s dentro de [`WINDOW`].
#[derive(Debug)]
pub struct Rolling {
    buckets: VecDeque<(Instant, u32, u32)>,
}

impl Rolling {
    pub const fn new() -> Self {
        Self {
            buckets: VecDeque::new(),
        }
    }

    pub fn add(&mut self, now: Instant, ok: u32, fail: u32) {
        while self
            .buckets
            .front()
            .is_some_and(|b| now.saturating_duration_since(b.0) > WINDOW)
        {
            self.buckets.pop_front();
        }
        match self.buckets.back_mut() {
            Some(b) if now.saturating_duration_since(b.0) < Duration::from_secs(1) => {
                b.1 = b.1.saturating_add(ok);
                b.2 = b.2.saturating_add(fail);
            }
            _ => self.buckets.push_back((now, ok, fail)),
        }
    }

    /// `(ok, falhas, segundos cobertos)` dentro da janela.
    pub fn totals(&self, now: Instant) -> (u32, u32, f64) {
        let live = self
            .buckets
            .iter()
            .filter(|b| now.saturating_duration_since(b.0) <= WINDOW);
        let (mut ok, mut fail, mut first) = (0u32, 0u32, None);
        for b in live {
            ok = ok.saturating_add(b.1);
            fail = fail.saturating_add(b.2);
            first.get_or_insert(b.0);
        }
        let covered = first.map_or(0.0, |t: Instant| {
            now.saturating_duration_since(t)
                .as_secs_f64()
                .clamp(1.0, WINDOW.as_secs_f64())
        });
        (ok, fail, covered)
    }

    pub fn clear(&mut self) {
        self.buckets.clear();
    }
}

impl Default for Rolling {
    fn default() -> Self {
        Self::new()
    }
}

#[derive(Debug)]
pub struct SignalStats {
    pub fec: Rolling,
    pub hrm: Rolling,
    pub tx: Rolling,
    ack_ms: VecDeque<u32>,
    shift_ms: VecDeque<u32>,
    pub zero_filtered: u32,
    pub accum_recovered: u32,
    pub frozen: u32,
    pub searches: u32,
    pub stick_restarts: u32,
    pub last_packet: Option<Instant>,
}

impl SignalStats {
    pub const fn new() -> Self {
        Self {
            fec: Rolling::new(),
            hrm: Rolling::new(),
            tx: Rolling::new(),
            ack_ms: VecDeque::new(),
            shift_ms: VecDeque::new(),
            zero_filtered: 0,
            accum_recovered: 0,
            frozen: 0,
            searches: 0,
            stick_restarts: 0,
            last_packet: None,
        }
    }

    fn sample(list: &mut VecDeque<u32>, latency: Duration) {
        if list.len() == LATENCY_SAMPLES {
            list.pop_front();
        }
        list.push_back(latency.as_millis().min(60_000) as u32);
    }

    /// Comando FE-C confirmado pelo rolo `latency` depois de enviado.
    pub fn tx_acked(&mut self, now: Instant, latency: Duration) {
        self.tx.add(now, 1, 0);
        Self::sample(&mut self.ack_ms, latency);
    }

    /// Troca de marcha (ou outro comando urgente) confirmada pelo rolo.
    pub fn shift_acked(&mut self, latency: Duration) {
        Self::sample(&mut self.shift_ms, latency);
    }

    pub fn snapshot(&self, now: Instant) -> SignalSnapshot {
        let link = |r: &Rolling| {
            let (ok, missed, secs) = r.totals(now);
            let seen = ok + missed;
            LinkSnapshot {
                packets: ok,
                missed,
                loss_pct: (seen > 0).then(|| f64::from(missed) * 100.0 / f64::from(seen)),
                rate_hz: if secs > 0.0 { f64::from(ok) / secs } else { 0.0 },
                quality: quality(ok, missed),
            }
        };
        let (acked, failed, _) = self.tx.totals(now);
        SignalSnapshot {
            window_s: WINDOW.as_secs() as u32,
            fec: link(&self.fec),
            hrm: link(&self.hrm),
            tx_acked: acked,
            tx_failed: failed,
            ack_ms: median(&self.ack_ms),
            ack_ms_max: self.ack_ms.iter().copied().max(),
            shift_ms: median(&self.shift_ms),
            zero_filtered: self.zero_filtered,
            accum_recovered: self.accum_recovered,
            frozen: self.frozen,
            searches: self.searches,
            stick_restarts: self.stick_restarts,
            last_packet_s: self
                .last_packet
                .map(|t| now.saturating_duration_since(t).as_secs_f64()),
        }
    }
}

impl Default for SignalStats {
    fn default() -> Self {
        Self::new()
    }
}

fn median(list: &VecDeque<u32>) -> Option<u32> {
    let mut v: Vec<u32> = list.iter().copied().collect();
    if v.is_empty() {
        return None;
    }
    v.sort_unstable();
    Some(v[v.len() / 2])
}

/// `none` sem dados; até 2% de perda `good`, até 10% `fair`, acima `poor`.
pub fn quality(ok: u32, missed: u32) -> &'static str {
    let seen = ok + missed;
    if seen == 0 {
        return "none";
    }
    let loss = f64::from(missed) / f64::from(seen);
    if loss <= 0.02 {
        "good"
    } else if loss <= 0.10 {
        "fair"
    } else {
        "poor"
    }
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct LinkSnapshot {
    pub packets: u32,
    pub missed: u32,
    pub loss_pct: Option<f64>,
    pub rate_hz: f64,
    pub quality: &'static str,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct SignalSnapshot {
    pub window_s: u32,
    pub fec: LinkSnapshot,
    pub hrm: LinkSnapshot,
    pub tx_acked: u32,
    pub tx_failed: u32,
    /// Mediana dos últimos 20 comandos: envio → confirmação do rolo.
    pub ack_ms: Option<u32>,
    pub ack_ms_max: Option<u32>,
    /// Mediana das últimas trocas de marcha: pedido → confirmação do rolo.
    pub shift_ms: Option<u32>,
    pub zero_filtered: u32,
    pub accum_recovered: u32,
    pub frozen: u32,
    pub searches: u32,
    pub stick_restarts: u32,
    pub last_packet_s: Option<f64>,
}

static STATS: Mutex<SignalStats> = Mutex::new(SignalStats::new());

pub fn record(f: impl FnOnce(&mut SignalStats)) {
    if let Ok(mut s) = STATS.lock() {
        f(&mut s);
    }
}

pub fn snapshot() -> SignalSnapshot {
    let now = Instant::now();
    STATS
        .lock()
        .map(|s| s.snapshot(now))
        .unwrap_or_else(|_| SignalStats::new().snapshot(now))
}

pub fn reset() {
    if let Ok(mut s) = STATS.lock() {
        *s = SignalStats::new();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rolling_window_drops_old_buckets_and_reports_rate() {
        let t0 = Instant::now();
        let mut r = Rolling::new();
        assert_eq!(r.totals(t0), (0, 0, 0.0));
        // Um único pacote ainda conta como 1 s de janela (sem dividir por zero).
        let mut one = Rolling::new();
        one.add(t0, 1, 0);
        assert_eq!(one.totals(t0), (1, 0, 1.0));
        for s in 0..10 {
            r.add(t0 + Duration::from_secs(s), 4, 0);
        }
        r.add(t0 + Duration::from_millis(9500), 0, 1);
        let (ok, fail, secs) = r.totals(t0 + Duration::from_secs(9));
        assert_eq!((ok, fail), (40, 1));
        assert_eq!(secs, 9.0);
        // 40 s depois só sobra o que caiu dentro da janela.
        r.add(t0 + Duration::from_secs(45), 4, 0);
        assert_eq!(r.totals(t0 + Duration::from_secs(45)).0, 4);
        // Nada novo: a janela esvazia sem precisar de outra amostra.
        assert_eq!(r.totals(t0 + Duration::from_secs(100)), (0, 0, 0.0));
        r.clear();
        assert_eq!(r.totals(t0), (0, 0, 0.0));
    }

    #[test]
    fn quality_thresholds() {
        assert_eq!(quality(0, 0), "none");
        assert_eq!(quality(98, 2), "good");
        assert_eq!(quality(97, 3), "fair");
        assert_eq!(quality(90, 10), "fair");
        assert_eq!(quality(89, 11), "poor");
        assert_eq!(quality(0, 5), "poor");
    }

    #[test]
    fn snapshot_reports_loss_rate_and_latency_medians() {
        let t0 = Instant::now();
        let mut s = SignalStats::new();
        let empty = s.snapshot(t0);
        assert_eq!(empty.fec.quality, "none");
        assert_eq!(empty.fec.loss_pct, None);
        assert_eq!(empty.ack_ms, None);
        assert_eq!(empty.last_packet_s, None);

        for i in 0..20u64 {
            let t = t0 + Duration::from_millis(250 * i);
            s.fec.add(t, 1, 0);
            s.last_packet = Some(t);
        }
        s.fec.add(t0 + Duration::from_millis(4750), 0, 5);
        for ms in [40, 60, 50, 900, 45] {
            s.tx_acked(t0, Duration::from_millis(ms));
        }
        s.tx.add(t0, 0, 1);
        s.shift_acked(Duration::from_millis(300));
        let snap = s.snapshot(t0 + Duration::from_millis(4750));
        assert_eq!((snap.fec.packets, snap.fec.missed), (20, 5));
        assert_eq!(snap.fec.loss_pct, Some(20.0));
        assert_eq!(snap.fec.quality, "poor");
        assert!((snap.fec.rate_hz - 4.0).abs() < 0.3, "{}", snap.fec.rate_hz);
        assert_eq!((snap.tx_acked, snap.tx_failed), (5, 1));
        assert_eq!(snap.ack_ms, Some(50));
        assert_eq!(snap.ack_ms_max, Some(900));
        assert_eq!(snap.shift_ms, Some(300));
        assert_eq!(snap.last_packet_s, Some(0.0));
        assert_eq!(snap.hrm.quality, "none");
    }

    #[test]
    fn latency_keeps_only_recent_samples() {
        let mut s = SignalStats::new();
        for _ in 0..LATENCY_SAMPLES {
            s.tx_acked(Instant::now(), Duration::from_secs(5));
        }
        for _ in 0..LATENCY_SAMPLES {
            s.tx_acked(Instant::now(), Duration::from_millis(30));
        }
        let snap = s.snapshot(Instant::now());
        assert_eq!(snap.ack_ms, Some(30));
        assert_eq!(snap.ack_ms_max, Some(30));
        // Latência absurda é limitada a 60 s.
        s.shift_acked(Duration::from_secs(3600));
        assert_eq!(s.snapshot(Instant::now()).shift_ms, Some(60_000));
    }
}
