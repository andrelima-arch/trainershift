//! Motor de física da Marcha Virtual.
//!
//! Traduz (Inclinação da pista + GearRatio × Fator do usuário + Peso + Vento/Cwa + Crr)
//! em inclinação/resistência equivalente para o rolo Smart Trainer via ANT+ FE-C.
//!
//! Modelo físico exato de equivalência de potência:
//! - Em uma marcha física fixa de referência `R_phys = NEUTRAL_PHYSICAL_RATIO / gear_factor`
//!   e marcha virtual `R_virt = zwift_gear_ratio`, a razão de velocidade é `k = R_virt / R_phys`.
//! - A velocidade física do volante é `v_p` e a velocidade virtual da bicicleta é `v_v = k * v_p`.
//! - Igualando a potência real na pista virtual com a potência aplicada pelo rolo FE-C
//!   (usando `F_aero = 0.5 * Cw * v_air * |v_air|`, onde `Cw` já está em `kg/m` conforme specs
//!   FTMS e ANT+ FE-C Page 0x32):
//!
//!     `g_trainer = k * g_track + (k - 1) * Crr + (k * F_aero(v_v) - F_aero(v_p)) / (m * G)`
//!
//! Propriedades garantidas:
//! 1. Marcha neutra (`k == 1.0`, marcha 11 com fator `1.00`): `g_trainer == g_track` exato.
//! 2. Continuidade perfeita em `0%` (transição suave entre subida, plano e descida).
//! 3. Monotonicidade garantida em todas as 24 marchas (incluindo descidas íngremes).
//! 4. Sem salto brusco em baixa cadência e compressão suave (C¹) próxima aos limites do rolo (`-10%`..`+16%`).

use crate::config::ControlMode;

/// Curva padrão de 24 marchas virtuais do Zwift.
pub const ZWIFT_24_GEAR_RATIOS: [f64; 24] = [
    0.75, 0.87, 0.99, 1.11, 1.23, 1.38, 1.53, 1.68, 1.86, 2.04, 2.22, 2.40,
    2.61, 2.82, 3.03, 3.24, 3.49, 3.74, 3.99, 4.24, 4.54, 4.84, 5.14, 5.49,
];

/// Relação física neutra de referência (marcha 11 do Zwift, ~36x16 ou 50x22).
pub const NEUTRAL_PHYSICAL_RATIO: f64 = 2.22;

const GRAVITY: f64 = 9.80665;
const WHEEL_CIRCUMFERENCE_M: f64 = 2.105; // 700x25c padrão

// Limites padrão de inclinação para o rolo FE-C (configuráveis via `trainershift.json`)
pub const DEFAULT_MIN_TRAINER_GRADE_PCT: f64 = -10.0;
pub const DEFAULT_MAX_TRAINER_GRADE_PCT: f64 = 16.0;
const SOFT_LIMIT_KNEE_PCT: f64 = 2.0;

#[derive(Debug, Clone)]
pub struct PhysicsInput {
    /// Inclinação recebida do app de treino (%), já com Trainer Difficulty aplicada
    pub zwift_grade_pct: f64,
    /// Vento recebido do app de treino (m/s)
    pub wind_mps: f64,
    /// Coeficiente de rolamento recebido do app (padrão ~0.004)
    pub crr: f64,
    /// Coeficiente aerodinâmico `Cw` em `kg/m` (padrão FTMS/FE-C ~0.51 kg/m)
    pub cwa: f64,
    /// Peso do ciclista em kg (configurado pelo usuário ou sincronizado do Zwift)
    pub rider_weight_kg: f64,
    /// Peso da bike em kg (configurado pelo usuário ou sincronizado do Zwift)
    pub bike_weight_kg: f64,
    /// Relação de marcha virtual atual (vinda do Zwift ou da troca manual/BLE)
    pub zwift_gear_ratio: f64,
    /// Multiplicador único definido pelo usuário (0.25 .. 4.00)
    pub gear_factor: f64,
    /// Cadência instantânea atual do ciclista (RPM) — usada para velocidade virtual
    pub cadence_rpm: f64,
    /// Cadência suavizada (EMA, RPM) — usada para estabilidade do termo aerodinâmico.
    /// Quando `<= 0.0`, utiliza `cadence_rpm` como fallback.
    pub smoothed_cadence_rpm: f64,
    /// Modo de controle enviado ao rolo ANT+ FE-C
    pub control_mode: ControlMode,
    /// Limite mínimo de inclinação enviado ao rolo (%)
    pub min_trainer_grade_pct: f64,
    /// Limite máximo de inclinação enviado ao rolo (%)
    pub max_trainer_grade_pct: f64,
}

#[derive(Debug, Clone, Copy)]
pub struct PhysicsOutput {
    /// Gear Ratio efetivo após aplicar o fator do usuário
    pub effective_gear_ratio: f64,
    /// Marcha virtual estimada (1..=24)
    pub virtual_gear: u8,
    /// Ajuste puro de inclinação gerado pela marcha virtual (`target_grade - zwift_grade`)
    pub gear_grade_offset_pct: f64,
    /// Inclinação efetiva final enviada ao rolo FE-C (Page 0x33) em %
    pub target_grade_pct: f64,
    /// Resistência básica equivalente (Page 0x30) em % (0..100)
    pub target_basic_resistance_pct: f64,
    /// Velocidade virtual estimada (km/h) para reportar no `HubRidingData` / FTMS
    pub virtual_speed_kmh: f64,
}

/// Menor e maior marcha virtual. Única fonte do limite: use [`clamp_gear`] / [`shifted_gear`].
pub const MIN_GEAR: u8 = 1;
pub const MAX_GEAR: u8 = ZWIFT_24_GEAR_RATIOS.len() as u8;

/// Prende uma marcha em `MIN_GEAR..=MAX_GEAR`.
pub fn clamp_gear(gear: u8) -> u8 {
    gear.clamp(MIN_GEAR, MAX_GEAR)
}

/// Marcha depois de trocar `delta` a partir de `current`, sem sair dos limites.
pub fn shifted_gear(current: u8, delta: i8) -> u8 {
    let next = i16::from(current) + i16::from(delta);
    next.clamp(i16::from(MIN_GEAR), i16::from(MAX_GEAR)) as u8
}

/// Encontra o índice de marcha virtual (1..=24) mais próximo de um `gear_ratio`.
pub fn gear_index_from_ratio(ratio: f64) -> u8 {
    let mut best_idx = 0usize;
    let mut best_diff = f64::MAX;
    for (i, &r) in ZWIFT_24_GEAR_RATIOS.iter().enumerate() {
        let diff = (r - ratio).abs();
        if diff < best_diff {
            best_diff = diff;
            best_idx = i;
        }
    }
    (best_idx + 1) as u8
}

/// Retorna o `gear_ratio` padrão para uma marcha virtual (1..=24).
pub fn ratio_from_gear_index(gear: u8) -> f64 {
    let idx = (clamp_gear(gear) - MIN_GEAR) as usize;
    ZWIFT_24_GEAR_RATIOS[idx]
}

/// Compressão suave C¹ próxima aos limites do rolo (`[lo, hi]`).
/// Permanece 100% linear dentro de `[lo + knee, hi - knee]` e aproxima assintoticamente dos limites.
#[inline]
fn soft_clamp(value: f64, lo: f64, hi: f64, knee: f64) -> f64 {
    if value > hi - knee {
        (hi - knee) + knee * ((value - (hi - knee)) / knee).tanh()
    } else if value < lo + knee {
        (lo + knee) + knee * ((value - (lo + knee)) / knee).tanh()
    } else {
        value
    }
}

#[inline]
fn finite_or(val: f64, fallback: f64) -> f64 {
    if val.is_finite() { val } else { fallback }
}

/// Calcula a inclinação / resistência equivalente para o rolo Smart Trainer ANT+ FE-C.
pub fn compute_trainer_target(input: &PhysicsInput) -> PhysicsOutput {
    let rider_kg = finite_or(input.rider_weight_kg, 75.0);
    let bike_kg = finite_or(input.bike_weight_kg, 9.0);
    let total_mass = (rider_kg + bike_kg).clamp(40.0, 200.0);
    let mg = total_mass * GRAVITY;
    let crr = finite_or(input.crr, 0.004).clamp(0.001, 0.020);
    let cw = finite_or(input.cwa, 0.51).clamp(0.15, 1.20);
    let gear_factor = finite_or(input.gear_factor, 1.0).clamp(0.25, 4.00);
    let r_virt = finite_or(input.zwift_gear_ratio, NEUTRAL_PHYSICAL_RATIO).clamp(0.40, 7.00);
    let wind = finite_or(input.wind_mps, 0.0).clamp(-25.0, 25.0);
    let raw_cadence = finite_or(input.cadence_rpm, 0.0).max(0.0);
    let smooth_cadence = finite_or(input.smoothed_cadence_rpm, 0.0).max(0.0);

    // Relação física calibrada pelo gear_factor:
    // - gear_factor = 1.00 -> bike física em 2.22 (neutra)
    // - gear_factor = 0.75 -> bike física mais pesada (~2.96), aliviando todas as 24 marchas
    // - gear_factor = 2.00 -> bike física mais leve (~1.11), endurecendo proporcionalmente sem inflar v_virt
    let r_phys = NEUTRAL_PHYSICAL_RATIO / gear_factor;
    let effective_ratio = (r_virt * gear_factor).clamp(0.20, 16.00);
    let k = r_virt / r_phys; // igual a effective_ratio / NEUTRAL_PHYSICAL_RATIO

    // Cadência de referência estável (sem salto em 35 RPM):
    // usa a cadência suavizada quando fornecida, com piso suave em 45 RPM durante a pedalada
    // e pré-posicionamento em 70 RPM quando totalmente parado.
    let cad_for_aero = if smooth_cadence > 0.0 {
        smooth_cadence
    } else {
        raw_cadence
    };
    let ref_rpm = if cad_for_aero < 1.0 {
        70.0
    } else {
        cad_for_aero.clamp(45.0, 125.0)
    };

    let v_p = (ref_rpm / 60.0) * r_phys * WHEEL_CIRCUMFERENCE_M;
    let v_v = (ref_rpm / 60.0) * r_virt * WHEEL_CIRCUMFERENCE_M; // == k * v_p

    // Força aerodinâmica conforme FTMS / ANT+ FE-C Page 0x32: F = 0.5 * Cw[kg/m] * v_air * |v_air|
    let va_p = v_p + wind;
    let va_v = v_v + wind;
    let f_aero_p = 0.5 * cw * va_p * va_p.abs();
    let f_aero_v = 0.5 * cw * va_v * va_v.abs();

    let zwift_grade = finite_or(input.zwift_grade_pct, 0.0).clamp(-20.0, 25.0);
    let g_dec = zwift_grade / 100.0;

    // Equivalência exata de potência:
    // v_p * (mg*g_t + mg*Crr + F_aero(v_p)) = v_v * (mg*g + mg*Crr + F_aero(v_v))
    let mut raw_target_grade =
        (k * g_dec + (k - 1.0) * crr + (k * f_aero_v - f_aero_p) / mg) * 100.0;

    // Piso monotônico em descidas íngremes (zona de roda-livre / coasting):
    // Quando g + Crr < 0, a curva cúbica em k tem um mínimo em k_min; abaixo de k_min,
    // segurar o valor do mínimo garante C¹ contínuo e impede que descer para uma marcha mais
    // leve envie um grade menos negativo ao rolo.
    let aero_coeff_p = 0.5 * cw * v_p * v_p;
    if g_dec + crr < 0.0 && aero_coeff_p > 1e-6 {
        let k_min = ((-(g_dec + crr) * mg) / (3.0 * aero_coeff_p)).sqrt();
        if k < k_min && k_min.is_finite() && k_min > 0.0 {
            let v_min = k_min * v_p;
            let va_min = v_min + wind;
            let f_aero_min = 0.5 * cw * va_min * va_min.abs();
            let floor_grade = (k_min * g_dec
                + (k_min - 1.0) * crr
                + (k_min * f_aero_min - f_aero_p) / mg)
                * 100.0;
            if floor_grade < raw_target_grade {
                raw_target_grade = floor_grade;
            }
        }
    }

    let min_grade = finite_or(input.min_trainer_grade_pct, DEFAULT_MIN_TRAINER_GRADE_PCT)
        .clamp(-25.0, 0.0);
    let max_grade = finite_or(input.max_trainer_grade_pct, DEFAULT_MAX_TRAINER_GRADE_PCT)
        .clamp(2.0, 30.0);
    let knee = SOFT_LIMIT_KNEE_PCT.min((max_grade - min_grade) * 0.25);

    let target_grade_pct = soft_clamp(raw_target_grade, min_grade, max_grade, knee);
    let gear_grade_offset_pct = target_grade_pct - zwift_grade;

    // Mapeamento para Basic Resistance (0%..100%)
    let basic_pct = (((target_grade_pct - min_grade) / (max_grade - min_grade)) * 100.0)
        .clamp(0.0, 100.0);

    // Velocidade virtual realista baseada na relação virtual da marcha atual
    let virtual_speed_kmh = if raw_cadence > 1.0 {
        (raw_cadence / 60.0) * r_virt * WHEEL_CIRCUMFERENCE_M * 3.6
    } else {
        0.0
    };

    let _ = input.control_mode;

    PhysicsOutput {
        effective_gear_ratio: effective_ratio,
        virtual_gear: gear_index_from_ratio(r_virt),
        gear_grade_offset_pct,
        target_grade_pct,
        target_basic_resistance_pct: basic_pct,
        virtual_speed_kmh,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn base_input() -> PhysicsInput {
        PhysicsInput {
            zwift_grade_pct: 0.0,
            wind_mps: 0.0,
            crr: 0.004,
            cwa: 0.51,
            rider_weight_kg: 75.0,
            bike_weight_kg: 9.0,
            zwift_gear_ratio: NEUTRAL_PHYSICAL_RATIO,
            gear_factor: 1.0,
            cadence_rpm: 85.0,
            smoothed_cadence_rpm: 85.0,
            control_mode: ControlMode::SimulationGrade,
            min_trainer_grade_pct: DEFAULT_MIN_TRAINER_GRADE_PCT,
            max_trainer_grade_pct: DEFAULT_MAX_TRAINER_GRADE_PCT,
        }
    }

    #[test]
    fn neutral_gear_matches_zwift_grade_exactly() {
        let flat = compute_trainer_target(&base_input());
        assert!(flat.target_grade_pct.abs() < 0.01);
        assert!(flat.gear_grade_offset_pct.abs() < 0.01);
        assert_eq!(flat.virtual_gear, 11);

        let mut climb = base_input();
        climb.zwift_grade_pct = 6.0;
        let out_climb = compute_trainer_target(&climb);
        assert!((out_climb.target_grade_pct - 6.0).abs() < 0.01);

        let mut descent = base_input();
        descent.zwift_grade_pct = -4.0;
        let out_desc = compute_trainer_target(&descent);
        assert!((out_desc.target_grade_pct - (-4.0)).abs() < 0.01);
    }

    #[test]
    fn heavier_virtual_gear_increases_resistance_on_flat_and_descent() {
        let mut flat = base_input();
        flat.zwift_gear_ratio = 3.74; // marcha 18
        let o_flat = compute_trainer_target(&flat);
        assert!(o_flat.target_grade_pct > 2.0, "got {}", o_flat.target_grade_pct);

        // Em descida de -4%, subir pra marcha 24 deve AUMENTAR resistência (permitir pedalar forte descendo)
        let mut desc_mid = base_input();
        desc_mid.zwift_grade_pct = -4.0;
        desc_mid.zwift_gear_ratio = 2.22;

        let mut desc_heavy = base_input();
        desc_heavy.zwift_grade_pct = -4.0;
        desc_heavy.zwift_gear_ratio = 5.49;

        let o_mid = compute_trainer_target(&desc_mid);
        let o_heavy = compute_trainer_target(&desc_heavy);
        assert!(
            o_heavy.target_grade_pct > o_mid.target_grade_pct + 4.0,
            "heavy gear on descent must feel harder: mid={} heavy={}",
            o_mid.target_grade_pct,
            o_heavy.target_grade_pct
        );
    }

    #[test]
    fn easier_virtual_gear_relieves_climb_grade() {
        let mut inp = base_input();
        inp.zwift_grade_pct = 6.0;
        inp.zwift_gear_ratio = 1.11; // marcha 4
        let out = compute_trainer_target(&inp);
        assert!(
            out.target_grade_pct < 2.5,
            "climb should feel lighter, got {}",
            out.target_grade_pct
        );
    }

    #[test]
    fn gear_factor_scales_smoothly_up_to_high_values() {
        let factors = [0.50, 0.75, 1.00, 1.50, 2.00, 2.50, 3.00];
        let mut prev = f64::NEG_INFINITY;
        for f in factors {
            let mut inp = base_input();
            inp.zwift_grade_pct = 1.0;
            inp.gear_factor = f;
            let out = compute_trainer_target(&inp);
            assert!(
                out.target_grade_pct > prev,
                "expected monotonic increase at factor {}: {} <= {}",
                f,
                out.target_grade_pct,
                prev
            );
            prev = out.target_grade_pct;
        }
        // Mesmo em fator 3.00 no plano/1%, ainda não saturou no teto de +16%
        assert!(prev < 15.5, "saturated too early: {}", prev);
    }

    #[test]
    fn strictly_monotonic_across_all_24_gears_in_climbs_flats_and_descents() {
        for &factor in &[0.50, 0.75, 1.00, 1.50, 2.00, 3.00] {
            for &grade in &[-10.0, -6.0, -3.0, -1.0, 0.0, 1.0, 4.0, 8.0, 14.0] {
                for &rpm in &[50.0, 80.0, 105.0] {
                    let mut prev = f64::NEG_INFINITY;
                    for &ratio in &ZWIFT_24_GEAR_RATIOS {
                        let mut inp = base_input();
                        inp.zwift_grade_pct = grade;
                        inp.gear_factor = factor;
                        inp.zwift_gear_ratio = ratio;
                        inp.cadence_rpm = rpm;
                        inp.smoothed_cadence_rpm = rpm;
                        let out = compute_trainer_target(&inp);
                        assert!(
                            out.target_grade_pct >= prev - 1e-6,
                            "non-monotonic at factor={} grade={} rpm={} ratio={}: {} < {}",
                            factor,
                            grade,
                            rpm,
                            ratio,
                            out.target_grade_pct,
                            prev
                        );
                        prev = out.target_grade_pct;
                    }
                }
            }
        }
    }

    #[test]
    fn continuous_transition_across_zero_grade_and_low_cadence() {
        // Sem salto ao cruzar 0% em marcha pesada ou leve
        for &ratio in &[1.11, 2.22, 3.99] {
            let mut up = base_input();
            up.zwift_grade_pct = 0.2;
            up.zwift_gear_ratio = ratio;

            let mut zero = base_input();
            zero.zwift_grade_pct = 0.0;
            zero.zwift_gear_ratio = ratio;

            let mut down = base_input();
            down.zwift_grade_pct = -0.2;
            down.zwift_gear_ratio = ratio;

            let g_up = compute_trainer_target(&up).target_grade_pct;
            let g_zero = compute_trainer_target(&zero).target_grade_pct;
            let g_down = compute_trainer_target(&down).target_grade_pct;

            let d_up = g_up - g_zero;
            let d_down = g_zero - g_down;
            assert!(
                (d_up - d_down).abs() < 0.05,
                "kink at 0% for ratio {}: d_up={} d_down={}",
                ratio,
                d_up,
                d_down
            );
        }

        // Sem salto brusco ao cruzar 35 RPM (antes saltava para 80 RPM)
        let mut r34 = base_input();
        r34.zwift_gear_ratio = 3.74;
        r34.cadence_rpm = 34.0;
        r34.smoothed_cadence_rpm = 34.0;

        let mut r36 = r34.clone();
        r36.cadence_rpm = 36.0;
        r36.smoothed_cadence_rpm = 36.0;

        let diff = (compute_trainer_target(&r34).target_grade_pct
            - compute_trainer_target(&r36).target_grade_pct)
            .abs();
        assert!(diff < 0.01, "unexpected jump near 35 RPM: diff={}", diff);
    }

    #[test]
    fn rider_weight_properly_adjusts_equivalent_grade() {
        let mut light = base_input();
        light.rider_weight_kg = 55.0;
        light.zwift_gear_ratio = 3.74;

        let mut heavy = light.clone();
        heavy.rider_weight_kg = 105.0;

        // No plano, ciclista mais pesado precisa de menor % de grade equivalente para o mesmo arrasto aero
        let g_light = compute_trainer_target(&light).target_grade_pct;
        let g_heavy = compute_trainer_target(&heavy).target_grade_pct;
        assert!(g_light > g_heavy + 1.5, "light={} heavy={}", g_light, g_heavy);
    }

    #[test]
    fn non_finite_inputs_never_produce_nan() {
        let inp = PhysicsInput {
            zwift_grade_pct: f64::NAN,
            wind_mps: f64::INFINITY,
            crr: f64::NAN,
            cwa: f64::NEG_INFINITY,
            rider_weight_kg: f64::NAN,
            bike_weight_kg: f64::INFINITY,
            zwift_gear_ratio: f64::NAN,
            gear_factor: f64::NAN,
            cadence_rpm: f64::NAN,
            smoothed_cadence_rpm: f64::INFINITY,
            control_mode: ControlMode::SimulationGrade,
            min_trainer_grade_pct: f64::NAN,
            max_trainer_grade_pct: f64::INFINITY,
        };
        let out = compute_trainer_target(&inp);
        assert!(out.target_grade_pct.is_finite());
        assert!(out.gear_grade_offset_pct.is_finite());
        assert!(out.target_basic_resistance_pct.is_finite());
        assert!(out.virtual_speed_kmh.is_finite());
        assert!(out.effective_gear_ratio.is_finite());
    }

    #[test]
    fn gear_limits_come_from_the_ratio_table() {
        assert_eq!(MAX_GEAR, 24);
        assert_eq!(clamp_gear(0), 1);
        assert_eq!(clamp_gear(25), 24);
        assert_eq!(clamp_gear(u8::MAX), 24);
        assert_eq!(shifted_gear(1, -1), 1);
        assert_eq!(shifted_gear(24, 1), 24);
        assert_eq!(shifted_gear(11, 1), 12);
        assert_eq!(shifted_gear(11, -3), 8);
        assert_eq!(shifted_gear(u8::MAX, i8::MIN), 24);
        assert_eq!(shifted_gear(0, i8::MAX), 24);
        assert_eq!(shifted_gear(0, 0), 1);
        for g in MIN_GEAR..=MAX_GEAR {
            assert_eq!(gear_index_from_ratio(ratio_from_gear_index(g)), g);
        }
    }

    #[test]
    fn custom_grade_limits_are_respected() {
        // Rolo com teto de +6%
        let mut low_cap = base_input();
        low_cap.zwift_grade_pct = 12.0;
        low_cap.max_trainer_grade_pct = 6.0;
        let out_low = compute_trainer_target(&low_cap);
        assert!(out_low.target_grade_pct <= 6.0 + 1e-6 && out_low.target_grade_pct > 5.0);

        // Rolo com teto de +24%
        let mut high_cap = base_input();
        high_cap.zwift_grade_pct = 18.0;
        high_cap.zwift_gear_ratio = 3.03;
        high_cap.max_trainer_grade_pct = 24.0;
        let out_high = compute_trainer_target(&high_cap);
        assert!(out_high.target_grade_pct > 16.0 && out_high.target_grade_pct <= 24.0);
    }
}
