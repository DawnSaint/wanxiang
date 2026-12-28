//! 万象 (Myriad) view: a Liquid Glass desktop widget of nine compact cards,
//! with per-card refresh buttons, freshness labels and error strips.

use rune::tok;
use rune::{
    Color, Cx, El, MaterialParams, ScrollSpec, Shadow, SystemMaterial, TextStyle, col, el, oklch,
    oklcha, row, text,
};

use crate::config::{AaConfig, BackdropCfg, CardKind, Mode};
use crate::editor::EditorTab;
use crate::model::{
    CardPayload, FundRow, Headline, ModelRow, ModelSort, ProviderQuota, QuoteGroup, QuoteRow,
    age_label,
};
use crate::state::{State, UiAction, card_visible};
use crate::ui_config;

pub use crate::desktop::{
    DESKTOP_CARD_GAP, DESKTOP_CARD_WIDTH, DESKTOP_PAD_X, DESKTOP_PAD_Y, desktop_columns,
    desktop_logical_width,
};

// ───────────────────────────── palette ─────────────────────────────────

#[derive(Clone, Copy)]
pub(crate) struct Pal {
    pub bg: Color,
    pub header: Color,
    pub card: Color,
    pub sheet: Color,
    pub sheet_sidebar: Color,
    pub surface: Color,
    pub card_border: Color,
    pub card_hover_border: Color,
    pub text: Color,
    pub sub: Color,
    pub faint: Color,
    pub sep: Color,
    pub chip: Color,
    pub row_hover: Color,
    pub btn: Color,
    pub btn_hover: Color,
    pub accent: Color,
    pub accent_soft: Color,
    pub primary_fill: Color,
    pub up: Color,
    pub down: Color,
    pub warn: Color,
    pub danger: Color,
    pub track: Color,
    pub text_shadow: Option<Color>,
}

fn palette(dark: bool, glass: bool, floating_cards: bool) -> Pal {
    let base = tok::theme(dark);
    if dark {
        let bg = if floating_cards {
            oklcha(0.0, 0.0, 0.0, 0.0)
        } else {
            oklcha(0.165, 0.012, 265.0, if glass { 0.62 } else { 1.0 })
        };
        let header = if floating_cards {
            oklcha(0.0, 0.0, 0.0, 0.0)
        } else {
            oklcha(0.19, 0.012, 265.0, if glass { 0.30 } else { 1.0 })
        };
        let card = if floating_cards {
            // Whisper-thin dark glass tint so Win11 HostBackdropBrush wallpaper blur shines vividly.
            oklcha(0.14, 0.010, 258.0, 0.18)
        } else {
            oklcha(0.235, 0.012, 265.0, if glass { 0.58 } else { 0.96 })
        };
        let btn = if floating_cards {
            oklcha(1.0, 0.0, 0.0, 0.08)
        } else {
            oklcha(1.0, 0.0, 0.0, 0.075)
        };
        let btn_hover = if floating_cards {
            oklcha(1.0, 0.0, 0.0, 0.16)
        } else {
            oklcha(1.0, 0.0, 0.0, 0.14)
        };
        Pal {
            bg,
            header,
            card,
            sheet: oklch(0.165, 0.015, 265.0),
            sheet_sidebar: oklch(0.138, 0.014, 265.0),
            surface: oklcha(1.0, 0.0, 0.0, if floating_cards { 0.08 } else { 0.055 }),
            card_border: oklcha(1.0, 0.0, 0.0, if floating_cards { 0.34 } else { 0.075 }),
            card_hover_border: oklcha(1.0, 0.0, 0.0, if floating_cards { 0.52 } else { 0.16 }),
            text: oklch(0.985, 0.003, 265.0),
            sub: oklch(if floating_cards { 0.90 } else { 0.76 }, 0.008, 265.0),
            faint: oklch(if floating_cards { 0.80 } else { 0.60 }, 0.008, 265.0),
            sep: oklcha(1.0, 0.0, 0.0, if floating_cards { 0.11 } else { 0.08 }),
            chip: oklcha(1.0, 0.0, 0.0, if floating_cards { 0.13 } else { 0.09 }),
            row_hover: oklcha(1.0, 0.0, 0.0, if floating_cards { 0.10 } else { 0.055 }),
            btn,
            btn_hover,
            accent: oklch(if floating_cards { 0.79 } else { 0.75 }, 0.13, 244.0),
            accent_soft: oklcha(0.79, 0.13, 244.0, if floating_cards { 0.24 } else { 0.22 }),
            primary_fill: oklch(0.56, 0.165, 252.0),
            up: oklch(if floating_cards { 0.72 } else { 0.685 }, 0.20, 24.0),
            down: oklch(if floating_cards { 0.77 } else { 0.72 }, 0.165, 158.0),
            warn: oklch(0.82, 0.15, 78.0),
            danger: oklch(0.70, 0.19, 22.0),
            track: oklcha(1.0, 0.0, 0.0, if floating_cards { 0.15 } else { 0.10 }),
            text_shadow: floating_cards.then(|| Color::BLACK.alpha(0.45)),
        }
    } else {
        let bg = if floating_cards {
            oklcha(0.0, 0.0, 0.0, 0.0)
        } else {
            oklcha(0.95, 0.012, 265.0, if glass { 0.72 } else { 1.0 })
        };
        let header = if floating_cards {
            oklcha(0.0, 0.0, 0.0, 0.0)
        } else {
            oklcha(1.0, 0.0, 0.0, if glass { 0.32 } else { 1.0 })
        };
        let card = if floating_cards {
            oklcha(0.99, 0.004, 258.0, 0.24)
        } else {
            oklcha(1.0, 0.0, 0.0, if glass { 0.74 } else { 0.98 })
        };
        let btn = if floating_cards {
            oklcha(0.18, 0.02, 265.0, 0.06)
        } else {
            oklcha(0.2, 0.02, 265.0, 0.07)
        };
        let btn_hover = if floating_cards {
            oklcha(0.18, 0.02, 265.0, 0.12)
        } else {
            oklcha(0.2, 0.02, 265.0, 0.13)
        };
        Pal {
            bg,
            header,
            card,
            sheet: oklch(0.985, 0.004, 265.0),
            sheet_sidebar: oklch(0.955, 0.007, 265.0),
            surface: oklcha(0.2, 0.02, 265.0, 0.055),
            card_border: oklcha(1.0, 0.0, 0.0, if floating_cards { 0.78 } else { 0.10 }),
            card_hover_border: oklcha(1.0, 0.0, 0.0, if floating_cards { 0.96 } else { 0.20 }),
            text: oklch(0.18, 0.012, 265.0),
            sub: oklch(if floating_cards { 0.34 } else { 0.44 }, 0.015, 265.0),
            faint: oklch(if floating_cards { 0.44 } else { 0.58 }, 0.012, 265.0),
            sep: oklcha(0.2, 0.02, 265.0, 0.09),
            chip: oklcha(0.2, 0.02, 265.0, 0.07),
            row_hover: oklcha(0.18, 0.02, 265.0, if floating_cards { 0.07 } else { 0.055 }),
            btn,
            btn_hover,
            accent: oklch(0.53, 0.16, 252.0),
            accent_soft: oklcha(0.53, 0.16, 252.0, 0.18),
            primary_fill: oklch(0.52, 0.17, 252.0),
            up: oklch(0.545, 0.205, 25.0),
            down: oklch(0.50, 0.135, 155.0),
            warn: oklch(0.62, 0.15, 70.0),
            danger: oklch(0.55, 0.19, 24.0),
            track: oklcha(0.2, 0.02, 265.0, 0.10),
            text_shadow: None,
        }
    }
    .with_base(base)
}

impl Pal {
    fn with_base(self, _base: tok::Theme) -> Self {
        self
    }
}

pub(crate) fn f(size: f32, weight: f32) -> TextStyle {
    TextStyle::new(size, weight)
}

pub(crate) fn tnum(size: f32, weight: f32) -> TextStyle {
    TextStyle::new(size, weight).features("'tnum' 1")
}

/// Renders text with a delicate drop shadow when sitting over luminous dark glass
/// so bright or busy wallpaper highlights never wash out legibility.
fn lbl(content: impl Into<String>, style: TextStyle, color: Color, pal: &Pal) -> El {
    let t = text(content.into()).font(style).color(color);
    match pal.text_shadow {
        Some(sh) => t.text_shadow(0.0, 1.0, 3.0, sh),
        None => t,
    }
}

fn move_color(pct: Option<f64>, pal: &Pal) -> Color {
    match pct {
        Some(v) if v > 0.0 => pal.up,
        Some(v) if v < 0.0 => pal.down,
        _ => pal.sub,
    }
}

fn liquid_glass_params(dark: bool) -> MaterialParams {
    if dark {
        // Luminous chromatic glass: low luminosity attenuation keeps the live blurred
        // wallpaper glowing through, while boosted saturation yields Apple-like depth.
        MaterialParams::new()
            .tint(oklch(0.24, 0.010, 250.0))
            .luminosity_opacity(0.30)
            .tint_opacity(0.05)
            .saturation(1.90)
    } else {
        MaterialParams::new()
            .tint(oklch(0.99, 0.004, 255.0))
            .luminosity_opacity(0.36)
            .tint_opacity(0.06)
            .saturation(1.75)
    }
}

/// Styles a floating desktop surface with per-element Win11 system material blur
/// (`SystemMaterial::Glass`), luminous top-to-bottom specular rim lighting, subtle
/// refracted inner edge, and soft floating elevation.
fn apply_liquid_glass(surface: El, dark: bool, radius: f32, pal: &Pal) -> El {
    let (rim_top, rim_bottom, inner_bevel) = if dark {
        (
            oklcha(1.0, 0.0, 0.0, 0.44),
            oklcha(1.0, 0.0, 0.0, 0.11),
            oklcha(1.0, 0.0, 0.0, 0.22),
        )
    } else {
        (
            oklcha(1.0, 0.0, 0.0, 0.88),
            oklcha(1.0, 0.0, 0.0, 0.34),
            oklcha(1.0, 0.0, 0.0, 0.72),
        )
    };
    let drop_shadow = Color::BLACK.alpha(if dark { 0.24 } else { 0.12 });
    surface
        .radius(radius)
        .continuous_corners()
        .system_material_with(SystemMaterial::Glass, liquid_glass_params(dark))
        .fill(pal.card)
        .border_gradient(1.0, rim_top, rim_bottom)
        .hover_border(pal.card_hover_border)
        .box_shadow(Shadow {
            x: 0.0,
            y: 1.0,
            blur: 1.5,
            spread: 0.0,
            color: inner_bevel,
            inset: true,
        })
        .shadow(8.0, 20.0, drop_shadow)
}

// ───────────────────────────── entry view ──────────────────────────────

pub fn view(s: &State, cx: &mut Cx<State>) -> El {
    let dark = cx.system_dark();
    let glass = s.cfg.ui.backdrop != BackdropCfg::None;
    let headless_desktop = s.cfg.ui.mode == Mode::Desktop;
    let floating_cards = headless_desktop && !glass;
    let pal = palette(dark, glass, floating_cards);
    let (win_w, win_h) = cx.window_size();
    let board = board(s, &pal, dark, win_w, headless_desktop, floating_cards);

    let mut root = col().w_full().h_full().fill(pal.bg);
    if !headless_desktop {
        root = root
            .child(header_bar(s, &pal, floating_cards))
            .child(el().w_full().h(1.0).fill(pal.sep));
    }
    root = root.child(board);
    if headless_desktop
        && let Some(toast) = desktop_toast(s, &pal, dark, floating_cards)
    {
        root = root.child(toast);
    }
    if s.editor.open {
        root = root.child(ui_config::config_modal(s, &pal, win_w, win_h));
    }
    root
}

fn desktop_toast(s: &State, pal: &Pal, dark: bool, floating_cards: bool) -> Option<El> {
    let (label, color) = if let Some(note) = s.notice.as_deref() {
        let warn = note.starts_with("配置")
            || note.contains("失败")
            || note.contains("无法")
            || note.contains("回退");
        (short(note, 34), if warn { pal.warn } else { pal.accent })
    } else if s.cfg_error.is_some() {
        ("配置有误，请检查 sources.toml".to_owned(), pal.warn)
    } else {
        return None;
    };

    let base = row()
        .key("desktop/toast")
        .gap(6.0)
        .center_y()
        .px(12.0)
        .py(6.0)
        .child(el().size(6.0, 6.0).radius(3.0).fill(color))
        .child(text(label).font(f(11.0, 580.0)).color(pal.text).truncate());
    let pill = if floating_cards {
        apply_liquid_glass(base, dark, 999.0, pal)
    } else {
        base.radius(999.0)
            .fill(pal.card)
            .border(1.0, color.alpha(0.35))
    };
    Some(
        el()
            .pin(Some(DESKTOP_PAD_Y), Some(DESKTOP_PAD_X), None, Some(DESKTOP_PAD_X))
            .center()
            .child(pill),
    )
}

fn header_bar(s: &State, pal: &Pal, floating_cards: bool) -> El {
    let cfg = &s.cfg;
    let mark = el()
        .size(18.0, 18.0)
        .radius(6.0)
        .fill(pal.accent_soft)
        .border(1.0, pal.accent.alpha(0.45))
        .center()
        .child(text("万").font(f(10.5, 780.0)).color(pal.accent));
    let mut brand = row().gap(6.0).center_y().child(mark).child(
        text(cfg.ui.title.clone()).font(f(12.5, 700.0)).color(pal.text),
    );
    if floating_cards {
        brand = brand
            .px(8.0)
            .py(4.0)
            .radius(999.0)
            .fill(pal.card)
            .border(1.0, pal.card_border);
    }

    let mut right: Vec<El> = Vec::new();
    if let Some(note) = s.notice.as_deref() {
        let tinted = note.starts_with("配置") || note.contains("失败") || note.contains("无法") || note.contains("回退");
        let c = if tinted { pal.warn } else { pal.accent };
        right.push(
            el()
                .px(8.0)
                .py(3.5)
                .radius(999.0)
                .fill(if floating_cards { pal.card } else { c.alpha(0.14) })
                .border(1.0, c.alpha(0.32))
                .max_w(220.0)
                .child(text(short(note, 28)).font(f(10.5, 540.0)).color(c).truncate()),
        );
    }
    if s.cfg_error.is_some() {
        right.push(
            el()
                .px(7.0)
                .py(3.5)
                .radius(999.0)
                .fill(pal.warn.alpha(0.18))
                .child(text("配置有误").font(f(10.5, 580.0)).color(pal.warn)),
        );
    }
    if s.cfg.ui.mode == Mode::Drawer {
        right.push(
            pill_button("header/hide", "收起", pal, false, floating_cards).on_press(
                |s: &mut State, tx: &mut rune::Tx| {
                    s.queue_action(UiAction::HideWindow);
                    tx.request_poll();
                },
            ),
        );
    }
    right.push(
        pill_button("header/config", "配置", pal, s.editor.open, floating_cards)
            .help("自定义展示的卡片列表与每张卡片的监控项")
            .on_press(|s: &mut State, _: &mut rune::Tx| {
                if s.editor.open {
                    s.close_config();
                } else {
                    s.open_config(EditorTab::Overview);
                }
            }),
    );
    let pin_label = if s.desktop_pinned { "置底" } else { "浮窗" };
    right.push(
        pill_button("header/pin", pin_label, pal, s.desktop_pinned, floating_cards)
            .help(if s.desktop_pinned { "当前已钉在桌面底层，点击取消置底" } else { "点击钉在桌面底层" })
            .on_press(|s: &mut State, tx: &mut rune::Tx| {
                s.queue_action(UiAction::TogglePin);
                tx.request_poll();
            }),
    );
    let ct_label = if s.click_through { "穿透中" } else { "穿透" };
    right.push(
        pill_button("header/click-through", ct_label, pal, s.click_through, floating_cards)
            .help("开启后鼠标点击会穿透到下层桌面/窗口（右键托盘菜单解除）")
            .on_press(|s: &mut State, tx: &mut rune::Tx| {
                s.queue_action(UiAction::ToggleClickThrough);
                tx.request_poll();
            }),
    );
    right.push(
        pill_button("refresh-all", "↻", pal, true, floating_cards)
            .help("刷新全部卡片 (R)")
            .on_press(|s: &mut State, tx: &mut rune::Tx| {
                s.refresh_all(tx.clock());
            }),
    );

    let left = row().gap(8.0).center_y().grow(1.0).min_w(0.0).child(brand);
    let (h, px, pt) = if floating_cards { (38.0, 10.0, 6.0) } else { (48.0, 16.0, 0.0) };
    row()
        .w_full()
        .h(h)
        .px(px)
        .pt(pt)
        .gap(6.0)
        .center_y()
        .fill(pal.header)
        .window_drag()
        .child(left)
        .children(right)
}

fn short(s: &str, max_chars: usize) -> String {
    if s.chars().count() <= max_chars {
        return s.to_owned();
    }
    let mut out: String = s.chars().take(max_chars.saturating_sub(1)).collect();
    out.push('…');
    out
}

fn pill_button(key: &str, label: &str, pal: &Pal, primary: bool, floating_cards: bool) -> El {
    let (fill, hover, fg, border) = if primary {
        (
            if floating_cards { pal.card } else { pal.accent.alpha(0.20) },
            pal.accent.alpha(0.28),
            pal.accent,
            pal.accent.alpha(0.45),
        )
    } else {
        (pal.btn, pal.btn_hover, pal.text, pal.card_border)
    };
    el()
        .key(key)
        .role("button")
        .label(label)
        .focusable(true)
        .no_window_drag()
        .px(9.0)
        .py(4.0)
        .radius(999.0)
        .fill(fill)
        .hover_fill(hover)
        .border(1.0, border)
        .child(text(label).font(f(11.0, 600.0)).color(fg))
}

// ───────────────────────────── board ───────────────────────────────────

fn board(
    s: &State,
    pal: &Pal,
    dark: bool,
    win_w: f32,
    headless_desktop: bool,
    floating_cards: bool,
) -> El {
    let visible: Vec<CardKind> = s
        .cfg
        .ordered_cards()
        .into_iter()
        .filter(|&kind| card_visible(&s.cfg, kind))
        .collect();
    if visible.is_empty() {
        let base = col()
            .px(22.0)
            .py(18.0)
            .gap(10.0)
            .items_center()
            .child(text("当前没有启用任何卡片").font(f(14.0, 680.0)).color(pal.text))
            .child(
                text("点击下方按钮自定义需要展示的行情、资讯或配额卡片")
                    .font(f(11.5, 480.0))
                    .color(pal.sub),
            )
            .child(
                pill_button("empty/open-config", "打开自定义配置", pal, true, floating_cards)
                    .on_press(|s: &mut State, _: &mut rune::Tx| s.open_config(EditorTab::Overview)),
            );
        let card = if floating_cards {
            apply_liquid_glass(base, dark, 22.0, pal)
        } else {
            base.radius(14.0).fill(pal.card).border(1.0, pal.card_border)
        };
        return el().grow(1.0).px(DESKTOP_PAD_X).center().child(card);
    }

    let col_count = if headless_desktop {
        desktop_columns(&s.cfg)
    } else {
        let max_cols = if win_w >= 960.0 {
            3
        } else if win_w >= 520.0 {
            2
        } else {
            1
        };
        max_cols.min(visible.len()).max(1)
    };
    let mut columns: Vec<Vec<El>> = (0..col_count).map(|_| Vec::new()).collect();
    for (idx, kind) in visible.into_iter().enumerate() {
        columns[idx % col_count].push(card_view(s, kind, pal, dark, floating_cards));
    }
    let gap = if headless_desktop { DESKTOP_CARD_GAP } else { 12.0 };
    let pad_x = if headless_desktop { DESKTOP_PAD_X } else { 14.0 };
    let pad_top = if headless_desktop { DESKTOP_PAD_Y } else { 12.0 };
    let pad_bot = if headless_desktop { DESKTOP_PAD_Y } else { 16.0 };
    let cols: Vec<El> = columns
        .into_iter()
        .map(|cards| col().grow(1.0).min_w(0.0).gap(gap).children(cards))
        .collect();
    col()
        .key("board")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .scroll(ScrollSpec { stick_bottom: false })
        .px(pad_x)
        .pt(pad_top)
        .pb(pad_bot)
        .child(row().w_full().items_start().gap(gap).children(cols))
}

fn card_shell(
    key: String,
    title: &str,
    subtitle: Option<String>,
    trailing: Vec<El>,
    body: Vec<El>,
    pal: &Pal,
    dark: bool,
    floating_cards: bool,
) -> El {
    let mut head_right = Vec::new();
    head_right.extend(trailing);
    let mut title_row = row().w_full().gap(6.0).center_y();
    title_row = title_row.child(lbl(title, f(13.0, 680.0), pal.text, pal));
    if let Some(sub) = subtitle {
        if floating_cards {
            title_row = title_row.child(lbl(sub, f(10.5, 520.0), pal.faint, pal));
        } else {
            title_row = title_row.child(
                el().px(5.0)
                    .py(1.5)
                    .radius(5.0)
                    .fill(pal.chip)
                    .child(text(sub).font(f(9.5, 560.0)).color(pal.sub)),
            );
        }
    }
    title_row = title_row.child(el().grow(1.0)).children(head_right);

    let (px, py, gap) = if floating_cards {
        (15.0, 12.0, 7.0)
    } else {
        (12.0, 10.0, 6.0)
    };
    let mut inner = col().w_full().min_w(0.0).gap(gap).child(title_row);
    inner = inner.children(body);
    let base = el()
        .key(key)
        .w_full()
        .min_w(0.0)
        .px(px)
        .pt(py)
        .pb(py)
        .child(inner);
    if floating_cards {
        apply_liquid_glass(base, dark, 22.0, pal)
    } else {
        base.radius(14.0)
            .fill(pal.card)
            .border(1.0, pal.card_border)
            .hover_border(pal.card_hover_border)
    }
}

/// Header pieces shared by every card: freshness label + subtle ghost actions.
fn card_controls(kind: CardKind, s: &State, pal: &Pal, floating_cards: bool) -> Vec<El> {
    let card = s.card(kind);
    let full_fresh = card.updated_label(s.now_ms);
    let display_fresh = if floating_cards {
        card.age_secs(s.now_ms)
            .map(age_label)
            .unwrap_or_else(|| "待更新".to_owned())
    } else {
        full_fresh.clone()
    };
    let label_color = if card.error().is_some() {
        pal.warn
    } else if card.loading {
        pal.accent
    } else if card.from_cache() {
        pal.sub
    } else {
        pal.faint
    };
    let time = lbl(display_fresh, tnum(10.5, 500.0), label_color, pal)
        .help(format!("上次成功更新：{full_fresh}"));
    let (btn_fill, btn_radius) = if floating_cards {
        (Color::TRANSPARENT, 999.0)
    } else {
        (pal.btn, 7.0)
    };
    let cfg_btn = el()
        .key(format!("config/{}", kind.id()))
        .role("button")
        .label(format!("配置{}", s.cfg.card(kind).title))
        .help("配置此卡片展示哪些项")
        .focusable(true)
        .size(22.0, 22.0)
        .radius(btn_radius)
        .center()
        .fill(btn_fill)
        .hover_fill(pal.btn_hover)
        .child(lbl("⋯", f(12.5, 680.0), if floating_cards { pal.faint } else { pal.sub }, pal))
        .on_press(move |s: &mut State, _: &mut rune::Tx| {
            s.open_config(EditorTab::Card(kind));
        });
    let btn_label = if card.loading { "…" } else { "↻" };
    let btn = el()
        .key(format!("refresh/{}", kind.id()))
        .role("button")
        .label(format!("刷新{}", s.cfg.card(kind).title))
        .focusable(true)
        .size(22.0, 22.0)
        .radius(btn_radius)
        .center()
        .fill(if card.loading { pal.accent_soft } else { btn_fill })
        .hover_fill(if card.loading { pal.accent.alpha(0.26) } else { pal.btn_hover })
        .child(lbl(
            btn_label,
            f(12.5, 650.0),
            if card.loading {
                pal.accent
            } else if floating_cards {
                pal.faint
            } else {
                pal.sub
            },
            pal,
        ))
        .on_press(move |s: &mut State, tx: &mut rune::Tx| s.refresh_card(kind, tx.clock()));
    vec![time, cfg_btn, btn]
}

fn card_view(s: &State, kind: CardKind, pal: &Pal, dark: bool, floating_cards: bool) -> El {
    let meta = s.cfg.card(kind);
    let card = s.card(kind);
    let payload = card.payload();
    let mut body: Vec<El> = Vec::new();
    let mut subtitle: Option<String> = None;

    match kind {
        CardKind::Stocks => {
            if let Some(CardPayload::Quotes(b)) = payload {
                if !floating_cards {
                    subtitle = Some("A / 港 / 美".into());
                }
                body.extend(quote_groups(&b.groups, kind, pal, dark, floating_cards));
            }
        }
        CardKind::Gold => {
            if let Some(CardPayload::Quotes(b)) = payload {
                if !floating_cards {
                    subtitle = Some("内外盘".into());
                }
                body.extend(quote_groups(&b.groups, kind, pal, dark, floating_cards));
            }
        }
        CardKind::Fx => {
            if let Some(CardPayload::Quotes(b)) = payload {
                subtitle = Some(if floating_cards {
                    format!("基准 {}", s.cfg.fx.base)
                } else {
                    s.cfg.fx.base.clone()
                });
                if floating_cards {
                    body.extend(fx_grid(&b.groups, pal));
                } else {
                    body.extend(quote_groups(&b.groups, kind, pal, dark, false));
                }
            }
        }
        CardKind::Funds => {
            if let Some(CardPayload::Funds(b)) = payload {
                if !floating_cards {
                    subtitle = Some("盘中估值".into());
                }
                body.extend(funds_body(&b.rows, pal, floating_cards));
            }
        }
        CardKind::Npm => {
            if let Some(CardPayload::Versions(rows)) = payload {
                let changed = rows.iter().filter(|r| r.changed).count();
                if changed > 0 {
                    subtitle = Some(format!("{changed} 个更新"));
                } else if !floating_cards {
                    subtitle = Some("已是最新".into());
                }
                body.extend(npm_body(rows, pal, floating_cards));
            }
        }
        CardKind::Hn => {
            if let Some(CardPayload::Headlines(b)) = payload {
                body.extend(headline_tabs(b.tabs.first().map(|t| t.items.as_slice()).unwrap_or(&[]), kind, pal));
            }
        }
        CardKind::It => {
            if let Some(CardPayload::Headlines(b)) = payload {
                let active = s.it_tab.min(b.tabs.len().saturating_sub(1));
                body.extend(it_tabs(&b.tabs, active, pal));
            }
        }
        CardKind::Aa => {
            if let Some(CardPayload::Models(b)) = payload {
                let sort = s.aa_sort;
                subtitle = Some(match sort {
                    ModelSort::Intelligence => "按智能分".into(),
                    ModelSort::Speed => "按速度".into(),
                    ModelSort::Price => "按价格".into(),
                });
                body.extend(aa_sort_tabs(sort, pal));
                body.extend(aa_body(&b.rows, sort, &s.cfg.aa, pal));
            }
        }
        CardKind::Quota => {
            if let Some(CardPayload::Quotas(providers)) = payload {
                body.extend(quota_body(providers, pal, dark));
            }
        }
    }

    // Status strips.
    if let Some(err) = card.error() {
        let strip = el()
            .w_full()
            .min_w(0.0)
            .px(9.0)
            .py(6.0)
            .radius(10.0)
            .fill(pal.warn.alpha(0.15))
            .child(lbl(format!("⚠ {err}"), f(11.0, 500.0), pal.warn, pal).w_full().max_lines(4));
        body.push(strip);
    }
    if payload.is_none() && card.error().is_none() && !card.loading {
        body.push(empty_hint(kind, pal));
    }
    if card.loading && payload.is_none() {
        body.push(
            row().w_full().py(8.0).gap(8.0).center_y().child(
                lbl("正在获取数据…", f(12.0, 520.0), pal.accent, pal),
            ),
        );
    }
    if let Some(note) = payload_note(payload) {
        let hide_static_source = floating_cards && note.starts_with("来源：");
        if !hide_static_source {
            body.push(lbl(note, f(10.0, 460.0), pal.faint, pal).w_full().max_lines(2));
        }
    }

    let mut trailing = card_controls(kind, s, pal, floating_cards);
    if card.loading && payload.is_some() {
        trailing.insert(0, el().size(5.0, 5.0).radius(2.5).fill(pal.accent));
    }
    card_shell(format!("card/{}", kind.id()), &meta.title, subtitle, trailing, body, pal, dark, floating_cards)
}

fn empty_hint(kind: CardKind, pal: &Pal) -> El {
    let hint = match kind {
        CardKind::Aa => "在环境变量 ARTIFICIAL_ANALYSIS_API_KEY 或 sources.toml [aa].api_key 中配置 Key 后即可拉取排行榜（结果本地缓存 6 小时）。",
        CardKind::Quota => "未读到本机 CLI 额度：请确认已安装 AGY / Codex CLI 并处于登录状态。",
        CardKind::Npm => "填写 [npm].packages 后刷新。",
        CardKind::Hn => "等待 Hacker News 首页数据。",
        CardKind::It => "等待 Hugging Face / Lobste.rs 列表。",
        _ => "等待首次刷新，或点击右上角 ↻ 手动获取。",
    };
    el().w_full().min_w(0.0).py(8.0).child(text(hint).w_full().font(f(11.5, 470.0)).color(pal.faint).max_lines(4))
}

fn payload_note(payload: Option<&CardPayload>) -> Option<&str> {
    match payload {
        Some(CardPayload::Quotes(b)) => b.note.as_deref(),
        Some(CardPayload::Funds(b)) => b.note.as_deref(),
        Some(CardPayload::Headlines(b)) => b.note.as_deref(),
        Some(CardPayload::Models(b)) => b.note.as_deref(),
        _ => None,
    }
}

// ───────────────────────────── quote cards ─────────────────────────────

fn hairline_sep(pal: &Pal) -> El {
    el().w_full().h(1.0).fill(pal.sep)
}

fn quote_groups(
    groups: &[QuoteGroup],
    kind: CardKind,
    pal: &Pal,
    _dark: bool,
    floating_cards: bool,
) -> Vec<El> {
    if floating_cards {
        let mut rows_out = Vec::new();
        for (gi, group) in groups.iter().enumerate() {
            for (ri, quote) in group.rows.iter().enumerate() {
                if !rows_out.is_empty() {
                    rows_out.push(hairline_sep(pal));
                }
                rows_out.push(desktop_quote_row(quote, &group.label, kind, gi, ri, pal));
            }
        }
        return vec![col().w_full().gap(0.0).children(rows_out)];
    }

    let mut out = Vec::new();
    for (gi, group) in groups.iter().enumerate() {
        if groups.len() > 1 || group.label != "自选行情" {
            out.push(
                text(group.label.clone()).font(f(10.5, 620.0)).color(pal.faint),
            );
        }
        for (ri, quote) in group.rows.iter().enumerate() {
            out.push(quote_row(quote, kind, gi, ri, pal));
        }
    }
    out
}

fn chip(text_value: &str, fg: Color, bg: Color, size: f32) -> El {
    el().px(5.0).py(1.5).radius(5.0).fill(bg).child(text(text_value.to_owned()).font(f(size, 620.0)).color(fg))
}

/// Renders a crisp gain/loss percentage badge; on dark translucent glass uses white text
/// on a rich translucent jewel pill so it stays legible over any wallpaper color.
fn pct_pill(text_value: impl Into<String>, color: Color, pal: &Pal) -> El {
    let dark_glass = pal.text_shadow.is_some();
    let (bg, fg) = if dark_glass {
        (color.alpha(0.76), Color::WHITE)
    } else {
        (color.alpha(0.16), color)
    };
    el()
        .px(6.5)
        .py(1.5)
        .radius(6.5)
        .fill(bg)
        .child(lbl(text_value, tnum(10.5, 680.0), fg, pal))
}

/// Clean Apple-widget 2-line quote row used inside floating Liquid Glass cards.
fn desktop_quote_row(
    q: &QuoteRow,
    group_label: &str,
    kind: CardKind,
    gi: usize,
    ri: usize,
    pal: &Pal,
) -> El {
    let sub_meta = if kind == CardKind::Gold {
        group_label.to_owned()
    } else if let Some(tag) = &q.tag {
        format!("{tag} · {}", q.symbol)
    } else {
        q.symbol.clone()
    };
    let left = col()
        .grow(1.0)
        .min_w(0.0)
        .gap(1.5)
        .child(lbl(q.name.clone(), f(13.0, 600.0), pal.text, pal).truncate())
        .child(lbl(sub_meta, tnum(10.0, 480.0), pal.faint, pal).truncate());

    let chg = q.change_text.clone().unwrap_or_default();
    let chg_color = if chg.contains("停牌") { pal.faint } else { move_color(q.change_pct, pal) };
    let mut right = col()
        .items_end()
        .gap(2.0)
        .child(lbl(q.price.clone(), tnum(14.0, 680.0), pal.text, pal));
    if !chg.is_empty() {
        // Split "+11.72 +0.79%" into muted delta + clean colored percentage pill when present.
        let mut parts = chg.split_whitespace();
        let first = parts.next().unwrap_or("");
        let second = parts.next();
        if let Some(pct_str) = second {
            right = right.child(
                row()
                    .gap(5.0)
                    .center_y()
                    .child(lbl(first, tnum(10.0, 500.0), pal.faint, pal))
                    .child(pct_pill(pct_str, chg_color, pal)),
            );
        } else {
            right = right.child(lbl(chg, tnum(10.5, 580.0), chg_color, pal));
        }
    }

    let line = row()
        .key(format!("{}/{gi}/{ri}", kind.id()))
        .w_full()
        .gap(10.0)
        .center_y()
        .px(4.0)
        .py(6.5)
        .radius(10.0)
        .hover_fill(pal.row_hover)
        .child(left)
        .child(right);
    match &q.url {
        Some(url) => line.href(url.clone()),
        None => line,
    }
}

/// Compact 2-column inner glass grid for FX rates in floating Liquid Glass cards.
fn fx_grid(groups: &[QuoteGroup], pal: &Pal) -> Vec<El> {
    let flat: Vec<(usize, usize, &QuoteRow)> = groups
        .iter()
        .enumerate()
        .flat_map(|(gi, g)| g.rows.iter().enumerate().map(move |(ri, q)| (gi, ri, q)))
        .collect();
    let mut grid_rows = Vec::new();
    for pair in flat.chunks(2) {
        let mut r = row().w_full().gap(8.0);
        for &(gi, ri, q) in pair {
            let code = q
                .tag
                .as_deref()
                .and_then(|t| t.split('/').nth(1))
                .unwrap_or(&q.symbol);
            let cname = q
                .name
                .split('→')
                .nth(1)
                .map(str::trim)
                .unwrap_or(&q.name);
            let tile = col()
                .key(format!("fx/{gi}/{ri}"))
                .grow(1.0)
                .min_w(0.0)
                .gap(3.0)
                .px(10.0)
                .py(8.0)
                .radius(12.0)
                .fill(pal.surface)
                .hover_fill(pal.row_hover)
                .child(
                    row()
                        .w_full()
                        .gap(5.0)
                        .center_y()
                        .child(lbl(code, tnum(11.0, 700.0), pal.accent, pal))
                        .child(lbl(cname, f(10.5, 500.0), pal.faint, pal).truncate()),
                )
                .child(lbl(q.price.clone(), tnum(15.0, 680.0), pal.text, pal));
            let tile = match &q.url {
                Some(url) => tile.href(url.clone()),
                None => tile,
            };
            r = r.child(tile);
        }
        if pair.len() == 1 {
            r = r.child(el().grow(1.0).min_w(0.0));
        }
        grid_rows.push(r);
    }
    vec![col().w_full().gap(8.0).children(grid_rows)]
}

fn quote_row(q: &QuoteRow, kind: CardKind, gi: usize, ri: usize, pal: &Pal) -> El {
    let mut name_line = row().gap(6.0).center_y();
    if let Some(tag) = &q.tag {
        name_line = name_line.child(chip(tag, pal.accent, pal.accent_soft, 9.5));
    }
    name_line = name_line
        .child(text(q.name.clone()).font(f(13.0, 580.0)).color(pal.text).truncate())
        .child(text(q.symbol.clone()).font(tnum(10.5, 500.0)).color(pal.faint));

    let chg = q.change_text.clone().unwrap_or_default();
    let chg_color = if chg.contains("停牌") { pal.faint } else { move_color(q.change_pct, pal) };
    let mut right = col().items_end().gap(1.0).child(text(q.price.clone()).font(tnum(14.0, 650.0)).color(pal.text));
    if !chg.is_empty() {
        right = right.child(text(chg).font(tnum(11.0, 560.0)).color(chg_color));
    }

    let line = row()
        .key(format!("{}/{gi}/{ri}", kind.id()))
        .w_full()
        .gap(10.0)
        .center_y()
        .px(7.0)
        .py(5.0)
        .radius(9.0)
        .hover_fill(pal.row_hover)
        .child(col().grow(1.0).min_w(0.0).gap(3.0).child(name_line))
        .child(right);
    match &q.url {
        Some(url) => line.href(url.clone()),
        None => line,
    }
}

// ───────────────────────────── funds ───────────────────────────────────

fn funds_body(rows: &[FundRow], pal: &Pal, floating_cards: bool) -> Vec<El> {
    let mut items = Vec::new();
    for (i, row_) in rows.iter().enumerate() {
        if floating_cards && i > 0 {
            items.push(hairline_sep(pal));
        }
        let pct_text = row_
            .change_pct
            .map(|v| format!("{:+.2}%", v))
            .unwrap_or_else(|| "—".into());
        let pct_color = move_color(row_.change_pct, pal);
        let mut name_line = row().gap(5.0).center_y();
        name_line = name_line.child(
            lbl(row_.name.clone(), f(13.0, 600.0), pal.text, pal).truncate(),
        );
        if row_.estimated {
            name_line = name_line.child(chip("估", pal.accent, pal.accent_soft, 9.0));
        }
        let left = col()
            .grow(1.0)
            .min_w(0.0)
            .gap(2.0)
            .child(name_line)
            .child(lbl(row_.detail.clone(), tnum(10.0, 480.0), pal.faint, pal).truncate());
        let right = col()
            .items_end()
            .gap(2.0)
            .child(lbl(row_.value_text.clone(), tnum(14.0, 680.0), pal.text, pal))
            .child(if floating_cards {
                pct_pill(pct_text, pct_color, pal)
            } else {
                el()
                    .px(6.0)
                    .py(1.5)
                    .radius(6.0)
                    .fill(pct_color.alpha(0.14))
                    .child(lbl(pct_text, tnum(10.5, 620.0), pct_color, pal))
            });
        items.push(
            row()
                .key(format!("funds/{i}"))
                .w_full()
                .gap(10.0)
                .center_y()
                .px(if floating_cards { 4.0 } else { 7.0 })
                .py(if floating_cards { 6.5 } else { 5.0 })
                .radius(10.0)
                .hover_fill(pal.row_hover)
                .child(left)
                .child(right)
                .href(row_.url.clone()),
        );
    }
    if floating_cards {
        vec![col().w_full().gap(0.0).children(items)]
    } else {
        items
    }
}

// ───────────────────────────── npm ─────────────────────────────────────

fn npm_body(rows: &[crate::model::VersionRow], pal: &Pal, floating_cards: bool) -> Vec<El> {
    let mut items = Vec::new();
    for (i, v) in rows.iter().enumerate() {
        if floating_cards && i > 0 {
            items.push(hairline_sep(pal));
        }
        let mut name_line = row().gap(6.0).center_y();
        name_line = name_line.child(lbl(v.name.clone(), f(13.0, 600.0), pal.text, pal).truncate());
        if v.changed {
            name_line = name_line.child(el().size(6.0, 6.0).radius(3.0).fill(pal.up));
        }
        let detail = match &v.previous {
            Some(prev) => format!("新版本 · 原 {prev}"),
            None => "当前最新".to_owned(),
        };
        let left = col()
            .grow(1.0)
            .min_w(0.0)
            .gap(2.0)
            .child(name_line)
            .child(lbl(detail, f(10.0, 480.0), if v.changed { pal.up } else { pal.faint }, pal));
        let right = if v.changed {
            if floating_cards {
                pct_pill(format!("NEW {}", v.version), pal.up, pal)
            } else {
                el()
                    .px(7.0)
                    .py(2.0)
                    .radius(6.0)
                    .fill(pal.up.alpha(0.20))
                    .child(lbl(format!("NEW {}", v.version), tnum(10.5, 650.0), pal.up, pal))
            }
        } else {
            el().child(lbl(format!("v{}", v.version), tnum(12.0, 560.0), pal.sub, pal))
        };
        items.push(
            row()
                .key(format!("npm/{i}"))
                .w_full()
                .gap(10.0)
                .center_y()
                .px(if floating_cards { 4.0 } else { 7.0 })
                .py(if floating_cards { 6.0 } else { 5.0 })
                .radius(10.0)
                .opacity(if v.changed { 1.0 } else { 0.88 })
                .hover_fill(pal.row_hover)
                .child(left)
                .child(right)
                .href(v.url.clone()),
        );
    }
    if floating_cards {
        vec![col().w_full().gap(0.0).children(items)]
    } else {
        items
    }
}

// ───────────────────────────── headlines ───────────────────────────────

fn headline_rows(items: &[Headline], kind: CardKind, offset: usize, pal: &Pal) -> Vec<El> {
    let mut rows_out = Vec::new();
    for (i, h) in items.iter().enumerate() {
        if i > 0 {
            rows_out.push(hairline_sep(pal));
        }
        let idx = offset + i;
        rows_out.push(
            row()
                .key(format!("{kind_tag}/{idx}", kind_tag = kind.id()))
                .w_full()
                .gap(8.0)
                .items_start()
                .px(4.0)
                .py(6.5)
                .radius(10.0)
                .hover_fill(pal.row_hover)
                .child(
                    el()
                        .pt(1.0)
                        .w(18.0)
                        .child(lbl(format!("{:02}", idx + 1), tnum(10.5, 620.0), pal.faint, pal)),
                )
                .child(
                    col()
                        .grow(1.0)
                        .min_w(0.0)
                        .gap(2.0)
                        .child(lbl(h.title.clone(), f(12.5, 560.0), pal.text, pal).max_lines(2))
                        .child(lbl(h.meta.clone(), f(10.0, 470.0), pal.faint, pal).truncate()),
                )
                .href(h.url.clone()),
        );
    }
    vec![col().w_full().gap(0.0).children(rows_out)]
}

fn headline_tabs(items: &[Headline], kind: CardKind, pal: &Pal) -> Vec<El> {
    headline_rows(items, kind, 0, pal)
}

fn tab_pill(key: String, label: &str, active: bool, pal: &Pal) -> El {
    el()
        .key(key)
        .role("tab")
        .label(label)
        .focusable(true)
        .px(9.0)
        .py(4.0)
        .radius(8.0)
        .fill(if active { pal.accent_soft } else { pal.chip })
        .hover_fill(if active { pal.accent.alpha(0.24) } else { pal.btn_hover })
        .child(text(label.to_owned()).font(f(11.0, if active { 640.0 } else { 520.0 })).color(if active { pal.accent } else { pal.sub }))
}

fn it_tabs(tabs: &[crate::model::HeadlineTab], active: usize, pal: &Pal) -> Vec<El> {
    let mut out = Vec::new();
    if tabs.len() > 1 {
        let mut bar = row().gap(6.0);
        for (i, tab) in tabs.iter().enumerate() {
            let label = tab.label.clone();
            bar = bar.child(
                tab_pill(format!("it-tab/{i}"), &label, i == active, pal)
                    .on_press(move |s: &mut State, _: &mut rune::Tx| s.it_tab = i),
            );
        }
        out.push(bar);
    }
    if let Some(tab) = tabs.get(active) {
        out.extend(headline_rows(&tab.items, CardKind::It, 0, pal));
    }
    out
}

// ───────────────────────────── AA leaderboard ──────────────────────────

fn aa_sort_tabs(active: ModelSort, pal: &Pal) -> Vec<El> {
    let mut bar = row().gap(6.0);
    for sort in ModelSort::ALL {
        let label = sort.label();
        bar = bar.child(
            tab_pill(format!("aa-sort/{}", label), label, sort == active, pal)
                .on_press(move |s: &mut State, _: &mut rune::Tx| s.aa_sort = sort),
        );
    }
    vec![bar]
}

fn aa_body(rows: &[ModelRow], sort: ModelSort, cfg: &AaConfig, pal: &Pal) -> Vec<El> {
    sort.sorted(rows)
        .into_iter()
        .take(cfg.limit)
        .enumerate()
        .map(|(i, m)| {
            let intel = m.intelligence.map(|v| format!("{v:.1}")).unwrap_or_else(|| "—".into());
            let speed = m.speed.map(|v| format!("{v:.0}")).unwrap_or_else(|| "—".into());
            let price = m.price.map(|v| format!("${v:.2}")).unwrap_or_else(|| "—".into());
            let metric = |label: &str, value: &str, on: bool, pal: &Pal| -> El {
                col()
                    .items_end()
                    .gap(1.0)
                    .w(46.0)
                    .child(lbl(label, f(9.5, 560.0), if on { pal.accent } else { pal.faint }, pal))
                    .child(lbl(
                        value,
                        tnum(12.5, if on { 680.0 } else { 560.0 }),
                        if on { pal.text } else { pal.sub },
                        pal,
                    ))
            };
            let mut inner = row()
                .w_full()
                .gap(6.0)
                .center_y()
                .child(
                    el().w(18.0).child(lbl(
                        format!("{}", i + 1),
                        tnum(11.5, 700.0),
                        if i < 3 { pal.accent } else { pal.faint },
                        pal,
                    )),
                )
                .child(
                    col()
                        .grow(1.0)
                        .min_w(0.0)
                        .gap(2.0)
                        .child(lbl(m.name.clone(), f(12.5, 600.0), pal.text, pal).truncate())
                        .child(lbl(m.creator.clone(), f(10.0, 470.0), pal.faint, pal).truncate()),
                );
            if cfg.show_intelligence {
                inner = inner.child(metric("智能", &intel, sort == ModelSort::Intelligence, pal));
            }
            if cfg.show_speed {
                inner = inner.child(metric("tok/s", &speed, sort == ModelSort::Speed, pal));
            }
            if cfg.show_price {
                inner = inner.child(metric("$/M", &price, sort == ModelSort::Price, pal));
            }
            let wrapped = row()
                .key(format!("aa/{i}"))
                .w_full()
                .px(6.0)
                .py(5.0)
                .radius(9.0)
                .hover_fill(pal.row_hover)
                .child(inner);
            match &m.url {
                Some(url) => wrapped.href(url.clone()),
                None => wrapped,
            }
        })
        .collect()
}

// ───────────────────────────── quotas ──────────────────────────────────

fn quota_body(providers: &[ProviderQuota], pal: &Pal, _dark: bool) -> Vec<El> {
    let mut out = Vec::new();
    for (pi, p) in providers.iter().enumerate() {
        let mut head = row().w_full().gap(7.0).center_y();
        head = head
            .child(lbl(p.provider.clone(), f(13.0, 680.0), if p.ok { pal.text } else { pal.faint }, pal))
            .child(el().grow(1.0));
        if let Some(plan) = &p.plan {
            head = head.child(chip(plan, pal.accent, pal.accent_soft, 9.5));
        }
        if !p.ok {
            head = head.child(chip("不可用", pal.warn, pal.warn.alpha(0.16), 9.5));
        }
        let mut block = col().key(format!("quota/{pi}")).w_full().gap(7.0).child(head);
        for (bi, bar) in p.bars.iter().enumerate() {
            let frac = (bar.used_pct / 100.0).clamp(0.0, 1.0);
            let fill = if bar.used_pct >= 85.0 {
                pal.up
            } else if bar.used_pct >= 60.0 {
                pal.warn
            } else {
                pal.down
            };
            let top = row().w_full().gap(8.0).center_y()
                .child(lbl(bar.label.clone(), f(11.0, 560.0), pal.sub, pal).truncate())
                .child(el().grow(1.0))
                .child(lbl(bar.detail.clone(), tnum(10.0, 520.0), pal.faint, pal));
            let track = el()
                .w_full()
                .h(6.0)
                .radius(3.0)
                .fill(pal.track)
                .child(el().key(format!("quota/{pi}/{bi}")).h(6.0).radius(3.0).fill(fill).w_frac(frac.max(0.012)));
            block = block.child(col().w_full().gap(4.0).child(top).child(track));
        }
        if let Some(note) = &p.note {
            let color = if p.ok { pal.faint } else { pal.warn };
            block = block.child(lbl(note.clone(), f(10.0, 470.0), color, pal).max_lines(3));
        }
        out.push(block);
        if pi + 1 < providers.len() {
            out.push(el().w_full().h(1.0).fill(pal.sep));
        }
    }
    out
}

// ───────────────────────────── tests ───────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::AppConfig;
    use crate::model::*;
    use rune::{Env, Runtime};

    fn demo_state() -> State {
        let dir = std::env::temp_dir().join("myriad-ui-test");
        let _ = std::fs::create_dir_all(&dir);
        let mut s = State::new(dir.join("sources.toml"), dir.join("cache"));
        let quotes = QuotesBoard {
            groups: vec![QuoteGroup {
                label: "自选行情".into(),
                rows: vec![QuoteRow {
                    symbol: "600519".into(),
                    name: "贵州茅台".into(),
                    tag: Some("沪A".into()),
                    price: "1,498.12".into(),
                    change_text: Some("+11.72 +0.79%".into()),
                    change_pct: Some(0.79),
                    url: Some("https://gu.qq.com/sh600519/gp".into()),
                }],
            }],
            note: Some("来源：腾讯行情".into()),
        };
        s.cards.get_mut(&CardKind::Stocks).unwrap().snapshot = Some(Snapshot::fresh(CardPayload::Quotes(quotes), now_ms()));
        s
    }

    #[test]
    fn view_renders_and_finds_controls() {
        let env = Env::new(true, 1.0);
        let mut state = demo_state();
        let mut cfg = AppConfig::builtin();
        cfg.ui.mode = Mode::Float;
        state.cfg = std::sync::Arc::new(cfg);
        let mut rt = Runtime::new(state, view, (1240.0, 920.0), env);
        rt.frame(0.0);
        assert!(rt.find("refresh/stocks").is_some(), "per-card refresh control exists");
        assert!(rt.find("refresh-all").is_some(), "global refresh control exists");
        assert!(rt.find("card/aa").is_some(), "aa card renders while empty");
        let (x, y) = rt.find("refresh/stocks").unwrap();
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(1.0 / 60.0);
        assert!(rt.state.card(CardKind::Stocks).loading || rt.state.card(CardKind::Stocks).last_manual.is_some());
    }

    #[test]
    fn cooldown_blocks_double_refresh() {
        let mut s = demo_state();
        s.cfg = std::sync::Arc::new(AppConfig::builtin());
        s.refresh_card(CardKind::Hn, 10.0);
        assert!(s.card(CardKind::Hn).loading);
        s.cards.get_mut(&CardKind::Hn).unwrap().loading = false;
        s.refresh_card(CardKind::Hn, 11.0);
        // still in 3s cooldown
        assert!(!s.card(CardKind::Hn).loading);
        assert!(s.notice.as_deref().is_some_and(|n| n.contains("频繁")));
        s.refresh_card(CardKind::Hn, 14.0);
        assert!(s.card(CardKind::Hn).loading);
    }

    #[test]
    fn sort_buttons_switch_aa_order() {
        let env = Env::new(true, 1.0);
        let mut state = demo_state();
        let mut cfg = AppConfig::builtin();
        cfg.ui.mode = Mode::Float;
        state.cfg = std::sync::Arc::new(cfg);
        let models = ModelBoard {
            rows: vec![
                ModelRow { name: "SlowCheap".into(), creator: "x".into(), url: None, intelligence: Some(40.0), speed: Some(30.0), price: Some(0.2) },
                ModelRow { name: "FastPricey".into(), creator: "y".into(), url: None, intelligence: Some(60.0), speed: Some(200.0), price: Some(9.0) },
            ],
            note: None,
        };
        state.cards.get_mut(&CardKind::Aa).unwrap().snapshot = Some(Snapshot::fresh(CardPayload::Models(models), now_ms()));
        let mut rt = Runtime::new(state, view, (1240.0, 920.0), env);
        rt.frame(0.0);
        let (x, y) = rt.find("aa-sort/价格").unwrap();
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(1.0 / 60.0);
        assert_eq!(rt.state.aa_sort, ModelSort::Price);
    }

    #[test]
    fn headless_desktop_view_omits_header_and_fits_cards() {
        let env = Env::new(true, 1.0);
        let mut state = demo_state();
        let cfg = AppConfig::builtin();
        let w = desktop_logical_width(&cfg);
        assert_eq!(w, DESKTOP_PAD_X * 2.0 + DESKTOP_CARD_WIDTH);
        state.cfg = std::sync::Arc::new(cfg);
        let mut rt = Runtime::new(state, view, (w, 960.0), env);
        rt.frame(0.0);
        assert!(rt.find("header/config").is_none(), "desktop mode hides header");
        assert!(rt.find("header/pin").is_none(), "desktop mode hides header");
        assert!(rt.find("refresh-all").is_none(), "desktop mode hides header");
        assert!(rt.find("card/stocks").is_some());
        assert!(rt.find("config/stocks").is_some());
        assert!(rt.find("refresh/stocks").is_some());
        assert!(rt.find("card/gold").is_some());
    }

    #[test]
    fn config_modal_toggles_cards_and_persists_to_disk() {
        let env = Env::new(true, 1.0);
        let dir = std::env::temp_dir().join(format!("myriad-ui-cfg-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let cfg_path = dir.join("sources.toml");
        let mut state = State::new(cfg_path.clone(), dir.join("cache"));
        let mut cfg = AppConfig::builtin();
        cfg.ui.columns = 2;
        let w = desktop_logical_width(&cfg);
        state.cfg = std::sync::Arc::new(cfg);
        let mut rt = Runtime::new(state, view, (w, 900.0), env);
        rt.frame(0.0);

        // Open config via per-card "⋯" button, then switch to the overview tab
        let (x, y) = rt.find("config/stocks").expect("per-card stocks config button");
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(1.0 / 60.0);
        assert!(rt.state.editor.open);
        assert!(rt.find("config/sheet").is_some());

        let (ox, oy) = rt.find("config/tab/overview").expect("overview tab button");
        rt.pointer_down(ox, oy);
        rt.pointer_up(ox, oy);
        rt.frame(1.5 / 60.0);
        assert!(rt.find("config/toggle/stocks").is_some());

        // Toggle Stocks card off and save
        let (tx, ty) = rt.find("config/toggle/stocks").unwrap();
        rt.pointer_down(tx, ty);
        rt.pointer_up(tx, ty);
        rt.frame(2.0 / 60.0);
        assert!(!rt.state.editor.draft.stocks.enabled);

        let (sx, sy) = rt.find("config/save").unwrap();
        rt.pointer_down(sx, sy);
        rt.pointer_up(sx, sy);
        rt.frame(3.0 / 60.0);
        assert!(!rt.state.editor.open);
        assert!(!rt.state.cfg.stocks.enabled);
        assert!(rt.find("card/stocks").is_none(), "disabled card disappears from board");

        // Persisted to sources.toml
        let reloaded = AppConfig::load(&cfg_path).expect("saved sources.toml");
        assert!(!reloaded.stocks.enabled);

        // Click per-card config button on FX card to jump directly into FX item editor
        let (fx_x, fx_y) = rt.find("config/fx").expect("per-card fx config button");
        rt.pointer_down(fx_x, fx_y);
        rt.pointer_up(fx_x, fx_y);
        rt.frame(4.0 / 60.0);
        assert_eq!(rt.state.editor.tab, EditorTab::Card(CardKind::Fx));
        assert!(rt.find("config/fx/base/CNY").is_some());

        // Switch FX base currency to CNY via preset chip and save
        let (bx, by) = rt.find("config/fx/base/CNY").unwrap();
        rt.pointer_down(bx, by);
        rt.pointer_up(bx, by);
        rt.frame(5.0 / 60.0);
        assert_eq!(rt.state.editor.draft.fx.base, "CNY");

        let (sx, sy) = rt.find("config/save").unwrap();
        rt.pointer_down(sx, sy);
        rt.pointer_up(sx, sy);
        rt.frame(6.0 / 60.0);
        assert_eq!(rt.state.cfg.fx.base, "CNY");

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn empty_board_offers_config_cta() {
        let env = Env::new(true, 1.0);
        let mut state = demo_state();
        let mut cfg = AppConfig::builtin();
        cfg.stocks.enabled = false;
        cfg.gold.enabled = false;
        cfg.funds.enabled = false;
        cfg.fx.enabled = false;
        cfg.npm.enabled = false;
        cfg.hn.enabled = false;
        cfg.it.enabled = false;
        cfg.aa.enabled = false;
        cfg.quota.enabled = false;
        state.cfg = std::sync::Arc::new(cfg);
        let mut rt = Runtime::new(state, view, (680.0, 720.0), env);
        rt.frame(0.0);
        let (x, y) = rt.find("empty/open-config").expect("empty board config CTA");
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(1.0 / 60.0);
        assert!(rt.state.editor.open);
    }
}
