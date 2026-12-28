//! Core Myriad (万象) state, configuration, background engine, data sources, and desktop shell.
//!
//! Kept in a dedicated workspace `rlib` crate so both `myriad` (host executable) and
//! `myriad_lib` (`cdylib` hot-reload library) compile against the exact same crate metadata
//! hash, guaranteeing identical `TypeId::of::<State>()` across EXE <-> DLL boundaries under
//! `rune dev --cdylib`.

pub mod config;
pub mod desktop;
pub mod editor;
pub mod engine;
pub mod model;
pub mod sources;
pub mod state;
pub mod util;
