//! End-to-end verification that a real compiled `myriad` `cdylib` loads into
//! `rune::hot::HotViewSlot<State>`, passes `HotAbiDescriptor` + `STATE_SCHEMA_HASH`
//! validation, renders the full UI, and dispatches interactive button clicks and key
//! handlers across the EXE <-> DLL boundary without `TypeId` mismatch or panic.

#![cfg(all(feature = "hot", not(target_arch = "wasm32")))]

use std::path::PathBuf;
use std::sync::Arc;

use myriad_lib::config::{AppConfig, Mode};
use myriad_lib::hot::{
    CDYLIB_TABLE_GENERATION, STATE_SCHEMA_HASH, new_host_slot,
};
use myriad_lib::state::{State, seed_demo};
use rune::hot::{
    HOT_DESCRIPTOR_SYMBOL, HOT_VIEW_SYMBOL, HotLibrary, ReloadOutcome, cdylib_extension,
};
use rune::{Env, Key, KeyEvent, Mods, Runtime, Tx};

fn locate_cdylib() -> PathBuf {
    if let Ok(explicit) = std::env::var("MYRIAD_TEST_CDYLIB") {
        let p = PathBuf::from(explicit);
        assert!(p.is_file(), "MYRIAD_TEST_CDYLIB does not exist: {}", p.display());
        return p;
    }
    let exe = std::env::current_exe().expect("current_exe");
    // Integration test binaries live in `target/<profile>/deps/<test>.exe`;
    // the cdylib lives in `target/<profile>/myriad_lib.dll` (or `libmyriad_lib.{dylib,so}`).
    let profile_dir = exe
        .parent()
        .and_then(|p| p.parent())
        .expect("target/<profile> dir");
    let prefix = if cfg!(windows) { "" } else { "lib" };
    let filename = format!("{prefix}myriad_lib.{}", cdylib_extension());
    let candidate = profile_dir.join(&filename);
    if !candidate.is_file() {
        let cargo = std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
        let status = std::process::Command::new(cargo)
            .args(["build", "--lib", "--features", "hot", "--offline"])
            .status()
            .expect("invoke cargo build --lib --features hot");
        assert!(status.success(), "cargo build --lib --features hot failed");
    }
    assert!(
        candidate.is_file(),
        "expected built cdylib at {}",
        candidate.display()
    );
    candidate
}

#[test]
fn real_cdylib_loads_renders_and_mutates_state_across_ffi_boundary() {
    // Ensure Rune host hooks (including Windows LoadLibraryW/GetProcAddress dlopen hooks)
    // are bootstrapped before loading the cdylib.
    let _ = rune::AppSpec::new("probe", (100.0, 100.0), || (), |_, _| rune::el());

    let dll_path = locate_cdylib();
    let staging_dir = std::env::temp_dir().join(format!(
        "myriad-hot-cdylib-test-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&staging_dir);

    // Shadow-copy and load the real compiled cdylib just like `rune dev --cdylib`.
    // SAFETY: `dll_path` is the freshly compiled `myriad` cdylib from this exact build.
    let lib = unsafe { HotLibrary::load_shadow(&dll_path, &staging_dir, 1) }
        .expect("HotLibrary::load_shadow must succeed on compiled myriad cdylib");

    let mut slot = new_host_slot();
    assert_eq!(slot.generation(), 0);
    // SAFETY: `myriad` cdylib exports C-ABI `rune_hot_abi_descriptor` and `rune_hot_view_table`.
    let outcome = unsafe { slot.reload_library(lib, HOT_DESCRIPTOR_SYMBOL, HOT_VIEW_SYMBOL) }
        .expect("reload_library must resolve descriptor and view table symbols");
    assert_eq!(
        outcome,
        ReloadOutcome::InPlace {
            generation: CDYLIB_TABLE_GENERATION,
            schema_hash: STATE_SCHEMA_HASH,
        },
        "real cdylib must validate ABI + schema hash and swap in-place"
    );
    assert_eq!(slot.generation(), CDYLIB_TABLE_GENERATION);

    // Run a full Runtime using the DLL-loaded view & on_key table via `set_hot_view_slot`,
    // and exercise clicks + keyboard events + host `sync_window_shell` follow-up poll.
    let cfg_dir = staging_dir.join("cfg");
    let cfg_path = cfg_dir.join("sources.toml");
    let mut state = State::new(cfg_path.clone(), cfg_dir.join("cache"));
    seed_demo(&mut state);
    let mut cfg = AppConfig::builtin();
    cfg.ui.mode = Mode::Float;
    state.cfg = Arc::new(cfg);

    let mut rt = Runtime::new(
        state,
        myriad_lib::ui::view,
        (1240.0, 920.0),
        Env::new(true, 1.0),
    );
    rt.poll = Some(|s: &mut State, t: f64, tx: &mut Tx| s.sync_window_shell(t, tx));
    // SAFETY: `slot` holds the validated, pinned `myriad` cdylib table for `State`.
    unsafe {
        rt.set_hot_view_slot(slot);
    }

    // 1. Render initial frame from the DLL's `ui::view`.
    rt.frame(0.0);
    assert!(rt.find("header/config").is_some(), "DLL view rendered header/config");
    assert!(rt.find("header/pin").is_some(), "DLL view rendered header/pin");
    assert!(rt.find("refresh/stocks").is_some(), "DLL view rendered refresh/stocks");

    // 2. Click `header/pin` inside the DLL view -> queues UiAction::TogglePin -> host poll applies it!
    let pinned_before = rt.state.desktop_pinned;
    let (px, py) = rt.find("header/pin").unwrap();
    rt.pointer_down(px, py);
    rt.pointer_up(px, py);
    rt.frame(1.0 / 60.0);
    assert_ne!(
        rt.state.desktop_pinned, pinned_before,
        "DLL button click must mutate host State via TypeId-matched handler and host poll"
    );

    // 3. Click `header/config` -> opens config modal; toggle Stocks off; save to sources.toml!
    let (cx, cy) = rt.find("header/config").unwrap();
    rt.pointer_down(cx, cy);
    rt.pointer_up(cx, cy);
    rt.frame(2.0 / 60.0);
    assert!(rt.state.editor.open, "DLL header/config click opened modal");
    assert!(rt.find("config/toggle/stocks").is_some(), "DLL rendered config modal");

    let (tx, ty) = rt.find("config/toggle/stocks").unwrap();
    rt.pointer_down(tx, ty);
    rt.pointer_up(tx, ty);
    rt.frame(3.0 / 60.0);
    assert!(!rt.state.editor.draft.stocks.enabled, "DLL switch toggled draft.stocks.enabled");

    // 4. Press Ctrl+S (`Key::Command('s')`) via DLL `on_key` -> saves config and closes modal!
    rt.key(KeyEvent {
        key: Key::Command('s'),
        mods: Mods {
            cmd: true,
            ctrl: true,
            ..Mods::default()
        },
    });
    rt.frame(4.0 / 60.0);
    assert!(!rt.state.editor.open, "DLL on_key Ctrl+S saved and closed modal");
    assert!(!rt.state.cfg.stocks.enabled, "saved config applied to live State");
    assert!(rt.find("card/stocks").is_none(), "disabled card disappeared from DLL view");

    // 5. Open Stocks editor via DLL view, type into `text_input`, submit, and verify TextEdit works across DLL!
    let (cx2, cy2) = rt.find("header/config").unwrap();
    rt.pointer_down(cx2, cy2);
    rt.pointer_up(cx2, cy2);
    rt.frame(5.0 / 60.0);
    let (st_x, st_y) = rt.find("config/tab/stocks").expect("DLL config/tab/stocks");
    rt.pointer_down(st_x, st_y);
    rt.pointer_up(st_x, st_y);
    rt.frame(6.0 / 60.0);
    let (in_x, in_y) = rt.find("config/stocks/add-input").expect("DLL stocks text_input");
    rt.pointer_down(in_x, in_y);
    rt.pointer_up(in_x, in_y);
    rt.frame(7.0 / 60.0);
    for ch in "usNVDA".chars() {
        rt.key(KeyEvent {
            key: Key::Text(ch.to_string()),
            mods: Mods::default(),
        });
    }
    rt.key(KeyEvent {
        key: Key::Enter,
        mods: Mods::default(),
    });
    rt.frame(8.0 / 60.0);
    assert!(
        rt.state.editor.draft.stocks.symbols.iter().any(|s| s == "usNVDA"),
        "DLL text_input + on_edit + on_submit mutated draft stocks"
    );

    // Close modal via Escape handled by modal/DLL on_key.
    rt.key(KeyEvent {
        key: Key::Escape,
        mods: Mods::default(),
    });
    rt.frame(9.0 / 60.0);
    assert!(!rt.state.editor.open, "Escape closed modal");

    // 6. Simulate a second reload generation (`gen-2`) into the SAME slot.
    // SAFETY: same freshly built cdylib shadow-copied as gen-2.
    let lib2 = unsafe { HotLibrary::load_shadow(&dll_path, &staging_dir, 2) }
        .expect("HotLibrary::load_shadow gen-2");
    let outcome2 = unsafe {
        rt.hot_view_slot_mut()
            .unwrap()
            .reload_library(lib2, HOT_DESCRIPTOR_SYMBOL, HOT_VIEW_SYMBOL)
    }
    .expect("reload_library gen-2");
    assert_eq!(
        outcome2,
        ReloadOutcome::InPlace {
            generation: CDYLIB_TABLE_GENERATION,
            schema_hash: STATE_SCHEMA_HASH,
        }
    );
    rt.frame(10.0 / 60.0);
    // Live state survived gen-2 reload!
    assert!(!rt.state.cfg.stocks.enabled);
    assert_ne!(rt.state.desktop_pinned, pinned_before);
    assert!(rt.find("card/gold").is_some());

    // Cleanup temp config (loaded DLL shadow copies stay locked on Windows while process runs, so ignore errors).
    let _ = std::fs::remove_dir_all(&staging_dir);
}
