use std::sync::LazyLock;

use larp_game::prompts::mouse_binding_outline;
use larp_hle::modules::gameinput::action_key_vk;

pub(super) const SIZE: usize = 30;
const BUTTONS: [u8; 7] = [0x01, 0x02, 0x04, 0x05, 0x06, 0x07, 0x0a];

fn inside(path: &[[f64; 2]], [x, y]: [f64; 2]) -> bool {
    let mut odd = false;
    for (a, b) in path.iter().zip(path.iter().cycle().skip(1)) {
        if (a[1] > y) != (b[1] > y) && x < (b[0] - a[0]) * (y - a[1]) / (b[1] - a[1]) + a[0] {
            odd = !odd;
        }
    }
    odd
}

fn rasterize(vk: u8) -> Vec<[u8; 4]> {
    let Some(outline) = mouse_binding_outline(vk) else { return Vec::new() };
    (0..SIZE * SIZE).map(|pixel| {
        let (x, y) = (pixel % SIZE, pixel / SIZE);
        let mut totals = [0u16; 4];
        for sy in 0..4 {
            for sx in 0..4 {
                let point = [
                    (x as f64 + (f64::from(sx) + 0.5) / 4.0) * 1280.0 / SIZE as f64,
                    (y as f64 + (f64::from(sy) + 0.5) / 4.0) * 1280.0 / SIZE as f64,
                ];
                if let Some((color, _)) = outline.iter().rev().find(|(_, paths)| {
                    paths.iter().any(|path| inside(path, point))
                }) {
                    for i in 0..4 { totals[i] += u16::from(color[i]); }
                }
            }
        }
        totals.map(|sum| ((sum + 8) / 16) as u8)
    }).collect()
}

pub(super) fn mouse(key: &str) -> Option<&'static [[u8; 4]]> {
    static ICONS: LazyLock<[Vec<[u8; 4]>; 7]> = LazyLock::new(|| BUTTONS.map(rasterize));
    let vk = action_key_vk(key)?;
    BUTTONS.iter().position(|&button| button == vk).map(|index| ICONS[index].as_slice())
}
