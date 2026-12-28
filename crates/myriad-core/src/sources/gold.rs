//! 2. Gold — international spot XAU/USD and Shanghai Gold Exchange Au99.99.
//!
//! XAU comes from Sina's `hf_XAU` (with a `gold-api.com` price-only fallback);
//! Au99.99 comes from Sina's SGE feed `gds_AU9999`. Both Sina endpoints are
//! GB18030 and require `Referer: https://finance.sina.com.cn`.

use std::sync::Arc;

use serde::Deserialize;

use crate::config::GoldConfig;
use crate::model::{CardPayload, QuoteGroup, QuoteRow, QuotesBoard};
use crate::util::{format_change_pct, format_number, format_signed, parse_num, pct_change};

use super::http::HttpClient;
use super::{Source, SourceError};

const SINA_REFERER: &str = "https://finance.sina.com.cn";
const XAU_URL: &str = "https://hq.sinajs.cn/list=hf_XAU";
const GOLD_API_URL: &str = "https://api.gold-api.com/price/XAU";
const SGE_URL_PREFIX: &str = "https://hq.sinajs.cn/list=";

pub struct GoldSource {
    cfg: GoldConfig,
    http: Arc<HttpClient>,
}

impl GoldSource {
    pub fn new(cfg: &GoldConfig, http: Arc<HttpClient>) -> Self {
        Self { cfg: cfg.clone(), http }
    }

    fn fetch_xau(&self) -> Result<(QuoteRow, Option<String>), SourceError> {
        let sina = (|| -> Result<QuoteRow, SourceError> {
            let bytes = self.http.get_bytes(XAU_URL, &[("Referer", SINA_REFERER)])?;
            let (text, _, _) = encoding_rs::GB18030.decode(&bytes);
            parse_sina_xau(&text, &self.cfg.xau_name)
        })();
        match sina {
            Ok(row) => Ok((row, None)),
            Err(sina_err) => {
                // Fallback: gold-api.com gives a live spot price without a change.
                #[derive(Deserialize)]
                struct GoldApi {
                    price: f64,
                }
                let resp: GoldApi = self
                    .http
                    .get_json(GOLD_API_URL, &[])
                    .map_err(|e| SourceError(format!("新浪 hf_XAU 失败（{sina_err}）；gold-api 失败（{e}）")))?;
                if !(resp.price.is_finite() && resp.price > 0.0) {
                    return Err(SourceError("gold-api 返回无效价格".into()));
                }
                Ok((
                    QuoteRow {
                        symbol: "XAU".into(),
                        name: self.cfg.xau_name.clone(),
                        tag: Some("XAU".into()),
                        price: format_number(resp.price, 2, true),
                        change_text: None,
                        change_pct: None,
                        url: None,
                    },
                    Some(format!("XAU 新浪源不可用，已回退 gold-api（仅价格）：{sina_err}")),
                ))
            }
        }
    }

    fn fetch_sge(&self) -> Result<QuoteRow, SourceError> {
        let url = format!("{SGE_URL_PREFIX}{}", self.cfg.sge_code.trim());
        let bytes = self.http.get_bytes(&url, &[("Referer", SINA_REFERER)])?;
        let (text, _, _) = encoding_rs::GB18030.decode(&bytes);
        parse_sina_gds(&text, &self.cfg.sge_code, &self.cfg.sge_name)
    }
}

impl Source for GoldSource {
    fn fetch(&self) -> Result<CardPayload, SourceError> {
        if !self.cfg.show_xau && !self.cfg.show_sge {
            return Err(SourceError("未勾选任何黄金行情项（请在配置中开启伦敦金或上金所）".into()));
        }
        let mut groups = Vec::new();
        let mut errors = Vec::new();
        let mut notes = Vec::new();

        if self.cfg.show_xau {
            match self.fetch_xau() {
                Ok((row, note)) => {
                    groups.push(QuoteGroup { label: "国际现货".into(), rows: vec![row] });
                    if let Some(n) = note {
                        notes.push(n);
                    }
                }
                Err(e) => errors.push(format!("XAU/USD：{e}")),
            }
        }
        if self.cfg.show_sge {
            match self.fetch_sge() {
                Ok(row) => groups.push(QuoteGroup { label: "上海黄金交易所".into(), rows: vec![row] }),
                Err(e) => errors.push(format!("{}：{e}", self.cfg.sge_name)),
            }
        }

        if groups.is_empty() {
            return Err(SourceError(errors.join("；")));
        }
        let default_note = match (self.cfg.show_xau, self.cfg.show_sge) {
            (true, true) => "来源：新浪财经 · 现货金 / 上金所",
            (true, false) => "来源：新浪财经 · 国际现货金",
            (false, true) => "来源：新浪财经 · 上海黄金交易所",
            (false, false) => "",
        };
        let note = if notes.is_empty() {
            Some(default_note.to_owned())
        } else {
            Some(notes.join(" · "))
        };
        Ok(CardPayload::Quotes(QuotesBoard { groups, note }))
    }
}

/// Pull `var hq_str_<key>="...";` out of a Sina response.
fn sina_value<'a>(text: &'a str, key: &str) -> Option<&'a str> {
    let start_marker = format!("hq_str_{key}=\"");
    let start = text.find(&start_marker)? + start_marker.len();
    let rest = &text[start..];
    let end = rest.find('"')?;
    Some(&rest[..end])
}

/// Sina `hf_XAU`: `price, prev_close, bid, ask, high, low, time, prev_close, open, ...`
pub fn parse_sina_xau(text: &str, display_name: &str) -> Result<QuoteRow, SourceError> {
    let value = sina_value(text, "hf_XAU").ok_or_else(|| SourceError("新浪 hf_XAU 未返回数据".into()))?;
    let f: Vec<&str> = value.split(',').collect();
    let get = |i: usize| f.get(i).map(|s| s.trim()).unwrap_or("");
    let price = parse_num(get(0)).filter(|p| *p > 0.0).ok_or_else(|| SourceError("hf_XAU 价格为空".into()))?;
    let prev = parse_num(get(1)).or_else(|| parse_num(get(7))).filter(|p| *p > 0.0);
    let change_pct = prev.and_then(|b| pct_change(price, b));
    let change_text = match (prev, change_pct) {
        (Some(b), Some(p)) => Some(format!("{} {}", format_signed(price - b, 2), format_change_pct(p))),
        _ => None,
    };
    Ok(QuoteRow {
        symbol: "XAU".into(),
        name: display_name.to_owned(),
        tag: Some("XAU".into()),
        price: format_number(price, 2, true),
        change_text,
        change_pct,
        url: None,
    })
}

fn sge_tag(key: &str) -> String {
    match key.to_ascii_uppercase().as_str() {
        "AU9999" => "Au99.99".into(),
        "AUTD" => "Au(T+D)".into(),
        "AGTD" => "Ag(T+D)".into(),
        "AU100G" => "Au100g".into(),
        _ => key.to_owned(),
    }
}

/// Sina SGE feed: `price, 0, bid, ask, high, low, time, prev_close, open, volume, ..., date, name`
pub fn parse_sina_gds(text: &str, code: &str, display_name: &str) -> Result<QuoteRow, SourceError> {
    let key = code.trim().strip_prefix("gds_").unwrap_or(code.trim());
    let lookup = format!("gds_{key}");
    let value = sina_value(text, &lookup).ok_or_else(|| SourceError(format!("新浪 {lookup} 未返回数据")))?;
    let f: Vec<&str> = value.split(',').collect();
    let get = |i: usize| f.get(i).map(|s| s.trim()).unwrap_or("");
    let price = parse_num(get(0)).filter(|p| *p > 0.0).ok_or_else(|| SourceError(format!("{lookup} 价格为空（休市或代码无效）")))?;
    let prev = parse_num(get(7)).filter(|p| *p > 0.0);
    let change_pct = prev.and_then(|b| pct_change(price, b));
    let change_text = match (prev, change_pct) {
        (Some(b), Some(p)) => Some(format!("{} {}", format_signed(price - b, 2), format_change_pct(p))),
        _ => None,
    };
    let vendor_name = get(13);
    let name = if display_name.trim().is_empty() && !vendor_name.is_empty() {
        vendor_name.to_owned()
    } else {
        display_name.to_owned()
    };
    Ok(QuoteRow {
        symbol: key.to_owned(),
        name,
        tag: Some(sge_tag(key)),
        price: format_number(price, 2, true),
        change_text,
        change_pct,
        url: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const XAU_FIXTURE: &str = include_str!("../../../../tests/fixtures/sina_hf_xau.txt");
    const GDS_FIXTURE: &str = include_str!("../../../../tests/fixtures/sina_gds_au9999.txt");

    #[test]
    fn parses_sina_xau_fixture() {
        let row = parse_sina_xau(XAU_FIXTURE, "伦敦金现货").unwrap();
        assert_eq!(row.symbol, "XAU");
        assert_eq!(row.tag.as_deref(), Some("XAU"));
        assert_eq!(row.price, "3,707.35");
        assert_eq!(row.change_text.as_deref(), Some("+12.70 +0.34%"));
        assert!((row.change_pct.unwrap() - 0.3437).abs() < 0.01);
    }

    #[test]
    fn parses_sina_sge_fixture() {
        let row = parse_sina_gds(GDS_FIXTURE, "gds_AU9999", "上金所 Au99.99").unwrap();
        assert_eq!(row.symbol, "AU9999");
        assert_eq!(row.name, "上金所 Au99.99");
        assert_eq!(row.tag.as_deref(), Some("Au99.99"));
        assert_eq!(row.price, "800.80");
        assert_eq!(row.change_text.as_deref(), Some("+3.33 +0.42%"));
        assert!((row.change_pct.unwrap() - 0.4176).abs() < 0.01);
    }

    #[test]
    fn empty_sina_quotes_are_errors() {
        let empty = r#"var hq_str_gds_AUTD="";"#;
        assert!(parse_sina_gds(empty, "gds_AUTD", "黄金延期").is_err());
        let other = r#"var hq_str_hf_GC="3820.24,1.31";"#;
        assert!(parse_sina_xau(other, "X").is_err());
    }

    #[test]
    fn sge_tag_adapts_to_contract_and_disabled_items_error() {
        assert_eq!(sge_tag("AU9999"), "Au99.99");
        assert_eq!(sge_tag("AUTD"), "Au(T+D)");
        assert_eq!(sge_tag("AGTD"), "Ag(T+D)");
        let mut cfg = GoldConfig::default();
        cfg.show_xau = false;
        cfg.show_sge = false;
        let src = GoldSource::new(&cfg, Arc::new(HttpClient::new()));
        let err = src.fetch().unwrap_err();
        assert!(err.0.contains("未勾选"));
    }
}
