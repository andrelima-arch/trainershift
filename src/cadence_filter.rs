//! Filtro de confiabilidade de cadência exclusivo da malha de resistência física.
//!
//! Protege `smoothed_cadence_rpm` (entrada da física em `physics.rs`) contra picos irreais
//! (ex.: harmônico 2× de ~200+ rpm em rolos com cadência estimada) e quedas falsas para
//! `0 rpm` sob carga (que causavam falso relaxamento de *coasting* para 70 rpm e saltos
//! bruscos de inclinação), **sem jamais alterar** a potência, a cadência ou as revoluções
//! de pedivela transmitidas ao Zwift/MyWhoosh.

use serde::Serialize;
use std::collections::VecDeque;
use std::time::{Duration, Instant};

/// Estado interno da máquina de confiabilidade da cadência usada pela física.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum CadenceFilterState {
    Normal,
    Suspect,
    Fault,
    Recovery,
}

impl CadenceFilterState {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Normal => "normal",
            Self::Suspect => "suspect",
            Self::Fault => "fault",
            Self::Recovery => "recovery",
        }
    }
}

/// Entrada de telemetria para um passo do [`CadencePhysicsFilter`].
#[derive(Debug, Clone, Copy)]
pub struct CadenceSampleInput {
    pub raw_cadence_rpm: u8,
    pub power_watts: u16,
    pub trainer_speed_kmh: f64,
    /// Instante da última leitura válida de velocidade física (ANT+ FE-C Page 0x10).
    pub speed_updated_at: Option<Instant>,
    /// `true` quando a Page 0x19 trouxe avanço real (não repetição de buffer congelado).
    pub page19_progressed: bool,
    pub now: Instant,
}

/// Resultado de um passo do [`CadencePhysicsFilter`].
#[derive(Debug, Clone, Copy)]
pub struct CadenceFilterOutput {
    /// Cadência suavizada e protegida para alimentar `PhysicsInput::smoothed_cadence_rpm`.
    pub physics_cadence_rpm: f64,
    pub state: CadenceFilterState,
    /// Mudança relevante de estado / motivo para diagnóstico discreto no `.jsonl`.
    pub transition_reason: Option<&'static str>,
}

#[derive(Debug, Clone, Copy)]
enum SpeedFreshness {
    /// Idade <= 1,5 s e velocidade >= 5,0 km/h: válida para validação, sprint, inferência e calibração.
    Fresh(f64),
    /// 1,5 s < idade <= 2,0 s: apenas mantém a referência atual (sem validar sprint, inferir ou recalibrar).
    Holding,
    /// Idade > 2,0 s, ausente (`None`) ou < 5,0 km/h.
    Unavailable,
}

#[derive(Debug, Clone, Copy)]
struct TimedCadence {
    at: Instant,
    rpm: u8,
}

/// Filtro de 4 estados para blindar a cadência usada exclusivamente na física de resistência.
#[derive(Debug, Clone)]
pub struct CadencePhysicsFilter {
    state: CadenceFilterState,
    smoothed_cadence_rpm: f64,
    under_effort: bool,
    last_update_at: Option<Instant>,
    last_pedaling_at: Instant,

    // Histórico recente (10 s) de cadências confiáveis para mediana e detecção de salto.
    trusted_history: VecDeque<TimedCadence>,
    prev_normal_cadence: Option<TimedCadence>,

    // Calibração adaptativa da relação física observada (km/h por RPM).
    kmh_per_rpm: Option<f64>,
    cal_init_start: Option<Instant>,
    cal_init_sum: f64,
    cal_init_count: u32,
    pending_shift_ratio: Option<f64>,
    pending_shift_since: Option<Instant>,

    // Controle de falha / retenção limitada (5 s a partir do 1º sinal de falha, sem reiniciar).
    fault_started_at: Option<Instant>,
    frozen_ref_rpm: f64,
    last_valid_inferred_rpm: Option<f64>,

    // Janela de confirmação de recuperação (3 s completos de leituras novas e coerentes).
    recovery_samples: VecDeque<TimedCadence>,
    recovery_blend_until: Option<Instant>,
}

impl CadencePhysicsFilter {
    pub const NEUTRAL_CADENCE_RPM: f64 = 70.0;
    pub const MIN_PHYSICS_CADENCE_RPM: f64 = 45.0;
    pub const MAX_PHYSICS_CADENCE_RPM: f64 = 125.0;

    pub const HISTORY_WINDOW: Duration = Duration::from_secs(10);
    pub const MIN_HISTORY_SPAN: Duration = Duration::from_secs(3);

    pub const SPEED_FRESH_MAX_AGE: Duration = Duration::from_millis(1500);
    pub const SPEED_HOLD_MAX_AGE: Duration = Duration::from_millis(2000);
    pub const MIN_VALID_SPEED_KMH: f64 = 5.0;

    pub const MAX_HOLD_WITHOUT_SPEED: Duration = Duration::from_secs(5);
    pub const RECOVERY_CONFIRM_DURATION: Duration = Duration::from_secs(3);
    pub const RECOVERY_MAX_SAMPLE_GAP: Duration = Duration::from_millis(1500);
    pub const RECOVERY_NO_SPEED_MAX_SPAN_RPM: u8 = 10;
    pub const RECOVERY_MIN_PLAUSIBLE_RPM: u8 = 20;
    pub const RECOVERY_MAX_PLAUSIBLE_NO_SPEED_RPM: u8 = 130;
    pub const RECOVERY_BLEND_DURATION: Duration = Duration::from_secs(2);

    pub const SUSPECT_MAX_CADENCE_RPM: u8 = 155;
    pub const SUSPECT_JUMP_RPM: u8 = 40;
    pub const SUSPECT_JUMP_WINDOW: Duration = Duration::from_millis(2500);
    pub const SPEED_MISMATCH_HIGH_MIN_RPM: u8 = 130;
    pub const SPEED_COMPAT_TOLERANCE: f64 = 0.30;

    pub const EFFORT_ENTER_WATTS: u16 = 30;
    pub const EFFORT_EXIT_WATTS: u16 = 15;
    pub const COASTING_HOLD: Duration = Duration::from_secs(3);

    pub const CAL_MIN_CADENCE_RPM: u8 = 40;
    pub const CAL_MAX_CADENCE_RPM: u8 = 135;
    pub const CAL_SHIFT_MAX_CADENCE_RPM: u8 = 130;
    pub const CAL_MAX_STEP_DELTA_RPM: u8 = 12;
    pub const CAL_MIN_RATIO: f64 = 0.05;
    pub const CAL_MAX_RATIO: f64 = 1.20;
    pub const CAL_INIT_DURATION: Duration = Duration::from_secs(2);
    pub const CAL_SHIFT_CONFIRM_DURATION: Duration = Duration::from_secs(3);

    /// Taxa máxima de retorno gradual para 70 rpm após expirar a retenção de 5 s.
    pub const FALLBACK_NEUTRAL_SLEW_RPM_PER_SEC: f64 = 4.0;
    /// Taxa máxima de variação durante recuperação/reintrodução suave.
    pub const RECOVERY_BLEND_SLEW_RPM_PER_SEC: f64 = 12.0;
    /// Taxa máxima de ajuste ao seguir cadência inferida pela velocidade física.
    pub const INFERRED_SLEW_RPM_PER_SEC: f64 = 15.0;

    pub fn new(now: Instant) -> Self {
        Self {
            state: CadenceFilterState::Normal,
            smoothed_cadence_rpm: Self::NEUTRAL_CADENCE_RPM,
            under_effort: false,
            last_update_at: None,
            last_pedaling_at: now.checked_sub(Duration::from_secs(10)).unwrap_or(now),
            trusted_history: VecDeque::with_capacity(48),
            prev_normal_cadence: None,
            kmh_per_rpm: None,
            cal_init_start: None,
            cal_init_sum: 0.0,
            cal_init_count: 0,
            pending_shift_ratio: None,
            pending_shift_since: None,
            fault_started_at: None,
            frozen_ref_rpm: Self::NEUTRAL_CADENCE_RPM,
            last_valid_inferred_rpm: None,
            recovery_samples: VecDeque::with_capacity(24),
            recovery_blend_until: None,
        }
    }

    /// Reseta completamente o filtro (usado em desconexão ou troca de rolo).
    pub fn reset(&mut self, now: Instant) {
        *self = Self::new(now);
    }

    pub fn physics_cadence_rpm(&self) -> f64 {
        self.smoothed_cadence_rpm
    }

    pub fn state(&self) -> CadenceFilterState {
        self.state
    }

    pub fn calibrated_kmh_per_rpm(&self) -> Option<f64> {
        self.kmh_per_rpm
    }

    pub fn update(&mut self, input: CadenceSampleInput) -> CadenceFilterOutput {
        let now = input.now;
        let dt = self
            .last_update_at
            .map(|prev| now.saturating_duration_since(prev).as_secs_f64().clamp(0.0, 2.0))
            .unwrap_or(0.25);
        self.last_update_at = Some(now);

        // 1) Histerese de esforço (entra >= 30 W, sai <= 15 W).
        if self.under_effort {
            if input.power_watts <= Self::EFFORT_EXIT_WATTS {
                self.under_effort = false;
            }
        } else if input.power_watts >= Self::EFFORT_ENTER_WATTS {
            self.under_effort = true;
        }

        // 2) Classifica a idade da velocidade física (Page 0x10).
        let speed_freshness = classify_speed(input.trainer_speed_kmh, input.speed_updated_at, now);
        let fresh_inferred_rpm = match (speed_freshness, self.kmh_per_rpm) {
            (SpeedFreshness::Fresh(spd), Some(ratio)) if ratio > 0.0 => Some(spd / ratio),
            _ => None,
        };

        let prev_state = self.state;
        let mut transition_reason: Option<&'static str> = None;

        // 3) Parada real / coasting: sem esforço ativo e cadência baixa/zero.
        // Cancela qualquer proteção de falha e preserva integralmente o comportamento original.
        if !self.under_effort && input.raw_cadence_rpm < Self::RECOVERY_MIN_PLAUSIBLE_RPM {
            if prev_state != CadenceFilterState::Normal {
                transition_reason = Some("coasting_real");
            }
            self.clear_fault_state();
            self.pending_shift_ratio = None;
            self.pending_shift_since = None;
            if now.saturating_duration_since(self.last_pedaling_at) >= Self::COASTING_HOLD {
                let alpha = (1.0 - (-dt / 2.0).exp()).clamp(0.02, 0.3);
                self.smoothed_cadence_rpm +=
                    (Self::NEUTRAL_CADENCE_RPM - self.smoothed_cadence_rpm) * alpha;
            }
            return CadenceFilterOutput {
                physics_cadence_rpm: self.smoothed_cadence_rpm,
                state: self.state,
                transition_reason,
            };
        }

        // 4) Máquina de estados quando há pedalada ou esforço ativo.
        match self.state {
            CadenceFilterState::Normal => {
                if input.raw_cadence_rpm == 0 {
                    // `under_effort == true` (garantido pelo ramo de coasting acima).
                    self.enter_fault(CadenceFilterState::Fault, now);
                    transition_reason = Some("cadencia_zero_sob_esforco");
                    self.apply_protected_cadence(speed_freshness, fresh_inferred_rpm, now, dt);
                } else if let Some(reason) =
                    self.detect_normal_anomaly(input.raw_cadence_rpm, fresh_inferred_rpm, now)
                {
                    self.enter_fault(CadenceFilterState::Suspect, now);
                    transition_reason = Some(reason);
                    self.apply_protected_cadence(speed_freshness, fresh_inferred_rpm, now, dt);
                } else {
                    // Leitura normal confiável (inclui subidas lentas 1..19 rpm sob esforço >= 30 W
                    // e sprints reais até 155 rpm corroborados pela velocidade física).
                    self.last_pedaling_at = now;
                    self.apply_normal_ema(input.raw_cadence_rpm, now, dt);

                    if input.page19_progressed {
                        self.record_trusted_cadence(input.raw_cadence_rpm, now);
                        self.maybe_update_calibration(
                            input.raw_cadence_rpm,
                            speed_freshness,
                            now,
                            dt,
                        );
                        self.prev_normal_cadence = Some(TimedCadence {
                            at: now,
                            rpm: input.raw_cadence_rpm,
                        });
                    }
                }
            }
            CadenceFilterState::Suspect | CadenceFilterState::Fault | CadenceFilterState::Recovery => {
                if input.raw_cadence_rpm == 0 {
                    self.recovery_samples.clear();
                    if self.state != CadenceFilterState::Fault {
                        self.state = CadenceFilterState::Fault;
                        transition_reason = Some("cadencia_zero_em_falha");
                    }
                    self.apply_protected_cadence(speed_freshness, fresh_inferred_rpm, now, dt);
                } else if self.is_recovery_candidate(
                    input.raw_cadence_rpm,
                    speed_freshness,
                    fresh_inferred_rpm,
                    now,
                ) {
                    if input.page19_progressed {
                        // Lacuna grande ou instabilidade reinicia a evidência de recuperação.
                        if let Some(last) = self.recovery_samples.back()
                            && now.saturating_duration_since(last.at) > Self::RECOVERY_MAX_SAMPLE_GAP
                        {
                            self.recovery_samples.clear();
                        }

                        self.recovery_samples.push_back(TimedCadence {
                            at: now,
                            rpm: input.raw_cadence_rpm,
                        });
                        self.prune_recovery_window(now);

                        if !self.is_recovery_window_coherent(speed_freshness, fresh_inferred_rpm) {
                            // Ex.: rampa progressiva falsa 117→129→133→148→153 sem velocidade.
                            self.recovery_samples.clear();
                            if self.state == CadenceFilterState::Recovery {
                                self.state = CadenceFilterState::Suspect;
                                transition_reason = Some("recuperacao_incoerente");
                            }
                            self.apply_protected_cadence(
                                speed_freshness,
                                fresh_inferred_rpm,
                                now,
                                dt,
                            );
                        } else if self.recovery_window_confirmed(now) {
                            // 3 s completos de leituras novas e coerentes confirmados!
                            self.state = CadenceFilterState::Normal;
                            self.fault_started_at = None;
                            self.last_valid_inferred_rpm = None;
                            self.recovery_blend_until = Some(now + Self::RECOVERY_BLEND_DURATION);
                            self.last_pedaling_at = now;
                            // Semeia o histórico confiável com as leituras confirmadas da recuperação.
                            self.trusted_history.clear();
                            for sample in &self.recovery_samples {
                                self.trusted_history.push_back(*sample);
                            }
                            self.prev_normal_cadence = self.recovery_samples.back().copied();
                            self.recovery_samples.clear();
                            transition_reason = Some("recuperacao_confirmada");
                            self.apply_normal_ema(input.raw_cadence_rpm, now, dt);
                        } else {
                            if self.state != CadenceFilterState::Recovery {
                                self.state = CadenceFilterState::Recovery;
                                transition_reason = Some("inicio_recuperacao");
                            }
                            self.apply_protected_cadence(
                                speed_freshness,
                                fresh_inferred_rpm,
                                now,
                                dt,
                            );
                        }
                    } else {
                        // Pacote repetido (buffer congelado): não conta como evidência nem avança recuperação.
                        if let Some(last) = self.recovery_samples.back()
                            && now.saturating_duration_since(last.at) > Self::RECOVERY_MAX_SAMPLE_GAP
                        {
                            self.recovery_samples.clear();
                            if self.state == CadenceFilterState::Recovery {
                                self.state = CadenceFilterState::Fault;
                                transition_reason = Some("lacuna_recuperacao");
                            }
                        }
                        self.apply_protected_cadence(speed_freshness, fresh_inferred_rpm, now, dt);
                    }
                } else {
                    // Continua anômalo (> 155 rpm, incompatível com velocidade física, ou fora da faixa plausível).
                    self.recovery_samples.clear();
                    if self.state == CadenceFilterState::Recovery {
                        self.state = CadenceFilterState::Suspect;
                        transition_reason = Some("pico_durante_recuperacao");
                    } else if self.state == CadenceFilterState::Suspect
                        && self.fault_elapsed(now) >= Duration::from_secs(1)
                    {
                        self.state = CadenceFilterState::Fault;
                    }
                    self.apply_protected_cadence(speed_freshness, fresh_inferred_rpm, now, dt);
                }
            }
        }

        CadenceFilterOutput {
            physics_cadence_rpm: self.smoothed_cadence_rpm,
            state: self.state,
            transition_reason,
        }
    }

    fn enter_fault(&mut self, next_state: CadenceFilterState, now: Instant) {
        if self.fault_started_at.is_none() {
            self.fault_started_at = Some(now);
            self.frozen_ref_rpm = self
                .trusted_median(now)
                .unwrap_or(self.smoothed_cadence_rpm)
                .clamp(Self::MIN_PHYSICS_CADENCE_RPM, Self::MAX_PHYSICS_CADENCE_RPM);
            self.last_valid_inferred_rpm = None;
        }
        self.state = next_state;
        self.recovery_samples.clear();
        self.pending_shift_ratio = None;
        self.pending_shift_since = None;
    }

    fn clear_fault_state(&mut self) {
        self.state = CadenceFilterState::Normal;
        self.fault_started_at = None;
        self.last_valid_inferred_rpm = None;
        self.recovery_samples.clear();
    }

    fn fault_elapsed(&self, now: Instant) -> Duration {
        self.fault_started_at
            .map(|start| now.saturating_duration_since(start))
            .unwrap_or(Duration::ZERO)
    }

    fn detect_normal_anomaly(
        &self,
        raw_cadence_rpm: u8,
        fresh_inferred_rpm: Option<f64>,
        now: Instant,
    ) -> Option<&'static str> {
        // 1) Teto fisiológico absoluto.
        if raw_cadence_rpm > Self::SUSPECT_MAX_CADENCE_RPM {
            return Some("cadencia_excessiva");
        }

        // 2) Cadência alta (> 130 rpm) divergente da velocidade física calibrada e fresca.
        if raw_cadence_rpm > Self::SPEED_MISMATCH_HIGH_MIN_RPM
            && let Some(inferred) = fresh_inferred_rpm
            && inferred >= 20.0
            && (raw_cadence_rpm as f64) > inferred * (1.0 + Self::SPEED_COMPAT_TOLERANCE)
        {
            return Some("divergencia_velocidade_fisica");
        }

        // 3) Salto súbito (> +40 rpm em até 2,5 s) comparado ao histórico confiável recente.
        //    Aceito quando a velocidade física fresca corrobora a aceleração (sprint legítimo).
        if let Some(min_recent) = self.min_trusted_cadence_within(now, Self::SUSPECT_JUMP_WINDOW)
            && min_recent >= Self::RECOVERY_MIN_PLAUSIBLE_RPM
            && raw_cadence_rpm.saturating_sub(min_recent) > Self::SUSPECT_JUMP_RPM
        {
            let corroborated_by_speed = fresh_inferred_rpm.is_some_and(|inferred| {
                inferred >= 20.0
                    && ((raw_cadence_rpm as f64) - inferred).abs() / inferred
                        <= Self::SPEED_COMPAT_TOLERANCE
            });
            if !corroborated_by_speed {
                return Some("salto_subito_cadencia");
            }
        }

        None
    }

    fn is_recovery_candidate(
        &self,
        raw_cadence_rpm: u8,
        speed_freshness: SpeedFreshness,
        fresh_inferred_rpm: Option<f64>,
        now: Instant,
    ) -> bool {
        if !(Self::RECOVERY_MIN_PLAUSIBLE_RPM..=Self::SUSPECT_MAX_CADENCE_RPM)
            .contains(&raw_cadence_rpm)
        {
            return false;
        }

        // Com velocidade física fresca (<= 1,5 s) e calibrada: exige compatibilidade com o volante.
        if let Some(inferred) = fresh_inferred_rpm
            && inferred >= 20.0
        {
            let rel_err = ((raw_cadence_rpm as f64) - inferred).abs() / inferred;
            return rel_err <= Self::SPEED_COMPAT_TOLERANCE;
        }

        // Entre 1,5 s e 2,0 s (Holding) ou sem velocidade física confiável:
        // exige faixa plausível independente (<= 130 rpm) para nunca aceitar 148/153/200 rpm.
        let _ = speed_freshness;
        if raw_cadence_rpm > Self::RECOVERY_MAX_PLAUSIBLE_NO_SPEED_RPM {
            return false;
        }

        // Se a referência confiável pré-falha ainda for recente (< 15 s), rejeita salto > +40 rpm
        // acima dela durante recuperação sem velocidade física.
        if self.fault_elapsed(now) <= Duration::from_secs(15)
            && (raw_cadence_rpm as f64) > self.frozen_ref_rpm + (Self::SUSPECT_JUMP_RPM as f64)
        {
            return false;
        }

        true
    }

    fn prune_recovery_window(&mut self, now: Instant) {
        let keep_window = Self::RECOVERY_CONFIRM_DURATION + Duration::from_millis(500);
        while let Some(front) = self.recovery_samples.front() {
            if now.saturating_duration_since(front.at) > keep_window {
                self.recovery_samples.pop_front();
            } else {
                break;
            }
        }
    }

    fn is_recovery_window_coherent(
        &self,
        speed_freshness: SpeedFreshness,
        fresh_inferred_rpm: Option<f64>,
    ) -> bool {
        if self.recovery_samples.len() < 2 {
            return true;
        }
        // Quando há velocidade física fresca e calibrada, cada leitura já foi validada contra
        // a velocidade física em `is_recovery_candidate`, permitindo aceleração legítima corroborada.
        if matches!(speed_freshness, SpeedFreshness::Fresh(_)) && fresh_inferred_rpm.is_some() {
            return true;
        }
        // Sem velocidade física confiável: exige estabilidade de no máximo 10 rpm na janela de 3 s.
        let (min_rpm, max_rpm) = self
            .recovery_samples
            .iter()
            .fold((u8::MAX, 0u8), |(lo, hi), s| (lo.min(s.rpm), hi.max(s.rpm)));
        max_rpm.saturating_sub(min_rpm) <= Self::RECOVERY_NO_SPEED_MAX_SPAN_RPM
    }

    fn recovery_window_confirmed(&self, now: Instant) -> bool {
        if self.recovery_samples.len() < 2 {
            return false;
        }
        let Some(first) = self.recovery_samples.front() else {
            return false;
        };
        let Some(last) = self.recovery_samples.back() else {
            return false;
        };
        now.saturating_duration_since(last.at) <= Self::RECOVERY_MAX_SAMPLE_GAP
            && last.at.saturating_duration_since(first.at) >= Self::RECOVERY_CONFIRM_DURATION
    }

    fn apply_normal_ema(&mut self, raw_cadence_rpm: u8, now: Instant, dt: f64) {
        let target = (raw_cadence_rpm as f64)
            .clamp(Self::MIN_PHYSICS_CADENCE_RPM, Self::MAX_PHYSICS_CADENCE_RPM);
        let alpha = (1.0 - (-dt / 1.0).exp()).clamp(0.05, 0.6);
        let next = self.smoothed_cadence_rpm + (target - self.smoothed_cadence_rpm) * alpha;
        if let Some(blend_until) = self.recovery_blend_until {
            if now < blend_until {
                let max_step = Self::RECOVERY_BLEND_SLEW_RPM_PER_SEC * dt.max(0.05);
                let delta = (next - self.smoothed_cadence_rpm).clamp(-max_step, max_step);
                self.smoothed_cadence_rpm += delta;
                return;
            }
            self.recovery_blend_until = None;
        }
        self.smoothed_cadence_rpm = next;
    }

    fn apply_protected_cadence(
        &mut self,
        speed_freshness: SpeedFreshness,
        fresh_inferred_rpm: Option<f64>,
        now: Instant,
        dt: f64,
    ) {
        self.last_pedaling_at = now;
        match (speed_freshness, fresh_inferred_rpm) {
            (SpeedFreshness::Fresh(_), Some(inferred)) => {
                // Velocidade física fresca (<= 1,5 s) e calibrada: estima suavemente pelo volante.
                let target =
                    inferred.clamp(Self::MIN_PHYSICS_CADENCE_RPM, Self::MAX_PHYSICS_CADENCE_RPM);
                self.last_valid_inferred_rpm = Some(target);
                let alpha = (1.0 - (-dt / 1.0).exp()).clamp(0.05, 0.5);
                let desired = self.smoothed_cadence_rpm + (target - self.smoothed_cadence_rpm) * alpha;
                let max_step = Self::INFERRED_SLEW_RPM_PER_SEC * dt.max(0.05);
                let delta = (desired - self.smoothed_cadence_rpm).clamp(-max_step, max_step);
                self.smoothed_cadence_rpm += delta;
            }
            (SpeedFreshness::Holding, _) => {
                // Entre 1,5 s e 2,0 s: mantém a referência atual sem inferir nem recalibrar.
                // Se já estávamos em fallback sem velocidade > 5 s, não reseta o cronômetro.
                if self.last_valid_inferred_rpm.is_none()
                    && self.fault_elapsed(now) > Self::MAX_HOLD_WITHOUT_SPEED
                {
                    self.slew_toward_neutral(dt);
                }
            }
            _ => {
                // Velocidade > 2,0 s, ausente ou ainda não calibrada:
                // retém a mediana confiável (ou referência suavizada) por no máximo 5 s desde o
                // primeiro sinal de falha; depois transita gradualmente para 70 rpm.
                self.last_valid_inferred_rpm = None;
                if self.fault_elapsed(now) <= Self::MAX_HOLD_WITHOUT_SPEED {
                    let target = self.frozen_ref_rpm;
                    let max_step = Self::RECOVERY_BLEND_SLEW_RPM_PER_SEC * dt.max(0.05);
                    let delta = (target - self.smoothed_cadence_rpm).clamp(-max_step, max_step);
                    self.smoothed_cadence_rpm += delta;
                } else {
                    self.slew_toward_neutral(dt);
                }
            }
        }
    }

    fn slew_toward_neutral(&mut self, dt: f64) {
        let max_step = Self::FALLBACK_NEUTRAL_SLEW_RPM_PER_SEC * dt.max(0.05);
        let delta = (Self::NEUTRAL_CADENCE_RPM - self.smoothed_cadence_rpm)
            .clamp(-max_step, max_step);
        self.smoothed_cadence_rpm += delta;
    }

    fn record_trusted_cadence(&mut self, rpm: u8, now: Instant) {
        if rpm < Self::RECOVERY_MIN_PLAUSIBLE_RPM {
            return;
        }
        self.trusted_history.push_back(TimedCadence { at: now, rpm });
        while let Some(front) = self.trusted_history.front() {
            if now.saturating_duration_since(front.at) > Self::HISTORY_WINDOW {
                self.trusted_history.pop_front();
            } else {
                break;
            }
        }
    }

    fn trusted_median(&self, now: Instant) -> Option<f64> {
        let mut vals: Vec<u8> = Vec::with_capacity(self.trusted_history.len());
        let mut earliest: Option<Instant> = None;
        let mut latest: Option<Instant> = None;
        for sample in &self.trusted_history {
            if now.saturating_duration_since(sample.at) <= Self::HISTORY_WINDOW {
                vals.push(sample.rpm);
                earliest = Some(earliest.map_or(sample.at, |e| e.min(sample.at)));
                latest = Some(latest.map_or(sample.at, |l| l.max(sample.at)));
            }
        }
        let (first, last) = (earliest?, latest?);
        if vals.len() < 3 || last.saturating_duration_since(first) < Self::MIN_HISTORY_SPAN {
            return None;
        }
        vals.sort_unstable();
        let mid = vals.len() / 2;
        if vals.len() % 2 == 1 {
            Some(vals[mid] as f64)
        } else {
            Some((vals[mid - 1] as f64 + vals[mid] as f64) * 0.5)
        }
    }

    fn min_trusted_cadence_within(&self, now: Instant, window: Duration) -> Option<u8> {
        self.trusted_history
            .iter()
            .filter(|s| now.saturating_duration_since(s.at) <= window)
            .map(|s| s.rpm)
            .min()
    }

    fn maybe_update_calibration(
        &mut self,
        raw_cadence_rpm: u8,
        speed_freshness: SpeedFreshness,
        now: Instant,
        dt: f64,
    ) {
        let SpeedFreshness::Fresh(speed_kmh) = speed_freshness else {
            self.pending_shift_ratio = None;
            self.pending_shift_since = None;
            return;
        };

        if !self.under_effort
            || !(Self::CAL_MIN_CADENCE_RPM..=Self::CAL_MAX_CADENCE_RPM).contains(&raw_cadence_rpm)
        {
            return;
        }

        let stable_step = self.prev_normal_cadence.is_some_and(|prev| {
            now.saturating_duration_since(prev.at) <= Duration::from_secs(2)
                && raw_cadence_rpm.abs_diff(prev.rpm) <= Self::CAL_MAX_STEP_DELTA_RPM
        });
        if !stable_step {
            return;
        }

        let obs_ratio = speed_kmh / (raw_cadence_rpm as f64);
        if !(Self::CAL_MIN_RATIO..=Self::CAL_MAX_RATIO).contains(&obs_ratio) {
            return;
        }

        match self.kmh_per_rpm {
            None => {
                let start = *self.cal_init_start.get_or_insert(now);
                self.cal_init_sum += obs_ratio;
                self.cal_init_count += 1;
                if self.cal_init_count >= 3
                    && now.saturating_duration_since(start) >= Self::CAL_INIT_DURATION
                {
                    self.kmh_per_rpm = Some(self.cal_init_sum / (self.cal_init_count as f64));
                    self.cal_init_start = None;
                    self.cal_init_sum = 0.0;
                    self.cal_init_count = 0;
                }
            }
            Some(cur) => {
                let rel_diff = (obs_ratio - cur).abs() / cur;
                if rel_diff <= 0.25 {
                    let alpha = (1.0 - (-dt / 8.0).exp()).clamp(0.02, 0.2);
                    self.kmh_per_rpm = Some(cur + (obs_ratio - cur) * alpha);
                    self.pending_shift_ratio = None;
                    self.pending_shift_since = None;
                } else if raw_cadence_rpm <= Self::CAL_SHIFT_MAX_CADENCE_RPM {
                    // Possível troca de marcha física na bicicleta: confirma após 3 s estáveis.
                    let matches_pending = self
                        .pending_shift_ratio
                        .is_some_and(|p| (obs_ratio - p).abs() / p <= 0.15);
                    if matches_pending {
                        if let Some(since) = self.pending_shift_since
                            && now.saturating_duration_since(since)
                                >= Self::CAL_SHIFT_CONFIRM_DURATION
                        {
                            self.kmh_per_rpm = Some(obs_ratio);
                            self.pending_shift_ratio = None;
                            self.pending_shift_since = None;
                        }
                    } else {
                        self.pending_shift_ratio = Some(obs_ratio);
                        self.pending_shift_since = Some(now);
                    }
                }
            }
        }
    }
}

fn classify_speed(
    trainer_speed_kmh: f64,
    speed_updated_at: Option<Instant>,
    now: Instant,
) -> SpeedFreshness {
    let Some(updated_at) = speed_updated_at else {
        return SpeedFreshness::Unavailable;
    };
    if !trainer_speed_kmh.is_finite() || trainer_speed_kmh < CadencePhysicsFilter::MIN_VALID_SPEED_KMH {
        return SpeedFreshness::Unavailable;
    }
    let age = now.saturating_duration_since(updated_at);
    if age <= CadencePhysicsFilter::SPEED_FRESH_MAX_AGE {
        SpeedFreshness::Fresh(trainer_speed_kmh)
    } else if age <= CadencePhysicsFilter::SPEED_HOLD_MAX_AGE {
        SpeedFreshness::Holding
    } else {
        SpeedFreshness::Unavailable
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::ControlMode;
    use crate::physics::{
        DEFAULT_MAX_TRAINER_GRADE_PCT, DEFAULT_MIN_TRAINER_GRADE_PCT, PhysicsInput,
        compute_trainer_target, ratio_from_gear_index,
    };

    fn isolated_grade(zwift_grade_pct: f64, gear: u8, gear_factor: f64, ref_rpm: f64) -> f64 {
        compute_trainer_target(&PhysicsInput {
            zwift_grade_pct,
            wind_mps: 0.0,
            crr: 0.004,
            cwa: 0.51,
            rider_weight_kg: 86.0,
            bike_weight_kg: 5.7,
            zwift_gear_ratio: ratio_from_gear_index(gear),
            gear_factor,
            cadence_rpm: ref_rpm,
            smoothed_cadence_rpm: ref_rpm,
            control_mode: ControlMode::SimulationGrade,
            min_trainer_grade_pct: DEFAULT_MIN_TRAINER_GRADE_PCT,
            max_trainer_grade_pct: DEFAULT_MAX_TRAINER_GRADE_PCT,
        })
        .target_grade_pct
    }

    fn feed(
        f: &mut CadencePhysicsFilter,
        cad: u8,
        power: u16,
        spd: f64,
        spd_at: Option<Instant>,
        progressed: bool,
        now: Instant,
    ) -> CadenceFilterOutput {
        f.update(CadenceSampleInput {
            raw_cadence_rpm: cad,
            power_watts: power,
            trainer_speed_kmh: spd,
            speed_updated_at: spd_at,
            page19_progressed: progressed,
            now,
        })
    }

    fn warmup_normal_ride(
        f: &mut CadencePhysicsFilter,
        t0: Instant,
        with_speed: bool,
    ) -> Instant {
        let pre = [92u8, 92, 92, 93, 94, 94, 94, 94, 94, 95];
        let mut t = t0;
        for &c in &pre {
            t += Duration::from_secs(1);
            let spd = if with_speed { c as f64 * 0.58 } else { 0.0 };
            let spd_at = with_speed.then_some(t);
            let out = feed(f, c, 195, spd, spd_at, true, t);
            assert_eq!(out.state, CadenceFilterState::Normal);
        }
        t
    }

    #[test]
    fn episode_2151_2154_abrupt_spike_blocks_ceiling_and_stabilizes_grade() {
        for with_speed in [true, false] {
            let t0 = Instant::now();
            let mut f = CadencePhysicsFilter::new(t0);
            let mut t = warmup_normal_ride(&mut f, t0, with_speed);
            let pre_cad = f.physics_cadence_rpm();
            assert!((pre_cad - 94.0).abs() < 1.5, "pre_cad={pre_cad}");

            // Legado sem proteção teria ido para ~125 rpm (-7.54% em G5, grade -0.97%).
            let legacy_grade = isolated_grade(-0.97, 5, 0.60, 125.0);
            assert!(legacy_grade < -7.0, "legacy={legacy_grade}");

            // Episódio real 2152–2154 s: 95 → 202 → 200 → 212 rpm
            for &(cad, power) in &[(202u8, 204u16), (200, 178), (212, 117)] {
                t += Duration::from_secs(1);
                let spd = if with_speed { 55.0 } else { 0.0 };
                let out = feed(&mut f, cad, power, spd, with_speed.then_some(t), true, t);
                assert_ne!(out.state, CadenceFilterState::Normal);
                assert!(
                    out.physics_cadence_rpm < 102.0 && out.physics_cadence_rpm > 88.0,
                    "with_speed={with_speed} cad={cad} -> phys={}",
                    out.physics_cadence_rpm
                );
                let protected_grade = isolated_grade(-0.97, 5, 0.60, out.physics_cadence_rpm);
                assert!(
                    (protected_grade - isolated_grade(-0.97, 5, 0.60, 94.0)).abs() < 0.6,
                    "grade shifted too much: protected={protected_grade}"
                );
            }
        }
    }

    #[test]
    fn episode_2402_2408_intermittent_recovery_does_not_release_early() {
        for with_speed in [true, false] {
            let t0 = Instant::now();
            let mut f = CadencePhysicsFilter::new(t0);
            let mut t = warmup_normal_ride(&mut f, t0, with_speed);

            // Entra em falha com 0 rpm sob carga (como antes de 2402 s)
            for _ in 0..3 {
                t += Duration::from_secs(1);
                let spd = if with_speed { 48.0 } else { 0.0 };
                let out = feed(&mut f, 0, 170, spd, with_speed.then_some(t), true, t);
                assert_eq!(out.state, CadenceFilterState::Fault);
            }

            // Episódio real 2403–2409 s: 115 → 0 → 131 → 140 → 144 → 149 → 0
            let seq = [
                (115u8, 201u16),
                (0, 176),
                (131, 101),
                (140, 110),
                (144, 97),
                (149, 98),
                (0, 83),
            ];
            for &(cad, power) in &seq {
                t += Duration::from_secs(1);
                let spd = if with_speed { 49.0 } else { 0.0 };
                let out = feed(&mut f, cad, power, spd, with_speed.then_some(t), true, t);
                assert_ne!(
                    out.state,
                    CadenceFilterState::Normal,
                    "with_speed={with_speed} erroneously released at cad={cad}"
                );
                assert!(
                    out.physics_cadence_rpm <= 100.0,
                    "with_speed={with_speed} phys jumped to {}",
                    out.physics_cadence_rpm
                );
            }
        }
    }

    #[test]
    fn episode_2521_2529_progressive_false_recovery_blocked_and_real_recovery_at_2529() {
        for with_speed in [false, true] {
            let t0 = Instant::now();
            let mut f = CadencePhysicsFilter::new(t0);
            let mut t = warmup_normal_ride(&mut f, t0, with_speed);

            // 10 s de zeros sob carga antes de 2521 s (como no log real)
            for _ in 0..10 {
                t += Duration::from_secs(1);
                let spd = if with_speed { 48.2 } else { 0.0 };
                let out = feed(&mut f, 0, 210, spd, with_speed.then_some(t), true, t);
                assert_eq!(out.state, CadenceFilterState::Fault);
            }

            // 2521–2525 s: rampa falsa 117 → 129 → 133 → 148 → 153 rpm
            for &(sec, cad, power) in &[
                (2521, 117u8, 218u16),
                (2522, 129, 107),
                (2523, 133, 121),
                (2524, 148, 104),
                (2525, 153, 99),
            ] {
                t += Duration::from_secs(1);
                let spd = if with_speed { 48.5 } else { 0.0 };
                let out = feed(&mut f, cad, power, spd, with_speed.then_some(t), true, t);
                assert_ne!(
                    out.state,
                    CadenceFilterState::Normal,
                    "with_speed={with_speed} released prematurely at t={sec} (cad={cad})"
                );
                // Isolando marcha 1 e terreno +1.22% (como 2525 s): legado mergulhou a -7.09%.
                let grade_protected = isolated_grade(1.22, 1, 0.60, out.physics_cadence_rpm);
                assert!(
                    grade_protected > -4.5,
                    "with_speed={with_speed} grade plunged at t={sec}: {grade_protected}"
                );
            }

            // 2526–2528 s: recuperação real começa (89 → 91 → 92), ainda < 3 s completos
            for &(sec, cad, power) in &[(2526, 89u8, 104u16), (2527, 91, 106), (2528, 92, 124)] {
                t += Duration::from_secs(1);
                let spd = if with_speed { cad as f64 * 0.58 } else { 0.0 };
                let out = feed(&mut f, cad, power, spd, with_speed.then_some(t), true, t);
                assert_eq!(
                    out.state,
                    CadenceFilterState::Recovery,
                    "with_speed={with_speed} expected Recovery at t={sec}"
                );
            }

            // 2529 s: 3 s completos (2526 → 2529) de leituras coerentes → libera Normal!
            t += Duration::from_secs(1);
            let spd = if with_speed { 93.0 * 0.58 } else { 0.0 };
            let out = feed(&mut f, 93, 168, spd, with_speed.then_some(t), true, t);
            assert_eq!(
                out.state,
                CadenceFilterState::Normal,
                "with_speed={with_speed} should confirm Normal at 2529 s"
            );
            assert_eq!(out.transition_reason, Some("recuperacao_confirmada"));
        }
    }

    #[test]
    fn legitimate_sprint_90_to_150_corroborated_by_speed_is_accepted() {
        let t0 = Instant::now();
        let mut f = CadencePhysicsFilter::new(t0);
        let mut t = warmup_normal_ride(&mut f, t0, true);
        assert!(f.calibrated_kmh_per_rpm().is_some());

        // Sprint explosivo: salto de +45 rpm em 2 s até 150 rpm, com velocidade física acompanhando
        for &(cad, power) in &[
            (115u8, 550u16),
            (138, 820),
            (145, 910),
            (150, 950),
            (135, 700),
            (110, 420),
        ] {
            t += Duration::from_secs(1);
            let out = feed(&mut f, cad, power, cad as f64 * 0.58, Some(t), true, t);
            assert_eq!(
                out.state,
                CadenceFilterState::Normal,
                "real sprint cad={cad} should stay Normal"
            );
        }
        assert!(f.physics_cadence_rpm() > 110.0);
    }

    #[test]
    fn heavy_climb_15_rpm_at_250w_stays_active_not_coasting() {
        let t0 = Instant::now();
        let mut f = CadencePhysicsFilter::new(t0);
        let mut t = warmup_normal_ride(&mut f, t0, true);

        for _ in 0..8 {
            t += Duration::from_secs(1);
            let out = feed(&mut f, 15, 250, 15.0 * 0.58, Some(t), true, t);
            assert_eq!(out.state, CadenceFilterState::Normal);
        }
        // Deve convergir para o piso da física (45 rpm), nunca relaxar para cima rumo a 70 rpm.
        assert!(
            f.physics_cadence_rpm() < 50.0,
            "got {}",
            f.physics_cadence_rpm()
        );
    }

    #[test]
    fn real_coasting_stop_with_spinning_flywheel_55_kmh_relaxes_normally() {
        let t0 = Instant::now();
        let mut f = CadencePhysicsFilter::new(t0);
        let mut t = warmup_normal_ride(&mut f, t0, true);
        let before_stop = f.physics_cadence_rpm();
        assert!(before_stop > 90.0);

        // 1 s de transição (cad=0, P=90 W, volante 53 km/h)
        t += Duration::from_secs(1);
        let _ = feed(&mut f, 0, 90, 53.0, Some(t), true, t);

        // Parada real: P=0 W com volante ainda girando a 55..35 km/h por inércia
        for i in 0..10 {
            t += Duration::from_secs(1);
            let spd = 55.0 - (i as f64) * 2.0;
            let out = feed(&mut f, 0, 0, spd, Some(t), true, t);
            assert_eq!(out.state, CadenceFilterState::Normal);
        }
        // Deve ter relaxado em direção a 70 rpm (não ter inferido ~95 rpm do volante em inércia)
        assert!(
            f.physics_cadence_rpm() < 76.0,
            "coasting failed to relax: {}",
            f.physics_cadence_rpm()
        );
    }

    #[test]
    fn effort_hysteresis_15w_to_30w_avoids_chatter() {
        let t0 = Instant::now();
        let mut f = CadencePhysicsFilter::new(t0);
        let mut t = warmup_normal_ride(&mut f, t0, false);

        // Sai do esforço com 0 W (coasting)
        t += Duration::from_secs(1);
        let out = feed(&mut f, 0, 0, 0.0, None, true, t);
        assert_eq!(out.state, CadenceFilterState::Normal);

        // Oscila entre 16 W e 29 W (< 30 W): não entra em falha
        for &p in &[18u16, 25, 29, 20, 28] {
            t += Duration::from_secs(1);
            let out = feed(&mut f, 0, p, 0.0, None, true, t);
            assert_eq!(out.state, CadenceFilterState::Normal);
        }

        // Cruza >= 30 W com cad=0: entra em Fault
        t += Duration::from_secs(1);
        let out = feed(&mut f, 0, 30, 0.0, None, true, t);
        assert_eq!(out.state, CadenceFilterState::Fault);

        // Oscila entre 16 W e 29 W (> 15 W): mantém Fault sem ping-pong
        for &p in &[28u16, 20, 16, 24] {
            t += Duration::from_secs(1);
            let out = feed(&mut f, 0, p, 0.0, None, true, t);
            assert_eq!(out.state, CadenceFilterState::Fault);
        }

        // Cai para <= 15 W: sai do esforço → coasting normal
        t += Duration::from_secs(1);
        let out = feed(&mut f, 0, 15, 0.0, None, true, t);
        assert_eq!(out.state, CadenceFilterState::Normal);
    }

    #[test]
    fn physical_gear_shift_recalibrates_without_false_positive() {
        let t0 = Instant::now();
        let mut f = CadencePhysicsFilter::new(t0);
        let mut t = warmup_normal_ride(&mut f, t0, true);
        let initial_ratio = f.calibrated_kmh_per_rpm().expect("calibrated");
        assert!((initial_ratio - 0.58).abs() < 0.02);

        // Troca física drástica 50x11 (0.58) → 34x25 (0.17) mantendo 90 rpm
        for _ in 0..5 {
            t += Duration::from_secs(1);
            let out = feed(&mut f, 90, 210, 90.0 * 0.17, Some(t), true, t);
            assert_eq!(out.state, CadenceFilterState::Normal);
        }
        let shifted_ratio = f.calibrated_kmh_per_rpm().expect("recalibrated");
        assert!(
            (shifted_ratio - 0.17).abs() < 0.02,
            "expected ~0.17 got {shifted_ratio}"
        );
    }

    #[test]
    fn speed_age_fresh_hold_and_expired_boundaries() {
        let t0 = Instant::now();
        let mut f = CadencePhysicsFilter::new(t0);
        let mut t = warmup_normal_ride(&mut f, t0, true);
        let ratio_before = f.calibrated_kmh_per_rpm().unwrap();

        // Entra em Fault com velocidade fresca (<= 1,5 s) → infere ~105 rpm (61 km/h / 0.58)
        let spd_ts = t;
        t += Duration::from_millis(1000);
        let out_fresh = feed(&mut f, 0, 260, 61.0, Some(spd_ts), true, t);
        assert_eq!(out_fresh.state, CadenceFilterState::Fault);
        assert!(out_fresh.physics_cadence_rpm > 96.0);

        // Idade 1,75 s (entre 1,5 e 2,0 s): apenas retém a referência atual, sem inferir novo valor
        let held_before = out_fresh.physics_cadence_rpm;
        t = spd_ts + Duration::from_millis(1750);
        let out_hold = feed(&mut f, 0, 260, 35.0, Some(spd_ts), true, t);
        assert!(
            (out_hold.physics_cadence_rpm - held_before).abs() < 1e-6,
            "should hold during 1.5..2.0 s window: before={held_before} after={}",
            out_hold.physics_cadence_rpm
        );
        assert_eq!(f.calibrated_kmh_per_rpm(), Some(ratio_before));

        // Idade > 2,0 s: velocidade descartada → volta ao fallback sem velocidade (mediana + cap 5 s)
        t = spd_ts + Duration::from_millis(2500);
        let out_expired = feed(&mut f, 0, 260, 35.0, Some(spd_ts), true, t);
        assert_eq!(out_expired.state, CadenceFilterState::Fault);
        // Aprox. na mediana pré-falha (~94 rpm), não em 35/0.58 (~60 rpm)
        assert!(out_expired.physics_cadence_rpm > 88.0);
    }

    #[test]
    fn prolonged_fault_5s_cap_does_not_reset_across_state_transitions_and_transitions_gradually() {
        let t0 = Instant::now();
        let mut f = CadencePhysicsFilter::new(t0);
        let mut t = warmup_normal_ride(&mut f, t0, false);

        // Primeiro sinal de falha em t+1: pico 200 rpm (Suspect)
        t += Duration::from_secs(1);
        let out1 = feed(&mut f, 200, 220, 0.0, None, true, t);
        assert_eq!(out1.state, CadenceFilterState::Suspect);
        assert!((out1.physics_cadence_rpm - 94.0).abs() < 1.5);

        // t+2: 0 rpm (Fault)
        t += Duration::from_secs(1);
        let out2 = feed(&mut f, 0, 250, 0.0, None, true, t);
        assert_eq!(out2.state, CadenceFilterState::Fault);

        // t+3: 115 rpm (tenta Recovery)
        t += Duration::from_secs(1);
        let out3 = feed(&mut f, 115, 220, 0.0, None, true, t);
        assert_eq!(out3.state, CadenceFilterState::Recovery);

        // t+4 (elapsed = 3 s): 0 rpm (aborta Recovery → Fault; NÃO pode reiniciar o timer de 5 s!)
        t += Duration::from_secs(1);
        let out4 = feed(&mut f, 0, 250, 0.0, None, true, t);
        assert_eq!(out4.state, CadenceFilterState::Fault);
        assert!((out4.physics_cadence_rpm - 94.0).abs() < 1.5);

        // t+6 (elapsed = 5 s exatos): ainda no limite da retenção de 5 s
        t += Duration::from_secs(2);
        let out6 = feed(&mut f, 0, 250, 0.0, None, true, t);
        assert!((out6.physics_cadence_rpm - 94.0).abs() < 1.5);

        // t+7 (elapsed = 6 s > 5 s desde t+1!): inicia transição gradual limitada (<= 4 rpm/s) para 70
        t += Duration::from_secs(1);
        let out7 = feed(&mut f, 0, 250, 0.0, None, true, t);
        assert!(
            out7.physics_cadence_rpm < 93.0 && out7.physics_cadence_rpm >= 88.0,
            "expected gradual start at elapsed=6s, got {}",
            out7.physics_cadence_rpm
        );

        // Continua em falha prolongada por mais 10 s → converge suavemente para 70 rpm
        let mut prev = out7.physics_cadence_rpm;
        for _ in 0..10 {
            t += Duration::from_secs(1);
            let out = feed(&mut f, 0, 250, 0.0, None, true, t);
            assert!(
                (prev - out.physics_cadence_rpm)
                    <= CadencePhysicsFilter::FALLBACK_NEUTRAL_SLEW_RPM_PER_SEC + 0.05
            );
            prev = out.physics_cadence_rpm;
        }
        assert!((prev - 70.0).abs() < 0.5, "expected ~70 got {prev}");
    }

    #[test]
    fn insufficient_history_holds_smoothed_reference_for_5s_then_relaxes() {
        let t0 = Instant::now();
        let mut f = CadencePhysicsFilter::new(t0);
        // Apenas 2 s de histórico (< 3 s mínimos para mediana)
        let mut t = t0 + Duration::from_secs(1);
        let _ = feed(&mut f, 100, 200, 0.0, None, true, t);
        t += Duration::from_secs(1);
        let _ = feed(&mut f, 100, 200, 0.0, None, true, t);
        let ref_before = f.physics_cadence_rpm();
        assert!(ref_before > 85.0, "ref_before={ref_before}");

        // Entra em falha sem velocidade: mantém `ref_before` durante 5 s
        for _ in 0..5 {
            t += Duration::from_secs(1);
            let out = feed(&mut f, 0, 200, 0.0, None, true, t);
            assert_eq!(out.state, CadenceFilterState::Fault);
            assert!((out.physics_cadence_rpm - ref_before).abs() < 0.2);
        }
        // Após 5 s, reduz gradualmente para 70 rpm
        for _ in 0..8 {
            t += Duration::from_secs(1);
            let _ = feed(&mut f, 0, 200, 0.0, None, true, t);
        }
        assert!((f.physics_cadence_rpm() - 70.0).abs() < 0.5);
    }

    #[test]
    fn repeated_packets_and_gaps_do_not_confirm_recovery() {
        let t0 = Instant::now();
        let mut f = CadencePhysicsFilter::new(t0);
        let mut t = warmup_normal_ride(&mut f, t0, false);

        // Entra em falha
        t += Duration::from_secs(1);
        let _ = feed(&mut f, 0, 240, 0.0, None, true, t);

        // 1 leitura nova de 90 rpm, seguida de 5 s de pacotes REPETIDOS (page19_progressed=false)
        t += Duration::from_secs(1);
        let out = feed(&mut f, 90, 220, 0.0, None, true, t);
        assert_eq!(out.state, CadenceFilterState::Recovery);

        for _ in 0..5 {
            t += Duration::from_secs(1);
            let out = feed(&mut f, 90, 220, 0.0, None, false, t);
            assert_ne!(
                out.state,
                CadenceFilterState::Normal,
                "repeated packet must never confirm recovery"
            );
        }

        // Lacuna de 3,5 s entre duas leituras novas de 90 rpm não confirma recuperação
        t += Duration::from_secs(1);
        let out = feed(&mut f, 90, 220, 0.0, None, true, t);
        assert_eq!(out.state, CadenceFilterState::Recovery);
        t += Duration::from_millis(3500);
        let out = feed(&mut f, 90, 220, 0.0, None, true, t);
        assert_eq!(
            out.state,
            CadenceFilterState::Recovery,
            "gap > 1.5 s must restart recovery window"
        );
    }

    #[test]
    fn constant_implausible_cadence_never_recovers_and_4hz_uses_monotonic_time() {
        let t0 = Instant::now();
        let mut f = CadencePhysicsFilter::new(t0);
        let mut t = warmup_normal_ride(&mut f, t0, false);

        // 200 rpm constantes por 8 s nunca liberam Normal
        for _ in 0..8 {
            t += Duration::from_secs(1);
            let out = feed(&mut f, 200, 150, 0.0, None, true, t);
            assert_ne!(out.state, CadenceFilterState::Normal);
        }

        // 145 rpm constantes sem velocidade confiável também não liberam Normal
        for _ in 0..6 {
            t += Duration::from_secs(1);
            let out = feed(&mut f, 145, 150, 0.0, None, true, t);
            assert_ne!(out.state, CadenceFilterState::Normal);
        }

        // Em 4 Hz (250 ms/pacote), precisa de 3,0 s completos (13 pacotes), não apenas 3 pacotes!
        for step in 0..12 {
            t += Duration::from_millis(250);
            let out = feed(&mut f, 92, 200, 0.0, None, true, t);
            assert_eq!(
                out.state,
                CadenceFilterState::Recovery,
                "step {step} (< 3s) should still be Recovery"
            );
        }
        t += Duration::from_millis(250);
        let out = feed(&mut f, 92, 200, 0.0, None, true, t);
        assert_eq!(out.state, CadenceFilterState::Normal);

        // Reset limpa calibração e estado
        f.reset(t);
        assert_eq!(f.state(), CadenceFilterState::Normal);
        assert_eq!(f.calibrated_kmh_per_rpm(), None);
        assert!((f.physics_cadence_rpm() - 70.0).abs() < 1e-6);
    }
}
