//! 万象 (Myriad) — a compact Rune desktop widget for markets, funds, FX, NPM, HN,
//! AI research, the Artificial Analysis leaderboard and local coding-agent quotas.

#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

use std::sync::Arc;

use rune::{
    App, AppSpec, Cx, El, KeyEvent, Tray, TrayIcon, TrayItem, TraySpec, Tx, WindowBackdrop, WindowOptions,
};

use myriad_lib::config::{Anchor, BackdropCfg, Mode};
use myriad_lib::model::now_ms;
use myriad_lib::state::{State, UiAction};
use myriad_lib::{desktop, engine, hot, state, ui};

fn poll(s: &mut State, t: f64, tx: &mut Tx) -> bool {
    let mut changed = hot::host_poll(s, t, tx);
    if s.ingest() {
        changed = true;
    }
    if s.sync_window_shell(t, tx) {
        changed = true;
    }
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
    hot::host_view(s, cx)
}

fn key_handler(s: &mut State, ev: &KeyEvent, tx: &mut Tx) -> bool {
    hot::host_on_key(s, ev, tx)
}

fn hotkey_handler(s: &mut State, tx: &mut Tx) {
    // Drawer mode toggles: a focused drawer tucks away, otherwise summon it.
    if s.cfg.ui.mode == Mode::Drawer && s.focus {
        state::hide_window();
        s.focus = false;
        return;
    }
    state::show_window(!s.desktop_pinned);
    if s.desktop_pinned {
        s.set_notice("桌面置底中（可在托盘菜单切换置底/穿透）", tx.clock(), 3.0);
    } else {
        s.set_notice("已通过全局热键呼出（Esc 收起）", tx.clock(), 3.0);
    }
}

fn backdrop_of(cfg: &BackdropCfg) -> WindowBackdrop {
    match cfg {
        BackdropCfg::None => WindowBackdrop::None,
        BackdropCfg::Mica => WindowBackdrop::Mica,
        BackdropCfg::MicaAlt => WindowBackdrop::MicaAlt,
        BackdropCfg::Acrylic => WindowBackdrop::Acrylic,
    }
}

fn window_options(cfg: &myriad_lib::config::AppConfig) -> WindowOptions {
    let ui = &cfg.ui;
    let base = match ui.mode {
        Mode::Drawer => WindowOptions::launcher_panel()
            .windows(|w| w.tool_window(ui.skip_taskbar)),
        Mode::Float => WindowOptions::default()
            .borderless(true)
            .transparent(true)
            .always_on_top(ui.always_on_top)
            .resizable(true)
            .windows(|w| w.tool_window(ui.skip_taskbar)),
        Mode::Desktop => WindowOptions::default()
            .borderless(true)
            .transparent(true)
            .always_on_top(false)
            .resizable(false)
            .windows(|w| w.no_activate(true).tool_window(true)),
    };
    base.visible(!ui.start_hidden).min_size((360.0, 320.0))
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

fn tray_menu(pinned: bool, click_through: bool, is_desktop: bool) -> Vec<TrayItem> {
    let mut items = vec![
        TrayItem::Action { id: "show".into(), label: "显示 万象".into(), enabled: true },
        TrayItem::Check {
            id: "toggle_pin".into(),
            label: "钉在桌面底层".into(),
            enabled: true,
            checked: pinned,
        },
        TrayItem::Check {
            id: "toggle_click_through".into(),
            label: "鼠标穿透（锁定）".into(),
            enabled: true,
            checked: click_through,
        },
    ];
    if is_desktop {
        items.push(TrayItem::Action {
            id: "reset_pos".into(),
            label: "重新对齐屏幕右侧".into(),
            enabled: true,
        });
    } else {
        items.push(TrayItem::Submenu {
            label: "停靠位置".into(),
            enabled: true,
            items: vec![
                TrayItem::Action { id: "anchor_tr".into(), label: "右上角".into(), enabled: true },
                TrayItem::Action { id: "anchor_br".into(), label: "右下角".into(), enabled: true },
                TrayItem::Action { id: "anchor_tl".into(), label: "左上角".into(), enabled: true },
                TrayItem::Action { id: "anchor_bl".into(), label: "左下角".into(), enabled: true },
            ],
        });
        items.push(TrayItem::Action {
            id: "reset_pos".into(),
            label: "重置窗口位置".into(),
            enabled: true,
        });
    }
    items.extend([
        TrayItem::Separator,
        TrayItem::Action { id: "config".into(), label: "自定义卡片与配置…".into(), enabled: true },
        TrayItem::Action { id: "refresh".into(), label: "刷新全部卡片".into(), enabled: true },
        TrayItem::Action { id: "reload".into(), label: "重新加载 sources.toml".into(), enabled: true },
        TrayItem::Separator,
        TrayItem::Action { id: "quit".into(), label: "退出".into(), enabled: true },
    ]);
    items
}

fn spawn_tray(pinned: bool, click_through: bool, is_desktop: bool) -> Option<Arc<Tray>> {
    let spec = TraySpec::new("myriad", "万象", tray_icon())
        .tooltip("万象 (Myriad) · 桌面行情与配额")
        .menu(tray_menu(pinned, click_through, is_desktop));
    match Tray::new(spec, move |event| match event {
        rune::TrayEvent::Activate { .. } => state::show_window(true),
        rune::TrayEvent::Menu(id) => match id.as_str() {
            "show" => state::show_window(true),
            "toggle_pin" => state::post_action(UiAction::TogglePin),
            "toggle_click_through" => state::post_action(UiAction::ToggleClickThrough),
            "anchor_tr" => state::post_action(UiAction::SetAnchor(Anchor::TopRight)),
            "anchor_br" => state::post_action(UiAction::SetAnchor(Anchor::BottomRight)),
            "anchor_tl" => state::post_action(UiAction::SetAnchor(Anchor::TopLeft)),
            "anchor_bl" => state::post_action(UiAction::SetAnchor(Anchor::BottomLeft)),
            "reset_pos" => state::post_action(UiAction::ResetPosition),
            "config" => state::post_action(UiAction::OpenConfig),
            "refresh" => {
                state::post(engine::EngineCmd::RefreshAll);
                state::show_window(true);
            }
            "reload" => state::post(engine::EngineCmd::ReloadConfig),
            "quit" => {
                state::post_action(UiAction::Quit);
            }
            _ => {}
        },
        _ => {}
    }) {
        Ok(tray) => Some(Arc::new(tray)),
        Err(err) => {
            eprintln!("Myriad: 托盘图标不可用: {err}");
            None
        }
    }
}

fn main() {
    let cfg_path = engine::config_path();
    let cache_dir = engine::cache_dir();
    let state = State::new(cfg_path, cache_dir.clone());

    let cfg = state.cfg.clone();
    let is_desktop = cfg.ui.mode == Mode::Desktop;
    let start_dock_width = ui::desktop_logical_width(&cfg);
    let size = if is_desktop {
        (start_dock_width, 960.0)
    } else {
        (cfg.ui.width, cfg.ui.height)
    };
    let backdrop = backdrop_of(&cfg.ui.backdrop);
    let opts = window_options(&cfg);
    let hotkey = cfg.ui.hotkey.clone();
    let start_pinned = state.desktop_pinned;
    let start_click_through = state.click_through;
    let remember_position = cfg.ui.remember_position;
    let start_anchor = cfg.ui.anchor;
    let ready_cache_dir = cache_dir.clone();

    let spec = AppSpec::<State> {
        setup: Some(State::setup),
        scenes: &[
            ("demo", state::seed_demo),
            ("config", state::seed_config_overview),
            ("config-stocks", state::seed_config_stocks),
            ("config-fx", state::seed_config_fx),
        ],
        poll: Some(poll),
        on_key: Some(key_handler),
        ..AppSpec::new("万象 · Myriad", size, || unreachable!("state supplied with_state"), view_alias)
    };

    let app = App::new(spec)
        .with_state(state)
        .max_native_materials(16)
        .window_options(opts)
        .window_backdrop(backdrop)
        .keep_running()
        .on_ready(move |window| {
            desktop::set_locked_dock(is_desktop);
            desktop::ensure_attached(window, start_pinned);
            if is_desktop {
                desktop::apply_right_dock(window, start_dock_width);
            } else if remember_position
                && let Some(saved) = desktop::load_bounds(&ready_cache_dir)
            {
                desktop::apply_bounds(window, saved);
            } else if start_anchor != Anchor::None {
                desktop::apply_anchor(window, start_anchor);
            }
            if start_click_through {
                let _ = window.set_click_through(true);
            }
            if start_pinned {
                desktop::enforce_pin(window);
            }
            state::set_window(window.clone());
        })
        .on_focus(|s, focused, _| s.focus = focused)
        .global_shortcut(&hotkey, hotkey_handler);
    state::set_quit_hook(app.handle());
    let tray = spawn_tray(start_pinned, start_click_through, is_desktop);
    if let Some(ref tray_arc) = tray {
        let tray_for_hook = Arc::clone(tray_arc);
        state::set_tray_sync_hook(move |pinned, click_through| {
            tray_for_hook.set_menu(tray_menu(pinned, click_through, is_desktop));
        });
    }
    app.run();
}
