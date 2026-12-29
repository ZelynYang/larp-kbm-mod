use windows_sys::Win32::Foundation::{HWND, RECT};
use windows_sys::Win32::Graphics::Gdi as gdi;

use super::{State, catalog::CATEGORIES, icons};

pub(super) const TAB_Y: i32 = 64;
pub(super) const ROW_Y: i32 = 142;
pub(super) const ROW_HEIGHT: i32 = 42;
const MARGIN: i32 = 22;
const INK: u32 = rgb(36, 0, 56);
const WHITE: u32 = rgb(255, 255, 255);
const IVORY: u32 = rgb(251, 243, 237);
const LILAC: u32 = rgb(213, 162, 212);
const PINK: u32 = rgb(253, 116, 175);
const ROW: u32 = rgb(78, 37, 91);
const TAB: u32 = rgb(111, 57, 119);

const fn rgb(r: u32, g: u32, b: u32) -> u32 { r | (g << 8) | (b << 16) }
fn rect(left: i32, top: i32, right: i32, bottom: i32) -> RECT { RECT { left, top, right, bottom } }

pub(super) fn close_button(width: i32) -> RECT {
    rect(width - MARGIN - 34, 18, width - MARGIN, 50)
}

pub(super) fn visible(height: i32) -> usize { ((height - ROW_Y - 74) / ROW_HEIGHT).max(1) as usize }

pub(super) fn column(width: i32, index: usize) -> (i32, i32) {
    let start = width / 2;
    let size = (width - start - MARGIN) / 3;
    (start + index as i32 * size, start + (index as i32 + 1) * size)
}

struct Canvas(gdi::HDC);

impl Canvas {
    fn fill(&self, r: RECT, color: u32) {
        // SAFETY: the DC and temporary brush are used only during this paint.
        unsafe {
            let brush = gdi::CreateSolidBrush(color);
            gdi::FillRect(self.0, &r, brush);
            gdi::DeleteObject(brush);
        }
    }

    fn text(&self, mut r: RECT, text: &str, color: u32, size: i32, head: bool, center: bool) {
        if text.is_empty() { return; }
        let face: Vec<u16> = if head { "Bahnschrift SemiBold Condensed" } else { "Verdana" }
            .encode_utf16().chain(Some(0)).collect();
        let text: Vec<u16> = text.encode_utf16().chain(Some(0)).collect();
        // SAFETY: the paint DC stays live; the font is selected out before deletion.
        unsafe {
            let font = gdi::CreateFontW(-size, 0, 0, 0, if head { 600 } else { 400 }, 0, 0, 0,
                gdi::DEFAULT_CHARSET as u32, 0, 0, gdi::CLEARTYPE_QUALITY as u32, 0, face.as_ptr());
            let old = gdi::SelectObject(self.0, font);
            gdi::SetBkMode(self.0, gdi::TRANSPARENT as i32);
            gdi::SetTextColor(self.0, color);
            let alignment = if center { gdi::DT_CENTER } else { gdi::DT_LEFT };
            gdi::DrawTextW(self.0, text.as_ptr(), -1, &mut r,
                alignment | gdi::DT_SINGLELINE | gdi::DT_VCENTER | gdi::DT_END_ELLIPSIS | gdi::DT_NOPREFIX);
            gdi::SelectObject(self.0, old);
            gdi::DeleteObject(font);
        }
    }

    fn key(&self, r: RECT, key: &str, background: u32) {
        if let Some(icon) = icons::mouse(key) {
            let size = icons::SIZE as i32;
            let x = (r.left + r.right - size) / 2;
            let y = (r.top + r.bottom - size) / 2;
            let bg = [background as u8, (background >> 8) as u8, (background >> 16) as u8];
            let pixels: Vec<_> = icon.iter().map(|&[red, green, blue, a]| {
                let mix = |pre: u8, back: u8| pre.saturating_add(((u16::from(255 - a) * u16::from(back) + 127) / 255) as u8);
                [mix(blue, bg[2]), mix(green, bg[1]), mix(red, bg[0]), 0]
            }).collect();
            let info = gdi::BITMAPINFO {
                bmiHeader: gdi::BITMAPINFOHEADER {
                    biSize: size_of::<gdi::BITMAPINFOHEADER>() as u32,
                    biWidth: size, biHeight: -size, biPlanes: 1, biBitCount: 32,
                    biCompression: gdi::BI_RGB, ..Default::default()
                },
                ..Default::default()
            };
            // SAFETY: the pixel buffer matches the top-down 32-bit bitmap descriptor.
            unsafe { gdi::StretchDIBits(self.0, x, y, size, size, 0, 0, size, size,
                pixels.as_ptr().cast(), &info, gdi::DIB_RGB_COLORS, gdi::SRCCOPY); }
            return;
        }
        if key.is_empty() {
            self.text(r, "—", LILAC, 17, true, true);
            return;
        }
        let label = match key.to_ascii_lowercase().as_str() {
            "space" => "",
            "left" => "←",
            "right" => "→",
            "up" => "↑",
            "down" => "↓",
            _ => key,
        };
        let width = 33;
        let x = (r.left + r.right - width) / 2;
        let y = (r.top + r.bottom - 26) / 2;
        self.fill(rect(x + 2, y + 3, x + width + 2, y + 28), INK);
        self.fill(rect(x, y, x + width, y + 26), LILAC);
        self.fill(rect(x + 1, y + 1, x + width - 1, y + 22), IVORY);
        self.fill(rect(x + 2, y + 1, x + width - 2, y + 3), WHITE);
        if label.is_empty() {
            self.fill(rect(x + 8, y + 15, x + width - 8, y + 17), INK);
            self.fill(rect(x + 8, y + 12, x + 10, y + 15), INK);
            self.fill(rect(x + width - 10, y + 12, x + width - 8, y + 15), INK);
        } else {
            let size = match label.chars().count() {
                0..=3 => 15,
                4..=5 => 12,
                6..=7 => 10,
                _ => 9,
            };
            self.text(rect(x + 1, y, x + width - 1, y + 23), label, INK, size, true, true);
        }
    }
}

pub(super) fn paint(hwnd: HWND, state: &State, width: i32, height: i32) {
    // SAFETY: WM_PAINT owns this paint structure and all selected bitmap resources are restored.
    unsafe {
        let mut paint = gdi::PAINTSTRUCT::default();
        let screen = gdi::BeginPaint(hwnd, &mut paint);
        let dc = gdi::CreateCompatibleDC(screen);
        let bitmap = gdi::CreateCompatibleBitmap(screen, width, height);
        let previous = gdi::SelectObject(dc, bitmap);
        render(&Canvas(dc), state, width, height);
        gdi::BitBlt(screen, 0, 0, width, height, dc, 0, 0, gdi::SRCCOPY);
        gdi::SelectObject(dc, previous);
        gdi::DeleteObject(bitmap);
        gdi::DeleteDC(dc);
        gdi::EndPaint(hwnd, &paint);
    }
}

fn render(c: &Canvas, state: &State, width: i32, height: i32) {
    for y in 0..height {
        let t = y * 100 / height.max(1);
        c.fill(rect(0, y, width, y + 1), rgb((90-21*t/100) as u32, (46-10*t/100) as u32, (99-13*t/100) as u32));
    }
    let close = close_button(width);
    c.text(rect(MARGIN, 10, close.left - 8, 58), "KEY BINDINGS", WHITE, 39, true, false);
    c.fill(close, if state.close_pressed { PINK } else { IVORY });
    c.text(close, "X", INK, 21, true, true);
    let tab_width = (width - 2 * MARGIN) / CATEGORIES.len() as i32;
    for (index, &(category, _)) in CATEGORIES.iter().enumerate() {
        let x = MARGIN + index as i32 * tab_width;
        let r = rect(x, TAB_Y, x + tab_width - 3, TAB_Y + 32);
        let active = index == state.category;
        c.fill(r, if active { IVORY } else { TAB });
        c.text(r, category, if active { INK } else { WHITE }, 17, true, true);
    }
    c.text(rect(MARGIN + 9, 108, width / 2, ROW_Y), "ACTION", LILAC, 17, true, false);
    for (column_index, label) in ["PRIMARY", "ALTERNATE", "DEFAULT"].iter().enumerate() {
        let (left, right) = column(width, column_index);
        c.text(rect(left, 108, right, ROW_Y), label, LILAC, 17, true, true);
    }
    let rows = state.rows();
    for (index, row) in rows.iter().enumerate().skip(state.scroll).take(visible(height)) {
        let y = ROW_Y + (index - state.scroll) as i32 * ROW_HEIGHT;
        let picked = index == state.row;
        let bg = if picked { LILAC } else { ROW };
        if picked {
            for dy in 0..ROW_HEIGHT-2 {
                let color = rgb(251 - 38 * dy as u32 / 40, 243 - 81 * dy as u32 / 40, 237 - 25 * dy as u32 / 40);
                c.fill(rect(MARGIN, y + dy, width - MARGIN, y + dy + 1), color);
            }
        } else {
            c.fill(rect(MARGIN, y + ROW_HEIGHT - 2, width - MARGIN, y + ROW_HEIGHT - 1), TAB);
        }
        c.text(rect(MARGIN + 11, y, width / 2 - 5, y + ROW_HEIGHT), row.label,
            if picked { INK } else { WHITE }, 15, false, false);
        let [primary, alternate] = row.slots();
        for (slot, key) in [primary, alternate, String::new()].iter().enumerate() {
            let (left, right) = column(width, slot);
            let r = rect(left + 3, y + 4, right - 3, y + ROW_HEIGHT - 6);
            let selected = index == state.row && slot == state.column;
            let cell = if selected { INK } else { bg };
            c.fill(r, cell);
            if index == state.row && state.capture == Some(slot) {
                c.text(r, "Press input…", PINK, 16, true, true);
            } else if slot == 2 {
                c.text(r, "Reset Row", if picked && !selected { INK } else { IVORY }, 15, true, true);
            } else {
                c.key(r, key, cell);
            }
        }
    }
    if rows.len() > visible(height) {
        let length = (canvas_height(height) * visible(height) / rows.len()) as i32;
        let start = ROW_Y + (canvas_height(height) * state.scroll / rows.len()) as i32;
        c.fill(rect(width - 13, start, width - 10, start + length), LILAC);
    }
    let y = height - 66;
    c.fill(rect(MARGIN, y, MARGIN + 145, y + 28), IVORY);
    c.text(rect(MARGIN, y, MARGIN + 145, y + 28), "Reset Category", INK, 18, true, true);
    c.text(rect(MARGIN + 156, y, width - MARGIN - 60, y + 28), &state.note, PINK, 15, true, false);
    let count = format!("{} / {}", state.row + 1, rows.len());
    c.text(rect(width - MARGIN - 60, y, width - MARGIN, y + 28), &count, IVORY, 15, true, true);
    c.text(rect(MARGIN, height - 35, width - MARGIN, height - 8),
        "Q / E Category   ·   Arrows Navigate   ·   Enter Change   ·   Delete Clear   ·   F5 / Esc Close",
        IVORY, 15, true, false);
}

fn canvas_height(height: i32) -> usize { visible(height) * ROW_HEIGHT as usize }
