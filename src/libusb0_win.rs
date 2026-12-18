//! Backend dinâmico para `libusb0.dll` (`libusb-win32`, driver oficial do ANT USB Stick 2 no Windows).
//!
//! Carrega `C:\Windows\System32\libusb0.dll` em tempo de execução via Win32 `LoadLibraryA`,
//! permitindo falar diretamente com o ANT USB Stick 2 sem precisar trocar driver pelo Zadig.

#![cfg(target_os = "windows")]

use std::ffi::{CStr, c_char, c_int, c_uchar, c_uint, c_ulong, c_ushort, c_void};
use std::sync::OnceLock;
use std::time::Duration;

const LIBUSB_PATH_MAX: usize = 512;

#[repr(C, packed(1))]
#[derive(Copy, Clone)]
struct UsbDeviceDescriptor {
    b_length: c_uchar,
    b_descriptor_type: c_uchar,
    bcd_usb: c_ushort,
    b_device_class: c_uchar,
    b_device_sub_class: c_uchar,
    b_device_protocol: c_uchar,
    b_max_packet_size0: c_uchar,
    id_vendor: c_ushort,
    id_product: c_ushort,
    bcd_device: c_ushort,
    i_manufacturer: c_uchar,
    i_product: c_uchar,
    i_serial_number: c_uchar,
    b_num_configurations: c_uchar,
}

#[repr(C, packed(1))]
struct UsbDevice {
    next: *mut UsbDevice,
    prev: *mut UsbDevice,
    filename: [c_char; LIBUSB_PATH_MAX],
    bus: *mut UsbBus,
    descriptor: UsbDeviceDescriptor,
    config: *mut c_void,
    dev: *mut c_void,
    devnum: c_uchar,
    num_children: c_uchar,
    children: *mut *mut UsbDevice,
}

#[repr(C, packed(1))]
struct UsbBus {
    next: *mut UsbBus,
    prev: *mut UsbBus,
    dirname: [c_char; LIBUSB_PATH_MAX],
    devices: *mut UsbDevice,
    location: c_ulong,
    root_dev: *mut UsbDevice,
}

type UsbDevHandle = c_void;

type FnUsbInit = unsafe extern "C" fn();
type FnUsbFindBusses = unsafe extern "C" fn() -> c_int;
type FnUsbFindDevices = unsafe extern "C" fn() -> c_int;
type FnUsbGetBusses = unsafe extern "C" fn() -> *mut UsbBus;
type FnUsbOpen = unsafe extern "C" fn(*mut UsbDevice) -> *mut UsbDevHandle;
type FnUsbClose = unsafe extern "C" fn(*mut UsbDevHandle) -> c_int;
type FnUsbSetConfiguration = unsafe extern "C" fn(*mut UsbDevHandle, c_int) -> c_int;
type FnUsbClaimInterface = unsafe extern "C" fn(*mut UsbDevHandle, c_int) -> c_int;
type FnUsbReleaseInterface = unsafe extern "C" fn(*mut UsbDevHandle, c_int) -> c_int;
type FnUsbClearHalt = unsafe extern "C" fn(*mut UsbDevHandle, c_uint) -> c_int;
type FnUsbReset = unsafe extern "C" fn(*mut UsbDevHandle) -> c_int;
type FnUsbBulkWrite =
    unsafe extern "C" fn(*mut UsbDevHandle, c_int, *const c_char, c_int, c_int) -> c_int;
type FnUsbBulkRead =
    unsafe extern "C" fn(*mut UsbDevHandle, c_int, *mut c_char, c_int, c_int) -> c_int;
type FnUsbStrerror = unsafe extern "C" fn() -> *const c_char;

#[link(name = "kernel32")]
unsafe extern "system" {
    fn LoadLibraryA(lp_lib_file_name: *const c_char) -> *mut c_void;
    fn GetProcAddress(h_module: *mut c_void, lp_proc_name: *const c_char) -> *mut c_void;
}

struct LibUsb0Api {
    usb_init: FnUsbInit,
    usb_find_busses: FnUsbFindBusses,
    usb_find_devices: FnUsbFindDevices,
    usb_get_busses: FnUsbGetBusses,
    usb_open: FnUsbOpen,
    usb_close: FnUsbClose,
    usb_set_configuration: FnUsbSetConfiguration,
    usb_claim_interface: FnUsbClaimInterface,
    usb_release_interface: FnUsbReleaseInterface,
    usb_clear_halt: Option<FnUsbClearHalt>,
    usb_reset: Option<FnUsbReset>,
    usb_bulk_write: FnUsbBulkWrite,
    usb_bulk_read: FnUsbBulkRead,
    usb_strerror: FnUsbStrerror,
}

unsafe impl Send for LibUsb0Api {}
unsafe impl Sync for LibUsb0Api {}

static API: OnceLock<Option<LibUsb0Api>> = OnceLock::new();

unsafe fn load_sym<T>(module: *mut c_void, name: &[u8]) -> Option<T> {
    let ptr = unsafe { GetProcAddress(module, name.as_ptr() as *const c_char) };
    if ptr.is_null() {
        None
    } else {
        Some(unsafe { std::mem::transmute_copy(&ptr) })
    }
}

fn api() -> Option<&'static LibUsb0Api> {
    API.get_or_init(|| unsafe {
        let module = LoadLibraryA(c"libusb0.dll".as_ptr());
        if module.is_null() {
            return None;
        }
        let api = LibUsb0Api {
            usb_init: load_sym(module, b"usb_init\0")?,
            usb_find_busses: load_sym(module, b"usb_find_busses\0")?,
            usb_find_devices: load_sym(module, b"usb_find_devices\0")?,
            usb_get_busses: load_sym(module, b"usb_get_busses\0")?,
            usb_open: load_sym(module, b"usb_open\0")?,
            usb_close: load_sym(module, b"usb_close\0")?,
            usb_set_configuration: load_sym(module, b"usb_set_configuration\0")?,
            usb_claim_interface: load_sym(module, b"usb_claim_interface\0")?,
            usb_release_interface: load_sym(module, b"usb_release_interface\0")?,
            usb_clear_halt: load_sym(module, b"usb_clear_halt\0"),
            usb_reset: load_sym(module, b"usb_reset\0"),
            usb_bulk_write: load_sym(module, b"usb_bulk_write\0")?,
            usb_bulk_read: load_sym(module, b"usb_bulk_read\0")?,
            usb_strerror: load_sym(module, b"usb_strerror\0")?,
        };
        (api.usb_init)();
        Some(api)
    })
    .as_ref()
}

fn last_error(a: &LibUsb0Api) -> String {
    unsafe {
        let p = (a.usb_strerror)();
        if p.is_null() {
            "erro desconhecido libusb0".into()
        } else {
            CStr::from_ptr(p).to_string_lossy().into_owned()
        }
    }
}

pub struct LibUsb0Device {
    api: &'static LibUsb0Api,
    handle: *mut UsbDevHandle,
    iface: c_int,
    pub in_ep: u8,
    pub out_ep: u8,
    pub name: String,
}

unsafe impl Send for LibUsb0Device {}

impl LibUsb0Device {
    pub fn open_ant(vid: u16, pids: &[u16]) -> anyhow::Result<Self> {
        let a = api().ok_or_else(|| anyhow::anyhow!("libusb0.dll não encontrada no Windows"))?;

        unsafe {
            (a.usb_find_busses)();
            (a.usb_find_devices)();
            let mut bus = (a.usb_get_busses)();
            while !bus.is_null() {
                let mut dev = (*bus).devices;
                while !dev.is_null() {
                    let d_vid = (*dev).descriptor.id_vendor;
                    let d_pid = (*dev).descriptor.id_product;
                    if d_vid == vid && pids.contains(&d_pid) {
                        let handle = (a.usb_open)(dev);
                        if handle.is_null() {
                            return Err(anyhow::anyhow!(
                                "Falha ao abrir ANT+ via libusb0 ({})",
                                last_error(a)
                            ));
                        }
                        let _ = (a.usb_set_configuration)(handle, 1);
                        let claim = (a.usb_claim_interface)(handle, 0);
                        if claim < 0 {
                            let err = last_error(a);
                            (a.usb_close)(handle);
                            return Err(anyhow::anyhow!(
                                "ANT+ USB ocupado por outro programa (feche MyWhoosh/QZ/Garmin/ANT+ no Zwift) [{}]",
                                err
                            ));
                        }

                        // Limpa eventual stall nos endpoints bulk (comum após encerramento abrupto do ANT USB Stick 2)
                        if let Some(clear_halt) = a.usb_clear_halt {
                            let _ = clear_halt(handle, 0x81);
                            let _ = clear_halt(handle, 0x01);
                        }

                        let name = if d_pid == 0x1008 {
                            "ANT USB Stick 2 (libusb0)".to_string()
                        } else {
                            "ANT USB-m Stick (libusb0)".to_string()
                        };
                        return Ok(Self {
                            api: a,
                            handle,
                            iface: 0,
                            in_ep: 0x81,
                            out_ep: 0x01,
                            name,
                        });
                    }
                    dev = (*dev).next;
                }
                bus = (*bus).next;
            }
        }

        Err(anyhow::anyhow!("Dongle ANT+ não encontrado via libusb0"))
    }

    /// Executa USB reset no dongle (recupera estado travado do ANT USB Stick 2 no Windows).
    pub fn reset_device(&self) {
        if let Some(reset) = self.api.usb_reset {
            unsafe {
                let _ = reset(self.handle);
            }
        }
    }

    pub fn clear_endpoints(&self) {
        if let Some(clear_halt) = self.api.usb_clear_halt {
            unsafe {
                let _ = clear_halt(self.handle, self.in_ep as c_uint);
                let _ = clear_halt(self.handle, self.out_ep as c_uint);
            }
        }
    }

    pub fn write_bulk(&self, data: &[u8], timeout: Duration) -> Result<usize, String> {
        let ms = timeout.as_millis().min(c_uint::MAX as u128) as c_int;
        let rc = unsafe {
            (self.api.usb_bulk_write)(
                self.handle,
                self.out_ep as c_int,
                data.as_ptr() as *const c_char,
                data.len() as c_int,
                ms,
            )
        };
        if rc < 0 {
            Err(last_error(self.api))
        } else {
            Ok(rc as usize)
        }
    }

    /// Retorna `Ok(0)` em caso de timeout normal de leitura.
    pub fn read_bulk(&self, buf: &mut [u8], timeout: Duration) -> Result<usize, String> {
        let ms = timeout.as_millis().min(c_uint::MAX as u128) as c_int;
        let rc = unsafe {
            (self.api.usb_bulk_read)(
                self.handle,
                self.in_ep as c_int,
                buf.as_mut_ptr() as *mut c_char,
                buf.len() as c_int,
                ms,
            )
        };
        if rc >= 0 {
            Ok(rc as usize)
        } else {
            let err = last_error(self.api);
            // No libusb-win32, timeouts podem retornar -116 (ETIMEDOUT) ou mensagem contendo "timeout"
            if rc == -116 || rc == -110 || err.to_ascii_lowercase().contains("timeout") {
                Ok(0)
            } else {
                Err(err)
            }
        }
    }
}

impl Drop for LibUsb0Device {
    fn drop(&mut self) {
        // Depois de `usb_reset` o handle deixa de funcionar (o dispositivo re-enumera), mas a
        // memória dele só é liberada por `usb_close`. `usb_release_interface` num handle assim
        // só devolve erro (ignorado); `usb_close` continua obrigatório para não vazar o handle.
        unsafe {
            let _ = (self.api.usb_release_interface)(self.handle, self.iface);
            let _ = (self.api.usb_close)(self.handle);
        }
    }
}
