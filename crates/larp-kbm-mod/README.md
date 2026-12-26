# `larp-kbm-mod` (Direct-Action KBM Mod)

Standalone `.dll` mod packaging Larpcity's official direct-action keyboard & mouse controls, map/menu mouse support, and live keyboard/controller button prompts for third-party Larp-based launchers (**Vodka**, **Tequila**, **Larp-more-better**, and **Larp**).

## Build

```powershell
cargo build --release -p larp-kbm-mod
```

Output DLL: `target\release\larp_direct_action_kbm.dll`

## Install (Out of the Box)

Copy `larp_direct_action_kbm.dll` into your launcher's `mods` folder:

- **Tequila**: `Tequila\mods\larp_direct_action_kbm.dll`
- **Vodka**: `Vodka\bin\mods\larp_direct_action_kbm.dll`
- **Larp / Larp-more-better**: `Larp\bin\mods\larp_direct_action_kbm.dll` (or `Larp\mods\`)

No changes to the launcher executable are required.

## Configuration (`controls.ini`)

- **F8 Key Bindings**: open the English binding editor. Use Q/E to change category, arrows to select a row and slot, Enter to capture a key or mouse input, Delete to clear, and Esc to cancel or close. Click a slot, Reset Row or Reset Category to use the page with the mouse. Changes save to `controls.ini` and refresh keyboard prompts live.
- **Custom keybindings**: edit `controls.ini` (see `docs/controls.example.ini`) placed either next to the DLL in `mods\`, in the launcher root folder, or via `LARP_CONTROLS_INI=<path>`. If no `controls.ini` is present, an existing Vodka/Tequila `bindings.ini` is translated automatically, or built-in PC defaults are used.
- **Button prompts**: defaults to live auto-switching (PC keyboard/mouse prompts when using KBM, PlayStation/Nintendo/Xbox prompts when using a controller). Override with `LARP_PROMPTS=keys|playstation|nintendo|xbox|auto`.
- **Host F10 menu**: native launcher `F10` / `F9` overlays continue to work normally; mouse input is automatically forwarded to the host while `F10` is open.
- **Disable without deleting**: set `LARP_KBM_MOD=0`.

## Live Hot-Reload Support

For development builds of launchers that support `mods\` DLL shadow-copy hot-reload, `larp_direct_action_kbm.dll` exports:

- `tequila_mod_init()` — synchronous bootstrap barrier ensuring hooks install before the title's main thread runs.
- `tequila_mod_keep_mapped() -> u32` — keeps prior revisions mapped so live `IGameInput*` COM vtables remain valid across reloads.
- `tequila_mod_shutdown()` — unsubclasses `WNDPROC`, restores the `GameInputCreate` IAT slot, and restores all patched title code/vtable hook sites cleanly before the next revision loads.
