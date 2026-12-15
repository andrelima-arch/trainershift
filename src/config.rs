use serde::{Deserialize, Serialize};
use std::fs;
use std::path::Path;

const CONFIG_PATH: &str = "zwift-ant.json";

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ControlMode {
    /// Envia inclinação efetiva via ANT+ FE-C Page 0x33 (Track Resistance) - recomendado para ThinkRider X2Max
    SimulationGrade,
    /// Envia resistência percentual direta via ANT+ FE-C Page 0x30 (Basic Resistance)
    BasicResistance,
}

impl Default for ControlMode {
    fn default() -> Self {
        Self::SimulationGrade
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppConfig {
    /// Multiplicador único de Gear Ratio (ex: 0.75 = mais leve, 1.00 = padrão, 1.25 = mais pesado)
    #[serde(default = "default_gear_factor")]
    pub gear_factor: f64,
    /// Modo de envio de resistência ao ThinkRider X2Max via ANT+ FE-C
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
}

fn default_gear_factor() -> f64 {
    1.0
}

fn default_trainer_name() -> String {
    "KICKR CORE 0001".to_string()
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

impl Default for AppConfig {
    fn default() -> Self {
        Self {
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
        }
    }
}

impl AppConfig {
    pub fn load() -> Self {
        let path = Path::new(CONFIG_PATH);
        if let Ok(content) = fs::read_to_string(path) {
            if let Ok(mut cfg) = serde_json::from_str::<AppConfig>(&content) {
                cfg.sanitize();
                return cfg;
            }
        }
        Self::default()
    }

    pub fn save(&self) {
        if let Ok(json) = serde_json::to_string_pretty(self) {
            let _ = fs::write(CONFIG_PATH, json);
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
        if self.advertised_name.trim().is_empty() {
            self.advertised_name = default_trainer_name();
        }
    }
}
