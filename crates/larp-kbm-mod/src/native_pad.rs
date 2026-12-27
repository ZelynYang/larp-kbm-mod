//! Tequila Native `update_pad` (`0x7A_4150`) wrapper hook.
//!
//! Unlike Classic Larp / Vodka, Tequila Native replaces the title's own engine
//! pad-update function (`0x7A_4150`) directly and bypasses `GameInput.dll`.
//! Wrapping `0x7A_4150` lets Tequila Native keep handling physical controllers,
//! rumble, haptics, and `has_pad`, while overwriting the engine's pad sticks,
//! triggers, and buttons with our direct-action `PuzzleStick` /
//! `mouse_left_stick` / `direct_pad` state—eliminating stick minigame drift and
//! keeping live DLL hot-reload 100% functional without restarting the game.

#[cfg(windows)]
use std::sync::Mutex;
#[cfg(windows)]
use std::sync::atomic::{AtomicUsize, Ordering};

/// Retail build 1.0.2.1 engine pad-update RVA replaced by Tequila Native.
const UPDATE_PAD_RVA: usize = 0x007a_4150;
/// Original first 6 bytes of `0x7A_4150` in the unpatched retail image.
const UPDATE_PAD_ORIG_PREFIX: [u8; 6] = [0x41, 0x57, 0x41, 0x56, 0x41, 0x55];

/// Retail build 1.0.2.1 engine keyboard-read RVA replaced by Tequila Native.
#[cfg(windows)]
const READ_KEYBOARDS_RVA: usize = 0x043a_1c30;
/// Original first 6 bytes of `0x43A_1C30` in the unpatched retail image.
#[cfg(windows)]
const READ_KEYBOARDS_ORIG_PREFIX: [u8; 6] = [0x41, 0x57, 0x41, 0x56, 0x41, 0x55];
/// Engine double-buffered 256-byte keyboard tables and active index (`engine.rs`).
#[cfg(windows)]
const KEY_TABLES: usize = 0x09ab_17e8;
#[cfg(windows)]
const KEY_TABLE: usize = 0x09ab_1ae8;

/// Engine helper RVAs used by `tequila-input/src/engine.rs::update_pad`.
#[cfg(windows)]
const PAD_SET_BUTTON: usize = 0x0439_eeb0;
#[cfg(windows)]
const PAD_SET_TRIGGER: usize = 0x0439_eef0;
#[cfg(windows)]
const PAD_SET_LEFT_STICK: usize = 0x001f_ec90;
#[cfg(windows)]
const PAD_SET_RIGHT_STICK: usize = 0x020c_d2b0;
#[cfg(windows)]
const PAD_SETTING: usize = 0x001f_ed20;

/// Engine pad object field offsets (`tequila-input/src/engine.rs::field`).
#[cfg(windows)]
mod field {
    pub const BUTTONS: usize = 0x30;
    pub const TRIGGER_PARTS: [[usize; 4]; 2] =
        [[0x270, 0x480, 0x398, 0x488], [0x304, 0x484, 0x42C, 0x48C]];
    pub const THERE: usize = 0x45C;
    pub const STICKS: usize = 0x498;
    pub const PRESSED: usize = 0x4A8;
}

/// Decodes a 5-byte relative `JMP` (`E9 rel32`) or 14-byte indirect absolute
/// `JMP [rip+0]` (`FF 25 00 00 00 00 addr64`) at `site`.
pub fn decode_jump_target(site: usize, bytes: &[u8]) -> Option<usize> {
    if bytes.len() >= 5 && bytes[0] == 0xE9 {
        let rel = i32::from_le_bytes([bytes[1], bytes[2], bytes[3], bytes[4]]) as isize;
        return Some(site.wrapping_add(5).wrapping_add(rel as usize));
    }
    if bytes.len() >= 14
        && bytes[0] == 0xFF
        && bytes[1] == 0x25
        && bytes[2..6] == [0, 0, 0, 0]
    {
        let addr = u64::from_le_bytes([
            bytes[6], bytes[7], bytes[8], bytes[9], bytes[10], bytes[11], bytes[12], bytes[13],
        ]);
        return Some(addr as usize);
    }
    None
}

/// Encodes a 14-byte `JMP QWORD PTR [RIP+0]; dq target`.
pub fn encode_abs_jump(target: usize) -> [u8; 14] {
    let mut out = [0u8; 14];
    out[0] = 0xFF;
    out[1] = 0x25;
    out[6..14].copy_from_slice(&(target as u64).to_le_bytes());
    out
}

#[cfg(windows)]
static TITLE_BASE: AtomicUsize = AtomicUsize::new(0);
#[cfg(windows)]
static HOST_UPDATE_PAD: AtomicUsize = AtomicUsize::new(0);
#[cfg(windows)]
static SAVED_PATCH: Mutex<Option<(usize, [u8; 14])>> = Mutex::new(None);
#[cfg(windows)]
static HOST_READ_KEYBOARDS: AtomicUsize = AtomicUsize::new(0);
#[cfg(windows)]
static SAVED_KB_PATCH: Mutex<Option<(usize, [u8; 14])>> = Mutex::new(None);

/// Returns true if Tequila Native has replaced `0x7A_4150` (`update_pad`)
/// with a jump hook.
///
/// # Safety
///
/// `base` must be the verified retail 1.0.2.1 title image base.
#[cfg(windows)]
pub unsafe fn is_tequila_native(base: usize) -> bool {
    let site = base + UPDATE_PAD_RVA;
    // SAFETY: `site` lies inside the mapped retail title image.
    let live = unsafe { std::slice::from_raw_parts(site as *const u8, 14) };
    !live.starts_with(&UPDATE_PAD_ORIG_PREFIX) && decode_jump_target(site, live).is_some()
}

/// If Tequila Native has replaced `0x7A_4150` (`update_pad`), wraps it so our
/// direct-action pad & stick minigames drive the engine pad directly.
///
/// # Safety
///
/// `base` must be the verified retail 1.0.2.1 title image base.
#[cfg(windows)]
pub unsafe fn install(base: usize) -> bool {
    let site = base + UPDATE_PAD_RVA;
    // SAFETY: `site` lies inside the mapped retail title image.
    let live = unsafe { std::slice::from_raw_parts(site as *const u8, 14) };
    if live.starts_with(&UPDATE_PAD_ORIG_PREFIX) {
        // Not Tequila Native (Classic Larp / Vodka uses GameInput.dll instead).
        return false;
    }
    let Some(host_target) = decode_jump_target(site, live) else {
        eprintln!("[larp-kbm-mod] native_pad: unrecognized prologue at {site:#x}");
        return false;
    };
    let ours = wrapped_update_pad as *const () as usize;
    if host_target == ours {
        return true;
    }

    let mut saved = [0u8; 14];
    saved.copy_from_slice(live);
    TITLE_BASE.store(base, Ordering::Release);
    HOST_UPDATE_PAD.store(host_target, Ordering::Release);
    *SAVED_PATCH.lock().unwrap_or_else(|e| e.into_inner()) = Some((site, saved));

    let patch = encode_abs_jump(ours);
    if !write_exec_bytes(site as *mut u8, &patch) {
        HOST_UPDATE_PAD.store(0, Ordering::Release);
        *SAVED_PATCH.lock().unwrap_or_else(|e| e.into_inner()) = None;
        return false;
    }
    eprintln!(
        "[larp-kbm-mod] native_pad: wrapped Tequila Native update_pad at {site:#x} (host {host_target:#x})"
    );

    // Also wrap `read_keyboards` (`0x43A_1C30`) so Tequila Native still runs
    // `frame::next()` for physical pads/haptics/rumble, while keeping the
    // title's raw keyboard table empty in direct-action mode (matching Classic
    // Larp's `if direct { Vec::new() }`).
    let kb_site = base + READ_KEYBOARDS_RVA;
    // SAFETY: `kb_site` lies inside the mapped retail title image.
    let kb_live = unsafe { std::slice::from_raw_parts(kb_site as *const u8, 14) };
    if !kb_live.starts_with(&READ_KEYBOARDS_ORIG_PREFIX)
        && let Some(kb_host) = decode_jump_target(kb_site, kb_live)
    {
        let kb_ours = wrapped_read_keyboards as *const () as usize;
        if kb_host != kb_ours {
            let mut kb_saved = [0u8; 14];
            kb_saved.copy_from_slice(kb_live);
            HOST_READ_KEYBOARDS.store(kb_host, Ordering::Release);
            *SAVED_KB_PATCH.lock().unwrap_or_else(|e| e.into_inner()) = Some((kb_site, kb_saved));
            let kb_patch = encode_abs_jump(kb_ours);
            if !write_exec_bytes(kb_site as *mut u8, &kb_patch) {
                HOST_READ_KEYBOARDS.store(0, Ordering::Release);
                *SAVED_KB_PATCH.lock().unwrap_or_else(|e| e.into_inner()) = None;
            }
        }
    }
    true
}

/// Restores Tequila Native's original `0x7A_4150` and `0x43A_1C30` jump bytes
/// on hot-reload teardown.
#[cfg(windows)]
pub fn uninstall() {
    HOST_UPDATE_PAD.store(0, Ordering::Release);
    if let Some((site, bytes)) = SAVED_PATCH.lock().unwrap_or_else(|e| e.into_inner()).take() {
        let _ = write_exec_bytes(site as *mut u8, &bytes);
    }
    HOST_READ_KEYBOARDS.store(0, Ordering::Release);
    if let Some((site, bytes)) = SAVED_KB_PATCH.lock().unwrap_or_else(|e| e.into_inner()).take() {
        let _ = write_exec_bytes(site as *mut u8, &bytes);
    }
}

#[cfg(windows)]
unsafe extern "system" fn wrapped_read_keyboards() {
    let host = HOST_READ_KEYBOARDS.load(Ordering::Acquire);
    if host != 0 {
        // SAFETY: `host` is Tequila Native's `read_keyboards` function.
        let orig: unsafe extern "system" fn() = unsafe { std::mem::transmute(host) };
        unsafe { orig() };
    }
    let base = TITLE_BASE.load(Ordering::Acquire);
    if base == 0 || !larp_hle::modules::gameinput::native_direct_kbm_active() {
        return;
    }
    // Clear the title's double-buffered keyboard table so raw keys never
    // double-trigger alongside direct-action hooks (matches `gameinput.rs`).
    // SAFETY: on the engine's single keyboard thread, same protocol as `engine.rs::put_keys`.
    unsafe {
        let holds = std::sync::atomic::AtomicU32::from_ptr((base + KEY_TABLE) as *mut u32);
        let next = (holds.load(Ordering::Relaxed) ^ 1) & 1;
        let table = ((base + KEY_TABLES) as *mut [u8; 256]).add(next as usize);
        table.write([0u8; 256]);
        holds.store(next, Ordering::Release);
    }
}

#[cfg(windows)]
unsafe extern "system" fn wrapped_update_pad(pad: *mut u8) {
    let host = HOST_UPDATE_PAD.load(Ordering::Acquire);
    if host != 0 {
        // SAFETY: `host` is Tequila Native's `update_pad` function.
        let orig: unsafe extern "system" fn(*mut u8) = unsafe { std::mem::transmute(host) };
        unsafe { orig(pad) };
    }
    let base = TITLE_BASE.load(Ordering::Acquire);
    if base == 0 || pad.is_null() {
        return;
    }
    // Only apply direct-action pad state to the active engine pad (`THERE == 1`).
    // SAFETY: `pad` is one of the engine's four pad objects.
    let there = unsafe { pad.add(field::THERE).read() };
    if there != 1 {
        return;
    }
    let _ = std::panic::catch_unwind(|| {
        let Some(overlay) = larp_hle::modules::gameinput::sample_native_direct_pad() else {
            return;
        };
        // SAFETY: `pad` is a live engine pad object on the engine's pad thread.
        unsafe { apply_overlay(base, pad, overlay) };
    });
}

#[cfg(windows)]
unsafe fn apply_overlay(
    base: usize,
    pad: *mut u8,
    overlay: larp_hle::modules::gameinput::NativeDirectPad,
) {
    // Exact `larp_hle::modules::gameinput` button bit values (`gameinput.rs:486-499`,
    // matching `tequila-input/src/pad.rs:9-22` and `engine.rs::BUTTONS`).
    const GAMEINPUT_BUTTONS: [(u32, u32); 14] = [
        (2, 0x0400),  // LEFT_SHOULDER
        (3, 0x0800),  // RIGHT_SHOULDER
        (4, 0x0020),  // Y
        (5, 0x0008),  // B
        (6, 0x0004),  // A
        (7, 0x0010),  // X
        (8, 0x0002),  // VIEW
        (9, 0x1000),  // LEFT_STICK
        (10, 0x2000), // RIGHT_STICK
        (11, 0x0001), // MENU
        (12, 0x0040), // UP
        (13, 0x0200), // RIGHT
        (14, 0x0080), // DOWN
        (15, 0x0100), // LEFT
    ];

    // SAFETY: all helper addresses are verified retail 1.0.2.1 engine functions.
    unsafe {
        let set_button: unsafe extern "system" fn(*mut u8, u32, u32) =
            std::mem::transmute(base + PAD_SET_BUTTON);
        let set_trigger: unsafe extern "system" fn(*mut u8, u32, f32, f32, f32) =
            std::mem::transmute(base + PAD_SET_TRIGGER);
        let set_left_stick: unsafe extern "system" fn(*mut u8, f32, f32) =
            std::mem::transmute(base + PAD_SET_LEFT_STICK);
        let set_right_stick: unsafe extern "system" fn(*mut u8, f32, f32) =
            std::mem::transmute(base + PAD_SET_RIGHT_STICK);
        let pad_setting: unsafe extern "system" fn(f32, f32) -> f32 =
            std::mem::transmute(base + PAD_SETTING);

        // Replace all 14 buttons, both triggers, and both sticks cleanly so
        // Tequila Native's older `bindings.ini` KBM mapping never leaks through
        // or fights our direct-action KBM bindings and stick minigames.
        for (number, bit) in GAMEINPUT_BUTTONS {
            set_button(pad, number, overlay.buttons & bit);
        }
        let pressed = pad.add(field::PRESSED).cast::<u32>().read();
        pad.add(field::BUTTONS).cast::<u32>().write(pressed);

        let level = |off: usize| pad.add(off).cast::<f32>().read();
        for (number, pull) in [overlay.left_trigger, overlay.right_trigger]
            .into_iter()
            .enumerate()
        {
            let [rest, rest_over, end, end_over] = field::TRIGGER_PARTS[number].map(level);
            let (rest, end) = (pad_setting(rest, rest_over), pad_setting(end, end_over));
            set_trigger(pad, number as u32, pull, rest, end);
        }

        // Engine stick Y is inverted relative to GameInput Y (`[lx, -ly, rx, -ry]`).
        let sticks = [
            overlay.left_x,
            -overlay.left_y,
            overlay.right_x,
            -overlay.right_y,
        ];
        pad.add(field::STICKS)
            .cast::<[f32; 4]>()
            .write_unaligned(sticks);
        set_left_stick(pad, sticks[0], sticks[1]);
        set_right_stick(pad, sticks[2], sticks[3]);
    }
}

#[cfg(windows)]
fn write_exec_bytes(dst: *mut u8, src: &[u8]) -> bool {
    use windows_sys::Win32::System::Diagnostics::Debug::FlushInstructionCache;
    use windows_sys::Win32::System::Memory::{PAGE_EXECUTE_READWRITE, VirtualProtect};
    use windows_sys::Win32::System::Threading::GetCurrentProcess;

    let mut old = 0u32;
    // SAFETY: `dst..dst+src.len()` is inside the mapped title code section.
    let ok = unsafe { VirtualProtect(dst.cast(), src.len(), PAGE_EXECUTE_READWRITE, &mut old) };
    if ok == 0 {
        return false;
    }
    // SAFETY: page is RWX and non-overlapping with `src`.
    unsafe { std::ptr::copy_nonoverlapping(src.as_ptr(), dst, src.len()) };
    let mut ignored = 0u32;
    // SAFETY: restore previous page protection.
    let _ = unsafe { VirtualProtect(dst.cast(), src.len(), old, &mut ignored) };
    // SAFETY: flush icache for patched jump bytes.
    let _ = unsafe { FlushInstructionCache(GetCurrentProcess(), dst.cast(), src.len()) };
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_rel32_and_abs64_jumps() {
        let mut rel = [0u8; 14];
        rel[0] = 0xE9;
        rel[1..5].copy_from_slice(&0x1234i32.to_le_bytes());
        assert_eq!(decode_jump_target(0x1_407A_4150, &rel), Some(0x1_407A_5389));

        let abs = encode_abs_jump(0x7FF8_1234_5678);
        assert_eq!(decode_jump_target(0x1_407A_4150, &abs), Some(0x7FF8_1234_5678));
    }
}
