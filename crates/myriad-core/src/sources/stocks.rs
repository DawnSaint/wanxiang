//! 1. Stocks (A-share / HK / US) — Tencent quote endpoint `qt.gtimg.cn`.
//!
//! One batched GET returns GBK-encoded `v_<code>="f0~f1~...";` lines. The same
//! field layout (name, price, previous close, change, change %) works for
//! `sh`/`sz`/`bj`, `hk` and `us` codes.

use std::sync::Arc;

use crate::config::StocksConfig;
use crate::model::{CardPayload, QuoteGroup, QuoteRow, QuotesBoard};
use crate::util::{format_change_pct, format_number, format_signed, parse_num, pct_change};

use super::http::HttpClient;
use super::{Source, SourceError};

const ENDPOINT: &str = "https://qt.gtimg.cn/q=";

pub struct StocksSource {
    cfg: StocksConfig,
    http: Arc<HttpClient>,
}

impl StocksSource {
    pub fn new(cfg: &StocksConfig, http: Arc<HttpClient>) -> Self {
        Self { cfg: cfg.clone(), http }
    }
}

impl Source for StocksSource {
    fn fetch(&self) -> Result<CardPayload, SourceError> {
        let normalized: Vec<String> =
            self.cfg.symbols.iter().map(|s| s.trim()).filter(|s| !s.is_empty()).map(normalize_symbol).collect();
        let symbols: Vec<&str> = normalized.iter().map(String::as_str).collect();
        if symbols.is_empty() {
            return Err(SourceError("未配置股票代码".into()));
        }
        let url = format!("{ENDPOINT}{}", symbols.join(","));
        let bytes = self.http.get_bytes(&url, &[("Referer", "https://gu.qq.com/")])?;
        let (text, _, _) = encoding_rs::GBK.decode(&bytes);
        let mut rows = parse_tencent(&text, &symbols);
        if rows.is_empty() {
            return Err(SourceError("腾讯行情未返回任何有效报价".into()));
        }
        let missing: Vec<&str> =
            symbols.iter().copied().filter(|s| !rows.iter().any(|r| r.symbol == symbol_code(s))).collect();
        let note = if missing.is_empty() {
            Some("来源：腾讯行情 · 交易时段内每 20 秒轮询".to_owned())
        } else {
            Some(format!("未返回：{}", missing.join("、")))
        };
        rows.shrink_to_fit();
        Ok(CardPayload::Quotes(QuotesBoard {
            groups: vec![QuoteGroup { label: "自选行情".into(), rows }],
            note,
        }))
    }
}

/// Well-known HK index codes that Tencent serves under the `hk` prefix.
const HK_INDICES: &[&str] = &["HSI", "HSTECH", "HSCEI", "HSCCI", "HSMBI", "HSMOGI", "HSMPI"];

fn has_market_prefix(lower: &str) -> bool {
    ["sh", "sz", "bj", "hk", "us"].iter().any(|p| {
        lower.strip_prefix(p).is_some_and(|rest| !rest.is_empty() && rest.chars().all(|c| c.is_ascii_alphanumeric() || c == '.'))
    }) && !HK_INDICES.iter().any(|i| i.eq_ignore_ascii_case(lower))
}

/// Turn user input into a Tencent quote code, guessing the market when the
/// prefix is omitted: `HSTECH` → `hkHSTECH`, `00700`/`700` → `hk00700`,
/// `600519` → `sh600519`, `300750` → `sz300750`, `NVDA` → `usNVDA`.
pub fn normalize_symbol(raw: &str) -> String {
    let s = raw.trim();
    let lower = s.to_ascii_lowercase();
    if lower.is_empty() {
        return String::new();
    }
    if HK_INDICES.iter().any(|i| i.eq_ignore_ascii_case(s)) {
        return format!("hk{}", s.to_ascii_uppercase());
    }
    if has_market_prefix(&lower) {
        // Canonicalise: lower-case prefix, upper-case letters for hk/us tickers.
        let (prefix, rest) = lower.split_at(2);
        return match prefix {
            "hk" | "us" => format!("{prefix}{}", rest.to_ascii_uppercase()),
            _ => lower,
        };
    }
    if s.chars().all(|c| c.is_ascii_digit()) {
        return match s.len() {
            6 => {
                let market = if s.starts_with("92") || s.starts_with('4') || s.starts_with('8') {
                    "bj"
                } else if s.starts_with('5') || s.starts_with('6') || s.starts_with('9') {
                    "sh"
                } else {
                    "sz"
                };
                format!("{market}{s}")
            }
            1..=5 => format!("hk{s:0>5}"),
            _ => s.to_owned(),
        };
    }
    if s.chars().all(|c| c.is_ascii_alphanumeric() || c == '.') {
        return format!("us{}", s.to_ascii_uppercase());
    }
    s.to_owned()
}

/// Strip the market prefix from a Tencent code (`sh600519` → `600519`).
fn symbol_code(code: &str) -> String {
    let c = code.trim().to_ascii_lowercase();
    let stripped = c.strip_prefix("sh").or_else(|| c.strip_prefix("sz")).or_else(|| c.strip_prefix("bj")).or_else(|| c.strip_prefix("hk")).or_else(|| c.strip_prefix("us"));
    stripped.unwrap_or(&c).to_uppercase()
}

fn market_tag(code: &str) -> &'static str {
    let c = code.trim().to_ascii_lowercase();
    if c.starts_with("us") {
        "美股"
    } else if c.starts_with("hk") {
        if c[2..].starts_with(|ch: char| ch.is_ascii_alphabetic()) { "指数" } else { "港股" }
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
        "行情"
    }
}

/// Parse the raw GBK-decoded Tencent response, preserving the configured order.
pub fn parse_tencent(text: &str, wanted: &[&str]) -> Vec<QuoteRow> {
    // key (lower-case code) -> fields
    let mut parsed: Vec<(String, Vec<&str>)> = Vec::new();
    for line in text.split(';') {
        let line = line.trim();
        let Some(rest) = line.strip_prefix("v_") else { continue };
        let Some((key, value)) = rest.split_once('=') else { continue };
        let value = value.trim().trim_matches('"');
        if value.is_empty() {
            continue;
        }
        let fields: Vec<&str> = value.split('~').collect();
        if fields.len() < 5 {
            continue;
        }
        parsed.push((key.trim().to_ascii_lowercase(), fields));
    }

    let mut rows = Vec::new();
    for raw in wanted {
        let code = raw.trim();
        let key = code.to_ascii_lowercase();
        let Some((_, f)) = parsed.iter().find(|(k, _)| *k == key) else { continue };
        let get = |i: usize| f.get(i).map(|s| s.trim()).unwrap_or("");
        let name = get(1);
        let name = if name.is_empty() { code } else { name };
        let price = parse_num(get(3));
        let prev_close = parse_num(get(4));
        // Prefer the vendor's change / change % (fields 31/32); compute if absent.
        let mut change = parse_num(get(31));
        let mut change_pct = parse_num(get(32));
        if change.is_none() {
            change = match (price, prev_close) {
                (Some(p), Some(b)) => Some(p - b),
                _ => None,
            };
        }
        if change_pct.is_none() {
            change_pct = match (price, prev_close) {
                (Some(p), Some(b)) => pct_change(p, b),
                _ => None,
            };
        }
        let price_text = match price {
            Some(p) if p > 0.0 => format_number(p, 2, true),
            _ => match prev_close {
                Some(b) if b > 0.0 => format_number(b, 2, true),
                _ => "--".to_owned(),
            },
        };
        let paused = price.map(|p| p <= 0.0).unwrap_or(true);
        let change_text = match (paused, change, change_pct) {
            (true, _, _) => Some("停牌/无成交".to_owned()),
            (false, Some(c), Some(p)) => Some(format!("{} {}", format_signed(c, 2), format_change_pct(p))),
            (false, None, Some(p)) => Some(format_change_pct(p)),
            _ => None,
        };
        rows.push(QuoteRow {
            symbol: symbol_code(code),
            name: name.to_owned(),
            tag: Some(market_tag(code).to_owned()),
            price: price_text,
            change_text,
            change_pct: if paused { None } else { change_pct },
            url: Some(format!("https://gu.qq.com/{key}/gp")),
        });
    }
    rows
}

#[cfg(test)]
mod tests {
    use super::*;

    const FIXTURE_GBK: &[u8] = include_bytes!("../../../../tests/fixtures/tencent_gbk.txt");

    #[test]
    fn parses_gbk_fixture_in_requested_order() {
        let (text, _, had_errors) = encoding_rs::GBK.decode(FIXTURE_GBK);
        assert!(!had_errors);
        let wanted = ["sh600519", "hk00700", "usAAPL", "sh000001", "sz999999"];
        let rows = parse_tencent(&text, &wanted);
        assert_eq!(rows.len(), 4, "missing symbol is skipped");

        let moutai = &rows[0];
        assert_eq!(moutai.symbol, "600519");
        assert_eq!(moutai.name, "贵州茅台");
        assert_eq!(moutai.tag.as_deref(), Some("沪A"));
        assert_eq!(moutai.price, "1,498.12");
        assert_eq!(moutai.change_text.as_deref(), Some("+11.72 +0.79%"));
        assert!((moutai.change_pct.unwrap() - 0.79).abs() < 1e-9);
        assert_eq!(moutai.url.as_deref(), Some("https://gu.qq.com/sh600519/gp"));

        let tencent = &rows[1];
        assert_eq!(tencent.name, "腾讯控股");
        assert_eq!(tencent.tag.as_deref(), Some("港股"));

        let apple = &rows[2];
        assert_eq!(apple.tag.as_deref(), Some("美股"));
        assert_eq!(apple.symbol, "AAPL");

        let index = &rows[3];
        assert_eq!(index.tag.as_deref(), Some("指数"));
        assert_eq!(index.name, "上证指数");
    }

    #[test]
    fn computes_change_when_vendor_fields_are_absent() {
        let text = r#"v_sz000001="51~平安银行~000001~12.20~11.90~11.95~100~0~0";"#;
        let rows = parse_tencent(text, &["sz000001"]);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].price, "12.20");
        let text = rows[0].change_text.as_deref().unwrap();
        assert!(text.starts_with("+0.30 +2.52%"), "{text}");
        assert_eq!(rows[0].tag.as_deref(), Some("深A"));
    }

    #[test]
    fn normalizes_bare_codes() {
        assert_eq!(normalize_symbol("HSTECH"), "hkHSTECH");
        assert_eq!(normalize_symbol("hstech"), "hkHSTECH");
        assert_eq!(normalize_symbol("hkHSTECH"), "hkHSTECH");
        assert_eq!(normalize_symbol("HSI"), "hkHSI");
        assert_eq!(normalize_symbol("700"), "hk00700");
        assert_eq!(normalize_symbol("600519"), "sh600519");
        assert_eq!(normalize_symbol("300750"), "sz300750");
        assert_eq!(normalize_symbol("NVDA"), "usNVDA");
        assert_eq!(normalize_symbol("usnvda"), "usNVDA");
        assert_eq!(normalize_symbol("sh000001"), "sh000001");
        assert_eq!(market_tag("hkHSTECH"), "指数");
        assert_eq!(market_tag("hk00700"), "港股");
    }

    #[test]
    fn suspended_or_empty_quote_is_marked() {
        let text = r#"v_sh600000="1~浦发银行~600000~0.00~10.50~0~0";"#;
        let rows = parse_tencent(text, &["sh600000"]);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].price, "10.50");
        assert_eq!(rows[0].change_text.as_deref(), Some("停牌/无成交"));
        assert_eq!(rows[0].change_pct, None);
    }
}
