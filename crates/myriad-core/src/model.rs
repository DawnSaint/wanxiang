//! Data model shared by the sources, the engine and the UI.
//!
//! A [`CardPayload`] is the typed result of one source. It is serialisable so the
//! engine can persist snapshots to disk and replay them as a cache at startup.

use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::config::AppConfig;

/// Wall-clock milliseconds since the Unix epoch.
pub fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

/// Local wall-clock label, e.g. `14:32:05`.
pub fn clock_hms(ms: i64) -> String {
    use chrono::TimeZone;
    match chrono::Local.timestamp_millis_opt(ms).single() {
        Some(dt) => dt.format("%H:%M:%S").to_string(),
        None => "--:--:--".to_owned(),
    }
}

/// Human relative age, e.g. `刚刚`, `12 秒前`, `3 分钟前`, `2 小时前`.
pub fn age_label(age_secs: i64) -> String {
    let s = age_secs.max(0);
    if s < 5 {
        "刚刚".to_owned()
    } else if s < 60 {
        format!("{s} 秒前")
    } else if s < 3600 {
        format!("{} 分钟前", s / 60)
    } else if s < 86_400 {
        format!("{} 小时前", s / 3600)
    } else {
        format!("{} 天前", s / 86_400)
    }
}

// ───────────────────────────── Quote boards ─────────────────────────────

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct QuotesBoard {
    pub groups: Vec<QuoteGroup>,
    pub note: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct QuoteGroup {
    pub label: String,
    pub rows: Vec<QuoteRow>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct QuoteRow {
    pub symbol: String,
    pub name: String,
    /// Tiny market / contract chip shown before the name, e.g. `沪A`, `港股`, `XAU`.
    #[serde(default)]
    pub tag: Option<String>,
    pub price: String,
    #[serde(default)]
    pub change_text: Option<String>,
    #[serde(default)]
    pub change_pct: Option<f64>,
    #[serde(default)]
    pub url: Option<String>,
}

// ───────────────────────────── Mutual funds ─────────────────────────────

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct FundsBoard {
    pub rows: Vec<FundRow>,
    pub note: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct FundRow {
    pub code: String,
    pub name: String,
    /// Estimated NAV (intraday) or latest published NAV.
    pub value_text: String,
    #[serde(default)]
    pub change_pct: Option<f64>,
    /// e.g. `估值 12-18 15:00` or `净值 12-17`.
    pub detail: String,
    /// True when this is an intraday estimate, false for an official NAV.
    pub estimated: bool,
    pub url: String,
}

// ───────────────────────────── NPM versions ────────────────────────────

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct VersionRow {
    pub name: String,
    pub version: String,
    /// Filled by the engine by comparing with the previous snapshot.
    #[serde(default)]
    pub previous: Option<String>,
    #[serde(default)]
    pub changed: bool,
    pub url: String,
}

// ───────────────────────────── Headlines ───────────────────────────────

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct NewsBoard {
    pub tabs: Vec<HeadlineTab>,
    #[serde(default)]
    pub note: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct HeadlineTab {
    pub label: String,
    pub items: Vec<Headline>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Headline {
    pub title: String,
    pub meta: String,
    pub url: String,
}

// ───────────────────────────── Artificial Analysis ─────────────────────

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct ModelBoard {
    pub rows: Vec<ModelRow>,
    #[serde(default)]
    pub note: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct ModelRow {
    pub name: String,
    pub creator: String,
    #[serde(default)]
    pub url: Option<String>,
    #[serde(default)]
    pub intelligence: Option<f64>,
    /// Median output speed in tokens per second.
    #[serde(default)]
    pub speed: Option<f64>,
    /// Blended USD per million tokens.
    #[serde(default)]
    pub price: Option<f64>,
}

/// How the UI sorts the AA model table locally.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ModelSort {
    #[default]
    Intelligence,
    Speed,
    Price,
}

impl ModelSort {
    pub const ALL: [ModelSort; 3] = [ModelSort::Intelligence, ModelSort::Speed, ModelSort::Price];

    pub fn label(self) -> &'static str {
        match self {
            ModelSort::Intelligence => "智能",
            ModelSort::Speed => "速度",
            ModelSort::Price => "价格",
        }
    }

    /// Rows sorted by this key; missing values always sink to the bottom.
    pub fn sorted<'a>(self, rows: &'a [ModelRow]) -> Vec<&'a ModelRow> {
        let key = |row: &ModelRow| -> Option<f64> {
            match self {
                ModelSort::Intelligence => row.intelligence,
                ModelSort::Speed => row.speed,
                ModelSort::Price => row.price,
            }
        };
        let mut out: Vec<&ModelRow> = rows.iter().collect();
        out.sort_by(|a, b| match (key(a), key(b)) {
            (Some(x), Some(y)) => {
                let ord = if self == ModelSort::Price {
                    x.total_cmp(&y)
                } else {
                    y.total_cmp(&x)
                };
                ord.then_with(|| a.name.cmp(&b.name))
            }
            (Some(_), None) => std::cmp::Ordering::Less,
            (None, Some(_)) => std::cmp::Ordering::Greater,
            (None, None) => a.name.cmp(&b.name),
        });
        out
    }
}

// ───────────────────────────── Quotas ──────────────────────────────────

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct ProviderQuota {
    /// `AGY` or `Codex`.
    pub provider: String,
    #[serde(default)]
    pub plan: Option<String>,
    #[serde(default)]
    pub bars: Vec<QuotaBar>,
    #[serde(default)]
    pub note: Option<String>,
    /// False when this provider could not be read; `note` then carries the reason.
    pub ok: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct QuotaBar {
    /// e.g. `5 小时额度`, `每周额度`.
    pub label: String,
    /// Used percentage in `0..=100`.
    pub used_pct: f32,
    /// Right-hand detail, e.g. `已用 42% · 17:00 重置`.
    pub detail: String,
}

// ───────────────────────────── Payload / snapshot ──────────────────────

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(tag = "kind", content = "data", rename_all = "snake_case")]
pub enum CardPayload {
    Quotes(QuotesBoard),
    Funds(FundsBoard),
    Versions(Vec<VersionRow>),
    Headlines(NewsBoard),
    Models(ModelBoard),
    Quotas(Vec<ProviderQuota>),
}

/// One card's latest known state. Errors never discard good data: when a refresh
/// fails the previous payload is kept and `error` describes the failed attempt.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Snapshot {
    pub payload: Option<CardPayload>,
    /// When this payload was fetched (local clock, Unix ms).
    pub updated_at_ms: Option<i64>,
    pub error: Option<String>,
    #[serde(default)]
    pub from_cache: bool,
}

impl Snapshot {
    pub fn fresh(payload: CardPayload, now_ms: i64) -> Self {
        Self { payload: Some(payload), updated_at_ms: Some(now_ms), error: None, from_cache: false }
    }

    pub fn failed(error: String) -> Self {
        Self { payload: None, updated_at_ms: None, error: Some(error), from_cache: false }
    }

    /// Keeps the previous payload but records the failed refresh.
    pub fn stale_with_error(mut self, error: String) -> Self {
        self.error = Some(error);
        self.from_cache = false;
        self
    }

    pub fn has_data(&self) -> bool {
        self.payload.is_some()
    }
}

/// Fill `previous` / `changed` on version rows by diffing against the previous snapshot.
pub fn annotate_versions(rows: &mut [VersionRow], previous: Option<&CardPayload>) {
    let Some(CardPayload::Versions(old_rows)) = previous else {
        for row in rows {
            row.previous = None;
            row.changed = false;
        }
        return;
    };
    for row in rows {
        let old = old_rows.iter().find(|o| o.name == row.name).map(|o| o.version.as_str());
        row.previous = old.filter(|v| *v != row.version).map(str::to_owned);
        row.changed = row.previous.is_some();
    }
}

/// Events pushed from the background engine to the Rune UI thread.
#[derive(Clone, Debug)]
pub enum UiEvent {
    /// A fetch for this card has started.
    CardLoading { id: String },
    /// A fetch finished (or a cache was loaded).
    CardUpdated { id: String, snapshot: Snapshot },
    /// `sources.toml` was reloaded (or failed to parse).
    Config { config: Arc<AppConfig>, error: Option<String> },
    /// Periodic heartbeat so relative timestamps stay fresh (reserved).
    #[allow(dead_code)]
    Tick,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn model(name: &str, i: Option<f64>, s: Option<f64>, p: Option<f64>) -> ModelRow {
        ModelRow { name: name.into(), creator: "c".into(), url: None, intelligence: i, speed: s, price: p }
    }

    #[test]
    fn models_sort_by_each_key_with_missing_last() {
        let rows = vec![
            model("A", Some(50.0), Some(120.0), Some(2.0)),
            model("B", Some(70.0), None, Some(0.5)),
            model("C", None, Some(80.0), None),
        ];
        let names = |s: ModelSort| -> Vec<String> { s.sorted(&rows).into_iter().map(|r| r.name.clone()).collect() };
        assert_eq!(names(ModelSort::Intelligence), ["B", "A", "C"]);
        // Speed descending, missing (B) last.
        assert_eq!(names(ModelSort::Speed), ["A", "C", "B"]);
        // Price ascending, missing (C) last.
        assert_eq!(names(ModelSort::Price), ["B", "A", "C"]);
    }

    #[test]
    fn annotate_versions_marks_new_versions() {
        let old = CardPayload::Versions(vec![VersionRow {
            name: "vite".into(),
            version: "6.0.0".into(),
            previous: None,
            changed: false,
            url: String::new(),
        }]);
        let mut rows = vec![
            VersionRow { name: "vite".into(), version: "6.0.1".into(), previous: None, changed: false, url: String::new() },
            VersionRow { name: "react".into(), version: "19.0.0".into(), previous: None, changed: false, url: String::new() },
        ];
        annotate_versions(&mut rows, Some(&old));
        assert_eq!(rows[0].previous.as_deref(), Some("6.0.0"));
        assert!(rows[0].changed);
        assert_eq!(rows[1].previous, None);
        assert!(!rows[1].changed);
    }

    #[test]
    fn age_labels_read_naturally() {
        assert_eq!(age_label(-3), "刚刚");
        assert_eq!(age_label(4), "刚刚");
        assert_eq!(age_label(42), "42 秒前");
        assert_eq!(age_label(125), "2 分钟前");
        assert_eq!(age_label(7300), "2 小时前");
    }
}
