//! Title image discovery and conflicting host-hook restoration (build 1.0.2.1).
//!
//! Third-party launchers built on Larp (such as Tequila) load deferred mods
//! after installing their own older `mouselook`, `native_actions`, `vehicle`,
//! and `prompts` hooks. Reading the original bytes straight from the mapped
//! title PE on disk restores those sites cleanly before our direct-action KBM
//! hooks are placed.

#[cfg(windows)]
use std::path::PathBuf;

#[cfg(windows)]
use larp_pe::ImageInfo;
#[cfg(windows)]
use windows_sys::Win32::Foundation::HMODULE;

/// BLAKE3 hash of the supported retail build (1.0.2.1).
pub const RETAIL_BUILD_HASH: &str =
    "b99f876b74d4a77f03af5f878223b27bd647b5c35a79d5decd9f716504239e93";

/// Direct-action update call site (`0x041c_b928 -> 0x041c_b9e0`).
pub const UPDATE_CALL_RVA: usize = 0x041c_b928;
const UPDATE_CALL_BYTES: [u8; 5] = [0xE8, 0xB3, 0x00, 0x00, 0x00];

/// Scene-context call site (`0x019c_fab2 -> 0x041c_a020`).
const SCENE_CTX_CALL_RVA: usize = 0x019c_fab2;
const SCENE_CTX_CALL_BYTES: [u8; 5] = [0xE8, 0x69, 0xA5, 0x7F, 0x02];

/// Minimum image size of the title executable (112 MiB; retail build is ~180 MiB).
#[cfg(windows)]
const MIN_TITLE_IMAGE_SIZE: usize = 0x0700_0000;

/// Code RVAs that Tequila or Vodka's older input/mouselook/vehicle hooks may
/// patch before deferred mods load.
const CONFLICTING_CODE_SITES: &[(usize, usize)] = &[
    (0x041c_b928, 5), // gameinput::actions UPDATE_CALL
    (0x019c_fab2, 5), // gameinput::actions scene-context call
    (0x0223_2ff0, 16), // native_actions INPUT_UPDATE
    (0x006a_ebb1, 5),  // gameinput::connection SELECT_CALL
    (0x00e4_e3d0, 16), // mouselook / mousehook LOOK_PULL
    (0x0232_2ea0, 16), // mapmouse MAP_UPDATE_ENTRY
    (0x0232_2ec3, 5),  // mapmouse MAP_GET_CAM_SITE
    (0x0232_3392, 5),  // mapmouse MAP_CENTER_CURSOR_SITE
    (0x0232_3df0, 16), // mapmouse MAP_BIND_INPUT
    (0x0232_2a20, 16), // mapmouse MAP_UNBIND_INPUT
    (0x0232_2dc0, 16), // mapmouse MAP_DTOR_ENTRY
    (0x0232_470f, 5),  // mapmouse MAP_SET_CURSOR_X_SITE
    (0x0059_2e7e, 5),  // mapmouse UI_BIND_FLOAT_SITE
    (0x007c_5ee1, 5),  // vehicle AUTO_CENTER_CALL_SITE
];

/// Retail build 1.0.2.1 original bytes for hook sites that rebuilt native
/// launchers (such as LarpMoreBetter) statically bake detours into on disk.
#[cfg(feature = "host-lmb")]
const RETAIL_ORIGINAL_SITES: &[(usize, &[u8])] = &[
    (0x00e4_e3d0, &[0x41, 0x57, 0x41, 0x56, 0x56]), // mousehook LOOK_PULL
    (0x0232_2ea0, &[0x41, 0x57, 0x41, 0x56, 0x41]), // mapmouse MAP_UPDATE_ENTRY
    (0x0232_2ec3, &[0xE8, 0x58, 0x11, 0x00, 0x00]), // mapmouse MAP_GET_CAM_SITE -> 0x0232_4020
    (0x0232_3392, &[0xE8, 0x39, 0x13, 0x00, 0x00]), // mapmouse MAP_CENTER_CURSOR_SITE -> 0x0232_46d0
    (0x0232_3df0, &[0x56, 0x57, 0x53, 0x48, 0x83]), // mapmouse MAP_BIND_INPUT
    (0x0232_2a20, &[0x56, 0x48, 0x83, 0xec, 0x20]), // mapmouse MAP_UNBIND_INPUT
    (0x0232_2dc0, &[0x56, 0x57, 0x48, 0x83, 0xec]), // mapmouse MAP_DTOR_ENTRY
    (0x0232_470f, &[0xE8, 0x9C, 0x00, 0x00, 0x00]), // mapmouse MAP_SET_CURSOR_X_SITE -> 0x0232_47b0
    (0x0059_2e7e, &[0xE8, 0x2D, 0xB0, 0x49, 0x00]), // mapmouse UI_BIND_FLOAT_SITE -> 0x00a2_deb0
    (0x007c_5ee1, &[0xE8, 0x1A, 0x3A, 0x3A, 0x00]), // vehicle AUTO_CENTER_CALL_SITE -> 0x00b6_9900
];

/// A discovered, verified mapped title image in the current process.
#[cfg(windows)]
pub struct TitleImage {
    pub module: HMODULE,
    pub base: usize,
    pub size: usize,
    pub path: PathBuf,
    pub pe_bytes: Vec<u8>,
    pub info: ImageInfo,
}

/// Verifies that raw PE file bytes contain the build 1.0.2.1 call signatures.
pub fn matches_retail_build_bytes(pe_bytes: &[u8], info: &larp_pe::ImageInfo) -> bool {
    let check = |rva: usize, expected: &[u8]| -> bool {
        let Some(off) = info.rva_to_file_offset(rva as u32) else {
            return false;
        };
        let off = off as usize;
        pe_bytes.get(off..off + expected.len()) == Some(expected)
    };
    check(UPDATE_CALL_RVA, &UPDATE_CALL_BYTES) && check(SCENE_CTX_CALL_RVA, &SCENE_CTX_CALL_BYTES)
}

/// Checks whether the title image is already mapped in the current process
/// (fast check safe to call during `DllMain` without reading disk files).
#[cfg(windows)]
pub fn is_title_mapped(self_module: HMODULE) -> bool {
    use windows_sys::Win32::System::ProcessStatus::{
        K32EnumProcessModules, K32GetModuleInformation, MODULEINFO,
    };
    use windows_sys::Win32::System::Threading::GetCurrentProcess;

    // SAFETY: pseudo-handle for current process.
    let process = unsafe { GetCurrentProcess() };
    let mut modules: [HMODULE; 256] = [std::ptr::null_mut(); 256];
    let mut needed = 0u32;
    // SAFETY: valid buffer and size in bytes.
    let ok = unsafe {
        K32EnumProcessModules(
            process,
            modules.as_mut_ptr(),
            std::mem::size_of_val(&modules) as u32,
            &mut needed,
        )
    };
    if ok == 0 {
        return false;
    }
    let count = (needed as usize / std::mem::size_of::<HMODULE>()).min(modules.len());
    for &module in &modules[..count] {
        if module.is_null() || module == self_module {
            continue;
        }
        let mut info: MODULEINFO = unsafe { std::mem::zeroed() };
        // SAFETY: valid module handle from K32EnumProcessModules.
        let got = unsafe {
            K32GetModuleInformation(
                process,
                module,
                &mut info,
                std::mem::size_of::<MODULEINFO>() as u32,
            )
        };
        if got != 0 && info.SizeOfImage as usize >= MIN_TITLE_IMAGE_SIZE {
            return true;
        }
    }
    false
}

/// Scans the current process for the mapped retail title image.
#[cfg(windows)]
pub fn find_title_module(self_module: HMODULE) -> Option<TitleImage> {
    use std::ffi::OsString;
    use std::os::windows::ffi::OsStringExt;

    use windows_sys::Win32::System::LibraryLoader::GetModuleFileNameW;
    use windows_sys::Win32::System::ProcessStatus::{
        K32EnumProcessModules, K32GetModuleInformation, MODULEINFO,
    };
    use windows_sys::Win32::System::Threading::GetCurrentProcess;

    // SAFETY: pseudo-handle for current process.
    let process = unsafe { GetCurrentProcess() };
    let mut modules = vec![std::ptr::null_mut(); 512];
    let mut needed = 0u32;
    // SAFETY: valid buffer and size.
    let ok = unsafe {
        K32EnumProcessModules(
            process,
            modules.as_mut_ptr(),
            (modules.len() * std::mem::size_of::<HMODULE>()) as u32,
            &mut needed,
        )
    };
    if ok == 0 {
        return find_cnf_title();
    }
    let count = (needed as usize / std::mem::size_of::<HMODULE>()).min(modules.len());
    for &module in &modules[..count] {
        if module.is_null() || module == self_module {
            continue;
        }
        let mut mod_info: MODULEINFO = unsafe { std::mem::zeroed() };
        // SAFETY: valid module handle from K32EnumProcessModules.
        let got = unsafe {
            K32GetModuleInformation(
                process,
                module,
                &mut mod_info,
                std::mem::size_of::<MODULEINFO>() as u32,
            )
        };
        if got == 0 || (mod_info.SizeOfImage as usize) < MIN_TITLE_IMAGE_SIZE {
            continue;
        }
        let mut wide = vec![0u16; 4096];
        // SAFETY: valid module handle and writable UTF-16 buffer.
        let len = unsafe { GetModuleFileNameW(module, wide.as_mut_ptr(), wide.len() as u32) };
        if len == 0 || len as usize >= wide.len() {
            continue;
        }
        let path = PathBuf::from(OsString::from_wide(&wide[..len as usize]));
        let Ok(pe_bytes) = std::fs::read(&path) else {
            continue;
        };
        let parsed = {
            #[cfg(feature = "host-lmb")]
            {
                ImageInfo::parse(&pe_bytes).or_else(|_| ImageInfo::parse_without_imports(&pe_bytes))
            }
            #[cfg(not(feature = "host-lmb"))]
            {
                ImageInfo::parse(&pe_bytes)
            }
        };
        let Ok(info) = parsed else {
            continue;
        };
        if !matches_retail_build_bytes(&pe_bytes, &info) {
            continue;
        }
        return Some(TitleImage {
            module,
            base: mod_info.lpBaseOfDll as usize,
            size: mod_info.SizeOfImage as usize,
            path,
            pe_bytes,
            info,
        });
    }
    find_cnf_title()
}

#[cfg(all(windows, not(feature = "host-cnf")))]
fn find_cnf_title() -> Option<TitleImage> {
    None
}

/// Discovers the manually-mapped title image placed by `cnf.exe` at its linked
/// preferred base `0x140000000` (not registered in `K32EnumProcessModules`).
#[cfg(all(windows, feature = "host-cnf"))]
fn find_cnf_title() -> Option<TitleImage> {
    use std::ffi::c_void;
    use std::sync::OnceLock;

    use windows_sys::Win32::System::Memory::{
        MEM_COMMIT, MEMORY_BASIC_INFORMATION, PAGE_GUARD, PAGE_NOACCESS, VirtualQuery,
    };

    const CNF_TITLE_BASE: usize = 0x1_4000_0000;

    fn is_readable(addr: usize, len: usize) -> bool {
        let mut mbi: MEMORY_BASIC_INFORMATION = unsafe { std::mem::zeroed() };
        // SAFETY: querying memory protection at a candidate title address.
        let got = unsafe {
            VirtualQuery(
                addr as *const c_void,
                &mut mbi,
                std::mem::size_of::<MEMORY_BASIC_INFORMATION>(),
            )
        };
        if got == 0 || mbi.State != MEM_COMMIT {
            return false;
        }
        if (mbi.Protect & (PAGE_NOACCESS | PAGE_GUARD)) != 0 || mbi.Protect == 0 {
            return false;
        }
        let region_end = (mbi.BaseAddress as usize).saturating_add(mbi.RegionSize);
        addr.saturating_add(len) <= region_end
    }

    if !is_readable(CNF_TITLE_BASE, 0x1000)
        || !is_readable(CNF_TITLE_BASE + UPDATE_CALL_RVA, UPDATE_CALL_BYTES.len())
        || !is_readable(CNF_TITLE_BASE + SCENE_CTX_CALL_RVA, SCENE_CTX_CALL_BYTES.len())
    {
        return None;
    }

    // SAFETY: both addresses were verified committed and readable above.
    let update_live = unsafe {
        std::slice::from_raw_parts(
            (CNF_TITLE_BASE + UPDATE_CALL_RVA) as *const u8,
            UPDATE_CALL_BYTES.len(),
        )
    };
    let scene_live = unsafe {
        std::slice::from_raw_parts(
            (CNF_TITLE_BASE + SCENE_CTX_CALL_RVA) as *const u8,
            SCENE_CTX_CALL_BYTES.len(),
        )
    };
    if update_live != UPDATE_CALL_BYTES || scene_live != SCENE_CTX_CALL_BYTES {
        return None;
    }

    static CACHED_PE: OnceLock<Option<(PathBuf, Vec<u8>, ImageInfo)>> = OnceLock::new();
    let cached = CACHED_PE.get_or_init(|| {
        let mut candidates = Vec::new();
        if let Some(arg1) = std::env::args_os().nth(1) {
            candidates.push(PathBuf::from(arg1));
        }
        if let Ok(local) = std::env::var("LOCALAPPDATA")
            && let Ok(text) = std::fs::read_to_string(PathBuf::from(local).join("cnf").join("game.txt"))
        {
            let trimmed = text.trim();
            if !trimmed.is_empty() {
                candidates.push(PathBuf::from(trimmed));
            }
        }
        for path in candidates {
            let Ok(pe_bytes) = std::fs::read(&path) else {
                continue;
            };
            let Ok(info) = ImageInfo::parse(&pe_bytes) else {
                continue;
            };
            if matches_retail_build_bytes(&pe_bytes, &info) {
                return Some((path, pe_bytes, info));
            }
        }
        None
    });

    let (path, pe_bytes, info) = cached.as_ref()?;
    Some(TitleImage {
        module: CNF_TITLE_BASE as HMODULE,
        base: CNF_TITLE_BASE,
        size: info.size_of_image as usize,
        path: path.clone(),
        pe_bytes: pe_bytes.clone(),
        info: info.clone(),
    })
}


/// Returns true if the host launcher already patched `UPDATE_CALL_RVA` (meaning
/// built-in direct-action KBM is already active in this process).
#[cfg(windows)]
pub fn host_already_hooked_direct_actions(title: &TitleImage) -> bool {
    let live = (title.base + UPDATE_CALL_RVA) as *const u8;
    // SAFETY: `UPDATE_CALL_RVA` was verified to lie in the mapped title image.
    let bytes = unsafe { std::slice::from_raw_parts(live, UPDATE_CALL_BYTES.len()) };
    bytes != UPDATE_CALL_BYTES
}

/// Restores only the non-prompt conflicting code sites (leaving early-installed
/// prompt hooks intact on Tequila Native cold start).
#[cfg(windows)]
pub fn restore_conflicting_non_prompt_hooks(title: &TitleImage) -> usize {
    let mut restored = 0usize;
    for &(rva, len) in CONFLICTING_CODE_SITES {
        if restore_code_site(title, rva, len) {
            restored += 1;
        }
    }
    #[cfg(feature = "host-lmb")]
    for &(rva, retail) in RETAIL_ORIGINAL_SITES {
        if restore_retail_bytes(title, rva, retail) {
            restored += 1;
        }
    }
    restored
}

/// Restores any hook sites previously patched by an older host launcher
/// (Tequila/Vodka `mouselook`, `native_actions`, `vehicle`, `prompts`) back to
/// the original bytes from the title PE on disk so our hooks install cleanly.
#[cfg(windows)]
pub fn restore_conflicting_hooks(title: &TitleImage) -> usize {
    let mut restored = restore_conflicting_non_prompt_hooks(title);

    let key_prompts = larp_game::KNOWN_BUILDS[0].key_prompts;
    #[cfg(feature = "host-lmb")]
    if restore_retail_bytes(
        title,
        key_prompts.class_lookup.0 as usize,
        key_prompts.class_lookup_entry,
    ) {
        restored += 1;
    }
    #[cfg(not(feature = "host-lmb"))]
    if restore_code_site(
        title,
        key_prompts.class_lookup.0 as usize,
        key_prompts.class_lookup_entry.len(),
    ) {
        restored += 1;
    }
    if restore_pointer_slot(title, key_prompts.movie_address_builder.0 as usize) {
        restored += 1;
    }
    if restore_pointer_slot(title, key_prompts.input_resolver.0 as usize) {
        restored += 1;
    }

    restored
}

/// Restores all code sites patched by this mod (direct-action hooks, camera,
/// map mouse, vehicle, and reloadable prompt hooks) back to the original PE
/// bytes so a newer revision can hot-reload cleanly.
///
/// Intentionally leaves `movie_address_builder` pointing at the initial
/// revision (kept mapped via `tequila_mod_keep_mapped`), which owns the
/// boot-time `Request::HandedOver` `input_icons.gfx` cache so every Scaleform
/// VM (including all TV console games) keeps receiving rewritten keycap SWFs
/// across unlimited hot-reloads.
#[cfg(all(windows, feature = "host-tequila"))]
pub fn restore_all_mod_hooks(title: &TitleImage) -> usize {
    let mut restored = 0usize;
    if write_if_different((title.base + UPDATE_CALL_RVA) as *mut u8, &UPDATE_CALL_BYTES) {
        restored += 1;
    }
    if write_if_different((title.base + SCENE_CTX_CALL_RVA) as *mut u8, &SCENE_CTX_CALL_BYTES) {
        restored += 1;
    }
    restored += restore_conflicting_non_prompt_hooks(title);
    let key_prompts = larp_game::KNOWN_BUILDS[0].key_prompts;
    #[cfg(feature = "host-lmb")]
    if restore_retail_bytes(
        title,
        key_prompts.class_lookup.0 as usize,
        key_prompts.class_lookup_entry,
    ) {
        restored += 1;
    }
    #[cfg(not(feature = "host-lmb"))]
    if restore_code_site(
        title,
        key_prompts.class_lookup.0 as usize,
        key_prompts.class_lookup_entry.len(),
    ) {
        restored += 1;
    }
    if restore_pointer_slot(title, key_prompts.input_resolver.0 as usize) {
        restored += 1;
    }
    restored
}

#[cfg(all(windows, feature = "host-tequila"))]
fn write_if_different(live_ptr: *mut u8, orig: &[u8]) -> bool {
    // SAFETY: verified RVA inside the mapped title image.
    let live = unsafe { std::slice::from_raw_parts(live_ptr, orig.len()) };
    if live == orig {
        return false;
    }
    write_executable_bytes(live_ptr, orig)
}

#[cfg(windows)]
fn restore_code_site(title: &TitleImage, rva: usize, len: usize) -> bool {
    let Some(file_off) = title.info.rva_to_file_offset(rva as u32) else {
        return false;
    };
    let file_off = file_off as usize;
    let Some(orig) = title.pe_bytes.get(file_off..file_off + len) else {
        return false;
    };
    let live_ptr = (title.base + rva) as *mut u8;
    // SAFETY: verified RVA inside the mapped title image.
    let live = unsafe { std::slice::from_raw_parts(live_ptr, len) };
    if live == orig {
        return false;
    }
    write_executable_bytes(live_ptr, orig)
}

#[cfg(all(windows, feature = "host-lmb"))]
fn restore_retail_bytes(title: &TitleImage, rva: usize, retail: &[u8]) -> bool {
    if rva + retail.len() > title.size {
        return false;
    }
    let live_ptr = (title.base + rva) as *mut u8;
    // SAFETY: verified RVA inside the mapped retail 1.0.2.1 title image.
    let live = unsafe { std::slice::from_raw_parts(live_ptr, retail.len()) };
    if live == retail {
        return false;
    }
    write_executable_bytes(live_ptr, retail)
}

#[cfg(windows)]
fn restore_pointer_slot(title: &TitleImage, rva: usize) -> bool {
    let Some(file_off) = title.info.rva_to_file_offset(rva as u32) else {
        return false;
    };
    let file_off = file_off as usize;
    let Some(raw) = title.pe_bytes.get(file_off..file_off + 8) else {
        return false;
    };
    let orig_va = u64::from_le_bytes([
        raw[0], raw[1], raw[2], raw[3], raw[4], raw[5], raw[6], raw[7],
    ]);
    let relocated = relocate_pointer(orig_va, title.info.image_base, title.base);
    let live_ptr = (title.base + rva) as *mut usize;
    // SAFETY: verified pointer slot inside the mapped title image.
    let current = unsafe { std::ptr::read_volatile(live_ptr) };
    if current == relocated {
        return false;
    }
    let bytes = relocated.to_le_bytes();
    write_executable_bytes(live_ptr.cast::<u8>(), &bytes)
}

/// Applies PE base relocation delta (`base - preferred_base`) to a 64-bit VA.
pub fn relocate_pointer(va: u64, preferred_base: u64, actual_base: usize) -> usize {
    let delta = (actual_base as u64).wrapping_sub(preferred_base);
    va.wrapping_add(delta) as usize
}

#[cfg(windows)]
fn write_executable_bytes(dst: *mut u8, src: &[u8]) -> bool {
    use windows_sys::Win32::System::Diagnostics::Debug::FlushInstructionCache;
    use windows_sys::Win32::System::Memory::{PAGE_EXECUTE_READWRITE, VirtualProtect};
    use windows_sys::Win32::System::Threading::GetCurrentProcess;

    let mut old_protect = 0u32;
    // SAFETY: `dst..dst+src.len()` lies inside the mapped title image.
    let ok = unsafe {
        VirtualProtect(
            dst.cast(),
            src.len(),
            PAGE_EXECUTE_READWRITE,
            &mut old_protect,
        )
    };
    if ok == 0 {
        return false;
    }
    // SAFETY: `dst` is writable for `src.len()` bytes; non-overlapping with `src`.
    unsafe { std::ptr::copy_nonoverlapping(src.as_ptr(), dst, src.len()) };
    let mut ignored = 0u32;
    // SAFETY: restoring original page protection.
    let _ = unsafe { VirtualProtect(dst.cast(), src.len(), old_protect, &mut ignored) };
    // SAFETY: flush icache for the restored code bytes.
    let _ = unsafe { FlushInstructionCache(GetCurrentProcess(), dst.cast(), src.len()) };
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn relocates_pointer_across_positive_and_negative_deltas() {
        assert_eq!(
            relocate_pointer(0x1_4000_1234, 0x1_4000_0000, 0x7FF6_0000_0000),
            0x7FF6_0000_1234
        );
        assert_eq!(
            relocate_pointer(0x1_4000_1234, 0x1_4000_0000, 0x0000_8000_0000),
            0x0000_8000_1234
        );
    }
}
