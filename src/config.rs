//! `sources.toml` schema. Every section is optional and falls back to the same
//! defaults as the shipped `sources.toml`, so a partial file is valid.

use std::fmt;
use std::path::Path;

use serde::{Deserialize, Serialize};

pub const DEFAULT_CONFIG_TEXT: &str = include_str!("../sources.toml");

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    Drawer,
    Desktop,
    #[default]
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
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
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

    /// Column of the three-column dashboard (masonry-style stacks).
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
    pub always_on_top: bool,
    pub width: f32,
    pub height: f32,
    pub hotkey: String,
    pub start_hidden: bool,
    pub skip_taskbar: bool,
    pub cooldown_ms: u64,
    pub tick_ms: u64,
    pub hot_reload: bool,
}

impl Default for UiConfig {
    fn default() -> Self {
        Self {
            title: "DeskPulse".into(),
            subtitle: "桌面行情 · 资讯 · 配额".into(),
            mode: Mode::Float,
            backdrop: BackdropCfg::Acrylic,
            always_on_top: true,
            width: 1240.0,
            height: 920.0,
            hotkey: "alt+w".into(),
            start_hidden: false,
            skip_taskbar: false,
            cooldown_ms: 3000,
            tick_ms: 5000,
            hot_reload: true,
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
    pub hf_limit: usize,
    pub lobsters_limit: usize,
}

impl Default for ItConfig {
    fn default() -> Self {
        Self { enabled: true, title: "IT 前沿".into(), interval_secs: 1800, hf_limit: 4, lobsters_limit: 4 }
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

    /// Keep the app usable even if a reload wrote odd values.
    pub fn normalize(&mut self) {
        self.ui.width = self.ui.width.clamp(960.0, 4096.0);
        self.ui.height = self.ui.height.clamp(600.0, 4096.0);
        self.ui.cooldown_ms = self.ui.cooldown_ms.min(60_000);
        self.ui.tick_ms = self.ui.tick_ms.clamp(1_000, 60_000);
        if self.ui.title.trim().is_empty() {
            self.ui.title = "DeskPulse".into();
        }
        if self.ui.hotkey.trim().is_empty() {
            self.ui.hotkey = "alt+w".into();
        }
        for (meta, interval) in [
            (CardKind::Stocks, &mut self.stocks.interval_secs),
            (CardKind::Gold, &mut self.gold.interval_secs),
            (CardKind::Funds, &mut self.funds.interval_secs),
            (CardKind::Fx, &mut self.fx.interval_secs),
            (CardKind::Npm, &mut self.npm.interval_secs),
            (CardKind::Hn, &mut self.hn.interval_secs),
            (CardKind::It, &mut self.it.interval_secs),
            (CardKind::Aa, &mut self.aa.interval_secs),
            (CardKind::Quota, &mut self.quota.interval_secs),
        ] {
            let _ = meta;
            *interval = (*interval).max(5);
        }
        self.aa.cache_ttl_secs = self.aa.cache_ttl_secs.max(60);
        if self.stocks.symbols.is_empty() {
            self.stocks.symbols = StocksConfig::default().symbols;
        }
        if self.funds.watch.is_empty() {
            self.funds.watch = FundsConfig::default().watch;
        }
        if self.fx.base.trim().is_empty() {
            self.fx.base = "USD".into();
        }
        if self.fx.quotes.is_empty() {
            self.fx.quotes = FxConfig::default().quotes;
        }
        self.fx.base = self.fx.base.trim().to_uppercase();
        for q in &mut self.fx.quotes {
            *q = q.trim().to_uppercase();
        }
        if self.npm.packages.is_empty() {
            self.npm.packages = NpmConfig::default().packages;
        }
        for list in [
            &mut self.stocks.symbols,
            &mut self.npm.packages,
            &mut self.quota.providers,
        ] {
            list.retain(|s| !s.trim().is_empty());
        }
        if self.quota.providers.is_empty() {
            self.quota.providers = QuotaConfig::default().providers;
        }
        self.hn.limit = self.hn.limit.clamp(1, 15);
        self.it.hf_limit = self.it.hf_limit.clamp(1, 10);
        self.it.lobsters_limit = self.it.lobsters_limit.clamp(1, 10);
        self.aa.limit = self.aa.limit.clamp(1, 20);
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
            title: if title.trim().is_empty() { kind.id().to_owned() } else { title.clone() },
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
        assert_eq!(cfg.ui.title, "DeskPulse");
        assert_eq!(cfg.ui.mode, Mode::Float);
        assert_eq!(cfg.ui.backdrop, BackdropCfg::Acrylic);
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
        assert_eq!(cfg.ui.width, 1240.0);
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
}
