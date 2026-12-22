//! TrainerShift: ponte ANT+ FE-C para Marcha Virtual nativa no Zwift (via Direct Connect).
//!
//! A lógica fica nesta biblioteca para que testes de integração (`tests/`) e alvos de
//! fuzz consigam usar os decodificadores de protocolo. O binário (`main.rs`) só monta
//! o runtime e escolhe a interface.

pub mod ant_fec;
pub mod ble_shifter;
#[cfg(target_os = "windows")]
pub mod bonjour_win;
pub mod bridge;
pub mod cadence_filter;
pub mod config;
pub mod desktop;
pub mod dircon;
pub mod engines;
pub mod ftms;
pub mod global_shift;
#[cfg(target_os = "windows")]
pub mod libusb0_win;
pub mod openbikecontrol;
pub mod physics;
pub mod session_log;
pub mod signal;
pub mod single_instance;
pub mod tui;
pub mod web;
pub mod zwift_proto;
