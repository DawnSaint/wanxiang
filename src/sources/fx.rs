//! 4. FX — daily reference rates from Frankfurter (ECB), with open.er-api.com
//! as a fallback when Frankfurter is unreachable or does not know a currency.

use std::sync::Arc;

use serde_json::Value;

use crate::config::FxConfig;
use crate::model::{CardPayload, QuoteGroup, QuoteRow, QuotesBoard};
use crate::util::format_number;

use super::http::HttpClient;
use super::{Source, SourceError};

pub struct FxSource {
    cfg: FxConfig,
    http: Arc<HttpClient>,
}

impl FxSource {
    pub fn new(cfg: &FxConfig, http: Arc<HttpClient>) -> Self {
        Self { cfg: cfg.clone(), http }
    }
}

pub fn currency_name(code: &str) -> &str {
    match code {
        "USD" => "美元",
        "CNY" => "人民币",
        "JPY" => "日元",
        "HKD" => "港币",
        "EUR" => "欧元",
        "GBP" => "英镑",
        "KRW" => "韩元",
        "AUD" => "澳元",
        "CAD" => "加元",
        "CHF" => "瑞士法郎",
        "SGD" => "新加坡元",
        "TWD" => "新台币",
        "NZD" => "新西兰元",
        "SEK" => "瑞典克朗",
        "NOK" => "挪威克朗",
        "INR" => "印度卢比",
        "THB" => "泰铢",
        "MYR" => "马来西亚林吉特",
        _ => code,
    }
}

fn build_rows(base: &str, quotes: &[String], rate_of: impl Fn(&str) -> Option<f64>) -> Vec<QuoteRow> {
    quotes
        .iter()
        .filter_map(|q| {
            let rate = rate_of(q.as_str())?;
            Some(QuoteRow {
                symbol: format!("{base}{q}"),
                name: format!("{} → {}", currency_name(base), currency_name(q)),
                tag: Some(format!("{base}/{q}")),
                price: format_number(rate, 4, false),
                change_text: None,
                change_pct: None,
                url: Some(format!("https://www.google.com/finance/quote/{base}-{q}")),
            })
        })
        .collect()
}

/// Frankfurter: `{"amount":1.0,"base":"USD","date":"2026-12-17","rates":{"CNY":6.7051,...}}`
pub fn parse_frankfurter(body: &str, base: &str, quotes: &[String]) -> Result<(Vec<QuoteRow>, String), SourceError> {
    let v: Value = serde_json::from_str(body).map_err(|e| SourceError(format!("Frankfurter JSON 解析失败: {e}")))?;
    let rates = v.get("rates").and_then(Value::as_object).ok_or_else(|| SourceError("Frankfurter 缺少 rates".into()))?;
    let date = v.get("date").and_then(Value::as_str).unwrap_or("").to_owned();
    let rows = build_rows(base, quotes, |q| rates.get(q).and_then(Value::as_f64));
    Ok((rows, date))
}

/// open.er-api.com: `{"result":"success","time_last_update_utc":"...","rates":{"CNY":7.05,...}}`
pub fn parse_er_api(body: &str, base: &str, quotes: &[String]) -> Result<(Vec<QuoteRow>, String), SourceError> {
    let v: Value = serde_json::from_str(body).map_err(|e| SourceError(format!("open.er-api JSON 解析失败: {e}")))?;
    if v.get("result").and_then(Value::as_str) != Some("success") {
        let err = v.get("error-type").and_then(Value::as_str).unwrap_or("未知错误");
        return Err(SourceError(format!("open.er-api 返回错误: {err}")));
    }
    let rates = v.get("rates").and_then(Value::as_object).ok_or_else(|| SourceError("open.er-api 缺少 rates".into()))?;
    let updated = v.get("time_last_update_utc").and_then(Value::as_str).unwrap_or("").to_owned();
    let rows = build_rows(base, quotes, |q| rates.get(q).and_then(Value::as_f64));
    Ok((rows, updated))
}

impl FxSource {
    fn fetch_frankfurter(&self) -> Result<(Vec<QuoteRow>, String), SourceError> {
        let url = format!("https://api.frankfurter.app/latest?from={}&to={}", self.cfg.base, self.cfg.quotes.join(","));
        let body = self.http.get_text(&url, &[])?;
        let (rows, date) = parse_frankfurter(&body, &self.cfg.base, &self.cfg.quotes)?;
        if rows.is_empty() {
            return Err(SourceError("Frankfurter 未返回所请求的货币".into()));
        }
        Ok((rows, format!("来源：Frankfurter（ECB 参考汇率）· {date}")))
    }

    fn fetch_er_api(&self) -> Result<(Vec<QuoteRow>, String), SourceError> {
        let url = format!("https://open.er-api.com/v6/latest/{}", self.cfg.base);
        let body = self.http.get_text(&url, &[])?;
        let (rows, updated) = parse_er_api(&body, &self.cfg.base, &self.cfg.quotes)?;
        if rows.is_empty() {
            return Err(SourceError("open.er-api 未返回所请求的货币".into()));
        }
        Ok((rows, format!("来源：open.er-api.com · {updated}")))
    }
}

impl Source for FxSource {
    fn fetch(&self) -> Result<CardPayload, SourceError> {
        let (rows, note, used_fallback) = match self.fetch_frankfurter() {
            Ok((rows, note)) => (rows, note, false),
            Err(primary_err) => match self.fetch_er_api() {
                Ok((rows, note)) => (rows, format!("Frankfurter 不可用，已回退 open.er-api · {note}"), true),
                Err(fallback_err) => {
                    return Err(SourceError(format!("Frankfurter：{primary_err}；open.er-api：{fallback_err}")));
                }
            },
        };
        let _ = used_fallback;
        Ok(CardPayload::Quotes(QuotesBoard {
            groups: vec![QuoteGroup { label: format!("基准 {}", self.cfg.base), rows }],
            note: Some(note),
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FRANKFURTER: &str = r#"{"amount":1.0,"base":"USD","date":"2026-12-17","rates":{"CNY":6.7051,"EUR":0.93362,"HKD":7.8334,"JPY":161.19}}"#;
    const ER_API: &str = r#"{"result":"success","provider":"https://www.exchangerate-api.com","time_last_update_utc":"Thu, 18 Dec 2026 00:02:31 +0000","base_code":"USD","rates":{"USD":1,"CNY":7.0512,"JPY":161.5,"HKD":7.84,"EUR":0.93}}"#;

    fn quotes() -> Vec<String> {
        ["CNY", "JPY", "HKD", "EUR"].map(String::from).to_vec()
    }

    #[test]
    fn parses_frankfurter_fixture() {
        let (rows, date) = parse_frankfurter(FRANKFURTER, "USD", &quotes()).unwrap();
        assert_eq!(date, "2026-12-17");
        assert_eq!(rows.len(), 4);
        assert_eq!(rows[0].symbol, "USDCNY");
        assert_eq!(rows[0].tag.as_deref(), Some("USD/CNY"));
        assert_eq!(rows[0].name, "美元 → 人民币");
        assert_eq!(rows[0].price, "6.7051");
        assert_eq!(rows[1].price, "161.1900");
        assert_eq!(rows[1].name, "美元 → 日元");
        assert_eq!(rows[0].url.as_deref(), Some("https://www.google.com/finance/quote/USD-CNY"));
        assert_eq!(rows[0].change_pct, None);
    }

    #[test]
    fn parses_er_api_fixture_and_skips_unknown_quotes() {
        let mut q = quotes();
        q.push("ZZZ".into());
        let (rows, updated) = parse_er_api(ER_API, "USD", &q).unwrap();
        assert_eq!(rows.len(), 4, "unknown currency is skipped");
        assert_eq!(rows[0].price, "7.0512");
        assert!(updated.contains("Dec 2026"));
    }

    #[test]
    fn er_api_error_payload_is_rejected() {
        let body = r#"{"result":"error","error-type":"unsupported-code"}"#;
        assert!(parse_er_api(body, "USD", &quotes()).is_err());
    }
}
