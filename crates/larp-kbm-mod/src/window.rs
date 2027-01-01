//! Game window discovery and `WNDPROC` subclassing.
//!
//! Subclasses the host launcher's presentation window so raw mouse (`WM_INPUT`),
//! mouse clicks/motion/wheel, and keyboard/focus events flow into our
//! `larp_hle::modules::gameinput::mouse::handle_window_message` without
//! fighting the host's own older mouse-capture handler, while forwarding window
//! lifecycle, `Alt+Enter`, and overlay keys (`F10`/`F3`/`F1`) to the host.

#[cfg(windows)]
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicUsize, Ordering};
#[cfg(windows)]
use std::time::Duration;

#[cfg(windows)]
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
#[cfg(windows)]
use windows_sys::Win32::UI::WindowsAndMessaging as wm;

#[cfg(windows)]
static SUBCLASSED_HWND: AtomicUsize = AtomicUsize::new(0);
#[cfg(windows)]
static ORIGINAL_WNDPROC: AtomicIsize = AtomicIsize::new(0);
#[cfg(windows)]
static STOP_WATCH: AtomicBool = AtomicBool::new(false);
#[cfg(windows)]
static HOST_F10_OPEN: AtomicBool = AtomicBool::new(false);
#[cfg(all(windows, feature = "host-lmb"))]
static HOST_OVERLAY_MANAGED: AtomicBool = AtomicBool::new(false);
#[cfg(windows)]
static RECAPTURE_PENDING: AtomicBool = AtomicBool::new(false);
#[cfg(windows)]
static VODKA_HOST: AtomicBool = AtomicBool::new(false);
#[cfg(windows)]
pub(crate) const RESUME_GAME_MOUSE: u32 = wm::WM_APP + 0x4b;

/// Whether the host launcher's F10 overlay is currently open.
#[cfg(windows)]
pub fn host_f10_open() -> bool {
    if VODKA_HOST.load(Ordering::Acquire) {
        larp_hle::modules::gameinput::mouse::external_menu_open()
    } else {
        HOST_F10_OPEN.load(Ordering::Acquire)
    }
}

#[cfg(all(windows, feature = "host-lmb"))]
pub(crate) fn set_host_overlay_state(open: bool) {
    HOST_OVERLAY_MANAGED.store(true, Ordering::Release);
    HOST_F10_OPEN.store(open, Ordering::Release);
}

#[cfg(windows)]
fn host_overlay_managed() -> bool {
    #[cfg(feature = "host-lmb")]
    {
        HOST_OVERLAY_MANAGED.load(Ordering::Acquire)
    }
    #[cfg(not(feature = "host-lmb"))]
    {
        false
    }
}

/// Returns whether `msg` is a mouse/cursor message that should not fall through
/// to the host launcher's older `mnk::window_message` handler.
pub fn is_mouse_message(msg: u32) -> bool {
    matches!(
        msg,
        0x00FF // WM_INPUT
            | 0x0020 // WM_SETCURSOR
            | 0x0200..=0x020E // WM_MOUSEFIRST..=WM_MOUSELAST (move, buttons, wheel, hwheel)
            | 0x0215 // WM_CAPTURECHANGED
    )
}

/// Polls for the game window and subclasses it (re-subclassing if recreated),
/// and syncs live sensitivity edits from host launcher configs when enabled.
#[cfg(windows)]
pub fn watch_loop(vodka_host: bool) {
    VODKA_HOST.store(vodka_host, Ordering::Release);
    #[cfg(feature = "host-vodka")]
    let mut had_settings_child = false;
    #[cfg(feature = "host-vodka")]
    let mut f5_down = false;
    #[cfg(feature = "host-lmb")]
    let lmb_toml = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.join("lmb.toml")));
    #[cfg(feature = "host-lmb")]
    let mut last_lmb_mtime: Option<std::time::SystemTime> = None;
    #[cfg(feature = "host-lmb")]
    let mut tick: u32 = 0;
    while !STOP_WATCH.load(Ordering::Acquire) {
        if SUBCLASSED_HWND.load(Ordering::Acquire) == 0
            && let Some(hwnd) = find_game_window()
        {
            install_subclass(hwnd);
        }
        #[cfg(feature = "host-vodka")]
        if vodka_host {
            let hwnd = SUBCLASSED_HWND.load(Ordering::Acquire) as HWND;
            let child = !hwnd.is_null() && vodka_settings_child(hwnd);
            if child {
                update_vodka_menu(hwnd, true);
                // SAFETY: read-only keyboard and foreground-window queries.
                let down = unsafe {
                    wm::GetForegroundWindow() == hwnd
                        && windows_sys::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState(0x74) < 0
                };
                if f5_down && !down && unsafe { wm::GetForegroundWindow() } == hwnd {
                    crate::ui::open(hwnd);
                }
                f5_down = down;
            } else {
                if had_settings_child && !hwnd.is_null() {
                    update_vodka_menu(hwnd, false);
                }
                f5_down = false;
            }
            had_settings_child = child;
        }
        #[cfg(feature = "host-lmb")]
        {
            if tick % 5 == 0
                && let Some(ref path) = lmb_toml
                && let Ok(meta) = std::fs::metadata(path)
                && let Ok(mtime) = meta.modified()
                && last_lmb_mtime != Some(mtime)
            {
                last_lmb_mtime = Some(mtime);
                if let Ok(text) = std::fs::read_to_string(path)
                    && let Some(sens) = parse_toml_sensitivity(&text)
                {
                    larp_hle::modules::gameinput::mouse::apply_external_sensitivity(sens);
                }
            }
            tick = tick.wrapping_add(1);
        }
        std::thread::sleep(Duration::from_millis(if vodka_host { 10 } else { 50 }));
    }
}

#[cfg(all(windows, feature = "host-vodka"))]
fn vodka_settings_child(hwnd: HWND) -> bool {
    const CLASS: &[u16] = &[
        86, 111, 100, 107, 97, 83, 101, 116, 116, 105, 110, 103, 115, 73, 110, 112, 117, 116, 0,
    ];
    // SAFETY: the class name is NUL-terminated; a stale window handle fails the query.
    !unsafe { wm::FindWindowExW(hwnd, std::ptr::null_mut(), CLASS.as_ptr(), std::ptr::null()) }.is_null()
}

#[cfg(all(windows, feature = "host-vodka"))]
fn update_vodka_menu(hwnd: HWND, open: bool) {
    if larp_hle::modules::gameinput::mouse::set_external_menu_open(open) != open {
        // SAFETY: the window handles capture synchronization on its own thread.
        unsafe { wm::PostMessageW(hwnd, wm::WM_NULL, 0, 0); }
    }
}

#[cfg(all(windows, feature = "host-lmb"))]
fn parse_toml_sensitivity(text: &str) -> Option<f32> {
    for line in text.lines() {
        let trimmed = line.split('#').next().unwrap_or("").trim();
        if let Some((k, v)) = trimmed.split_once('=')
            && k.trim() == "sensitivity"
            && let Ok(val) = v.trim().parse::<f32>()
        {
            return Some(val);
        }
    }
    None
}

/// Stops the window watcher and restores the original `WNDPROC`.
#[cfg(all(windows, feature = "host-tequila"))]
pub fn shutdown() {
    STOP_WATCH.store(true, Ordering::Release);
    #[cfg(feature = "host-lmb")]
    HOST_OVERLAY_MANAGED.store(false, Ordering::Release);
    HOST_F10_OPEN.store(false, Ordering::Release);
    let _ = larp_hle::modules::gameinput::mouse::set_external_menu_open(false);
    RECAPTURE_PENDING.store(false, Ordering::Relaxed);
    let hwnd = SUBCLASSED_HWND.swap(0, Ordering::AcqRel) as HWND;
    let orig = ORIGINAL_WNDPROC.swap(0, Ordering::AcqRel);
    if !hwnd.is_null() && orig != 0 {
        // SAFETY: restoring the previous window procedure on live teardown.
        let _ = unsafe { wm::SetWindowLongPtrW(hwnd, wm::GWLP_WNDPROC, orig) };
    }
}

#[cfg(windows)]
fn install_subclass(hwnd: HWND) {
    let target = hwnd as usize;
    if SUBCLASSED_HWND.load(Ordering::Acquire) == target {
        return;
    }
    let ours = mod_wndproc as *const () as isize;
    // SAFETY: `hwnd` is a live top-level window belonging to our process.
    let current = unsafe { wm::GetWindowLongPtrW(hwnd, wm::GWLP_WNDPROC) };
    if current == 0 || current == ours {
        return;
    }
    ORIGINAL_WNDPROC.store(current, Ordering::Release);
    SUBCLASSED_HWND.store(target, Ordering::Release);
    // SAFETY: replacing `GWLP_WNDPROC` on our process's presentation window.
    let prev = unsafe { wm::SetWindowLongPtrW(hwnd, wm::GWLP_WNDPROC, ours) };
    if prev == 0 {
        SUBCLASSED_HWND.store(0, Ordering::Release);
        ORIGINAL_WNDPROC.store(0, Ordering::Release);
    } else {
        ORIGINAL_WNDPROC.store(prev, Ordering::Release);
        // If the game window is already focused (e.g. after a live DLL hot-reload),
        // capture the mouse immediately so raw-input and stick minigames work
        // without requiring an extra click first.
        // SAFETY: querying foreground window handle.
        if unsafe { wm::GetForegroundWindow() } == hwnd && !host_f10_open() {
            let _ = larp_hle::modules::gameinput::mouse::set_capture(hwnd, true);
        }
        larp_hle::modules::gameinput::mouse::reassert_raw_thread();
        crate::hints_overlay::ensure_started(hwnd);
        eprintln!("[larp-kbm-mod] subclassed game window {target:#x}");
    }
}

#[cfg(windows)]
unsafe extern "system" fn mod_wndproc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let orig = ORIGINAL_WNDPROC.load(Ordering::Acquire);
    if matches!(msg, wm::WM_KEYDOWN | wm::WM_KEYUP) && wparam == 0x74
        && (VODKA_HOST.load(Ordering::Acquire) || !host_f10_open())
    {
        if msg == wm::WM_KEYUP {
            crate::ui::open(hwnd);
        }
        return 0;
    }
    let destroyed = matches!(msg, wm::WM_DESTROY | wm::WM_NCDESTROY);
    if destroyed && SUBCLASSED_HWND.load(Ordering::Acquire) == hwnd as usize {
        HOST_F10_OPEN.store(false, Ordering::Release);
        let _ = larp_hle::modules::gameinput::mouse::set_external_menu_open(false);
        RECAPTURE_PENDING.store(false, Ordering::Relaxed);
        if orig != 0 {
            // SAFETY: restoring the previous window procedure on teardown.
            let _ = unsafe { wm::SetWindowLongPtrW(hwnd, wm::GWLP_WNDPROC, orig) };
        }
        SUBCLASSED_HWND.store(0, Ordering::Release);
        ORIGINAL_WNDPROC.store(0, Ordering::Release);
    }

    // Track whether the host's native F10 overlay is open so mouse events are
    // forwarded to the host while F10 is visible, and blocked from host mnk
    // during normal gameplay.
    if !host_overlay_managed()
        && matches!(msg, wm::WM_KEYDOWN | wm::WM_SYSKEYDOWN) && (lparam & (1 << 30)) == 0 {
        let vk = (wparam & 0xFFFF) as u16;
        let menu_vk: u16 = if cfg!(feature = "host-cnf") { 0x7A } else { 0x79 };
        if vk == menu_vk {
            let next = !host_f10_open();
            #[cfg(feature = "host-vodka")]
            if VODKA_HOST.load(Ordering::Acquire) {
                update_vodka_menu(hwnd, next);
            } else {
                HOST_F10_OPEN.store(next, Ordering::Release);
            }
            #[cfg(not(feature = "host-vodka"))]
            HOST_F10_OPEN.store(next, Ordering::Release);
            if cfg!(feature = "host-cnf") && next {
                larp_hle::modules::gameinput::mouse::set_capture(hwnd, false);
            }
        } else if vk == 0x1B && host_f10_open() {
            #[cfg(feature = "host-vodka")]
            if VODKA_HOST.load(Ordering::Acquire) {
                if !vodka_settings_child(hwnd) {
                    update_vodka_menu(hwnd, false);
                }
            } else {
                HOST_F10_OPEN.store(false, Ordering::Release);
            }
            #[cfg(not(feature = "host-vodka"))]
            HOST_F10_OPEN.store(false, Ordering::Release);
        }
    }

    // Never let `mouse::handle_window_message` swallow F8 (used by host
    // launchers such as Vodka's panel key or trainer menus; our own key
    // binding editor is on F5).
    if matches!(msg, wm::WM_KEYDOWN | wm::WM_SYSKEYDOWN | wm::WM_KEYUP | wm::WM_SYSKEYUP)
        && (wparam & 0xFFFF) == 0x77
    {
        if orig != 0 {
            // SAFETY: forwarding F8 directly to the original window procedure.
            let prev_proc: wm::WNDPROC = unsafe { std::mem::transmute(orig) };
            return unsafe { wm::CallWindowProcW(prev_proc, hwnd, msg, wparam, lparam) };
        }
        // SAFETY: fallback default window procedure.
        return unsafe { wm::DefWindowProcW(hwnd, msg, wparam, lparam) };
    }

    // While the host's native F10 overlay is open, bypass our mouse-capture
    // handler so clicks inside Tequila's F10 menu never recapture the cursor or
    // get swallowed (especially after a live DLL hot-reload where this revision's
    // internal `settings::is_open()` is not driven by the host poll thread).
    if host_f10_open() && is_mouse_message(msg) {
        if msg == wm::WM_INPUT {
            // SAFETY: Win32 requires DefWindowProcW for WM_INPUT to release buffer.
            return unsafe { wm::DefWindowProcW(hwnd, msg, wparam, lparam) };
        }
        if orig != 0 {
            // SAFETY: forwarding mouse messages to the original window procedure.
            let prev_proc: wm::WNDPROC = unsafe { std::mem::transmute(orig) };
            return unsafe { wm::CallWindowProcW(prev_proc, hwnd, msg, wparam, lparam) };
        }
        // SAFETY: fallback default window procedure.
        return unsafe { wm::DefWindowProcW(hwnd, msg, wparam, lparam) };
    }

    let consumed = std::panic::catch_unwind(|| {
        if msg == RESUME_GAME_MOUSE {
            RECAPTURE_PENDING.store(true, Ordering::Relaxed);
        }
        if matches!(msg, RESUME_GAME_MOUSE | wm::WM_SETFOCUS | wm::WM_ACTIVATE)
            && RECAPTURE_PENDING.load(Ordering::Relaxed)
            // SAFETY: checking that this game window actually regained the foreground.
            && unsafe { wm::GetForegroundWindow() } == hwnd
        {
            RECAPTURE_PENDING.store(false, Ordering::Relaxed);
            if !host_f10_open() && !larp_hle::mapmouse::is_map_active() {
                larp_hle::modules::gameinput::mouse::set_capture(hwnd, true);
            }
        }
        if msg == RESUME_GAME_MOUSE {
            return true;
        }
        larp_hle::modules::gameinput::mouse::handle_window_message(hwnd, msg, wparam, lparam)
    })
    .unwrap_or(false);

    if msg == wm::WM_INPUT {
        // SAFETY: Win32 requires DefWindowProcW for WM_INPUT to release buffer.
        return unsafe { wm::DefWindowProcW(hwnd, msg, wparam, lparam) };
    }
    if consumed {
        return 0;
    }
    if is_mouse_message(msg) {
        // SAFETY: prevent host's older mnk handler from competing for mouse capture.
        return unsafe { wm::DefWindowProcW(hwnd, msg, wparam, lparam) };
    }
    if orig != 0 {
        // SAFETY: forwarding non-mouse messages to the original window procedure.
        let prev_proc: wm::WNDPROC = unsafe { std::mem::transmute(orig) };
        let res = unsafe { wm::CallWindowProcW(prev_proc, hwnd, msg, wparam, lparam) };
        if matches!(msg, wm::WM_ACTIVATE | wm::WM_SETFOCUS) {
            larp_hle::modules::gameinput::mouse::reassert_raw_thread();
        }
        return res;
    }
    // SAFETY: fallback default window procedure.
    unsafe { wm::DefWindowProcW(hwnd, msg, wparam, lparam) }
}

#[cfg(windows)]
fn find_game_window() -> Option<HWND> {
    use windows_sys::Win32::System::Threading::GetCurrentProcessId;

    struct Search {
        pid: u32,
        marked: Option<HWND>,
        fallback: Option<HWND>,
    }

    unsafe extern "system" fn enum_cb(hwnd: HWND, lparam: LPARAM) -> i32 {
        // SAFETY: `lparam` points to the stack-allocated `Search` in `find_game_window`.
        let search = unsafe { &mut *(lparam as *mut Search) };
        let mut pid = 0u32;
        // SAFETY: querying the owning PID of a live HWND.
        unsafe { wm::GetWindowThreadProcessId(hwnd, &mut pid) };
        if pid != search.pid {
            return 1;
        }
        // SAFETY: querying window visibility.
        if unsafe { wm::IsWindowVisible(hwnd) } == 0 {
            return 1;
        }
        // Larp, Vodka, and Tequila all tag the game window with `larp.wndproc`.
        const PROP_LARP_WNDPROC: &[u16] = &[
            b'l' as u16, b'a' as u16, b'r' as u16, b'p' as u16, b'.' as u16, b'w' as u16,
            b'n' as u16, b'd' as u16, b'p' as u16, b'r' as u16, b'o' as u16, b'c' as u16, 0,
        ];
        // SAFETY: valid NUL-terminated UTF-16 property name.
        if !unsafe { wm::GetPropW(hwnd, PROP_LARP_WNDPROC.as_ptr()) }.is_null() {
            search.marked = Some(hwnd);
            return 0;
        }
        let mut rect = RECT { left: 0, top: 0, right: 0, bottom: 0 };
        // SAFETY: valid RECT pointer.
        if unsafe { wm::GetClientRect(hwnd, &mut rect) } == 0
            || rect.right - rect.left < 320
            || rect.bottom - rect.top < 200
        {
            return 1;
        }
        let mut class_buf = [0u16; 64];
        // SAFETY: valid buffer for window class name.
        let len = unsafe { wm::GetClassNameW(hwnd, class_buf.as_mut_ptr(), class_buf.len() as i32) };
        let class_name = String::from_utf16_lossy(&class_buf[..len as usize]);
        if class_name == "ConsoleWindowClass" {
            return 1;
        }
        if search.fallback.is_none() {
            search.fallback = Some(hwnd);
        }
        1
    }

    // SAFETY: trivial query of current PID.
    let pid = unsafe { GetCurrentProcessId() };
    let mut search = Search { pid, marked: None, fallback: None };
    // SAFETY: `enum_cb` only mutates `search` synchronously while `EnumWindows` runs.
    let _ = unsafe { wm::EnumWindows(Some(enum_cb), (&mut search as *mut Search) as LPARAM) };
    search.marked.or(search.fallback)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_mouse_and_non_mouse_messages() {
        assert!(is_mouse_message(0x00FF)); // WM_INPUT
        assert!(is_mouse_message(0x0200)); // WM_MOUSEMOVE
        assert!(is_mouse_message(0x0201)); // WM_LBUTTONDOWN
        assert!(is_mouse_message(0x020A)); // WM_MOUSEWHEEL
        assert!(is_mouse_message(0x0020)); // WM_SETCURSOR
        assert!(!is_mouse_message(0x0100)); // WM_KEYDOWN
        assert!(!is_mouse_message(0x0104)); // WM_SYSKEYDOWN
        assert!(!is_mouse_message(0x0010)); // WM_CLOSE
        assert!(!is_mouse_message(0x0007)); // WM_SETFOCUS
    }
}
