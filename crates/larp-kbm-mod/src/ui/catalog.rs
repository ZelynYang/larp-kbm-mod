use std::collections::BTreeMap;

use larp_hle::modules::gameinput::{VEHICLE_MENU_INDEX, action_binding, action_default, action_key_vk};

pub(super) struct Row {
    pub label: &'static str,
    actions: &'static [usize],
    axis: Option<(usize, bool)>,
    default: Option<&'static str>,
}

macro_rules! row {
    ($label:literal, $($id:expr),+ ; $axis:literal, $negative:literal) => {
        Row { label: $label, actions: &[$($id),+], axis: Some(($axis, $negative)), default: None }
    };
    ($label:literal, $($id:expr),+ => $default:literal) => {
        Row { label: $label, actions: &[$($id),+], axis: None, default: Some($default) }
    };
    ($label:literal, $($id:expr),+) => {
        Row { label: $label, actions: &[$($id),+], axis: None, default: None }
    };
}

pub(super) const CATEGORIES: &[(&str, &[Row])] = &[
    ("General", &[
        row!("Interact", 101, 102, 122, 150, 153, 677),
        row!("Enter / Exit Vehicle", 50, 169),
        row!("Pickup / Loot", 77),
        row!("Carry / Pickup Carriable", 589, 590, 591, 592),
        row!("Open Equipment Wheel", 74),
        row!("Focus Target / Lock-On", 528),
        row!("Focus Cancel", 532),
        row!("Special Ability / Bullet Time", 59, 374),
        row!("Character Wheel", 40),
        row!("Next Camera", 1),
        row!("Look Behind", 55),
        row!("Phone", 56),
        row!("World Map", 362),
    ]),
    ("On Foot", &[
        row!("Move Forward", 67; 66, true),
        row!("Move Backward", 68; 66, false),
        row!("Move Left", 69; 65, true),
        row!("Move Right", 70; 65, false),
        row!("Sprint (Hold / Double-Tap)", 48),
        row!("Jump / Vault", 49),
        row!("Crouch / Dive", 71),
    ]),
    ("Combat", &[
        row!("Fire / Attack", 51),
        row!("Aim", 52),
        row!("Reload", 89),
        row!("Take Cover", 86),
        row!("Cover Transition", 88),
        row!("Switch Shoulder", 96),
        row!("Switch Firing Mode", 100),
        row!("Toggle Scope / Iron Sight", 84),
        row!("Sniper Zoom In", 80, 82, 468, 470; 79, false),
        row!("Sniper Zoom Out", 81, 83, 469, 471; 79, true),
        row!("Next Weapon", 36),
        row!("Previous Weapon", 37),
        row!("Holster Weapon", 72),
        row!("Detonate", 91),
        row!("Drop Weapon", 106),
        row!("Drop Ammo", 107),
        row!("Melee Attack", 309, 310),
        row!("Heavy Melee", 311),
        row!("Block / Dodge", 315),
    ]),
    ("Driving", &[
        row!("Accelerate", 165, 156; 155, true),
        row!("Brake / Reverse", 166, 157; 155, false),
        row!("Steer Left", 158; 154, true),
        row!("Steer Right", 159; 154, false),
        row!("Handbrake", 170),
        row!("Horn / Nitrous Boost", 177),
        row!("Vehicle Menu", VEHICLE_MENU_INDEX),
        row!("Headlights", 851),
        row!("Duck in Vehicle", 167),
        row!("Vehicle Fire", 163, 187),
        row!("Vehicle Aim", 162, 186),
        row!("Next Radio Station", 173),
        row!("Previous Radio Station", 174),
        row!("Vehicle Next Weapon", 189, 233),
    ]),
    ("Flight", &[
        row!("Throttle Up", 178),
        row!("Throttle Down", 179),
        row!("Yaw Left", 182, 184),
        row!("Yaw Right", 183, 185),
        row!("Roll Left", 219; 218, true),
        row!("Roll Right", 220; 218, false),
        row!("Pitch Up", 226; 224, true),
        row!("Pitch Down", 225; 224, false),
        row!("Aircraft Fire", 230),
        row!("VTOL Mode", 237),
    ]),
    ("Water", &[
        row!("Boat Accelerate", 277),
        row!("Boat Brake", 280),
        row!("Boat Steer Left", 275; 274, true),
        row!("Boat Steer Right", 276; 274, false),
        row!("Submarine Ascend", 251),
        row!("Submarine Descend", 252),
    ]),
    ("Map & Phone", &[
        row!("Map Zoom In", 436; 422, false),
        row!("Map Zoom Out", 435; 422, true),
        row!("Set Destination", 517),
        row!("Place Marker", 519),
        row!("Map POI", 526),
        row!("Map Reset / Right Stick", 524),
        row!("Phone Up", 381),
        row!("Phone Down", 380),
    ]),
    ("Menus & Prompts", &[
        row!("Confirm / Accept", 396, 384, 410, 425 => "Space"),
        row!("Cancel / Back", 64, 397, 426, 460, 650, 671, 676 => "R"),
        row!("Pause Menu", 394),
        row!("Skip Cutscene", 39),
        row!("Radial Slot Next", 15),
        row!("Radial Slot Previous", 16),
        row!("Radial Slot Next (Scroll)", 17),
        row!("Radial Slot Previous (Scroll)", 18),
    ]),
];

fn parts(value: &str) -> impl Iterator<Item = &str> {
    value.split(',').map(str::trim).filter(|key| {
        !key.is_empty() && !key.eq_ignore_ascii_case("none") && !key.eq_ignore_ascii_case("unbound")
    })
}

fn joined(keys: impl Iterator<Item = impl AsRef<str>>) -> String {
    let value = keys.map(|key| key.as_ref().to_owned()).collect::<Vec<_>>().join(", ");
    if value.is_empty() { "none".into() } else { value }
}

impl Row {
    pub fn slots(&self) -> [String; 2] {
        let value = action_binding(self.actions[0]);
        let mut sources = parts(&value);
        std::array::from_fn(|_| sources.next().unwrap_or_default().to_owned())
    }

    pub fn edit_slot(&self, slot: usize, key: Option<&str>, edits: &mut BTreeMap<usize, String>) -> Result<(), &'static str> {
        let base = action_binding(self.actions[0]);
        let mut keys: Vec<_> = parts(&base).collect();
        if slot > keys.len() {
            return Err("Set the primary binding first.");
        }
        if let Some(key) = key {
            if slot == keys.len() { keys.push(key); } else { keys[slot] = key; }
        } else if slot < keys.len() {
            keys.remove(slot);
        } else {
            return Ok(());
        }
        let mut unique = Vec::new();
        for key in keys {
            if !unique.iter().any(|old: &&str| {
                old.eq_ignore_ascii_case(key)
                    || action_key_vk(key).is_some_and(|vk| action_key_vk(old) == Some(vk))
            }) { unique.push(key); }
        }
        let value = joined(unique.into_iter());
        for &action in self.actions { edits.insert(action, value.clone()); }
        self.edit_axis(&value, edits);
        Ok(())
    }

    pub fn reset(&self, edits: &mut BTreeMap<usize, String>) {
        for &action in self.actions {
            edits.insert(action, self.default.unwrap_or_else(|| action_default(action)).into());
        }
        if let Some((axis, negative)) = self.axis {
            let default = joined(parts(action_default(axis)).filter_map(|key| {
                if negative { key.strip_prefix('-') } else { (!key.starts_with('-')).then_some(key) }
            }));
            self.edit_axis(&default, edits);
        }
    }

    fn edit_axis(&self, value: &str, edits: &mut BTreeMap<usize, String>) {
        if let Some((axis, negative)) = self.axis {
            let current = edits.get(&axis).cloned().unwrap_or_else(|| action_binding(axis));
            let other = parts(&current).filter(|key| key.starts_with('-') != negative).map(str::to_owned);
            let replacement = parts(value).map(|key| {
                let key = key.trim_start_matches('-');
                if negative { format!("-{key}") } else { key.into() }
            });
            edits.insert(axis, joined(other.chain(replacement)));
        }
    }
}
