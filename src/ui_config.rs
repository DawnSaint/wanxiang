//! In-app configuration modal: toggle and reorder dashboard cards, and edit
//! per-card displayed items, counts, metrics and refresh intervals.

use rune::{Color, El, ScrollSpec, TextEdit, col, el, row, text, text_input};

use crate::config::CardKind;
use crate::editor::{
    BoardPreset, EditorTab, FUND_PRESETS, FX_BASE_PRESETS, FX_QUOTE_PRESETS, NPM_PRESETS,
    SGE_PRESETS, STOCK_PRESETS, card_badge, card_summary, stock_market_tag,
};
use crate::model::ModelSort;
use crate::sources::fx::currency_name;
use crate::state::State;
use crate::ui::{Pal, f, tnum};

/// Full-window scrim + centered glass modal sheet for customizing Myriad (万象).
pub(crate) fn config_modal(s: &State, pal: &Pal, win_w: f32, win_h: f32) -> El {
    let narrow = win_w < 560.0;
    let pad = if narrow { 10.0 } else { 16.0 };
    let sheet_w = (win_w - pad * 2.0).clamp(320.0, 700.0);
    let sheet_h = (win_h - pad * 2.0).clamp(280.0, 660.0);

    let header = modal_header(s, pal, narrow);
    let body = if narrow {
        col()
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .child(detail_pane(s, pal, true))
    } else {
        row()
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .child(sidebar(s, pal))
            .child(el().w(1.0).h_full().fill(pal.sep))
            .child(detail_pane(s, pal, false))
    };
    let footer = modal_footer(s, pal);

    let sheet = col()
        .key("config/sheet")
        .role("dialog")
        .label("自定义看板配置")
        .no_window_drag()
        .w(sheet_w)
        .h(sheet_h)
        .radius(16.0)
        .fill(pal.sheet)
        .border(1.0, pal.card_hover_border)
        .modal(true, |s: &mut State| s.close_config())
        .child(header)
        .child(el().w_full().h(1.0).fill(pal.sep))
        .child(body)
        .child(el().w_full().h(1.0).fill(pal.sep))
        .child(footer);

    el()
        .key("config/scrim")
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .fill(Color::BLACK.alpha(0.46))
        .center()
        .no_window_drag()
        .child(sheet)
}

fn modal_header(s: &State, pal: &Pal, narrow: bool) -> El {
    let (title, subtitle) = match s.editor.tab {
        EditorTab::Overview => ("自定义看板".to_owned(), "勾选要展示的列表、调整顺序，或进入单卡配置具体项"),
        EditorTab::Card(kind) => (
            format!("配置 · {}", s.editor.draft.card(kind).title),
            "调整此卡片展示的具体项、数量与刷新频率",
        ),
    };
    let mut left_row = row().gap(8.0).center_y().grow(1.0).min_w(0.0);
    if narrow && matches!(s.editor.tab, EditorTab::Card(_)) {
        left_row = left_row.child(
            small_btn("config/back", "← 列表", pal, false)
                .on_press(|s: &mut State, _: &mut rune::Tx| s.editor.select_tab(EditorTab::Overview)),
        );
    }
    left_row = left_row.child(
        col()
            .grow(1.0)
            .min_w(0.0)
            .gap(2.0)
            .child(text(title).font(f(14.0, 700.0)).color(pal.text).truncate())
            .child(text(subtitle).font(f(10.5, 480.0)).color(pal.faint).truncate()),
    );

    let reset = small_btn("config/reset", "恢复默认", pal, false)
        .help("将所有卡片列表与监控项恢复为内置默认值（需点保存生效）")
        .on_press(|s: &mut State, _: &mut rune::Tx| s.editor.reset_to_defaults());
    let close = el()
        .key("config/close")
        .role("button")
        .label("关闭配置")
        .focusable(true)
        .size(26.0, 26.0)
        .radius(8.0)
        .center()
        .fill(pal.surface)
        .hover_fill(pal.btn_hover)
        .child(text("×").font(f(15.0, 620.0)).color(pal.sub))
        .on_press(|s: &mut State, _: &mut rune::Tx| s.close_config());

    row()
        .w_full()
        .px(14.0)
        .py(10.0)
        .gap(8.0)
        .center_y()
        .child(left_row)
        .child(reset)
        .child(close)
}

fn modal_footer(s: &State, pal: &Pal) -> El {
    let dirty = s.editor.is_dirty(&s.cfg);
    let status = if dirty {
        el()
            .px(8.0)
            .py(3.0)
            .radius(999.0)
            .fill(pal.accent_soft)
            .child(text("有未保存修改").font(f(10.5, 600.0)).color(pal.accent))
    } else {
        text("修改保存后自动写入 sources.toml 并热重载")
            .font(f(10.5, 480.0))
            .color(pal.faint)
            .truncate()
    };

    let cancel = action_btn("config/cancel", "取消", pal, false)
        .on_press(|s: &mut State, _: &mut rune::Tx| s.close_config());
    let save = action_btn("config/save", "保存并生效", pal, true)
        .help("保存到 sources.toml 并立即刷新受影响的卡片 (Ctrl+S)")
        .on_press(|s: &mut State, tx: &mut rune::Tx| {
            s.save_config(tx.clock());
        });

    row()
        .w_full()
        .px(14.0)
        .py(10.0)
        .gap(8.0)
        .center_y()
        .child(el().grow(1.0).min_w(0.0).child(status))
        .child(cancel)
        .child(save)
}

// ───────────────────────────── left sidebar ─────────────────────────────

fn sidebar(s: &State, pal: &Pal) -> El {
    let draft = &s.editor.draft;
    let enabled_count = CardKind::ALL.iter().filter(|k| draft.card(**k).enabled).count();
    let overview_active = s.editor.tab == EditorTab::Overview;

    let overview_btn = row()
        .key("config/tab/overview")
        .role("tab")
        .label("全部列表")
        .focusable(true)
        .w_full()
        .px(10.0)
        .py(8.0)
        .radius(9.0)
        .gap(8.0)
        .center_y()
        .fill(if overview_active { pal.accent_soft } else { Color::TRANSPARENT })
        .hover_fill(if overview_active { pal.accent.alpha(0.24) } else { pal.row_hover })
        .child(
            text("全部列表")
                .font(f(12.0, if overview_active { 680.0 } else { 560.0 }))
                .color(if overview_active { pal.accent } else { pal.text })
                .grow(1.0),
        )
        .child(
            el()
                .px(6.0)
                .py(1.5)
                .radius(999.0)
                .fill(if overview_active { pal.accent.alpha(0.22) } else { pal.chip })
                .child(
                    text(format!("{enabled_count}/{}", CardKind::ALL.len()))
                        .font(tnum(10.0, 620.0))
                        .color(if overview_active { pal.accent } else { pal.sub }),
                ),
        )
        .on_press(|s: &mut State, _: &mut rune::Tx| s.editor.select_tab(EditorTab::Overview));

    let items: Vec<El> = draft
        .ordered_cards()
        .into_iter()
        .map(|kind| {
            let meta = draft.card(kind);
            let active = s.editor.tab == EditorTab::Card(kind);
            let badge = card_badge(draft, kind);
            let dot = el().size(7.0, 7.0).radius(3.5).fill(if meta.enabled {
                pal.accent
            } else {
                pal.faint.alpha(0.32)
            });
            row()
                .key(format!("config/tab/{}", kind.id()))
                .role("tab")
                .label(meta.title.clone())
                .focusable(true)
                .w_full()
                .px(10.0)
                .py(7.0)
                .radius(9.0)
                .gap(7.0)
                .center_y()
                .fill(if active { pal.accent_soft } else { Color::TRANSPARENT })
                .hover_fill(if active { pal.accent.alpha(0.24) } else { pal.row_hover })
                .child(dot)
                .child(
                    text(meta.title)
                        .font(f(12.0, if active { 660.0 } else { 520.0 }))
                        .color(if active {
                            pal.accent
                        } else if meta.enabled {
                            pal.text
                        } else {
                            pal.faint
                        })
                        .truncate()
                        .grow(1.0)
                        .min_w(0.0),
                )
                .child(
                    text(badge)
                        .font(tnum(10.0, 560.0))
                        .color(if active { pal.accent } else { pal.faint }),
                )
                .on_press(move |s: &mut State, _: &mut rune::Tx| {
                    s.editor.select_tab(EditorTab::Card(kind));
                })
        })
        .collect();

    col()
        .w(172.0)
        .h_full()
        .min_h(0.0)
        .fill(pal.sheet_sidebar)
        .px(8.0)
        .py(10.0)
        .gap(6.0)
        .child(overview_btn)
        .child(el().w_full().h(1.0).fill(pal.sep))
        .child(
            col()
                .key("config/sidebar-list")
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .scroll(ScrollSpec { stick_bottom: false })
                .gap(2.0)
                .children(items),
        )
}

// ───────────────────────────── right detail pane ────────────────────────

fn detail_pane(s: &State, pal: &Pal, _narrow: bool) -> El {
    let mut children: Vec<El> = Vec::new();
    if let Some(err) = s.editor.error.as_deref() {
        children.push(
            el()
                .key("config/error")
                .w_full()
                .px(10.0)
                .py(7.0)
                .radius(9.0)
                .fill(pal.warn.alpha(0.15))
                .border(1.0, pal.warn.alpha(0.35))
                .child(text(format!("⚠ {err}")).font(f(11.0, 560.0)).color(pal.warn).max_lines(3)),
        );
    }

    let (pane_key, pane_children) = match s.editor.tab {
        EditorTab::Overview => ("config/pane/overview".to_owned(), overview_content(s, pal)),
        EditorTab::Card(kind) => (
            format!("config/pane/{}", kind.id()),
            card_detail_content(s, kind, pal),
        ),
    };
    children.push(
        col()
            .key(pane_key)
            .w_full()
            .gap(12.0)
            .children(pane_children),
    );

    col()
        .key("config/detail-scroll")
        .grow(1.0)
        .min_w(0.0)
        .h_full()
        .min_h(0.0)
        .scroll(ScrollSpec { stick_bottom: false })
        .px(14.0)
        .py(12.0)
        .gap(12.0)
        .children(children)
}

// ───────────────────────────── overview tab ─────────────────────────────

fn overview_content(s: &State, pal: &Pal) -> Vec<El> {
    let draft = &s.editor.draft;
    let ordered = draft.ordered_cards();
    let enabled_count = ordered.iter().filter(|k| draft.card(**k).enabled).count();
    let total = ordered.len();

    let presets = row()
        .w_full()
        .gap(6.0)
        .center_y()
        .flex_wrap()
        .child(
            text(format!("已启用 {enabled_count} / {total}"))
                .font(tnum(11.5, 620.0))
                .color(pal.sub),
        )
        .child(el().grow(1.0))
        .child(
            small_btn("config/preset/all", "全部显示", pal, enabled_count == total)
                .on_press(|s: &mut State, _: &mut rune::Tx| s.editor.apply_preset(BoardPreset::All)),
        )
        .child(
            small_btn("config/preset/markets", "仅看金融", pal, false)
                .on_press(|s: &mut State, _: &mut rune::Tx| s.editor.apply_preset(BoardPreset::Markets)),
        )
        .child(
            small_btn("config/preset/tech", "仅看开发资讯", pal, false)
                .on_press(|s: &mut State, _: &mut rune::Tx| s.editor.apply_preset(BoardPreset::Tech)),
        );

    let rows: Vec<El> = ordered
        .iter()
        .enumerate()
        .map(|(idx, &kind)| {
            let meta = draft.card(kind);
            let summary = card_summary(draft, kind);
            let sw = toggle_switch(format!("config/toggle/{}", kind.id()), meta.enabled, pal)
                .label(format!("切换{}", meta.title))
                .on_press(move |s: &mut State, _: &mut rune::Tx| s.editor.toggle_card(kind));

            let info = col()
                .grow(1.0)
                .min_w(0.0)
                .gap(2.0)
                .child(
                    text(meta.title.clone())
                        .font(f(12.5, 640.0))
                        .color(if meta.enabled { pal.text } else { pal.faint })
                        .truncate(),
                )
                .child(
                    text(summary)
                        .font(f(10.5, 470.0))
                        .color(pal.faint)
                        .truncate(),
                );

            let up = mini_icon_btn(
                format!("config/order-up/{}", kind.id()),
                "↑",
                &format!("上移{}", meta.title),
                idx > 0,
                false,
                pal,
            )
            .on_press(move |s: &mut State, _: &mut rune::Tx| s.editor.move_card(kind, -1));

            let down = mini_icon_btn(
                format!("config/order-down/{}", kind.id()),
                "↓",
                &format!("下移{}", meta.title),
                idx + 1 < total,
                false,
                pal,
            )
            .on_press(move |s: &mut State, _: &mut rune::Tx| s.editor.move_card(kind, 1));

            let edit_btn = small_btn(
                format!("config/edit/{}", kind.id()),
                "配置项 ›",
                pal,
                false,
            )
            .on_press(move |s: &mut State, _: &mut rune::Tx| {
                s.editor.select_tab(EditorTab::Card(kind));
            });

            row()
                .key(format!("config/overview-row/{}", kind.id()))
                .w_full()
                .px(10.0)
                .py(8.0)
                .radius(10.0)
                .gap(8.0)
                .center_y()
                .fill(pal.surface)
                .border(1.0, pal.card_border)
                .opacity(if meta.enabled { 1.0 } else { 0.72 })
                .child(sw)
                .child(info)
                .child(up)
                .child(down)
                .child(edit_btn)
        })
        .collect();

    vec![
        presets,
        col().w_full().gap(6.0).children(rows),
    ]
}

// ───────────────────────────── card detail editors ──────────────────────

fn card_detail_content(s: &State, kind: CardKind, pal: &Pal) -> Vec<El> {
    let mut out = Vec::new();
    out.push(common_card_settings(s, kind, pal));
    match kind {
        CardKind::Stocks => out.extend(stocks_editor(s, pal)),
        CardKind::Gold => out.extend(gold_editor(s, pal)),
        CardKind::Funds => out.extend(funds_editor(s, pal)),
        CardKind::Fx => out.extend(fx_editor(s, pal)),
        CardKind::Npm => out.extend(npm_editor(s, pal)),
        CardKind::Hn => out.extend(hn_editor(s, pal)),
        CardKind::It => out.extend(it_editor(s, pal)),
        CardKind::Aa => out.extend(aa_editor(s, pal)),
        CardKind::Quota => out.extend(quota_editor(s, pal)),
    }
    out
}

fn common_card_settings(s: &State, kind: CardKind, pal: &Pal) -> El {
    let meta = s.editor.draft.card(kind);
    let interval_presets: &[(&str, u64)] = match kind {
        CardKind::Stocks => &[("10秒", 10), ("20秒", 20), ("60秒", 60), ("5分", 300)],
        CardKind::Gold => &[("15秒", 15), ("45秒", 45), ("2分", 120), ("5分", 300)],
        CardKind::Funds => &[("1分", 60), ("2分", 120), ("5分", 300), ("15分", 900)],
        CardKind::Fx | CardKind::Npm | CardKind::It => {
            &[("10分", 600), ("30分", 1800), ("1小时", 3600), ("6小时", 21600)]
        }
        CardKind::Hn => &[("5分", 300), ("10分", 600), ("30分", 1800), ("1小时", 3600)],
        CardKind::Aa => &[("1小时", 3600), ("6小时", 21600), ("12小时", 43200), ("24小时", 86400)],
        CardKind::Quota => &[("1分", 60), ("4分", 240), ("10分", 600), ("30分", 1800)],
    };

    let enable_row = row()
        .w_full()
        .center_y()
        .gap(8.0)
        .child(
            col()
                .grow(1.0)
                .gap(1.0)
                .child(text("在看板中显示此卡片").font(f(12.5, 620.0)).color(pal.text))
                .child(
                    text(if meta.enabled { "已启用" } else { "已隐藏（不拉取数据）" })
                        .font(f(10.5, 480.0))
                        .color(pal.faint),
                ),
        )
        .child(
            toggle_switch(format!("config/card-enable/{}", kind.id()), meta.enabled, pal)
                .label("启用此卡片")
                .on_press(move |s: &mut State, _: &mut rune::Tx| s.editor.toggle_card(kind)),
        );

    let title_field = styled_input(
        format!("config/title/{}", kind.id()),
        "卡片标题",
        &s.editor.card_title_input,
        kind.default_title(),
        pal,
    )
    .grow(1.0)
    .min_w(0.0)
    .on_edit(|s: &mut State| &mut s.editor.card_title_input)
    .on_input_change(|s: &mut State, _: &mut rune::Tx| s.editor.sync_active_fields_into_draft());

    let interval_field = styled_input(
        format!("config/interval/{}", kind.id()),
        "刷新周期秒数",
        &s.editor.interval_input,
        "秒",
        pal,
    )
    .w(74.0)
    .on_edit(|s: &mut State| &mut s.editor.interval_input)
    .on_input_change(|s: &mut State, _: &mut rune::Tx| s.editor.sync_active_fields_into_draft());

    let mut preset_pills = row().gap(5.0).flex_wrap().center_y();
    for &(label, secs) in interval_presets {
        let on = meta.interval_secs == secs;
        preset_pills = preset_pills.child(
            small_btn(format!("config/iv/{}/{secs}", kind.id()), label, pal, on)
                .on_press(move |s: &mut State, _: &mut rune::Tx| s.editor.set_interval(kind, secs)),
        );
    }

    let title_and_iv = col()
        .w_full()
        .gap(8.0)
        .child(
            row()
                .w_full()
                .gap(8.0)
                .center_y()
                .child(text("卡片标题").font(f(11.0, 560.0)).color(pal.sub).w(56.0))
                .child(title_field),
        )
        .child(
            row()
                .w_full()
                .gap(8.0)
                .center_y()
                .child(text("刷新周期").font(f(11.0, 560.0)).color(pal.sub).w(56.0))
                .child(interval_field)
                .child(text("秒").font(f(11.0, 500.0)).color(pal.faint))
                .child(el().grow(1.0))
                .child(preset_pills),
        );

    section_box(
        pal,
        vec![enable_row, el().w_full().h(1.0).fill(pal.sep), title_and_iv],
    )
}

// ───────────────────────────── 1. Stocks ────────────────────────────────

fn stocks_editor(s: &State, pal: &Pal) -> Vec<El> {
    let symbols = &s.editor.draft.stocks.symbols;
    let total = symbols.len();

    let add_bar = row()
        .w_full()
        .gap(6.0)
        .center_y()
        .child(
            styled_input(
                "config/stocks/add-input",
                "添加股票代码",
                &s.editor.stock_add_input,
                "输入代码，如 sh600519 / hk00700 / usNVDA（逗号分隔可批量）",
                pal,
            )
            .grow(1.0)
            .min_w(0.0)
            .on_edit(|s: &mut State| &mut s.editor.stock_add_input)
            .on_submit(|s: &mut State, _: &mut rune::Tx| s.editor.add_stocks_from_input()),
        )
        .child(
            small_btn("config/stocks/add-btn", "+ 添加", pal, true)
                .on_press(|s: &mut State, _: &mut rune::Tx| s.editor.add_stocks_from_input()),
        );

    let list_rows: Vec<El> = symbols
        .iter()
        .enumerate()
        .map(|(i, sym)| {
            let tag = stock_market_tag(sym);
            row()
                .key(format!("config/stocks/row/{i}/{sym}"))
                .w_full()
                .px(9.0)
                .py(6.0)
                .radius(8.0)
                .gap(7.0)
                .center_y()
                .fill(pal.surface)
                .child(
                    el()
                        .px(5.0)
                        .py(1.5)
                        .radius(5.0)
                        .fill(pal.accent_soft)
                        .child(text(tag).font(f(9.5, 620.0)).color(pal.accent)),
                )
                .child(
                    text(sym.clone())
                        .font(tnum(12.0, 580.0))
                        .color(pal.text)
                        .grow(1.0)
                        .truncate(),
                )
                .child(
                    mini_icon_btn(format!("config/stocks/up/{i}"), "↑", "上移", i > 0, false, pal)
                        .on_press(move |s: &mut State, _: &mut rune::Tx| s.editor.move_stock(i, -1)),
                )
                .child(
                    mini_icon_btn(
                        format!("config/stocks/down/{i}"),
                        "↓",
                        "下移",
                        i + 1 < total,
                        false,
                        pal,
                    )
                    .on_press(move |s: &mut State, _: &mut rune::Tx| s.editor.move_stock(i, 1)),
                )
                .child(
                    mini_icon_btn(format!("config/stocks/del/{i}"), "×", "移除", total > 1, true, pal)
                        .on_press(move |s: &mut State, _: &mut rune::Tx| s.editor.remove_stock(i)),
                )
        })
        .collect();

    let mut presets = row().w_full().gap(6.0).flex_wrap();
    for &(code, label) in STOCK_PRESETS {
        let on = symbols.iter().any(|x| x.eq_ignore_ascii_case(code));
        presets = presets.child(
            preset_chip(
                format!("config/stocks/preset/{code}"),
                &format!("{label} ({code})"),
                on,
                pal,
            )
            .on_press(move |s: &mut State, _: &mut rune::Tx| s.editor.toggle_stock_preset(code)),
        );
    }

    vec![section_box(
        pal,
        vec![
            section_heading(&format!("展示股票列表（{total} 项）"), "支持腾讯行情前缀：sh / sz / bj / hk / us", pal),
            add_bar,
            col().w_full().gap(5.0).children(list_rows),
            section_label("常用标的快捷勾选", pal),
            presets,
        ],
    )]
}

// ───────────────────────────── 2. Gold ──────────────────────────────────

fn gold_editor(s: &State, pal: &Pal) -> Vec<El> {
    let gold = &s.editor.draft.gold;

    let xau_row = row()
        .w_full()
        .gap(8.0)
        .center_y()
        .child(
            toggle_switch("config/gold/show-xau", gold.show_xau, pal)
                .label("展示伦敦金现货")
                .on_press(|s: &mut State, _: &mut rune::Tx| s.editor.toggle_gold_xau()),
        )
        .child(text("伦敦金 (XAU)").font(f(12.0, 600.0)).color(pal.text).w(88.0))
        .child(
            styled_input(
                "config/gold/xau-name",
                "伦敦金显示名称",
                &s.editor.gold_xau_name_input,
                "显示名称，如 伦敦金现货",
                pal,
            )
            .grow(1.0)
            .min_w(0.0)
            .on_edit(|s: &mut State| &mut s.editor.gold_xau_name_input)
            .on_input_change(|s: &mut State, _: &mut rune::Tx| s.editor.sync_active_fields_into_draft()),
        );

    let sge_row = row()
        .w_full()
        .gap(8.0)
        .center_y()
        .child(
            toggle_switch("config/gold/show-sge", gold.show_sge, pal)
                .label("展示上金所合约")
                .on_press(|s: &mut State, _: &mut rune::Tx| s.editor.toggle_gold_sge()),
        )
        .child(text("上金所合约").font(f(12.0, 600.0)).color(pal.text).w(88.0))
        .child(
            styled_input(
                "config/gold/sge-name",
                "上金所显示名称",
                &s.editor.gold_sge_name_input,
                "显示名称，如 上金所 Au99.99",
                pal,
            )
            .grow(1.0)
            .min_w(0.0)
            .on_edit(|s: &mut State| &mut s.editor.gold_sge_name_input)
            .on_input_change(|s: &mut State, _: &mut rune::Tx| s.editor.sync_active_fields_into_draft()),
        );

    let mut sge_chips = row().w_full().gap(6.0).flex_wrap();
    for &(code, name, short_label) in SGE_PRESETS {
        let active = gold.sge_code.eq_ignore_ascii_case(code);
        sge_chips = sge_chips.child(
            preset_chip(format!("config/gold/sge/{code}"), short_label, active, pal)
                .on_press(move |s: &mut State, _: &mut rune::Tx| s.editor.select_sge_preset(code, name)),
        );
    }

    let sge_code_row = row()
        .w_full()
        .gap(8.0)
        .center_y()
        .child(text("合约代码").font(f(11.0, 560.0)).color(pal.sub).w(56.0))
        .child(
            styled_input(
                "config/gold/sge-code",
                "上金所合约代码",
                &s.editor.gold_sge_code_input,
                "如 gds_AU9999 / gds_AUTD",
                pal,
            )
            .grow(1.0)
            .min_w(0.0)
            .on_edit(|s: &mut State| &mut s.editor.gold_sge_code_input)
            .on_input_change(|s: &mut State, _: &mut rune::Tx| s.editor.sync_active_fields_into_draft()),
        );

    vec![section_box(
        pal,
        vec![
            section_heading("展示行情项", "可单独只看外盘伦敦金或国内上金所，也可同时展示", pal),
            xau_row,
            sge_row,
            section_label("上金所常用合约", pal),
            sge_chips,
            sge_code_row,
        ],
    )]
}

// ───────────────────────────── 3. Funds ─────────────────────────────────

fn funds_editor(s: &State, pal: &Pal) -> Vec<El> {
    let watch = &s.editor.draft.funds.watch;
    let total = watch.len();

    let add_bar = row()
        .w_full()
        .gap(6.0)
        .center_y()
        .child(
            styled_input("config/funds/code-input", "基金代码", &s.editor.fund_code_input, "代码如 161725", pal)
                .w(112.0)
                .on_edit(|s: &mut State| &mut s.editor.fund_code_input)
                .on_submit(|s: &mut State, _: &mut rune::Tx| s.editor.add_fund_from_input()),
        )
        .child(
            styled_input(
                "config/funds/name-input",
                "基金自定义名称",
                &s.editor.fund_name_input,
                "自定义名称（留空自动获取）",
                pal,
            )
            .grow(1.0)
            .min_w(0.0)
            .on_edit(|s: &mut State| &mut s.editor.fund_name_input)
            .on_submit(|s: &mut State, _: &mut rune::Tx| s.editor.add_fund_from_input()),
        )
        .child(
            small_btn("config/funds/add-btn", "+ 添加", pal, true)
                .on_press(|s: &mut State, _: &mut rune::Tx| s.editor.add_fund_from_input()),
        );

    let list_rows: Vec<El> = watch
        .iter()
        .enumerate()
        .map(|(i, item)| {
            let label = if item.name.trim().is_empty() {
                "自动获取官方名称".to_owned()
            } else {
                item.name.clone()
            };
            row()
                .key(format!("config/funds/row/{i}/{}", item.code))
                .w_full()
                .px(9.0)
                .py(6.0)
                .radius(8.0)
                .gap(7.0)
                .center_y()
                .fill(pal.surface)
                .child(
                    el()
                        .px(6.0)
                        .py(1.5)
                        .radius(5.0)
                        .fill(pal.accent_soft)
                        .child(text(item.code.clone()).font(tnum(10.5, 640.0)).color(pal.accent)),
                )
                .child(
                    text(label)
                        .font(f(12.0, 560.0))
                        .color(if item.name.trim().is_empty() { pal.faint } else { pal.text })
                        .grow(1.0)
                        .truncate(),
                )
                .child(
                    mini_icon_btn(format!("config/funds/up/{i}"), "↑", "上移", i > 0, false, pal)
                        .on_press(move |s: &mut State, _: &mut rune::Tx| s.editor.move_fund(i, -1)),
                )
                .child(
                    mini_icon_btn(
                        format!("config/funds/down/{i}"),
                        "↓",
                        "下移",
                        i + 1 < total,
                        false,
                        pal,
                    )
                    .on_press(move |s: &mut State, _: &mut rune::Tx| s.editor.move_fund(i, 1)),
                )
                .child(
                    mini_icon_btn(format!("config/funds/del/{i}"), "×", "移除", total > 1, true, pal)
                        .on_press(move |s: &mut State, _: &mut rune::Tx| s.editor.remove_fund(i)),
                )
        })
        .collect();

    let mut presets = row().w_full().gap(6.0).flex_wrap();
    for &(code, name) in FUND_PRESETS {
        let on = watch.iter().any(|w| w.code == code);
        presets = presets.child(
            preset_chip(
                format!("config/funds/preset/{code}"),
                &format!("{code} {name}"),
                on,
                pal,
            )
            .on_press(move |s: &mut State, _: &mut rune::Tx| s.editor.toggle_fund_preset(code, name)),
        );
    }

    vec![section_box(
        pal,
        vec![
            section_heading(&format!("关注基金列表（{total} 只）"), "输入 6 位天天基金代码；名称可留空", pal),
            add_bar,
            col().w_full().gap(5.0).children(list_rows),
            section_label("常用基金快捷勾选", pal),
            presets,
        ],
    )]
}

// ───────────────────────────── 4. FX ────────────────────────────────────

fn fx_editor(s: &State, pal: &Pal) -> Vec<El> {
    let fx = &s.editor.draft.fx;
    let total = fx.quotes.len();

    let mut base_chips = row().w_full().gap(5.0).flex_wrap().center_y();
    for &code in FX_BASE_PRESETS {
        let active = fx.base.eq_ignore_ascii_case(code);
        base_chips = base_chips.child(
            small_btn(
                format!("config/fx/base/{code}"),
                &format!("{code} {}", currency_name(code)),
                pal,
                active,
            )
            .on_press(move |s: &mut State, _: &mut rune::Tx| s.editor.set_fx_base(code)),
        );
    }

    let base_custom = row()
        .w_full()
        .gap(8.0)
        .center_y()
        .child(text("自定义基准").font(f(11.0, 560.0)).color(pal.sub).w(64.0))
        .child(
            styled_input("config/fx/base-input", "自定义基准货币", &s.editor.fx_base_input, "3位代码如 USD", pal)
                .w(110.0)
                .on_edit(|s: &mut State| &mut s.editor.fx_base_input)
                .on_submit(|s: &mut State, _: &mut rune::Tx| {
                    let v = s.editor.fx_base_input.text.clone();
                    s.editor.set_fx_base(&v);
                }),
        )
        .child(
            small_btn("config/fx/base-apply", "设为基准", pal, false).on_press(
                |s: &mut State, _: &mut rune::Tx| {
                    let v = s.editor.fx_base_input.text.clone();
                    s.editor.set_fx_base(&v);
                },
            ),
        );

    let quote_rows: Vec<El> = fx
        .quotes
        .iter()
        .enumerate()
        .map(|(i, q)| {
            row()
                .key(format!("config/fx/row/{i}/{q}"))
                .w_full()
                .px(9.0)
                .py(5.5)
                .radius(8.0)
                .gap(7.0)
                .center_y()
                .fill(pal.surface)
                .child(
                    el()
                        .px(6.0)
                        .py(1.5)
                        .radius(5.0)
                        .fill(pal.accent_soft)
                        .child(text(format!("{}/{q}", fx.base)).font(tnum(10.0, 640.0)).color(pal.accent)),
                )
                .child(
                    text(format!("{} → {}", currency_name(&fx.base), currency_name(q)))
                        .font(f(12.0, 560.0))
                        .color(pal.text)
                        .grow(1.0)
                        .truncate(),
                )
                .child(
                    mini_icon_btn(format!("config/fx/up/{i}"), "↑", "上移", i > 0, false, pal)
                        .on_press(move |s: &mut State, _: &mut rune::Tx| s.editor.move_fx_quote(i, -1)),
                )
                .child(
                    mini_icon_btn(
                        format!("config/fx/down/{i}"),
                        "↓",
                        "下移",
                        i + 1 < total,
                        false,
                        pal,
                    )
                    .on_press(move |s: &mut State, _: &mut rune::Tx| s.editor.move_fx_quote(i, 1)),
                )
                .child(
                    mini_icon_btn(format!("config/fx/del/{i}"), "×", "移除", total > 1, true, pal)
                        .on_press(move |s: &mut State, _: &mut rune::Tx| s.editor.remove_fx_quote(i)),
                )
        })
        .collect();

    let add_quote = row()
        .w_full()
        .gap(6.0)
        .center_y()
        .child(
            styled_input(
                "config/fx/quote-input",
                "添加目标货币代码",
                &s.editor.fx_quote_add_input,
                "添加 3 位货币代码，如 GBP, KRW, AUD",
                pal,
            )
            .grow(1.0)
            .min_w(0.0)
            .on_edit(|s: &mut State| &mut s.editor.fx_quote_add_input)
            .on_submit(|s: &mut State, _: &mut rune::Tx| s.editor.add_fx_quotes_from_input()),
        )
        .child(
            small_btn("config/fx/quote-add", "+ 添加", pal, true)
                .on_press(|s: &mut State, _: &mut rune::Tx| s.editor.add_fx_quotes_from_input()),
        );

    let mut quick_quotes = row().w_full().gap(6.0).flex_wrap();
    for &code in FX_QUOTE_PRESETS {
        if code.eq_ignore_ascii_case(&fx.base) {
            continue;
        }
        let on = fx.quotes.iter().any(|q| q.eq_ignore_ascii_case(code));
        quick_quotes = quick_quotes.child(
            preset_chip(
                format!("config/fx/preset/{code}"),
                &format!("{code} {}", currency_name(code)),
                on,
                pal,
            )
            .on_press(move |s: &mut State, _: &mut rune::Tx| s.editor.toggle_fx_quote(code)),
        );
    }

    vec![
        section_box(
            pal,
            vec![
                section_heading("基准货币", "所有目标货币将以 1 单位基准货币换算展示", pal),
                base_chips,
                base_custom,
            ],
        ),
        section_box(
            pal,
            vec![
                section_heading(&format!("展示货币对（{total} 项）"), "支持勾选常用货币或输入 ISO 4217 代码", pal),
                add_quote,
                col().w_full().gap(5.0).children(quote_rows),
                section_label("常用货币快捷勾选", pal),
                quick_quotes,
            ],
        ),
    ]
}

// ───────────────────────────── 5. NPM ───────────────────────────────────

fn npm_editor(s: &State, pal: &Pal) -> Vec<El> {
    let pkgs = &s.editor.draft.npm.packages;
    let total = pkgs.len();

    let add_bar = row()
        .w_full()
        .gap(6.0)
        .center_y()
        .child(
            styled_input(
                "config/npm/add-input",
                "添加 NPM 包名",
                &s.editor.npm_add_input,
                "输入包名，如 vue / next / @types/node（逗号分隔可批量）",
                pal,
            )
            .grow(1.0)
            .min_w(0.0)
            .on_edit(|s: &mut State| &mut s.editor.npm_add_input)
            .on_submit(|s: &mut State, _: &mut rune::Tx| s.editor.add_npm_from_input()),
        )
        .child(
            small_btn("config/npm/add-btn", "+ 添加", pal, true)
                .on_press(|s: &mut State, _: &mut rune::Tx| s.editor.add_npm_from_input()),
        );

    let list_rows: Vec<El> = pkgs
        .iter()
        .enumerate()
        .map(|(i, pkg)| {
            row()
                .key(format!("config/npm/row/{i}/{pkg}"))
                .w_full()
                .px(9.0)
                .py(6.0)
                .radius(8.0)
                .gap(7.0)
                .center_y()
                .fill(pal.surface)
                .child(
                    text(pkg.clone())
                        .font(f(12.0, 580.0))
                        .color(pal.text)
                        .grow(1.0)
                        .truncate(),
                )
                .child(
                    mini_icon_btn(format!("config/npm/up/{i}"), "↑", "上移", i > 0, false, pal)
                        .on_press(move |s: &mut State, _: &mut rune::Tx| s.editor.move_npm(i, -1)),
                )
                .child(
                    mini_icon_btn(
                        format!("config/npm/down/{i}"),
                        "↓",
                        "下移",
                        i + 1 < total,
                        false,
                        pal,
                    )
                    .on_press(move |s: &mut State, _: &mut rune::Tx| s.editor.move_npm(i, 1)),
                )
                .child(
                    mini_icon_btn(format!("config/npm/del/{i}"), "×", "移除", total > 1, true, pal)
                        .on_press(move |s: &mut State, _: &mut rune::Tx| s.editor.remove_npm(i)),
                )
        })
        .collect();

    let mut presets = row().w_full().gap(6.0).flex_wrap();
    for &pkg in NPM_PRESETS {
        let on = pkgs.iter().any(|p| p == pkg);
        presets = presets.child(
            preset_chip(format!("config/npm/preset/{pkg}"), pkg, on, pal)
                .on_press(move |s: &mut State, _: &mut rune::Tx| s.editor.toggle_npm_preset(pkg)),
        );
    }

    vec![section_box(
        pal,
        vec![
            section_heading(&format!("监控 NPM 包列表（{total} 个）"), "自动与上次快照对比，新版本高亮 NEW", pal),
            add_bar,
            col().w_full().gap(5.0).children(list_rows),
            section_label("常用前端包快捷勾选", pal),
            presets,
        ],
    )]
}

// ───────────────────────────── 6. Hacker News ───────────────────────────

fn hn_editor(s: &State, pal: &Pal) -> Vec<El> {
    let limit = s.editor.draft.hn.limit;
    let step = stepper(
        "config/hn/limit",
        limit,
        1,
        15,
        "条",
        pal,
        |s: &mut State| {
            let n = s.editor.draft.hn.limit.saturating_sub(1);
            s.editor.set_hn_limit(n);
        },
        |s: &mut State| {
            let n = s.editor.draft.hn.limit + 1;
            s.editor.set_hn_limit(n);
        },
    );

    let mut quick = row().gap(6.0).flex_wrap();
    for n in [3usize, 5, 8, 10, 15] {
        quick = quick.child(
            small_btn(format!("config/hn/quick/{n}"), &format!("{n} 条"), pal, limit == n)
                .on_press(move |s: &mut State, _: &mut rune::Tx| s.editor.set_hn_limit(n)),
        );
    }

    vec![section_box(
        pal,
        vec![
            section_heading("展示条数", "控制 Hacker News 首页热帖展示数量（1–15 条）", pal),
            row()
                .w_full()
                .center_y()
                .gap(10.0)
                .child(text("展示数量").font(f(12.0, 580.0)).color(pal.text))
                .child(el().grow(1.0))
                .child(step),
            quick,
        ],
    )]
}

// ───────────────────────────── 7. IT Frontier ───────────────────────────

fn it_editor(s: &State, pal: &Pal) -> Vec<El> {
    let it = &s.editor.draft.it;

    let hf_row = row()
        .w_full()
        .px(10.0)
        .py(8.0)
        .radius(9.0)
        .gap(8.0)
        .center_y()
        .fill(pal.surface)
        .child(
            toggle_switch("config/it/show-hf", it.show_hf, pal)
                .label("展示 HF Daily Papers")
                .on_press(|s: &mut State, _: &mut rune::Tx| s.editor.toggle_it_hf()),
        )
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(1.0)
                .child(text("Hugging Face 论文").font(f(12.0, 620.0)).color(pal.text))
                .child(text("每日高赞 AI 论文榜").font(f(10.0, 480.0)).color(pal.faint)),
        )
        .child(stepper(
            "config/it/hf-limit",
            it.hf_limit,
            1,
            10,
            "条",
            pal,
            |s: &mut State| {
                let n = s.editor.draft.it.hf_limit.saturating_sub(1);
                s.editor.set_it_hf_limit(n);
            },
            |s: &mut State| {
                let n = s.editor.draft.it.hf_limit + 1;
                s.editor.set_it_hf_limit(n);
            },
        ));

    let lobsters_row = row()
        .w_full()
        .px(10.0)
        .py(8.0)
        .radius(9.0)
        .gap(8.0)
        .center_y()
        .fill(pal.surface)
        .child(
            toggle_switch("config/it/show-lobsters", it.show_lobsters, pal)
                .label("展示 Lobsters")
                .on_press(|s: &mut State, _: &mut rune::Tx| s.editor.toggle_it_lobsters()),
        )
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(1.0)
                .child(text("Lobste.rs 热帖").font(f(12.0, 620.0)).color(pal.text))
                .child(text("硬核工程与系统文章").font(f(10.0, 480.0)).color(pal.faint)),
        )
        .child(stepper(
            "config/it/lobsters-limit",
            it.lobsters_limit,
            1,
            10,
            "条",
            pal,
            |s: &mut State| {
                let n = s.editor.draft.it.lobsters_limit.saturating_sub(1);
                s.editor.set_it_lobsters_limit(n);
            },
            |s: &mut State| {
                let n = s.editor.draft.it.lobsters_limit + 1;
                s.editor.set_it_lobsters_limit(n);
            },
        ));

    vec![section_box(
        pal,
        vec![
            section_heading("资讯来源与条数", "可自由开启/关闭单个 Tab 来源，并分别设置展示条数（1–10）", pal),
            hf_row,
            lobsters_row,
        ],
    )]
}

// ───────────────────────────── 8. Artificial Analysis ───────────────────

fn aa_editor(s: &State, pal: &Pal) -> Vec<El> {
    let aa = &s.editor.draft.aa;

    let count_row = row()
        .w_full()
        .center_y()
        .gap(8.0)
        .child(text("展示模型数").font(f(12.0, 580.0)).color(pal.text))
        .child(el().grow(1.0))
        .child(stepper(
            "config/aa/limit",
            aa.limit,
            1,
            20,
            "个",
            pal,
            |s: &mut State| {
                let n = s.editor.draft.aa.limit.saturating_sub(1);
                s.editor.set_aa_limit(n);
            },
            |s: &mut State| {
                let n = s.editor.draft.aa.limit + 1;
                s.editor.set_aa_limit(n);
            },
        ));

    let mut sort_row = row().w_full().gap(6.0).center_y();
    sort_row = sort_row.child(text("默认排序").font(f(12.0, 580.0)).color(pal.text)).child(el().grow(1.0));
    for sort in ModelSort::ALL {
        let active = aa.default_sort == sort;
        sort_row = sort_row.child(
            small_btn(format!("config/aa/sort/{}", sort.label()), sort.label(), pal, active)
                .on_press(move |s: &mut State, _: &mut rune::Tx| s.editor.set_aa_default_sort(sort)),
        );
    }

    let metrics_row = row()
        .w_full()
        .gap(6.0)
        .flex_wrap()
        .child(
            preset_chip("config/aa/col/intel", "智能分", aa.show_intelligence, pal)
                .on_press(|s: &mut State, _: &mut rune::Tx| s.editor.toggle_aa_metric(ModelSort::Intelligence)),
        )
        .child(
            preset_chip("config/aa/col/speed", "输出速度 (tok/s)", aa.show_speed, pal)
                .on_press(|s: &mut State, _: &mut rune::Tx| s.editor.toggle_aa_metric(ModelSort::Speed)),
        )
        .child(
            preset_chip("config/aa/col/price", "综合价格 ($/M)", aa.show_price, pal)
                .on_press(|s: &mut State, _: &mut rune::Tx| s.editor.toggle_aa_metric(ModelSort::Price)),
        );

    let key_input = styled_input(
        "config/aa/api-key",
        "Artificial Analysis API Key",
        &s.editor.aa_key_input,
        &format!("留空则读取环境变量 {}", aa.api_key_env),
        pal,
    )
    .grow(1.0)
    .min_w(0.0)
    .secure()
    .revealed(s.editor.aa_key_revealed)
    .on_edit(|s: &mut State| &mut s.editor.aa_key_input)
    .on_input_change(|s: &mut State, _: &mut rune::Tx| s.editor.sync_active_fields_into_draft());

    let reveal_btn = small_btn(
        "config/aa/reveal",
        if s.editor.aa_key_revealed { "隐藏" } else { "显示" },
        pal,
        false,
    )
    .on_press(|s: &mut State, _: &mut rune::Tx| s.editor.aa_key_revealed = !s.editor.aa_key_revealed);

    vec![
        section_box(
            pal,
            vec![
                section_heading("排行榜展示项", "自定义显示行数、默认排序和右侧展示的指标列（实时生效，不消耗配额）", pal),
                count_row,
                sort_row,
                section_label("展示指标列", pal),
                metrics_row,
            ],
        ),
        section_box(
            pal,
            vec![
                section_heading("API Key（可选）", "在 artificialanalysis.ai 申请免费 Key；留空自动读取环境变量", pal),
                row().w_full().gap(6.0).center_y().child(key_input).child(reveal_btn),
            ],
        ),
    ]
}

// ───────────────────────────── 9. Quotas ────────────────────────────────

fn quota_editor(s: &State, pal: &Pal) -> Vec<El> {
    let q = &s.editor.draft.quota;
    let has_agy = q.providers.iter().any(|p| p.eq_ignore_ascii_case("agy"));
    let has_codex = q.providers.iter().any(|p| p.eq_ignore_ascii_case("codex"));

    let provider_toggles = row()
        .w_full()
        .gap(8.0)
        .child(
            preset_chip("config/quota/toggle/agy", "AGY 配额", has_agy, pal)
                .on_press(|s: &mut State, _: &mut rune::Tx| s.editor.toggle_quota_provider("agy")),
        )
        .child(
            preset_chip("config/quota/toggle/codex", "Codex 配额", has_codex, pal)
                .on_press(|s: &mut State, _: &mut rune::Tx| s.editor.toggle_quota_provider("codex")),
        );

    let total = q.providers.len();
    let order_rows: Vec<El> = q
        .providers
        .iter()
        .enumerate()
        .map(|(i, p)| {
            let lower = p.to_ascii_lowercase();
            let label = match lower.as_str() {
                "agy" => "AGY".to_owned(),
                "codex" => "Codex".to_owned(),
                _ => p.clone(),
            };
            row()
                .key(format!("config/quota/order/{i}/{p}"))
                .w_full()
                .px(9.0)
                .py(5.5)
                .radius(8.0)
                .gap(7.0)
                .center_y()
                .fill(pal.surface)
                .child(text(label).font(f(12.0, 620.0)).color(pal.text).grow(1.0))
                .child(
                    mini_icon_btn(format!("config/quota/up/{i}"), "↑", "上移", i > 0, false, pal)
                        .on_press(move |s: &mut State, _: &mut rune::Tx| s.editor.move_quota_provider(i, -1)),
                )
                .child(
                    mini_icon_btn(
                        format!("config/quota/down/{i}"),
                        "↓",
                        "下移",
                        i + 1 < total,
                        false,
                        pal,
                    )
                    .on_press(move |s: &mut State, _: &mut rune::Tx| s.editor.move_quota_provider(i, 1)),
                )
        })
        .collect();

    let cmds = col()
        .w_full()
        .gap(7.0)
        .child(
            row()
                .w_full()
                .gap(8.0)
                .center_y()
                .child(text("AGY 命令").font(f(11.0, 560.0)).color(pal.sub).w(68.0))
                .child(
                    styled_input(
                        "config/quota/agy-cmd",
                        "AGY 查询命令",
                        &s.editor.quota_agy_cmd_input,
                        "agy usage --json",
                        pal,
                    )
                    .grow(1.0)
                    .min_w(0.0)
                    .on_edit(|s: &mut State| &mut s.editor.quota_agy_cmd_input)
                    .on_input_change(|s: &mut State, _: &mut rune::Tx| s.editor.sync_active_fields_into_draft()),
                ),
        )
        .child(
            row()
                .w_full()
                .gap(8.0)
                .center_y()
                .child(text("Codex 命令").font(f(11.0, 560.0)).color(pal.sub).w(68.0))
                .child(
                    styled_input(
                        "config/quota/codex-cmd",
                        "Codex 查询命令",
                        &s.editor.quota_codex_cmd_input,
                        "codex app-server",
                        pal,
                    )
                    .grow(1.0)
                    .min_w(0.0)
                    .on_edit(|s: &mut State| &mut s.editor.quota_codex_cmd_input)
                    .on_input_change(|s: &mut State, _: &mut rune::Tx| s.editor.sync_active_fields_into_draft()),
                ),
        )
        .child(
            row()
                .w_full()
                .gap(8.0)
                .center_y()
                .child(text("缓存目录").font(f(11.0, 560.0)).color(pal.sub).w(68.0))
                .child(
                    styled_input(
                        "config/quota/codex-dir",
                        "Codex 会话缓存目录",
                        &s.editor.quota_codex_dir_input,
                        "留空默认 ~/.codex/sessions",
                        pal,
                    )
                    .grow(1.0)
                    .min_w(0.0)
                    .on_edit(|s: &mut State| &mut s.editor.quota_codex_dir_input)
                    .on_input_change(|s: &mut State, _: &mut rune::Tx| s.editor.sync_active_fields_into_draft()),
                ),
        );

    vec![
        section_box(
            pal,
            vec![
                section_heading("展示配额提供方", "选择需要展示的本机 CLI 配额并调整先后顺序", pal),
                provider_toggles,
                col().w_full().gap(5.0).children(order_rows),
            ],
        ),
        section_box(
            pal,
            vec![section_heading("本地 CLI 命令路径", "如命令不在 PATH 中可填写完整可执行路径", pal), cmds],
        ),
    ]
}

// ───────────────────────────── reusable controls ────────────────────────

fn section_box(pal: &Pal, children: Vec<El>) -> El {
    col()
        .w_full()
        .min_w(0.0)
        .p_box()
        .radius(12.0)
        .fill(pal.card)
        .border(1.0, pal.card_border)
        .gap(9.0)
        .children(children)
}

trait BoxPad {
    fn p_box(self) -> Self;
}

impl BoxPad for El {
    fn p_box(self) -> Self {
        self.px(12.0).py(10.0)
    }
}

fn section_heading(title: &str, hint: &str, pal: &Pal) -> El {
    col()
        .w_full()
        .gap(2.0)
        .child(text(title.to_owned()).font(f(12.5, 660.0)).color(pal.text))
        .child(text(hint.to_owned()).font(f(10.5, 470.0)).color(pal.faint).max_lines(2))
}

fn section_label(label: &str, pal: &Pal) -> El {
    text(label.to_owned()).font(f(10.5, 620.0)).color(pal.sub)
}

fn styled_input(
    key: impl Into<String>,
    a11y_label: &str,
    edit: &TextEdit,
    placeholder: &str,
    pal: &Pal,
) -> El {
    text_input(edit, f(12.0, 500.0))
        .key(key.into())
        .label(a11y_label.to_owned())
        .single_line()
        .px(9.0)
        .py(5.5)
        .radius(8.0)
        .fill(pal.surface)
        .border(1.0, pal.card_border)
        .focus_border(pal.accent)
        .color(pal.text)
        .placeholder(placeholder.to_owned(), pal.faint)
}

fn toggle_switch(key: impl Into<String>, on: bool, pal: &Pal) -> El {
    let thumb = el()
        .size(13.0, 13.0)
        .radius(6.5)
        .fill(Color::WHITE);
    let track = row()
        .key(key.into())
        .role("switch")
        .focusable(true)
        .size(34.0, 19.0)
        .px(3.0)
        .radius(999.0)
        .center_y()
        .fill(if on { pal.accent } else { pal.track })
        .hover_fill(if on { pal.accent.alpha(0.88) } else { pal.btn_hover });
    if on {
        track.justify_end().child(thumb)
    } else {
        track.justify_start().child(thumb)
    }
}

fn small_btn(key: impl Into<String>, label: &str, pal: &Pal, active: bool) -> El {
    el()
        .key(key.into())
        .role("button")
        .label(label.to_owned())
        .focusable(true)
        .px(9.0)
        .py(4.5)
        .radius(8.0)
        .fill(if active { pal.accent_soft } else { pal.surface })
        .hover_fill(if active { pal.accent.alpha(0.28) } else { pal.btn_hover })
        .border(1.0, if active { pal.accent.alpha(0.45) } else { pal.card_border })
        .child(
            text(label.to_owned())
                .font(f(11.0, if active { 640.0 } else { 540.0 }))
                .color(if active { pal.accent } else { pal.text }),
        )
}

fn action_btn(key: impl Into<String>, label: &str, pal: &Pal, primary: bool) -> El {
    let (fill, hover, fg, border) = if primary {
        (
            pal.primary_fill,
            pal.primary_fill.alpha(0.86),
            Color::WHITE,
            pal.primary_fill,
        )
    } else {
        (pal.surface, pal.btn_hover, pal.text, pal.card_border)
    };
    el()
        .key(key.into())
        .role("button")
        .label(label.to_owned())
        .focusable(true)
        .px(14.0)
        .py(6.5)
        .radius(9.0)
        .fill(fill)
        .hover_fill(hover)
        .border(1.0, border)
        .child(text(label.to_owned()).font(f(12.0, 640.0)).color(fg))
}

fn preset_chip(key: impl Into<String>, label: &str, active: bool, pal: &Pal) -> El {
    let display = if active {
        format!("✓ {label}")
    } else {
        format!("+ {label}")
    };
    el()
        .key(key.into())
        .role("button")
        .label(label.to_owned())
        .focusable(true)
        .px(8.5)
        .py(4.0)
        .radius(999.0)
        .fill(if active { pal.accent_soft } else { pal.surface })
        .hover_fill(if active { pal.accent.alpha(0.28) } else { pal.btn_hover })
        .border(1.0, if active { pal.accent.alpha(0.45) } else { pal.card_border })
        .child(
            text(display)
                .font(f(11.0, if active { 620.0 } else { 510.0 }))
                .color(if active { pal.accent } else { pal.sub }),
        )
}

fn mini_icon_btn(
    key: impl Into<String>,
    glyph: &str,
    a11y_label: &str,
    enabled: bool,
    danger: bool,
    pal: &Pal,
) -> El {
    let fg = if !enabled {
        pal.faint.alpha(0.35)
    } else if danger {
        pal.danger
    } else {
        pal.sub
    };
    let hover = if !enabled {
        pal.surface
    } else if danger {
        pal.danger.alpha(0.16)
    } else {
        pal.btn_hover
    };
    el()
        .key(key.into())
        .role("button")
        .label(a11y_label.to_owned())
        .focusable(enabled)
        .disabled(!enabled)
        .size(24.0, 22.0)
        .radius(6.0)
        .center()
        .fill(pal.chip)
        .hover_fill(hover)
        .child(text(glyph.to_owned()).font(f(11.5, 650.0)).color(fg))
}

fn stepper(
    key_prefix: &str,
    value: usize,
    min: usize,
    max: usize,
    unit: &str,
    pal: &Pal,
    on_dec: impl Fn(&mut State) + 'static,
    on_inc: impl Fn(&mut State) + 'static,
) -> El {
    let dec = mini_icon_btn(
        format!("{key_prefix}/dec"),
        "−",
        "减少",
        value > min,
        false,
        pal,
    )
    .on_press(move |s: &mut State, _: &mut rune::Tx| on_dec(s));
    let inc = mini_icon_btn(
        format!("{key_prefix}/inc"),
        "+",
        "增加",
        value < max,
        false,
        pal,
    )
    .on_press(move |s: &mut State, _: &mut rune::Tx| on_inc(s));
    row()
        .gap(6.0)
        .center_y()
        .child(dec)
        .child(
            el()
                .min_w(44.0)
                .center()
                .child(text(format!("{value} {unit}")).font(tnum(12.0, 640.0)).color(pal.text)),
        )
        .child(inc)
}
