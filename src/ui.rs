//! DeskPulse view: a glass dashboard of nine compact cards in three masonry
//! columns, with per-card refresh buttons, freshness labels and error strips.

use rune::tok::{self, type_};
use rune::{Color, Cx, El, ScrollSpec, TextStyle, col, el, oklch, oklcha, row, text};

use crate::config::{BackdropCfg, CardKind, Mode};
use crate::model::{
    CardPayload, FundRow, Headline, ModelRow, ModelSort, ProviderQuota, QuoteGroup, QuoteRow,
};
use crate::state::{State, card_visible};

// ───────────────────────────── palette ─────────────────────────────────

#[derive(Clone, Copy)]
struct Pal {
    bg: Color,
    header: Color,
    card: Color,
    card_border: Color,
    card_hover_border: Color,
    text: Color,
    sub: Color,
    faint: Color,
    sep: Color,
    chip: Color,
    row_hover: Color,
    btn: Color,
    btn_hover: Color,
    accent: Color,
    accent_soft: Color,
    up: Color,
    down: Color,
    warn: Color,
    track: Color,
}

fn palette(dark: bool, glass: bool) -> Pal {
    let base = tok::theme(dark);
    if dark {
        let card_alpha = if glass { 0.58 } else { 0.96 };
        Pal {
            bg: oklcha(0.165, 0.012, 265.0, if glass { 0.62 } else { 1.0 }),
            header: oklcha(0.19, 0.012, 265.0, if glass { 0.30 } else { 1.0 }),
            card: oklcha(0.235, 0.012, 265.0, card_alpha),
            card_border: oklcha(1.0, 0.0, 0.0, 0.075),
            card_hover_border: oklcha(1.0, 0.0, 0.0, 0.16),
            text: oklch(0.965, 0.004, 265.0),
            sub: oklch(0.745, 0.012, 265.0),
            faint: oklch(0.58, 0.012, 265.0),
            sep: oklcha(1.0, 0.0, 0.0, 0.065),
            chip: oklcha(1.0, 0.0, 0.0, 0.075),
            row_hover: oklcha(1.0, 0.0, 0.0, 0.045),
            btn: oklcha(1.0, 0.0, 0.0, 0.075),
            btn_hover: oklcha(1.0, 0.0, 0.0, 0.14),
            accent: oklch(0.75, 0.125, 248.0),
            accent_soft: oklcha(0.75, 0.125, 248.0, 0.16),
            up: oklch(0.685, 0.185, 25.0),
            down: oklch(0.72, 0.145, 158.0),
            warn: oklch(0.79, 0.15, 78.0),
            track: oklcha(1.0, 0.0, 0.0, 0.085),
        }
    } else {
        let card_alpha = if glass { 0.74 } else { 0.98 };
        Pal {
            bg: oklcha(0.95, 0.012, 265.0, if glass { 0.72 } else { 1.0 }),
            header: oklcha(1.0, 0.0, 0.0, if glass { 0.32 } else { 1.0 }),
            card: oklcha(1.0, 0.0, 0.0, card_alpha),
            card_border: oklcha(0.2, 0.02, 265.0, 0.10),
            card_hover_border: oklcha(0.2, 0.02, 265.0, 0.20),
            text: oklch(0.235, 0.012, 265.0),
            sub: oklch(0.46, 0.015, 265.0),
            faint: oklch(0.62, 0.012, 265.0),
            sep: oklcha(0.2, 0.02, 265.0, 0.09),
            chip: oklcha(0.2, 0.02, 265.0, 0.065),
            row_hover: oklcha(0.2, 0.02, 265.0, 0.05),
            btn: oklcha(0.2, 0.02, 265.0, 0.07),
            btn_hover: oklcha(0.2, 0.02, 265.0, 0.13),
            accent: oklch(0.53, 0.16, 252.0),
            accent_soft: oklcha(0.53, 0.16, 252.0, 0.14),
            up: oklch(0.545, 0.205, 25.0),
            down: oklch(0.50, 0.135, 155.0),
            warn: oklch(0.62, 0.15, 70.0),
            track: oklcha(0.2, 0.02, 265.0, 0.09),
        }
    }
    .with_base(base)
}

impl Pal {
    fn with_base(self, _base: tok::Theme) -> Self {
        self
    }
}

fn f(size: f32, weight: f32) -> TextStyle {
    TextStyle::new(size, weight)
}

fn tnum(size: f32, weight: f32) -> TextStyle {
    TextStyle::new(size, weight).features("'tnum' 1")
}

fn move_color(pct: Option<f64>, pal: &Pal) -> Color {
    match pct {
        Some(v) if v > 0.0 => pal.up,
        Some(v) if v < 0.0 => pal.down,
        _ => pal.sub,
    }
}

// ───────────────────────────── entry view ──────────────────────────────

pub fn view(s: &State, cx: &mut Cx<State>) -> El {
    let dark = cx.system_dark();
    let glass = s.cfg.ui.backdrop != BackdropCfg::None;
    let pal = palette(dark, glass);
    let header = header_bar(s, &pal, dark);
    let board = board(s, &pal, dark);
    col()
        .w_full()
        .h_full()
        .fill(pal.bg)
        .child(header)
        .child(el().w_full().h(1.0).fill(pal.sep))
        .child(board)
}

fn header_bar(s: &State, pal: &Pal, _dark: bool) -> El {
    let cfg = &s.cfg;
    let mark = el()
        .size(30.0, 30.0)
        .radius(9.0)
        .fill(pal.accent_soft)
        .border(1.0, pal.accent.alpha(0.45))
        .center()
        .child(text("D").font(f(15.0, 750.0)).color(pal.accent));
    let titles = col().gap(1.0).child(text(cfg.ui.title.clone()).font(type_::TITLE).color(pal.text)).child(
        text(cfg.ui.subtitle.clone()).font(f(11.5, 480.0)).color(pal.sub),
    );

    let mut right: Vec<El> = Vec::new();
    if let Some(note) = s.notice.as_deref() {
        let tinted = note.starts_with("配置") || note.contains("失败") || note.contains("无法") || note.contains("回退");
        let c = if tinted { pal.warn } else { pal.accent };
        right.push(
            el()
                .px(10.0)
                .py(5.0)
                .radius(8.0)
                .fill(c.alpha(0.14))
                .max_w(330.0)
                .child(text(short(note, 44)).font(f(11.5, 520.0)).color(c).truncate()),
        );
    }
    if s.cfg_error.is_some() {
        right.push(
            el().px(9.0).py(5.0).radius(8.0).fill(pal.warn.alpha(0.16)).child(
                text("配置有误 · 用内置默认值").font(f(11.5, 560.0)).color(pal.warn),
            ),
        );
    }
    if s.cfg.ui.mode == Mode::Drawer {
        right.push(
            pill_button("header/hide", "收起", pal, false).on_press(|_: &mut State, _: &mut rune::Tx| {
                crate::state::hide_window();
            }),
        );
    }
    right.push(
        pill_button("refresh-all", "↻ 全部刷新", pal, true).on_press(|s: &mut State, tx: &mut rune::Tx| {
            s.refresh_all(tx.clock());
        }),
    );

    let left = row().gap(12.0).center_y().grow(1.0).min_w(0.0).child(mark).child(titles);
    row()
        .w_full()
        .h(66.0)
        .px(20.0)
        .gap(10.0)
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

fn pill_button(key: &str, label: &str, pal: &Pal, primary: bool) -> El {
    let (fill, hover, fg, border) = if primary {
        (pal.accent.alpha(0.20), pal.accent.alpha(0.30), pal.accent, pal.accent.alpha(0.35))
    } else {
        (pal.btn, pal.btn_hover, pal.text, pal.card_border)
    };
    el()
        .key(key)
        .role("button")
        .label(label)
        .focusable(true)
        .no_window_drag()
        .px(12.0)
        .py(7.0)
        .radius(9.0)
        .fill(fill)
        .hover_fill(hover)
        .border(1.0, border)
        .child(text(label).font(f(12.0, 600.0)).color(fg))
}

// ───────────────────────────── board ───────────────────────────────────

fn board(s: &State, pal: &Pal, dark: bool) -> El {
    let mut columns: [Vec<El>; 3] = [Vec::new(), Vec::new(), Vec::new()];
    for kind in CardKind::ALL {
        if !card_visible(&s.cfg, kind) {
            continue;
        }
        let card = card_view(s, kind, pal, dark);
        columns[kind.column()].push(card);
    }
    let cols: Vec<El> = columns
        .into_iter()
        .map(|cards| col().grow(1.0).min_w(0.0).gap(13.0).children(cards))
        .collect();
    if cols.iter().all(|c| c_is_empty(c)) {
        return el().grow(1.0).center().child(text("所有卡片均已在 sources.toml 中停用").color(pal.sub));
    }
    col()
        .key("board")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .scroll(ScrollSpec { stick_bottom: false })
        .px(16.0)
        .pt(14.0)
        .pb(18.0)
        .child(row().w_full().items_start().gap(13.0).children(cols))
}

fn c_is_empty(_c: &El) -> bool {
    false
}

fn card_shell(key: String, title: &str, subtitle: Option<String>, trailing: Vec<El>, body: Vec<El>, pal: &Pal) -> El {
    let mut head_right = Vec::new();
    head_right.extend(trailing);
    let mut title_row = row().w_full().gap(8.0).center_y();
    title_row = title_row.child(text(title.to_owned()).font(f(14.5, 680.0)).color(pal.text));
    if let Some(sub) = subtitle {
        title_row = title_row.child(el().px(6.0).py(2.0).radius(5.0).fill(pal.chip).child(text(sub).font(f(10.0, 560.0)).color(pal.sub)));
    }
    title_row = title_row.child(el().grow(1.0)).children(head_right);

    let mut inner = col().w_full().min_w(0.0).gap(8.0).child(title_row);
    inner = inner.children(body);
    el()
        .key(key)
        .w_full()
        .min_w(0.0)
        .radius(16.0)
        .fill(pal.card)
        .border(1.0, pal.card_border)
        .hover_border(pal.card_hover_border)
        .px(14.0)
        .pt(12.0)
        .pb(12.0)
        .child(inner)
}

/// Header pieces shared by every card: freshness label + manual refresh button.
fn card_controls(kind: CardKind, s: &State, pal: &Pal) -> Vec<El> {
    let card = s.card(kind);
    let fresh = card.updated_label(s.now_ms);
    let label_color = if card.error().is_some() {
        pal.warn
    } else if card.loading {
        pal.accent
    } else if card.from_cache() {
        pal.sub
    } else {
        pal.faint
    };
    let time = text(fresh).font(tnum(10.5, 500.0)).color(label_color).help(format!(
        "上次成功更新：{}",
        card.updated_label(s.now_ms)
    ));
    let btn_label = if card.loading { "…" } else { "↻" };
    let btn = el()
        .key(format!("refresh/{}", kind.id()))
        .role("button")
        .label(format!("刷新{}", s.cfg.card(kind).title))
        .focusable(true)
        .size(26.0, 24.0)
        .radius(7.0)
        .center()
        .fill(if card.loading { pal.accent_soft } else { pal.btn })
        .hover_fill(if card.loading { pal.accent.alpha(0.26) } else { pal.btn_hover })
        .child(text(btn_label).font(f(13.0, 650.0)).color(if card.loading { pal.accent } else { pal.sub }))
        .on_press(move |s: &mut State, tx: &mut rune::Tx| s.refresh_card(kind, tx.clock()));
    vec![time, btn]
}

fn card_view(s: &State, kind: CardKind, pal: &Pal, dark: bool) -> El {
    let meta = s.cfg.card(kind);
    let card = s.card(kind);
    let payload = card.payload();
    let mut body: Vec<El> = Vec::new();
    let mut subtitle: Option<String> = None;

    match kind {
        CardKind::Stocks => {
            if let Some(CardPayload::Quotes(b)) = payload {
                subtitle = Some("A / 港 / 美".into());
                body.extend(quote_groups(&b.groups, kind, pal, dark));
            }
        }
        CardKind::Gold => {
            if let Some(CardPayload::Quotes(b)) = payload {
                subtitle = Some("内外盘".into());
                body.extend(quote_groups(&b.groups, kind, pal, dark));
            }
        }
        CardKind::Fx => {
            if let Some(CardPayload::Quotes(b)) = payload {
                subtitle = Some(s.cfg.fx.base.clone());
                body.extend(quote_groups(&b.groups, kind, pal, dark));
            }
        }
        CardKind::Funds => {
            if let Some(CardPayload::Funds(b)) = payload {
                subtitle = Some("盘中估值".into());
                body.extend(funds_body(&b.rows, pal));
            }
        }
        CardKind::Npm => {
            if let Some(CardPayload::Versions(rows)) = payload {
                let changed = rows.iter().filter(|r| r.changed).count();
                subtitle = Some(if changed > 0 { format!("{changed} 个更新") } else { "已是最新".into() });
                body.extend(npm_body(rows, pal));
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
                body.extend(aa_body(&b.rows, sort, s.cfg.aa.limit, pal));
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
            .radius(8.0)
            .fill(pal.warn.alpha(0.13))
            .child(text(format!("⚠ {err}")).w_full().font(f(11.0, 500.0)).color(pal.warn).max_lines(4));
        body.push(strip);
    }
    if payload.is_none() && card.error().is_none() && !card.loading {
        body.push(empty_hint(kind, pal));
    }
    if card.loading && payload.is_none() {
        body.push(
            row().w_full().py(10.0).gap(8.0).center_y().child(
                text("正在获取数据…").font(f(12.5, 520.0)).color(pal.accent),
            ),
        );
    }
    if let Some(note) = payload_note(payload) {
        body.push(text(note.to_owned()).w_full().font(f(10.5, 450.0)).color(pal.faint).max_lines(2));
    }

    let mut trailing = card_controls(kind, s, pal);
    if card.loading && payload.is_some() {
        trailing.insert(0, el().size(6.0, 6.0).radius(3.0).fill(pal.accent));
    }
    card_shell(format!("card/{}", kind.id()), &meta.title, subtitle, trailing, body, pal)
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

fn quote_groups(groups: &[QuoteGroup], kind: CardKind, pal: &Pal, _dark: bool) -> Vec<El> {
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

fn funds_body(rows: &[FundRow], pal: &Pal) -> Vec<El> {
    rows.iter()
        .enumerate()
        .map(|(i, row_)| {
            let pct_text = row_
                .change_pct
                .map(|v| format!("{:+.2}%", v))
                .unwrap_or_else(|| "—".into());
            let pct_color = move_color(row_.change_pct, pal);
            let mut name_line = row().gap(6.0).center_y();
            if row_.estimated {
                name_line = name_line.child(chip("估", pal.accent, pal.accent_soft, 9.5));
            }
            name_line = name_line.child(
                text(row_.name.clone()).font(f(13.0, 580.0)).color(pal.text).truncate(),
            );
            let left = col()
                .grow(1.0)
                .min_w(0.0)
                .gap(3.0)
                .child(name_line)
                .child(text(row_.detail.clone()).font(tnum(10.5, 480.0)).color(pal.faint).truncate());
            let right = col()
                .items_end()
                .gap(2.0)
                .child(text(row_.value_text.clone()).font(tnum(14.0, 650.0)).color(pal.text))
                .child(
                    el()
                        .px(6.0)
                        .py(1.5)
                        .radius(6.0)
                        .fill(pct_color.alpha(0.14))
                        .child(text(pct_text).font(tnum(10.5, 620.0)).color(pct_color)),
                );
            row()
                .key(format!("funds/{i}"))
                .w_full()
                .gap(10.0)
                .center_y()
                .px(7.0)
                .py(5.0)
                .radius(9.0)
                .hover_fill(pal.row_hover)
                .child(left)
                .child(right)
                .href(row_.url.clone())
        })
        .collect()
}

// ───────────────────────────── npm ─────────────────────────────────────

fn npm_body(rows: &[crate::model::VersionRow], pal: &Pal) -> Vec<El> {
    rows.iter()
        .enumerate()
        .map(|(i, v)| {
            let mut name_line = row().gap(7.0).center_y();
            name_line = name_line.child(text(v.name.clone()).font(f(13.0, 620.0)).color(pal.text).truncate());
            if v.changed {
                name_line = name_line.child(el().size(7.0, 7.0).radius(3.5).fill(pal.up));
            }
            let detail = match &v.previous {
                Some(prev) => format!("新版本 · 原 {prev}"),
                None => "当前最新".to_owned(),
            };
            let left = col()
                .grow(1.0)
                .min_w(0.0)
                .gap(3.0)
                .child(name_line)
                .child(text(detail).font(f(10.5, 480.0)).color(if v.changed { pal.up } else { pal.faint }));
            let right = if v.changed {
                el()
                    .px(7.0)
                    .py(2.5)
                    .radius(7.0)
                    .fill(pal.up.alpha(0.15))
                    .child(text(format!("NEW {}", v.version)).font(tnum(11.0, 650.0)).color(pal.up))
            } else {
                el().child(text(format!("v{}", v.version)).font(tnum(12.0, 560.0)).color(pal.sub))
            };
            row()
                .key(format!("npm/{i}"))
                .w_full()
                .gap(10.0)
                .center_y()
                .px(7.0)
                .py(5.0)
                .radius(9.0)
                .opacity(if v.changed { 1.0 } else { 0.86 })
                .hover_fill(pal.row_hover)
                .child(left)
                .child(right)
                .href(v.url.clone())
        })
        .collect()
}

// ───────────────────────────── headlines ───────────────────────────────

fn headline_rows(items: &[Headline], kind: CardKind, offset: usize, pal: &Pal) -> Vec<El> {
    items
        .iter()
        .enumerate()
        .map(|(i, h)| {
            let idx = offset + i;
            row()
                .key(format!("{kind_tag}/{idx}", kind_tag = kind.id()))
                .w_full()
                .gap(8.0)
                .items_start()
                .px(7.0)
                .py(6.0)
                .radius(9.0)
                .hover_fill(pal.row_hover)
                .child(
                    el()
                        .pt(1.0)
                        .w(18.0)
                        .child(text(format!("{:02}", idx + 1)).font(tnum(10.5, 620.0)).color(pal.faint)),
                )
                .child(
                    col().grow(1.0).min_w(0.0).gap(2.0).child(
                        text(h.title.clone()).font(f(12.5, 540.0)).color(pal.text).max_lines(2),
                    )
                    .child(text(h.meta.clone()).font(f(10.5, 470.0)).color(pal.faint).truncate()),
                )
                .href(h.url.clone())
        })
        .collect()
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

fn aa_body(rows: &[ModelRow], sort: ModelSort, limit: usize, pal: &Pal) -> Vec<El> {
    sort.sorted(rows)
        .into_iter()
        .take(limit)
        .enumerate()
        .map(|(i, m)| {
            let intel = m.intelligence.map(|v| format!("{v:.1}")).unwrap_or_else(|| "—".into());
            let speed = m.speed.map(|v| format!("{v:.0}")).unwrap_or_else(|| "—".into());
            let price = m.price.map(|v| format!("${v:.2}")).unwrap_or_else(|| "—".into());
            let metric = |label: &str, value: &str, on: bool, pal: &Pal| -> El {
                col()
                    .items_end()
                    .gap(1.0)
                    .w(54.0)
                    .child(text(label).font(f(9.5, 560.0)).color(if on { pal.accent } else { pal.faint }))
                    .child(text(value.to_owned()).font(tnum(12.5, if on { 680.0 } else { 560.0 })).color(if on { pal.text } else { pal.sub }))
            };
            let inner = row()
                .w_full()
                .gap(8.0)
                .center_y()
                .child(
                    el().w(20.0).child(
                        text(format!("{}", i + 1))
                            .font(tnum(11.5, 700.0))
                            .color(if i < 3 { pal.accent } else { pal.faint }),
                    ),
                )
                .child(
                    col()
                        .grow(1.0)
                        .min_w(0.0)
                        .gap(2.0)
                        .child(text(m.name.clone()).font(f(12.5, 600.0)).color(pal.text).truncate())
                        .child(text(m.creator.clone()).font(f(10.5, 470.0)).color(pal.faint).truncate()),
                )
                .child(metric("智能", &intel, sort == ModelSort::Intelligence, pal))
                .child(metric("tok/s", &speed, sort == ModelSort::Speed, pal))
                .child(metric("$/M", &price, sort == ModelSort::Price, pal));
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
            .child(text(p.provider.clone()).font(f(13.5, 680.0)).color(if p.ok { pal.text } else { pal.faint }))
            .child(el().grow(1.0));
        if let Some(plan) = &p.plan {
            head = head.child(chip(plan, pal.accent, pal.accent_soft, 10.0));
        }
        if !p.ok {
            head = head.child(chip("不可用", pal.warn, pal.warn.alpha(0.14), 10.0));
        }
        let mut block = col().key(format!("quota/{pi}")).w_full().gap(8.0).child(head);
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
                .child(text(bar.label.clone()).font(f(11.5, 560.0)).color(pal.sub).truncate())
                .child(el().grow(1.0))
                .child(text(bar.detail.clone()).font(tnum(10.5, 520.0)).color(pal.faint));
            let track = el()
                .w_full()
                .h(6.0)
                .radius(3.0)
                .fill(pal.track)
                .child(el().key(format!("quota/{pi}/{bi}")).h(6.0).radius(3.0).fill(fill).w_frac(frac.max(0.012)));
            block = block.child(col().w_full().gap(5.0).child(top).child(track));
        }
        if let Some(note) = &p.note {
            let color = if p.ok { pal.faint } else { pal.warn };
            block = block.child(text(note.clone()).font(f(10.5, 470.0)).color(color).max_lines(3));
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
        let dir = std::env::temp_dir().join("deskpulse-ui-test");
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
        state.cfg = std::sync::Arc::new(AppConfig::builtin());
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
}
