//! UI-thread state, event ingestion and user actions.

use std::collections::{HashMap, VecDeque};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, OnceLock};

use rune::{Tx, Waker, WindowHandle};

use crate::config::{AppConfig, CardKind, Mode};
use crate::engine::{self, Emit, EngineCmd};
use crate::model::{ModelSort, Snapshot, UiEvent, age_label, now_ms};

/// The primary window handle, stored once the first frame is ready so handlers
/// can hide, show and focus the window (drawer mode, tray menu, hotkey).
static WINDOW: OnceLock<Mutex<Option<WindowHandle>>> = OnceLock::new();

pub fn window() -> Option<WindowHandle> {
    WINDOW.get().and_then(|m| m.lock().ok().and_then(|g| g.clone()))
}

pub fn set_window(handle: WindowHandle) {
    let cell = WINDOW.get_or_init(|| Mutex::new(None));
    if let Ok(mut slot) = cell.lock() {
        *slot = Some(handle);
    }
}

/// Show, restore and activate the window, recreating it if the native window
/// was closed earlier (the app stays alive through the tray icon).
pub fn show_window(focus: bool) {
    if let Some(window) = window() {
        window.open();
        if focus {
            window.focus();
        }
    }
}

pub fn hide_window() {
    if let Some(window) = window() {
        window.hide();
    }
}

#[derive(Default)]
pub struct CardState {
    pub snapshot: Option<Snapshot>,
    pub loading: bool,
    /// Logical clock (`Tx::clock`) of the last accepted manual refresh.
    pub last_manual: Option<f64>,
}

impl CardState {
    pub fn payload(&self) -> Option<&crate::model::CardPayload> {
        self.snapshot.as_ref().and_then(|s| s.payload.as_ref())
    }

    pub fn updated_at(&self) -> Option<i64> {
        self.snapshot.as_ref().and_then(|s| s.updated_at_ms)
    }

    pub fn age_secs(&self, now_ms: i64) -> Option<i64> {
        self.updated_at().map(|t| ((now_ms - t) / 1000).max(0))
    }

    pub fn updated_label(&self, now_ms: i64) -> String {
        match (self.updated_at(), self.age_secs(now_ms)) {
            (Some(t), Some(age)) => format!("{} · {}", crate::model::clock_hms(t), age_label(age)),
            _ => "尚未更新".to_owned(),
        }
    }

    pub fn error(&self) -> Option<&str> {
        self.snapshot.as_ref().and_then(|s| s.error.as_deref())
    }

    pub fn from_cache(&self) -> bool {
        self.snapshot.as_ref().is_some_and(|s| s.from_cache)
    }
}

pub struct Inbox {
    queue: VecDeque<UiEvent>,
}

impl Inbox {
    fn new() -> Self {
        Self { queue: VecDeque::with_capacity(32) }
    }
}

pub struct State {
    pub cfg: Arc<AppConfig>,
    pub cfg_error: Option<String>,
    pub cfg_path: PathBuf,
    pub cards: HashMap<CardKind, CardState>,
    pub aa_sort: ModelSort,
    pub it_tab: usize,
    pub now_ms: i64,
    pub next_tick_at: f64,
    pub notice: Option<String>,
    notice_until: Option<f64>,
    pub focus: bool,
    pub using_cache: bool,
    /// One-shot engine wiring, consumed by `setup`.
    inbox: Option<Arc<Mutex<Inbox>>>,
    cmd_tx: Option<tokio::sync::mpsc::UnboundedSender<EngineCmd>>,
    cache_dir: PathBuf,
    started: bool,
}

impl State {
    pub fn new(cfg_path: PathBuf, cache_dir: PathBuf) -> Self {
        let mut cfg_error = None;
        let cfg = match std::fs::read_to_string(&cfg_path) {
            Ok(text) => match AppConfig::parse(&text) {
                Ok(cfg) => cfg,
                Err(err) => {
                    cfg_error = Some(format!("{err}，已回退内置默认配置"));
                    AppConfig::builtin()
                }
            },
            Err(_) => {
                // First launch: materialise the documented defaults next to the app.
                let builtin = AppConfig::builtin();
                if let Some(parent) = cfg_path.parent() {
                    let _ = std::fs::create_dir_all(parent);
                }
                let _ = std::fs::write(&cfg_path, crate::config::DEFAULT_CONFIG_TEXT);
                builtin
            }
        };
        let (cmd_tx, cmd_rx) = tokio::sync::mpsc::unbounded_channel();
        let cell = CMD_TX.get_or_init(|| Mutex::new(None));
        if let Ok(mut slot) = cell.lock() {
            *slot = Some(cmd_tx.clone());
        }
        let mut cards = HashMap::new();
        for kind in CardKind::ALL {
            cards.insert(kind, CardState::default());
        }
        let mut state = Self {
            cfg: Arc::new(cfg),
            cfg_error,
            cfg_path,
            cards,
            aa_sort: ModelSort::Intelligence,
            it_tab: 0,
            now_ms: now_ms(),
            next_tick_at: 0.0,
            notice: None,
            notice_until: None,
            focus: true,
            using_cache: false,
            inbox: Some(Arc::new(Mutex::new(Inbox::new()))),
            cmd_tx: Some(cmd_tx),
            cache_dir,
            started: false,
        };
        // The receiver half is parked until setup hands it to the engine thread.
        RECEIVER.with(|cell| *cell.borrow_mut() = Some(cmd_rx));
        state.notice = state.cfg_error.clone();
        state.notice_until = state.cfg_error.as_ref().map(|_| 60.0);
        state
    }

    pub fn card(&self, kind: CardKind) -> &CardState {
        static EMPTY: OnceLock<CardState> = OnceLock::new();
        self.cards.get(&kind).unwrap_or_else(|| EMPTY.get_or_init(CardState::default))
    }

    /// Spawn the background engine and connect its event sink to the UI inbox.
    pub fn setup(&mut self, waker: Waker) {
        if self.started {
            return;
        }
        self.started = true;
        let Some(inbox) = self.inbox.clone() else { return };
        let cmd_rx = RECEIVER.with(|cell| cell.borrow_mut().take());
        let sink: Emit = Arc::new(move |event: UiEvent| {
            if let Ok(mut guard) = inbox.lock() {
                if guard.queue.len() > 512 {
                    guard.queue.pop_front();
                }
                guard.queue.push_back(event);
            }
            waker();
        });
        if let Some(cmd_rx) = cmd_rx {
            engine::spawn(self.cfg.clone(), self.cfg_path.clone(), self.cache_dir.clone(), sink, cmd_rx);
        }
    }

    pub fn cmd(&self, cmd: EngineCmd) {
        if let Some(tx) = &self.cmd_tx {
            let _ = tx.send(cmd);
        }
    }

    /// Drain engine events into state. Returns true when something visible changed.
    pub fn ingest(&mut self) -> bool {
        let Some(inbox) = &self.inbox else { return false };
        let events: Vec<UiEvent> = match inbox.lock() {
            Ok(mut guard) => guard.queue.drain(..).collect(),
            Err(_) => return false,
        };
        let mut changed = false;
        for event in events {
            match event {
                UiEvent::CardLoading { id } => {
                    if let Some(kind) = kind_by_id(&id) {
                        let card = self.cards.entry(kind).or_default();
                        if !card.loading {
                            card.loading = true;
                            changed = true;
                        }
                    }
                }
                UiEvent::CardUpdated { id, snapshot } => {
                    if let Some(kind) = kind_by_id(&id) {
                        let card = self.cards.entry(kind).or_default();
                        card.loading = false;
                        if snapshot.from_cache {
                            self.using_cache = true;
                        }
                        card.snapshot = Some(snapshot);
                        self.now_ms = now_ms();
                        changed = true;
                    }
                }
                UiEvent::Config { config, error } => {
                    match error {
                        Some(err) => {
                            self.cfg_error = Some(err.clone());
                            self.notice = Some(err);
                            self.notice_until = Some(8.0);
                        }
                        None => {
                            self.cfg_error = None;
                            self.cfg = config;
                            self.notice = Some("配置已热重载".into());
                            self.notice_until = Some(4.0);
                        }
                    }
                    changed = true;
                }
                UiEvent::Tick => {}
            }
        }
        changed
    }

    pub fn set_notice(&mut self, text: impl Into<String>, now: f64, secs: f64) {
        self.notice = Some(text.into());
        self.notice_until = Some(now + secs);
    }

    /// Expire timed notices and the tick counter. Returns true when state changed.
    pub fn advance_clock(&mut self, t: f64) -> bool {
        if let Some(until) = self.notice_until
            && t >= until
        {
            self.notice = None;
            self.notice_until = None;
            return true;
        }
        false
    }

    /// Ask the engine to refresh one card, respecting the configured cooldown.
    pub fn refresh_card(&mut self, kind: CardKind, now: f64) {
        let cooldown = self.cfg.ui.cooldown_ms as f64 / 1000.0;
        let card = self.cards.entry(kind).or_default();
        if let Some(last) = card.last_manual {
            let left = cooldown - (now - last);
            if left > 0.0 {
                self.set_notice(format!("刷新太频繁，请 {:.1} 秒后再试", left.max(0.1)), now, 2.0);
                return;
            }
        }
        card.last_manual = Some(now);
        card.loading = true;
        self.cmd(EngineCmd::Refresh(kind.id().to_owned()));
    }

    pub fn refresh_all(&mut self, now: f64) {
        let cooldown = self.cfg.ui.cooldown_ms as f64 / 1000.0;
        let mut any = false;
        for kind in CardKind::ALL {
            if !self.cfg.card(kind).enabled {
                continue;
            }
            let card = self.cards.entry(kind).or_default();
            let blocked = card.last_manual.is_some_and(|last| now - last < cooldown);
            if blocked {
                continue;
            }
            card.last_manual = Some(now);
            card.loading = true;
            any = true;
        }
        if any {
            self.cmd(EngineCmd::RefreshAll);
            self.set_notice("正在刷新全部卡片…", now, 3.0);
        } else {
            self.set_notice("刚刚已刷新，请稍候再试", now, 2.0);
        }
    }
}

static CMD_TX: OnceLock<Mutex<Option<tokio::sync::mpsc::UnboundedSender<EngineCmd>>>> = OnceLock::new();
static QUIT_HOOK: OnceLock<Mutex<Option<Box<dyn Fn() + Send + Sync>>>> = OnceLock::new();

/// Send an engine command from outside the UI thread (tray menu, hotkey helpers).
pub fn post(cmd: EngineCmd) {
    let sender = CMD_TX.get().and_then(|cell| cell.lock().ok()).and_then(|guard| guard.clone());
    if let Some(tx) = sender {
        let _ = tx.send(cmd);
    }
}

/// Remember how to quit the app from the tray menu.
pub fn set_quit_hook<S: 'static>(handle: rune::AppHandle<S>) {
    let hook: Box<dyn Fn() + Send + Sync> = Box::new(move || handle.quit());
    let cell = QUIT_HOOK.get_or_init(|| Mutex::new(None));
    if let Ok(mut slot) = cell.lock() {
        *slot = Some(hook);
    }
}

pub fn request_quit() {
    if let Some(cell) = QUIT_HOOK.get() {
        if let Ok(guard) = cell.lock() {
            if let Some(hook) = guard.as_ref() {
                hook();
            }
        }
    }
}

thread_local! {
    /// The tokio receiver is created in `State::new` (UI thread) and moved to the
    /// engine in `setup`, so it waits in a thread-local until then.
    static RECEIVER: std::cell::RefCell<Option<tokio::sync::mpsc::UnboundedReceiver<EngineCmd>>> =
        const { std::cell::RefCell::new(None) };
}

pub fn kind_by_id(id: &str) -> Option<CardKind> {
    CardKind::ALL.into_iter().find(|k| k.id() == id)
}

pub fn card_visible(cfg: &AppConfig, kind: CardKind) -> bool {
    cfg.card(kind).enabled
}

/// Handle a key outside any focused control. Returns true when consumed.
pub fn on_key(s: &mut State, ev: &rune::KeyEvent, tx: &mut Tx) -> bool {
    match &ev.key {
        rune::Key::Text(t) if t.eq_ignore_ascii_case("r") && !ev.mods.ctrl && !ev.mods.alt && !ev.mods.cmd => {
            s.refresh_all(tx.clock());
            true
        }
        rune::Key::Escape => {
            if s.cfg.ui.mode == Mode::Drawer {
                hide_window();
            }
            true
        }
        _ if ev.is_command('q') => {
            tx.quit();
            true
        }
        _ => false,
    }
}

/// Deterministic sample data for `--scene demo` snapshots and visual review.
pub fn seed_demo(s: &mut State) {
    use crate::model::*;
    use crate::config::*;
    s.cfg = Arc::new(AppConfig::builtin());
    s.cfg_error = None;
    s.notice = None;
    s.aa_sort = ModelSort::Intelligence;
    s.it_tab = 0;
    let now = now_ms();
    s.now_ms = now;
    let mut put = |kind: CardKind, payload: CardPayload, age_secs: i64| {
        let card = s.cards.entry(kind).or_default();
        card.loading = false;
        card.last_manual = None;
        card.snapshot = Some(Snapshot::fresh(payload, now - age_secs * 1000));
    };
    let q = |symbol: &str, name: &str, tag: &str, price: &str, chg: &str, pct: Option<f64>, url: &str| QuoteRow {
        symbol: symbol.into(), name: name.into(), tag: Some(tag.into()), price: price.into(),
        change_text: Some(chg.into()), change_pct: pct, url: Some(url.into()),
    };
    put(CardKind::Stocks, CardPayload::Quotes(QuotesBoard { groups: vec![QuoteGroup { label: "自选行情".into(), rows: vec![
        q("600519", "贵州茅台", "沪A", "1,498.12", "+11.72 +0.79%", Some(0.79), "https://gu.qq.com/sh600519/gp"),
        q("00700", "腾讯控股", "港股", "612.50", "+4.50 +0.74%", Some(0.74), "https://gu.qq.com/hk00700/gp"),
        q("AAPL", "苹果", "美股", "278.30", "+2.20 +0.80%", Some(0.80), "https://gu.qq.com/usAAPL/gp"),
        q("000001", "上证指数", "指数", "3,521.46", "+19.35 +0.55%", Some(0.55), "https://gu.qq.com/sh000001/gp"),
    ] }], note: Some("来源：腾讯行情 · 交易时段内每 20 秒轮询".into()) }), 8);
    put(CardKind::Gold, CardPayload::Quotes(QuotesBoard { groups: vec![
        QuoteGroup { label: "国际现货".into(), rows: vec![q("XAU", "伦敦金现货", "XAU", "3,707.35", "+12.70 +0.34%", Some(0.34), "https://finance.sina.com.cn")] },
        QuoteGroup { label: "上海黄金交易所".into(), rows: vec![q("AU9999", "上金所 Au99.99", "Au99.99", "800.80", "+3.33 +0.42%", Some(0.42), "https://finance.sina.com.cn")] },
    ], note: Some("来源：新浪财经 · 现货金 / 上金所".into()) }), 21);
    put(CardKind::Funds, CardPayload::Funds(FundsBoard { rows: vec![
        FundRow { code: "161725".into(), name: "招商中证白酒".into(), value_text: "0.7280".into(), change_pct: Some(0.64), detail: "161725 · 估值 12-18 15:00 · 净值 0.7234".into(), estimated: true, url: "https://fund.eastmoney.com/161725.html".into() },
        FundRow { code: "110022".into(), name: "易方达消费行业".into(), value_text: "3.4120".into(), change_pct: Some(-0.37), detail: "110022 · 估值 12-18 15:00 · 净值 3.4247".into(), estimated: true, url: "https://fund.eastmoney.com/110022.html".into() },
        FundRow { code: "005827".into(), name: "易方达蓝筹精选".into(), value_text: "1.8654".into(), change_pct: Some(1.12), detail: "005827 · 估值 12-18 15:00 · 净值 1.8447".into(), estimated: true, url: "https://fund.eastmoney.com/005827.html".into() },
    ], note: Some("来源：天天基金 · 盘中估值".into()) }), 63);
    put(CardKind::Fx, CardPayload::Quotes(QuotesBoard { groups: vec![QuoteGroup { label: "基准 USD".into(), rows: vec![
        q("USDCNY", "美元 → 人民币", "USD/CNY", "6.7051", "", None, "https://www.google.com/finance/quote/USD-CNY"),
        q("USDJPY", "美元 → 日元", "USD/JPY", "161.1900", "", None, "https://www.google.com/finance/quote/USD-JPY"),
        q("USDHKD", "美元 → 港币", "USD/HKD", "7.8334", "", None, "https://www.google.com/finance/quote/USD-HKD"),
        q("USDEUR", "美元 → 欧元", "USD/EUR", "0.9336", "", None, "https://www.google.com/finance/quote/USD-EUR"),
    ] }], note: Some("来源：Frankfurter（ECB 参考汇率）· 2026-12-17".into()) }), 420);
    let v = |name: &str, version: &str, prev: Option<&str>| VersionRow { name: name.into(), version: version.into(), previous: prev.map(str::to_owned), changed: prev.is_some(), url: format!("https://www.npmjs.com/package/{name}") };
    put(CardKind::Npm, CardPayload::Versions(vec![
        v("typescript", "5.9.3", None), v("vite", "6.0.1", Some("6.0.0")), v("react", "19.2.0", None), v("pnpm", "10.12.4", Some("10.11.0")),
    ]), 720);
    let h = |title: &str, meta: &str, url: &str| Headline { title: title.into(), meta: meta.into(), url: url.into() };
    put(CardKind::Hn, CardPayload::Headlines(NewsBoard { tabs: vec![HeadlineTab { label: "Front Page".into(), items: vec![
        h("Show HN: A tiny GPU profiler in Rust", "412 分 · 128 评论 · 3 小时前", "https://example.com/gpu-profiler"),
        h("The hidden cost of convenience in desktop widgets", "287 分 · 96 评论 · 4 小时前", "https://example.org/hidden-cost"),
        h("Ask HN: What are you working on this week?", "88 分 · 54 评论 · 5 小时前", "https://news.ycombinator.com/item?id=42420002"),
        h("A visual tour of the Fourier transform", "210 分 · 33 评论 · 6 小时前", "https://example.org/fourier"),
        h("Why SQLite is eating the edge", "176 分 · 71 评论 · 7 小时前", "https://example.net/sqlite-edge"),
    ] }], note: Some("来源：HN Algolia · front_page".into()) }), 132);
    put(CardKind::It, CardPayload::Headlines(NewsBoard { tabs: vec![
        HeadlineTab { label: "HF 论文".into(), items: vec![
            h("Most Upvoted Paper: Sparse Attention at Scale", "42 赞 · 5 评论 · 2026-12-17", "https://huggingface.co/papers/2612.00002"),
            h("Second Paper: Better Tokenizers for Code", "10 赞 · 3 评论 · 2026-12-17", "https://huggingface.co/papers/2612.00001"),
            h("Third Paper: Efficient Speculative Decoding", "8 赞 · 2 评论 · 2026-12-17", "https://huggingface.co/papers/2612.00003"),
            h("Fourth Paper: Multimodal Retrieval Benchmarks", "6 赞 · 1 评论 · 2026-12-17", "https://huggingface.co/papers/2612.00004"),
        ] },
        HeadlineTab { label: "Lobsters".into(), items: vec![
            h("Magnolia, a free post-quantum CA operated in Europe", "104 分 · 4 评论 · #cryptography", "https://blog.magnolia-ca.eu/hello/"),
            h("Text post: what I learned rewriting my blog engine", "12 分 · 9 评论", "https://lobste.rs/s/abc123/text_post"),
        ] },
    ], note: Some("来源：Hugging Face Daily Papers · Lobste.rs".into()) }), 380);
    let m = |name: &str, creator: &str, intel: f64, speed: f64, price: f64| ModelRow { name: name.into(), creator: creator.into(), url: Some("https://artificialanalysis.ai/".into()), intelligence: Some(intel), speed: Some(speed), price: Some(price) };
    put(CardKind::Aa, CardPayload::Models(ModelBoard { rows: vec![
        m("GPT-5", "OpenAI", 72.4, 118.0, 1.25),
        m("Gemini Pro", "Google", 70.1, 140.0, 2.00),
        m("Claude Sonnet", "Anthropic", 68.0, 95.0, 3.10),
        m("Llama 4", "Meta", 58.3, 210.0, 0.40),
        m("DeepSeek V3", "DeepSeek", 61.2, 88.0, 0.55),
        m("Qwen Max", "Alibaba", 60.4, 102.0, 0.80),
    ], note: Some("6 个模型 · 本地排序 · 缓存 6 小时".into()) }), 900);
    put(CardKind::Quota, CardPayload::Quotas(vec![
        ProviderQuota { provider: "AGY".into(), plan: Some("Pro".into()), bars: vec![
            QuotaBar { label: "5 小时额度".into(), used_pct: 42.0, detail: "已用 42% · 17:00 重置".into() },
            QuotaBar { label: "每周额度".into(), used_pct: 18.5, detail: "已用 19% · 12-22 00:00 重置".into() },
        ], note: None, ok: true },
        ProviderQuota { provider: "Codex".into(), plan: Some("plus".into()), bars: vec![
            QuotaBar { label: "5 小时额度".into(), used_pct: 23.0, detail: "已用 23% · 17:00 重置".into() },
            QuotaBar { label: "每周额度".into(), used_pct: 41.0, detail: "已用 41% · 12-22 00:00 重置".into() },
        ], note: Some("Credits 余额 12.50".into()), ok: true },
    ]), 75);
    let _ = Mode::Float;
    let _ = BackdropCfg::Acrylic;
}
