//! Registro mDNS nativo via Apple Bonjour (`C:\Windows\System32\dnssd.dll`) no Windows.
//!
//! Quando o serviço Bonjour (`mDNSResponder`) está rodando no Windows, ele ocupa a porta UDP 5353
//! nas interfaces de rede locais. Registrar diretamente via `DNSServiceRegister` garante que o
//! Zwift (no mesmo PC ou na rede local) descubra `_wahoo-fitness-tnp._tcp` instantaneamente em
//! todas as interfaces, sem conflito de socket na porta 5353.

#![cfg(target_os = "windows")]

use std::ffi::{CString, c_char, c_void};
use std::ptr;

type DNSServiceRef = *mut c_void;

type FnDNSServiceRegister = unsafe extern "system" fn(
    sd_ref: *mut DNSServiceRef,
    flags: u32,
    interface_index: u32,
    name: *const c_char,
    regtype: *const c_char,
    domain: *const c_char,
    host: *const c_char,
    port: u16,
    txt_len: u16,
    txt_record: *const c_void,
    callback: *const c_void,
    context: *mut c_void,
) -> i32;

type FnDNSServiceRefDeallocate = unsafe extern "system" fn(sd_ref: DNSServiceRef);

#[link(name = "kernel32")]
unsafe extern "system" {
    fn LoadLibraryA(lp_lib_file_name: *const c_char) -> *mut c_void;
    fn GetProcAddress(h_module: *mut c_void, lp_proc_name: *const c_char) -> *mut c_void;
}

pub struct BonjourRegistration {
    sd_ref: DNSServiceRef,
    deallocate: FnDNSServiceRefDeallocate,
}

unsafe impl Send for BonjourRegistration {}
unsafe impl Sync for BonjourRegistration {}

/// Codifica pares `(chave, valor)` no formato binário DNS-SD TXT (`[len, "k=v"...]`).
fn encode_txt_record(entries: &[(&str, &str)]) -> Vec<u8> {
    let mut out = Vec::new();
    for (k, v) in entries {
        let item = format!("{}={}", k, v);
        let bytes = item.as_bytes();
        if bytes.len() <= 255 {
            out.push(bytes.len() as u8);
            out.extend_from_slice(bytes);
        }
    }
    out
}

impl BonjourRegistration {
    pub fn register(
        instance_name: &str,
        reg_type: &str,
        port: u16,
        txt_entries: &[(&str, &str)],
    ) -> anyhow::Result<Self> {
        unsafe {
            let module = LoadLibraryA(c"dnssd.dll".as_ptr());
            if module.is_null() {
                return Err(anyhow::anyhow!("dnssd.dll (Bonjour) não encontrada"));
            }

            let reg_ptr = GetProcAddress(module, c"DNSServiceRegister".as_ptr());
            let dealloc_ptr = GetProcAddress(module, c"DNSServiceRefDeallocate".as_ptr());
            if reg_ptr.is_null() || dealloc_ptr.is_null() {
                return Err(anyhow::anyhow!(
                    "Símbolos DNSServiceRegister não encontrados em dnssd.dll"
                ));
            }

            let register_fn: FnDNSServiceRegister = std::mem::transmute(reg_ptr);
            let deallocate: FnDNSServiceRefDeallocate = std::mem::transmute(dealloc_ptr);

            let c_name = CString::new(instance_name)?;
            let c_type = CString::new(reg_type)?;
            let txt = encode_txt_record(txt_entries);

            let mut sd_ref: DNSServiceRef = ptr::null_mut();
            let err = register_fn(
                &mut sd_ref,
                0,
                0, // kDNSServiceInterfaceIndexAny -> anuncia em todas as interfaces
                c_name.as_ptr(),
                c_type.as_ptr(),
                ptr::null(), // domínio padrão (local.)
                ptr::null(), // hostname padrão da máquina
                port.to_be(),
                txt.len() as u16,
                if txt.is_empty() {
                    ptr::null()
                } else {
                    txt.as_ptr() as *const c_void
                },
                ptr::null(),
                ptr::null_mut(),
            );

            if err != 0 || sd_ref.is_null() {
                return Err(anyhow::anyhow!(
                    "DNSServiceRegister falhou com código {}",
                    err
                ));
            }

            Ok(Self { sd_ref, deallocate })
        }
    }
}

impl Drop for BonjourRegistration {
    fn drop(&mut self) {
        if !self.sd_ref.is_null() {
            unsafe {
                (self.deallocate)(self.sd_ref);
            }
            self.sd_ref = ptr::null_mut();
        }
    }
}
