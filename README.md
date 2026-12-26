# larp-kbm-mod

Standalone drop-in `.dll` mod that brings **Larpcity's official direct-action keyboard & mouse (KBM) adaptation**—including direct game-action bindings, map/menu mouse controls, vehicle camera handling, and live keyboard/controller button prompts—to third-party Larp-based launchers (**Vodka**, **Tequila**, **Larp-more-better**, and **Larp** itself).

No launcher executable modifications are required.

## Features

- **Drop-in compatibility**: Works out of the box with Vodka, Tequila, Larp-more-better, and Larp without patching the launcher binary.
- **Direct-action KBM**: Uses Larpcity's official direct-action input layer (`crates/larp-hle`) rather than synthetic gamepad emulation.
- **Full map & UI mouse support**: Native mouse cursor, drag panning, wheel zoom, click/right-click on the map, plus scroll-wheel navigation across menus and phone screens.
- **Live dynamic button prompts**: Automatic PC keycap / PlayStation / Nintendo / Xbox prompt switching based on the last active input device.
- **Host F10 / F9 coexistence**: Preserves the host launcher's native `F10` settings menu and `F9` performance HUD while keeping mouse clicks working inside `F10`.
- **Configurable via `controls.ini`**: Customize any key, mouse button, or wheel binding via plain-text INI.
- **Live DLL hot-reload hooks**: Exports `tequila_mod_init`, `tequila_mod_keep_mapped`, and `tequila_mod_shutdown` for launchers with `mods\` DLL shadow-copy hot-reload.

## Installation

1. Build the DLL from source below.
2. Place the DLL into your launcher's `mods` directory:
   - **Tequila**: `Tequila\mods\larp_direct_action_kbm.dll`
   - **Vodka**: `Vodka\bin\mods\larp_direct_action_kbm.dll`
   - **Larp / Larp-more-better**: `Larp\bin\mods\larp_direct_action_kbm.dll` (or `Larp\mods\`)
3. Launch the game normally.

> If the host launcher already has Larpcity's built-in direct-action KBM active, `larp_direct_action_kbm.dll` detects it automatically and stands down.

## Configuration (`controls.ini`)

- **Keybindings**: Edit `controls.ini` (see [`docs/controls.example.ini`](docs/controls.example.ini)) in either:
  1. `mods\controls.ini` next to `larp_direct_action_kbm.dll` (highest priority when `LARP_CONTROLS_INI` is unset),
  2. the launcher root directory (`controls.ini`), or
  3. a custom path via `LARP_CONTROLS_INI=<path>`.

  If no `controls.ini` exists, an existing Vodka/Tequila `bindings.ini` is translated automatically, or built-in PC defaults are used.
- **F8 key bindings**: Open the English editor to change primary and alternate bindings or reset rows and categories. Game prompts update live. Close with F8 or X to return to the game.
- **Button prompt style**: Defaults to live auto-switching. Override with `LARP_PROMPTS=keys|playstation|nintendo|xbox|auto`.
- **Temporarily disable**: Set `LARP_KBM_MOD=0` without deleting the DLL.
<img width="960" height="680" alt="image" src="https://github.com/user-attachments/assets/8bedf6b9-f660-4f5b-8225-65ab1d2ea5a8" />

## Building from Source

Requires the Rust toolchain matching `rust-toolchain.toml` on Windows (MSVC).

```powershell
cargo build --locked --release -p larp-kbm-mod
```

The compiled mod DLL is written to:

```text
target\release\larp_direct_action_kbm.dll
```

## Credits & License

Built on top of **Larpcity's official `larp` direct-action KBM implementation** (`crates/larp-hle`, `crates/larp-game`, `crates/larp-loader`). This repository is a standalone snapshot. Original source notices and third-party licenses are retained. See the [Larpcity upstream project](https://git.larpcity.xyz/larpcity/larp) for history and authorship.

See [`crates/larp-kbm-mod/README.md`](crates/larp-kbm-mod/README.md) for crate-level details and hot-reload export documentation.

Distributed under [GPL-3.0-or-later](LICENSE). Vendored components retain their own license notices.
