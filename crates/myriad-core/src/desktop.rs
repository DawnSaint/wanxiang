//! Windows desktop pinning (`HWND_BOTTOM` + `GWLP_HWNDPARENT` owner to desktop host),
//! Explorer restart recovery (`TaskbarCreated`), and window bounds persistence.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::config::{Anchor, AppConfig, CardKind};

/// Fixed card width and outer margins used to auto-fit the headless desktop widget width.
pub const DESKTOP_CARD_WIDTH: f32 = 340.0;
pub const DESKTOP_CARD_GAP: f32 = 12.0;
pub const DESKTOP_PAD_X: f32 = 16.0;
pub const DESKTOP_PAD_Y: f32 = 14.0;

/// Effective column count in desktop mode (never wider than the enabled cards).
pub fn desktop_columns(cfg: &AppConfig) -> usize {
    let visible = CardKind::ALL
        .into_iter()
        .filter(|&kind| cfg.card(kind).enabled)
        .count();
    cfg.ui.columns.clamp(1, 3).min(visible.max(1))
}

/// Logical window width that snugly wraps the desktop card columns plus drop-shadow margins.
pub fn desktop_logical_width(cfg: &AppConfig) -> f32 {
    let cols = desktop_columns(cfg) as f32;
    DESKTOP_PAD_X * 2.0 + cols * DESKTOP_CARD_WIDTH + (cols - 1.0) * DESKTOP_CARD_GAP
}

const STATE_FILE: &str = "window_state.json";
const MIN_WIDTH: i32 = 320;
const MIN_HEIGHT: i32 = 200;
const MIN_VISIBLE_W: i32 = 120;
const MIN_VISIBLE_H: i32 = 60;
/// Gap between the anchored widget and the screen work-area edges (logical px, scaled on Windows).
pub const BASE_MARGIN_PX: i32 = 14;
/// Distance within which dragging near a work-area edge snaps cleanly into alignment.
pub const SNAP_THRESHOLD_PX: i32 = 28;

/// Saved outer window rectangle in physical screen pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WindowBounds {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

/// Virtual desktop bounds `(x, y, width, height)` in physical screen pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ScreenRect {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

pub fn state_path(cache_dir: &Path) -> PathBuf {
    cache_dir.join(STATE_FILE)
}

pub fn load_bounds(cache_dir: &Path) -> Option<WindowBounds> {
    let text = std::fs::read_to_string(state_path(cache_dir)).ok()?;
    let bounds: WindowBounds = serde_json::from_str(&text).ok()?;
    sanitize_bounds(bounds)
}

pub fn save_bounds(cache_dir: &Path, bounds: WindowBounds) -> std::io::Result<()> {
    let Some(bounds) = sanitize_bounds(bounds) else {
        return Ok(());
    };
    std::fs::create_dir_all(cache_dir)?;
    let path = state_path(cache_dir);
    let tmp = path.with_extension("json.tmp");
    let data = serde_json::to_vec_pretty(&bounds).map_err(std::io::Error::other)?;
    std::fs::write(&tmp, data)?;
    std::fs::rename(&tmp, &path)
}

pub fn clear_bounds(cache_dir: &Path) {
    let _ = std::fs::remove_file(state_path(cache_dir));
}

pub fn sanitize_bounds(bounds: WindowBounds) -> Option<WindowBounds> {
    if bounds.width < MIN_WIDTH || bounds.height < MIN_HEIGHT {
        return None;
    }
    if bounds.width > 16_384 || bounds.height > 16_384 {
        return None;
    }
    Some(bounds)
}

/// Ensures a saved window rectangle still has a usable portion visible inside the
/// current virtual desktop (handles disconnected monitors and DPI shifts).
pub fn fit_bounds_to_screen(bounds: WindowBounds, screen: ScreenRect) -> Option<WindowBounds> {
    let mut b = sanitize_bounds(bounds)?;
    if screen.width <= 0 || screen.height <= 0 {
        return Some(b);
    }
    // Clamp size so the widget does not exceed the entire virtual desktop.
    b.width = b.width.min(screen.width.max(MIN_WIDTH));
    b.height = b.height.min(screen.height.max(MIN_HEIGHT));

    let sx0 = screen.x;
    let sy0 = screen.y;
    let sx1 = screen.x.saturating_add(screen.width);
    let sy1 = screen.y.saturating_add(screen.height);

    let ox0 = b.x.max(sx0);
    let oy0 = b.y.max(sy0);
    let ox1 = b.x.saturating_add(b.width).min(sx1);
    let oy1 = b.y.saturating_add(b.height).min(sy1);

    let vis_w = ox1.saturating_sub(ox0);
    let vis_h = oy1.saturating_sub(oy0);
    if vis_w < MIN_VISIBLE_W || vis_h < MIN_VISIBLE_H {
        // Pull back inside the virtual desktop near top-left with a small margin.
        let max_x = sx1.saturating_sub(b.width).max(sx0);
        let max_y = sy1.saturating_sub(b.height).max(sy0);
        b.x = b.x.clamp(sx0, max_x);
        b.y = b.y.clamp(sy0, max_y);
    }
    Some(b)
}

/// Computes the locked right-docked rectangle covering the full work-area height
/// (screen top down to the taskbar) with physical width auto-fitted to `logical_width`.
pub fn dock_right_bounds(logical_width: f32, scale: f64, work: ScreenRect) -> WindowBounds {
    let safe_scale = if scale.is_finite() && scale > 0.0 { scale } else { 1.0 };
    let phys_w = (logical_width.max(1.0) as f64 * safe_scale).round() as i32;
    let width = phys_w.max(MIN_WIDTH).min(work.width.max(MIN_WIDTH));
    let height = work.height.max(MIN_HEIGHT);
    let x = (work.x + work.width - width).max(work.x);
    let y = work.y;
    WindowBounds { x, y, width, height }
}

/// Computes the top-left position for anchoring a window of size `(width, height)`
/// inside `work` (the taskbar-excluded monitor work area) with `margin`.
pub fn anchored_position(
    width: i32,
    height: i32,
    work: ScreenRect,
    anchor: Anchor,
    margin: i32,
) -> (i32, i32) {
    let m = margin.max(0);
    let left_x = work.x + m;
    let right_x = (work.x + work.width - width - m).max(work.x);
    let top_y = work.y + m;
    let bottom_y = (work.y + work.height - height - m).max(work.y);
    match anchor {
        Anchor::TopRight | Anchor::None => (right_x, top_y),
        Anchor::BottomRight => (right_x, bottom_y),
        Anchor::TopLeft => (left_x, top_y),
        Anchor::BottomLeft => (left_x, bottom_y),
    }
}

/// Snaps `bounds` gently to nearby edges of `work` when released within `threshold`.
pub fn snap_bounds_to_work_area(
    mut bounds: WindowBounds,
    work: ScreenRect,
    margin: i32,
    threshold: i32,
) -> WindowBounds {
    let m = margin.max(0);
    let left = work.x + m;
    let right = work.x + work.width - bounds.width - m;
    let top = work.y + m;
    let bottom = work.y + work.height - bounds.height - m;

    if (bounds.x - left).abs() <= threshold {
        bounds.x = left;
    } else if (bounds.x - right).abs() <= threshold {
        bounds.x = right;
    }
    if (bounds.y - top).abs() <= threshold {
        bounds.y = top;
    } else if (bounds.y - bottom).abs() <= threshold {
        bounds.y = bottom;
    }
    bounds
}

// ───────────────────────────── Windows impl ────────────────────────────

#[cfg(windows)]
mod imp {
    use std::ffi::c_void;
    use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU32, Ordering};

    use rune::WindowHandle;
    use rune::raw_window_handle::{HasWindowHandle, RawWindowHandle};

    use super::{
        BASE_MARGIN_PX, SNAP_THRESHOLD_PX, ScreenRect, WindowBounds, anchored_position,
        dock_right_bounds, fit_bounds_to_screen, snap_bounds_to_work_area,
    };
    use crate::config::Anchor;

    type Hwnd = isize;
    type WndProc = unsafe extern "system" fn(Hwnd, u32, usize, isize) -> isize;
    type EnumWindowsProc = unsafe extern "system" fn(Hwnd, isize) -> i32;

    const GWLP_WNDPROC: i32 = -4;
    const GWLP_HWNDPARENT: i32 = -8;
    const GWL_EXSTYLE: i32 = -20;

    const WS_EX_NOACTIVATE: isize = 0x0800_0000;

    const HWND_TOP: Hwnd = 0;
    const HWND_BOTTOM: Hwnd = 1;
    const HWND_NOTOPMOST: Hwnd = -2;

    const SWP_NOSIZE: u32 = 0x0001;
    const SWP_NOMOVE: u32 = 0x0002;
    const SWP_NOZORDER: u32 = 0x0004;
    const SWP_NOACTIVATE: u32 = 0x0010;
    const SWP_FRAMECHANGED: u32 = 0x0020;

    const WM_SETTINGCHANGE: u32 = 0x001A;
    const WM_WINDOWPOSCHANGING: u32 = 0x0046;
    const WM_DISPLAYCHANGE: u32 = 0x007E;
    const WM_NCDESTROY: u32 = 0x0082;
    const WM_SYSCOMMAND: u32 = 0x0112;
    const WM_EXITSIZEMOVE: u32 = 0x0232;
    const WM_DPICHANGED: u32 = 0x02E0;

    const SC_SIZE: usize = 0xF000;
    const SC_MOVE: usize = 0xF010;
    const SPI_SETWORKAREA: usize = 0x002F;

    const SM_XVIRTUALSCREEN: i32 = 76;
    const SM_YVIRTUALSCREEN: i32 = 77;
    const SM_CXVIRTUALSCREEN: i32 = 78;
    const SM_CYVIRTUALSCREEN: i32 = 79;

    const SPI_GETWORKAREA: u32 = 0x0030;
    const MONITOR_DEFAULTTONEAREST: u32 = 2;

    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    struct Rect {
        left: i32,
        top: i32,
        right: i32,
        bottom: i32,
    }

    #[repr(C)]
    struct MonitorInfo {
        cb_size: u32,
        rc_monitor: Rect,
        rc_work: Rect,
        dw_flags: u32,
    }

    #[repr(C)]
    struct WindowPos {
        hwnd: Hwnd,
        hwnd_insert_after: Hwnd,
        x: i32,
        y: i32,
        cx: i32,
        cy: i32,
        flags: u32,
    }

    #[link(name = "user32")]
    unsafe extern "system" {
        fn FindWindowW(class_name: *const u16, window_name: *const u16) -> Hwnd;
        fn FindWindowExW(
            parent: Hwnd,
            child_after: Hwnd,
            class_name: *const u16,
            window_name: *const u16,
        ) -> Hwnd;
        fn EnumWindows(callback: EnumWindowsProc, lparam: isize) -> i32;
        fn SetWindowPos(
            hwnd: Hwnd,
            hwnd_insert_after: Hwnd,
            x: i32,
            y: i32,
            cx: i32,
            cy: i32,
            flags: u32,
        ) -> i32;
        fn GetWindowRect(hwnd: Hwnd, rect: *mut Rect) -> i32;
        fn GetSystemMetrics(index: i32) -> i32;
        fn SystemParametersInfoW(action: u32, ui_param: u32, pv_param: *mut c_void, win_ini: u32) -> i32;
        fn MonitorFromWindow(hwnd: Hwnd, flags: u32) -> isize;
        fn GetMonitorInfoW(hmonitor: isize, info: *mut MonitorInfo) -> i32;
        fn IsWindow(hwnd: Hwnd) -> i32;
        fn SetForegroundWindow(hwnd: Hwnd) -> i32;
        fn CallWindowProcW(prev: WndProc, hwnd: Hwnd, msg: u32, wparam: usize, lparam: isize) -> isize;
        fn RegisterWindowMessageW(name: *const u16) -> u32;
        #[cfg(target_pointer_width = "64")]
        fn SetWindowLongPtrW(hwnd: Hwnd, index: i32, new_long: isize) -> isize;
        #[cfg(target_pointer_width = "64")]
        fn GetWindowLongPtrW(hwnd: Hwnd, index: i32) -> isize;
        #[cfg(target_pointer_width = "32")]
        fn SetWindowLongW(hwnd: Hwnd, index: i32, new_long: i32) -> i32;
        #[cfg(target_pointer_width = "32")]
        fn GetWindowLongW(hwnd: Hwnd, index: i32) -> i32;
    }

    #[inline]
    unsafe fn set_window_long_ptr(hwnd: Hwnd, index: i32, value: isize) -> isize {
        #[cfg(target_pointer_width = "64")]
        {
            unsafe { SetWindowLongPtrW(hwnd, index, value) }
        }
        #[cfg(target_pointer_width = "32")]
        {
            unsafe { SetWindowLongW(hwnd, index, value as i32) as isize }
        }
    }

    #[inline]
    unsafe fn get_window_long_ptr(hwnd: Hwnd, index: i32) -> isize {
        #[cfg(target_pointer_width = "64")]
        {
            unsafe { GetWindowLongPtrW(hwnd, index) }
        }
        #[cfg(target_pointer_width = "32")]
        {
            unsafe { GetWindowLongW(hwnd, index) as isize }
        }
    }

    static CURRENT_HWND: AtomicIsize = AtomicIsize::new(0);
    static PREV_WNDPROC: AtomicIsize = AtomicIsize::new(0);
    static PINNED: AtomicBool = AtomicBool::new(false);
    static LOCKED_DOCK: AtomicBool = AtomicBool::new(false);
    static DOCK_DIRTY: AtomicBool = AtomicBool::new(false);
    static BOUNDS_DIRTY: AtomicBool = AtomicBool::new(false);
    static TASKBAR_CREATED_MSG: AtomicU32 = AtomicU32::new(0);
    static TEXT_INPUT_ACTIVE: AtomicBool = AtomicBool::new(false);
    static RESTORE_NO_ACTIVATE: AtomicBool = AtomicBool::new(false);

    fn wide_cstr(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    fn ensure_taskbar_msg() -> u32 {
        let existing = TASKBAR_CREATED_MSG.load(Ordering::Relaxed);
        if existing != 0 {
            return existing;
        }
        let name = wide_cstr("TaskbarCreated");
        let msg = unsafe { RegisterWindowMessageW(name.as_ptr()) };
        TASKBAR_CREATED_MSG.store(msg, Ordering::Relaxed);
        msg
    }

    /// Finds the top-level desktop window hosting `SHELLDLL_DefView` (`Progman` on
    /// fresh boot and Windows 11 24H2, or a `WorkerW` on Windows 10/11 pre-24H2).
    fn find_desktop_host_hwnd() -> Hwnd {
        let progman_cls = wide_cstr("Progman");
        let defview_cls = wide_cstr("SHELLDLL_DefView");
        unsafe {
            let progman = FindWindowW(progman_cls.as_ptr(), std::ptr::null());
            if progman != 0 {
                let defview = FindWindowExW(progman, 0, defview_cls.as_ptr(), std::ptr::null());
                if defview != 0 {
                    return progman;
                }
            }

            let mut found: Hwnd = 0;
            unsafe extern "system" fn enum_cb(hwnd: Hwnd, lparam: isize) -> i32 {
                let defview_cls = wide_cstr("SHELLDLL_DefView");
                let defview = unsafe { FindWindowExW(hwnd, 0, defview_cls.as_ptr(), std::ptr::null()) };
                if defview != 0 {
                    let out = lparam as *mut Hwnd;
                    unsafe { *out = hwnd };
                    return 0; // stop enumeration
                }
                1
            }
            EnumWindows(enum_cb, (&mut found as *mut Hwnd) as isize);
            if found != 0 { found } else { progman }
        }
    }

    fn apply_pin_state(hwnd: Hwnd, pinned: bool) {
        if hwnd == 0 || unsafe { IsWindow(hwnd) == 0 } {
            return;
        }
        unsafe {
            if pinned {
                // Drop any lingering topmost flag before attaching to desktop host.
                SetWindowPos(
                    hwnd,
                    HWND_NOTOPMOST,
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
                );
                let host = find_desktop_host_hwnd();
                if host != 0 && host != hwnd {
                    set_window_long_ptr(hwnd, GWLP_HWNDPARENT, host);
                }
                SetWindowPos(
                    hwnd,
                    HWND_BOTTOM,
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
                );
            } else {
                set_window_long_ptr(hwnd, GWLP_HWNDPARENT, 0);
                SetWindowPos(hwnd, HWND_TOP, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE);
            }
        }
    }

    unsafe extern "system" fn desktop_wndproc(
        hwnd: Hwnd,
        msg: u32,
        wparam: usize,
        lparam: isize,
    ) -> isize {
        let prev_raw = PREV_WNDPROC.load(Ordering::Relaxed);

        if msg == WM_SYSCOMMAND && LOCKED_DOCK.load(Ordering::Relaxed) {
            let cmd = wparam & 0xFFF0;
            if cmd == SC_MOVE || cmd == SC_SIZE {
                return 0;
            }
        }

        if msg == WM_WINDOWPOSCHANGING
            && PINNED.load(Ordering::Relaxed)
            && !TEXT_INPUT_ACTIVE.load(Ordering::Relaxed)
            && lparam != 0
        {
            let wp = unsafe { &mut *(lparam as *mut WindowPos) };
            if (wp.flags & SWP_NOZORDER) == 0 && wp.hwnd_insert_after != HWND_BOTTOM {
                wp.hwnd_insert_after = HWND_BOTTOM;
            }
        } else if msg == WM_EXITSIZEMOVE {
            if LOCKED_DOCK.load(Ordering::Relaxed) {
                DOCK_DIRTY.store(true, Ordering::Release);
            } else {
                BOUNDS_DIRTY.store(true, Ordering::Release);
            }
        } else if msg == WM_DISPLAYCHANGE
            || msg == WM_DPICHANGED
            || (msg == WM_SETTINGCHANGE && wparam == SPI_SETWORKAREA)
        {
            if LOCKED_DOCK.load(Ordering::Relaxed) {
                DOCK_DIRTY.store(true, Ordering::Release);
            }
        } else {
            let taskbar_msg = TASKBAR_CREATED_MSG.load(Ordering::Relaxed);
            if taskbar_msg != 0 && msg == taskbar_msg {
                if PINNED.load(Ordering::Relaxed) {
                    apply_pin_state(hwnd, true);
                }
                if LOCKED_DOCK.load(Ordering::Relaxed) {
                    DOCK_DIRTY.store(true, Ordering::Release);
                }
            } else if msg == WM_NCDESTROY {
                // Restore original WNDPROC before the native window finishes tearing down.
                if prev_raw != 0 {
                    unsafe { set_window_long_ptr(hwnd, GWLP_WNDPROC, prev_raw) };
                }
                if CURRENT_HWND.load(Ordering::Relaxed) == hwnd {
                    CURRENT_HWND.store(0, Ordering::Release);
                    PREV_WNDPROC.store(0, Ordering::Release);
                }
            }
        }

        if prev_raw != 0 {
            let prev: WndProc = unsafe { std::mem::transmute::<*const c_void, WndProc>(prev_raw as *const c_void) };
            unsafe { CallWindowProcW(prev, hwnd, msg, wparam, lparam) }
        } else {
            0
        }
    }

    pub fn hwnd_of(handle: &WindowHandle) -> Option<Hwnd> {
        let win = handle.window().ok()?;
        let raw = win.window_handle().ok()?.as_raw();
        match raw {
            RawWindowHandle::Win32(h) => Some(h.hwnd.get()),
            _ => None,
        }
    }

    pub fn is_pinned() -> bool {
        PINNED.load(Ordering::Relaxed)
    }

    pub fn set_locked_dock(locked: bool) {
        LOCKED_DOCK.store(locked, Ordering::Relaxed);
    }

    pub fn take_dock_dirty() -> bool {
        DOCK_DIRTY.swap(false, Ordering::AcqRel)
    }

    /// Installs the Win32 subclass (idempotent across window recreation) and applies
    /// the requested desktop pin state. Returns `true` if a new native HWND was attached.
    pub fn ensure_attached(handle: &WindowHandle, pinned: bool) -> bool {
        let Some(hwnd) = hwnd_of(handle) else {
            return false;
        };
        if unsafe { IsWindow(hwnd) == 0 } {
            return false;
        }
        ensure_taskbar_msg();
        PINNED.store(pinned, Ordering::Relaxed);

        let attached = CURRENT_HWND.load(Ordering::Relaxed);
        let is_new = attached != hwnd;
        if is_new {
            unsafe {
                let current_proc = get_window_long_ptr(hwnd, GWLP_WNDPROC);
                let our_proc = desktop_wndproc as *const () as usize as isize;
                if current_proc != 0 && current_proc != our_proc {
                    PREV_WNDPROC.store(current_proc, Ordering::Relaxed);
                    set_window_long_ptr(hwnd, GWLP_WNDPROC, our_proc);
                }
            }
            CURRENT_HWND.store(hwnd, Ordering::Release);
            TEXT_INPUT_ACTIVE.store(false, Ordering::Relaxed);
            RESTORE_NO_ACTIVATE.store(false, Ordering::Relaxed);
            apply_pin_state(hwnd, pinned);
        }
        is_new
    }

    /// Temporarily allows window activation while an in-app text editor modal is open so
    /// desktop-mode windows (`WS_EX_NOACTIVATE`) can receive keyboard and IME input cleanly.
    pub fn set_text_input_mode(handle: &WindowHandle, active: bool) {
        let prev = TEXT_INPUT_ACTIVE.swap(active, Ordering::AcqRel);
        if prev == active {
            return;
        }
        let Some(hwnd) = hwnd_of(handle) else {
            return;
        };
        if unsafe { IsWindow(hwnd) == 0 } {
            return;
        }
        unsafe {
            if active {
                let ex = get_window_long_ptr(hwnd, GWL_EXSTYLE);
                if (ex & WS_EX_NOACTIVATE) != 0 {
                    RESTORE_NO_ACTIVATE.store(true, Ordering::Relaxed);
                    set_window_long_ptr(hwnd, GWL_EXSTYLE, ex & !WS_EX_NOACTIVATE);
                    SetWindowPos(
                        hwnd,
                        0,
                        0,
                        0,
                        0,
                        0,
                        SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_FRAMECHANGED | SWP_NOACTIVATE,
                    );
                }
                SetWindowPos(
                    hwnd,
                    HWND_TOP,
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_FRAMECHANGED,
                );
                SetForegroundWindow(hwnd);
            } else {
                if RESTORE_NO_ACTIVATE.swap(false, Ordering::Relaxed) {
                    let ex = get_window_long_ptr(hwnd, GWL_EXSTYLE);
                    set_window_long_ptr(hwnd, GWL_EXSTYLE, ex | WS_EX_NOACTIVATE);
                    SetWindowPos(
                        hwnd,
                        0,
                        0,
                        0,
                        0,
                        0,
                        SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_FRAMECHANGED | SWP_NOACTIVATE,
                    );
                }
                if PINNED.load(Ordering::Relaxed) {
                    apply_pin_state(hwnd, true);
                }
            }
        }
    }

    pub fn set_pinned(handle: &WindowHandle, pinned: bool) {
        PINNED.store(pinned, Ordering::Relaxed);
        if let Some(hwnd) = hwnd_of(handle) {
            ensure_attached(handle, pinned);
            apply_pin_state(hwnd, pinned);
        }
    }

    pub fn enforce_pin(handle: &WindowHandle) {
        if PINNED.load(Ordering::Relaxed)
            && let Some(hwnd) = hwnd_of(handle)
        {
            apply_pin_state(hwnd, true);
        }
    }

    pub fn virtual_screen() -> ScreenRect {
        unsafe {
            ScreenRect {
                x: GetSystemMetrics(SM_XVIRTUALSCREEN),
                y: GetSystemMetrics(SM_YVIRTUALSCREEN),
                width: GetSystemMetrics(SM_CXVIRTUALSCREEN),
                height: GetSystemMetrics(SM_CYVIRTUALSCREEN),
            }
        }
    }

    fn work_area_for(hwnd: Hwnd) -> ScreenRect {
        unsafe {
            let mon = if hwnd != 0 { MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST) } else { 0 };
            if mon != 0 {
                let mut info = MonitorInfo {
                    cb_size: std::mem::size_of::<MonitorInfo>() as u32,
                    rc_monitor: Rect::default(),
                    rc_work: Rect::default(),
                    dw_flags: 0,
                };
                if GetMonitorInfoW(mon, &mut info) != 0 {
                    return ScreenRect {
                        x: info.rc_work.left,
                        y: info.rc_work.top,
                        width: info.rc_work.right - info.rc_work.left,
                        height: info.rc_work.bottom - info.rc_work.top,
                    };
                }
            }
            let mut r = Rect::default();
            if SystemParametersInfoW(SPI_GETWORKAREA, 0, (&mut r as *mut Rect).cast(), 0) != 0 {
                return ScreenRect {
                    x: r.left,
                    y: r.top,
                    width: r.right - r.left,
                    height: r.bottom - r.top,
                };
            }
        }
        virtual_screen()
    }

    fn scaled_px(handle: &WindowHandle, logical: i32) -> i32 {
        let scale = handle.scale().unwrap_or(1.0);
        (logical as f64 * scale).round() as i32
    }

    /// Docks the window flush to the right edge of its monitor's work area, spanning
    /// from the screen top down to the taskbar, with width auto-fitted to `logical_width`.
    pub fn apply_right_dock(handle: &WindowHandle, logical_width: f32) -> Option<WindowBounds> {
        let hwnd = hwnd_of(handle)?;
        let work = work_area_for(hwnd);
        let scale = handle.scale().unwrap_or(1.0);
        let bounds = dock_right_bounds(logical_width, scale, work);
        apply_bounds(handle, bounds);
        Some(bounds)
    }

    /// Moves the window into the requested corner of its monitor's work area while
    /// preserving its current DPI-scaled physical width and height.
    pub fn apply_anchor(handle: &WindowHandle, anchor: Anchor) -> Option<WindowBounds> {
        let hwnd = hwnd_of(handle)?;
        let cur = current_bounds(handle)?;
        let work = work_area_for(hwnd);
        let margin = scaled_px(handle, BASE_MARGIN_PX);
        let (x, y) = anchored_position(cur.width, cur.height, work, anchor, margin);
        let bounds = WindowBounds { x, y, width: cur.width, height: cur.height };
        apply_bounds(handle, bounds);
        Some(bounds)
    }

    pub fn current_bounds(handle: &WindowHandle) -> Option<WindowBounds> {
        let hwnd = hwnd_of(handle)?;
        let mut rect = Rect::default();
        if unsafe { GetWindowRect(hwnd, &mut rect) } == 0 {
            return None;
        }
        Some(WindowBounds {
            x: rect.left,
            y: rect.top,
            width: rect.right - rect.left,
            height: rect.bottom - rect.top,
        })
    }

    pub fn apply_bounds(handle: &WindowHandle, bounds: WindowBounds) -> bool {
        let Some(hwnd) = hwnd_of(handle) else {
            return false;
        };
        let Some(b) = fit_bounds_to_screen(bounds, virtual_screen()) else {
            return false;
        };
        let pinned = PINNED.load(Ordering::Relaxed);
        let (insert_after, flags) = if pinned {
            (HWND_BOTTOM, SWP_NOACTIVATE)
        } else {
            (HWND_TOP, SWP_NOZORDER | SWP_NOACTIVATE)
        };
        unsafe { SetWindowPos(hwnd, insert_after, b.x, b.y, b.width, b.height, flags) != 0 }
    }

    /// Returns `Some(bounds)` once after the user finishes dragging/resizing the window,
    /// gently snapping to nearby work-area edges.
    pub fn take_dirty_bounds(handle: &WindowHandle) -> Option<WindowBounds> {
        if !BOUNDS_DIRTY.swap(false, Ordering::AcqRel) {
            return None;
        }
        let hwnd = hwnd_of(handle)?;
        let cur = current_bounds(handle)?;
        let work = work_area_for(hwnd);
        let margin = scaled_px(handle, BASE_MARGIN_PX);
        let threshold = scaled_px(handle, SNAP_THRESHOLD_PX);
        let snapped = snap_bounds_to_work_area(cur, work, margin, threshold);
        if snapped != cur {
            apply_bounds(handle, snapped);
        }
        Some(snapped)
    }
}

// ──────────────────────────── Non-Windows stub ─────────────────────────

#[cfg(not(windows))]
mod imp {
    use rune::WindowHandle;

    use super::WindowBounds;
    use crate::config::Anchor;

    pub fn is_pinned() -> bool {
        false
    }

    pub fn ensure_attached(_handle: &WindowHandle, _pinned: bool) -> bool {
        false
    }

    pub fn set_pinned(_handle: &WindowHandle, _pinned: bool) {}

    pub fn enforce_pin(_handle: &WindowHandle) {}

    pub fn set_locked_dock(_locked: bool) {}

    pub fn take_dock_dirty() -> bool {
        false
    }

    pub fn apply_right_dock(_handle: &WindowHandle, _logical_width: f32) -> Option<WindowBounds> {
        None
    }

    pub fn apply_anchor(_handle: &WindowHandle, _anchor: Anchor) -> Option<WindowBounds> {
        None
    }

    pub fn current_bounds(_handle: &WindowHandle) -> Option<WindowBounds> {
        None
    }

    pub fn apply_bounds(_handle: &WindowHandle, _bounds: WindowBounds) -> bool {
        false
    }

    pub fn take_dirty_bounds(_handle: &WindowHandle) -> Option<WindowBounds> {
        None
    }

    pub fn set_text_input_mode(_handle: &WindowHandle, _active: bool) {}
}

pub use imp::{
    apply_anchor, apply_bounds, apply_right_dock, current_bounds, enforce_pin, ensure_attached,
    is_pinned, set_locked_dock, set_pinned, set_text_input_mode, take_dirty_bounds,
    take_dock_dirty,
};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitize_rejects_tiny_or_absurd_bounds() {
        assert_eq!(sanitize_bounds(WindowBounds { x: 0, y: 0, width: 100, height: 800 }), None);
        assert_eq!(sanitize_bounds(WindowBounds { x: 0, y: 0, width: 1200, height: 100 }), None);
        assert_eq!(sanitize_bounds(WindowBounds { x: 0, y: 0, width: 20_000, height: 800 }), None);
        let ok = WindowBounds { x: -1920, y: 120, width: 1240, height: 920 };
        assert_eq!(sanitize_bounds(ok), Some(ok));
    }

    #[test]
    fn fit_keeps_on_screen_and_clamps_disconnected_monitor() {
        let screen = ScreenRect { x: 0, y: 0, width: 1920, height: 1080 };
        let inside = WindowBounds { x: 200, y: 100, width: 1240, height: 920 };
        assert_eq!(fit_bounds_to_screen(inside, screen), Some(inside));

        let offscreen = WindowBounds { x: 3000, y: 2000, width: 1240, height: 920 };
        let fitted = fit_bounds_to_screen(offscreen, screen).unwrap();
        assert_eq!(fitted.x, 1920 - 1240);
        assert_eq!(fitted.y, 1080 - 920);
    }

    #[test]
    fn save_and_load_bounds_round_trip() {
        let dir = std::env::temp_dir().join(format!("myriad-desktop-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let b = WindowBounds { x: 42, y: 84, width: 1100, height: 760 };
        save_bounds(&dir, b).unwrap();
        assert_eq!(load_bounds(&dir), Some(b));
        clear_bounds(&dir);
        assert_eq!(load_bounds(&dir), None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn dock_right_bounds_spans_work_area_height_and_hugs_right_edge() {
        let work = ScreenRect { x: 0, y: 0, width: 1920, height: 1032 };
        let b = dock_right_bounds(384.0, 1.25, work);
        assert_eq!(b.width, 480);
        assert_eq!(b.height, 1032);
        assert_eq!(b.x, 1920 - 480);
        assert_eq!(b.y, 0);

        let top_bar_work = ScreenRect { x: 1920, y: 48, width: 2560, height: 1392 };
        let b2 = dock_right_bounds(384.0, 1.5, top_bar_work);
        assert_eq!(b2.width, 576);
        assert_eq!(b2.height, 1392);
        assert_eq!(b2.x, 1920 + 2560 - 576);
        assert_eq!(b2.y, 48);
    }

    #[test]
    fn anchored_position_respects_work_area_and_margin() {
        let work = ScreenRect { x: 0, y: 0, width: 1920, height: 1032 };
        assert_eq!(anchored_position(680, 720, work, Anchor::TopRight, 14), (1226, 14));
        assert_eq!(anchored_position(680, 720, work, Anchor::BottomRight, 14), (1226, 298));
        assert_eq!(anchored_position(680, 720, work, Anchor::TopLeft, 14), (14, 14));
        assert_eq!(anchored_position(680, 720, work, Anchor::BottomLeft, 14), (14, 298));
    }

    #[test]
    fn snap_bounds_pulls_near_edges_into_alignment() {
        let work = ScreenRect { x: 0, y: 0, width: 1920, height: 1032 };
        let near = WindowBounds { x: 1210, y: 26, width: 680, height: 720 };
        let snapped = snap_bounds_to_work_area(near, work, 14, 28);
        assert_eq!(snapped.x, 1226);
        assert_eq!(snapped.y, 14);

        let middle = WindowBounds { x: 600, y: 200, width: 680, height: 720 };
        assert_eq!(snap_bounds_to_work_area(middle, work, 14, 28), middle);
    }
}
