//! Thin HTTP wrapper shared by every network source.

use std::io::Read;
use std::time::Duration;

use serde::de::DeserializeOwned;

use super::SourceError;

pub struct HttpClient {
    agent: ureq::Agent,
}

impl Default for HttpClient {
    fn default() -> Self {
        Self::new()
    }
}

impl HttpClient {
    pub fn new() -> Self {
        let agent = ureq::AgentBuilder::new()
            .timeout_connect(Duration::from_secs(6))
            .timeout(Duration::from_secs(15))
            .user_agent(
                "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) \
                 Chrome/131.0.0.0 Safari/537.36 DeskPulse/0.1",
            )
            .build();
        Self { agent }
    }

    fn get(&self, url: &str, headers: &[(&str, &str)]) -> Result<Vec<u8>, SourceError> {
        let mut req = self.agent.get(url);
        for (name, value) in headers {
            req = req.set(name, value);
        }
        let resp = req.call().map_err(|err| match err {
            ureq::Error::Status(code, resp) => {
                let body = resp.into_string().unwrap_or_default();
                let snippet: String = body.trim().chars().take(140).collect();
                if snippet.is_empty() {
                    SourceError(format!("HTTP {code}"))
                } else {
                    SourceError(format!("HTTP {code}: {snippet}"))
                }
            }
            other => SourceError(format!("网络请求失败: {other}")),
        })?;
        let mut buf = Vec::with_capacity(4096);
        resp.into_reader()
            .take(8 * 1024 * 1024)
            .read_to_end(&mut buf)
            .map_err(|e| SourceError(format!("读取响应失败: {e}")))?;
        Ok(buf)
    }

    pub fn get_bytes(&self, url: &str, headers: &[(&str, &str)]) -> Result<Vec<u8>, SourceError> {
        self.get(url, headers)
    }

    /// UTF-8 (lossy) response body as text.
    pub fn get_text(&self, url: &str, headers: &[(&str, &str)]) -> Result<String, SourceError> {
        let bytes = self.get(url, headers)?;
        Ok(String::from_utf8_lossy(&bytes).into_owned())
    }

    pub fn get_json<T: DeserializeOwned>(&self, url: &str, headers: &[(&str, &str)]) -> Result<T, SourceError> {
        let bytes = self.get(url, headers)?;
        serde_json::from_slice(&bytes).map_err(|e| SourceError(format!("JSON 解析失败: {e}")))
    }
}
