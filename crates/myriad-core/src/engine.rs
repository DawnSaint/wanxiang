//! Background data engine.
//!
//! One Tokio runtime owns eight independent card loops. Each loop sleeps on its
//! own interval, wakes early for a manual refresh, keeps the previous payload
//! when a fetch fails, and persists snapshots so the next launch paints instantly.
//! The UI thread only ever sees [`UiEvent`]s delivered over a channel.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use tokio::sync::{Notify, mpsc};

use crate::config::{AppConfig, CardKind, Mode};
use crate::model::{CardPayload, Snapshot, UiEvent, annotate_versions, now_ms};
use crate::sources::{self, http::HttpClient};

/// Thread-safe sink that hands an event to the UI thread and wakes its poll hook.
pub type Emit = Arc<dyn Fn(UiEvent) + Send + Sync>;

/// Commands the UI sends to the engine.
#[derive(Clone, Debug)]
pub enum EngineCmd {
    /// Refresh one card (its `CardKind::id()`), bypassing the interval.
    Refresh(String),
    /// Refresh every enabled card.
    RefreshAll,
    /// Re-read `sources.toml` now instead of waiting for the file watcher.
    ReloadConfig,
    /// Apply a configuration already updated and saved by the in-app editor.
    ApplyConfig(Arc<AppConfig>),
}

/// Fixed per-user configuration directory (independent of current working
/// directory or executable location).
pub fn config_dir() -> PathBuf {
    #[cfg(windows)]
    {
        if let Some(dir) = std::env::var_os("LOCALAPPDATA").filter(|v| !v.is_empty()) {
            return PathBuf::from(dir).join("Myriad");
        }
        if let Some(dir) = std::env::var_os("APPDATA").filter(|v| !v.is_empty()) {
            return PathBuf::from(dir).join("Myriad");
        }
    }
    #[cfg(not(windows))]
    {
        if let Some(dir) = std::env::var_os("XDG_CONFIG_HOME").filter(|v| !v.is_empty()) {
            return PathBuf::from(dir).join("myriad");
        }
        if let Some(home) = std::env::var_os("HOME").filter(|v| !v.is_empty()) {
            return PathBuf::from(home).join(".config").join("myriad");
        }
    }
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
    {
        return dir.to_path_buf();
    }
    std::env::current_dir().unwrap_or_default()
}

/// Resolve where `sources.toml` lives: `MYRIAD_CONFIG` if set, otherwise the
/// fixed per-user configuration directory (`%LOCALAPPDATA%\Myriad\sources.toml`
/// on Windows).
pub fn config_path() -> PathBuf {
    if let Some(p) = std::env::var_os("MYRIAD_CONFIG").filter(|v| !v.is_empty()) {
        return PathBuf::from(p);
    }
    config_dir().join("sources.toml")
}

/// Local snapshot cache folder (never inside the source tree when installed).
pub fn cache_dir() -> PathBuf {
    if let Some(dir) = std::env::var_os("LOCALAPPDATA").filter(|v| !v.is_empty()) {
        return PathBuf::from(dir).join("Myriad").join("cache");
    }
    if let Some(home) = std::env::var_os("HOME").filter(|v| !v.is_empty()) {
        return PathBuf::from(home).join(".cache").join("myriad");
    }
    std::env::temp_dir().join("myriad-cache")
}

fn cache_file(dir: &Path, kind: CardKind) -> PathBuf {
    dir.join(format!("{}.json", kind.id()))
}

fn read_cache(dir: &Path, kind: CardKind) -> Option<Snapshot> {
    let text = std::fs::read_to_string(cache_file(dir, kind)).ok()?;
    let mut snap: Snapshot = serde_json::from_str(&text).ok()?;
    snap.error = None;
    snap.from_cache = true;
    snap.payload.as_ref()?;
    Some(snap)
}

fn write_cache(dir: &Path, kind: CardKind, snapshot: &Snapshot) {
    let Ok(json) = serde_json::to_vec(snapshot) else { return };
    let _ = std::fs::create_dir_all(dir);
    let path = cache_file(dir, kind);
    let tmp = dir.join(format!("{}.json.tmp", kind.id()));
    if std::fs::write(&tmp, json).is_ok() {
        let _ = std::fs::rename(&tmp, &path);
    }
}

/// Fingerprint of everything that affects one card's fetch, so a reload only
/// restarts the cards whose fetch inputs actually changed (ignoring UI-only fields
/// like card titles, order, or AA column visibility).
fn fingerprint(kind: CardKind, cfg: &AppConfig) -> String {
    let value = match kind {
        CardKind::Stocks => serde_json::to_value((&cfg.stocks.enabled, &cfg.stocks.interval_secs, &cfg.stocks.symbols)),
        CardKind::Gold => serde_json::to_value((
            &cfg.gold.enabled,
            &cfg.gold.interval_secs,
            &cfg.gold.show_xau,
            &cfg.gold.show_sge,
            &cfg.gold.xau_name,
            &cfg.gold.sge_name,
            &cfg.gold.sge_code,
        )),
        CardKind::Funds => serde_json::to_value((&cfg.funds.enabled, &cfg.funds.interval_secs, &cfg.funds.watch)),
        CardKind::Fx => serde_json::to_value((&cfg.fx.enabled, &cfg.fx.interval_secs, &cfg.fx.base, &cfg.fx.quotes)),
        CardKind::Npm => serde_json::to_value((&cfg.npm.enabled, &cfg.npm.interval_secs, &cfg.npm.packages)),
        CardKind::Hn => serde_json::to_value((&cfg.hn.enabled, &cfg.hn.interval_secs, &cfg.hn.limit)),
        CardKind::It => serde_json::to_value((
            &cfg.it.enabled,
            &cfg.it.interval_secs,
            &cfg.it.show_hf,
            &cfg.it.show_lobsters,
            &cfg.it.hf_limit,
            &cfg.it.lobsters_limit,
        )),
        CardKind::Aa => serde_json::to_value((
            &cfg.aa.enabled,
            &cfg.aa.interval_secs,
            &cfg.aa.cache_ttl_secs,
            &cfg.aa.api_key_env,
            &cfg.aa.api_key,
            &cfg.aa.base_url,
        )),
    };
    value.map(|v| v.to_string()).unwrap_or_default()
}

struct Running {
    fingerprint: String,
    notify: Arc<Notify>,
    task: tokio::task::JoinHandle<()>,
}

struct Engine {
    cfg: Arc<AppConfig>,
    ui: Emit,
    cache: PathBuf,
    http: Arc<HttpClient>,
    last: HashMap<CardKind, Snapshot>,
    running: HashMap<CardKind, Running>,
}

impl Engine {
    fn emit(&self, event: UiEvent) {
        (self.ui)(event);
    }

    fn notify_card(&self, kind: CardKind) {
        if let Some(run) = self.running.get(&kind) {
            run.notify.notify_one();
        }
    }

    fn refresh(&self, id: &str) {
        if id.eq_ignore_ascii_case("all") {
            for run in self.running.values() {
                run.notify.notify_one();
            }
            return;
        }
        if let Some(kind) = CardKind::ALL.into_iter().find(|k| k.id().eq_ignore_ascii_case(id)) {
            self.notify_card(kind);
        }
    }

    /// Apply a new configuration: keep unchanged cards running, abort removed
    /// or changed ones, and start newly enabled cards.
    fn apply_config(&mut self, cfg: Arc<AppConfig>) {
        self.cfg = cfg;
        for kind in CardKind::ALL {
            let meta = self.cfg.card(kind);
            let fp = fingerprint(kind, &self.cfg);
            let changed = self.running.get(&kind).is_some_and(|r| r.fingerprint != fp);
            if changed || !meta.enabled {
                if let Some(old) = self.running.remove(&kind) {
                    old.task.abort();
                }
            }
            if meta.enabled && !self.running.contains_key(&kind) {
                let initial = self.last.get(&kind).cloned().or_else(|| read_cache(&self.cache, kind));
                if let Some(snap) = &initial {
                    self.last.insert(kind, snap.clone());
                }
                let notify = Arc::new(Notify::new());
                let cfg = self.cfg.clone();
                let ui = self.ui.clone();
                let cache = self.cache.clone();
                let http = self.http.clone();
                let task = tokio::spawn(card_loop(kind, cfg, http, ui, cache, initial, notify.clone(), changed));
                self.running.insert(kind, Running { fingerprint: fp, notify, task });
            }
        }
    }

    fn reload_from_disk(&mut self, path: &Path) {
        match AppConfig::load(path) {
            Ok(cfg) => {
                let cfg = Arc::new(cfg);
                self.apply_config(cfg.clone());
                self.emit(UiEvent::Config { config: cfg, error: None });
            }
            Err(err) => {
                // Keep running with the last good configuration.
                self.emit(UiEvent::Config { config: self.cfg.clone(), error: Some(err.to_string()) });
            }
        }
    }
}

async fn card_loop(
    kind: CardKind,
    cfg: Arc<AppConfig>,
    http: Arc<HttpClient>,
    ui: Emit,
    cache: PathBuf,
    initial: Option<Snapshot>,
    notify: Arc<Notify>,
    force_initial: bool,
) {
    let id = kind.id().to_owned();
    let interval = Duration::from_secs(cfg.card(kind).interval_secs.max(1));
    let ttl_ms = (cfg.cache_ttl_secs(kind) as i64) * 1000;
    let mut last: Option<Snapshot> = initial;
    let mut forced = force_initial;

    loop {
        let now = now_ms();
        let fresh_until = last.as_ref().and_then(|s| s.updated_at_ms).map(|t| t + ttl_ms).unwrap_or(0);
        let need_fetch = forced || ttl_ms == 0 || now >= fresh_until;
        forced = false;

        if need_fetch {
            (ui)(UiEvent::CardLoading { id: id.clone() });
            let source = sources::build(kind, &cfg, http.clone());
            let result = tokio::task::spawn_blocking(move || source.fetch()).await;

            let mut error_note = None;
            let mut fetched_payload = None;
            match result {
                Ok(Ok(payload)) => fetched_payload = Some(payload),
                Ok(Err(err)) => error_note = Some(err.0),
                Err(join) => error_note = Some(format!("后台任务异常: {join}")),
            }

            let snapshot = match (fetched_payload, error_note) {
                (Some(mut payload), _) => {
                    if let CardPayload::Versions(rows) = &mut payload {
                        let prev = last.as_ref().and_then(|s| s.payload.as_ref());
                        annotate_versions(rows, prev);
                    }
                    let snap = Snapshot::fresh(payload, now_ms());
                    write_cache(&cache, kind, &snap);
                    snap
                }
                (None, Some(err)) => {
                    let snap = match last.clone() {
                        Some(prev) if prev.has_data() => prev.stale_with_error(err),
                        _ => Snapshot::failed(err),
                    };
                    snap
                }
                (None, None) => Snapshot::failed("未知错误".into()),
            };
            let has_payload = snapshot.has_data();
            last = Some(snapshot.clone());
            (ui)(UiEvent::CardUpdated { id: id.clone(), snapshot });
            if !has_payload {
                // Nothing good to cache; retry on the next interval.
                forced = false;
            }
        }

        // Sleep until the next interval tick, the AA cache expiry, or a manual refresh.
        let now = now_ms();
        let interval_ms = interval.as_millis().min(i64::MAX as u128) as i64;
        // A TTL source shortens the wait only when we actually hold fresh data;
        // a failed first fetch (no timestamp yet) must wait the full interval.
        let delay_ms = match last.as_ref().and_then(|s| s.updated_at_ms) {
            Some(_) if ttl_ms > 0 => (fresh_until - now).max(0).min(interval_ms).max(200),
            _ => interval_ms,
        };
        let sleep = tokio::time::sleep(Duration::from_millis(delay_ms as u64));
        tokio::pin!(sleep);
        tokio::select! {
            _ = &mut sleep => {}
            _ = notify.notified() => { forced = true; }
        }
    }
}

fn modified_stamp(path: &Path) -> Option<(SystemTime, u64)> {
    let meta = std::fs::metadata(path).ok()?;
    let modified = meta.modified().unwrap_or(UNIX_EPOCH);
    Some((modified, meta.len()))
}

/// Start the background engine thread. Returns the command sender for the UI.
pub fn spawn(
    cfg: Arc<AppConfig>,
    config_path: PathBuf,
    cache: PathBuf,
    ui: Emit,
    cmd_rx: mpsc::UnboundedReceiver<EngineCmd>,
) {
    std::thread::Builder::new()
        .name("myriad-engine".into())
        .spawn(move || {
            let runtime = match tokio::runtime::Builder::new_multi_thread()
                .worker_threads(2)
                .enable_all()
                .thread_name("myriad-io")
                .build()
            {
                Ok(rt) => rt,
                Err(err) => {
                    (ui)(UiEvent::Config {
                        config: Arc::new(AppConfig::builtin()),
                        error: Some(format!("无法启动数据引擎: {err}")),
                    });
                    return;
                }
            };
            runtime.block_on(run(cfg, config_path, cache, ui, cmd_rx));
        })
        .ok();
}

async fn run(
    cfg: Arc<AppConfig>,
    config_path: PathBuf,
    cache: PathBuf,
    ui: Emit,
    mut cmd_rx: mpsc::UnboundedReceiver<EngineCmd>,
) {
    // Replay cached snapshots so the first frame already has data.
    let mut last = HashMap::new();
    for kind in CardKind::ALL {
        if let Some(snap) = read_cache(&cache, kind) {
            (ui)(UiEvent::CardUpdated { id: kind.id().to_owned(), snapshot: snap.clone() });
            last.insert(kind, snap);
        }
    }

    let mut engine = Engine {
        cfg: cfg.clone(),
        ui: ui.clone(),
        cache,
        http: Arc::new(HttpClient::new()),
        last,
        running: HashMap::new(),
    };
    engine.apply_config(cfg);

    // send a note if the config mode doesn't match runtime window shell (UI shows it)
    let _ = Mode::Float;

    let watch = engine.cfg.ui.hot_reload;
    let mut stamp = modified_stamp(&config_path);
    let mut watch_tick = tokio::time::interval(Duration::from_millis(1000));
    watch_tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);

    loop {
        tokio::select! {
            cmd = cmd_rx.recv() => {
                match cmd {
                    Some(EngineCmd::Refresh(id)) => engine.refresh(&id),
                    Some(EngineCmd::RefreshAll) => engine.refresh("all"),
                    Some(EngineCmd::ReloadConfig) => {
                        engine.reload_from_disk(&config_path);
                        stamp = modified_stamp(&config_path);
                    }
                    Some(EngineCmd::ApplyConfig(new_cfg)) => {
                        engine.apply_config(new_cfg);
                        stamp = modified_stamp(&config_path);
                    }
                    None => break,
                }
            }
            _ = watch_tick.tick(), if watch => {
                let now = modified_stamp(&config_path);
                if now != stamp && now.is_some() {
                    // Debounce editors that write in two steps (truncate, then write).
                    tokio::time::sleep(Duration::from_millis(150)).await;
                    stamp = modified_stamp(&config_path);
                    engine.reload_from_disk(&config_path);
                } else {
                    stamp = now;
                }
            }
            _ = std::future::pending::<()>(), if !watch => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_config_path_lives_under_user_dir() {
        let dir = config_dir();
        assert_eq!(dir.join("sources.toml"), config_dir().join("sources.toml"));
        #[cfg(windows)]
        if let Some(local) = std::env::var_os("LOCALAPPDATA").filter(|v| !v.is_empty()) {
            assert_eq!(dir, PathBuf::from(local).join("Myriad"));
        }
    }
}
