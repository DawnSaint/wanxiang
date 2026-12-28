//! Myriad (万象) UI library target (`rlib` for the desktop host binary + `cdylib` for
//! `rune dev --cdylib` native UI hot reload).
//!
//! Core domain and state types live in [`myriad_core`] so both `myriad` (host
//! executable) and every hot-reloaded `myriad_lib` `cdylib` share identical
//! `TypeId::of::<State>()` across EXE <-> DLL boundaries.

pub use myriad_core::{config, desktop, editor, engine, model, sources, state, util};

pub mod hot;
pub mod ui;
pub mod ui_config;
