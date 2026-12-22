//! Trava de instância única do TrainerShift.
//!
//! Evita abrir duas cópias do aplicativo disputando o mesmo dongle ANT+ USB e
//! anunciando dois servidores DirCon na rede local. No Windows usa um mutex nomeado
//! do kernel (`Local\...`), liberado automaticamente pelo sistema mesmo em crash ou
//! `taskkill`.

pub const ALREADY_RUNNING_MESSAGE: &str = "Another instance of TrainerShift is already running.\n\n\
Close the existing window (or stop the trainershift.exe or zwift-ant.exe process) before launching another one \
to avoid ANT+ USB dongle conflicts.";

/// Resultado da tentativa de assumir a instância principal.
pub enum InstanceLock {
    /// Esta é a instância ativa; mantenha o guard vivo até o fim do processo.
    Acquired(SingleInstanceGuard),
    /// Outra instância do TrainerShift já está rodando nesta sessão.
    AlreadyRunning,
}

#[cfg(target_os = "windows")]
mod imp {
    use super::{ALREADY_RUNNING_MESSAGE, InstanceLock};
    use std::ffi::c_void;
    use std::ptr;

    const ERROR_ALREADY_EXISTS: u32 = 183;
    const SW_RESTORE: i32 = 9;
    const MB_OK: u32 = 0x0000_0000;
    const MB_ICONWARNING: u32 = 0x0000_0030;
    const MB_SETFOREGROUND: u32 = 0x0001_0000;

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn CreateMutexW(
            lp_mutex_attributes: *const c_void,
            b_initial_owner: i32,
            lp_name: *const u16,
        ) -> *mut c_void;
        fn GetLastError() -> u32;
        fn CloseHandle(h_object: *mut c_void) -> i32;
    }

    #[link(name = "user32")]
    unsafe extern "system" {
        fn FindWindowW(lp_class_name: *const u16, lp_window_name: *const u16) -> *mut c_void;
        fn ShowWindow(h_wnd: *mut c_void, n_cmd_show: i32) -> i32;
        fn SetForegroundWindow(h_wnd: *mut c_void) -> i32;
        fn MessageBoxW(
            h_wnd: *mut c_void,
            lp_text: *const u16,
            lp_caption: *const u16,
            u_type: u32,
        ) -> i32;
    }

    fn to_wide_null(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    /// Mantém aberto o handle do mutex nomeado até o processo encerrar.
    pub struct SingleInstanceGuard {
        handle: *mut c_void,
    }

    // O handle Win32 de mutex pode ser fechado em qualquer thread ao sair do escopo.
    unsafe impl Send for SingleInstanceGuard {}

    impl Drop for SingleInstanceGuard {
        fn drop(&mut self) {
            if !self.handle.is_null() {
                unsafe {
                    let _ = CloseHandle(self.handle);
                }
            }
        }
    }

    pub fn try_acquire_named(name: &str) -> InstanceLock {
        let wide = to_wide_null(name);
        unsafe {
            let handle = CreateMutexW(ptr::null(), 0, wide.as_ptr());
            if handle.is_null() {
                // Falha incomum do SO ao criar o mutex: não impede o app de abrir.
                return InstanceLock::Acquired(SingleInstanceGuard {
                    handle: ptr::null_mut(),
                });
            }
            if GetLastError() == ERROR_ALREADY_EXISTS {
                let _ = CloseHandle(handle);
                return InstanceLock::AlreadyRunning;
            }
            InstanceLock::Acquired(SingleInstanceGuard { handle })
        }
    }

    /// Traz a janela já aberta para frente (se existir) e exibe um aviso nativo do Windows.
    pub fn notify_desktop_already_running(window_title: &str) {
        let title_w = to_wide_null(window_title);
        let msg_w = to_wide_null(ALREADY_RUNNING_MESSAGE);
        let caption_w = to_wide_null("TrainerShift");

        unsafe {
            let existing = FindWindowW(ptr::null(), title_w.as_ptr());
            if !existing.is_null() {
                let _ = ShowWindow(existing, SW_RESTORE);
                let _ = SetForegroundWindow(existing);
            }
            let _ = MessageBoxW(
                ptr::null_mut(),
                msg_w.as_ptr(),
                caption_w.as_ptr(),
                MB_OK | MB_ICONWARNING | MB_SETFOREGROUND,
            );
        }
    }
}

#[cfg(not(target_os = "windows"))]
mod imp {
    use super::InstanceLock;

    pub struct SingleInstanceGuard;

    pub fn try_acquire_named(_name: &str) -> InstanceLock {
        InstanceLock::Acquired(SingleInstanceGuard)
    }

    pub fn notify_desktop_already_running(_window_title: &str) {}
}

pub use imp::SingleInstanceGuard;

// Nome da época do ZwiftANT, mantido para que a versão antiga e o TrainerShift nunca
// rodem juntos disputando o dongle ANT+.
const DEFAULT_MUTEX_NAME: &str = "Local\\ZwiftANT_SingleInstance_v1";

/// Tenta reservar a trava de instância única do TrainerShift.
pub fn try_acquire() -> InstanceLock {
    imp::try_acquire_named(DEFAULT_MUTEX_NAME)
}

/// Avisa o usuário no modo desktop que já existe outra instância aberta.
pub fn notify_desktop_already_running(window_title: &str) {
    imp::notify_desktop_already_running(window_title);
}

#[cfg(all(test, target_os = "windows"))]
mod tests {
    use super::*;

    #[test]
    fn named_mutex_detects_second_instance_and_releases_on_drop() {
        let name = format!("Local\\TrainerShift_Test_SingleInstance_{}", std::process::id());
        let first = imp::try_acquire_named(&name);
        let guard = match first {
            InstanceLock::Acquired(g) => g,
            InstanceLock::AlreadyRunning => panic!("primeira aquisição deveria ter sucesso"),
        };

        assert!(
            matches!(imp::try_acquire_named(&name), InstanceLock::AlreadyRunning),
            "segunda aquisição com o primeiro guard vivo deve detectar instância ativa"
        );

        drop(guard);

        assert!(
            matches!(imp::try_acquire_named(&name), InstanceLock::Acquired(_)),
            "após soltar o guard, nova aquisição deve voltar a funcionar"
        );
    }
}
