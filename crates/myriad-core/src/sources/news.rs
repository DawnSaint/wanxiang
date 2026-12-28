//! 6 & 7. News lists — Hacker News front page, Hugging Face Daily Papers and
//! Lobste.rs hottest stories. Every parser returns clickable [`Headline`]s.

use std::sync::Arc;

use serde::Deserialize;
use serde_json::Value;

use crate::config::{HnConfig, ItConfig};
use crate::model::{CardPayload, Headline, HeadlineTab, NewsBoard, age_label, now_ms};

use super::http::HttpClient;
use super::{Source, SourceError};

const HN_URL: &str = "https://hn.algolia.com/api/v1/search?tags=front_page&hitsPerPage=";
const HF_URL: &str = "https://huggingface.co/api/daily_papers";
const LOBSTERS_URL: &str = "https://lobste.rs/hottest.json";

// ───────────────────────────── Hacker News ─────────────────────────────

pub struct HnSource {
    cfg: HnConfig,
    http: Arc<HttpClient>,
}

impl HnSource {
    pub fn new(cfg: &HnConfig, http: Arc<HttpClient>) -> Self {
        Self { cfg: cfg.clone(), http }
    }
}

impl Source for HnSource {
    fn fetch(&self) -> Result<CardPayload, SourceError> {
        let url = format!("{HN_URL}{}", self.cfg.limit.clamp(1, 15));
        let text = self.http.get_text(&url, &[("Accept", "application/json")])?;
        let items = parse_hn(&text, self.cfg.limit, now_ms())?;
        if items.is_empty() {
            return Err(SourceError("Hacker News 首页暂时没有条目".into()));
        }
        Ok(CardPayload::Headlines(NewsBoard {
            tabs: vec![HeadlineTab { label: "Front Page".into(), items }],
            note: Some("来源：HN Algolia · front_page".into()),
        }))
    }
}

#[derive(Deserialize)]
struct HnResp {
    #[serde(default)]
    hits: Vec<HnHit>,
}

#[derive(Deserialize)]
struct HnHit {
    #[serde(default)]
    title: Option<String>,
    #[serde(default)]
    url: Option<String>,
    #[serde(rename = "objectID", default)]
    object_id: Id,
    #[serde(default)]
    points: Option<i64>,
    #[serde(default)]
    num_comments: Option<i64>,
    #[serde(default)]
    created_at_i: Option<i64>,
}

/// Algolia serialises `objectID` as a string, but accept a number too.
#[derive(Deserialize, Default)]
#[serde(untagged)]
enum Id {
    Str(String),
    Num(u64),
    #[default]
    None,
}

impl Id {
    fn text(&self) -> String {
        match self {
            Id::Str(s) => s.clone(),
            Id::Num(n) => n.to_string(),
            Id::None => String::new(),
        }
    }
}

pub fn parse_hn(body: &str, limit: usize, now_ms: i64) -> Result<Vec<Headline>, SourceError> {
    let resp: HnResp = serde_json::from_str(body).map_err(|e| SourceError(format!("HN JSON 解析失败: {e}")))?;
    let now_s = now_ms / 1000;
    let mut items = Vec::new();
    for hit in resp.hits {
        let Some(title) = hit.title.map(|t| t.trim().to_owned()).filter(|t| !t.is_empty()) else { continue };
        let id = hit.object_id.text();
        let fallback = if id.is_empty() { "https://news.ycombinator.com/".to_owned() } else { format!("https://news.ycombinator.com/item?id={id}") };
        let url = hit.url.map(|u| u.trim().to_owned()).filter(|u| u.starts_with("http")).unwrap_or(fallback);
        let points = hit.points.unwrap_or(0).max(0);
        let comments = hit.num_comments.unwrap_or(0).max(0);
        let age = hit.created_at_i.map(|t| age_label(now_s - t)).unwrap_or_else(|| "刚刚".into());
        items.push(Headline { title, meta: format!("{points} 分 · {comments} 评论 · {age}"), url });
        if items.len() >= limit {
            break;
        }
    }
    Ok(items)
}

// ───────────────────────────── IT frontier ─────────────────────────────

pub struct ItSource {
    cfg: ItConfig,
    http: Arc<HttpClient>,
}

impl ItSource {
    pub fn new(cfg: &ItConfig, http: Arc<HttpClient>) -> Self {
        Self { cfg: cfg.clone(), http }
    }

    fn fetch_hf(&self) -> Result<Vec<Headline>, SourceError> {
        let text = self.http.get_text(HF_URL, &[("Accept", "application/json")])?;
        let items = parse_hf(&text, self.cfg.hf_limit)?;
        if items.is_empty() {
            return Err(SourceError("HF Daily Papers 没有条目".into()));
        }
        Ok(items)
    }

    fn fetch_lobsters(&self) -> Result<Vec<Headline>, SourceError> {
        let text = self.http.get_text(LOBSTERS_URL, &[("Accept", "application/json")])?;
        let items = parse_lobsters(&text, self.cfg.lobsters_limit)?;
        if items.is_empty() {
            return Err(SourceError("Lobste.rs 没有条目".into()));
        }
        Ok(items)
    }
}

impl Source for ItSource {
    fn fetch(&self) -> Result<CardPayload, SourceError> {
        if !self.cfg.show_hf && !self.cfg.show_lobsters {
            return Err(SourceError("未勾选任何资讯来源（请在配置中开启 HF 论文或 Lobsters）".into()));
        }
        let mut tabs = Vec::new();
        let mut errors = Vec::new();
        if self.cfg.show_hf {
            match self.fetch_hf() {
                Ok(items) => tabs.push(HeadlineTab { label: "HF 论文".into(), items }),
                Err(e) => errors.push(format!("HF：{e}")),
            }
        }
        if self.cfg.show_lobsters {
            match self.fetch_lobsters() {
                Ok(items) => tabs.push(HeadlineTab { label: "Lobsters".into(), items }),
                Err(e) => errors.push(format!("Lobsters：{e}")),
            }
        }
        if tabs.is_empty() {
            return Err(SourceError(errors.join("；")));
        }
        let base_note = match (self.cfg.show_hf, self.cfg.show_lobsters) {
            (true, true) => "来源：Hugging Face Daily Papers · Lobste.rs",
            (true, false) => "来源：Hugging Face Daily Papers",
            (false, true) => "来源：Lobste.rs",
            (false, false) => "",
        };
        let note = if errors.is_empty() {
            Some(base_note.into())
        } else {
            Some(format!("部分来源不可用：{}", errors.join("；")))
        };
        Ok(CardPayload::Headlines(NewsBoard { tabs, note }))
    }
}

#[derive(Deserialize)]
struct HfItem {
    #[serde(default)]
    title: Option<String>,
    #[serde(rename = "publishedAt", default)]
    published_at: Option<String>,
    #[serde(rename = "numComments", default)]
    num_comments: Option<i64>,
    #[serde(default)]
    paper: Option<HfPaper>,
}

#[derive(Deserialize)]
struct HfPaper {
    #[serde(default)]
    id: Id,
    #[serde(default)]
    title: Option<String>,
    #[serde(default)]
    upvotes: Option<i64>,
}

/// HF Daily Papers: keep the most upvoted entries, stable for ties.
pub fn parse_hf(body: &str, limit: usize) -> Result<Vec<Headline>, SourceError> {
    let raw: Vec<HfItem> = serde_json::from_str(body).map_err(|e| SourceError(format!("HF JSON 解析失败: {e}")))?;
    let mut entries: Vec<(i64, usize, Headline)> = Vec::new();
    for (idx, item) in raw.into_iter().enumerate() {
        let (paper_id, paper_title, upvotes) = match item.paper {
            Some(p) => (p.id.text(), p.title.unwrap_or_default(), p.upvotes.unwrap_or(0).max(0)),
            None => (String::new(), String::new(), 0),
        };
        let title = item.title.unwrap_or(paper_title).trim().to_owned();
        if title.is_empty() {
            continue;
        }
        let url = if paper_id.is_empty() {
            "https://huggingface.co/papers".to_owned()
        } else {
            format!("https://huggingface.co/papers/{}", paper_id.trim())
        };
        let date = item.published_at.unwrap_or_default();
        let date = date.get(..10).unwrap_or("").to_owned();
        let comments = item.num_comments.unwrap_or(0).max(0);
        let meta = if date.is_empty() {
            format!("{upvotes} 赞 · {comments} 评论")
        } else {
            format!("{upvotes} 赞 · {comments} 评论 · {date}")
        };
        entries.push((upvotes, idx, Headline { title, meta, url }));
    }
    entries.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
    entries.truncate(limit);
    Ok(entries.into_iter().map(|(_, _, h)| h).collect())
}

/// Lobste.rs hottest stories.
pub fn parse_lobsters(body: &str, limit: usize) -> Result<Vec<Headline>, SourceError> {
    let raw: Vec<Value> = serde_json::from_str(body).map_err(|e| SourceError(format!("Lobsters JSON 解析失败: {e}")))?;
    let mut out = Vec::new();
    for item in raw {
        let title = item.get("title").and_then(Value::as_str).unwrap_or("").trim();
        if title.is_empty() {
            continue;
        }
        let url = item
            .get("url")
            .and_then(Value::as_str)
            .filter(|u| u.starts_with("http"))
            .or_else(|| item.get("comments_url").and_then(Value::as_str))
            .or_else(|| item.get("short_id_url").and_then(Value::as_str))
            .unwrap_or("https://lobste.rs/");
        let score = item.get("score").and_then(Value::as_i64).unwrap_or(0);
        let comments = item.get("comment_count").and_then(Value::as_i64).unwrap_or(0);
        let tag = item.get("tags").and_then(Value::as_array).and_then(|t| t.first()).and_then(Value::as_str);
        let mut meta = format!("{score} 分 · {comments} 评论");
        if let Some(tag) = tag {
            meta.push_str(&format!(" · #{tag}"));
        }
        out.push(Headline { title: title.to_owned(), meta, url: url.to_owned() });
        if out.len() >= limit {
            break;
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_hn_fixture_with_fallback_urls_and_age() {
        let fixture = include_str!("../../../../tests/fixtures/hn_front_page.json");
        let now = 1_800_000_000_000i64; // arbitrary "now" after the fixture timestamps
        let items = parse_hn(fixture, 5, now).unwrap();
        assert_eq!(items.len(), 3);
        assert_eq!(items[0].title, "Show HN: A tiny GPU profiler in Rust");
        assert_eq!(items[0].url, "https://example.com/gpu-profiler");
        assert!(items[0].meta.starts_with("412 分 · 128 评论 · "), "{}", items[0].meta);
        // Entry without an external URL links to its HN discussion.
        assert_eq!(items[1].url, "https://news.ycombinator.com/item?id=42420002");
        assert_eq!(items[1].title, "Ask HN: What are you working on?");
        // Limit is respected.
        assert_eq!(parse_hn(fixture, 2, now).unwrap().len(), 2);
    }

    #[test]
    fn parses_hf_fixture_sorted_by_upvotes() {
        let fixture = include_str!("../../../../tests/fixtures/hf_daily_papers.json");
        let items = parse_hf(fixture, 2).unwrap();
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].url, "https://huggingface.co/papers/2612.00002");
        assert_eq!(items[0].title, "Most Upvoted Paper");
        assert_eq!(items[0].meta, "42 赞 · 5 评论 · 2026-12-17");
        assert_eq!(items[1].url, "https://huggingface.co/papers/2612.00001");
        assert_eq!(items[1].title, "Second Paper");
    }

    #[test]
    fn parses_lobsters_fixture() {
        let fixture = include_str!("../../../../tests/fixtures/lobsters_hottest.json");
        let items = parse_lobsters(fixture, 5).unwrap();
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].title, "Magnolia, a free post-quantum CA operated in Europe");
        assert_eq!(items[0].url, "https://blog.magnolia-ca.eu/hello/");
        assert_eq!(items[0].meta, "104 分 · 4 评论 · #cryptography");
        // Text post without external URL falls back to the comments URL.
        assert_eq!(items[1].url, "https://lobste.rs/s/abc123/text_post");
        assert_eq!(items[1].meta, "12 分 · 9 评论");
    }

    #[test]
    fn garbage_bodies_report_errors() {
        assert!(parse_hn("<html>", 5, 0).is_err());
        assert!(parse_hf("{}", 5).is_err());
        assert!(parse_lobsters("nope", 5).is_err());
    }

    #[test]
    fn it_source_errors_when_both_tabs_disabled() {
        let mut cfg = ItConfig::default();
        cfg.show_hf = false;
        cfg.show_lobsters = false;
        let src = ItSource::new(&cfg, Arc::new(HttpClient::new()));
        let err = src.fetch().unwrap_err();
        assert!(err.0.contains("未勾选"));
    }
}
