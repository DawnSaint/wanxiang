//! 3. China mutual funds — intraday estimates from `fundgz.1234567.com.cn`.
//!
//! A healthy response is JSONP: `jsonpgz({"fundcode":"161725", ...});`. When
//! the estimate host is blocked or a fund is not covered, each fund falls back
//! independently to Eastmoney's official NAV history (`api.fund.eastmoney.com`).

use std::sync::Arc;

use serde::Deserialize;

use crate::config::FundsConfig;
use crate::model::{CardPayload, FundRow, FundsBoard, now_ms};
use crate::util::{format_number, parse_num};

use super::http::HttpClient;
use super::{Source, SourceError};

const REFERER_FUND: &str = "https://fund.eastmoney.com/";
const REFERER_F10: &str = "https://fundf10.eastmoney.com/";

pub struct FundsSource {
    cfg: FundsConfig,
    http: Arc<HttpClient>,
}

impl FundsSource {
    pub fn new(cfg: &FundsConfig, http: Arc<HttpClient>) -> Self {
        Self { cfg: cfg.clone(), http }
    }

    fn fetch_estimate(&self, code: &str) -> Result<FundRow, SourceError> {
        let url = format!("https://fundgz.1234567.com.cn/js/{code}.js?rt={}", now_ms());
        let text = self.http.get_text(&url, &[("Referer", REFERER_FUND)])?;
        parse_fundgz(&text, code)
    }

    fn fetch_nav(&self, code: &str) -> Result<FundRow, SourceError> {
        let url = format!("https://api.fund.eastmoney.com/f10/lsjz?fundCode={code}&pageIndex=1&pageSize=1");
        let text = self.http.get_text(&url, &[("Referer", REFERER_F10)])?;
        parse_nav_fallback(&text, code)
    }
}

impl Source for FundsSource {
    fn fetch(&self) -> Result<CardPayload, SourceError> {
        let mut rows = Vec::new();
        let mut failed = Vec::new();
        let mut used_fallback = false;
        for item in &self.cfg.watch {
            let code = item.code.trim();
            if code.is_empty() {
                continue;
            }
            let (row, estimated) = match self.fetch_estimate(code) {
                Ok(mut row) => {
                    if !item.name.trim().is_empty() {
                        row.name = item.name.trim().to_owned();
                    }
                    (row, true)
                }
                Err(_) => match self.fetch_nav(code) {
                    Ok(mut row) => {
                        if !item.name.trim().is_empty() {
                            row.name = item.name.trim().to_owned();
                        }
                        (row, false)
                    }
                    Err(e) => {
                        failed.push(format!("{code}: {e}"));
                        continue;
                    }
                },
            };
            if !estimated {
                used_fallback = true;
            }
            rows.push(row);
        }
        if rows.is_empty() {
            return Err(SourceError(if failed.is_empty() {
                "未配置基金代码".into()
            } else {
                failed.join("；")
            }));
        }
        let mut notes = Vec::new();
        if used_fallback {
            notes.push("估值接口不可用，已回退官方净值（T-1）".to_owned());
        } else {
            notes.push("来源：天天基金 · 盘中估值".to_owned());
        }
        if !failed.is_empty() {
            notes.push(format!("部分失败：{}", failed.join("；")));
        }
        Ok(CardPayload::Funds(FundsBoard { rows, note: Some(notes.join(" · ")) }))
    }
}

#[derive(Deserialize)]
struct FundGz {
    #[serde(default)]
    fundcode: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    jzrq: String,
    #[serde(default)]
    dwjz: String,
    #[serde(default)]
    gsz: String,
    #[serde(default)]
    gszzl: String,
    #[serde(default)]
    gztime: String,
}

/// Strip the `jsonpgz(...)` wrapper and return the JSON object text.
pub fn strip_jsonp(body: &str) -> Option<&str> {
    let t = body.trim();
    let inner = t.strip_prefix("jsonpgz(")?.strip_suffix(");").or_else(|| t.strip_prefix("jsonpgz(")?.strip_suffix(')'))?;
    Some(inner.trim())
}

fn short_date(s: &str) -> String {
    let t = s.trim();
    // "2026-12-18 15:00" -> "12-18 15:00"; "2026-12-17" -> "12-17"
    if t.len() >= 16 && t.as_bytes()[4] == b'-' {
        t[5..16].to_owned()
    } else if t.len() >= 10 && t.as_bytes()[4] == b'-' {
        t[5..10].to_owned()
    } else {
        t.to_owned()
    }
}

pub fn parse_fundgz(body: &str, requested_code: &str) -> Result<FundRow, SourceError> {
    let json = strip_jsonp(body).ok_or_else(|| SourceError("估值接口返回的不是 jsonpgz JSONP（可能被限流或代码不存在）".into()))?;
    let gz: FundGz = serde_json::from_str(json).map_err(|e| SourceError(format!("估值 JSON 解析失败: {e}")))?;
    let code = if gz.fundcode.trim().is_empty() { requested_code } else { gz.fundcode.trim() };
    let estimate = parse_num(&gz.gsz).filter(|v| *v > 0.0);
    let nav = parse_num(&gz.dwjz).filter(|v| *v > 0.0);
    let value = estimate.or(nav).ok_or_else(|| SourceError("估值与净值均为空".into()))?;
    let change_pct = parse_num(&gz.gszzl).filter(|_| estimate.is_some());
    let estimated = estimate.is_some();
    let detail = if estimated {
        format!("{code} · 估值 {} · 净值 {}", short_date(&gz.gztime), format_number(nav.unwrap_or(value), 4, false))
    } else {
        format!("{code} · 净值日 {}", short_date(&gz.jzrq))
    };
    Ok(FundRow {
        code: code.to_owned(),
        name: if gz.name.trim().is_empty() { code.to_owned() } else { gz.name.trim().to_owned() },
        value_text: format_number(value, 4, false),
        change_pct,
        detail,
        estimated,
        url: format!("https://fund.eastmoney.com/{code}.html"),
    })
}

#[derive(Deserialize)]
struct NavResp {
    #[serde(rename = "Data", default)]
    data: Option<NavData>,
    #[serde(rename = "ErrCode", default)]
    err_code: i64,
}

#[derive(Deserialize, Default)]
struct NavData {
    #[serde(rename = "LSJZList", default)]
    list: Vec<NavItem>,
}

#[derive(Deserialize)]
struct NavItem {
    #[serde(rename = "FSRQ", default)]
    date: String,
    #[serde(rename = "DWJZ", default)]
    nav: String,
    #[serde(rename = "JZZZL", default)]
    pct: String,
}

/// Official NAV fallback: latest published NAV and its daily change.
pub fn parse_nav_fallback(body: &str, requested_code: &str) -> Result<FundRow, SourceError> {
    let resp: NavResp = serde_json::from_str(body.trim()).map_err(|e| SourceError(format!("净值接口解析失败: {e}")))?;
    if resp.err_code != 0 && resp.data.is_none() {
        return Err(SourceError(format!("净值接口错误码 {}", resp.err_code)));
    }
    let item = resp
        .data
        .and_then(|d| d.list.into_iter().next())
        .ok_or_else(|| SourceError("净值列表为空".into()))?;
    let nav = parse_num(&item.nav).filter(|v| *v > 0.0).ok_or_else(|| SourceError("净值为空".into()))?;
    let change_pct = parse_num(&item.pct);
    Ok(FundRow {
        code: requested_code.to_owned(),
        name: requested_code.to_owned(),
        value_text: format_number(nav, 4, false),
        change_pct,
        detail: format!("{requested_code} · 净值日 {}", short_date(&item.date)),
        estimated: false,
        url: format!("https://fund.eastmoney.com/{requested_code}.html"),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const GZ_FIXTURE: &str = include_str!("../../../../tests/fixtures/fundgz_161725.txt");
    const NAV_FIXTURE: &str = include_str!("../../../../tests/fixtures/fund_nav_161725.json");
    const HTML_404: &str = "<!doctype html><html><title>页面未找到</title></html>";

    #[test]
    fn parses_fundgz_jsonp_fixture() {
        let row = parse_fundgz(GZ_FIXTURE, "161725").unwrap();
        assert_eq!(row.code, "161725");
        assert_eq!(row.name, "招商中证白酒指数(LOF)A");
        assert_eq!(row.value_text, "0.7280");
        assert_eq!(row.change_pct, Some(0.64));
        assert!(row.estimated);
        assert_eq!(row.detail, "161725 · 估值 12-18 15:00 · 净值 0.7234");
        assert_eq!(row.url, "https://fund.eastmoney.com/161725.html");
    }

    #[test]
    fn html_error_page_is_rejected() {
        assert!(parse_fundgz(HTML_404, "161725").is_err());
        assert!(strip_jsonp("jsonpgz();").is_some());
        assert!(strip_jsonp("alert(1)").is_none());
    }

    #[test]
    fn parses_official_nav_fallback_fixture() {
        let row = parse_nav_fallback(NAV_FIXTURE, "161725").unwrap();
        assert_eq!(row.code, "161725");
        assert_eq!(row.value_text, "0.6102");
        assert_eq!(row.change_pct, Some(-0.59));
        assert!(!row.estimated);
        assert_eq!(row.detail, "161725 · 净值日 12-17");
    }

    #[test]
    fn nav_fallback_reports_api_errors() {
        let body = r#"{"Datas":null,"ErrCode":61136403,"Success":false}"#;
        assert!(parse_nav_fallback(body, "161725").is_err());
    }
}
