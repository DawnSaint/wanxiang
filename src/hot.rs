//! Native `rune dev --cdylib` hot-reload ABI descriptor, view-table exports, and
//! host-side `HotViewSlot` bridge.
//!
//! When built with `--features hot` (automatically passed by `rune dev --cdylib`):
//! - The `myriad` `cdylib` exports C-ABI `rune_hot_abi_descriptor` (validated first)
//!   and Rust-ABI `rune_hot_view_table` (`ui::view` + `on_key`).
//! - The host binary holds a `HotViewSlot<State>` on the UI thread and swaps in each
//!   newly staged `gen-<N>.{dll,dylib,so}` on the very frame `rune dev --cdylib` wakes it.
//! - Any layout change in `State` (size, alignment, or field offsets) changes
//!   [`STATE_SCHEMA_HASH`], causing `HotViewSlot` to emit `RESTART_REQUIRED` over
//!   `RUNE_HOT_CDYLIB_CONTROL` so `rune dev` restarts cleanly without UB.

#[cfg(not(all(feature = "hot", not(target_arch = "wasm32"))))]
use rune::{Cx, El};
use rune::{KeyEvent, Tx};

use crate::state::State;

/// Deterministic 64-bit schema fingerprint of [`State`] (covering sizes, alignments, and
/// offsets of all public and private fields plus nested config/editor/model types), checked
/// before any Rust symbol in a hot-reloaded `myriad_lib` `cdylib` is resolved or invoked.
pub const STATE_SCHEMA_HASH: u64 = State::SCHEMA_HASH;

/// Owned-`KeyEvent` adapter matching `HotViewTable::on_key`.
pub fn on_key_owned(s: &mut State, ev: KeyEvent, tx: &mut Tx) -> bool {
    crate::state::on_key(s, &ev, tx)
}

#[cfg(all(feature = "hot", not(target_arch = "wasm32")))]
mod native_hot {
    use std::cell::RefCell;

    use rune::hot::{
        CDYLIB_CONTROL_ENV, CDYLIB_DIR_ENV, HotAbiDescriptor, HotViewSlot, HotViewTable,
        RUNE_DYLIB_ABI_HASH, ReloadOutcome, latest_staged_cdylib, take_staged_cdylib,
    };
    use rune::{Cx, El, KeyEvent, Tx};

    use super::{STATE_SCHEMA_HASH, on_key_owned};
    use crate::state::State;

    /// Table generation stamped by the `cdylib` export.
    ///
    /// Host initializes its fallback table at generation `0`, while `rune dev --cdylib`
    /// numbers staged files `gen-1`, `gen-2`, `gen-3`, ...
    /// Keeping the exported table generation at `1` ensures:
    /// 1. `staged.generation (1) > fallback.generation (0)` on initial load,
    /// 2. every subsequent edit (`staged.generation >= 2`) satisfies
    ///    `staged.generation > slot.generation() (1)`, and
    /// 3. `slot.generation() (1) != fallback.generation (0)` keeps panic fallback active.
    pub const CDYLIB_TABLE_GENERATION: u64 = 1;

    /// Startup host table (generation `0`) used as the panic fallback.
    pub fn initial_host_table() -> HotViewTable<State> {
        HotViewTable::new(STATE_SCHEMA_HASH, 0, crate::ui::view).with_on_key(on_key_owned)
    }

    /// Prime host-side lazy Rune subsystem latches (`USED_EDIT` -> edit/selection/clipboard/
    /// popup-menu/drag-out/layer-isolation) so elements built inside a hot-reloaded `cdylib`
    /// never encounter an uninitialized hook table in the host `Runtime`.
    fn warm_host_subsystems() {
        static ONCE: std::sync::Once = std::sync::Once::new();
        ONCE.call_once(|| {
            let edit = rune::TextEdit::default();
            let _ = rune::text_input(&edit, rune::TextStyle::new(12.0, 400.0));
        });
    }

    /// Creates a fresh [`HotViewSlot`] bound to this binary's ABI hash and schema hash.
    pub fn new_host_slot() -> HotViewSlot<State> {
        warm_host_subsystems();
        HotViewSlot::new(RUNE_DYLIB_ABI_HASH, initial_host_table())
    }

    /// Returns `true` when launched inside a `rune dev --cdylib` session.
    pub fn cdylib_session_active() -> bool {
        std::env::var_os(CDYLIB_DIR_ENV).is_some_and(|v| !v.is_empty())
            || std::env::var_os(CDYLIB_CONTROL_ENV).is_some_and(|v| !v.is_empty())
    }

    /// C-ABI descriptor resolved and verified by `HotViewSlot` BEFORE any Rust symbol runs.
    #[unsafe(no_mangle)]
    pub extern "C" fn rune_hot_abi_descriptor() -> HotAbiDescriptor {
        HotAbiDescriptor::export(|| {
            HotAbiDescriptor::new(
                RUNE_DYLIB_ABI_HASH,
                STATE_SCHEMA_HASH,
                CDYLIB_TABLE_GENERATION,
            )
        })
    }

    /// Rust-ABI view & key-handler table resolved after [`rune_hot_abi_descriptor`] validates.
    #[unsafe(no_mangle)]
    pub fn rune_hot_view_table() -> HotViewTable<State> {
        HotViewTable::export(|| {
            HotViewTable::new(STATE_SCHEMA_HASH, CDYLIB_TABLE_GENERATION, crate::ui::view)
                .with_on_key(on_key_owned)
        })
        .unwrap_or_else(|| {
            HotViewTable::new(STATE_SCHEMA_HASH, CDYLIB_TABLE_GENERATION, crate::ui::view)
        })
    }

    struct HotHost {
        slot: HotViewSlot<State>,
        last_staged_gen: u64,
        initial_loaded: bool,
        pending_notice: Option<String>,
    }

    impl HotHost {
        fn new() -> Self {
            Self {
                slot: new_host_slot(),
                last_staged_gen: 0,
                initial_loaded: false,
                pending_notice: None,
            }
        }

        fn poll_staged(&mut self) -> bool {
            let Some(peek) = latest_staged_cdylib() else {
                return false;
            };
            if peek.generation <= self.last_staged_gen {
                let _ = take_staged_cdylib();
                return false;
            }
            // SAFETY: `peek.path` is a shadow-copied `myriad` cdylib staged by
            // `rune dev --cdylib`. `HotViewSlot::poll_staged_in_frame` validates the C-ABI
            // `rune_hot_abi_descriptor` (`HOT_ABI_VERSION`, `RUNE_DYLIB_ABI_HASH`, and
            // `STATE_SCHEMA_HASH`) strictly before resolving `rune_hot_view_table`.
            let Some(result) = (unsafe { self.slot.poll_staged_in_frame() }) else {
                return false;
            };
            self.last_staged_gen = peek.generation;
            match result {
                Ok(ReloadOutcome::InPlace { .. }) => {
                    if self.initial_loaded {
                        eprintln!(
                            "Myriad: UI 热重载完成 (gen-{}, {})",
                            peek.generation,
                            peek.path.display()
                        );
                        self.pending_notice = Some(format!("UI 已热重载 (gen-{})", peek.generation));
                    } else {
                        self.initial_loaded = true;
                        eprintln!(
                            "Myriad: 已连接 cdylib 热重载会话 (gen-{})",
                            peek.generation
                        );
                    }
                    true
                }
                Ok(ReloadOutcome::RestartRequired {
                    previous_schema,
                    new_schema,
                    ..
                }) => {
                    eprintln!(
                        "Myriad: State 结构变化 (gen-{}, {previous_schema:#x} -> {new_schema:#x})，等待 rune dev 重启",
                        peek.generation
                    );
                    self.pending_notice = Some("State 结构变更，正在自动重启…".to_owned());
                    false
                }
                Ok(ReloadOutcome::AbiMismatch { mismatch, .. }) => {
                    eprintln!(
                        "Myriad: 忽略不兼容的 cdylib (gen-{}): {mismatch:?}",
                        peek.generation
                    );
                    self.pending_notice = Some("热重载 ABI 不匹配，请重启 rune dev".to_owned());
                    false
                }
                Ok(ReloadOutcome::Panicked { .. }) => {
                    eprintln!(
                        "Myriad: cdylib (gen-{}) 初始化 panic，已保留上一版本",
                        peek.generation
                    );
                    self.pending_notice = Some("热重载初始化异常，已回退上一版本".to_owned());
                    false
                }
                Err(err) => {
                    eprintln!("Myriad: 加载 cdylib (gen-{}) 失败: {err}", peek.generation);
                    self.pending_notice = Some("热重载加载失败，已保留当前视图".to_owned());
                    false
                }
            }
        }
    }

    thread_local! {
        static HOST: RefCell<Option<HotHost>> = const { RefCell::new(None) };
    }

    fn ensure_host_initialized() -> bool {
        if !cdylib_session_active() {
            return false;
        }
        HOST.with(|cell| {
            let mut guard = cell.borrow_mut();
            if guard.is_none() {
                *guard = Some(HotHost::new());
            }
        });
        true
    }

    /// Polls any newly staged cdylib into the UI-thread `HotViewSlot` without double-patching
    /// Rune's hot `Hub`. Returns `true` when a new view table was swapped in-place.
    fn poll_staged_slot() -> bool {
        if !ensure_host_initialized() {
            return false;
        }
        HOST.with(|cell| {
            cell.borrow_mut()
                .as_mut()
                .is_some_and(HotHost::poll_staged)
        })
    }

    /// Host `view` entrypoint: swaps any newly staged cdylib BEFORE building the view so
    /// edits land in a single frame, then dispatches through `HotViewSlot::view`.
    pub fn host_view(s: &State, cx: &mut Cx<State>) -> El {
        if !ensure_host_initialized() {
            return crate::ui::view(s, cx);
        }
        let _ = poll_staged_slot();
        HOST.with(|cell| {
            let guard = cell.borrow();
            match guard.as_ref() {
                Some(host) => host.slot.view(s, cx),
                None => crate::ui::view(s, cx),
            }
        })
    }

    /// Host `on_key` entrypoint: dispatches through `HotViewSlot::on_key` when active.
    pub fn host_on_key(s: &mut State, ev: &KeyEvent, tx: &mut Tx) -> bool {
        if !ensure_host_initialized() {
            return crate::state::on_key(s, ev, tx);
        }
        HOST.with(|cell| {
            let guard = cell.borrow();
            match guard.as_ref() {
                Some(host) => host.slot.on_key(s, ev.clone(), tx),
                None => crate::state::on_key(s, ev, tx),
            }
        })
    }

    /// Host `poll` hook: applies any staged cdylib not yet observed by `host_view` and
    /// surfaces hot-reload toast notifications on `State`.
    pub fn host_poll(s: &mut State, t: f64, _tx: &mut Tx) -> bool {
        if !ensure_host_initialized() {
            return false;
        }
        let mut changed = poll_staged_slot();
        let notice = HOST.with(|cell| {
            cell.borrow_mut()
                .as_mut()
                .and_then(|host| host.pending_notice.take())
        });
        if let Some(msg) = notice {
            s.set_notice(msg, t, 2.5);
            changed = true;
        }
        changed
    }
}

#[cfg(all(feature = "hot", not(target_arch = "wasm32")))]
pub use native_hot::{
    CDYLIB_TABLE_GENERATION, cdylib_session_active, host_on_key, host_poll, host_view,
    initial_host_table, new_host_slot, rune_hot_abi_descriptor, rune_hot_view_table,
};

#[cfg(not(all(feature = "hot", not(target_arch = "wasm32"))))]
pub fn cdylib_session_active() -> bool {
    false
}

#[cfg(not(all(feature = "hot", not(target_arch = "wasm32"))))]
pub fn host_view(s: &State, cx: &mut Cx<State>) -> El {
    crate::ui::view(s, cx)
}

#[cfg(not(all(feature = "hot", not(target_arch = "wasm32"))))]
pub fn host_on_key(s: &mut State, ev: &KeyEvent, tx: &mut Tx) -> bool {
    crate::state::on_key(s, ev, tx)
}

#[cfg(not(all(feature = "hot", not(target_arch = "wasm32"))))]
pub fn host_poll(_s: &mut State, _t: f64, _tx: &mut Tx) -> bool {
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn state_schema_hash_is_nonzero_and_deterministic() {
        assert_ne!(STATE_SCHEMA_HASH, 0);
        assert_eq!(STATE_SCHEMA_HASH, State::SCHEMA_HASH);
    }

    #[cfg(all(feature = "hot", not(target_arch = "wasm32")))]
    #[test]
    fn descriptor_and_table_exports_match_host_slot() {
        use rune::hot::{HOT_ABI_VERSION, RUNE_DYLIB_ABI_HASH, ReloadOutcome};

        let desc = rune_hot_abi_descriptor();
        assert_eq!(desc.abi_version, HOT_ABI_VERSION);
        assert_eq!(desc.reserved, 0);
        assert_eq!(desc.rustc_abi_hash, RUNE_DYLIB_ABI_HASH);
        assert_eq!(desc.schema_hash, STATE_SCHEMA_HASH);
        assert_eq!(desc.generation, CDYLIB_TABLE_GENERATION);
        assert!(desc.validate(RUNE_DYLIB_ABI_HASH).is_ok());

        let mut slot = new_host_slot();
        assert_eq!(slot.generation(), 0);
        let outcome = slot.try_swap_in_frame(desc, rune_hot_view_table);
        assert_eq!(
            outcome,
            ReloadOutcome::InPlace {
                generation: CDYLIB_TABLE_GENERATION,
                schema_hash: STATE_SCHEMA_HASH,
            }
        );
        assert_eq!(slot.generation(), CDYLIB_TABLE_GENERATION);

        // Schema change must request clean restart without invoking the builder.
        let mut changed = desc;
        changed.schema_hash ^= 1;
        let restart = slot.try_swap_in_frame(changed, || {
            panic!("table builder must not run on schema mismatch")
        });
        assert_eq!(
            restart,
            ReloadOutcome::RestartRequired {
                generation: CDYLIB_TABLE_GENERATION,
                previous_schema: STATE_SCHEMA_HASH,
                new_schema: STATE_SCHEMA_HASH ^ 1,
            }
        );
    }
}
