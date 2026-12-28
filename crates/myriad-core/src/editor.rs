//! In-app configuration editor state, draft mutations, presets and validation.

use rune::TextEdit;

use crate::config::{AppConfig, CardKind, FundWatch, GoldConfig};
use crate::model::ModelSort;

/// Which view is currently active inside the configuration modal.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum EditorTab {
    #[default]
    Overview,
    Card(CardKind),
}

/// Quick board-level visibility presets.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BoardPreset {
    All,
    Markets,
    Tech,
}

/// Common stock quick-add presets: `(tencent_code, label)`.
pub const STOCK_PRESETS: &[(&str, &str)] = &[
    ("sh600519", "茅台"),
    ("hk00700", "腾讯"),
    ("usAAPL", "苹果"),
    ("usNVDA", "英伟达"),
    ("usTSLA", "特斯拉"),
    ("usMSFT", "微软"),
    ("sh000001", "上证"),
    ("sz399001", "深成指"),
    ("sz300750", "宁德"),
    ("hk09988", "阿里"),
];

/// Common SGE gold/silver contract presets: `(code, name, short_label)`.
pub const SGE_PRESETS: &[(&str, &str, &str)] = &[
    ("gds_AU9999", "上金所 Au99.99", "Au99.99"),
    ("gds_AUTD", "上金所 黄金延期", "Au(T+D)"),
    ("gds_AGTD", "上金所 白银延期", "Ag(T+D)"),
    ("gds_AU100G", "上金所 Au100g", "Au100g"),
];

/// Common mutual fund quick-add presets: `(code, name)`.
pub const FUND_PRESETS: &[(&str, &str)] = &[
    ("161725", "招商中证白酒"),
    ("110022", "易方达消费行业"),
    ("005827", "易方达蓝筹精选"),
    ("003096", "中欧医疗健康"),
    ("519736", "交银新成长"),
    ("161039", "富国中证新能源汽车"),
];

/// Common FX base currencies.
pub const FX_BASE_PRESETS: &[&str] = &["USD", "CNY", "EUR", "HKD", "JPY", "GBP", "SGD"];

/// Common FX quote currencies.
pub const FX_QUOTE_PRESETS: &[&str] = &[
    "CNY", "USD", "JPY", "HKD", "EUR", "GBP", "KRW", "AUD", "CAD", "CHF", "SGD", "TWD",
];

/// Common NPM packages quick-toggle presets.
pub const NPM_PRESETS: &[&str] = &[
    "typescript",
    "vite",
    "react",
    "pnpm",
    "vue",
    "next",
    "tailwindcss",
    "eslint",
    "zod",
    "astro",
];

/// Draft state for the in-app customization modal.
pub struct ConfigEditor {
    pub open: bool,
    pub tab: EditorTab,
    pub draft: AppConfig,
    pub error: Option<String>,

    // Shared per-card inputs
    pub card_title_input: TextEdit,
    pub interval_input: TextEdit,

    // Card-specific inputs
    pub stock_add_input: TextEdit,
    pub gold_xau_name_input: TextEdit,
    pub gold_sge_name_input: TextEdit,
    pub gold_sge_code_input: TextEdit,
    pub fund_code_input: TextEdit,
    pub fund_name_input: TextEdit,
    pub fx_base_input: TextEdit,
    pub fx_quote_add_input: TextEdit,
    pub npm_add_input: TextEdit,
    pub aa_key_input: TextEdit,
    pub aa_key_revealed: bool,
    pub quota_agy_cmd_input: TextEdit,
    pub quota_codex_cmd_input: TextEdit,
    pub quota_codex_dir_input: TextEdit,
}

impl Default for ConfigEditor {
    fn default() -> Self {
        Self::new(&AppConfig::builtin())
    }
}

impl ConfigEditor {
    pub fn new(cfg: &AppConfig) -> Self {
        let mut draft = cfg.clone();
        draft.ui.card_order = draft.ordered_cards();
        Self {
            open: false,
            tab: EditorTab::Overview,
            draft,
            error: None,
            card_title_input: TextEdit::default(),
            interval_input: TextEdit::default(),
            stock_add_input: TextEdit::default(),
            gold_xau_name_input: TextEdit::default(),
            gold_sge_name_input: TextEdit::default(),
            gold_sge_code_input: TextEdit::default(),
            fund_code_input: TextEdit::default(),
            fund_name_input: TextEdit::default(),
            fx_base_input: TextEdit::default(),
            fx_quote_add_input: TextEdit::default(),
            npm_add_input: TextEdit::default(),
            aa_key_input: TextEdit::default(),
            aa_key_revealed: false,
            quota_agy_cmd_input: TextEdit::default(),
            quota_codex_cmd_input: TextEdit::default(),
            quota_codex_dir_input: TextEdit::default(),
        }
    }

    pub fn open_with(&mut self, current: &AppConfig, tab: EditorTab) {
        self.draft = current.clone();
        self.draft.ui.card_order = self.draft.ordered_cards();
        self.error = None;
        self.aa_key_revealed = false;
        self.tab = tab;
        self.open = true;
        if let EditorTab::Card(kind) = tab {
            self.load_card_fields(kind);
        }
    }

    pub fn close(&mut self) {
        self.open = false;
        self.error = None;
    }

    pub fn select_tab(&mut self, next: EditorTab) {
        if self.tab == next {
            return;
        }
        self.sync_active_fields_into_draft();
        self.error = None;
        self.tab = next;
        if let EditorTab::Card(kind) = next {
            self.load_card_fields(kind);
        }
    }

    pub fn reset_to_defaults(&mut self) {
        let mut defaults = AppConfig::builtin();
        // Preserve shell/window preferences so resetting card lists doesn't surprise window config.
        defaults.ui.mode = self.draft.ui.mode;
        defaults.ui.backdrop = self.draft.ui.backdrop;
        defaults.ui.anchor = self.draft.ui.anchor;
        defaults.ui.always_on_top = self.draft.ui.always_on_top;
        defaults.ui.width = self.draft.ui.width;
        defaults.ui.height = self.draft.ui.height;
        defaults.ui.hotkey = self.draft.ui.hotkey.clone();
        defaults.ui.start_hidden = self.draft.ui.start_hidden;
        defaults.ui.skip_taskbar = self.draft.ui.skip_taskbar;
        defaults.ui.click_through = self.draft.ui.click_through;
        defaults.ui.remember_position = self.draft.ui.remember_position;
        self.draft = defaults;
        self.error = None;
        if let EditorTab::Card(kind) = self.tab {
            self.load_card_fields(kind);
        }
    }

    pub fn load_card_fields(&mut self, kind: CardKind) {
        let meta = self.draft.card(kind);
        self.card_title_input.replace_text(meta.title);
        self.interval_input.replace_text(meta.interval_secs.to_string());
        self.stock_add_input.clear();
        self.fund_code_input.clear();
        self.fund_name_input.clear();
        self.fx_quote_add_input.clear();
        self.npm_add_input.clear();

        match kind {
            CardKind::Gold => {
                self.gold_xau_name_input.replace_text(self.draft.gold.xau_name.clone());
                self.gold_sge_name_input.replace_text(self.draft.gold.sge_name.clone());
                self.gold_sge_code_input.replace_text(self.draft.gold.sge_code.clone());
            }
            CardKind::Fx => {
                self.fx_base_input.replace_text(self.draft.fx.base.clone());
            }
            CardKind::Aa => {
                self.aa_key_input.replace_text(self.draft.aa.api_key.clone());
            }
            CardKind::Quota => {
                self.quota_agy_cmd_input.replace_text(self.draft.quota.agy_cmd.clone());
                self.quota_codex_cmd_input.replace_text(self.draft.quota.codex_cmd.clone());
                self.quota_codex_dir_input
                    .replace_text(self.draft.quota.codex_cache_dir.clone().unwrap_or_default());
            }
            _ => {}
        }
    }

    /// Push live text-input values of the active card tab into `self.draft`.
    pub fn sync_active_fields_into_draft(&mut self) {
        let EditorTab::Card(kind) = self.tab else {
            return;
        };
        let title = self.card_title_input.text.trim().to_owned();
        let effective_title = if title.is_empty() {
            kind.default_title().to_owned()
        } else {
            title
        };
        let parsed_interval = self
            .interval_input
            .text
            .trim()
            .parse::<u64>()
            .ok()
            .filter(|v| *v >= 5);

        match kind {
            CardKind::Stocks => {
                self.draft.stocks.title = effective_title;
                if let Some(iv) = parsed_interval {
                    self.draft.stocks.interval_secs = iv;
                }
            }
            CardKind::Gold => {
                self.draft.gold.title = effective_title;
                if let Some(iv) = parsed_interval {
                    self.draft.gold.interval_secs = iv;
                }
                let xau = self.gold_xau_name_input.text.trim();
                self.draft.gold.xau_name = if xau.is_empty() {
                    GoldConfig::default().xau_name
                } else {
                    xau.to_owned()
                };
                let sge = self.gold_sge_name_input.text.trim();
                self.draft.gold.sge_name = if sge.is_empty() {
                    GoldConfig::default().sge_name
                } else {
                    sge.to_owned()
                };
                let code = self.gold_sge_code_input.text.trim();
                if !code.is_empty() {
                    self.draft.gold.sge_code = code.to_owned();
                }
            }
            CardKind::Funds => {
                self.draft.funds.title = effective_title;
                if let Some(iv) = parsed_interval {
                    self.draft.funds.interval_secs = iv;
                }
            }
            CardKind::Fx => {
                self.draft.fx.title = effective_title;
                if let Some(iv) = parsed_interval {
                    self.draft.fx.interval_secs = iv;
                }
                let base = self.fx_base_input.text.trim().to_uppercase();
                if base.len() == 3 && base.chars().all(|c| c.is_ascii_alphabetic()) {
                    self.draft.fx.base = base;
                }
            }
            CardKind::Npm => {
                self.draft.npm.title = effective_title;
                if let Some(iv) = parsed_interval {
                    self.draft.npm.interval_secs = iv;
                }
            }
            CardKind::Hn => {
                self.draft.hn.title = effective_title;
                if let Some(iv) = parsed_interval {
                    self.draft.hn.interval_secs = iv;
                }
            }
            CardKind::It => {
                self.draft.it.title = effective_title;
                if let Some(iv) = parsed_interval {
                    self.draft.it.interval_secs = iv;
                }
            }
            CardKind::Aa => {
                self.draft.aa.title = effective_title;
                if let Some(iv) = parsed_interval {
                    self.draft.aa.interval_secs = iv;
                }
                self.draft.aa.api_key = self.aa_key_input.text.trim().to_owned();
            }
            CardKind::Quota => {
                self.draft.quota.title = effective_title;
                if let Some(iv) = parsed_interval {
                    self.draft.quota.interval_secs = iv;
                }
                let agy = self.quota_agy_cmd_input.text.trim();
                if !agy.is_empty() {
                    self.draft.quota.agy_cmd = agy.to_owned();
                }
                let codex = self.quota_codex_cmd_input.text.trim();
                if !codex.is_empty() {
                    self.draft.quota.codex_cmd = codex.to_owned();
                }
                let dir = self.quota_codex_dir_input.text.trim();
                self.draft.quota.codex_cache_dir = (!dir.is_empty()).then(|| dir.to_owned());
            }
        }
    }

    pub fn is_dirty(&self, live: &AppConfig) -> bool {
        self.draft != *live
    }

    // ───────────────────── board-level card visibility & order ─────────────────────

    pub fn set_card_enabled(&mut self, kind: CardKind, enabled: bool) {
        self.error = None;
        match kind {
            CardKind::Stocks => self.draft.stocks.enabled = enabled,
            CardKind::Gold => self.draft.gold.enabled = enabled,
            CardKind::Funds => self.draft.funds.enabled = enabled,
            CardKind::Fx => self.draft.fx.enabled = enabled,
            CardKind::Npm => self.draft.npm.enabled = enabled,
            CardKind::Hn => self.draft.hn.enabled = enabled,
            CardKind::It => self.draft.it.enabled = enabled,
            CardKind::Aa => self.draft.aa.enabled = enabled,
            CardKind::Quota => self.draft.quota.enabled = enabled,
        }
    }

    pub fn toggle_card(&mut self, kind: CardKind) {
        let current = self.draft.card(kind).enabled;
        self.set_card_enabled(kind, !current);
    }

    pub fn move_card(&mut self, kind: CardKind, delta: isize) {
        self.draft.ui.card_order = self.draft.ordered_cards();
        let Some(idx) = self.draft.ui.card_order.iter().position(|k| *k == kind) else {
            return;
        };
        let target = idx as isize + delta;
        if target < 0 || target >= self.draft.ui.card_order.len() as isize {
            return;
        }
        self.draft.ui.card_order.swap(idx, target as usize);
    }

    pub fn apply_preset(&mut self, preset: BoardPreset) {
        self.error = None;
        for kind in CardKind::ALL {
            let on = match preset {
                BoardPreset::All => true,
                BoardPreset::Markets => matches!(
                    kind,
                    CardKind::Stocks | CardKind::Gold | CardKind::Funds | CardKind::Fx
                ),
                BoardPreset::Tech => matches!(
                    kind,
                    CardKind::Npm | CardKind::Hn | CardKind::It | CardKind::Aa | CardKind::Quota
                ),
            };
            self.set_card_enabled(kind, on);
        }
    }

    pub fn set_interval(&mut self, kind: CardKind, secs: u64) {
        let secs = secs.max(5);
        match kind {
            CardKind::Stocks => self.draft.stocks.interval_secs = secs,
            CardKind::Gold => self.draft.gold.interval_secs = secs,
            CardKind::Funds => self.draft.funds.interval_secs = secs,
            CardKind::Fx => self.draft.fx.interval_secs = secs,
            CardKind::Npm => self.draft.npm.interval_secs = secs,
            CardKind::Hn => self.draft.hn.interval_secs = secs,
            CardKind::It => self.draft.it.interval_secs = secs,
            CardKind::Aa => self.draft.aa.interval_secs = secs,
            CardKind::Quota => self.draft.quota.interval_secs = secs,
        }
        if self.tab == EditorTab::Card(kind) {
            self.interval_input.replace_text(secs.to_string());
        }
    }

    // ───────────────────────────── Stocks ─────────────────────────────

    pub fn add_stocks_from_input(&mut self) {
        let raw = self.stock_add_input.text.clone();
        let tokens: Vec<String> = raw
            .split(|c: char| c == ',' || c == '，' || c == ';' || c.is_whitespace())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .collect();
        if tokens.is_empty() {
            self.error = Some("请输入股票代码，如 sh600519、hk00700、usNVDA".into());
            return;
        }
        let mut added = 0usize;
        for sym in tokens {
            if !self
                .draft
                .stocks
                .symbols
                .iter()
                .any(|existing| existing.eq_ignore_ascii_case(&sym))
            {
                self.draft.stocks.symbols.push(sym);
                added += 1;
            }
        }
        self.stock_add_input.clear();
        if added == 0 {
            self.error = Some("该股票代码已在列表中".into());
        } else {
            self.error = None;
        }
    }

    pub fn toggle_stock_preset(&mut self, code: &str) {
        self.error = None;
        if let Some(pos) = self
            .draft
            .stocks
            .symbols
            .iter()
            .position(|s| s.eq_ignore_ascii_case(code))
        {
            if self.draft.stocks.symbols.len() <= 1 {
                self.error = Some("至少保留 1 只股票，若不展示请关闭卡片开关".into());
                return;
            }
            self.draft.stocks.symbols.remove(pos);
        } else {
            self.draft.stocks.symbols.push(code.to_owned());
        }
    }

    pub fn remove_stock(&mut self, idx: usize) {
        if idx >= self.draft.stocks.symbols.len() {
            return;
        }
        if self.draft.stocks.symbols.len() <= 1 {
            self.error = Some("至少保留 1 只股票，若不展示请关闭卡片开关".into());
            return;
        }
        self.error = None;
        self.draft.stocks.symbols.remove(idx);
    }

    pub fn move_stock(&mut self, idx: usize, delta: isize) {
        swap_item(&mut self.draft.stocks.symbols, idx, delta);
    }

    // ───────────────────────────── Gold ─────────────────────────────

    pub fn toggle_gold_xau(&mut self) {
        if self.draft.gold.show_xau && !self.draft.gold.show_sge {
            self.error = Some("至少保留 1 个黄金行情项，若不展示请关闭卡片开关".into());
            return;
        }
        self.error = None;
        self.draft.gold.show_xau = !self.draft.gold.show_xau;
    }

    pub fn toggle_gold_sge(&mut self) {
        if self.draft.gold.show_sge && !self.draft.gold.show_xau {
            self.error = Some("至少保留 1 个黄金行情项，若不展示请关闭卡片开关".into());
            return;
        }
        self.error = None;
        self.draft.gold.show_sge = !self.draft.gold.show_sge;
    }

    pub fn select_sge_preset(&mut self, code: &str, name: &str) {
        self.error = None;
        self.draft.gold.sge_code = code.to_owned();
        self.draft.gold.sge_name = name.to_owned();
        self.draft.gold.show_sge = true;
        self.gold_sge_code_input.replace_text(code);
        self.gold_sge_name_input.replace_text(name);
    }

    // ───────────────────────────── Funds ─────────────────────────────

    pub fn add_fund_from_input(&mut self) {
        let code = self.fund_code_input.text.trim().to_owned();
        let name = self.fund_name_input.text.trim().to_owned();
        if code.is_empty() {
            self.error = Some("请输入 6 位基金代码，如 161725".into());
            return;
        }
        if !code.chars().all(|c| c.is_ascii_digit()) {
            self.error = Some("基金代码应为数字（通常为 6 位）".into());
            return;
        }
        if self.draft.funds.watch.iter().any(|w| w.code == code) {
            self.error = Some(format!("基金 {code} 已在列表中"));
            return;
        }
        self.draft.funds.watch.push(FundWatch { code, name });
        self.fund_code_input.clear();
        self.fund_name_input.clear();
        self.error = None;
    }

    pub fn toggle_fund_preset(&mut self, code: &str, name: &str) {
        self.error = None;
        if let Some(pos) = self.draft.funds.watch.iter().position(|w| w.code == code) {
            if self.draft.funds.watch.len() <= 1 {
                self.error = Some("至少保留 1 只基金，若不展示请关闭卡片开关".into());
                return;
            }
            self.draft.funds.watch.remove(pos);
        } else {
            self.draft.funds.watch.push(FundWatch {
                code: code.to_owned(),
                name: name.to_owned(),
            });
        }
    }

    pub fn remove_fund(&mut self, idx: usize) {
        if idx >= self.draft.funds.watch.len() {
            return;
        }
        if self.draft.funds.watch.len() <= 1 {
            self.error = Some("至少保留 1 只基金，若不展示请关闭卡片开关".into());
            return;
        }
        self.error = None;
        self.draft.funds.watch.remove(idx);
    }

    pub fn move_fund(&mut self, idx: usize, delta: isize) {
        swap_item(&mut self.draft.funds.watch, idx, delta);
    }

    // ───────────────────────────── FX ─────────────────────────────

    pub fn set_fx_base(&mut self, base: &str) {
        let code = base.trim().to_uppercase();
        if code.len() != 3 || !code.chars().all(|c| c.is_ascii_alphabetic()) {
            self.error = Some("基准货币需为 3 位字母代码，如 USD / CNY".into());
            return;
        }
        self.error = None;
        self.draft.fx.base = code.clone();
        self.fx_base_input.replace_text(&code);
        self.draft.fx.quotes.retain(|q| !q.eq_ignore_ascii_case(&code));
        if self.draft.fx.quotes.is_empty() {
            let fallback = if code == "CNY" { "USD" } else { "CNY" };
            self.draft.fx.quotes.push(fallback.to_owned());
        }
    }

    pub fn toggle_fx_quote(&mut self, code: &str) {
        let upper = code.trim().to_uppercase();
        if upper == self.draft.fx.base {
            return;
        }
        self.error = None;
        if let Some(pos) = self.draft.fx.quotes.iter().position(|q| q == &upper) {
            if self.draft.fx.quotes.len() <= 1 {
                self.error = Some("至少保留 1 种目标货币，若不展示请关闭卡片开关".into());
                return;
            }
            self.draft.fx.quotes.remove(pos);
        } else {
            self.draft.fx.quotes.push(upper);
        }
    }

    pub fn add_fx_quotes_from_input(&mut self) {
        let raw = self.fx_quote_add_input.text.clone();
        let tokens: Vec<String> = raw
            .split(|c: char| c == ',' || c == '，' || c == ';' || c.is_whitespace())
            .map(|s| s.trim().to_uppercase())
            .filter(|s| !s.is_empty())
            .collect();
        if tokens.is_empty() {
            self.error = Some("请输入 3 位货币代码，如 GBP、KRW、AUD".into());
            return;
        }
        let mut added = 0usize;
        for code in tokens {
            if code.len() != 3 || !code.chars().all(|c| c.is_ascii_alphabetic()) {
                self.error = Some(format!("无效货币代码 `{code}`（需 3 位英文字母）"));
                return;
            }
            if code == self.draft.fx.base {
                self.error = Some(format!("`{code}` 与当前基准货币相同"));
                return;
            }
            if !self.draft.fx.quotes.iter().any(|q| q == &code) {
                self.draft.fx.quotes.push(code);
                added += 1;
            }
        }
        self.fx_quote_add_input.clear();
        if added == 0 {
            self.error = Some("该货币已在展示列表中".into());
        } else {
            self.error = None;
        }
    }

    pub fn remove_fx_quote(&mut self, idx: usize) {
        if idx >= self.draft.fx.quotes.len() {
            return;
        }
        if self.draft.fx.quotes.len() <= 1 {
            self.error = Some("至少保留 1 种目标货币，若不展示请关闭卡片开关".into());
            return;
        }
        self.error = None;
        self.draft.fx.quotes.remove(idx);
    }

    pub fn move_fx_quote(&mut self, idx: usize, delta: isize) {
        swap_item(&mut self.draft.fx.quotes, idx, delta);
    }

    // ───────────────────────────── NPM ─────────────────────────────

    pub fn add_npm_from_input(&mut self) {
        let raw = self.npm_add_input.text.clone();
        let tokens: Vec<String> = raw
            .split(|c: char| c == ',' || c == '，' || c == ';' || c.is_whitespace())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .collect();
        if tokens.is_empty() {
            self.error = Some("请输入 NPM 包名，如 vue、next、@types/node".into());
            return;
        }
        let mut added = 0usize;
        for pkg in tokens {
            if !self.draft.npm.packages.iter().any(|p| p == &pkg) {
                self.draft.npm.packages.push(pkg);
                added += 1;
            }
        }
        self.npm_add_input.clear();
        if added == 0 {
            self.error = Some("该 NPM 包已在列表中".into());
        } else {
            self.error = None;
        }
    }

    pub fn toggle_npm_preset(&mut self, pkg: &str) {
        self.error = None;
        if let Some(pos) = self.draft.npm.packages.iter().position(|p| p == pkg) {
            if self.draft.npm.packages.len() <= 1 {
                self.error = Some("至少保留 1 个 NPM 包，若不展示请关闭卡片开关".into());
                return;
            }
            self.draft.npm.packages.remove(pos);
        } else {
            self.draft.npm.packages.push(pkg.to_owned());
        }
    }

    pub fn remove_npm(&mut self, idx: usize) {
        if idx >= self.draft.npm.packages.len() {
            return;
        }
        if self.draft.npm.packages.len() <= 1 {
            self.error = Some("至少保留 1 个 NPM 包，若不展示请关闭卡片开关".into());
            return;
        }
        self.error = None;
        self.draft.npm.packages.remove(idx);
    }

    pub fn move_npm(&mut self, idx: usize, delta: isize) {
        swap_item(&mut self.draft.npm.packages, idx, delta);
    }

    // ───────────────────────────── HN / IT / AA / Quota ─────────────────────────────

    pub fn set_hn_limit(&mut self, limit: usize) {
        self.error = None;
        self.draft.hn.limit = limit.clamp(1, 15);
    }

    pub fn toggle_it_hf(&mut self) {
        if self.draft.it.show_hf && !self.draft.it.show_lobsters {
            self.error = Some("至少保留 1 个资讯来源，若不展示请关闭卡片开关".into());
            return;
        }
        self.error = None;
        self.draft.it.show_hf = !self.draft.it.show_hf;
    }

    pub fn toggle_it_lobsters(&mut self) {
        if self.draft.it.show_lobsters && !self.draft.it.show_hf {
            self.error = Some("至少保留 1 个资讯来源，若不展示请关闭卡片开关".into());
            return;
        }
        self.error = None;
        self.draft.it.show_lobsters = !self.draft.it.show_lobsters;
    }

    pub fn set_it_hf_limit(&mut self, limit: usize) {
        self.error = None;
        self.draft.it.hf_limit = limit.clamp(1, 10);
    }

    pub fn set_it_lobsters_limit(&mut self, limit: usize) {
        self.error = None;
        self.draft.it.lobsters_limit = limit.clamp(1, 10);
    }

    pub fn set_aa_limit(&mut self, limit: usize) {
        self.error = None;
        self.draft.aa.limit = limit.clamp(1, 20);
    }

    pub fn set_aa_default_sort(&mut self, sort: ModelSort) {
        self.error = None;
        self.draft.aa.default_sort = sort;
    }

    pub fn toggle_aa_metric(&mut self, which: ModelSort) {
        let count = usize::from(self.draft.aa.show_intelligence)
            + usize::from(self.draft.aa.show_speed)
            + usize::from(self.draft.aa.show_price);
        let cur = match which {
            ModelSort::Intelligence => self.draft.aa.show_intelligence,
            ModelSort::Speed => self.draft.aa.show_speed,
            ModelSort::Price => self.draft.aa.show_price,
        };
        if cur && count <= 1 {
            self.error = Some("模型榜至少保留 1 列展示指标".into());
            return;
        }
        self.error = None;
        match which {
            ModelSort::Intelligence => self.draft.aa.show_intelligence = !cur,
            ModelSort::Speed => self.draft.aa.show_speed = !cur,
            ModelSort::Price => self.draft.aa.show_price = !cur,
        }
    }

    pub fn toggle_quota_provider(&mut self, provider: &str) {
        let key = provider.to_ascii_lowercase();
        if let Some(pos) = self
            .draft
            .quota
            .providers
            .iter()
            .position(|p| p.eq_ignore_ascii_case(&key))
        {
            if self.draft.quota.providers.len() <= 1 {
                self.error = Some("至少保留 1 个配额提供方，若不展示请关闭卡片开关".into());
                return;
            }
            self.error = None;
            self.draft.quota.providers.remove(pos);
        } else {
            self.error = None;
            self.draft.quota.providers.push(key);
        }
    }

    pub fn move_quota_provider(&mut self, idx: usize, delta: isize) {
        swap_item(&mut self.draft.quota.providers, idx, delta);
    }

    /// Validate current draft and return a normalized `AppConfig` ready to persist.
    pub fn validate_and_finalize(&mut self) -> Result<AppConfig, String> {
        if let EditorTab::Card(_) = self.tab {
            let iv_raw = self.interval_input.text.trim();
            match iv_raw.parse::<u64>() {
                Ok(v) if v >= 5 => {}
                _ => {
                    let msg = "刷新间隔需为不小于 5 的整数秒".to_owned();
                    self.error = Some(msg.clone());
                    return Err(msg);
                }
            }
            if self.tab == EditorTab::Card(CardKind::Fx) {
                let base = self.fx_base_input.text.trim().to_uppercase();
                if base.len() != 3 || !base.chars().all(|c| c.is_ascii_alphabetic()) {
                    let msg = "基准货币需为 3 位英文字母代码（如 USD、CNY）".to_owned();
                    self.error = Some(msg.clone());
                    return Err(msg);
                }
            }
        }
        self.sync_active_fields_into_draft();

        if self.draft.stocks.enabled && self.draft.stocks.symbols.is_empty() {
            return self.fail("股票卡片至少保留 1 只股票，或先关闭该卡片");
        }
        if self.draft.gold.enabled && !self.draft.gold.show_xau && !self.draft.gold.show_sge {
            return self.fail("黄金卡片至少开启 1 个行情项，或先关闭该卡片");
        }
        if self.draft.funds.enabled && self.draft.funds.watch.is_empty() {
            return self.fail("基金卡片至少保留 1 只基金，或先关闭该卡片");
        }
        if self.draft.fx.enabled && self.draft.fx.quotes.is_empty() {
            return self.fail("汇率卡片至少保留 1 种目标货币，或先关闭该卡片");
        }
        if self.draft.npm.enabled && self.draft.npm.packages.is_empty() {
            return self.fail("NPM 卡片至少保留 1 个包，或先关闭该卡片");
        }
        if self.draft.it.enabled && !self.draft.it.show_hf && !self.draft.it.show_lobsters {
            return self.fail("IT 前沿卡片至少开启 1 个资讯来源，或先关闭该卡片");
        }
        if self.draft.aa.enabled
            && !self.draft.aa.show_intelligence
            && !self.draft.aa.show_speed
            && !self.draft.aa.show_price
        {
            return self.fail("模型榜至少保留 1 列展示指标");
        }
        if self.draft.quota.enabled && self.draft.quota.providers.is_empty() {
            return self.fail("配额卡片至少启用 1 个提供方，或先关闭该卡片");
        }

        let mut out = self.draft.clone();
        out.normalize();
        self.error = None;
        Ok(out)
    }

    fn fail(&mut self, msg: &str) -> Result<AppConfig, String> {
        let s = msg.to_owned();
        self.error = Some(s.clone());
        Err(s)
    }
}

fn swap_item<T>(list: &mut [T], idx: usize, delta: isize) {
    let target = idx as isize + delta;
    if idx < list.len() && target >= 0 && (target as usize) < list.len() {
        list.swap(idx, target as usize);
    }
}

// ───────────────────────────── display helpers ─────────────────────────────

pub fn format_interval(secs: u64) -> String {
    if secs >= 3600 && secs % 3600 == 0 {
        format!("{}小时", secs / 3600)
    } else if secs >= 60 && secs % 60 == 0 {
        format!("{}分钟", secs / 60)
    } else {
        format!("{secs}秒")
    }
}

pub fn stock_market_tag(code: &str) -> &'static str {
    let c = code.trim().to_ascii_lowercase();
    if c.starts_with("us") {
        "美股"
    } else if c.starts_with("hk") {
        "港股"
    } else if c.starts_with("sh") || c.starts_with("sz") || c.starts_with("bj") {
        let digits = &c[2..];
        if (c.starts_with("sh") && digits.starts_with("000"))
            || (c.starts_with("sz") && digits.starts_with("399"))
            || (c.starts_with("bj") && digits.starts_with("899"))
        {
            "指数"
        } else if c.starts_with("sh") {
            "沪A"
        } else if c.starts_with("sz") {
            "深A"
        } else {
            "北交"
        }
    } else {
        "代码"
    }
}

/// Concise badge for the left navigation rail (item count / active sub-sources).
pub fn card_badge(cfg: &AppConfig, kind: CardKind) -> String {
    match kind {
        CardKind::Stocks => format!("{}", cfg.stocks.symbols.len()),
        CardKind::Gold => format!(
            "{}/2",
            usize::from(cfg.gold.show_xau) + usize::from(cfg.gold.show_sge)
        ),
        CardKind::Funds => format!("{}", cfg.funds.watch.len()),
        CardKind::Fx => format!("{}", cfg.fx.quotes.len()),
        CardKind::Npm => format!("{}", cfg.npm.packages.len()),
        CardKind::Hn => format!("{}", cfg.hn.limit),
        CardKind::It => format!(
            "{}/2",
            usize::from(cfg.it.show_hf) + usize::from(cfg.it.show_lobsters)
        ),
        CardKind::Aa => format!("{}", cfg.aa.limit),
        CardKind::Quota => format!("{}", cfg.quota.providers.len()),
    }
}

/// One-line human summary of a card's configured items for the Overview list.
pub fn card_summary(cfg: &AppConfig, kind: CardKind) -> String {
    let iv = format_interval(cfg.card(kind).interval_secs);
    match kind {
        CardKind::Stocks => {
            let preview: Vec<&str> = cfg.stocks.symbols.iter().take(3).map(String::as_str).collect();
            let more = if cfg.stocks.symbols.len() > 3 { "…" } else { "" };
            format!("{} 只（{}{}）· {}", cfg.stocks.symbols.len(), preview.join(", "), more, iv)
        }
        CardKind::Gold => {
            let items = match (cfg.gold.show_xau, cfg.gold.show_sge) {
                (true, true) => format!("伦敦金 + {}", cfg.gold.sge_name),
                (true, false) => "仅伦敦金现货".into(),
                (false, true) => format!("仅 {}", cfg.gold.sge_name),
                (false, false) => "未选行情项".into(),
            };
            format!("{items} · {iv}")
        }
        CardKind::Funds => format!("{} 只基金 · {}", cfg.funds.watch.len(), iv),
        CardKind::Fx => {
            let preview: Vec<&str> = cfg.fx.quotes.iter().take(4).map(String::as_str).collect();
            let more = if cfg.fx.quotes.len() > 4 { "…" } else { "" };
            format!("{} → {}{} · {}", cfg.fx.base, preview.join("/"), more, iv)
        }
        CardKind::Npm => {
            let preview: Vec<&str> = cfg.npm.packages.iter().take(3).map(String::as_str).collect();
            let more = if cfg.npm.packages.len() > 3 { "…" } else { "" };
            format!("{} 个包（{}{}）· {}", cfg.npm.packages.len(), preview.join(", "), more, iv)
        }
        CardKind::Hn => format!("前 {} 条热帖 · {}", cfg.hn.limit, iv),
        CardKind::It => {
            let mut parts = Vec::new();
            if cfg.it.show_hf {
                parts.push(format!("HF {}", cfg.it.hf_limit));
            }
            if cfg.it.show_lobsters {
                parts.push(format!("Lobsters {}", cfg.it.lobsters_limit));
            }
            let desc = if parts.is_empty() { "未选来源".into() } else { parts.join(" + ") };
            format!("{desc} · {iv}")
        }
        CardKind::Aa => {
            let mut cols = Vec::new();
            if cfg.aa.show_intelligence {
                cols.push("智能");
            }
            if cfg.aa.show_speed {
                cols.push("速度");
            }
            if cfg.aa.show_price {
                cols.push("价格");
            }
            format!("前 {} 个 · {} · {}", cfg.aa.limit, cols.join("/"), iv)
        }
        CardKind::Quota => {
            let names: Vec<String> = cfg
                .quota
                .providers
                .iter()
                .map(|p| match p.to_ascii_lowercase().as_str() {
                    "agy" => "AGY".into(),
                    "codex" => "Codex".into(),
                    other => other.to_owned(),
                })
                .collect();
            format!("{} · {}", names.join(" · "), iv)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn toggle_reorder_and_presets_update_draft() {
        let base = AppConfig::builtin();
        let mut ed = ConfigEditor::new(&base);
        ed.open_with(&base, EditorTab::Overview);
        assert!(!ed.is_dirty(&base));

        ed.toggle_card(CardKind::Npm);
        assert!(!ed.draft.npm.enabled);
        assert!(ed.is_dirty(&base));

        ed.move_card(CardKind::Gold, -1);
        assert_eq!(ed.draft.ui.card_order[0], CardKind::Gold);
        assert_eq!(ed.draft.ui.card_order[1], CardKind::Stocks);

        ed.apply_preset(BoardPreset::Markets);
        assert!(ed.draft.stocks.enabled && ed.draft.gold.enabled && ed.draft.funds.enabled && ed.draft.fx.enabled);
        assert!(!ed.draft.npm.enabled && !ed.draft.hn.enabled && !ed.draft.it.enabled && !ed.draft.aa.enabled && !ed.draft.quota.enabled);
    }

    #[test]
    fn item_mutations_validate_and_prevent_empty_lists() {
        let base = AppConfig::builtin();
        let mut ed = ConfigEditor::new(&base);
        ed.open_with(&base, EditorTab::Card(CardKind::Stocks));

        ed.stock_add_input.replace_text("usNVDA, usMSFT");
        ed.add_stocks_from_input();
        assert!(ed.error.is_none());
        assert!(ed.draft.stocks.symbols.contains(&"usNVDA".to_owned()));
        assert!(ed.draft.stocks.symbols.contains(&"usMSFT".to_owned()));

        // Toggle off all but one, then removing the last is blocked with a clear hint.
        while ed.draft.stocks.symbols.len() > 1 {
            ed.remove_stock(0);
        }
        ed.remove_stock(0);
        assert_eq!(ed.draft.stocks.symbols.len(), 1);
        assert!(ed.error.is_some());

        // Switching FX base removes self from quotes.
        ed.select_tab(EditorTab::Card(CardKind::Fx));
        ed.set_fx_base("CNY");
        assert_eq!(ed.draft.fx.base, "CNY");
        assert!(!ed.draft.fx.quotes.contains(&"CNY".to_owned()));

        // AA metrics cannot all be disabled.
        ed.select_tab(EditorTab::Card(CardKind::Aa));
        ed.toggle_aa_metric(ModelSort::Speed);
        ed.toggle_aa_metric(ModelSort::Price);
        ed.toggle_aa_metric(ModelSort::Intelligence);
        assert!(ed.draft.aa.show_intelligence);
        assert!(ed.error.is_some());

        let finalized = ed.validate_and_finalize().expect("valid draft");
        assert_eq!(finalized.fx.base, "CNY");
        assert!(finalized.aa.show_intelligence);
    }
}
