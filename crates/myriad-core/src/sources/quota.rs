//! 9. AGY / Codex quota — local sources only, no private web endpoints.
//!
//! * AGY: runs `agy usage --json` (configurable) and reads its JSON stdout.
//! * Codex: talks JSON-RPC to `codex app-server` (`account/rateLimits/read`),
//!   and falls back to the newest `rate_limits` entry in `~/.codex/sessions`.
//!
//! Both fields accept several common shapes so the card keeps working across
//! CLI revisions: `used_percent` / `usedPercent` / `utilization`, `used` +
//! `limit`, `remaining` + `limit`, or a bare percentage.

use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use crate::config::QuotaConfig;
use crate::model::{CardPayload, ProviderQuota, QuotaBar};

use super::{Source, SourceError};

const PCT_KEYS: &[&str] = &[
    "used_percent",
    "usedPercent",
    "used_pct",
    "utilization",
    "utilization_pct",
    "utilizationPercent",
    "percent",
    "percentage",
    "pct",
];
const USED_KEYS: &[&str] = &["used", "usage", "consumed", "spent", "count"];
const LIMIT_KEYS: &[&str] = &["limit", "total", "quota", "max", "cap", "allowance"];
const REMAINING_KEYS: &[&str] = &["remaining", "left", "available"];
const RESET_KEYS: &[&str] = &[
    "resets_at",
    "resetsAt",
    "reset_at",
    "resetAt",
    "reset_time",
    "reset",
    "renew_at",
    "renews_at",
    "renewal_at",
    "expires_at",
    "expiresAt",
];

pub struct QuotaSource {
    cfg: QuotaConfig,
}

impl QuotaSource {
    pub fn new(cfg: &QuotaConfig) -> Self {
        Self { cfg: cfg.clone() }
    }

    fn fetch_agy(&self) -> Result<ProviderQuota, SourceError> {
        let out = run_shell_capture(&self.cfg.agy_cmd, Duration::from_secs(8)).map_err(|e| {
            SourceError(format!(
                "无法运行 `{}`（{e}）。请确认已安装 AGY CLI，或在 sources.toml 修改 quota.agy_cmd",
                self.cfg.agy_cmd
            ))
        })?;
        let json = extract_json_object(&out)
            .ok_or_else(|| SourceError("agy usage --json 的输出不是 JSON（请确认版本支持 --json）".into()))?;
        parse_agy_usage(json)
    }

    fn fetch_codex(&self) -> Result<ProviderQuota, SourceError> {
        let rpc = fetch_codex_via_app_server(&self.cfg.codex_cmd);
        match rpc {
            Ok(mut quota) => {
                quota.note = Some(match quota.note.take() {
                    Some(n) => format!("app-server · {n}"),
                    None => "app-server account/rateLimits/read".into(),
                });
                Ok(quota)
            }
            Err(rpc_err) => {
                let cache = find_codex_cache_quota(self.cfg.codex_cache_dir.as_deref());
                match cache {
                    Ok(mut quota) => {
                        quota.note = Some(format!("本地会话缓存 · {} 不可用：{rpc_err}", self.cfg.codex_cmd));
                        Ok(quota)
                    }
                    Err(cache_err) => Err(SourceError(format!(
                        "app-server 失败（{rpc_err}）；本地会话缓存失败（{cache_err}）"
                    ))),
                }
            }
        }
    }
}

impl Source for QuotaSource {
    fn fetch(&self) -> Result<CardPayload, SourceError> {
        let mut providers = Vec::new();
        for raw in &self.cfg.providers {
            let name = raw.trim().to_ascii_lowercase();
            let result = match name.as_str() {
                "agy" => self.fetch_agy(),
                "codex" => self.fetch_codex(),
                other => Err(SourceError(format!("未知提供方 `{other}`（支持 agy / codex）"))),
            };
            match result {
                Ok(q) => providers.push(q),
                Err(e) => providers.push(ProviderQuota {
                    provider: match name.as_str() {
                        "agy" => "AGY".into(),
                        "codex" => "Codex".into(),
                        other => other.to_owned(),
                    },
                    plan: None,
                    bars: Vec::new(),
                    note: Some(e.0),
                    ok: false,
                }),
            }
        }
        if providers.is_empty() {
            return Err(SourceError("未配置配额提供方".into()));
        }
        if providers.iter().all(|p| !p.ok) {
            let reasons: Vec<String> = providers
                .iter()
                .map(|p| format!("{}：{}", p.provider, p.note.clone().unwrap_or_else(|| "不可用".into())))
                .collect();
            return Err(SourceError(reasons.join("；")));
        }
        Ok(CardPayload::Quotas(providers))
    }
}

// ───────────────────────────── shared parsing helpers ──────────────────

fn as_number(v: &Value) -> Option<f64> {
    v.as_f64().or_else(|| v.as_str().and_then(|s| s.trim().trim_end_matches('%').parse::<f64>().ok())).filter(|n| n.is_finite())
}

fn first_number(obj: &serde_json::Map<String, Value>, keys: &[&str]) -> Option<f64> {
    keys.iter().find_map(|k| obj.get(*k).and_then(as_number))
}

fn first_str<'a>(obj: &'a serde_json::Map<String, Value>, keys: &[&str]) -> Option<&'a str> {
    keys.iter().find_map(|k| obj.get(*k).and_then(Value::as_str)).map(str::trim).filter(|s| !s.is_empty())
}

fn window_label(mins: Option<f64>, fallback: &str) -> String {
    match mins {
        Some(m) if (m - 300.0).abs() < 1.0 => "5 小时额度".into(),
        Some(m) if (m - 10_080.0).abs() < 1.0 => "每周额度".into(),
        Some(m) if (m - 1_440.0).abs() < 1.0 => "每日额度".into(),
        Some(m) if (m - 60.0).abs() < 1.0 => "每小时额度".into(),
        Some(m) if m >= 1440.0 && (m % 1440.0).abs() < 1.0 => format!("{} 天额度", m / 1440.0),
        Some(m) if m >= 60.0 && (m % 60.0).abs() < 1.0 => format!("{} 小时额度", m / 60.0),
        Some(m) if m > 0.0 => format!("{} 分钟额度", m),
        _ => fallback.to_owned(),
    }
}

fn key_label(key: &str) -> String {
    let k = key.trim().to_ascii_lowercase().replace('-', "_");
    match k.as_str() {
        "five_hour" | "5h" | "5_hour" | "session" | "short" | "hourly" => "5 小时额度".into(),
        "seven_day" | "7d" | "weekly" | "week" | "seven_day_opus" | "seven_day_sonnet" => "每周额度".into(),
        "daily" | "day" | "daily_limit" => "每日额度".into(),
        "monthly" | "month" => "每月额度".into(),
        _ => key.replace('_', " "),
    }
}

/// Turn a reset timestamp (RFC 3339 string, Unix s/ms, or free text) into a short label.
pub fn format_reset(v: &Value) -> Option<String> {
    use chrono::{Local, TimeZone};
    fn local_label(secs: i64) -> Option<String> {
        let dt = Local.timestamp_opt(secs, 0).single()?;
        let now = Local::now();
        if dt.date_naive() == now.date_naive() {
            Some(dt.format("%H:%M").to_string())
        } else {
            Some(dt.format("%m-%d %H:%M").to_string())
        }
    }
    match v {
        Value::Number(n) => {
            let raw = n.as_f64()?;
            let secs = if raw > 100_000_000_000.0 { (raw / 1000.0) as i64 } else { raw as i64 };
            (secs > 0).then(|| local_label(secs)).flatten()
        }
        Value::String(s) => {
            let t = s.trim();
            if t.is_empty() {
                return None;
            }
            if let Ok(n) = t.parse::<f64>() {
                let secs = if n > 100_000_000_000.0 { (n / 1000.0) as i64 } else { n as i64 };
                return (secs > 0).then(|| local_label(secs)).flatten();
            }
            if let Ok(dt) = chrono::DateTime::parse_from_rfc3339(t) {
                return local_label(dt.timestamp());
            }
            Some(t.chars().take(24).collect())
        }
        _ => None,
    }
}

/// Read a used percentage out of a quota-like object.
fn used_pct_of(obj: &serde_json::Map<String, Value>) -> Option<f64> {
    if let Some(p) = first_number(obj, PCT_KEYS) {
        return Some(p);
    }
    let used = first_number(obj, USED_KEYS);
    let limit = first_number(obj, LIMIT_KEYS);
    let remaining = first_number(obj, REMAINING_KEYS);
    match (used, remaining, limit) {
        (Some(u), _, Some(l)) if l > 0.0 => Some(u / l * 100.0),
        (None, Some(r), Some(l)) if l > 0.0 => Some((l - r) / l * 100.0),
        (Some(u), _, None) if (0.0..=100.0).contains(&u) => Some(u),
        (None, Some(r), None) if (0.0..=100.0).contains(&r) => Some(100.0 - r),
        _ => None,
    }
}

fn make_bar(label: String, pct: f64, obj: &serde_json::Map<String, Value>) -> QuotaBar {
    let used = (pct.round() as i64).clamp(0, 100);
    let pct = (pct as f32).clamp(0.0, 100.0);
    let reset = RESET_KEYS.iter().find_map(|k| obj.get(*k)).and_then(format_reset);
    let detail = match reset {
        Some(r) => format!("已用 {used}% · {r} 重置"),
        None => format!("已用 {used}%"),
    };
    QuotaBar { label, used_pct: pct, detail }
}

// ───────────────────────────── AGY ─────────────────────────────────────

/// Pull the outer JSON object out of stdout that may contain log lines around it.
pub fn extract_json_object(text: &str) -> Option<&str> {
    let trimmed = text.trim();
    if trimmed.starts_with('{') && trimmed.ends_with('}') {
        return Some(trimmed);
    }
    let start = text.find('{')?;
    let end = text.rfind('}')?;
    (end > start).then(|| text[start..=end].trim())
}

fn bar_from_value(entry: &Value, key: Option<&str>) -> Option<QuotaBar> {
    match entry {
        Value::Object(obj) => {
            let pct = used_pct_of(obj)?;
            let label = if let Some(k) = key {
                key_label(k)
            } else {
                first_str(obj, &["label", "name", "title", "window"]).map(str::to_owned).unwrap_or_else(|| "额度".into())
            };
            Some(make_bar(label, pct, obj))
        }
        _ => None,
    }
}

/// Parse `agy usage --json`. Accepts array / map / Claude-style window shapes.
pub fn parse_agy_usage(body: &str) -> Result<ProviderQuota, SourceError> {
    let root: Value = serde_json::from_str(body.trim()).map_err(|e| SourceError(format!("AGY JSON 解析失败: {e}")))?;
    let obj = root.as_object().ok_or_else(|| SourceError("AGY 输出不是 JSON 对象".into()))?;
    let plan = first_str(obj, &["plan", "plan_type", "planType", "tier", "subscription"]).map(str::to_owned);
    let mut bars: Vec<QuotaBar> = Vec::new();

    // 1. Explicit lists: quotas / limits / windows arrays.
    for key in ["quotas", "limits", "windows", "items"] {
        if let Some(arr) = obj.get(key).and_then(Value::as_array) {
            for entry in arr {
                if let Some(bar) = bar_from_value(entry, None) {
                    bars.push(bar);
                }
            }
            if !bars.is_empty() {
                break;
            }
        }
    }

    // 2. Window maps: {"windows"|"usage"|"quotas"|"rate_limits": {"five_hour": {...}, ...}}.
    if bars.is_empty() {
        for key in ["windows", "usage", "quotas", "limits", "rate_limits", "rateLimits"] {
            if let Some(map) = obj.get(key).and_then(Value::as_object) {
                for (k, v) in map {
                    match v {
                        Value::Object(_) => {
                            if let Some(bar) = bar_from_value(v, Some(k)) {
                                bars.push(bar);
                            }
                        }
                        _ => {
                            // A bare number inside an explicit window map is a used percentage.
                            if let Some(n) = as_number(v) {
                                bars.push(make_bar(key_label(k), n, obj));
                            }
                        }
                    }
                }
                if !bars.is_empty() {
                    break;
                }
            }
        }
    }

    // 3. Claude-style top-level window keys (`five_hour`, `seven_day`, ...),
    //    either objects or bare used percentages.
    if bars.is_empty() {
        for (k, v) in obj {
            if let Some(bar) = bar_from_value(v, Some(k)) {
                bars.push(bar);
            } else if let Some(n) = as_number(v) {
                bars.push(make_bar(key_label(k), n, obj));
            }
        }
    }

    // 4. The root itself is a single quota object.
    if bars.is_empty() {
        if let Some(bar) = bar_from_value(&root, None) {
            bars.push(bar);
        }
    }

    if bars.is_empty() {
        return Err(SourceError("无法识别 agy usage --json 输出（缺少 used/limit 或 percent 字段）".into()));
    }
    Ok(ProviderQuota { provider: "AGY".into(), plan, bars, note: None, ok: true })
}

// ───────────────────────────── Codex ───────────────────────────────────

/// Parse a Codex rate-limit payload (the `result` of `account/rateLimits/read`
/// or a cached `rate_limits` object).
pub fn parse_codex_rate_limits(value: &Value) -> Result<ProviderQuota, SourceError> {
    let mut cur = value;
    for key in ["rateLimits", "rate_limits", "result"] {
        if let Some(inner) = cur.get(key).filter(|v| v.is_object()) {
            cur = inner;
        }
    }
    for map_key in ["rateLimitsByLimitId", "rate_limits_by_limit_id"] {
        if let Some(map) = cur.get(map_key).and_then(Value::as_object) {
            if let Some(pick) = map.get("codex").or_else(|| map.values().next()) {
                cur = pick;
            }
        }
    }
    let obj = cur.as_object().ok_or_else(|| SourceError("Codex 额度响应不是对象".into()))?;
    let plan = first_str(obj, &["planType", "plan_type", "plan"]).map(str::to_owned);
    let mut bars = Vec::new();
    for (key, fallback) in [("primary", "主额度"), ("secondary", "次额度")] {
        let Some(win) = obj.get(key).and_then(Value::as_object) else { continue };
        let Some(pct) = used_pct_of(win) else { continue };
        let mins = first_number(win, &["windowDurationMins", "window_duration_mins", "windowDurationMinutes", "window_minutes", "windowMins"]);
        bars.push(make_bar(window_label(mins, fallback), pct, win));
    }
    if bars.is_empty() {
        return Err(SourceError("Codex 额度响应缺少 primary / secondary".into()));
    }
    let mut note = None;
    if let Some(credits) = obj.get("credits").and_then(Value::as_object) {
        if credits.get("unlimited").and_then(Value::as_bool) == Some(true) {
            note = Some("Credits 无限".into());
        } else if let Some(balance) = credits.get("balance").and_then(as_number) {
            note = Some(format!("Credits 余额 {}", crate::util::format_number(balance, 2, false)));
        }
    }
    Ok(ProviderQuota { provider: "Codex".into(), plan, bars, note, ok: true })
}

fn find_rate_limits_value(v: &Value, depth: usize) -> Option<Value> {
    if depth > 6 {
        return None;
    }
    match v {
        Value::Object(map) => {
            for key in ["rate_limits", "rateLimits"] {
                if let Some(inner) = map.get(key).filter(|v| v.is_object()) {
                    let has_primary = inner.get("primary").is_some() || inner.get("secondary").is_some() || inner.get("rateLimits").is_some();
                    if has_primary {
                        return Some(inner.clone());
                    }
                }
            }
            map.values().find_map(|child| find_rate_limits_value(child, depth + 1))
        }
        Value::Array(arr) => arr.iter().find_map(|child| find_rate_limits_value(child, depth + 1)),
        _ => None,
    }
}

/// Scan a Codex session JSONL log from the end for the newest `rate_limits` object.
pub fn extract_codex_rate_limits_from_jsonl(text: &str) -> Option<Value> {
    for line in text.lines().rev() {
        let line = line.trim();
        if line.is_empty() || (!line.contains("rate_limits") && !line.contains("rateLimits")) {
            continue;
        }
        let Ok(v) = serde_json::from_str::<Value>(line) else { continue };
        if let Some(found) = find_rate_limits_value(&v, 0) {
            return Some(found);
        }
    }
    None
}

// ───────────────────────────── process plumbing ────────────────────────

fn shell_command(cmd: &str) -> Command {
    #[cfg(windows)]
    let mut c = {
        let mut c = Command::new("cmd");
        c.args(["/C", cmd]);
        c
    };
    #[cfg(not(windows))]
    let mut c = {
        let mut c = Command::new("sh");
        c.args(["-c", cmd]);
        c
    };
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        c.creation_flags(CREATE_NO_WINDOW);
    }
    c
}

/// Run a shell command to completion, capturing stdout. Times out and kills it.
fn run_shell_capture(cmd: &str, timeout: Duration) -> Result<String, String> {
    let mut child = shell_command(cmd)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("启动失败: {e}"))?;
    let mut stdout = child.stdout.take();
    let mut stderr = child.stderr.take();
    let out_thread = std::thread::spawn(move || {
        let mut s = String::new();
        if let Some(p) = stdout.as_mut() {
            let _ = p.read_to_string(&mut s);
        }
        s
    });
    let err_thread = std::thread::spawn(move || {
        let mut s = String::new();
        if let Some(p) = stderr.as_mut() {
            let _ = p.read_to_string(&mut s);
        }
        s
    });
    let start = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(st)) => break Ok(st),
            Ok(None) => {
                if start.elapsed() > timeout {
                    let _ = child.kill();
                    let _ = child.wait();
                    break Err(format!("超时（{} 秒）", timeout.as_secs()));
                }
                std::thread::sleep(Duration::from_millis(25));
            }
            Err(e) => {
                let _ = child.kill();
                break Err(format!("等待进程失败: {e}"));
            }
        }
    };
    let out = out_thread.join().unwrap_or_default();
    let err = err_thread.join().unwrap_or_default();
    let status = status?;
    if status.success() {
        Ok(out)
    } else {
        let raw = if err.trim().is_empty() { out.trim().to_owned() } else { err.trim().to_owned() };
        let detail: String = raw.lines().next().unwrap_or("").chars().take(160).collect();
        Err(if detail.is_empty() {
            format!("退出码 {}", status.code().unwrap_or(-1))
        } else {
            format!("退出码 {}: {detail}", status.code().unwrap_or(-1))
        })
    }
}

fn wait_for_id(rx: &mpsc::Receiver<String>, id: i64, timeout: Duration) -> Result<Value, String> {
    let deadline = Instant::now() + timeout;
    loop {
        let remaining = deadline.checked_duration_since(Instant::now()).filter(|d| !d.is_zero()).ok_or_else(|| format!("等待响应超时（id={id}）"))?;
        let line = rx.recv_timeout(remaining).map_err(|_| format!("等待响应超时（id={id}）"))?;
        let Ok(v) = serde_json::from_str::<Value>(&line) else { continue };
        if v.get("id").and_then(Value::as_i64) == Some(id) {
            return Ok(v);
        }
    }
}

fn write_line(stdin: &mut impl Write, value: &Value) -> Result<(), String> {
    writeln!(stdin, "{value}").map_err(|e| format!("写入 app-server 失败: {e}"))?;
    stdin.flush().map_err(|e| format!("刷新 app-server 失败: {e}"))
}

/// `codex app-server` JSON-RPC handshake: initialize → initialized → account/rateLimits/read.
fn fetch_codex_via_app_server(cmd: &str) -> Result<ProviderQuota, String> {
    let mut child: Child = shell_command(cmd)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("启动 `{cmd}` 失败: {e}"))?;
    let mut stdin = child.stdin.take().ok_or_else(|| "无法打开 app-server stdin".to_owned())?;
    let stdout = child.stdout.take().ok_or_else(|| "无法打开 app-server stdout".to_owned())?;
    let (line_tx, line_rx) = mpsc::channel::<String>();
    std::thread::spawn(move || {
        for line in BufReader::new(stdout).lines() {
            let Ok(line) = line else { break };
            if line_tx.send(line).is_err() {
                break;
            }
        }
    });

    let outcome = (|| -> Result<ProviderQuota, String> {
        let init = json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "initialize",
            "params": { "clientInfo": { "name": "myriad", "title": "Myriad", "version": env!("CARGO_PKG_VERSION") } }
        });
        write_line(&mut stdin, &init)?;
        let init_resp = wait_for_id(&line_rx, 1, Duration::from_secs(3))?;
        if let Some(err) = init_resp.get("error") {
            return Err(format!("initialize 失败: {}", err.get("message").and_then(Value::as_str).unwrap_or("unknown")));
        }
        write_line(&mut stdin, &json!({ "jsonrpc": "2.0", "method": "initialized" }))?;
        write_line(&mut stdin, &json!({ "jsonrpc": "2.0", "id": 2, "method": "account/rateLimits/read", "params": {} }))?;
        let resp = wait_for_id(&line_rx, 2, Duration::from_secs(4))?;
        if let Some(err) = resp.get("error") {
            return Err(format!("account/rateLimits/read 失败: {}", err.get("message").and_then(Value::as_str).unwrap_or("unknown")));
        }
        let result = resp.get("result").ok_or_else(|| "响应缺少 result".to_owned())?;
        parse_codex_rate_limits(result).map_err(|e| e.0)
    })();

    // Closing stdin asks a well-behaved app-server to exit; kill it if it lingers.
    drop(stdin);
    for _ in 0..10 {
        if let Ok(Some(_)) = child.try_wait() {
            return outcome;
        }
        std::thread::sleep(Duration::from_millis(30));
    }
    let _ = child.kill();
    let _ = child.wait();
    outcome
}

fn collect_session_files(dir: &Path, depth: usize, out: &mut Vec<(std::time::SystemTime, PathBuf)>) {
    if depth > 6 {
        return;
    }
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for entry in entries.flatten() {
        let path = entry.path();
        let Ok(meta) = entry.metadata() else { continue };
        if meta.is_dir() {
            collect_session_files(&path, depth + 1, out);
        } else if meta.is_file() && path.extension().and_then(|e| e.to_str()).is_some_and(|e| e.eq_ignore_ascii_case("jsonl")) {
            out.push((meta.modified().unwrap_or(std::time::UNIX_EPOCH), path));
        }
    }
}

fn read_tail(path: &Path, max_bytes: u64) -> std::io::Result<String> {
    let mut file = std::fs::File::open(path)?;
    let len = file.metadata()?.len();
    if len > max_bytes {
        file.seek(SeekFrom::Start(len - max_bytes))?;
    }
    let mut buf = Vec::with_capacity(max_bytes.min(len) as usize);
    file.read_to_end(&mut buf)?;
    Ok(String::from_utf8_lossy(&buf).into_owned())
}

fn default_codex_sessions_dir() -> PathBuf {
    let home = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME")).map(PathBuf::from).unwrap_or_default();
    home.join(".codex").join("sessions")
}

fn find_codex_cache_quota(cache_dir: Option<&str>) -> Result<ProviderQuota, SourceError> {
    let dir = match cache_dir.map(str::trim).filter(|s| !s.is_empty()) {
        Some(custom) => PathBuf::from(custom),
        None => default_codex_sessions_dir(),
    };
    if !dir.is_dir() {
        return Err(SourceError(format!("未找到目录 {}", dir.display())));
    }
    let mut files = Vec::new();
    collect_session_files(&dir, 0, &mut files);
    files.sort_by(|a, b| b.0.cmp(&a.0));
    for (_, path) in files.into_iter().take(12) {
        let Ok(tail) = read_tail(&path, 512 * 1024) else { continue };
        let Some(found) = extract_codex_rate_limits_from_jsonl(&tail) else { continue };
        if let Ok(quota) = parse_codex_rate_limits(&found) {
            return Ok(quota);
        }
    }
    Err(SourceError(format!("{} 中没有可用的 rate_limits 记录", dir.display())))
}

// Re-export helper for tests / callers that keep provider order stable.
#[allow(dead_code)]
fn _ordered(providers: &[ProviderQuota]) -> BTreeMap<&str, bool> {
    providers.iter().map(|p| (p.provider.as_str(), p.ok)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_agy_claude_style_windows() {
        let fixture = include_str!("../../../../tests/fixtures/agy_usage.json");
        let q = parse_agy_usage(fixture).unwrap();
        assert_eq!(q.provider, "AGY");
        assert!(q.ok);
        assert_eq!(q.plan.as_deref(), Some("Pro"));
        assert_eq!(q.bars.len(), 2);
        assert_eq!(q.bars[0].label, "5 小时额度");
        assert_eq!(q.bars[0].used_pct, 42.0);
        assert!(q.bars[0].detail.starts_with("已用 42% · "), "{}", q.bars[0].detail);
        assert_eq!(q.bars[1].label, "每周额度");
        assert_eq!(q.bars[1].used_pct, 18.5);
        assert!(q.bars[1].detail.starts_with("已用 19%"), "{}", q.bars[1].detail);
    }

    #[test]
    fn parses_agy_list_and_remaining_shapes() {
        let body = r#"{
            "plan_type": "plus",
            "quotas": [
                {"name": "5h limit", "used": 30, "limit": 100},
                {"label": "weekly", "remaining": 80, "limit": 100, "reset": "3 天后"}
            ]
        }"#;
        let q = parse_agy_usage(body).unwrap();
        assert_eq!(q.plan.as_deref(), Some("plus"));
        assert_eq!(q.bars[0].used_pct, 30.0);
        assert_eq!(q.bars[1].used_pct, 20.0);
        assert_eq!(q.bars[1].detail, "已用 20% · 3 天后 重置");
    }

    #[test]
    fn agy_logs_around_json_and_garbage() {
        let raw = "INFO starting\n{\"five_hour\": 12.5, \"plan\": \"free\"}\n";
        let json = extract_json_object(raw).unwrap();
        let q = parse_agy_usage(json).unwrap();
        assert_eq!(q.bars[0].used_pct, 12.5);
        assert!(parse_agy_usage("not json").is_err());
        assert!(parse_agy_usage(r#"{"hello":"world"}"#).is_err());
    }

    #[test]
    fn parses_codex_rate_limits_fixture() {
        let fixture = include_str!("../../../../tests/fixtures/codex_rate_limits.json");
        let value: Value = serde_json::from_str(fixture).unwrap();
        let q = parse_codex_rate_limits(&value).unwrap();
        assert_eq!(q.provider, "Codex");
        assert_eq!(q.plan.as_deref(), Some("plus"));
        assert_eq!(q.bars.len(), 2);
        assert_eq!(q.bars[0].label, "5 小时额度");
        assert_eq!(q.bars[0].used_pct, 23.0);
        assert_eq!(q.bars[1].label, "每周额度");
        assert_eq!(q.bars[1].used_pct, 41.0);
        assert_eq!(q.note.as_deref(), Some("Credits 余额 12.50"));
    }

    #[test]
    fn parses_codex_session_jsonl_cache() {
        let fixture = include_str!("../../../../tests/fixtures/codex_session.jsonl");
        let found = extract_codex_rate_limits_from_jsonl(fixture).expect("rate_limits entry");
        let q = parse_codex_rate_limits(&found).unwrap();
        assert_eq!(q.bars.len(), 2);
        assert_eq!(q.bars[0].used_pct, 12.5);
        assert_eq!(q.bars[0].label, "5 小时额度");
        assert_eq!(q.bars[1].used_pct, 35.0);
        assert_eq!(q.bars[1].label, "每周额度");
    }

    #[test]
    fn codex_missing_fields_are_errors() {
        assert!(parse_codex_rate_limits(&json!({"rateLimits": {"credits": {}}})).is_err());
        assert!(extract_codex_rate_limits_from_jsonl("{\"type\":\"x\"}\nnot json").is_none());
    }
}
