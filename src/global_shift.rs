//! Troca de marcha global: teclado e gamepad XInput funcionam mesmo com o Zwift
//! (ou MyWhoosh) em primeiro plano, sem precisar focar a janela do TrainerShift.
//!
//! - Teclado: hook `WH_KEYBOARD_LL`. Só as duas teclas configuradas são lidas; elas são
//!   consumidas (o jogo não as recebe) apenas quando a troca acontece, para não quebrar
//!   a digitação em outros programas. Com a janela do TrainerShift em foco, a própria
//!   interface trata as teclas (sem troca duplicada).
//! - Gamepad: `XInputGetState` a ~60 Hz; o jogo continua recebendo os botões.
//!
//! A lógica de decisão é pura e testada; a parte Win32 fica em `imp` (só Windows).

use crate::config::{GlobalShiftConfig, PadButton};
use serde::Serialize;

/// Janela em primeiro plano no momento da tecla/botão.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Target {
    /// O próprio TrainerShift (a interface web já trata o teclado)
    Own,
    /// Zwift ou MyWhoosh
    Game,
    Other,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyAction {
    Pass,
    Swallow,
    Shift(i8),
}

/// `ZwiftApp.exe` ou qualquer executável do MyWhoosh.
pub fn is_game_exe(path: &str) -> bool {
    let name = path
        .rsplit(['\\', '/'])
        .next()
        .unwrap_or("")
        .to_ascii_lowercase();
    name == "zwiftapp.exe" || (name.starts_with("mywhoosh") && name.ends_with(".exe"))
}

fn allowed(cfg: &GlobalShiftConfig, target: Target) -> bool {
    !cfg.game_only || target == Target::Game
}

/// Estado das duas teclas (ignora auto-repetição: 1 toque = 1 marcha).
#[derive(Debug, Default)]
pub struct KeyState {
    held: [bool; 2],
}

impl KeyState {
    /// `target` só é consultado se a tecla for uma das de marcha.
    pub fn on_key(
        &mut self,
        cfg: &GlobalShiftConfig,
        vk: u32,
        down: bool,
        target: impl FnOnce() -> Target,
    ) -> KeyAction {
        if !cfg.keyboard {
            return KeyAction::Pass;
        }
        let (slot, delta) = if vk == u32::from(cfg.up_key) {
            (0, 1)
        } else if vk == u32::from(cfg.down_key) {
            (1, -1)
        } else {
            return KeyAction::Pass;
        };
        if !down {
            // Solta: consome só se o toque foi consumido.
            return if std::mem::take(&mut self.held[slot]) {
                KeyAction::Swallow
            } else {
                KeyAction::Pass
            };
        }
        if self.held[slot] {
            return KeyAction::Swallow;
        }
        let target = target();
        if target == Target::Own || !allowed(cfg, target) {
            return KeyAction::Pass;
        }
        self.held[slot] = true;
        KeyAction::Shift(delta)
    }
}

/// Gatilho analógico: pressiona em 140/255 e solta abaixo de 80 (histerese).
const TRIGGER_PRESS: u8 = 140;
const TRIGGER_RELEASE: u8 = 80;

fn button_mask(b: PadButton) -> Option<u16> {
    Some(match b {
        PadButton::DpadUp => 0x0001,
        PadButton::DpadDown => 0x0002,
        PadButton::DpadLeft => 0x0004,
        PadButton::DpadRight => 0x0008,
        PadButton::Lb => 0x0100,
        PadButton::Rb => 0x0200,
        PadButton::A => 0x1000,
        PadButton::B => 0x2000,
        PadButton::X => 0x4000,
        PadButton::Y => 0x8000,
        PadButton::Lt | PadButton::Rt => return None,
    })
}

fn pad_down(b: PadButton, buttons: u16, lt: u8, rt: u8, was: bool) -> bool {
    match button_mask(b) {
        Some(mask) => buttons & mask != 0,
        None => {
            let v = if b == PadButton::Lt { lt } else { rt };
            v >= if was { TRIGGER_RELEASE } else { TRIGGER_PRESS }
        }
    }
}

#[derive(Debug, Default)]
pub struct PadState {
    held: [bool; 2],
}

impl PadState {
    /// Marchas a trocar nesta leitura (borda de subida de cada botão).
    pub fn update(
        &mut self,
        cfg: &GlobalShiftConfig,
        buttons: u16,
        lt: u8,
        rt: u8,
        target: impl FnOnce() -> Target,
    ) -> Option<i8> {
        let mut delta = 0i8;
        for (slot, (b, d)) in [(cfg.pad_up, 1i8), (cfg.pad_down, -1i8)]
            .into_iter()
            .enumerate()
        {
            let now = pad_down(b, buttons, lt, rt, self.held[slot]);
            if now && !self.held[slot] {
                delta += d;
            }
            self.held[slot] = now;
        }
        // Os dois juntos se anulam; o gamepad também vale com o TrainerShift em foco.
        (delta != 0 && cfg.gamepad && (!cfg.game_only || target() != Target::Other))
            .then_some(delta)
    }

    pub fn reset(&mut self) {
        self.held = [false; 2];
    }
}

#[derive(Debug, Clone, Copy, Serialize, Default, PartialEq, Eq)]
pub struct GlobalShiftStatus {
    /// Hook de teclado instalado
    pub keyboard_active: bool,
    /// Slot XInput (1–4) do gamepad conectado
    pub gamepad_slot: Option<u8>,
}

#[cfg(windows)]
pub use imp::{configure, start, status};

#[cfg(not(windows))]
pub fn configure(_cfg: GlobalShiftConfig) {}
#[cfg(not(windows))]
pub fn start(_bridge: crate::bridge::Bridge, _cfg: GlobalShiftConfig) {}
#[cfg(not(windows))]
pub fn status() -> GlobalShiftStatus {
    GlobalShiftStatus::default()
}

#[cfg(windows)]
mod imp {
    use super::*;
    use crate::bridge::Bridge;
    use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
    use std::sync::{Mutex, OnceLock, RwLock};
    use std::time::Duration;
    use tokio::sync::mpsc::{UnboundedSender, unbounded_channel};
    use tracing::{info, warn};
    use windows_sys::Win32::Foundation::{CloseHandle, HWND, LPARAM, LRESULT, WPARAM};
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::System::Threading::{
        OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
        QueryFullProcessImageNameW,
    };
    use windows_sys::Win32::UI::Input::XboxController::{XINPUT_STATE, XInputGetState};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CallNextHookEx, GetForegroundWindow, GetMessageW, GetWindowThreadProcessId, HC_ACTION,
        KBDLLHOOKSTRUCT, MSG, SetWindowsHookExW, WH_KEYBOARD_LL, WM_KEYDOWN, WM_KEYUP,
        WM_SYSKEYDOWN, WM_SYSKEYUP,
    };

    static SETTINGS: RwLock<Option<GlobalShiftConfig>> = RwLock::new(None);
    static TX: OnceLock<UnboundedSender<i8>> = OnceLock::new();
    static KEYS: Mutex<KeyState> = Mutex::new(KeyState { held: [false; 2] });
    static FOREGROUND: Mutex<(usize, Option<Target>)> = Mutex::new((0, None));
    static KEYBOARD_ACTIVE: AtomicBool = AtomicBool::new(false);
    static PAD_SLOT: AtomicU8 = AtomicU8::new(0);

    fn settings() -> GlobalShiftConfig {
        SETTINGS
            .read()
            .ok()
            .and_then(|s| s.clone())
            .unwrap_or_default()
    }

    pub fn configure(cfg: GlobalShiftConfig) {
        if let Ok(mut s) = SETTINGS.write() {
            *s = Some(cfg);
        }
    }

    pub fn status() -> GlobalShiftStatus {
        let slot = PAD_SLOT.load(Ordering::Relaxed);
        GlobalShiftStatus {
            keyboard_active: KEYBOARD_ACTIVE.load(Ordering::Relaxed),
            gamepad_slot: (slot > 0).then_some(slot),
        }
    }

    fn process_target(pid: u32) -> Target {
        if pid == std::process::id() {
            return Target::Own;
        }
        // SAFETY: handle verificado e fechado; buffer com tamanho informado.
        unsafe {
            let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
            if handle.is_null() {
                return Target::Other;
            }
            let mut buf = [0u16; 512];
            let mut len = buf.len() as u32;
            let ok =
                QueryFullProcessImageNameW(handle, PROCESS_NAME_WIN32, buf.as_mut_ptr(), &mut len);
            CloseHandle(handle);
            if ok != 0 && is_game_exe(&String::from_utf16_lossy(&buf[..len as usize])) {
                Target::Game
            } else {
                Target::Other
            }
        }
    }

    /// Janela em primeiro plano, com cache por HWND (o hook precisa ser rápido).
    fn foreground() -> Target {
        // SAFETY: chamadas Win32 sem ponteiros pendentes.
        let hwnd: HWND = unsafe { GetForegroundWindow() };
        let key = hwnd as usize;
        if let Ok(cache) = FOREGROUND.lock()
            && cache.0 == key
            && let Some(t) = cache.1
        {
            return t;
        }
        let mut pid = 0u32;
        unsafe { GetWindowThreadProcessId(hwnd, &mut pid) };
        let target = if pid == 0 {
            Target::Other
        } else {
            process_target(pid)
        };
        if let Ok(mut cache) = FOREGROUND.lock() {
            *cache = (key, Some(target));
        }
        target
    }

    fn send(delta: i8) {
        if let Some(tx) = TX.get() {
            let _ = tx.send(delta);
        }
    }

    unsafe extern "system" fn keyboard_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
        if code == HC_ACTION as i32 {
            let msg = wparam as u32;
            let down = msg == WM_KEYDOWN || msg == WM_SYSKEYDOWN;
            let up = msg == WM_KEYUP || msg == WM_SYSKEYUP;
            if down || up {
                // SAFETY: para WH_KEYBOARD_LL, lparam aponta para KBDLLHOOKSTRUCT.
                let vk = unsafe { (*(lparam as *const KBDLLHOOKSTRUCT)).vkCode };
                let cfg = settings();
                let action = match KEYS.lock() {
                    Ok(mut keys) => keys.on_key(&cfg, vk, down, foreground),
                    Err(_) => KeyAction::Pass,
                };
                match action {
                    KeyAction::Shift(d) => {
                        send(d);
                        return 1;
                    }
                    KeyAction::Swallow => return 1,
                    KeyAction::Pass => {}
                }
            }
        }
        unsafe { CallNextHookEx(std::ptr::null_mut(), code, wparam, lparam) }
    }

    fn keyboard_thread() {
        // SAFETY: o hook vive enquanto esta thread roda o loop de mensagens.
        unsafe {
            let hook = SetWindowsHookExW(
                WH_KEYBOARD_LL,
                Some(keyboard_proc),
                GetModuleHandleW(std::ptr::null()),
                0,
            );
            if hook.is_null() {
                warn!("Troca de marcha global: não foi possível instalar o hook de teclado");
                return;
            }
            KEYBOARD_ACTIVE.store(true, Ordering::Relaxed);
            let mut msg: MSG = std::mem::zeroed();
            while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {}
            KEYBOARD_ACTIVE.store(false, Ordering::Relaxed);
        }
    }

    fn read_pad(slot: u32) -> Option<XINPUT_STATE> {
        // SAFETY: estrutura zerada e preenchida pelo XInput.
        unsafe {
            let mut state: XINPUT_STATE = std::mem::zeroed();
            (XInputGetState(slot, &mut state) == 0).then_some(state)
        }
    }

    fn gamepad_thread() {
        let mut pad = PadState::default();
        loop {
            let cfg = settings();
            if !cfg.gamepad {
                PAD_SLOT.store(0, Ordering::Relaxed);
                pad.reset();
                std::thread::sleep(Duration::from_millis(500));
                continue;
            }
            let slot = PAD_SLOT.load(Ordering::Relaxed);
            if slot == 0 {
                // Consultar slots vazios é lento: procura a cada 2 s.
                if let Some(found) = (0..4u32).find(|&s| read_pad(s).is_some()) {
                    info!(
                        "Troca de marcha global: gamepad XInput {} conectado",
                        found + 1
                    );
                    PAD_SLOT.store(found as u8 + 1, Ordering::Relaxed);
                    pad.reset();
                } else {
                    std::thread::sleep(Duration::from_secs(2));
                }
                continue;
            }
            match read_pad(u32::from(slot - 1)) {
                Some(state) => {
                    let g = state.Gamepad;
                    if let Some(d) = pad.update(
                        &cfg,
                        g.wButtons,
                        g.bLeftTrigger,
                        g.bRightTrigger,
                        foreground,
                    ) {
                        send(d);
                    }
                    std::thread::sleep(Duration::from_millis(16));
                }
                None => {
                    info!("Troca de marcha global: gamepad desconectado");
                    PAD_SLOT.store(0, Ordering::Relaxed);
                    pad.reset();
                }
            }
        }
    }

    /// Inicia hook, leitor do gamepad e o consumidor no runtime tokio (chamar 1 vez).
    pub fn start(bridge: Bridge, cfg: GlobalShiftConfig) {
        configure(cfg);
        let (tx, mut rx) = unbounded_channel::<i8>();
        if TX.set(tx).is_err() {
            return;
        }
        tokio::spawn(async move {
            while let Some(delta) = rx.recv().await {
                bridge.shift_manual(delta).await;
            }
        });
        let _ = std::thread::Builder::new()
            .name("global-shift-keyboard".into())
            .spawn(keyboard_thread);
        let _ = std::thread::Builder::new()
            .name("global-shift-gamepad".into())
            .spawn(gamepad_thread);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{DEFAULT_SHIFT_DOWN_KEY as DOWN, DEFAULT_SHIFT_UP_KEY as UP};

    fn cfg() -> GlobalShiftConfig {
        GlobalShiftConfig::default()
    }

    #[test]
    fn recognises_zwift_and_mywhoosh_executables_only() {
        assert!(is_game_exe(r"C:\Program Files (x86)\Zwift\ZwiftApp.exe"));
        assert!(is_game_exe("D:/Games/MyWhoosh/MyWhoosh.exe"));
        assert!(is_game_exe(r"C:\x\mywhoosh-Win64-Shipping.exe"));
        assert!(!is_game_exe(r"C:\Zwift\ZwiftLauncher.exe"));
        assert!(!is_game_exe(r"C:\Windows\notepad.exe"));
        assert!(!is_game_exe(r"C:\MyWhoosh\readme.txt"));
        assert!(!is_game_exe(""));
    }

    #[test]
    fn one_press_is_one_gear_and_auto_repeat_is_swallowed() {
        let c = cfg();
        let mut k = KeyState::default();
        let game = || Target::Game;
        assert_eq!(k.on_key(&c, UP.into(), true, game), KeyAction::Shift(1));
        assert_eq!(k.on_key(&c, UP.into(), true, game), KeyAction::Swallow);
        assert_eq!(k.on_key(&c, UP.into(), true, game), KeyAction::Swallow);
        assert_eq!(k.on_key(&c, UP.into(), false, game), KeyAction::Swallow);
        assert_eq!(k.on_key(&c, DOWN.into(), true, game), KeyAction::Shift(-1));
        assert_eq!(k.on_key(&c, DOWN.into(), false, game), KeyAction::Swallow);
        // Outras teclas nunca consultam a janela nem são consumidas.
        assert_eq!(
            k.on_key(&c, 0x41, true, || panic!("should not look up the window")),
            KeyAction::Pass
        );
    }

    #[test]
    fn keys_pass_through_outside_the_game_and_in_trainershift() {
        let c = cfg();
        let mut k = KeyState::default();
        // Digitar `]` no navegador ou no próprio TrainerShift não troca nem some.
        assert_eq!(
            k.on_key(&c, UP.into(), true, || Target::Other),
            KeyAction::Pass
        );
        assert_eq!(
            k.on_key(&c, UP.into(), false, || Target::Other),
            KeyAction::Pass
        );
        assert_eq!(
            k.on_key(&c, UP.into(), true, || Target::Own),
            KeyAction::Pass
        );
        assert_eq!(
            k.on_key(&c, UP.into(), false, || Target::Own),
            KeyAction::Pass
        );

        // Sem a restrição ao jogo, vale em qualquer janela menos o TrainerShift.
        let any = GlobalShiftConfig {
            game_only: false,
            ..cfg()
        };
        assert_eq!(
            k.on_key(&any, UP.into(), true, || Target::Other),
            KeyAction::Shift(1)
        );
        assert_eq!(
            k.on_key(&any, UP.into(), false, || Target::Other),
            KeyAction::Swallow
        );
        assert_eq!(
            k.on_key(&any, UP.into(), true, || Target::Own),
            KeyAction::Pass
        );

        let off = GlobalShiftConfig {
            keyboard: false,
            ..cfg()
        };
        assert_eq!(
            k.on_key(&off, UP.into(), true, || Target::Game),
            KeyAction::Pass
        );
    }

    #[test]
    fn a_key_released_after_switching_window_is_still_swallowed_once() {
        let c = cfg();
        let mut k = KeyState::default();
        assert_eq!(
            k.on_key(&c, UP.into(), true, || Target::Game),
            KeyAction::Shift(1)
        );
        // Alt+Tab com a tecla presa: a soltura não vaza para a outra janela.
        assert_eq!(
            k.on_key(&c, UP.into(), false, || Target::Other),
            KeyAction::Swallow
        );
        assert_eq!(
            k.on_key(&c, UP.into(), false, || Target::Other),
            KeyAction::Pass
        );
    }

    #[test]
    fn custom_keys_such_as_a_media_remote_work() {
        let c = GlobalShiftConfig {
            up_key: 0xAF,
            down_key: 0xAE,
            ..cfg()
        };
        let mut k = KeyState::default();
        assert_eq!(
            k.on_key(&c, 0xAF, true, || Target::Game),
            KeyAction::Shift(1)
        );
        assert_eq!(
            k.on_key(&c, 0xAE, true, || Target::Game),
            KeyAction::Shift(-1)
        );
        assert_eq!(
            k.on_key(&c, UP.into(), true, || Target::Game),
            KeyAction::Pass
        );
    }

    #[test]
    fn gamepad_shifts_on_press_edges_only() {
        let c = cfg();
        let mut p = PadState::default();
        let g = || Target::Game;
        assert_eq!(p.update(&c, 0x0200, 0, 0, g), Some(1));
        assert_eq!(p.update(&c, 0x0200, 0, 0, g), None);
        assert_eq!(p.update(&c, 0, 0, 0, g), None);
        assert_eq!(p.update(&c, 0x0200, 0, 0, g), Some(1));
        assert_eq!(p.update(&c, 0x0300, 0, 0, g), Some(-1));
        // Os dois ao mesmo tempo se anulam.
        let mut p = PadState::default();
        assert_eq!(p.update(&c, 0x0300, 0, 0, g), None);
        // Outros botões não trocam.
        let mut p = PadState::default();
        assert_eq!(p.update(&c, 0x1000 | 0x0001, 0, 0, g), None);
    }

    #[test]
    fn gamepad_respects_focus_and_switches() {
        let c = cfg();
        let mut p = PadState::default();
        assert_eq!(p.update(&c, 0x0200, 0, 0, || Target::Other), None);
        p.update(&c, 0, 0, 0, || Target::Other);
        assert_eq!(p.update(&c, 0x0200, 0, 0, || Target::Own), Some(1));
        p.update(&c, 0, 0, 0, || Target::Own);
        let any = GlobalShiftConfig {
            game_only: false,
            ..cfg()
        };
        assert_eq!(p.update(&any, 0x0200, 0, 0, || Target::Other), Some(1));
        p.update(&c, 0, 0, 0, || Target::Game);
        let off = GlobalShiftConfig {
            gamepad: false,
            ..cfg()
        };
        assert_eq!(p.update(&off, 0x0200, 0, 0, || Target::Game), None);
    }

    #[test]
    fn analog_triggers_use_hysteresis() {
        let c = GlobalShiftConfig {
            pad_up: PadButton::Rt,
            pad_down: PadButton::Lt,
            ..cfg()
        };
        let mut p = PadState::default();
        let g = || Target::Game;
        assert_eq!(p.update(&c, 0, 0, 139, g), None);
        assert_eq!(p.update(&c, 0, 0, 140, g), Some(1));
        // Oscila entre 90 e 150 sem soltar: não troca de novo.
        assert_eq!(p.update(&c, 0, 0, 90, g), None);
        assert_eq!(p.update(&c, 0, 0, 150, g), None);
        assert_eq!(p.update(&c, 0, 0, 79, g), None);
        assert_eq!(p.update(&c, 0, 0, 200, g), Some(1));
        assert_eq!(p.update(&c, 0, 255, 0, g), Some(-1));
    }
}
