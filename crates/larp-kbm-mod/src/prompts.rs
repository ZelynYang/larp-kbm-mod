//! On-screen button prompt hook setup for the standalone KBM mod.
//!
//! Mirrors `apps/larp/src/run.rs`'s prompt selection (`LARP_PROMPTS=auto|keys|
//! playstation|nintendo|xbox`), defaulting to live auto-switching with direct-
//! action PC key-cap prompts whenever keyboard/mouse is used.

use larp_game::prompts::Style;
use larp_hle::modules::gameinput::{self, LastInput};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PromptsAsked {
    Auto,
    Xbox,
    Forced(Style),
}

/// Parses a `LARP_PROMPTS` environment variable value.
pub fn parse_prompts_env(value: Option<&str>) -> PromptsAsked {
    let normalized = value.unwrap_or_default().trim().to_ascii_lowercase();
    match normalized.as_str() {
        "0" | "off" | "xbox" | "pad" | "none" => PromptsAsked::Xbox,
        "playstation" | "ps" | "dualsense" => PromptsAsked::Forced(Style::PlayStation),
        "nintendo" | "switch" | "switch-pro" => PromptsAsked::Forced(Style::Nintendo),
        "keys" | "keycaps" | "keyboard" | "kb" => PromptsAsked::Forced(Style::KeyCaps),
        _ => PromptsAsked::Auto,
    }
}

/// Picks the live prompt style given the last active input device.
pub fn follow_last_input(last: Option<LastInput>, at_start: Option<Style>) -> Option<Style> {
    match last {
        Some(LastInput::KeyboardMouse) => Some(Style::KeyCaps),
        Some(LastInput::PlayStationPad) => Some(Style::PlayStation),
        Some(LastInput::NintendoPad) => Some(Style::Nintendo),
        Some(LastInput::Pad) => None,
        None => at_start,
    }
}

/// Installs the direct-action prompt hook on `title`.
#[cfg(windows)]
pub fn install(title: &crate::title::TitleImage, saved_prompts_env: Option<&str>) {
    let asked = parse_prompts_env(saved_prompts_env);
    let (styles, pick, label): (Vec<Style>, larp_game::prompts::hook::Pick, &str) = match asked {
        PromptsAsked::Xbox => return,
        PromptsAsked::Forced(style) => {
            let label = match style {
                Style::KeyCaps => "Keyboard key caps",
                Style::PlayStation => "PlayStation symbols",
                Style::Nintendo => "Nintendo labels",
            };
            (vec![style], Box::new(move || Some(style)), label)
        }
        PromptsAsked::Auto => {
            let at_start = if gameinput::playstation_pad_present() {
                Some(Style::PlayStation)
            } else if gameinput::xinput_pad_present() {
                None
            } else {
                Some(Style::KeyCaps)
            };
            (
                vec![Style::KeyCaps, Style::PlayStation, Style::Nintendo],
                Box::new(move || follow_last_input(gameinput::last_input(), at_start)),
                "Following the last device used",
            )
        }
    };

    if styles.contains(&Style::KeyCaps) {
        larp_game::prompts::use_action_keys(
            gameinput::action_prompt_bindings(),
            gameinput::keyboard_prompts_active,
        );
    }

    // SAFETY: `title.module` is the verified mapped title image matching `title.info`.
    let loaded = unsafe {
        larp_loader::LoadedImage::from_loaded_module(
            title.module,
            title.path.clone(),
            title.info.clone(),
        )
    };
    let offsets = larp_game::KNOWN_BUILDS[0].key_prompts;
    // SAFETY: conflicting prompt hooks have been restored and `loaded` matches build 1.0.2.1.
    match unsafe { larp_game::prompts::hook::install(&loaded, offsets, styles, pick) } {
        Ok(()) => eprintln!("[larp-kbm-mod] prompts ({label}): hook placed"),
        Err(refused) => eprintln!("[larp-kbm-mod] prompts ({label}): {refused}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_prompts_env_values() {
        assert_eq!(parse_prompts_env(None), PromptsAsked::Auto);
        assert_eq!(parse_prompts_env(Some("")), PromptsAsked::Auto);
        assert_eq!(parse_prompts_env(Some("auto")), PromptsAsked::Auto);
        assert_eq!(parse_prompts_env(Some("keys")), PromptsAsked::Forced(Style::KeyCaps));
        assert_eq!(parse_prompts_env(Some("dualsense")), PromptsAsked::Forced(Style::PlayStation));
        assert_eq!(parse_prompts_env(Some("switch")), PromptsAsked::Forced(Style::Nintendo));
        assert_eq!(parse_prompts_env(Some("xbox")), PromptsAsked::Xbox);
        assert_eq!(parse_prompts_env(Some("0")), PromptsAsked::Xbox);
    }

    #[test]
    fn live_prompts_follow_last_device() {
        assert_eq!(
            follow_last_input(Some(LastInput::KeyboardMouse), None),
            Some(Style::KeyCaps)
        );
        assert_eq!(
            follow_last_input(Some(LastInput::PlayStationPad), Some(Style::KeyCaps)),
            Some(Style::PlayStation)
        );
        assert_eq!(
            follow_last_input(Some(LastInput::NintendoPad), Some(Style::KeyCaps)),
            Some(Style::Nintendo)
        );
        assert_eq!(
            follow_last_input(Some(LastInput::Pad), Some(Style::KeyCaps)),
            None
        );
        assert_eq!(
            follow_last_input(None, Some(Style::KeyCaps)),
            Some(Style::KeyCaps)
        );
    }
}
