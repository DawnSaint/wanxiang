//! 8. Artificial Analysis — free language-model leaderboard.
//!
//! `GET https://artificialanalysis.ai/api/v2/language/models/free` with the
//! `x-api-key` header, following `pagination.has_more` across all pages. The
//! response schema is richer than the three numbers the card needs, so
//! extraction is tolerant: known field aliases are searched at the top level
//! first and then in nested objects, and missing blended prices fall back to
//! the 3:1 input/output calculation. Sorting happens locally in the UI; the
//! engine keeps a 6-hour disk cache so the rate-limited endpoint is only
//! touched when that cache is stale.

use std::collections::HashSet;
use std::sync::Arc;

use serde_json::Value;

use crate::config::AaConfig;
use crate::model::{CardPayload, ModelBoard, ModelRow};

use super::http::HttpClient;
use super::{Source, SourceError};

const INTEL_KEYS: &[&str] = &[
    "artificial_analysis_intelligence_index",
    "intelligence_index",
    "aa_intelligence_index",
    "intelligence",
];
const SPEED_KEYS: &[&str] = &[
    "mean_output_tokens_per_second",
    "median_output_tokens_per_second",
    "output_tokens_per_second",
    "mean_output_speed",
    "median_output_speed",
    "tokens_per_second",
    "speed",
];
const PRICE_KEYS: &[&str] = &[
    "price_1m_blended_3_to_1",
    "price_1m_blended",
    "blended_price",
    "price_per_1m",
    "price_1m",
    "price",
];
const INPUT_PRICE_KEYS: &[&str] = &[
    "price_1m_input_tokens",
    "input_price_1m",
    "price_input_1m",
];
const OUTPUT_PRICE_KEYS: &[&str] = &[
    "price_1m_output_tokens",
    "output_price_1m",
    "price_output_1m",
];
const MAX_PAGES: usize = 50;

pub struct AaSource {
    cfg: AaConfig,
    http: Arc<HttpClient>,
    api_key: Option<String>,
}

impl AaSource {
    pub fn new(cfg: &AaConfig, http: Arc<HttpClient>) -> Self {
        let key = if !cfg.api_key.trim().is_empty() {
            Some(cfg.api_key.trim().to_owned())
        } else {
            std::env::var(cfg.api_key_env.trim()).ok().map(|k| k.trim().to_owned()).filter(|k| !k.is_empty())
        };
        Self { cfg: cfg.clone(), http, api_key: key }
    }
}

impl Source for AaSource {
    fn fetch(&self) -> Result<CardPayload, SourceError> {
        let Some(key) = self.api_key.as_deref() else {
            return Err(SourceError(format!(
                "未配置 API Key：请设置环境变量 {}（或 sources.toml 的 aa.api_key）后重试",
                self.cfg.api_key_env
            )));
        };
        let rows = fetch_all_pages(&self.cfg.base_url, |url| {
            self.http
                .get_text(url, &[("x-api-key", key), ("Accept", "application/json")])
                .map_err(|e| {
                    let msg = e.0;
                    if msg.starts_with("HTTP 401") || msg.starts_with("HTTP 403") {
                        SourceError(format!("API Key 被拒绝（{msg}）；请检查 {}", self.cfg.api_key_env))
                    } else if msg.starts_with("HTTP 429") {
                        SourceError(format!("请求过于频繁（{msg}）；将使用本地缓存"))
                    } else {
                        SourceError(msg)
                    }
                })
        })?;
        let hours = (self.cfg.cache_ttl_secs / 3600).max(1);
        Ok(CardPayload::Models(ModelBoard {
            note: Some(format!("{} 个模型 · 本地排序 · 缓存 {hours} 小时", rows.len())),
            rows,
        }))
    }
}

#[derive(Debug, Default, PartialEq, Eq)]
struct PageInfo {
    page: Option<u64>,
    total_pages: Option<u64>,
    has_more: Option<bool>,
}

impl PageInfo {
    fn next_page(&self, current_page: u64) -> Option<u64> {
        let base = self.page.unwrap_or(current_page);
        match self.has_more {
            Some(true) => Some(base + 1),
            Some(false) => None,
            None => match (self.page, self.total_pages) {
                (Some(p), Some(total)) if p < total => Some(p + 1),
                _ => None,
            },
        }
    }
}

struct ParsedPage {
    items: Vec<(Option<String>, ModelRow)>,
    page_info: PageInfo,
}

fn parse_page_info(root: &Value) -> PageInfo {
    let pagination = root
        .get("pagination")
        .or_else(|| root.get("meta").and_then(|m| m.get("pagination")))
        .and_then(Value::as_object);
    let Some(p) = pagination else {
        return PageInfo::default();
    };
    PageInfo {
        page: p.get("page").and_then(Value::as_u64),
        total_pages: p.get("total_pages").and_then(Value::as_u64),
        has_more: p.get("has_more").and_then(Value::as_bool),
    }
}

fn with_page_param(base_url: &str, page: u64) -> String {
    let (without_frag, frag) = match base_url.split_once('#') {
        Some((before, f)) => (before, Some(f)),
        None => (base_url, None),
    };
    let page_param = format!("page={page}");
    let mut out = match without_frag.split_once('?') {
        Some((path, query)) => {
            let mut params: Vec<&str> = query
                .split('&')
                .filter(|seg| !seg.is_empty() && !seg.starts_with("page=") && *seg != "page")
                .collect();
            params.push(&page_param);
            format!("{path}?{}", params.join("&"))
        }
        None => format!("{without_frag}?{page_param}"),
    };
    if let Some(f) = frag {
        out.push('#');
        out.push_str(f);
    }
    out
}

/// Locate the model array in the various envelope shapes the API might use.
fn model_array(root: &Value) -> Option<&Vec<Value>> {
    if let Some(arr) = root.as_array() {
        return Some(arr);
    }
    let obj = root.as_object()?;
    for key in ["data", "models", "results", "items"] {
        match obj.get(key) {
            Some(Value::Array(arr)) => return Some(arr),
            Some(Value::Object(inner)) => {
                for nested in ["models", "data", "results", "items"] {
                    if let Some(Value::Array(arr)) = inner.get(nested) {
                        return Some(arr);
                    }
                }
            }
            _ => {}
        }
    }
    None
}

fn as_number(v: &Value) -> Option<f64> {
    v.as_f64().or_else(|| v.as_str().and_then(|s| s.trim().replace('%', "").parse::<f64>().ok())).filter(|n| n.is_finite())
}

fn find_key_number(v: &Value, key: &str, depth: usize) -> Option<f64> {
    if depth > 5 {
        return None;
    }
    match v {
        Value::Object(map) => {
            if let Some(n) = map.get(key).and_then(as_number) {
                return Some(n);
            }
            for child in map.values() {
                if let Some(n) = find_key_number(child, key, depth + 1) {
                    return Some(n);
                }
            }
            None
        }
        Value::Array(arr) => arr.iter().find_map(|child| find_key_number(child, key, depth + 1)),
        _ => None,
    }
}

fn find_number(v: &Value, keys: &[&str]) -> Option<f64> {
    keys.iter().find_map(|k| find_key_number(v, k, 0))
}

/// Prefer a direct blended price when present; otherwise compute AA's standard
/// 3:1 input/output blended price per 1M tokens.
fn find_price(item: &Value) -> Option<f64> {
    if let Some(blended) = find_number(item, PRICE_KEYS) {
        return Some(blended);
    }
    let input = find_number(item, INPUT_PRICE_KEYS)?;
    let output = find_number(item, OUTPUT_PRICE_KEYS)?;
    Some((3.0 * input + output) / 4.0)
}

fn creator_name(v: &Value) -> Option<String> {
    for key in ["model_creator", "creator", "provider", "organization", "org", "publisher", "company"] {
        match v.get(key) {
            Some(Value::String(s)) if !s.trim().is_empty() => return Some(s.trim().to_owned()),
            Some(Value::Object(o)) => {
                for nested in ["name", "title", "slug", "id"] {
                    if let Some(s) = o.get(nested).and_then(Value::as_str).filter(|s| !s.trim().is_empty()) {
                        return Some(s.trim().to_owned());
                    }
                }
            }
            _ => {}
        }
    }
    None
}

fn model_url(v: &Value, slug: &str) -> Option<String> {
    for key in ["url", "web_url", "link"] {
        if let Some(u) = v.get(key).and_then(Value::as_str).filter(|u| u.starts_with("http")) {
            return Some(u.to_owned());
        }
    }
    let id = v.get("slug").and_then(Value::as_str).filter(|s| !s.is_empty()).unwrap_or(slug);
    if id.is_empty() {
        None
    } else {
        Some(format!("https://artificialanalysis.ai/models/{id}"))
    }
}

fn parse_aa_page(body: &str) -> Result<ParsedPage, SourceError> {
    let root: Value = serde_json::from_str(body).map_err(|e| SourceError(format!("AA JSON 解析失败: {e}")))?;
    let arr = model_array(&root).ok_or_else(|| SourceError("AA 响应中找不到模型列表".into()))?;
    let page_info = parse_page_info(&root);
    let mut items = Vec::with_capacity(arr.len());
    for item in arr {
        if !item.is_object() {
            continue;
        }
        let name = ["name", "model_name", "title", "slug", "id"]
            .iter()
            .find_map(|k| item.get(*k).and_then(Value::as_str))
            .map(str::trim)
            .filter(|s| !s.is_empty());
        let Some(name) = name else { continue };
        let id = item
            .get("id")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned);
        let slug = item.get("slug").and_then(Value::as_str).unwrap_or("").to_owned();
        items.push((
            id,
            ModelRow {
                name: name.to_owned(),
                creator: creator_name(item).unwrap_or_else(|| "—".into()),
                url: model_url(item, &slug),
                intelligence: find_number(item, INTEL_KEYS),
                speed: find_number(item, SPEED_KEYS),
                price: find_price(item),
            },
        ));
    }
    Ok(ParsedPage { items, page_info })
}

fn fetch_all_pages<F>(base_url: &str, mut get_page: F) -> Result<Vec<ModelRow>, SourceError>
where
    F: FnMut(&str) -> Result<String, SourceError>,
{
    let mut rows = Vec::new();
    let mut seen_ids = HashSet::new();
    let mut current_page = 1u64;

    for step in 0..MAX_PAGES {
        let url = if step == 0 {
            base_url.to_owned()
        } else {
            with_page_param(base_url, current_page)
        };
        let body = get_page(&url)?;
        let parsed = parse_aa_page(&body)?;
        let before = rows.len();
        for (id, row) in parsed.items {
            if let Some(id) = id {
                if !seen_ids.insert(id) {
                    continue;
                }
            }
            rows.push(row);
        }
        let added = rows.len() - before;
        let Some(next_page) = parsed.page_info.next_page(current_page) else {
            break;
        };
        if next_page <= current_page || added == 0 {
            break;
        }
        current_page = next_page;
    }

    if rows.is_empty() {
        return Err(SourceError("AA 响应中没有可识别的模型条目".into()));
    }
    Ok(rows)
}

/// Extract model rows from a single AA free endpoint response. Every row keeps
/// the three comparable metrics; missing metrics stay `None` and sort last.
pub fn parse_aa_models(body: &str) -> Result<Vec<ModelRow>, SourceError> {
    let parsed = parse_aa_page(body)?;
    let rows: Vec<ModelRow> = parsed.items.into_iter().map(|(_, row)| row).collect();
    if rows.is_empty() {
        return Err(SourceError("AA 响应中没有可识别的模型条目".into()));
    }
    Ok(rows)
}

#[cfg(test)]
mod tests {
    use super::*;

    const FIXTURE: &str = include_str!("../../../../tests/fixtures/aa_models_free.json");

    #[test]
    fn parses_enveloped_fixture_with_nested_evaluations() {
        let rows = parse_aa_models(FIXTURE).unwrap();
        assert_eq!(rows.len(), 4);
        let gpt = rows.iter().find(|r| r.name == "GPT-5").unwrap();
        assert_eq!(gpt.creator, "OpenAI");
        assert_eq!(gpt.intelligence, Some(72.4));
        assert_eq!(gpt.speed, Some(118.5));
        assert_eq!(gpt.price, Some(1.25));
        assert_eq!(gpt.url.as_deref(), Some("https://artificialanalysis.ai/models/gpt-5"));

        // claude has string numbers and no price.
        let claude = rows.iter().find(|r| r.name == "Claude Sonnet").unwrap();
        assert_eq!(claude.creator, "Anthropic");
        assert_eq!(claude.intelligence, Some(68.0));
        assert_eq!(claude.price, None);
    }

    #[test]
    fn parses_v2_free_performance_v3_and_computes_3_to_1_blended_price() {
        let body = r#"{
            "tier": "free",
            "intelligence_index_version": 5,
            "pagination": {"page": 1, "page_size": 200, "total_pages": 1, "has_more": false},
            "data": [
                {
                    "id": "m-opus",
                    "name": "Claude Opus 5.6 (Max)",
                    "slug": "claude-opus-5-6-max",
                    "model_creator": {"name": "Anthropic"},
                    "evaluations": {"artificial_analysis_intelligence_index": 65.0},
                    "pricing": {"price_1m_input_tokens": 5.0, "price_1m_output_tokens": 25.0},
                    "performance_v3": {"mean_output_tokens_per_second": 88.4, "time_to_first_token_seconds": 0.6}
                },
                {
                    "id": "m-partial-price",
                    "name": "Partial Price Model",
                    "model_creator": {"name": "TestLab"},
                    "evaluations": {"artificial_analysis_intelligence_index": 50.0},
                    "pricing": {"price_1m_input_tokens": 2.0, "price_1m_output_tokens": null},
                    "performance_v3": {"mean_output_tokens_per_second": null}
                }
            ]
        }"#;
        let rows = parse_aa_models(body).unwrap();
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].intelligence, Some(65.0));
        assert_eq!(rows[0].speed, Some(88.4));
        // (3 * 5.0 + 25.0) / 4 = 10.0
        assert_eq!(rows[0].price, Some(10.0));
        assert_eq!(rows[1].speed, None);
        assert_eq!(rows[1].price, None);
    }

    #[test]
    fn fetches_all_pages_beyond_400_rows_and_deduplicates_by_id() {
        let make_page = |page: u64, count: usize, start_idx: usize, has_more: bool| -> String {
            let items: Vec<String> = (0..count)
                .map(|i| {
                    let idx = start_idx + i;
                    format!(
                        r#"{{"id":"id-{idx}","name":"Model {idx}","model_creator":{{"name":"Lab"}},"evaluations":{{"artificial_analysis_intelligence_index":{}}},"pricing":{{"price_1m_input_tokens":1.0,"price_1m_output_tokens":5.0}},"performance_v3":{{"mean_output_tokens_per_second":100.0}}}}"#,
                        idx as f64 / 10.0
                    )
                })
                .collect();
            format!(
                r#"{{"tier":"free","pagination":{{"page":{page},"page_size":200,"total_pages":3,"has_more":{has_more}}},"data":[{}]}}"#,
                items.join(",")
            )
        };

        let mut requested = Vec::new();
        let rows = fetch_all_pages("https://artificialanalysis.ai/api/v2/language/models/free", |url| {
            requested.push(url.to_owned());
            match requested.len() {
                1 => Ok(make_page(1, 200, 0, true)),
                // Deliberately overlap 2 ids with page 1 to verify deduplication.
                2 => Ok(make_page(2, 200, 198, true)),
                3 => Ok(make_page(3, 120, 398, false)),
                _ => panic!("unexpected extra request: {url}"),
            }
        })
        .unwrap();

        assert_eq!(
            requested,
            vec![
                "https://artificialanalysis.ai/api/v2/language/models/free",
                "https://artificialanalysis.ai/api/v2/language/models/free?page=2",
                "https://artificialanalysis.ai/api/v2/language/models/free?page=3",
            ]
        );
        // 200 + (200 - 2) + 120 = 518 models (past the old 400 cap).
        assert_eq!(rows.len(), 518);
        assert_eq!(rows[0].price, Some(2.0));
        assert_eq!(rows[517].name, "Model 517");
    }

    #[test]
    fn with_page_param_preserves_other_query_params_and_replaces_page() {
        assert_eq!(
            with_page_param("https://example.com/free", 2),
            "https://example.com/free?page=2"
        );
        assert_eq!(
            with_page_param("https://example.com/free?foo=bar&page=1&baz=1", 3),
            "https://example.com/free?foo=bar&baz=1&page=3"
        );
    }

    #[test]
    fn accepts_top_level_array_and_aliases() {
        let body = r#"[
            {"id":"m1","name":"Model One","provider":"Acme","intelligence_index":50,"tokens_per_second":90,"price":2.5},
            {"model_name":"Model Two","model_creator":{"name":"Beta"},"evaluations":{"artificial_analysis_intelligence_index":61.5},"median_output_tokens_per_second":40,"price_1m_blended_3_to_1":0.75}
        ]"#;
        let rows = parse_aa_models(body).unwrap();
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].creator, "Acme");
        assert_eq!(rows[1].name, "Model Two");
        assert_eq!(rows[1].creator, "Beta");
        assert_eq!(rows[1].intelligence, Some(61.5));
        assert_eq!(rows[1].price, Some(0.75));
    }

    #[test]
    fn rejects_unknown_shapes_and_auth_errors() {
        assert!(parse_aa_models(r#"{"error":"API key is required"}"#).is_err());
        assert!(parse_aa_models("<html>").is_err());
    }
}
