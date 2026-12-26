//! PE import-table recovery and `GameInputCreate` IAT hooking.
//!
//! `larp-loader::prepare` neuters a title's PE import directory by advancing
//! `DataDirectory[IMPORT].VirtualAddress` to the trailing all-zero terminator
//! descriptor while leaving every real `IMAGE_IMPORT_DESCRIPTOR`, ILT, and
//! Hint/Name entry intact in memory. Walking backward from the terminator
//! recovers the original import table without needing the un-prepared exe.

/// Size of an `IMAGE_IMPORT_DESCRIPTOR` in bytes.
const IMPORT_DESCRIPTOR_SIZE: usize = 20;

/// Locates the IAT slot RVA of `symbol_name` in a mapped PE32+ image.
///
/// Handles both standard PE import directories (walking forward) and
/// `larp-loader::prepare`-neutered import directories (walking backward from
/// the null terminator).
pub fn find_import_iat_rva(image: &[u8], symbol_name: &str) -> Option<u32> {
    let import_rva = pe32plus_import_dir_rva(image)?;
    if import_rva == 0 || import_rva as usize + IMPORT_DESCRIPTOR_SIZE > image.len() {
        return None;
    }

    let first_desc = read_descriptor(image, import_rva as usize)?;
    if !first_desc.is_zero() {
        // Standard un-neutered import directory: walk forward.
        let mut off = import_rva as usize;
        while let Some(desc) = read_descriptor(image, off) {
            if desc.is_zero() {
                break;
            }
            if let Some(slot) = find_symbol_in_descriptor(image, desc, symbol_name) {
                return Some(slot);
            }
            off = off.checked_add(IMPORT_DESCRIPTOR_SIZE)?;
        }
        return None;
    }

    // Neutered import directory (`DataDirectory[IMPORT]` points at the null
    // terminator): walk backward over the intact descriptors immediately before it.
    let mut off = (import_rva as usize).checked_sub(IMPORT_DESCRIPTOR_SIZE)?;
    for _ in 0..256 {
        let desc = read_descriptor(image, off)?;
        if !desc.looks_valid(image) {
            break;
        }
        if let Some(slot) = find_symbol_in_descriptor(image, desc, symbol_name) {
            return Some(slot);
        }
        match off.checked_sub(IMPORT_DESCRIPTOR_SIZE) {
            Some(prev) => off = prev,
            None => break,
        }
    }
    None
}

#[derive(Clone, Copy, Debug)]
struct ImportDescriptor {
    orig_first_thunk: u32,
    _time_date_stamp: u32,
    _forwarder_chain: u32,
    name: u32,
    first_thunk: u32,
}

impl ImportDescriptor {
    fn is_zero(self) -> bool {
        self.orig_first_thunk == 0
            && self._time_date_stamp == 0
            && self._forwarder_chain == 0
            && self.name == 0
            && self.first_thunk == 0
    }

    fn looks_valid(self, image: &[u8]) -> bool {
        if self.name == 0 || self.first_thunk == 0 {
            return false;
        }
        let name_off = self.name as usize;
        let ft_off = self.first_thunk as usize;
        if name_off >= image.len() || ft_off + 8 > image.len() {
            return false;
        }
        if self.orig_first_thunk != 0 && (self.orig_first_thunk as usize) + 8 > image.len() {
            return false;
        }
        let Some(dll_name) = read_cstr(image, name_off, 128) else {
            return false;
        };
        dll_name.len() >= 3
            && dll_name
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_' | b'+'))
    }
}

fn pe32plus_import_dir_rva(image: &[u8]) -> Option<u32> {
    if image.len() < 0x40 || read_u16(image, 0)? != 0x5A4D {
        return None;
    }
    let e_lfanew = read_u32(image, 0x3C)? as usize;
    if read_u32(image, e_lfanew)? != 0x0000_4550 {
        return None;
    }
    let opt = e_lfanew.checked_add(24)?;
    // PE32+ optional header magic.
    if read_u16(image, opt)? != 0x020B {
        return None;
    }
    let num_rvas = read_u32(image, opt + 108)?;
    if num_rvas <= 1 {
        return None;
    }
    // DataDirectory[1] = IMAGE_DIRECTORY_ENTRY_IMPORT (at opt + 112 + 8).
    read_u32(image, opt + 112 + 8)
}

fn read_descriptor(image: &[u8], off: usize) -> Option<ImportDescriptor> {
    Some(ImportDescriptor {
        orig_first_thunk: read_u32(image, off)?,
        _time_date_stamp: read_u32(image, off + 4)?,
        _forwarder_chain: read_u32(image, off + 8)?,
        name: read_u32(image, off + 12)?,
        first_thunk: read_u32(image, off + 16)?,
    })
}

fn find_symbol_in_descriptor(
    image: &[u8],
    desc: ImportDescriptor,
    symbol_name: &str,
) -> Option<u32> {
    let ilt_rva = desc.orig_first_thunk;
    if ilt_rva == 0 {
        return None;
    }
    let dll_name = read_cstr(image, desc.name as usize, 128).unwrap_or("");
    let mut index: u32 = 0;
    loop {
        let entry_off = (ilt_rva as usize).checked_add((index as usize).checked_mul(8)?)?;
        let thunk = read_u64(image, entry_off)?;
        if thunk == 0 {
            return None;
        }
        if thunk & (1u64 << 63) == 0 {
            let hint_name_rva = thunk as u32;
            if let Some(name_off) = (hint_name_rva as usize).checked_add(2)
                && let Some(name) = read_cstr(image, name_off, 256)
                && name == symbol_name
            {
                return desc.first_thunk.checked_add(index.checked_mul(8)?);
            }
        } else if symbol_name == "GameInputCreate"
            && dll_name.eq_ignore_ascii_case("gameinput.dll")
            && (thunk & 0xFFFF) == 1
        {
            // Retail Xbox builds import GameInputCreate from GameInput.dll by ordinal #1.
            return desc.first_thunk.checked_add(index.checked_mul(8)?);
        }
        index = index.checked_add(1)?;
        if index > 16_384 {
            return None;
        }
    }
}

fn read_u16(bytes: &[u8], off: usize) -> Option<u16> {
    let slice = bytes.get(off..off + 2)?;
    Some(u16::from_le_bytes([slice[0], slice[1]]))
}

fn read_u32(bytes: &[u8], off: usize) -> Option<u32> {
    let slice = bytes.get(off..off + 4)?;
    Some(u32::from_le_bytes([slice[0], slice[1], slice[2], slice[3]]))
}

fn read_u64(bytes: &[u8], off: usize) -> Option<u64> {
    let slice = bytes.get(off..off + 8)?;
    Some(u64::from_le_bytes([
        slice[0], slice[1], slice[2], slice[3], slice[4], slice[5], slice[6], slice[7],
    ]))
}

fn read_cstr(bytes: &[u8], start: usize, max_len: usize) -> Option<&str> {
    let tail = bytes.get(start..)?;
    let limit = tail.len().min(max_len);
    let end = tail[..limit].iter().position(|&b| b == 0)?;
    std::str::from_utf8(&tail[..end]).ok()
}

/// Reads the current 8-byte IAT entry at `base + iat_rva`.
///
/// # Safety
///
/// `base + iat_rva` must lie inside a mapped readable image in the current process.
#[cfg(windows)]
pub unsafe fn read_iat_slot(base: usize, iat_rva: u32) -> usize {
    let ptr = (base + iat_rva as usize) as *const usize;
    // SAFETY: caller guarantees `base + iat_rva` is readable mapped memory.
    unsafe { std::ptr::read_volatile(ptr) }
}

/// Overwrites the 8-byte IAT entry at `base + iat_rva` with `target`, returning
/// the previous pointer.
///
/// # Safety
///
/// `base + iat_rva` must be a valid mapped IAT slot of the title image.
#[cfg(windows)]
pub unsafe fn write_iat_slot(base: usize, iat_rva: u32, target: usize) -> Result<usize, String> {
    use windows_sys::Win32::System::Memory::{PAGE_READWRITE, VirtualProtect};

    let addr = base
        .checked_add(iat_rva as usize)
        .ok_or_else(|| "IAT address overflow".to_owned())?;
    let mut old_protect = 0u32;
    // SAFETY: valid mapped page inside the title image; protection is restored below.
    let ok = unsafe {
        VirtualProtect(
            addr as *const std::ffi::c_void,
            std::mem::size_of::<usize>(),
            PAGE_READWRITE,
            &mut old_protect,
        )
    };
    if ok == 0 {
        return Err(format!(
            "VirtualProtect(IAT {iat_rva:#x}) failed: {}",
            std::io::Error::last_os_error()
        ));
    }
    // SAFETY: page is now PAGE_READWRITE and aligned to the IAT slot.
    let previous = unsafe { std::ptr::read_volatile(addr as *const usize) };
    // SAFETY: writing the replacement function pointer into the IAT slot.
    unsafe { std::ptr::write_volatile(addr as *mut usize, target) };
    let mut ignored = 0u32;
    // SAFETY: restoring original page protection.
    let _ = unsafe {
        VirtualProtect(
            addr as *const std::ffi::c_void,
            std::mem::size_of::<usize>(),
            old_protect,
            &mut ignored,
        )
    };
    Ok(previous)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn put_u16(buf: &mut [u8], off: usize, v: u16) {
        buf[off..off + 2].copy_from_slice(&v.to_le_bytes());
    }

    fn put_u32(buf: &mut [u8], off: usize, v: u32) {
        buf[off..off + 4].copy_from_slice(&v.to_le_bytes());
    }

    fn put_u64(buf: &mut [u8], off: usize, v: u64) {
        buf[off..off + 8].copy_from_slice(&v.to_le_bytes());
    }

    fn put_bytes(buf: &mut [u8], off: usize, data: &[u8]) {
        buf[off..off + data.len()].copy_from_slice(data);
    }

    /// Builds a minimal synthetic PE32+ image with two import descriptors and
    /// optionally neuters `DataDirectory[IMPORT]` the way `larp-loader::prepare` does.
    fn synthetic_pe(neutered: bool) -> Vec<u8> {
        let mut img = vec![0u8; 0x1000];
        put_u16(&mut img, 0, 0x5A4D);
        let nt = 0x80;
        put_u32(&mut img, 0x3C, nt as u32);
        put_u32(&mut img, nt, 0x0000_4550);
        let opt = nt + 24;
        put_u16(&mut img, opt, 0x020B);
        put_u32(&mut img, opt + 108, 16);

        let desc0 = 0x300;
        let desc1 = desc0 + IMPORT_DESCRIPTOR_SIZE;
        let term = desc1 + IMPORT_DESCRIPTOR_SIZE;
        put_u32(&mut img, opt + 112 + 8, if neutered { term } else { desc0 } as u32);
        put_u32(&mut img, opt + 112 + 12, IMPORT_DESCRIPTOR_SIZE as u32);

        // Descriptor 0: kernel32.dll -> Sleep
        put_u32(&mut img, desc0, 0x400); // ILT
        put_u32(&mut img, desc0 + 12, 0x500); // Name
        put_u32(&mut img, desc0 + 16, 0x600); // IAT
        put_bytes(&mut img, 0x500, b"kernel32.dll\0");
        put_u64(&mut img, 0x400, 0x520);
        put_bytes(&mut img, 0x522, b"Sleep\0");

        // Descriptor 1: xgameruntime.dll -> [ordinal, GameInputCreate]
        put_u32(&mut img, desc1, 0x420); // ILT
        put_u32(&mut img, desc1 + 12, 0x540); // Name
        put_u32(&mut img, desc1 + 16, 0x620); // IAT
        put_bytes(&mut img, 0x540, b"xgameruntime.dll\0");
        put_u64(&mut img, 0x420, (1u64 << 63) | 42); // ordinal import
        put_u64(&mut img, 0x428, 0x560); // GameInputCreate
        put_bytes(&mut img, 0x562, b"GameInputCreate\0");

        img
    }

    #[test]
    fn finds_gameinput_create_in_standard_and_neutered_pe() {
        let standard = synthetic_pe(false);
        assert_eq!(find_import_iat_rva(&standard, "GameInputCreate"), Some(0x628));
        assert_eq!(find_import_iat_rva(&standard, "Sleep"), Some(0x600));
        assert_eq!(find_import_iat_rva(&standard, "MissingSymbol"), None);

        let neutered = synthetic_pe(true);
        assert_eq!(find_import_iat_rva(&neutered, "GameInputCreate"), Some(0x628));
        assert_eq!(find_import_iat_rva(&neutered, "Sleep"), Some(0x600));
        assert_eq!(find_import_iat_rva(&neutered, "MissingSymbol"), None);
    }
}
