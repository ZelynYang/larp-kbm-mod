//! Win32 layered click-through overlay for minigame key hints and aiming pointer.
//!
//! Standalone mod DLLs do not own the host launcher's D3D12 swapchain present
//! loop, so `larp_gpu::overlay::show_hint` / `show_pointer` (used by Safe Dial
//! and TV/Arcade minigames) are rendered here via two lightweight owned layered
//! popup windows (`WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE |
//! WS_EX_TOOLWINDOW`) using `UpdateLayeredWindow`.

#[cfg(windows)]
mod win {
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    use std::time::Duration;

    use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM};
    use windows_sys::Win32::Graphics::Gdi::{
        AC_SRC_ALPHA, AC_SRC_OVER, BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BLENDFUNCTION,
        ClientToScreen, CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS, DeleteDC,
        DeleteObject, SelectObject,
    };
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::UI::WindowsAndMessaging as wm;

    static STARTED: AtomicBool = AtomicBool::new(false);
    static STOP: AtomicBool = AtomicBool::new(false);
    static GAME_HWND: AtomicUsize = AtomicUsize::new(0);

    pub fn ensure_started(game_hwnd: HWND) {
        GAME_HWND.store(game_hwnd as usize, Ordering::Release);
        if STARTED
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .is_ok()
        {
            STOP.store(false, Ordering::Release);
            let _ = std::thread::Builder::new()
                .name("larp-kbm-hints".into())
                .spawn(overlay_thread);
        }
    }

    pub fn shutdown() {
        STOP.store(true, Ordering::Release);
        GAME_HWND.store(0, Ordering::Release);
    }

    unsafe extern "system" fn wndproc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        if msg == wm::WM_NCHITTEST {
            return wm::HTTRANSPARENT as LRESULT;
        }
        // SAFETY: default Win32 window handling for layered popup overlay.
        unsafe { wm::DefWindowProcW(hwnd, msg, wparam, lparam) }
    }

    fn overlay_thread() {
        // Unique class name per DLL revision so hot-reload never collides.
        let tag = wndproc as *const () as usize;
        let class_name: Vec<u16> = format!("LarpKbmHints_{tag:x}\0").encode_utf16().collect();
        // SAFETY: current process instance handle.
        let hinst = unsafe { GetModuleHandleW(std::ptr::null()) };
        let wc = wm::WNDCLASSW {
            style: 0,
            lpfnWndProc: Some(wndproc),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: hinst,
            hIcon: std::ptr::null_mut(),
            hCursor: std::ptr::null_mut(),
            hbrBackground: std::ptr::null_mut(),
            lpszMenuName: std::ptr::null(),
            lpszClassName: class_name.as_ptr(),
        };
        // SAFETY: registering a process-local window class for this thread.
        unsafe { wm::RegisterClassW(&wc) };

        let mut hint_win = LayeredWindow::new();
        let mut ptr_win = LayeredWindow::new();
        let mut last_hint_ver = 0u64;
        let mut last_hint_rect = (0i32, 0i32, 0u32, 0u32);
        let mut last_ptr_key = None::<u64>;
        let mut last_ptr_rect = (0i32, 0i32, 0u32, 0u32);

        while !STOP.load(Ordering::Acquire) {
            pump_messages();

            let game_hwnd = GAME_HWND.load(Ordering::Acquire) as HWND;
            let show_allowed = !game_hwnd.is_null()
                && !crate::window::host_f10_open()
                // SAFETY: querying live game window visibility and focus.
                && unsafe { wm::IsWindowVisible(game_hwnd) != 0 && wm::IsIconic(game_hwnd) == 0 }
                && unsafe { wm::GetForegroundWindow() == game_hwnd };

            if !show_allowed {
                hint_win.hide();
                ptr_win.hide();
                last_hint_ver = 0;
                last_ptr_key = None;
                std::thread::sleep(Duration::from_millis(32));
                continue;
            }

            let Some((origin_x, origin_y, cw, ch)) = client_screen_rect(game_hwnd) else {
                hint_win.hide();
                ptr_win.hide();
                std::thread::sleep(Duration::from_millis(32));
                continue;
            };
            let rect_key = (origin_x, origin_y, cw, ch);

            // 1. Bottom-right minigame key hints (Safe Dial, Arcade, Arcade Exit).
            let hint_ver = larp_gpu::overlay::hint_version();
            if hint_ver == 0 {
                if last_hint_ver != 0 {
                    hint_win.hide();
                    last_hint_ver = 0;
                }
            } else if hint_ver != last_hint_ver || rect_key != last_hint_rect {
                if let Some(surface) = larp_gpu::overlay::snapshot_hint(cw, ch) {
                    hint_win.present(
                        hinst,
                        class_name.as_ptr(),
                        game_hwnd,
                        origin_x + surface.x,
                        origin_y + surface.y,
                        surface.width,
                        surface.height,
                        &surface.rgba,
                    );
                    last_hint_ver = hint_ver;
                    last_hint_rect = rect_key;
                } else {
                    hint_win.hide();
                    last_hint_ver = 0;
                }
            }

            // 2. Minigame mouse-aiming pointer dot.
            let ptr_key = larp_gpu::overlay::pointer_key();
            if ptr_key.is_none() {
                if last_ptr_key.is_some() {
                    ptr_win.hide();
                    last_ptr_key = None;
                }
            } else if ptr_key != last_ptr_key || rect_key != last_ptr_rect {
                if let Some(surface) = larp_gpu::overlay::snapshot_pointer(cw, ch) {
                    ptr_win.present(
                        hinst,
                        class_name.as_ptr(),
                        game_hwnd,
                        origin_x + surface.x,
                        origin_y + surface.y,
                        surface.width,
                        surface.height,
                        &surface.rgba,
                    );
                    last_ptr_key = ptr_key;
                    last_ptr_rect = rect_key;
                } else {
                    ptr_win.hide();
                    last_ptr_key = None;
                }
            }

            std::thread::sleep(Duration::from_millis(16));
        }

        hint_win.destroy();
        ptr_win.destroy();
        // SAFETY: unregistering our unique per-revision class on shutdown.
        unsafe { wm::UnregisterClassW(class_name.as_ptr(), hinst) };
    }

    fn pump_messages() {
        let mut msg: wm::MSG = unsafe { std::mem::zeroed() };
        // SAFETY: standard Win32 non-blocking message pump on the overlay thread.
        while unsafe { wm::PeekMessageW(&mut msg, std::ptr::null_mut(), 0, 0, wm::PM_REMOVE) } != 0
        {
            unsafe {
                wm::TranslateMessage(&msg);
                wm::DispatchMessageW(&msg);
            }
        }
    }

    fn client_screen_rect(hwnd: HWND) -> Option<(i32, i32, u32, u32)> {
        let mut rect = RECT { left: 0, top: 0, right: 0, bottom: 0 };
        // SAFETY: valid RECT pointer for live game HWND.
        if unsafe { wm::GetClientRect(hwnd, &mut rect) } == 0 {
            return None;
        }
        let w = (rect.right - rect.left).max(0) as u32;
        let h = (rect.bottom - rect.top).max(0) as u32;
        if w < 100 || h < 100 {
            return None;
        }
        let mut origin = POINT { x: rect.left, y: rect.top };
        // SAFETY: converting client (0, 0) to screen coordinates.
        if unsafe { ClientToScreen(hwnd, &mut origin) } == 0 {
            return None;
        }
        Some((origin.x, origin.y, w, h))
    }

    struct LayeredWindow {
        hwnd: HWND,
        owner: HWND,
        visible: bool,
    }

    impl LayeredWindow {
        fn new() -> Self {
            Self {
                hwnd: std::ptr::null_mut(),
                owner: std::ptr::null_mut(),
                visible: false,
            }
        }

        fn ensure_created(
            &mut self,
            hinst: windows_sys::Win32::Foundation::HINSTANCE,
            class_name: *const u16,
            owner: HWND,
        ) -> bool {
            if !self.hwnd.is_null() && self.owner == owner {
                return true;
            }
            self.destroy();
            let ex_style = wm::WS_EX_LAYERED
                | wm::WS_EX_TRANSPARENT
                | wm::WS_EX_NOACTIVATE
                | wm::WS_EX_TOOLWINDOW
                | wm::WS_EX_TOPMOST;
            // SAFETY: creating a click-through layered popup window owned by `owner`.
            let hwnd = unsafe {
                wm::CreateWindowExW(
                    ex_style,
                    class_name,
                    std::ptr::null(),
                    wm::WS_POPUP,
                    0,
                    0,
                    1,
                    1,
                    owner,
                    std::ptr::null_mut(),
                    hinst,
                    std::ptr::null(),
                )
            };
            if hwnd.is_null() {
                return false;
            }
            self.hwnd = hwnd;
            self.owner = owner;
            self.visible = false;
            true
        }

        #[allow(clippy::too_many_arguments)]
        fn present(
            &mut self,
            hinst: windows_sys::Win32::Foundation::HINSTANCE,
            class_name: *const u16,
            owner: HWND,
            screen_x: i32,
            screen_y: i32,
            width: u32,
            height: u32,
            rgba: &[[u8; 4]],
        ) {
            if width == 0 || height == 0 || rgba.len() != (width as usize) * (height as usize) {
                self.hide();
                return;
            }
            if !self.ensure_created(hinst, class_name, owner) {
                return;
            }

            // SAFETY: GDI memory DC + top-down 32-bit DIB section for UpdateLayeredWindow.
            unsafe {
                let mem_dc = CreateCompatibleDC(std::ptr::null_mut());
                if mem_dc.is_null() {
                    return;
                }
                let bmi = BITMAPINFO {
                    bmiHeader: BITMAPINFOHEADER {
                        biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                        biWidth: width as i32,
                        biHeight: -(height as i32), // top-down
                        biPlanes: 1,
                        biBitCount: 32,
                        biCompression: BI_RGB,
                        biSizeImage: 0,
                        biXPelsPerMeter: 0,
                        biYPelsPerMeter: 0,
                        biClrUsed: 0,
                        biClrImportant: 0,
                    },
                    bmiColors: [std::mem::zeroed()],
                };
                let mut bits: *mut std::ffi::c_void = std::ptr::null_mut();
                let dib = CreateDIBSection(
                    mem_dc,
                    &bmi,
                    DIB_RGB_COLORS,
                    &mut bits,
                    std::ptr::null_mut(),
                    0,
                );
                if dib.is_null() || bits.is_null() {
                    DeleteDC(mem_dc);
                    return;
                }
                let dst = std::slice::from_raw_parts_mut(bits.cast::<[u8; 4]>(), rgba.len());
                for (out, &[r, g, b, a]) in dst.iter_mut().zip(rgba.iter()) {
                    let a16 = u16::from(a);
                    *out = [
                        ((u16::from(b) * a16 + 127) / 255) as u8,
                        ((u16::from(g) * a16 + 127) / 255) as u8,
                        ((u16::from(r) * a16 + 127) / 255) as u8,
                        a,
                    ];
                }
                let prev = SelectObject(mem_dc, dib);
                let dst_pt = POINT { x: screen_x, y: screen_y };
                let size = SIZE { cx: width as i32, cy: height as i32 };
                let src_pt = POINT { x: 0, y: 0 };
                let blend = BLENDFUNCTION {
                    BlendOp: AC_SRC_OVER as u8,
                    BlendFlags: 0,
                    SourceConstantAlpha: 255,
                    AlphaFormat: AC_SRC_ALPHA as u8,
                };
                let _ = wm::UpdateLayeredWindow(
                    self.hwnd,
                    std::ptr::null_mut(),
                    &dst_pt,
                    &size,
                    mem_dc,
                    &src_pt,
                    0,
                    &blend,
                    wm::ULW_ALPHA,
                );
                if !self.visible {
                    wm::ShowWindow(self.hwnd, wm::SW_SHOWNOACTIVATE);
                    self.visible = true;
                }
                SelectObject(mem_dc, prev);
                DeleteObject(dib);
                DeleteDC(mem_dc);
            }
        }

        fn hide(&mut self) {
            if !self.hwnd.is_null() && self.visible {
                // SAFETY: hiding our own layered popup window.
                unsafe { wm::ShowWindow(self.hwnd, wm::SW_HIDE) };
                self.visible = false;
            }
        }

        fn destroy(&mut self) {
            if !self.hwnd.is_null() {
                // SAFETY: destroying our own layered popup window on this thread.
                unsafe { wm::DestroyWindow(self.hwnd) };
                self.hwnd = std::ptr::null_mut();
                self.owner = std::ptr::null_mut();
                self.visible = false;
            }
        }
    }
}

#[cfg(windows)]
pub use win::{ensure_started, shutdown};
