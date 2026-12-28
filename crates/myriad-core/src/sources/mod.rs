//! Data source layer: one uniform [`Source`] trait over REST JSON, JSONP, GBK
//! quote feeds, RSS-like lists and local CLI commands.

pub mod aa;
pub mod funds;
pub mod fx;
pub mod gold;
pub mod http;
pub mod news;
pub mod npm;
pub mod quota;
pub mod stocks;

use crate::config::{
    AaConfig, AppConfig, CardKind, FundsConfig, FxConfig, GoldConfig, HnConfig, ItConfig, NpmConfig, QuotaConfig,
    StocksConfig,
};
use crate::model::CardPayload;

/// A failed fetch, already phrased for the card's error strip.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SourceError(pub String);

impl std::fmt::Display for SourceError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for SourceError {}

/// Every monitored category implements this blocking fetch. The engine runs it
/// on a blocking worker so network I/O never touches the UI thread.
pub trait Source: Send + Sync {
    fn fetch(&self) -> Result<CardPayload, SourceError>;
}

/// Build the source matching `kind` from the current configuration.
pub fn build(kind: CardKind, cfg: &AppConfig, http: std::sync::Arc<http::HttpClient>) -> Box<dyn Source> {
    match kind {
        CardKind::Stocks => Box::new(stocks::StocksSource::new(&cfg.stocks, http)),
        CardKind::Gold => Box::new(gold::GoldSource::new(&cfg.gold, http)),
        CardKind::Funds => Box::new(funds::FundsSource::new(&cfg.funds, http)),
        CardKind::Fx => Box::new(fx::FxSource::new(&cfg.fx, http)),
        CardKind::Npm => Box::new(npm::NpmSource::new(&cfg.npm, http)),
        CardKind::Hn => Box::new(news::HnSource::new(&cfg.hn, http)),
        CardKind::It => Box::new(news::ItSource::new(&cfg.it, http)),
        CardKind::Aa => Box::new(aa::AaSource::new(&cfg.aa, http)),
        CardKind::Quota => Box::new(quota::QuotaSource::new(&cfg.quota)),
    }
}

#[allow(dead_code)]
fn _assert_config_types(_: (&StocksConfig, &GoldConfig, &FundsConfig, &FxConfig, &NpmConfig, &HnConfig, &ItConfig, &AaConfig, &QuotaConfig)) {}
