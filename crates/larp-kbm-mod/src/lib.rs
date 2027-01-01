//! Standalone direct-action keyboard and mouse mod DLL for Larp, Vodka, and Tequila.
//!
//! Drop the built `larp_direct_action_kbm.dll` into `Larp/bin/mods/`,
//! `Vodka/bin/mods/`, or `Tequila/mods/` to enable direct-action keyboard &
//! mouse controls, map/menu mouse handling, and live keyboard/controller button
//! prompts out of the box without modifying the host launcher.
//!
//! Set `LARP_KBM_MOD=0` to disable this mod without removing the DLL.

#[cfg(all(windows, feature = "host-cnf"))]
pub mod cnf_proxy;
pub mod hints_overlay;
#[cfg(any(feature = "host-lmb", feature = "host-vodka", feature = "host-cnf"))]
pub mod iat;
#[cfg(any(feature = "host-tequila", feature = "host-vodka"))]
pub mod native_pad;
pub mod prompts;
pub mod title;
pub mod window;
#[cfg(windows)]
mod ui;

/// Compile-time host profile identifier logged on startup.
pub const fn host_profile() -> &'static str {
    match (
        cfg!(feature = "host-lmb"),
        cfg!(feature = "host-vodka"),
        cfg!(feature = "host-tequila"),
        cfg!(feature = "host-cnf"),
    ) {
        (true, false, false, false) => "lmb",
        (false, true, false, false) => "vodka",
        (false, false, true, false) => "tequila",
        (false, false, false, true) => "cnf",
        _ => "multi",
    }
}

#[cfg(windows)]
mod entry {
    use std::ffi::{OsString, c_void};
    use std::os::windows::ffi::{OsStrExt, OsStringExt};
    use std::path::PathBuf;
    use std::sync::OnceLock;
    #[cfg(any(feature = "host-lmb", feature = "host-vodka", feature = "host-cnf"))]
    use std::sync::atomic::AtomicU32;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    use std::time::{Duration, Instant};

    use windows_sys::Win32::Foundation::HMODULE;
    use windows_sys::core::BOOL;

    #[cfg(any(feature = "host-lmb", feature = "host-vodka", feature = "host-cnf"))]
    use crate::iat;
    #[cfg(any(feature = "host-tequila", feature = "host-vodka"))]
    use crate::native_pad;
    use crate::{prompts, title, window};

    const DLL_PROCESS_ATTACH: u32 = 1;
    const DLL_PROCESS_DETACH: u32 = 0;

    static SELF_MODULE: AtomicUsize = AtomicUsize::new(0);
    static SAVED_PROMPTS: OnceLock<Option<String>> = OnceLock::new();
    #[cfg(any(feature = "host-lmb", feature = "host-vodka", feature = "host-cnf"))]
    static GAMEINPUT_IAT_BASE: AtomicUsize = AtomicUsize::new(0);
    #[cfg(any(feature = "host-lmb", feature = "host-vodka", feature = "host-cnf"))]
    static GAMEINPUT_IAT_RVA: AtomicU32 = AtomicU32::new(0);
    #[cfg(any(feature = "host-lmb", feature = "host-vodka", feature = "host-cnf"))]
    static GAMEINPUT_IAT_ORIG: AtomicUsize = AtomicUsize::new(0);
    #[cfg(feature = "host-lmb")]
    static HOST_BRIDGE_SETTER: AtomicUsize = AtomicUsize::new(0);
    static BOOTSTRAP_READY: AtomicBool = AtomicBool::new(false);
    static EARLY_MOD_LOAD: AtomicBool = AtomicBool::new(false);

    #[cfg(any(feature = "host-tequila", feature = "host-lmb"))]
    fn wait_for_bootstrap() {
        let deadline = Instant::now() + Duration::from_secs(5);
        while !BOOTSTRAP_READY.load(Ordering::Acquire) && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// Called by Tequila's mod loader immediately after `LoadLibraryW` (outside
    /// the OS loader lock and before the title main thread starts). Waits for
    /// `bootstrap()` to finish restoring host hooks and installing direct-action
    /// KBM + prompt hooks so the boot screen never races with stock host prompts.
    #[cfg(feature = "host-tequila")]
    #[unsafe(no_mangle)]
    pub extern "system" fn tequila_mod_init() {
        wait_for_bootstrap();
    }

    #[cfg(feature = "host-lmb")]
    #[unsafe(no_mangle)]
    pub extern "system" fn larp_kbm_mod_init() -> u32 {
        wait_for_bootstrap();
        u32::from(HOST_BRIDGE_SETTER.load(Ordering::Acquire) != 0)
    }

    /// Tells Tequila's mod hot-reload host to keep this DLL mapped after
    /// `tequila_mod_shutdown` so any live `IGameInput*` COM vtable pointer
    /// held by the title never faults while the newer revision takes over hooks.
    #[cfg(feature = "host-tequila")]
    #[unsafe(no_mangle)]
    pub extern "system" fn tequila_mod_keep_mapped() -> u32 {
        1
    }

    /// Cleanly tears down window subclassing, F10 overlay, IAT hook, and all
    /// patched title code sites before a newer revision of this DLL loads.
    #[cfg(feature = "host-tequila")]
    #[unsafe(no_mangle)]
    pub extern "system" fn tequila_mod_shutdown() {
        set_env("LARP_KBM_MOD_RELOADING", "1");
        crate::ui::close();
        crate::hints_overlay::shutdown();
        native_pad::uninstall();
        larp_hle::modules::gameinput::mouse::stop_raw_thread();
        window::shutdown();
        #[cfg(feature = "host-lmb")]
        {
            let setter = HOST_BRIDGE_SETTER.swap(0, Ordering::AcqRel);
            if setter != 0 {
                // SAFETY: the registered host runtime remains mapped throughout shutdown.
                let set: unsafe extern "system" fn(usize) -> u32 =
                    unsafe { std::mem::transmute(setter) };
                unsafe { set(0) };
            }
        }
        #[cfg(any(feature = "host-lmb", feature = "host-vodka", feature = "host-cnf"))]
        {
            let base = GAMEINPUT_IAT_BASE.swap(0, Ordering::AcqRel);
            let iat_rva = GAMEINPUT_IAT_RVA.swap(0, Ordering::AcqRel);
            let orig_iat = GAMEINPUT_IAT_ORIG.swap(0, Ordering::AcqRel);
            if base != 0 && iat_rva != 0 && orig_iat != 0 {
                // SAFETY: restoring the previously saved `GameInputCreate` IAT slot.
                let _ = unsafe { iat::write_iat_slot(base, iat_rva, orig_iat) };
            }
        }
        let self_mod = SELF_MODULE.load(Ordering::Acquire) as HMODULE;
        if let Some(title_img) = title::find_title_module(self_mod) {
            let restored = title::restore_all_mod_hooks(&title_img);
            eprintln!("[larp-kbm-mod] hot-reload shutdown: restored {restored} hook site(s)");
        }
        std::thread::sleep(Duration::from_millis(60));
    }

    #[unsafe(no_mangle)]
    pub unsafe extern "system" fn DllMain(
        hinst: HMODULE,
        reason: u32,
        reserved: *mut c_void,
    ) -> BOOL {
        match reason {
            DLL_PROCESS_ATTACH => {
                // SAFETY: valid module handle from the OS loader.
                unsafe {
                    windows_sys::Win32::System::LibraryLoader::DisableThreadLibraryCalls(hinst);
                }
                SELF_MODULE.store(hinst as usize, Ordering::Release);

                if env_is_zero("LARP_KBM_MOD") {
                    return 1;
                }

                let reloading = read_env("LARP_KBM_MOD_RELOADING").as_deref() == Some("1");
                // Capture the user's original LARP_PROMPTS before we silence host
                // prompt hooks on cold start, and preserve it across hot-reloads.
                let orig_prompts = if reloading {
                    read_env("LARP_KBM_MOD_SAVED_PROMPTS")
                } else {
                    let orig = read_env("LARP_PROMPTS");
                    if let Some(ref val) = orig {
                        set_env("LARP_KBM_MOD_SAVED_PROMPTS", val);
                    }
                    orig
                };
                let _ = SAVED_PROMPTS.set(orig_prompts);

                // Early-load launchers (Vodka, Larp) load mods before `run::run`.
                // Turning off their older built-in mnk / nativekbm hooks avoids
                // hook races and double-hooking; deferred launchers (Tequila)
                // already have the title mapped and are handled via disk-PE restore.
                let early_mod_load = !title::is_title_mapped(hinst);
                EARLY_MOD_LOAD.store(early_mod_load, Ordering::Release);
                if early_mod_load {
                    set_env("LARP_CONTROLS", "direct");
                    set_env("LARP_MNK", "0");
                    set_env("LARP_NATIVE_KBM", "0");
                }
                // Always silence host built-in prompts & raw-mouse thread on cold
                // start (including Tequila Native where the title is the main exe
                // and already mapped during `DllMain`).
                if !reloading {
                    set_env("LARP_PROMPTS", "0");
                }
                set_env("LARP_MOUSE_RAW_THREAD", "0");
                set_env("LARP_RAWINPUT_THREAD", "0");

                let _ = std::thread::Builder::new()
                    .name("larp-kbm-mod".into())
                    .spawn(bootstrap);
            }
            DLL_PROCESS_DETACH => {
                // Only tear down on explicit FreeLibrary; on process exit the OS
                // reclaims threads and handles cleanly.
                if reserved.is_null() {
                    larp_hle::modules::gameinput::shutdown();
                }
            }
            _ => {}
        }
        1
    }

    fn boot_log(msg: &str) {
        eprintln!("[larp-kbm-mod] {msg}");
    }

    #[cfg(feature = "host-vodka")]
    fn legacy_vodka_host() -> bool {
        let Ok(exe) = std::env::current_exe() else { return false };
        let Some(name) = exe.file_name().and_then(|n| n.to_str()) else { return false };
        if !name.eq_ignore_ascii_case("vodka.exe")
            && !name.eq_ignore_ascii_case("vodka-continued.exe")
        {
            return false;
        }
        let Ok(bytes) = std::fs::read(exe) else { return false };
        let marker = b"native actions: hooked input update";
        bytes.windows(marker.len()).any(|window| window == marker)
    }

    #[cfg(feature = "host-vodka")]
    fn executable_address(address: usize) -> bool {
        use windows_sys::Win32::System::Memory::{
            MEM_COMMIT, MEMORY_BASIC_INFORMATION, PAGE_EXECUTE, PAGE_EXECUTE_READ,
            PAGE_EXECUTE_READWRITE, PAGE_EXECUTE_WRITECOPY, PAGE_GUARD, VirtualQuery,
        };
        let mut info: MEMORY_BASIC_INFORMATION = unsafe { std::mem::zeroed() };
        // SAFETY: VirtualQuery only inspects the address and writes to the valid local structure.
        let size = unsafe {
            VirtualQuery(address as *const c_void, &mut info, std::mem::size_of_val(&info))
        };
        size != 0 && info.State == MEM_COMMIT && info.Protect & PAGE_GUARD == 0
            && matches!(info.Protect & 0xff, PAGE_EXECUTE | PAGE_EXECUTE_READ | PAGE_EXECUTE_READWRITE | PAGE_EXECUTE_WRITECOPY)
    }

    #[cfg(feature = "host-lmb")]
    fn larp_more_better_host() -> bool {
        let Ok(exe) = std::env::current_exe() else { return false };
        if !exe.file_name().and_then(|name| name.to_str()).is_some_and(|name| name.eq_ignore_ascii_case("larp.exe")) {
            return false;
        }
        let Some(dir) = exe.parent() else { return false };
        let Ok(runtime) = std::fs::read(dir.join("larp_runtime.dll")) else { return false };
        let marker = b"loaded controls from lmb.toml";
        runtime.windows(marker.len()).any(|window| window == marker)
    }

    #[cfg(feature = "host-lmb")]
    fn host_bridge_setter() -> Option<unsafe extern "system" fn(usize) -> u32> {
        use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
        use windows_sys::Win32::System::LibraryLoader::GetProcAddress;
        let name: Vec<u16> = "larp_runtime.dll\0".encode_utf16().collect();
        // SAFETY: the module name is NUL-terminated and remains alive for the query.
        let module = unsafe { GetModuleHandleW(name.as_ptr()) };
        if module.is_null() { return None; }
        // SAFETY: the module is live and the export name is NUL-terminated.
        let address = unsafe { GetProcAddress(module, b"larp_set_external_pad_callback\0".as_ptr()) }?;
        // SAFETY: the named host export has this ABI.
        Some(unsafe { std::mem::transmute(address) })
    }

    #[cfg(feature = "host-lmb")]
    unsafe extern "system" fn sample_host_pad(flags: u32, out: *mut larp_hle::modules::gameinput::NativeDirectPad) -> i32 {
        if out.is_null() { return 0; }
        window::set_host_overlay_state(flags & 1 != 0);
        let sample = std::panic::catch_unwind(|| larp_hle::modules::gameinput::sample_host_bridge(flags & 1 != 0, flags & 2 != 0, flags & 4 != 0));
        match sample {
            Ok(pad) => {
                // SAFETY: the host provides writable storage for one pad state.
                unsafe { out.write(pad) };
                1
            }
            Err(_) => 0,
        }
    }

    fn bootstrap() {
        let self_mod = SELF_MODULE.load(Ordering::Acquire) as HMODULE;
        boot_log(&format!(
            "bootstrap start profile={} mod={:#x}",
            crate::host_profile(),
            self_mod as usize
        ));
        configure_controls_ini(self_mod);

        #[cfg(feature = "host-tequila")]
        let reloading = read_env("LARP_KBM_MOD_RELOADING").as_deref() == Some("1");
        #[cfg(not(feature = "host-tequila"))]
        let reloading = false;
        #[cfg(feature = "host-vodka")]
        let legacy_vodka = EARLY_MOD_LOAD.load(Ordering::Acquire) && !reloading && legacy_vodka_host();
        #[cfg(not(feature = "host-vodka"))]
        let legacy_vodka = false;
        #[cfg(feature = "host-vodka")]
        if legacy_vodka {
            boot_log("legacy Vodka host detected; installing before the title starts");
        }
        let saved_prompts = SAVED_PROMPTS.get().and_then(|v| v.as_deref());
        #[cfg(feature = "host-tequila")]
        let mut prompts_installed_early = false;
        #[cfg(not(feature = "host-tequila"))]
        let prompts_installed_early = false;

        // On Tequila Native cold start (`start.rs:200`), `mods::load_mods()` runs
        // BEFORE `tequila_input::install` and BEFORE any title thread exists.
        // Because `DllMain` already set `LARP_PROMPTS=0`, Tequila Native's own
        // `prompts::install` is a no-op. Installing our prompt hooks right here
        // and unblocking `tequila_mod_init()` guarantees EVERY Scaleform movie
        // (including `pause_menu` and `hud_quick_select`) gets our rewritten
        // `input_icons.gfx`, while eliminating the 5 s `tequila_mod_init` stall.
        #[cfg(feature = "host-tequila")]
        if !reloading && let Some(early_title) = title::find_title_module(self_mod) {
            let has_named_gi = {
                #[cfg(any(feature = "host-lmb", feature = "host-vodka", feature = "host-cnf"))]
                {
                    // SAFETY: `early_title.base..+size` is the mapped retail title image.
                    let image_slice = unsafe {
                        std::slice::from_raw_parts(early_title.base as *const u8, early_title.size)
                    };
                    iat::find_import_iat_rva(image_slice, "GameInputCreate").is_some()
                }
                #[cfg(not(any(feature = "host-lmb", feature = "host-vodka", feature = "host-cnf")))]
                {
                    false
                }
            };
            if !has_named_gi && !title::host_already_hooked_direct_actions(&early_title) {
                set_env("LARP_CONTROLS", "direct");
                set_env("LARP_MNK", "1");
                set_env("LARP_MAP_MOUSE", "full");
                set_env("LARP_NATIVE_KBM", "0");
                let _ = larp_hle::modules::gameinput::mouse::controls_mode();
                let _ = larp_hle::modules::gameinput::mouse::mnk_enabled();
                prompts::install(&early_title, saved_prompts);
                prompts_installed_early = true;
                BOOTSTRAP_READY.store(true, Ordering::Release);
                boot_log(&format!(
                    "early Tequila Native prompts installed before host init (base {:#x})",
                    early_title.base
                ));
            }
        }

        let started = Instant::now();
        let deadline = started + Duration::from_secs(120);
        let mut saw_title = prompts_installed_early;
        let (title_img, gameinput_iat_rva) = loop {
            if let Some(found) = title::find_title_module(self_mod) {
                saw_title = true;
                let is_native = {
                    #[cfg(any(feature = "host-tequila", feature = "host-vodka"))]
                    {
                        // SAFETY: `found.base` is the verified retail 1.0.2.1 title image.
                        unsafe { native_pad::is_tequila_native(found.base) }
                    }
                    #[cfg(not(any(feature = "host-tequila", feature = "host-vodka")))]
                    {
                        false
                    }
                };
                let bound_iat: Option<u32> = {
                    #[cfg(any(feature = "host-lmb", feature = "host-vodka", feature = "host-cnf"))]
                    {
                        // SAFETY: `found.base..found.base + found.size` is the mapped title image.
                        let image_slice = unsafe {
                            std::slice::from_raw_parts(found.base as *const u8, found.size)
                        };
                        iat::find_import_iat_rva(image_slice, "GameInputCreate").filter(|&rva| {
                            // SAFETY: `rva` was validated to lie inside the mapped image.
                            let address = unsafe { iat::read_iat_slot(found.base, rva) };
                            #[cfg(feature = "host-vodka")]
                            if legacy_vodka {
                                return executable_address(address);
                            }
                            address > 0x10000 && (address & (1usize << 63)) == 0
                        })
                    }
                    #[cfg(not(any(feature = "host-lmb", feature = "host-vodka", feature = "host-cnf")))]
                    {
                        None
                    }
                };
                if is_native || bound_iat.is_some() {
                    boot_log(&format!(
                        "found title base={:#x} is_tequila_native={is_native} iat={bound_iat:?}",
                        found.base
                    ));
                    break (found, bound_iat);
                }
            }
            // Only time out if no retail title image was ever mapped. Once the
            // title image is present (e.g. Vodka-Continued / Tequila Native
            // running multi-minute offline pipeline compilation before play),
            // keep waiting at low frequency until host input hooks are placed.
            if !saw_title && Instant::now() >= deadline {
                boot_log("timed out waiting for retail title image");
                return;
            }
            let wait = if cfg!(feature = "host-cnf") && saw_title {
                2
            } else if started.elapsed() >= Duration::from_secs(5) {
                50
            } else {
                5
            };
            std::thread::sleep(Duration::from_millis(wait));
        };

        if reloading {
            #[cfg(feature = "host-tequila")]
            {
                set_env("LARP_KBM_MOD_RELOADING", "0");
                let restored = title::restore_all_mod_hooks(&title_img);
                boot_log(&format!("hot-reload takeover: restored {restored} hook site(s)"));
            }
        } else {
            #[cfg(any(feature = "host-tequila", feature = "host-vodka"))]
            if gameinput_iat_rva.is_none() {
                // Wait briefly for `tequila_input::install` to finish placing
                // `mouselook`/`vehicle`/`native_actions` (`0x0223_2ff0` is last).
                let wait_until = Instant::now() + Duration::from_millis(120);
                while Instant::now() < wait_until {
                    let native_actions_live = unsafe {
                        std::slice::from_raw_parts((title_img.base + 0x0223_2ff0) as *const u8, 5)
                    };
                    if native_actions_live[0] == 0xE9 || native_actions_live[0] == 0xFF {
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(2));
                }
            }
            if EARLY_MOD_LOAD.load(Ordering::Acquire) && !legacy_vodka {
                let deadline = Instant::now() + Duration::from_secs(5);
                while !title::host_already_hooked_direct_actions(&title_img)
                    && Instant::now() < deadline
                {
                    std::thread::sleep(Duration::from_millis(2));
                }
                if title::host_already_hooked_direct_actions(&title_img) {
                    std::thread::sleep(Duration::from_millis(120));
                    boot_log("host direct-action hook is in place; taking input hooks over after startup");
                } else {
                    boot_log("host direct-action hook not seen; installing input hooks directly");
                }
            } else if !legacy_vodka && title::host_already_hooked_direct_actions(&title_img) {
                boot_log("host already installed direct-action KBM; standing down");
                BOOTSTRAP_READY.store(true, Ordering::Release);
                return;
            }
        }

        // 1. Force our DLL's own `controls_mode()`, `mnk_enabled()`, and
        //    `raw_thread_wanted()` caches to initialize as Direct + MNK + raw-thread
        //    BEFORE we silence `LARP_MNK` / `LARP_MOUSE_RAW_THREAD` for the host.
        set_env("LARP_CONTROLS", "direct");
        if !legacy_vodka {
            set_env("LARP_MNK", "1");
        }
        set_env("LARP_MAP_MOUSE", "full");
        set_env("LARP_NATIVE_KBM", "0");
        if legacy_vodka {
            larp_hle::modules::gameinput::mouse::request_mod_raw_thread();
            larp_hle::modules::gameinput::request_host_settings();
        } else {
            set_env("LARP_MOUSE_RAW_THREAD", "1");
        }
        let _ = larp_hle::modules::gameinput::mouse::controls_mode();
        let _ = larp_hle::modules::gameinput::mouse::mnk_enabled();
        let _ = larp_hle::modules::gameinput::mouse::raw_thread_wanted();
        set_env("LARP_MOUSE_RAW_THREAD", "0");
        if EARLY_MOD_LOAD.load(Ordering::Acquire) {
            set_env("LARP_MNK", "0");
            larp_hle::modules::gameinput::request_keyboard_pad_stays_connected();
        }

        #[cfg(feature = "host-lmb")]
        let bridge_setter = {
            let larp_more_better = gameinput_iat_rva.is_some() && larp_more_better_host();
            let setter = if larp_more_better { host_bridge_setter() } else { None };
            if larp_more_better {
                larp_hle::modules::gameinput::use_host_controller_selection();
                boot_log("Larp-more-better detected; selecting controllers from the host input hub");
            }
            setter
        };

        // 2. Hijack the title's `GameInputCreate` IAT slot when present (Classic Larp/Vodka
        //    or older LMB without `larp_set_external_pad_callback`).
        #[cfg(any(feature = "host-lmb", feature = "host-vodka", feature = "host-cnf"))]
        {
            #[cfg(feature = "host-lmb")]
            let use_host_bridge = bridge_setter.is_some();
            #[cfg(not(feature = "host-lmb"))]
            let use_host_bridge = false;
            if let Some(iat_rva) = gameinput_iat_rva && !use_host_bridge {
                let our_gameinput = larp_hle::modules::gameinput::GameInputCreate as *const () as usize;
                // SAFETY: `iat_rva` is the verified IAT slot for `GameInputCreate`.
                match unsafe { iat::write_iat_slot(title_img.base, iat_rva, our_gameinput) } {
                    Ok(prev) => {
                        GAMEINPUT_IAT_BASE.store(title_img.base, Ordering::Release);
                        GAMEINPUT_IAT_RVA.store(iat_rva, Ordering::Release);
                        GAMEINPUT_IAT_ORIG.store(prev, Ordering::Release);
                        boot_log(&format!("GameInputCreate IAT {iat_rva:#x} hooked (prev {prev:#x})"));
                        #[cfg(not(feature = "host-cnf"))]
                        if prev != 0
                            && prev <= isize::MAX as usize
                            && prev != our_gameinput
                            && read_env("LARP_KBM_MOD_HOST_GI_INIT").as_deref() != Some("1")
                        {
                            set_env("LARP_KBM_MOD_HOST_GI_INIT", "1");
                            set_env("LARP_MNK", "0");
                            type HostGameInputCreate = unsafe extern "system" fn(*mut *const c_void) -> i32;
                            let mut host_obj: *const c_void = std::ptr::null();
                            // SAFETY: `prev` is the host launcher's original GameInputCreate pointer.
                            let host_fn: HostGameInputCreate = unsafe { std::mem::transmute(prev) };
                            let hr = unsafe { host_fn(&mut host_obj) };
                            boot_log(&format!("initialized host GameInput hub for F10/F9 (hr={hr:#x})"));
                        }
                    }
                    Err(err) => {
                        boot_log(&format!("failed to hook GameInputCreate IAT: {err}"));
                        BOOTSTRAP_READY.store(true, Ordering::Release);
                        return;
                    }
                }
            }
        }
        #[cfg(not(any(feature = "host-lmb", feature = "host-vodka", feature = "host-cnf")))]
        let _ = gameinput_iat_rva;

        // 3. Restore any older hooks placed by deferred-mod hosts (e.g. Tequila).
        //    Skip restoring prompt hooks on Tequila Native cold start (already
        //    installed early) and on hot-reload (`restore_all_mod_hooks` already
        //    restored reloadable sites while preserving `r1`'s `movie_address_builder`).
        let restored = if cfg!(feature = "host-cnf") {
            0
        } else if prompts_installed_early || reloading {
            title::restore_conflicting_non_prompt_hooks(&title_img)
        } else {
            title::restore_conflicting_hooks(&title_img)
        };
        if restored > 0 {
            boot_log(&format!("restored {restored} host hook site(s) before installing direct-action KBM"));
        }

        // 4. Install direct-action input, camera mouse, map mouse, vehicle, and prompts hooks.
        // SAFETY: verified retail build 1.0.2.1 mapped at `title_img.base`.
        if let Err(err) = unsafe {
            larp_hle::modules::gameinput::install_actions(title::RETAIL_BUILD_HASH, title_img.base)
        } {
            boot_log(&format!("install_actions failed: {err}"));
            BOOTSTRAP_READY.store(true, Ordering::Release);
            return;
        }
        // SAFETY: verified retail build 1.0.2.1 mapped at `title_img.base`.
        unsafe { larp_hle::mapmouse::install(title_img.base) };
        // SAFETY: verified retail build 1.0.2.1 mapped at `title_img.base`.
        unsafe { larp_hle::mousehook::install(title_img.base) };
        larp_hle::modules::gameinput::mouse::start_raw_thread();
        // SAFETY: verified retail build 1.0.2.1 mapped at `title_img.base`.
        let asked_ac = read_env("LARP_VEHICLE_AUTO_CENTER");
        if asked_ac.is_none() {
            set_env("LARP_VEHICLE_AUTO_CENTER", "0");
        }
        unsafe { larp_hle::vehicle::install(title::RETAIL_BUILD_HASH, title_img.base) };
        if asked_ac.as_deref().is_none_or(|v| matches!(v.trim(), "" | "0" | "off" | "false")) {
            larp_hle::vehicle::set_auto_center_mode(
                larp_hle::modules::gameinput::mouse::AutoCenterMode::Off,
            );
        }
        #[cfg(any(feature = "host-tequila", feature = "host-vodka"))]
        {
            // SAFETY: verified retail build 1.0.2.1 mapped at `title_img.base`.
            let native_wrapped = unsafe { native_pad::install(title_img.base) };
            boot_log(&format!("native_pad::install={native_wrapped}"));
        }

        if !prompts_installed_early {
            prompts::install(&title_img, saved_prompts);
        }
        #[cfg(feature = "host-tequila")]
        if reloading {
            larp_game::prompts::hook::assume_hot_reload_ready();
        }
        larp_hle::modules::gameinput::install_dualsense_triggers();

        #[cfg(feature = "host-lmb")]
        if let Some(setter) = bridge_setter {
            // SAFETY: the cooperating host retains this DLL for the process lifetime.
            if unsafe { setter(sample_host_pad as *const () as usize) } != 0 {
                HOST_BRIDGE_SETTER.store(setter as usize, Ordering::Release);
                boot_log("Larp-more-better input bridge active");
            }
        }

        boot_log(&format!("direct-action KBM active (base {:#x})", title_img.base));
        BOOTSTRAP_READY.store(true, Ordering::Release);

        // 5. Watch for the presentation window and subclass its WNDPROC.
        window::watch_loop(legacy_vodka);
    }

    /// If `LARP_CONTROLS_INI` is unset and `controls.ini` exists beside this mod
    /// DLL, point `LARP_CONTROLS_INI` at it so users can configure bindings
    /// right inside `mods/`.
    fn configure_controls_ini(self_mod: HMODULE) {
        if read_env("LARP_CONTROLS_INI").is_some() {
            return;
        }
        let mut buf = vec![0u16; 4096];
        // SAFETY: valid HMODULE and writable UTF-16 buffer.
        let len = unsafe {
            windows_sys::Win32::System::LibraryLoader::GetModuleFileNameW(
                self_mod,
                buf.as_mut_ptr(),
                buf.len() as u32,
            )
        };
        if len == 0 || len as usize >= buf.len() {
            return;
        }
        let dll_path = PathBuf::from(OsString::from_wide(&buf[..len as usize]));
        if let Some(candidate) = dll_path.parent().map(|d| d.join("controls.ini"))
            && candidate.is_file()
            && let Some(text) = candidate.to_str()
        {
            set_env("LARP_CONTROLS_INI", text);
        }
    }

    fn read_env(name: &str) -> Option<String> {
        let wide_name: Vec<u16> = std::ffi::OsStr::new(name)
            .encode_wide()
            .chain(Some(0))
            .collect();
        let mut buf = vec![0u16; 512];
        // SAFETY: NUL-terminated UTF-16 name and writable buffer.
        let len = unsafe {
            windows_sys::Win32::System::Environment::GetEnvironmentVariableW(
                wide_name.as_ptr(),
                buf.as_mut_ptr(),
                buf.len() as u32,
            )
        };
        if len == 0 || len as usize >= buf.len() {
            return None;
        }
        Some(String::from_utf16_lossy(&buf[..len as usize]))
    }

    fn env_is_zero(name: &str) -> bool {
        read_env(name).is_some_and(|v| {
            matches!(v.trim().to_ascii_lowercase().as_str(), "0" | "off" | "false" | "no")
        })
    }

    fn set_env(name: &str, value: &str) {
        let wide_name: Vec<u16> = std::ffi::OsStr::new(name)
            .encode_wide()
            .chain(Some(0))
            .collect();
        let wide_val: Vec<u16> = std::ffi::OsStr::new(value)
            .encode_wide()
            .chain(Some(0))
            .collect();
        // SAFETY: both pointers are NUL-terminated UTF-16 strings.
        unsafe {
            windows_sys::Win32::System::Environment::SetEnvironmentVariableW(
                wide_name.as_ptr(),
                wide_val.as_ptr(),
            );
        }
    }
}
