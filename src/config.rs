use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

const CONFIG_FILENAME: &str = "trainershift.json";
/// Nome usado até a v0.3.0, quando o app se chamava ZwiftANT.
const LEGACY_CONFIG_FILENAME: &str = "zwift-ant.json";
const LOGS_DIRNAME: &str = "logs";

pub const DEFAULT_MIN_GRADE_PCT: f64 = -10.0;
pub const DEFAULT_MAX_GRADE_PCT: f64 = 16.0;
const MAX_ADVERTISED_NAME_BYTES: usize = 48;

/// Sanitiza o nome anunciado via mDNS / Direct Connect:
/// - remove caracteres de controle (incl. NUL) e pontos `.` (quebram rótulos DNS-SD)
/// - colapsa espaços extras e trunca respeitando limite em bytes UTF-8 (<= 48 bytes, bem abaixo do teto de 63 bytes do DNS)
/// - exige ao menos 1 caractere ASCII alfanumérico (senão volta ao padrão seguro)
pub fn sanitize_advertised_name(raw: &str) -> String {
    sanitize_mdns_label(raw, default_trainer_name)
}

pub fn sanitize_obc_name(raw: &str) -> String {
    sanitize_mdns_label(raw, default_mywhoosh_obc_name)
}

fn sanitize_mdns_label(raw: &str, fallback: fn() -> String) -> String {
    let cleaned: String = raw
        .chars()
        .filter(|c| !c.is_control() && *c != '.')
        .collect();
    let collapsed = cleaned.split_whitespace().collect::<Vec<_>>().join(" ");

    let mut out = String::new();
    for ch in collapsed.chars() {
        if out.len() + ch.len_utf8() > MAX_ADVERTISED_NAME_BYTES {
            break;
        }
        out.push(ch);
    }
    let out = out.trim().to_string();

    if !out.chars().any(|c| c.is_ascii_alphanumeric()) {
        fallback()
    } else {
        out
    }
}

fn normalize_zero(v: f64) -> f64 {
    if v == 0.0 { 0.0 } else { v }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum PlatformMode {
    /// Motor Zwift: DirCon FTMS + Marcha Virtual nativa (`FC82`)
    #[default]
    Zwift,
    /// Motor MyWhoosh: OpenBikeControl (`_openbikecontrol._tcp`) + DirCon FTMS opcional
    Mywhoosh,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum MyWhooshShiftMode {
    /// Encaminha Shift Up/Down para o MyShift nativo do MyWhoosh e mantém o offset local neutro.
    #[default]
    Myshift,
    /// Mantém as 24 marchas virtuais locais do TrainerShift e encaminha apenas direção/freio/menus ao MyWhoosh.
    LocalGears,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
#[derive(Default)]
pub enum ControlMode {
    /// Envia inclinação efetiva via ANT+ FE-C Page 0x33 (Track Resistance) — recomendado
    #[default]
    SimulationGrade,
    /// Envia resistência percentual direta via ANT+ FE-C Page 0x30 (Basic Resistance)
    BasicResistance,
}

/// Botão de gamepad XInput usado na troca de marcha global.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum PadButton {
    Lb,
    Rb,
    Lt,
    Rt,
    DpadUp,
    DpadDown,
    DpadLeft,
    DpadRight,
    A,
    B,
    X,
    Y,
}

/// Tecla `]` (VK_OEM_6) — sobe marcha.
pub const DEFAULT_SHIFT_UP_KEY: u16 = 0xDD;
/// Tecla `[` (VK_OEM_4) — desce marcha.
pub const DEFAULT_SHIFT_DOWN_KEY: u16 = 0xDB;

/// Troca de marcha por teclado e gamepad mesmo com o jogo em primeiro plano.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct GlobalShiftConfig {
    /// Lê as teclas de marcha em qualquer janela (sem precisar focar o TrainerShift)
    pub keyboard: bool,
    /// Código de tecla virtual do Windows para subir marcha
    pub up_key: u16,
    /// Código de tecla virtual do Windows para descer marcha
    pub down_key: u16,
    /// Só troca (e só consome a tecla) quando o Zwift ou o MyWhoosh está em primeiro plano
    pub game_only: bool,
    /// Lê um gamepad XInput (Xbox e compatíveis)
    pub gamepad: bool,
    pub pad_up: PadButton,
    pub pad_down: PadButton,
}

impl Default for GlobalShiftConfig {
    fn default() -> Self {
        Self {
            keyboard: true,
            up_key: DEFAULT_SHIFT_UP_KEY,
            down_key: DEFAULT_SHIFT_DOWN_KEY,
            game_only: true,
            gamepad: true,
            pad_up: PadButton::Rb,
            pad_down: PadButton::Lb,
        }
    }
}

impl GlobalShiftConfig {
    /// Teclas fora de 1..=254 ou iguais voltam ao padrão; botões iguais também.
    pub fn sanitize(&mut self) {
        let valid = |k: u16| (1..=254).contains(&k);
        if !valid(self.up_key) || !valid(self.down_key) || self.up_key == self.down_key {
            self.up_key = DEFAULT_SHIFT_UP_KEY;
            self.down_key = DEFAULT_SHIFT_DOWN_KEY;
        }
        if self.pad_up == self.pad_down {
            self.pad_up = PadButton::Rb;
            self.pad_down = PadButton::Lb;
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppConfig {
    /// Plataforma / motor ativo (Zwift ou MyWhoosh)
    #[serde(default)]
    pub platform_mode: PlatformMode,
    /// Comportamento de troca de marcha no modo MyWhoosh (`myshift` ou `local_gears`)
    #[serde(default)]
    pub mywhoosh_shift_mode: MyWhooshShiftMode,
    /// No modo MyWhoosh, expõe também o rolo ANT+ FE-C via DirCon FTMS puro (sem `FC82`)
    #[serde(default = "default_true")]
    pub mywhoosh_dircon_enabled: bool,
    /// Nome anunciado do controle OpenBikeControl no mDNS (`_openbikecontrol._tcp`)
    #[serde(default = "default_mywhoosh_obc_name")]
    pub mywhoosh_obc_name: String,
    /// Multiplicador único de Gear Ratio (ex: 0.75 = mais leve, 1.00 = padrão, 1.25 = mais pesado)
    #[serde(default = "default_gear_factor")]
    pub gear_factor: f64,
    /// Modo de envio de resistência ao rolo via ANT+ FE-C
    #[serde(default)]
    pub control_mode: ControlMode,
    /// Modo simulador para testar a ponte com o Zwift sem precisar subir na bike
    #[serde(default)]
    pub simulator_mode: bool,
    /// Nome do rolo anunciado ao Zwift via Direct Connect (padrão KICKR CORE para ativar Marcha Virtual)
    #[serde(default = "default_trainer_name")]
    pub advertised_name: String,
    /// Último ANT+ Device ID pareado (0 = auto-detectar qualquer Smart Trainer FE-C)
    #[serde(default)]
    pub preferred_ant_device_id: u16,
    /// Habilita recepção de Frequência Cardíaca (HRM) no canal 1 do mesmo dongle ANT+ USB
    #[serde(default = "default_true")]
    pub hrm_enabled: bool,
    /// Último ANT+ HRM Device ID pareado (0 = auto-detectar qualquer monitor cardíaco ANT+)
    #[serde(default)]
    pub preferred_hrm_device_id: u16,
    /// Peso padrão do ciclista em kg (usado no rolo FE-C Page 0x37 e na física)
    #[serde(default = "default_rider_weight_kg")]
    pub rider_weight_kg: f64,
    /// Peso padrão da bicicleta em kg (usado no rolo FE-C Page 0x37 e na física)
    #[serde(default = "default_bike_weight_kg")]
    pub bike_weight_kg: f64,
    /// Quando true, mantém o peso configurado manualmente mesmo que o Zwift envie outro valor
    #[serde(default)]
    pub use_custom_weight: bool,
    /// Limite mínimo de inclinação enviado ao rolo FE-C (%, padrão -10.0)
    #[serde(default = "default_min_grade_pct")]
    pub min_grade_pct: f64,
    /// Limite máximo de inclinação enviado ao rolo FE-C (%, padrão 16.0)
    #[serde(default = "default_max_grade_pct")]
    pub max_grade_pct: f64,
    /// Troca de marcha global por teclado/gamepad
    #[serde(default)]
    pub global_shift: GlobalShiftConfig,
    /// FTP em watts para as cores de zona de potência (0 = sem cores)
    #[serde(default)]
    pub ftp_w: u16,
    /// Frequência cardíaca máxima para as cores de zona de FC (0 = sem cores)
    #[serde(default)]
    pub max_hr_bpm: u8,
}

/// FTP aceito: 0 (desligado) ou 50–600 W.
pub fn sanitize_ftp(w: u16) -> u16 {
    if (50..=600).contains(&w) { w } else { 0 }
}

/// FC máxima aceita: 0 (desligado) ou 100–230 bpm.
pub fn sanitize_max_hr(bpm: u8) -> u8 {
    if (100..=230).contains(&bpm) { bpm } else { 0 }
}

fn default_gear_factor() -> f64 {
    1.0
}

fn default_trainer_name() -> String {
    "KICKR CORE 0001".to_string()
}

fn default_mywhoosh_obc_name() -> String {
    "TrainerShift Play".to_string()
}

fn default_rider_weight_kg() -> f64 {
    75.0
}

fn default_bike_weight_kg() -> f64 {
    9.0
}

fn default_true() -> bool {
    true
}

fn default_min_grade_pct() -> f64 {
    DEFAULT_MIN_GRADE_PCT
}

fn default_max_grade_pct() -> f64 {
    DEFAULT_MAX_GRADE_PCT
}

/// Resolve a pasta portátil de dados (`trainershift.json` e `logs/`):
/// - Para executável portátil distribuído: sempre a própria pasta do `.exe` (mesmo aberto por atalho).
/// - Em desenvolvimento dentro de `target/debug` ou `target/release`: usa a pasta atual (`.`).
fn resolve_data_dir_for_exe(exe_path: Option<&Path>) -> PathBuf {
    let Some(dir) = exe_path.and_then(Path::parent) else {
        return PathBuf::from(".");
    };
    let in_cargo_target = dir.components().any(|c| c.as_os_str() == "target")
        && dir
            .file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|n| matches!(n, "debug" | "release" | "deps"));
    if in_cargo_target {
        PathBuf::from(".")
    } else {
        dir.to_path_buf()
    }
}

/// Pasta portátil onde `trainershift.json` e `logs/` ficam guardados.
pub fn app_data_dir() -> PathBuf {
    let exe = std::env::current_exe().ok();
    resolve_data_dir_for_exe(exe.as_deref())
}

pub fn config_path() -> PathBuf {
    app_data_dir().join(CONFIG_FILENAME)
}

pub fn logs_dir() -> PathBuf {
    app_data_dir().join(LOGS_DIRNAME)
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            platform_mode: PlatformMode::default(),
            mywhoosh_shift_mode: MyWhooshShiftMode::default(),
            mywhoosh_dircon_enabled: true,
            mywhoosh_obc_name: default_mywhoosh_obc_name(),
            gear_factor: default_gear_factor(),
            control_mode: ControlMode::default(),
            simulator_mode: false,
            advertised_name: default_trainer_name(),
            preferred_ant_device_id: 0,
            hrm_enabled: true,
            preferred_hrm_device_id: 0,
            rider_weight_kg: default_rider_weight_kg(),
            bike_weight_kg: default_bike_weight_kg(),
            use_custom_weight: false,
            min_grade_pct: default_min_grade_pct(),
            max_grade_pct: default_max_grade_pct(),
            global_shift: GlobalShiftConfig::default(),
            ftp_w: 0,
            max_hr_bpm: 0,
        }
    }
}

impl AppConfig {
    pub fn load() -> Self {
        Self::load_from(&app_data_dir())
    }

    /// Sem `trainershift.json`, importa o `zwift-ant.json` da mesma pasta para o nome novo.
    /// O arquivo antigo fica intacto.
    fn load_from(dir: &Path) -> Self {
        let path = dir.join(CONFIG_FILENAME);
        let legacy = !path.exists();
        let source = if legacy {
            dir.join(LEGACY_CONFIG_FILENAME)
        } else {
            path.clone()
        };
        if let Ok(content) = fs::read_to_string(source)
            && let Ok(mut cfg) = serde_json::from_str::<AppConfig>(&content)
        {
            cfg.sanitize();
            if legacy {
                cfg.save_to(&path);
            }
            return cfg;
        }
        Self::default()
    }

    pub fn save(&self) {
        self.save_to(&config_path());
    }

    fn save_to(&self, path: &Path) {
        if let Ok(json) = serde_json::to_string_pretty(self) {
            let _ = fs::write(path, json);
        }
    }

    pub fn sanitize(&mut self) {
        self.gear_factor = if self.gear_factor.is_finite() {
            self.gear_factor.clamp(0.25, 4.00)
        } else {
            default_gear_factor()
        };
        self.rider_weight_kg = if self.rider_weight_kg.is_finite() {
            self.rider_weight_kg.clamp(30.0, 250.0)
        } else {
            default_rider_weight_kg()
        };
        self.bike_weight_kg = if self.bike_weight_kg.is_finite() {
            self.bike_weight_kg.clamp(2.0, 50.0)
        } else {
            default_bike_weight_kg()
        };
        self.min_grade_pct = if self.min_grade_pct.is_finite() {
            normalize_zero(self.min_grade_pct.clamp(-25.0, 0.0))
        } else {
            default_min_grade_pct()
        };
        self.max_grade_pct = if self.max_grade_pct.is_finite() {
            normalize_zero(self.max_grade_pct.clamp(2.0, 30.0))
        } else {
            default_max_grade_pct()
        };
        self.advertised_name = sanitize_advertised_name(&self.advertised_name);
        self.mywhoosh_obc_name = sanitize_obc_name(&self.mywhoosh_obc_name);
        self.global_shift.sanitize();
        self.ftp_w = sanitize_ftp(self.ftp_w);
        self.max_hr_bpm = sanitize_max_hr(self.max_hr_bpm);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitize_clamps_grade_limits_and_recovers_non_finite() {
        let mut cfg = AppConfig {
            min_grade_pct: -80.0,
            max_grade_pct: 99.0,
            ..AppConfig::default()
        };
        cfg.sanitize();
        assert_eq!(cfg.min_grade_pct, -25.0);
        assert_eq!(cfg.max_grade_pct, 30.0);

        cfg.min_grade_pct = 5.0;
        cfg.max_grade_pct = -3.0;
        cfg.sanitize();
        assert_eq!(cfg.min_grade_pct, 0.0);
        assert_eq!(cfg.max_grade_pct, 2.0);

        cfg.min_grade_pct = f64::NAN;
        cfg.max_grade_pct = f64::INFINITY;
        cfg.sanitize();
        assert_eq!(cfg.min_grade_pct, DEFAULT_MIN_GRADE_PCT);
        assert_eq!(cfg.max_grade_pct, DEFAULT_MAX_GRADE_PCT);

        // -0.0 é normalizado para +0.0 para não formatar "-0.0%"
        cfg.min_grade_pct = -0.0;
        cfg.sanitize();
        assert!(!cfg.min_grade_pct.is_sign_negative());
    }

    #[test]
    fn sanitize_advertised_name_handles_mdns_edge_cases() {
        assert_eq!(sanitize_advertised_name("   "), "KICKR CORE 0001");
        assert_eq!(sanitize_advertised_name("---..."), "KICKR CORE 0001");
        assert_eq!(sanitize_advertised_name("🚴‍♂️🚴‍♀️"), "KICKR CORE 0001");
        assert_eq!(
            sanitize_advertised_name("  KICKR\0 CORE.\n 1234  "),
            "KICKR CORE 1234"
        );

        // Respeita limite em bytes UTF-8 mesmo com caracteres multibyte (<= 48 bytes)
        let long_utf8 = format!("KICKR {}", "é".repeat(40));
        let sanitized = sanitize_advertised_name(&long_utf8);
        assert!(sanitized.len() <= MAX_ADVERTISED_NAME_BYTES);
        assert!(sanitized.starts_with("KICKR "));
    }

    #[test]
    fn portable_dir_uses_exe_folder_except_cargo_target() {
        let standalone = Path::new("C:/Apps/TrainerShift/trainershift.exe");
        assert_eq!(
            resolve_data_dir_for_exe(Some(standalone)),
            PathBuf::from("C:/Apps/TrainerShift")
        );

        let dev_release = Path::new("C:/proj/trainershift/target/release/trainershift.exe");
        assert_eq!(resolve_data_dir_for_exe(Some(dev_release)), PathBuf::from("."));

        let dev_debug = Path::new("C:/proj/trainershift/target/debug/trainershift.exe");
        assert_eq!(resolve_data_dir_for_exe(Some(dev_debug)), PathBuf::from("."));
    }

    fn temp_config_dir(tag: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("trainershift-config-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn imports_zwift_ant_config_once_and_keeps_the_original() {
        let dir = temp_config_dir("import");
        let old = r#"{"gear_factor":1.4,"control_mode":"simulation_grade","advertised_name":"KICKR CORE 0042","mywhoosh_obc_name":"ZwiftANT Play","ftp_w":251}"#;
        fs::write(dir.join(LEGACY_CONFIG_FILENAME), old).unwrap();

        let cfg = AppConfig::load_from(&dir);
        assert_eq!((cfg.gear_factor, cfg.ftp_w), (1.4, 251));
        assert_eq!(cfg.advertised_name, "KICKR CORE 0042");
        // O nome já pareado no MyWhoosh não muda sozinho.
        assert_eq!(cfg.mywhoosh_obc_name, "ZwiftANT Play");
        assert_eq!(
            fs::read_to_string(dir.join(LEGACY_CONFIG_FILENAME)).unwrap(),
            old
        );

        // Depois de importado, só o arquivo novo vale.
        let imported = fs::read_to_string(dir.join(CONFIG_FILENAME)).unwrap();
        fs::write(
            dir.join(CONFIG_FILENAME),
            imported.replace("\"ftp_w\": 251", "\"ftp_w\": 260"),
        )
        .unwrap();
        assert_eq!(AppConfig::load_from(&dir).ftp_w, 260);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn missing_or_broken_legacy_config_falls_back_to_defaults_without_writing() {
        let dir = temp_config_dir("broken");
        assert_eq!(AppConfig::load_from(&dir).ftp_w, 0);
        fs::write(dir.join(LEGACY_CONFIG_FILENAME), "{ broken").unwrap();
        assert_eq!(AppConfig::load_from(&dir).advertised_name, "KICKR CORE 0001");
        assert!(!dir.join(CONFIG_FILENAME).exists());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn legacy_config_json_defaults_to_zwift_and_valid_mywhoosh_fields() {
        let legacy = r#"{
            "gear_factor": 1.15,
            "control_mode": "simulation_grade",
            "advertised_name": "KICKR CORE 0001"
        }"#;
        let mut cfg: AppConfig = serde_json::from_str(legacy).expect("legacy json parses");
        cfg.sanitize();
        assert_eq!(cfg.platform_mode, PlatformMode::Zwift);
        assert_eq!(cfg.mywhoosh_shift_mode, MyWhooshShiftMode::Myshift);
        assert!(cfg.mywhoosh_dircon_enabled);
        assert_eq!(cfg.mywhoosh_obc_name, "TrainerShift Play");
        assert_eq!(cfg.gear_factor, 1.15);
    }

    #[test]
    fn global_shift_defaults_and_rejects_invalid_or_clashing_bindings() {
        let legacy: AppConfig = serde_json::from_str("{}").expect("empty json parses");
        assert_eq!(legacy.global_shift, GlobalShiftConfig::default());

        let partial: GlobalShiftConfig =
            serde_json::from_str(r#"{"gamepad": false, "pad_up": "dpad_up"}"#).unwrap();
        assert!(!partial.gamepad && partial.keyboard && partial.game_only);
        assert_eq!(partial.pad_up, PadButton::DpadUp);
        assert_eq!(partial.pad_down, PadButton::Lb);

        for (up, down) in [(0, 0xDB), (0xDD, 255), (0x41, 0x41), (300, 0x41)] {
            let mut g = GlobalShiftConfig {
                up_key: up,
                down_key: down,
                ..GlobalShiftConfig::default()
            };
            g.sanitize();
            assert_eq!(
                (g.up_key, g.down_key),
                (DEFAULT_SHIFT_UP_KEY, DEFAULT_SHIFT_DOWN_KEY)
            );
        }

        let mut g = GlobalShiftConfig {
            up_key: 0xAF,
            down_key: 0xAE,
            pad_up: PadButton::A,
            pad_down: PadButton::A,
            ..GlobalShiftConfig::default()
        };
        g.sanitize();
        assert_eq!((g.up_key, g.down_key), (0xAF, 0xAE));
        assert_eq!((g.pad_up, g.pad_down), (PadButton::Rb, PadButton::Lb));
    }

    #[test]
    fn zones_are_off_by_default_and_reject_implausible_values() {
        let legacy: AppConfig = serde_json::from_str("{}").unwrap();
        assert_eq!((legacy.ftp_w, legacy.max_hr_bpm), (0, 0));
        for (w, ok) in [(0, 0), (49, 0), (50, 50), (256, 256), (600, 600), (601, 0), (u16::MAX, 0)] {
            assert_eq!(sanitize_ftp(w), ok, "{w}");
        }
        for (b, ok) in [(0, 0), (99, 0), (100, 100), (190, 190), (230, 230), (231, 0)] {
            assert_eq!(sanitize_max_hr(b), ok, "{b}");
        }
        let mut cfg: AppConfig =
            serde_json::from_str(r#"{"ftp_w": 9000, "max_hr_bpm": 185}"#).unwrap();
        cfg.sanitize();
        assert_eq!((cfg.ftp_w, cfg.max_hr_bpm), (0, 185));
    }

    #[test]
    fn example_config_documents_the_global_shift_defaults() {
        let example: AppConfig = serde_json::from_str(include_str!("../trainershift.example.json"))
            .expect("example config parses");
        assert_eq!(example.global_shift, GlobalShiftConfig::default());
    }

    #[test]
    fn sanitize_obc_name_falls_back_cleanly() {
        assert_eq!(sanitize_obc_name("   ...  "), "TrainerShift Play");
        assert_eq!(sanitize_obc_name("My\0 Play.Bridge"), "My PlayBridge");
    }
}
