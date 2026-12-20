//! DeskPulse — a compact Rune desktop widget for markets, funds, FX, NPM, HN,
//! AI research, the Artificial Analysis leaderboard and local coding-agent quotas.

#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod config;
mod engine;
mod model;
mod sources;
mod state;
mod ui;
mod util;

use rune::{
    App, AppSpec, Cx, El, KeyEvent, Tray, TrayIcon, TrayItem, TraySpec, Tx, WindowBackdrop, WindowOptions,
};

use crate::config::{BackdropCfg, Mode};
use crate::model::now_ms;
use crate::state::State;

fn poll(s: &mut State, t: f64, tx: &mut Tx) -> bool {
    let mut changed = s.ingest();
    if s.advance_clock(t) {
        changed = true;
    }
    if t >= s.next_tick_at {
        s.now_ms = now_ms();
        let interval = (s.cfg.ui.tick_ms as f64 / 1000.0).max(1.0);
        s.next_tick_at = t + interval;
        changed = true;
    }
    if s.next_tick_at > 0.0 {
        tx.wake_at(s.next_tick_at);
    }
    changed
}

fn view_alias(s: &State, cx: &mut Cx<State>) -> El {
    ui::view(s, cx)
}

fn key_handler(s: &mut State, ev: &KeyEvent, tx: &mut Tx) -> bool {
    state::on_key(s, ev, tx)
}

fn hotkey_handler(s: &mut State, tx: &mut Tx) {
    // Drawer mode toggles: a focused drawer tucks away, otherwise summon it.
    if s.cfg.ui.mode == Mode::Drawer && s.focus {
        state::hide_window();
        s.focus = false;
        return;
    }
    state::show_window(true);
    s.set_notice("已通过全局热键呼出（Esc 收起）", tx.clock(), 3.0);
}

fn backdrop_of(cfg: &BackdropCfg) -> WindowBackdrop {
    match cfg {
        BackdropCfg::None => WindowBackdrop::None,
        BackdropCfg::Mica => WindowBackdrop::Mica,
        BackdropCfg::MicaAlt => WindowBackdrop::MicaAlt,
        BackdropCfg::Acrylic => WindowBackdrop::Acrylic,
    }
}

fn window_options(cfg: &crate::config::AppConfig) -> WindowOptions {
    let ui = &cfg.ui;
    let base = match ui.mode {
        Mode::Drawer => WindowOptions::launcher_panel(),
        Mode::Float => WindowOptions::default()
            .borderless(true)
            .transparent(true)
            .always_on_top(ui.always_on_top)
            .resizable(true),
        Mode::Desktop => WindowOptions::default()
            .borderless(true)
            .transparent(true)
            .always_on_top(false)
            .resizable(true),
    };
    let opts = base
        .visible(!ui.start_hidden)
        .min_size((960.0, 600.0))
        .windows(|w| w.tool_window(ui.skip_taskbar));
    opts
}

/// A 32×32 tray icon: rounded indigo tile with a white pulse trace.
fn tray_icon() -> TrayIcon {
    const S: i32 = 32;
    let mut px = vec![0u8; (S * S * 4) as usize];
    let mut put = |x: i32, y: i32, r: u8, g: u8, b: u8, a: f32| {
        if x < 0 || y < 0 || x >= S || y >= S {
            return;
        }
        let i = ((y * S + x) * 4) as usize;
        let sa = a.clamp(0.0, 1.0);
        px[i] = (r as f32 * sa) as u8;
        px[i + 1] = (g as f32 * sa) as u8;
        px[i + 2] = (b as f32 * sa) as u8;
        px[i + 3] = (255.0 * sa) as u8;
    };
    for y in 0..S {
        for x in 0..S {
            // signed distance to a rounded square
            let cx = x as f32 + 0.5 - 16.0;
            let cy = y as f32 + 0.5 - 16.0;
            let qx = cx.abs() - 9.5;
            let qy = cy.abs() - 9.5;
            let outside = (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt() + qx.max(qy).min(0.0) - 5.5;
            let alpha = (0.5 - outside).clamp(0.0, 1.0);
            if alpha > 0.0 {
                let t = (x as f32 + y as f32) / 64.0;
                let r = 64.0 + 60.0 * t;
                let g = 92.0 + 40.0 * t;
                let b = 232.0 - 30.0 * t;
                put(x, y, r as u8, g as u8, b as u8, alpha);
            }
        }
    }
    // pulse trace
    let pts: [(f32, f32); 7] = [(6.0, 17.0), (11.0, 17.0), (14.0, 10.0), (18.0, 23.0), (21.0, 14.0), (23.0, 17.0), (26.0, 17.0)];
    for w in pts.windows(2) {
        let (x0, y0) = w[0];
        let (x1, y1) = w[1];
        let steps = 48;
        for i in 0..=steps {
            let t = i as f32 / steps as f32;
            let x = x0 + (x1 - x0) * t;
            let y = y0 + (y1 - y0) * t;
            put(x.floor() as i32, y.floor() as i32, 255, 255, 255, 1.0);
            put(x.floor() as i32 + 1, y.floor() as i32, 255, 255, 255, 0.75);
            put(x.floor() as i32, y.floor() as i32 + 1, 255, 255, 255, 0.75);
        }
    }
    TrayIcon::rgba(S as u32, S as u32, px)
}

fn spawn_tray() -> Option<Tray> {
    let menu = vec![
        TrayItem::Action { id: "show".into(), label: "显示 DeskPulse".into(), enabled: true },
        TrayItem::Action { id: "refresh".into(), label: "刷新全部卡片".into(), enabled: true },
        TrayItem::Action { id: "reload".into(), label: "重新加载 sources.toml".into(), enabled: true },
        TrayItem::Separator,
        TrayItem::Action { id: "quit".into(), label: "退出".into(), enabled: true },
    ];
    let spec = TraySpec::new("deskpulse", "DeskPulse", tray_icon())
        .tooltip("DeskPulse · 桌面行情与配额")
        .menu(menu);
    match Tray::new(spec, |event| match event {
        rune::TrayEvent::Activate { .. } => state::show_window(true),
        rune::TrayEvent::Menu(id) => match id.as_str() {
            "show" => state::show_window(true),
            "refresh" => {
                state::post(engine::EngineCmd::RefreshAll);
                state::show_window(true);
            }
            "reload" => state::post(engine::EngineCmd::ReloadConfig),
            "quit" => state::request_quit(),
            _ => {}
        },
        _ => {}
    }) {
        Ok(tray) => Some(tray),
        Err(err) => {
            eprintln!("DeskPulse: 托盘图标不可用: {err}");
            None
        }
    }
}

fn main() {
    let cfg_path = engine::config_path();
    let cache_dir = engine::cache_dir();
    let state = State::new(cfg_path, cache_dir);

    let cfg = state.cfg.clone();
    let size = (cfg.ui.width, cfg.ui.height);
    let backdrop = backdrop_of(&cfg.ui.backdrop);
    let opts = window_options(&cfg);
    let hotkey = cfg.ui.hotkey.clone();

    let spec = AppSpec::<State> {
        setup: Some(State::setup),
        scenes: &[("demo", state::seed_demo)],
        poll: Some(poll),
        on_key: Some(key_handler),
        ..AppSpec::new("DeskPulse", size, || unreachable!("state supplied with_state"), view_alias)
    };

    let app = App::new(spec)
        .with_state(state)
        .window_options(opts)
        .window_backdrop(backdrop)
        .keep_running()
        .on_ready(|window| state::set_window(window.clone()))
        .on_focus(|s, focused, _| s.focus = focused)
        .global_shortcut(&hotkey, hotkey_handler);
    state::set_quit_hook(app.handle());
    let _tray = spawn_tray();
    app.run();
}
