mod canvas;
mod catalog;
mod icons;

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicUsize, Ordering};

use larp_hle::modules::gameinput;
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Gdi as gdi;
use windows_sys::Win32::UI::WindowsAndMessaging as wm;

use catalog::{CATEGORIES, Row};

static PAGE: AtomicUsize = AtomicUsize::new(0);
const OPENING: usize = 1;
const CANCELLED: usize = 2;
const WHEEL_NOTCH: i32 = 120;

#[derive(Default)]
struct State {
    owner: usize,
    category: usize,
    row: usize,
    column: usize,
    scroll: usize,
    wheel_delta: i32,
    close_pressed: bool,
    capture: Option<usize>,
    note: String,
}

thread_local! { static STATE: RefCell<State> = RefCell::new(State::default()); }

impl State {
    fn rows(&self) -> &'static [Row] { CATEGORIES[self.category].1 }

    fn category(&mut self, next: usize) {
        self.category = next;
        self.row = 0;
        self.column = 0;
        self.scroll = 0;
        self.note.clear();
    }

    fn move_row(&mut self, amount: isize, visible: usize) {
        self.row = self.row.saturating_add_signed(amount).min(self.rows().len() - 1);
        self.scroll = self.scroll.min(self.row).max((self.row + 1).saturating_sub(visible));
    }

    fn save(&mut self, edits: BTreeMap<usize, String>, success: &str) {
        if edits.is_empty() { return; }
        let edits = edits.into_iter().collect::<Vec<_>>();
        self.note = match gameinput::validate_action_values(&edits) {
            Ok(()) => match gameinput::set_binding_page_values(&edits) {
                Ok(_) => success.into(),
                Err(error) => format!("Active but not saved: {error}"),
            },
            Err(error) => format!("Invalid binding: {error}"),
        };
    }

    fn apply(&mut self, slot: usize, key: Option<&str>) {
        let mut edits = BTreeMap::new();
        match self.rows()[self.row].edit_slot(slot, key, &mut edits) {
            Ok(()) => self.save(edits, if key.is_some() { "Binding saved" } else { "Binding cleared" }),
            Err(note) => self.note = note.into(),
        }
    }

    fn select(&mut self) {
        if self.column == 2 {
            let mut edits = BTreeMap::new();
            self.rows()[self.row].reset(&mut edits);
            self.save(edits, "Row reset");
        } else if self.column == 1 && self.rows()[self.row].slots()[0].is_empty() {
            self.note = "Set the primary binding first.".into();
        } else {
            self.capture = Some(self.column);
            self.note = "Press a key, mouse button or scroll the wheel. Esc cancels.".into();
        }
    }

    fn reset_category(&mut self) {
        let mut edits = BTreeMap::new();
        for row in self.rows() { row.reset(&mut edits); }
        self.save(edits, "Category reset");
    }

    fn input(&mut self, vk: u8, visible: usize) -> bool {
        if let Some(slot) = self.capture {
            if vk == 0x1b {
                self.capture = None;
                self.note = "Change cancelled".into();
            } else if vk != 0x77 {
                let name = gameinput::action_key_name(vk);
                if gameinput::action_key_vk(&name) == Some(vk) {
                    self.capture = None;
                    self.apply(slot, Some(&name));
                }
            }
            return false;
        }
        match vk {
            0x1b => return true,
            b'Q' => self.category((self.category + CATEGORIES.len() - 1) % CATEGORIES.len()),
            b'E' => self.category((self.category + 1) % CATEGORIES.len()),
            0x26 => self.move_row(-1, visible),
            0x28 => self.move_row(1, visible),
            0x21 => self.move_row(-(visible as isize), visible),
            0x22 => self.move_row(visible as isize, visible),
            0x25 => self.column = self.column.saturating_sub(1),
            0x27 | 0x09 => self.column = (self.column + 1) % 3,
            0x0d | 0x20 => self.select(),
            0x2e if self.column < 2 => self.apply(self.column, None),
            _ => {}
        }
        false
    }

    fn click(&mut self, x: i32, y: i32, width: i32, height: i32) {
        if (canvas::TAB_Y..canvas::TAB_Y + 32).contains(&y) && (22..width - 22).contains(&x) {
            let tab_width = (width - 44) / CATEGORIES.len() as i32;
            self.category((((x - 22) / tab_width) as usize).min(CATEGORIES.len() - 1));
        } else if (height - 66..height - 38).contains(&y) && (22..167).contains(&x) {
            self.reset_category();
        } else if (canvas::ROW_Y..canvas::ROW_Y + canvas::visible(height) as i32 * canvas::ROW_HEIGHT).contains(&y) {
            let row = self.scroll + ((y - canvas::ROW_Y) / canvas::ROW_HEIGHT) as usize;
            if row >= self.rows().len() { return; }
            self.row = row;
            for column in 0..3 {
                let (left, right) = canvas::column(width, column);
                if (left..right).contains(&x) {
                    self.column = column;
                    self.select();
                    break;
                }
            }
        }
    }
}

pub(super) fn open(owner: HWND) {
    if PAGE.compare_exchange(0, OPENING, Ordering::AcqRel, Ordering::Relaxed).is_err() { return; }
    let owner = owner as usize;
    if let Err(error) = std::thread::Builder::new().name("larp-binding-page".into())
        .spawn(move || run(owner as HWND))
    {
        PAGE.store(0, Ordering::Release);
        tracing::warn!(%error, "key bindings: could not start the editor");
    }
}

fn run(owner: HWND) {
    let class: Vec<u16> = format!("LarpBindingPage-{:#p}\0", proc as *const ()).encode_utf16().collect();
    let title: Vec<u16> = "Key Bindings\0".encode_utf16().collect();
    // SAFETY: window creation, dispatch and destruction are all on this editor thread.
    unsafe {
        let instance = windows_sys::Win32::System::LibraryLoader::GetModuleHandleW(std::ptr::null());
        let wc = wm::WNDCLASSW {
            lpfnWndProc: Some(proc),
            hInstance: instance,
            hCursor: wm::LoadCursorW(std::ptr::null_mut(), wm::IDC_ARROW),
            lpszClassName: class.as_ptr(),
            ..Default::default()
        };
        let mut parent = RECT::default();
        if wm::GetWindowRect(owner, &mut parent) == 0 || wm::RegisterClassW(&wc) == 0 {
            PAGE.store(0, Ordering::Release);
            return;
        }
        let width = (parent.right - parent.left - 24).clamp(640, 960);
        let height = (parent.bottom - parent.top - 24).clamp(360, 680);
        let x = (parent.left + parent.right - width) / 2;
        let y = (parent.top + parent.bottom - height) / 2;
        let hwnd = wm::CreateWindowExW(wm::WS_EX_TOOLWINDOW, class.as_ptr(), title.as_ptr(),
            wm::WS_POPUP, x, y, width, height, std::ptr::null_mut(), std::ptr::null_mut(),
            instance, std::ptr::null());
        if hwnd.is_null() {
            PAGE.store(0, Ordering::Release);
        } else if PAGE.compare_exchange(OPENING, hwnd as usize, Ordering::AcqRel, Ordering::Acquire).is_ok() {
            STATE.with(|state| state.borrow_mut().owner = owner as usize);
            gameinput::set_binding_page_open(true);
            gameinput::mouse::set_capture(owner, false);
            wm::ShowWindow(hwnd, wm::SW_SHOW);
            wm::SetForegroundWindow(hwnd);
            let mut message = wm::MSG::default();
            while wm::GetMessageW(&mut message, std::ptr::null_mut(), 0, 0) > 0 {
                wm::TranslateMessage(&message);
                wm::DispatchMessageW(&message);
            }
            if wm::IsWindow(hwnd) != 0 { wm::DestroyWindow(hwnd); }
        } else {
            wm::DestroyWindow(hwnd);
        }
        wm::UnregisterClassW(class.as_ptr(), instance);
        PAGE.store(0, Ordering::Release);
    }
}

pub(super) fn close() {
    if let Err(hwnd) = PAGE.compare_exchange(OPENING, CANCELLED, Ordering::AcqRel, Ordering::Acquire)
        && hwnd > CANCELLED
    {
        // SAFETY: PostMessage asks the owning UI thread to destroy the page.
        unsafe { wm::PostMessageW(hwnd as HWND, wm::WM_CLOSE, 1, 0); }
    }
}

unsafe extern "system" fn proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match std::panic::catch_unwind(|| handle(hwnd, msg, wp, lp)) {
        Ok(Some(result)) => result,
        // SAFETY: unhandled messages go to the normal Win32 procedure.
        _ => unsafe { wm::DefWindowProcW(hwnd, msg, wp, lp) },
    }
}

fn handle(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> Option<LRESULT> {
    let mut area = RECT::default();
    // SAFETY: the HWND is live for the message and the output is writable.
    unsafe { wm::GetClientRect(hwnd, &mut area); }
    let (width, height) = (area.right, area.bottom);
    let visible = canvas::visible(height);
    let over_close = || {
        let bounds = canvas::close_button(width);
        let (x, y) = (i32::from(lp as i16), i32::from((lp >> 16) as i16));
        (bounds.left..bounds.right).contains(&x) && (bounds.top..bounds.bottom).contains(&y)
    };
    match msg {
        wm::WM_PAINT => STATE.with(|state| canvas::paint(hwnd, &state.borrow(), width, height)),
        wm::WM_ERASEBKGND => return Some(1),
        wm::WM_NCDESTROY => {
            if PAGE.load(Ordering::Acquire) == hwnd as usize {
                gameinput::set_binding_page_open(false);
                // SAFETY: this procedure is on the standalone editor's message thread.
                unsafe { wm::PostQuitMessage(0); }
            }
            return None;
        }
        wm::WM_CLOSE | wm::WM_KEYUP if msg == wm::WM_CLOSE || wp == 0x77 => {
            dismiss(hwnd, msg != wm::WM_CLOSE || wp == 0);
        }
        wm::WM_KEYDOWN | wm::WM_SYSKEYDOWN if wp <= 0xff => {
            let close = STATE.with(|state| {
                let mut state = state.borrow_mut();
                if lp & (1 << 30) != 0 && (state.capture.is_some() || !matches!(wp, 0x21 | 0x22 | 0x25..=0x28)) { return false; }
                state.input(wp as u8, visible)
            });
            if close {
                dismiss(hwnd, true);
            } else {
                redraw(hwnd);
            }
        }
        wm::WM_LBUTTONDOWN if over_close() => {
            STATE.with(|state| state.borrow_mut().close_pressed = true);
            redraw(hwnd);
        }
        wm::WM_LBUTTONUP => {
            let pressed = STATE.with(|state| std::mem::take(&mut state.borrow_mut().close_pressed));
            if pressed && over_close() { dismiss(hwnd, true); }
            else if pressed { redraw(hwnd); }
        }
        wm::WM_LBUTTONDOWN | wm::WM_RBUTTONDOWN | wm::WM_MBUTTONDOWN | wm::WM_XBUTTONDOWN | wm::WM_MOUSEWHEEL => {
            STATE.with(|state| {
                let mut state = state.borrow_mut();
                let hi = (wp >> 16) as u16;
                if state.capture.is_some() {
                    let vk = match msg {
                        wm::WM_LBUTTONDOWN => 1,
                        wm::WM_RBUTTONDOWN => 2,
                        wm::WM_MBUTTONDOWN => 4,
                        wm::WM_XBUTTONDOWN if hi == 1 => 5,
                        wm::WM_XBUTTONDOWN => 6,
                        _ if (hi as i16) > 0 => 7,
                        _ => 0x0a,
                    };
                    state.input(vk, visible);
                } else if msg == wm::WM_LBUTTONDOWN {
                    state.close_pressed = false;
                    state.click(i32::from(lp as i16), i32::from((lp >> 16) as i16), width, height);
                } else if msg == wm::WM_MOUSEWHEEL {
                    state.wheel_delta += i32::from(hi as i16);
                    let notches = state.wheel_delta / WHEEL_NOTCH;
                    state.wheel_delta %= WHEEL_NOTCH;
                    if notches != 0 { state.move_row(-(notches as isize), visible); }
                }
            });
            redraw(hwnd);
            if msg == wm::WM_XBUTTONDOWN { return Some(1); }
        }
        _ => return None,
    }
    Some(0)
}

fn dismiss(hwnd: HWND, return_to_game: bool) {
    let owner = STATE.with(|state| state.borrow().owner) as HWND;
    // SAFETY: the popup belongs to this thread; the game window is only activated and sent a message.
    unsafe {
        let resume = return_to_game && wm::GetForegroundWindow() == hwnd && wm::IsWindow(owner) != 0;
        if resume { wm::SetForegroundWindow(owner); }
        wm::DestroyWindow(hwnd);
        if resume {
            if wm::GetForegroundWindow().is_null() { wm::SetForegroundWindow(owner); }
            // ShowCursor's display count belongs to the thread handling this message.
            wm::PostMessageW(owner, crate::window::RESUME_GAME_MOUSE, 0, 0);
        }
    }
}

fn redraw(hwnd: HWND) {
    // SAFETY: invalidates the page without drawing outside WM_PAINT.
    unsafe { gdi::InvalidateRect(hwnd, std::ptr::null(), 0); }
}
