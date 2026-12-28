//! `sources.toml` schema. Every section is optional and falls back to the same
//! defaults as the shipped `sources.toml`, so a partial file is valid.

use std::fmt;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::model::ModelSort;

pub const DEFAULT_CONFIG_TEXT: &str = include_str!("../../../sources.toml");

fn default_true() -> bool {
    true
}

fn default_columns() -> usize {
    1
}

fn default_card_order() -> Vec<CardKind> {
    CardKind::ALL.to_vec()
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    Drawer,
    #[default]
    Desktop,
    Float,
}

impl Mode {
    #[allow(dead_code)]
    pub fn as_str(self) -> &'static str {
        match self {
            Mode::Drawer => "drawer",
            Mode::Desktop => "desktop",
            Mode::Float => "float",
        }
    }
}

/// Default corner anchor within the monitor work area (excludes taskbar).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Anchor {
    #[default]
    TopRight,
    BottomRight,
    TopLeft,
    BottomLeft,
    None,
}

impl Anchor {
    #[allow(dead_code)]
    pub fn label(self) -> &'static str {
        match self {
            Anchor::TopRight => "右上角",
            Anchor::BottomRight => "右下角",
            Anchor::TopLeft => "左上角",
            Anchor::BottomLeft => "左下角",
            Anchor::None => "自由位置",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BackdropCfg {
    #[default]
    None,
    Mica,
    MicaAlt,
    Acrylic,
}

impl BackdropCfg {
    #[allow(dead_code)]
    pub fn enabled(self) -> bool {
        self != BackdropCfg::None
    }
}

/// The nine monitored data-source categories, in display order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CardKind {
    Stocks,
    Gold,
    Funds,
    Fx,
    Npm,
    Hn,
    It,
    Aa,
    Quota,
}

impl CardKind {
    pub const ALL: [CardKind; 9] = [
        CardKind::Stocks,
        CardKind::Gold,
        CardKind::Funds,
        CardKind::Fx,
        CardKind::Npm,
        CardKind::Hn,
        CardKind::It,
        CardKind::Aa,
        CardKind::Quota,
    ];

    /// Stable id used in the UI, cache files and engine commands.
    pub fn id(self) -> &'static str {
        match self {
            CardKind::Stocks => "stocks",
            CardKind::Gold => "gold",
            CardKind::Funds => "funds",
            CardKind::Fx => "fx",
            CardKind::Npm => "npm",
            CardKind::Hn => "hn",
            CardKind::It => "it",
            CardKind::Aa => "aa",
            CardKind::Quota => "quota",
        }
    }

    /// Default human-readable title shown when custom title is blank.
    pub fn default_title(self) -> &'static str {
        match self {
            CardKind::Stocks => "股票",
            CardKind::Gold => "黄金",
            CardKind::Funds => "基金",
            CardKind::Fx => "汇率",
            CardKind::Npm => "NPM 版本",
            CardKind::Hn => "Hacker News",
            CardKind::It => "IT 前沿",
            CardKind::Aa => "模型榜 · AA",
            CardKind::Quota => "配额用量",
        }
    }

    /// Column of the three-column dashboard (masonry-style stacks).
    #[allow(dead_code)]
    pub fn column(self) -> usize {
        match self {
            CardKind::Stocks | CardKind::Funds | CardKind::Npm => 0,
            CardKind::Gold | CardKind::Fx | CardKind::Hn => 1,
            CardKind::Quota | CardKind::It | CardKind::Aa => 2,
        }
    }
}

/// Per-card settings resolved from the matching `[section]` of the config.
#[derive(Clone, Debug, PartialEq)]
pub struct CardMeta {
    pub kind: CardKind,
    pub title: String,
    pub enabled: bool,
    pub interval_secs: u64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AppConfig {
    pub ui: UiConfig,
    pub stocks: StocksConfig,
    pub gold: GoldConfig,
    pub funds: FundsConfig,
    pub fx: FxConfig,
    pub npm: NpmConfig,
    pub hn: HnConfig,
    pub it: ItConfig,
    pub aa: AaConfig,
    pub quota: QuotaConfig,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            ui: UiConfig::default(),
            stocks: StocksConfig::default(),
            gold: GoldConfig::default(),
            funds: FundsConfig::default(),
            fx: FxConfig::default(),
            npm: NpmConfig::default(),
            hn: HnConfig::default(),
            it: ItConfig::default(),
            aa: AaConfig::default(),
            quota: QuotaConfig::default(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct UiConfig {
    pub title: String,
    pub subtitle: String,
    pub mode: Mode,
    pub backdrop: BackdropCfg,
    pub anchor: Anchor,
    pub always_on_top: bool,
    #[serde(default = "default_columns")]
    pub columns: usize,
    pub width: f32,
    pub height: f32,
    pub hotkey: String,
    pub start_hidden: bool,
    pub skip_taskbar: bool,
    pub click_through: bool,
    pub remember_position: bool,
    pub cooldown_ms: u64,
    pub tick_ms: u64,
    pub hot_reload: bool,
    #[serde(default = "default_card_order")]
    pub card_order: Vec<CardKind>,
}

impl Default for UiConfig {
    fn default() -> Self {
        Self {
            title: "万象".into(),
            subtitle: "桌面行情 · 资讯 · 配额".into(),
            mode: Mode::Desktop,
            backdrop: BackdropCfg::None,
            anchor: Anchor::TopRight,
            always_on_top: false,
            columns: default_columns(),
            width: 680.0,
            height: 720.0,
            hotkey: "alt+w".into(),
            start_hidden: false,
            skip_taskbar: true,
            click_through: false,
            remember_position: true,
            cooldown_ms: 3000,
            tick_ms: 5000,
            hot_reload: true,
            card_order: default_card_order(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct StocksConfig {
    pub enabled: bool,
    pub title: String,
    pub interval_secs: u64,
    pub symbols: Vec<String>,
}

impl Default for StocksConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            title: "股票".into(),
            interval_secs: 20,
            symbols: vec!["sh600519".into(), "hk00700".into(), "usAAPL".into(), "sh000001".into()],
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct GoldConfig {
    pub enabled: bool,
    pub title: String,
    pub interval_secs: u64,
    #[serde(default = "default_true")]
    pub show_xau: bool,
    #[serde(default = "default_true")]
    pub show_sge: bool,
    pub xau_name: String,
    pub sge_name: String,
    pub sge_code: String,
}

impl Default for GoldConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            title: "黄金".into(),
            interval_secs: 45,
            show_xau: true,
            show_sge: true,
            xau_name: "伦敦金现货".into(),
            sge_name: "上金所 Au99.99".into(),
            sge_code: "gds_AU9999".into(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FundWatch {
    pub code: String,
    #[serde(default)]
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct FundsConfig {
    pub enabled: bool,
    pub title: String,
    pub interval_secs: u64,
    pub watch: Vec<FundWatch>,
}

impl Default for FundsConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            title: "基金".into(),
            interval_secs: 120,
            watch: vec![
                FundWatch { code: "161725".into(), name: "招商中证白酒".into() },
                FundWatch { code: "110022".into(), name: "易方达消费行业".into() },
                FundWatch { code: "005827".into(), name: "易方达蓝筹精选".into() },
            ],
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct FxConfig {
    pub enabled: bool,
    pub title: String,
    pub interval_secs: u64,
    pub base: String,
    pub quotes: Vec<String>,
}

impl Default for FxConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            title: "汇率".into(),
            interval_secs: 1800,
            base: "USD".into(),
            quotes: vec!["CNY".into(), "JPY".into(), "HKD".into(), "EUR".into()],
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct NpmConfig {
    pub enabled: bool,
    pub title: String,
    pub interval_secs: u64,
    pub packages: Vec<String>,
}

impl Default for NpmConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            title: "NPM 版本".into(),
            interval_secs: 1800,
            packages: vec!["typescript".into(), "vite".into(), "react".into(), "pnpm".into()],
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct HnConfig {
    pub enabled: bool,
    pub title: String,
    pub interval_secs: u64,
    pub limit: usize,
}

impl Default for HnConfig {
    fn default() -> Self {
        Self { enabled: true, title: "Hacker News".into(), interval_secs: 600, limit: 5 }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ItConfig {
    pub enabled: bool,
    pub title: String,
    pub interval_secs: u64,
    #[serde(default = "default_true")]
    pub show_hf: bool,
    #[serde(default = "default_true")]
    pub show_lobsters: bool,
    pub hf_limit: usize,
    pub lobsters_limit: usize,
}

impl Default for ItConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            title: "IT 前沿".into(),
            interval_secs: 1800,
            show_hf: true,
            show_lobsters: true,
            hf_limit: 4,
            lobsters_limit: 4,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AaConfig {
    pub enabled: bool,
    pub title: String,
    pub interval_secs: u64,
    pub cache_ttl_secs: u64,
    pub api_key_env: String,
    /// Optional direct key. Empty means read `api_key_env` from the environment.
    pub api_key: String,
    pub base_url: String,
    pub limit: usize,
    #[serde(default)]
    pub default_sort: ModelSort,
    #[serde(default = "default_true")]
    pub show_intelligence: bool,
    #[serde(default = "default_true")]
    pub show_speed: bool,
    #[serde(default = "default_true")]
    pub show_price: bool,
}

impl Default for AaConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            title: "模型榜 · AA".into(),
            interval_secs: 21_600,
            cache_ttl_secs: 21_600,
            api_key_env: "ARTIFICIAL_ANALYSIS_API_KEY".into(),
            api_key: String::new(),
            base_url: "https://artificialanalysis.ai/api/v2/language/models/free".into(),
            limit: 6,
            default_sort: ModelSort::Intelligence,
            show_intelligence: true,
            show_speed: true,
            show_price: true,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct QuotaConfig {
    pub enabled: bool,
    pub title: String,
    pub interval_secs: u64,
    pub providers: Vec<String>,
    pub agy_cmd: String,
    pub codex_cmd: String,
    pub codex_cache_dir: Option<String>,
}

impl Default for QuotaConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            title: "配额用量".into(),
            interval_secs: 240,
            providers: vec!["agy".into(), "codex".into()],
            agy_cmd: "agy usage --json".into(),
            codex_cmd: "codex app-server".into(),
            codex_cache_dir: None,
        }
    }
}

#[derive(Debug)]
pub enum ConfigError {
    Io(std::io::Error),
    Parse(toml::de::Error),
}

impl fmt::Display for ConfigError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ConfigError::Io(e) => write!(f, "无法读取配置: {e}"),
            ConfigError::Parse(e) => write!(f, "配置解析失败: {e}"),
        }
    }
}

impl std::error::Error for ConfigError {}

impl AppConfig {
    pub fn parse(text: &str) -> Result<Self, ConfigError> {
        let mut cfg: AppConfig = toml::from_str(text).map_err(ConfigError::Parse)?;
        cfg.normalize();
        Ok(cfg)
    }

    /// The shipped defaults, parsed from the embedded `sources.toml`.
    pub fn builtin() -> Self {
        Self::parse(DEFAULT_CONFIG_TEXT).unwrap_or_default()
    }

    pub fn load(path: &Path) -> Result<Self, ConfigError> {
        let text = std::fs::read_to_string(path).map_err(ConfigError::Io)?;
        Self::parse(&text)
    }

    pub fn to_toml_string(&self) -> Result<String, toml::ser::Error> {
        let body = toml::to_string_pretty(self)?;
        Ok(format!(
            "# 万象 (Myriad) — sources.toml\n\
             # 可在应用内「配置」面板修改，或直接编辑本文件（保存后自动热重载）。\n\
             # 窗口形态类设置（mode / backdrop / hotkey / width / height）在下次启动生效。\n\n\
             {body}"
        ))
    }

    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        let mut normalized = self.clone();
        normalized.normalize();
        let text = normalized
            .to_toml_string()
            .map_err(|e| std::io::Error::other(format!("序列化配置失败: {e}")))?;
        if let Some(parent) = path.parent()
            && !parent.as_os_str().is_empty()
        {
            std::fs::create_dir_all(parent)?;
        }
        let tmp = path.with_extension("toml.tmp");
        std::fs::write(&tmp, text.as_bytes())?;
        if std::fs::rename(&tmp, path).is_err() {
            std::fs::write(path, text.as_bytes())?;
            let _ = std::fs::remove_file(&tmp);
        }
        Ok(())
    }

    /// Returns all nine cards in the user-configured display order (always deduplicated and complete).
    pub fn ordered_cards(&self) -> Vec<CardKind> {
        let mut out = Vec::with_capacity(CardKind::ALL.len());
        for kind in &self.ui.card_order {
            if !out.contains(kind) {
                out.push(*kind);
            }
        }
        for kind in CardKind::ALL {
            if !out.contains(&kind) {
                out.push(kind);
            }
        }
        out
    }

    /// Keep the app usable even if a reload wrote odd values.
    pub fn normalize(&mut self) {
        self.ui.card_order = self.ordered_cards();
        self.ui.columns = self.ui.columns.clamp(1, 3);
        self.ui.width = self.ui.width.clamp(360.0, 4096.0);
        self.ui.height = self.ui.height.clamp(320.0, 4096.0);
        self.ui.cooldown_ms = self.ui.cooldown_ms.min(60_000);
        self.ui.tick_ms = self.ui.tick_ms.clamp(1_000, 60_000);
        if self.ui.title.trim().is_empty() {
            self.ui.title = "万象".into();
        }
        if self.ui.hotkey.trim().is_empty() {
            self.ui.hotkey = "alt+w".into();
        }
        for interval in [
            &mut self.stocks.interval_secs,
            &mut self.gold.interval_secs,
            &mut self.funds.interval_secs,
            &mut self.fx.interval_secs,
            &mut self.npm.interval_secs,
            &mut self.hn.interval_secs,
            &mut self.it.interval_secs,
            &mut self.aa.interval_secs,
            &mut self.quota.interval_secs,
        ] {
            *interval = (*interval).max(5);
        }
        self.aa.cache_ttl_secs = self.aa.cache_ttl_secs.max(60);
        for s in &mut self.stocks.symbols {
            *s = s.trim().to_owned();
        }
        self.stocks.symbols.retain(|s| !s.is_empty());
        if self.stocks.symbols.is_empty() {
            self.stocks.symbols = StocksConfig::default().symbols;
        }
        for item in &mut self.funds.watch {
            item.code = item.code.trim().to_owned();
            item.name = item.name.trim().to_owned();
        }
        self.funds.watch.retain(|w| !w.code.is_empty());
        if self.funds.watch.is_empty() {
            self.funds.watch = FundsConfig::default().watch;
        }
        if self.fx.base.trim().is_empty() {
            self.fx.base = "USD".into();
        }
        self.fx.base = self.fx.base.trim().to_uppercase();
        for q in &mut self.fx.quotes {
            *q = q.trim().to_uppercase();
        }
        self.fx.quotes.retain(|q| !q.is_empty());
        if self.fx.quotes.is_empty() {
            self.fx.quotes = FxConfig::default().quotes;
        }
        for p in &mut self.npm.packages {
            *p = p.trim().to_owned();
        }
        self.npm.packages.retain(|s| !s.is_empty());
        if self.npm.packages.is_empty() {
            self.npm.packages = NpmConfig::default().packages;
        }
        for p in &mut self.quota.providers {
            *p = p.trim().to_ascii_lowercase();
        }
        self.quota.providers.retain(|s| !s.is_empty());
        if self.quota.providers.is_empty() {
            self.quota.providers = QuotaConfig::default().providers;
        }
        if self.gold.sge_code.trim().is_empty() {
            self.gold.sge_code = GoldConfig::default().sge_code;
        } else {
            self.gold.sge_code = self.gold.sge_code.trim().to_owned();
        }
        self.hn.limit = self.hn.limit.clamp(1, 15);
        self.it.hf_limit = self.it.hf_limit.clamp(1, 10);
        self.it.lobsters_limit = self.it.lobsters_limit.clamp(1, 10);
        self.aa.limit = self.aa.limit.clamp(1, 20);
        if !self.aa.show_intelligence && !self.aa.show_speed && !self.aa.show_price {
            self.aa.show_intelligence = true;
        }
        if self.quota.agy_cmd.trim().is_empty() {
            self.quota.agy_cmd = QuotaConfig::default().agy_cmd;
        }
        if self.quota.codex_cmd.trim().is_empty() {
            self.quota.codex_cmd = QuotaConfig::default().codex_cmd;
        }
    }

    pub fn card(&self, kind: CardKind) -> CardMeta {
        let (title, enabled, interval_secs) = match kind {
            CardKind::Stocks => (&self.stocks.title, self.stocks.enabled, self.stocks.interval_secs),
            CardKind::Gold => (&self.gold.title, self.gold.enabled, self.gold.interval_secs),
            CardKind::Funds => (&self.funds.title, self.funds.enabled, self.funds.interval_secs),
            CardKind::Fx => (&self.fx.title, self.fx.enabled, self.fx.interval_secs),
            CardKind::Npm => (&self.npm.title, self.npm.enabled, self.npm.interval_secs),
            CardKind::Hn => (&self.hn.title, self.hn.enabled, self.hn.interval_secs),
            CardKind::It => (&self.it.title, self.it.enabled, self.it.interval_secs),
            CardKind::Aa => (&self.aa.title, self.aa.enabled, self.aa.interval_secs),
            CardKind::Quota => (&self.quota.title, self.quota.enabled, self.quota.interval_secs),
        };
        CardMeta {
            kind,
            title: if title.trim().is_empty() { kind.default_title().to_owned() } else { title.clone() },
            enabled,
            interval_secs,
        }
    }

    #[allow(dead_code)]
    pub fn cards(&self) -> Vec<CardMeta> {
        CardKind::ALL.iter().map(|k| self.card(*k)).collect()
    }

    /// Natural sort key for the AA cache TTL (other cards use 0).
    pub fn cache_ttl_secs(&self, kind: CardKind) -> u64 {
        match kind {
            CardKind::Aa => self.aa.cache_ttl_secs,
            _ => 0,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shipped_config_parses_and_matches_defaults() {
        let cfg = AppConfig::parse(DEFAULT_CONFIG_TEXT).expect("sources.toml must parse");
        assert_eq!(cfg, AppConfig::builtin());
        assert_eq!(cfg.ui.title, "万象");
        assert_eq!(cfg.ui.mode, Mode::Desktop);
        assert_eq!(cfg.ui.backdrop, BackdropCfg::None);
        assert_eq!(cfg.ui.anchor, Anchor::TopRight);
        assert!(!cfg.ui.always_on_top);
        assert!(cfg.ui.skip_taskbar);
        assert!(!cfg.ui.click_through);
        assert!(cfg.ui.remember_position);
        assert_eq!(cfg.cards().len(), 9);
        assert!(cfg.cards().iter().all(|c| c.enabled));
        assert_eq!(cfg.stocks.symbols, ["sh600519", "hk00700", "usAAPL", "sh000001"]);
        assert_eq!(cfg.funds.watch[0].code, "161725");
        assert_eq!(cfg.aa.interval_secs, 21_600);
    }

    #[test]
    fn partial_config_uses_defaults_and_normalizes() {
        let cfg = AppConfig::parse(
            r#"
            [ui]
            mode = "desktop"
            backdrop = "none"
            hotkey = "alt+space"
            cooldown_ms = 999999

            [stocks]
            enabled = false
            interval_secs = 1
            symbols = ["sh600000"]

            [fx]
            base = "eur"
            quotes = ["usd", "cny "]
            "#,
        )
        .unwrap();
        assert_eq!(cfg.ui.mode, Mode::Desktop);
        assert_eq!(cfg.ui.backdrop, BackdropCfg::None);
        assert_eq!(cfg.ui.hotkey, "alt+space");
        assert_eq!(cfg.ui.cooldown_ms, 60_000);
        assert_eq!(cfg.ui.width, 680.0);
        assert_eq!(cfg.ui.anchor, Anchor::TopRight);
        // Interval is clamped to a sane floor, card can be disabled.
        assert_eq!(cfg.stocks.interval_secs, 5);
        assert!(!cfg.card(CardKind::Stocks).enabled);
        assert!(cfg.card(CardKind::Gold).enabled);
        assert_eq!(cfg.fx.base, "EUR");
        assert_eq!(cfg.fx.quotes, ["USD", "CNY"]);
        // Untouched sections keep defaults.
        assert_eq!(cfg.npm.packages, NpmConfig::default().packages);
    }

    #[test]
    fn invalid_toml_is_reported() {
        let err = AppConfig::parse("[ui\nmode = ").unwrap_err();
        assert!(matches!(err, ConfigError::Parse(_)));
    }

    #[test]
    fn config_saves_and_round_trips_custom_order_and_item_flags() {
        let mut cfg = AppConfig::builtin();
        cfg.ui.card_order = vec![CardKind::Quota, CardKind::Stocks, CardKind::Quota];
        cfg.stocks.enabled = false;
        cfg.stocks.symbols = vec!["usNVDA".into(), "hk00700".into()];
        cfg.gold.show_xau = false;
        cfg.gold.sge_code = "gds_AUTD".into();
        cfg.it.show_lobsters = false;
        cfg.it.hf_limit = 7;
        cfg.aa.default_sort = ModelSort::Speed;
        cfg.aa.show_price = false;
        cfg.normalize();

        assert_eq!(cfg.ui.card_order.len(), 9);
        assert_eq!(cfg.ui.card_order[0], CardKind::Quota);
        assert_eq!(cfg.ui.card_order[1], CardKind::Stocks);

        let dir = std::env::temp_dir().join(format!("myriad-cfg-test-{}", std::process::id()));
        let path = dir.join("sources.toml");
        cfg.save(&path).expect("save sources.toml");
        let loaded = AppConfig::load(&path).expect("reload sources.toml");
        assert_eq!(loaded, cfg);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
