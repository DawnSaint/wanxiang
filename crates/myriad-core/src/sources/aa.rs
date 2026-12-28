//! 8. Artificial Analysis — free language-model leaderboard.
//!
//! `GET https://artificialanalysis.ai/api/v2/language/models/free` with the
//! `x-api-key` header. The response schema is richer than the three numbers the
//! card needs, so extraction is tolerant: known field aliases are searched at
//! the top level first and then in nested objects. Sorting happens locally in
//! the UI; the engine keeps a 6-hour disk cache so the rate-limited endpoint is
//! only touched when that cache is stale.

use std::sync::Arc;

use serde_json::Value;

use crate::config::AaConfig;
use crate::model::{CardPayload, ModelBoard, ModelRow};

use super::http::HttpClient;
use super::{Source, SourceError};

const INTEL_KEYS: &[&str] = &[
    "intelligence_index",
    "artificial_analysis_intelligence_index",
    "aa_intelligence_index",
    "intelligence",
];
const SPEED_KEYS: &[&str] = &[
    "median_output_tokens_per_second",
    "output_tokens_per_second",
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
const MAX_ROWS: usize = 400;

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
        let text = self
            .http
            .get_text(&self.cfg.base_url, &[("x-api-key", key), ("Accept", "application/json")])
            .map_err(|e| {
                let msg = e.0;
                if msg.starts_with("HTTP 401") || msg.starts_with("HTTP 403") {
                    SourceError(format!("API Key 被拒绝（{msg}）；请检查 {}", self.cfg.api_key_env))
                } else if msg.starts_with("HTTP 429") {
                    SourceError(format!("请求过于频繁（{msg}）；将使用本地缓存"))
                } else {
                    SourceError(msg)
                }
            })?;
        let rows = parse_aa_models(&text)?;
        let hours = (self.cfg.cache_ttl_secs / 3600).max(1);
        Ok(CardPayload::Models(ModelBoard {
            note: Some(format!("{} 个模型 · 本地排序 · 缓存 {hours} 小时", rows.len())),
            rows,
        }))
    }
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

/// Extract model rows from the AA free endpoint response. Every row keeps the
/// three comparable metrics; missing metrics stay `None` and sort last.
pub fn parse_aa_models(body: &str) -> Result<Vec<ModelRow>, SourceError> {
    let root: Value = serde_json::from_str(body).map_err(|e| SourceError(format!("AA JSON 解析失败: {e}")))?;
    let arr = model_array(&root).ok_or_else(|| SourceError("AA 响应中找不到模型列表".into()))?;
    let mut rows = Vec::new();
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
        let slug = item.get("slug").and_then(Value::as_str).unwrap_or("").to_owned();
        rows.push(ModelRow {
            name: name.to_owned(),
            creator: creator_name(item).unwrap_or_else(|| "—".into()),
            url: model_url(item, &slug),
            intelligence: find_number(item, INTEL_KEYS),
            speed: find_number(item, SPEED_KEYS),
            price: find_number(item, PRICE_KEYS),
        });
        if rows.len() >= MAX_ROWS {
            break;
        }
    }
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
