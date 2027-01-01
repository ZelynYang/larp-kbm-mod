# `larp-kbm-mod` (Direct-Action KBM Mod)

Standalone `.dll` mod packaging Larpcity's official direct-action keyboard & mouse controls, map/menu mouse support, and live keyboard/controller button prompts for **Larp-more-better**, **Vodka / Vodka-Continued**, **Tequila**, and **CNF**.

## Build

Build all four compile-time isolated host variants in one command:

```powershell
.\crates\larp-kbm-mod\build-hosts.ps1
```

Or build an individual host variant directly:

```powershell
cargo build --release --locked -p larp-kbm-mod --no-default-features --features host-lmb
cargo build --release --locked -p larp-kbm-mod --no-default-features --features host-vodka
cargo build --release --locked -p larp-kbm-mod --no-default-features --features host-tequila
cargo build --release --locked -p larp-kbm-mod --no-default-features --features host-cnf
```

Outputs in `target\release-hosts\`:
- `larp_direct_action_kbm_lmb.dll` (`host-lmb`)
- `larp_direct_action_kbm_vodka.dll` (`host-vodka`)
- `larp_direct_action_kbm_tequila.dll` (`host-tequila`)
- `cnf\avrt.dll` (`host-cnf`, drop-in `avrt.dll` proxy)

## Install (Out of the Box)

- **Larp / Larp-more-better**: `Larp\bin\mods\larp_direct_action_kbm_lmb.dll` (or `Larp\mods\`)
- **Vodka / Vodka-Continued**: `Vodka\bin\mods\larp_direct_action_kbm_vodka.dll` (or `Vodka-Continued\mods\`)
- **Tequila**: `Tequila\mods\larp_direct_action_kbm_tequila.dll`
- **CNF**: `cnf\bin\avrt.dll` (drop-in proxy next to `cnf.exe`, then run `launch.cmd`)

Keep only one KBM mod DLL in your launcher's `mods\` folder. No changes to the launcher executable are required.

## Configuration (`controls.ini`)

- **In-game key binding editor (`F5`)**: press **`F5`** during gameplay (while the host `F10` menu is closed) to open or close the standalone English **Key Bindings** popup with HUD-matched keycaps and vector mouse icons; changes save directly to `controls.ini`.
- **Custom keybindings**: edit `controls.ini` (see `docs/controls.example.ini`) placed either next to the DLL in `mods\`, in the launcher root folder, or via `LARP_CONTROLS_INI=<path>`. If no `controls.ini` is present, an existing Vodka/Tequila `bindings.ini` is translated automatically, or built-in PC defaults are used.
- **Button prompts**: defaults to live auto-switching (PC keyboard/mouse prompts when using KBM, PlayStation/Nintendo/Xbox prompts when using a controller). Override with `LARP_PROMPTS=keys|playstation|nintendo|xbox|auto`.
- **Host F10 menu**: native launcher `F10` / `F9` overlays continue to work normally; mouse input is automatically forwarded to the host while `F10` is open.
- **Disable without deleting**: set `LARP_KBM_MOD=0`.

## Live Hot-Reload Support

For development builds of launchers that support `mods\` DLL shadow-copy hot-reload, `larp_direct_action_kbm.dll` exports:

- `tequila_mod_init()` — synchronous bootstrap barrier ensuring hooks install before the title's main thread runs.
- `tequila_mod_keep_mapped() -> u32` — keeps prior revisions mapped so live `IGameInput*` COM vtables remain valid across reloads.
- `tequila_mod_shutdown()` — unsubclasses `WNDPROC`, restores the `GameInputCreate` IAT slot, and restores all patched title code/vtable hook sites cleanly before the next revision loads.
