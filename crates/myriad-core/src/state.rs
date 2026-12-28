//! UI-thread state, event ingestion and user actions.

use std::collections::{HashMap, VecDeque};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, OnceLock};

use rune::{Tx, Waker, WindowHandle};

use crate::config::{Anchor, AppConfig, CardKind, Mode};
use crate::editor::{ConfigEditor, EditorTab};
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
        if crate::desktop::is_pinned() {
            crate::desktop::enforce_pin(&window);
        } else if focus {
            window.focus();
        }
    }
}

pub fn hide_window() {
    if let Some(window) = window() {
        window.hide();
    }
}

/// UI-thread shell actions triggered from outside `view()` (e.g. tray menu) or
/// from hot-reloaded `cdylib` UI handlers so Win32/tray globals stay host-owned.
#[derive(Clone, Copy, Debug)]
pub enum UiAction {
    HideWindow,
    TogglePin,
    ToggleClickThrough,
    SetAnchor(Anchor),
    ResetPosition,
    OpenConfig,
    Quit,
}

static PENDING_ACTIONS: OnceLock<Mutex<VecDeque<UiAction>>> = OnceLock::new();
static UI_WAKER: OnceLock<Mutex<Option<Waker>>> = OnceLock::new();
static TRAY_SYNC: OnceLock<Mutex<Option<Box<dyn Fn(bool, bool) + Send + Sync>>>> = OnceLock::new();

pub fn post_action(action: UiAction) {
    let cell = PENDING_ACTIONS.get_or_init(|| Mutex::new(VecDeque::new()));
    if let Ok(mut queue) = cell.lock() {
        queue.push_back(action);
    }
    let waker = UI_WAKER.get().and_then(|m| m.lock().ok()).and_then(|g| g.clone());
    if let Some(wake) = waker {
        wake();
    } else if matches!(action, UiAction::Quit) {
        request_quit();
    }
}

pub fn set_tray_sync_hook(hook: impl Fn(bool, bool) + Send + Sync + 'static) {
    let cell = TRAY_SYNC.get_or_init(|| Mutex::new(None));
    if let Ok(mut slot) = cell.lock() {
        *slot = Some(Box::new(hook));
    }
}

fn notify_tray_sync(pinned: bool, click_through: bool) {
    if let Some(cell) = TRAY_SYNC.get()
        && let Ok(guard) = cell.lock()
        && let Some(hook) = guard.as_ref()
    {
        hook(pinned, click_through);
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
    pub editor: ConfigEditor,
    pub aa_sort: ModelSort,
    pub it_tab: usize,
    pub now_ms: i64,
    pub next_tick_at: f64,
    pub notice: Option<String>,
    notice_until: Option<f64>,
    pub focus: bool,
    pub using_cache: bool,
    pub desktop_pinned: bool,
    pub click_through: bool,
    pub demo_mode: bool,
    last_dock_width: f32,
    shell_queue: VecDeque<UiAction>,
    /// One-shot engine wiring, consumed by `setup`.
    inbox: Option<Arc<Mutex<Inbox>>>,
    cmd_tx: Option<tokio::sync::mpsc::UnboundedSender<EngineCmd>>,
    cache_dir: PathBuf,
    started: bool,
}

impl State {
    /// Bump manually when changing a semantic `State` invariant that preserves all field
    /// sizes, alignments, and offsets.
    pub const SCHEMA_EPOCH: u64 = 1;

    /// Deterministic 64-bit schema fingerprint covering `State` (all public + private field
    /// offsets, size, alignment) and all nested config/editor/model types crossing the
    /// `rune dev --cdylib` host <-> DLL boundary.
    pub const SCHEMA_HASH: u64 = compute_state_schema_hash();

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
        let desktop_pinned = cfg.ui.mode == Mode::Desktop;
        let click_through = cfg.ui.click_through;
        let aa_sort = cfg.aa.default_sort;
        let last_dock_width = crate::desktop::desktop_logical_width(&cfg);
        let editor = ConfigEditor::new(&cfg);
        let mut state = Self {
            cfg: Arc::new(cfg),
            cfg_error,
            cfg_path,
            cards,
            editor,
            aa_sort,
            it_tab: 0,
            now_ms: now_ms(),
            next_tick_at: 0.0,
            notice: None,
            notice_until: None,
            focus: true,
            using_cache: false,
            desktop_pinned,
            click_through,
            demo_mode: false,
            last_dock_width,
            shell_queue: VecDeque::new(),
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
        let waker_cell = UI_WAKER.get_or_init(|| Mutex::new(None));
        if let Ok(mut slot) = waker_cell.lock() {
            *slot = Some(waker.clone());
        }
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
        if self.demo_mode {
            return false;
        }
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
                            self.aa_sort = config.aa.default_sort;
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

    /// Queue a window/tray shell action to run on the host EXE inside `sync_window_shell`.
    /// This keeps Win32 subclassing and tray globals isolated to the host process across
    /// `rune dev --cdylib` hot reloads.
    pub fn queue_action(&mut self, action: UiAction) {
        self.shell_queue.push_back(action);
    }

    /// Keeps desktop pinning, click-through state and window position in sync on the UI thread.
    pub fn sync_window_shell(&mut self, t: f64, tx: &mut Tx) -> bool {
        let mut changed = false;

        // 1. Drain tray/external UI actions plus any actions queued by UI/cdylib handlers.
        let mut actions: Vec<UiAction> = PENDING_ACTIONS
            .get()
            .and_then(|cell| cell.lock().ok().map(|mut q| q.drain(..).collect()))
            .unwrap_or_default();
        actions.extend(self.shell_queue.drain(..));
        for action in actions {
            match action {
                UiAction::HideWindow => {
                    hide_window();
                    self.focus = false;
                    changed = true;
                }
                UiAction::TogglePin => {
                    self.toggle_pin(t);
                    changed = true;
                }
                UiAction::ToggleClickThrough => {
                    self.toggle_click_through(t);
                    changed = true;
                }
                UiAction::SetAnchor(anchor) => {
                    self.anchor_window(anchor, t);
                    changed = true;
                }
                UiAction::ResetPosition => {
                    self.reset_position(t);
                    changed = true;
                }
                UiAction::OpenConfig => {
                    if self.click_through {
                        self.toggle_click_through(t);
                    }
                    show_window(true);
                    self.open_config(EditorTab::Overview);
                    changed = true;
                }
                UiAction::Quit => {
                    self.save_window_bounds();
                    tx.quit();
                    return true;
                }
            }
        }

        // 2. Attach Win32 desktop subclass / owner / restore bounds across recreation.
        if let Some(handle) = window() {
            let is_desktop = self.cfg.ui.mode == Mode::Desktop;
            crate::desktop::set_locked_dock(is_desktop);
            let is_new = crate::desktop::ensure_attached(&handle, self.desktop_pinned);
            let target_dock_w = crate::desktop::desktop_logical_width(&self.cfg);
            let dock_dirty = crate::desktop::take_dock_dirty();
            let width_changed = is_desktop && (target_dock_w - self.last_dock_width).abs() > 0.5;
            if is_desktop && (is_new || dock_dirty || width_changed) {
                crate::desktop::apply_right_dock(&handle, target_dock_w);
                self.last_dock_width = target_dock_w;
                if self.click_through && is_new {
                    let _ = handle.set_click_through(true);
                }
                if self.desktop_pinned && !self.editor.open {
                    crate::desktop::enforce_pin(&handle);
                }
            } else if is_new {
                if self.cfg.ui.remember_position
                    && let Some(saved) = crate::desktop::load_bounds(&self.cache_dir)
                {
                    crate::desktop::apply_bounds(&handle, saved);
                } else if self.cfg.ui.anchor != Anchor::None {
                    crate::desktop::apply_anchor(&handle, self.cfg.ui.anchor);
                }
                if self.click_through {
                    let _ = handle.set_click_through(true);
                }
                if self.desktop_pinned {
                    crate::desktop::enforce_pin(&handle);
                }
            }
            crate::desktop::set_text_input_mode(&handle, self.editor.open);
            if !is_desktop
                && self.cfg.ui.remember_position
                && let Some(bounds) = crate::desktop::take_dirty_bounds(&handle)
            {
                let _ = crate::desktop::save_bounds(&self.cache_dir, bounds);
            }
        }

        changed
    }

    pub fn open_config(&mut self, tab: EditorTab) {
        self.editor.open_with(&self.cfg, tab);
        if let Some(handle) = window() {
            crate::desktop::set_text_input_mode(&handle, true);
        }
    }

    pub fn close_config(&mut self) {
        self.editor.close();
        if let Some(handle) = window() {
            crate::desktop::set_text_input_mode(&handle, false);
        }
    }

    pub fn save_config(&mut self, now: f64) -> bool {
        let next = match self.editor.validate_and_finalize() {
            Ok(cfg) => cfg,
            Err(_) => return false,
        };
        if let Err(err) = next.save(&self.cfg_path) {
            self.editor.error = Some(format!("写入 sources.toml 失败：{err}"));
            return false;
        }
        let next = Arc::new(next);
        self.aa_sort = next.aa.default_sort;
        self.it_tab = 0;
        self.cfg_error = None;
        self.cfg = next.clone();
        self.cmd(EngineCmd::ApplyConfig(next));
        self.close_config();
        self.set_notice("配置已保存并生效", now, 3.0);
        true
    }

    pub fn toggle_pin(&mut self, now: f64) {
        self.desktop_pinned = !self.desktop_pinned;
        if let Some(handle) = window() {
            crate::desktop::set_pinned(&handle, self.desktop_pinned);
        }
        notify_tray_sync(self.desktop_pinned, self.click_through);
        if self.desktop_pinned {
            self.set_notice("已钉在桌面底层（Win+D 不最小化）", now, 3.0);
        } else {
            self.set_notice("已取消桌面置底", now, 3.0);
        }
    }

    pub fn toggle_click_through(&mut self, now: f64) {
        let next = !self.click_through;
        if let Some(handle) = window() {
            if let Err(err) = handle.set_click_through(next) {
                self.set_notice(format!("切换鼠标穿透失败：{err}"), now, 4.0);
                return;
            }
        }
        self.click_through = next;
        notify_tray_sync(self.desktop_pinned, self.click_through);
        if next {
            self.set_notice("已开启鼠标穿透 · 右键托盘菜单解除", now, 5.0);
        } else {
            self.set_notice("已解除鼠标穿透", now, 3.0);
        }
    }

    pub fn anchor_window(&mut self, anchor: Anchor, now: f64) {
        if let Some(handle) = window()
            && let Some(bounds) = crate::desktop::apply_anchor(&handle, anchor)
            && self.cfg.ui.remember_position
        {
            let _ = crate::desktop::save_bounds(&self.cache_dir, bounds);
        }
        self.set_notice(format!("已停靠到{}", anchor.label()), now, 2.5);
    }

    pub fn reset_position(&mut self, now: f64) {
        if self.cfg.ui.mode == Mode::Desktop {
            let target_w = crate::desktop::desktop_logical_width(&self.cfg);
            if let Some(handle) = window() {
                crate::desktop::apply_right_dock(&handle, target_w);
                if self.desktop_pinned && !self.editor.open {
                    crate::desktop::enforce_pin(&handle);
                }
            }
            self.last_dock_width = target_w;
            self.set_notice("已重新对齐屏幕右侧", now, 2.5);
            return;
        }
        crate::desktop::clear_bounds(&self.cache_dir);
        let anchor = if self.cfg.ui.anchor == Anchor::None {
            Anchor::TopRight
        } else {
            self.cfg.ui.anchor
        };
        if let Some(handle) = window()
            && let Some(bounds) = crate::desktop::apply_anchor(&handle, anchor)
            && self.cfg.ui.remember_position
        {
            let _ = crate::desktop::save_bounds(&self.cache_dir, bounds);
        }
        self.set_notice(format!("已回到默认位置（{}）", anchor.label()), now, 3.0);
    }

    pub fn save_window_bounds(&self) {
        if self.cfg.ui.mode == Mode::Desktop || !self.cfg.ui.remember_position {
            return;
        }
        if let Some(handle) = window()
            && let Some(bounds) = crate::desktop::current_bounds(&handle)
        {
            let _ = crate::desktop::save_bounds(&self.cache_dir, bounds);
        }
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
    if s.editor.open {
        if ev.is_command('s') {
            s.save_config(tx.clock());
            return true;
        }
        if matches!(ev.key, rune::Key::Escape) {
            s.close_config();
            return true;
        }
        if ev.is_command('q') {
            if window().is_some() {
                s.save_window_bounds();
                tx.quit();
            } else {
                s.queue_action(UiAction::Quit);
                tx.request_poll();
            }
            return true;
        }
        return false;
    }
    match &ev.key {
        rune::Key::Text(t) if t.eq_ignore_ascii_case("r") && !ev.mods.ctrl && !ev.mods.alt && !ev.mods.cmd => {
            s.refresh_all(tx.clock());
            true
        }
        rune::Key::Escape => {
            if s.cfg.ui.mode == Mode::Drawer {
                s.queue_action(UiAction::HideWindow);
                tx.request_poll();
            }
            true
        }
        _ if ev.is_command('q') => {
            if window().is_some() {
                s.save_window_bounds();
                tx.quit();
            } else {
                s.queue_action(UiAction::Quit);
                tx.request_poll();
            }
            true
        }
        _ => false,
    }
}

/// Deterministic sample data for `--scene demo` snapshots and visual review.
pub fn seed_demo(s: &mut State) {
    use crate::model::*;
    use crate::config::*;
    s.demo_mode = true;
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

/// Demo scene with the configuration modal open on the overview list.
pub fn seed_config_overview(s: &mut State) {
    seed_demo(s);
    s.open_config(EditorTab::Overview);
}

/// Demo scene with the configuration modal open on the Stocks card item editor.
pub fn seed_config_stocks(s: &mut State) {
    seed_demo(s);
    s.open_config(EditorTab::Card(CardKind::Stocks));
}

/// Demo scene with the configuration modal open on the FX card item editor.
pub fn seed_config_fx(s: &mut State) {
    seed_demo(s);
    s.open_config(EditorTab::Card(CardKind::Fx));
}

const fn compute_state_schema_hash() -> u64 {
    use std::mem::{align_of, offset_of, size_of};

    use crate::config::BackdropCfg;
    use crate::model::{
        CardPayload, FundRow, Headline, ModelRow, ProviderQuota, QuotaBar, QuoteGroup, QuoteRow,
        VersionRow,
    };

    const FNV_OFFSET: u64 = 0xcbf2_9ce4_8422_2325;
    const FNV_PRIME: u64 = 0x0000_0100_0000_01b3;

    const fn fnv_u64(mut hash: u64, value: u64) -> u64 {
        let bytes = value.to_le_bytes();
        let mut i = 0;
        while i < bytes.len() {
            hash ^= bytes[i] as u64;
            hash = hash.wrapping_mul(FNV_PRIME);
            i += 1;
        }
        hash
    }

    const fn mix_layout<T>(h: u64) -> u64 {
        let h = fnv_u64(h, size_of::<T>() as u64);
        fnv_u64(h, align_of::<T>() as u64)
    }

    let mut h = FNV_OFFSET;
    h = fnv_u64(h, State::SCHEMA_EPOCH);

    h = mix_layout::<State>(h);
    h = mix_layout::<AppConfig>(h);
    h = mix_layout::<ConfigEditor>(h);
    h = mix_layout::<CardState>(h);
    h = mix_layout::<UiAction>(h);
    h = mix_layout::<CardKind>(h);
    h = mix_layout::<EditorTab>(h);
    h = mix_layout::<ModelSort>(h);
    h = mix_layout::<Mode>(h);
    h = mix_layout::<Anchor>(h);
    h = mix_layout::<BackdropCfg>(h);
    h = mix_layout::<Snapshot>(h);
    h = mix_layout::<CardPayload>(h);
    h = mix_layout::<QuoteGroup>(h);
    h = mix_layout::<QuoteRow>(h);
    h = mix_layout::<FundRow>(h);
    h = mix_layout::<VersionRow>(h);
    h = mix_layout::<Headline>(h);
    h = mix_layout::<ModelRow>(h);
    h = mix_layout::<ProviderQuota>(h);
    h = mix_layout::<QuotaBar>(h);

    // Hash every field offset of `State` (both public and private) so adding, removing,
    // resizing, or reordering any field changes `State::SCHEMA_HASH` and requests restart.
    h = fnv_u64(h, offset_of!(State, cfg) as u64);
    h = fnv_u64(h, offset_of!(State, cfg_error) as u64);
    h = fnv_u64(h, offset_of!(State, cfg_path) as u64);
    h = fnv_u64(h, offset_of!(State, cards) as u64);
    h = fnv_u64(h, offset_of!(State, editor) as u64);
    h = fnv_u64(h, offset_of!(State, aa_sort) as u64);
    h = fnv_u64(h, offset_of!(State, it_tab) as u64);
    h = fnv_u64(h, offset_of!(State, now_ms) as u64);
    h = fnv_u64(h, offset_of!(State, next_tick_at) as u64);
    h = fnv_u64(h, offset_of!(State, notice) as u64);
    h = fnv_u64(h, offset_of!(State, notice_until) as u64);
    h = fnv_u64(h, offset_of!(State, focus) as u64);
    h = fnv_u64(h, offset_of!(State, using_cache) as u64);
    h = fnv_u64(h, offset_of!(State, desktop_pinned) as u64);
    h = fnv_u64(h, offset_of!(State, click_through) as u64);
    h = fnv_u64(h, offset_of!(State, demo_mode) as u64);
    h = fnv_u64(h, offset_of!(State, last_dock_width) as u64);
    h = fnv_u64(h, offset_of!(State, shell_queue) as u64);
    h = fnv_u64(h, offset_of!(State, inbox) as u64);
    h = fnv_u64(h, offset_of!(State, cmd_tx) as u64);
    h = fnv_u64(h, offset_of!(State, cache_dir) as u64);
    h = fnv_u64(h, offset_of!(State, started) as u64);

    if h == 0 { 1 } else { h }
}
