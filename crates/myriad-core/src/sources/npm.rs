//! 5. NPM latest versions.
//!
//! Uses the tiny `/-/package/{name}/dist-tags` endpoint instead of downloading
//! the (multi-megabyte) full packument for each package.

use std::sync::Arc;

use serde_json::Value;

use crate::config::NpmConfig;
use crate::model::{CardPayload, VersionRow};

use super::http::HttpClient;
use super::{Source, SourceError};

pub struct NpmSource {
    cfg: NpmConfig,
    http: Arc<HttpClient>,
}

impl NpmSource {
    pub fn new(cfg: &NpmConfig, http: Arc<HttpClient>) -> Self {
        Self { cfg: cfg.clone(), http }
    }

    fn fetch_one(&self, package: &str) -> Result<VersionRow, SourceError> {
        let encoded = package.trim().replace('/', "%2f");
        let url = format!("https://registry.npmjs.org/-/package/{encoded}/dist-tags");
        let text = self.http.get_text(&url, &[("Accept", "application/json")])?;
        let version = parse_dist_tags(&text)?;
        Ok(VersionRow {
            name: package.trim().to_owned(),
            version,
            previous: None,
            changed: false,
            url: format!("https://www.npmjs.com/package/{}", package.trim()),
        })
    }
}

impl Source for NpmSource {
    fn fetch(&self) -> Result<CardPayload, SourceError> {
        let mut rows = Vec::new();
        let mut errors = Vec::new();
        for package in &self.cfg.packages {
            let name = package.trim();
            if name.is_empty() {
                continue;
            }
            match self.fetch_one(name) {
                Ok(row) => rows.push(row),
                Err(e) => errors.push(format!("{name}: {e}")),
            }
        }
        if rows.is_empty() {
            return Err(SourceError(if errors.is_empty() {
                "未配置 NPM 包".into()
            } else {
                errors.join("；")
            }));
        }
        Ok(CardPayload::Versions(rows))
    }
}

/// Pick `latest` out of a dist-tags object; fall back to the first string tag.
pub fn parse_dist_tags(body: &str) -> Result<String, SourceError> {
    let v: Value = serde_json::from_str(body).map_err(|e| SourceError(format!("dist-tags 解析失败: {e}")))?;
    let obj = v.as_object().ok_or_else(|| SourceError("dist-tags 不是对象".into()))?;
    if let Some(latest) = obj.get("latest").and_then(Value::as_str).filter(|s| !s.is_empty()) {
        return Ok(latest.to_owned());
    }
    obj.values()
        .filter_map(Value::as_str)
        .find(|s| !s.is_empty())
        .map(str::to_owned)
        .ok_or_else(|| SourceError("dist-tags 中没有版本标签".into()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picks_latest_dist_tag() {
        let fixture = include_str!("../../../../tests/fixtures/npm_vite_dist_tags.json");
        assert_eq!(parse_dist_tags(fixture).unwrap(), "6.0.1");
    }

    #[test]
    fn falls_back_to_any_tag_when_latest_missing() {
        assert_eq!(parse_dist_tags(r#"{"beta":"1.2.3-beta.1"}"#).unwrap(), "1.2.3-beta.1");
        assert!(parse_dist_tags(r#"{"latest":""}"#).is_err());
        assert!(parse_dist_tags("not json").is_err());
    }
}
