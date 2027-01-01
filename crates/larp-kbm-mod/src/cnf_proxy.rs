//! Complete `avrt.dll` proxy exports for loading `larp-kbm-mod` into `cnf.exe`.
//!
//! `cnf.exe` imports `AvSetMmThreadCharacteristicsW` from `AVRT.dll`, and
//! Windows audio libraries (`XAudio2_9.dll`) import additional `AVRT.dll`
//! symbols such as `AvSetMmThreadCharacteristicsA`. Forwarding all 20
//! `System32\avrt.dll` exports lets `bin\avrt.dll` act as a transparent
//! drop-in loader with zero missing entry points.

use std::ffi::c_void;
use std::sync::OnceLock;

use windows_sys::Win32::Foundation::HMODULE;
use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetSystemDirectoryW(lp_buffer: *mut u16, u_size: u32) -> u32;
}

static REAL_AVRT: OnceLock<usize> = OnceLock::new();

fn real_avrt() -> HMODULE {
    let raw = *REAL_AVRT.get_or_init(|| {
        let mut buf = [0u16; 512];
        // SAFETY: valid writable UTF-16 buffer.
        let len = unsafe { GetSystemDirectoryW(buf.as_mut_ptr(), buf.len() as u32) } as usize;
        if len == 0 || len + 16 >= buf.len() {
            return 0;
        }
        let suffix: Vec<u16> = "\\avrt.dll\0".encode_utf16().collect();
        buf[len..len + suffix.len()].copy_from_slice(&suffix);
        // SAFETY: NUL-terminated UTF-16 path to System32\avrt.dll.
        unsafe { LoadLibraryW(buf.as_ptr()) as usize }
    });
    raw as HMODULE
}

fn resolve(name: &std::ffi::CStr) -> Option<usize> {
    let module = real_avrt();
    if module.is_null() {
        return None;
    }
    // SAFETY: valid loaded system module and NUL-terminated export name.
    unsafe { GetProcAddress(module, name.as_ptr().cast()) }.map(|f| f as usize)
}

macro_rules! forward_avrt {
    ($name:ident, $cname:literal, ($($arg:ident : $ty:ty),*), $ret:ty, $fallback:expr) => {
        #[unsafe(no_mangle)]
        pub unsafe extern "system" fn $name($($arg: $ty),*) -> $ret {
            static PROC: OnceLock<usize> = OnceLock::new();
            let addr = *PROC.get_or_init(|| resolve($cname).unwrap_or(0));
            if addr == 0 {
                return $fallback;
            }
            // SAFETY: resolved directly from System32\avrt.dll with matching ABI.
            let func: unsafe extern "system" fn($($ty),*) -> $ret = unsafe { std::mem::transmute(addr) };
            unsafe { func($($arg),*) }
        }
    };
}

forward_avrt!(AvCreateTaskIndex, c"AvCreateTaskIndex", (a: *const u16, b: *mut u32, c: *mut u32), *mut c_void, std::ptr::null_mut());
forward_avrt!(AvQuerySystemResponsiveness, c"AvQuerySystemResponsiveness", (a: *mut c_void, b: *mut u32), i32, 0);
forward_avrt!(AvQueryTaskIndexValue, c"AvQueryTaskIndexValue", (a: *mut c_void, b: *mut u32), i32, 0);
forward_avrt!(AvRevertMmThreadCharacteristics, c"AvRevertMmThreadCharacteristics", (a: *mut c_void), i32, 0);
forward_avrt!(AvRtCreateThreadOrderingGroup, c"AvRtCreateThreadOrderingGroup", (a: *mut *mut c_void, b: *mut i64, c: *mut c_void, d: *mut i64), i32, 0);
forward_avrt!(AvRtCreateThreadOrderingGroupExA, c"AvRtCreateThreadOrderingGroupExA", (a: *mut *mut c_void, b: *mut i64, c: *mut c_void, d: *mut i64, e: *const u8), i32, 0);
forward_avrt!(AvRtCreateThreadOrderingGroupExW, c"AvRtCreateThreadOrderingGroupExW", (a: *mut *mut c_void, b: *mut i64, c: *mut c_void, d: *mut i64, e: *const u16), i32, 0);
forward_avrt!(AvRtDeleteThreadOrderingGroup, c"AvRtDeleteThreadOrderingGroup", (a: *mut c_void), i32, 0);
forward_avrt!(AvRtJoinThreadOrderingGroup, c"AvRtJoinThreadOrderingGroup", (a: *mut *mut c_void, b: *mut c_void, c: i32), i32, 0);
forward_avrt!(AvRtLeaveThreadOrderingGroup, c"AvRtLeaveThreadOrderingGroup", (a: *mut c_void), i32, 0);
forward_avrt!(AvRtWaitOnThreadOrderingGroup, c"AvRtWaitOnThreadOrderingGroup", (a: *mut c_void), i32, 0);
forward_avrt!(AvSetMmMaxThreadCharacteristicsA, c"AvSetMmMaxThreadCharacteristicsA", (a: *const u8, b: *const u8, c: *mut u32), *mut c_void, std::ptr::null_mut());
forward_avrt!(AvSetMmMaxThreadCharacteristicsW, c"AvSetMmMaxThreadCharacteristicsW", (a: *const u16, b: *const u16, c: *mut u32), *mut c_void, std::ptr::null_mut());
forward_avrt!(AvSetMmThreadCharacteristicsA, c"AvSetMmThreadCharacteristicsA", (a: *const u8, b: *mut u32), *mut c_void, std::ptr::null_mut());
forward_avrt!(AvSetMmThreadCharacteristicsW, c"AvSetMmThreadCharacteristicsW", (a: *const u16, b: *mut u32), *mut c_void, std::ptr::null_mut());
forward_avrt!(AvSetMmThreadPriority, c"AvSetMmThreadPriority", (a: *mut c_void, b: i32), i32, 0);
forward_avrt!(AvSetMultimediaMode, c"AvSetMultimediaMode", (a: *mut c_void, b: u32), i32, 0);
forward_avrt!(AvTaskIndexYield, c"AvTaskIndexYield", (a: *mut c_void), i32, 0);
forward_avrt!(AvTaskIndexYieldCancel, c"AvTaskIndexYieldCancel", (a: *mut c_void), i32, 0);
forward_avrt!(AvThreadOpenTaskIndex, c"AvThreadOpenTaskIndex", (a: *mut c_void, b: u32), *mut c_void, std::ptr::null_mut());
