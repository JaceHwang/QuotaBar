//! Attached Detail Card popup window (`WS_EX_LAYERED | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW
//! | WS_EX_TOPMOST`) matching `DetailWindow.cs`, `DetailVisual.cs`, and macOS `AppKit` Detail Card.
//!
//! Renders the official `quotabar-icon.png` logo, pin button, version badge, 4-stop horizontal
//! spectrum gradient quota bars, 7-day token chart with per-bar values, vector-iconed detail rows
//! with 2-line colored countdown segments, resize grip, and footer (avatar, Tibo X, GitHub, Settings).

#![allow(
    clippy::many_single_char_names,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::cast_precision_loss,
    clippy::similar_names,
    clippy::too_many_lines
)]

use std::mem::{size_of, zeroed};
use std::ptr::null_mut;
use std::sync::atomic::{AtomicIsize, Ordering};
use std::sync::mpsc;

use quotabar_model::{
    CodexDisplayLanguage, Point, QuotaCountdownSegmentRole, QuotaCountdownSegmenter,
    QuotaDetailRowValueStyle, QuotaLocalization, Rect, product_links,
};
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{
    DT_CENTER, DT_END_ELLIPSIS, DT_LEFT, DT_RIGHT, DT_SINGLELINE, DT_VCENTER, DeleteObject,
};
use windows_sys::Win32::UI::Controls::WM_MOUSELEAVE;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    ReleaseCapture, SetCapture, TME_LEAVE, TRACKMOUSEEVENT, TrackMouseEvent,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, CreateWindowExW, DefWindowProcW, DestroyWindow, GWLP_USERDATA,
    GetWindowLongPtrW, HHOOK, HWND_TOPMOST, IDC_ARROW, IDC_HAND, IDC_SIZENS, LoadCursorW,
    MSLLHOOKSTRUCT, PostMessageW, RegisterClassExW, SW_HIDE, SW_SHOWNOACTIVATE, SWP_NOACTIVATE,
    SWP_NOSIZE, SetCursor, SetWindowLongPtrW, SetWindowPos, SetWindowsHookExW, ShowWindow,
    UnhookWindowsHookEx, WH_MOUSE_LL, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_MOUSEWHEEL,
    WM_RBUTTONDOWN, WM_SETCURSOR, WNDCLASSEXW, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
    WS_EX_TOPMOST, WS_POPUP,
};

use crate::assets;
use crate::theme::{UiTheme, vibrant_quota_accent};
use crate::view_model::{AppCommand, DetailRenderState, RgbColor, SettingsPage};
use crate::win32::dib::LayeredSurface;
use crate::win32::platform::{
    contains_cjk, create_ui_font_for_lang, current_hinstance, cursor_pos, dpi_scale_for_window,
    to_wide, window_rect, work_area_for_point,
};
use crate::win32::widgets::{
    DetailRowIconKind, UiRect, draw_detail_row_icon, draw_gear_icon, draw_github_logo,
    draw_pin_icon, draw_x_logo,
};

const DETAIL_CLASS: &str = "QuotaBarDetailWindow";
const DETAIL_LOGICAL_WIDTH: f64 = 360.0;

/// Custom message posted from the low-level mouse hook to the controller HWND.
pub const WM_OUTSIDE_MOUSE_DOWN: u32 = 0x8000 + 20;

static HOOK_TARGET_HWND: AtomicIsize = AtomicIsize::new(0);
static HOOK_HANDLE: AtomicIsize = AtomicIsize::new(0);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DetailHoverTarget {
    None,
    Lock,
    Tibo,
    GitHub,
    Settings,
    ResizeGrip,
}

struct DetailWindowState {
    tx: mpsc::Sender<AppCommand>,
    lock_btn: UiRect,
    tibo_btn: UiRect,
    github_btn: UiRect,
    settings_btn: UiRect,
    resize_grip: UiRect,
    hovered: DetailHoverTarget,
    tracking_leave: bool,
    resizing: bool,
    resize_start_y: f64,
    resize_start_height: f64,
    scroll_offset_px: i32,
    max_scroll_px: i32,
    last_render: Option<DetailRenderState>,
}

impl DetailWindowState {
    fn hit_test(&self, px: i32, py: i32) -> DetailHoverTarget {
        if self.lock_btn.contains(px, py) {
            DetailHoverTarget::Lock
        } else if self.tibo_btn.contains(px, py) {
            DetailHoverTarget::Tibo
        } else if self.github_btn.contains(px, py) {
            DetailHoverTarget::GitHub
        } else if self.settings_btn.contains(px, py) {
            DetailHoverTarget::Settings
        } else if self.resize_grip.contains(px, py) {
            DetailHoverTarget::ResizeGrip
        } else {
            DetailHoverTarget::None
        }
    }
}

/// Manages the attached Detail Card popup and its on-demand `WH_MOUSE_LL` outside-click hook.
pub struct DetailWindow {
    hwnd: HWND,
    controller_hwnd: HWND,
    state_ptr: *mut DetailWindowState,
    visible: bool,
    last_state: Option<DetailRenderState>,
}

impl DetailWindow {
    /// Creates the hidden attached detail card window.
    #[must_use]
    pub fn new(controller_hwnd: HWND, tx: mpsc::Sender<AppCommand>) -> Self {
        let hinst = current_hinstance();
        let class_name = to_wide(DETAIL_CLASS);

        // SAFETY: `WNDCLASSEXW` is a plain POD struct valid when zeroed.
        let mut wc: WNDCLASSEXW = unsafe { zeroed() };
        wc.cbSize = u32::try_from(size_of::<WNDCLASSEXW>()).unwrap_or(0);
        wc.lpfnWndProc = Some(detail_wnd_proc);
        wc.hInstance = hinst;
        wc.lpszClassName = class_name.as_ptr();
        // SAFETY: Loading standard Win32 arrow cursor.
        wc.hCursor = unsafe { LoadCursorW(null_mut(), IDC_ARROW) };
        // SAFETY: Registering our unique detail card window class.
        let _ = unsafe { RegisterClassExW(&raw const wc) };

        let title = to_wide("QuotaBar");
        // SAFETY: Creating a hidden layered topmost detail popup with no activation.
        let hwnd = unsafe {
            CreateWindowExW(
                WS_EX_LAYERED | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
                class_name.as_ptr(),
                title.as_ptr(),
                WS_POPUP,
                0,
                0,
                360,
                580,
                null_mut(),
                null_mut(),
                hinst,
                null_mut(),
            )
        };

        let state = Box::new(DetailWindowState {
            tx,
            lock_btn: UiRect::empty(),
            tibo_btn: UiRect::empty(),
            github_btn: UiRect::empty(),
            settings_btn: UiRect::empty(),
            resize_grip: UiRect::empty(),
            hovered: DetailHoverTarget::None,
            tracking_leave: false,
            resizing: false,
            resize_start_y: 0.0,
            resize_start_height: 580.0,
            scroll_offset_px: 0,
            max_scroll_px: 0,
            last_render: None,
        });
        let state_ptr = Box::into_raw(state);
        if !hwnd.is_null() {
            // SAFETY: Storing `DetailWindowState` pointer in `GWLP_USERDATA`.
            unsafe { SetWindowLongPtrW(hwnd, GWLP_USERDATA, state_ptr as isize) };
        }

        Self {
            hwnd,
            controller_hwnd,
            state_ptr,
            visible: false,
            last_state: None,
        }
    }

    /// Underlying `HWND`.
    #[must_use]
    pub const fn hwnd(&self) -> HWND {
        self.hwnd
    }

    /// Whether the detail card is currently visible.
    #[must_use]
    pub const fn is_visible(&self) -> bool {
        self.visible
    }

    /// Hides the detail card and uninstalls the outside-click mouse hook.
    pub fn hide(&mut self) {
        if self.visible && !self.hwnd.is_null() {
            self.uninstall_mouse_hook();
            // SAFETY: Hiding our owned detail popup window.
            unsafe { ShowWindow(self.hwnd, SW_HIDE) };
            self.visible = false;
        }
    }

    /// Renders or hides the attached detail card anchored near `anchor`.
    pub fn render(&mut self, state: &DetailRenderState, anchor: Option<Rect>) {
        if self.hwnd.is_null() {
            return;
        }
        if !state.visible || state.content.is_none() {
            if self.visible {
                self.uninstall_mouse_hook();
                // SAFETY: Hiding our owned detail popup window.
                unsafe { ShowWindow(self.hwnd, SW_HIDE) };
                self.visible = false;
            }
            self.last_state = Some(state.clone());
            return;
        }

        if self.last_state.as_ref() == Some(state) && self.visible {
            return;
        }

        let scale = dpi_scale_for_window(self.hwnd);
        let anchor_rect = anchor.unwrap_or_else(|| {
            let work = work_area_for_point(cursor_pos());
            Rect::new(work.x + work.width - 24.0, work.y + 24.0, 1.0, 1.0)
        });
        let work = work_area_for_point(Point::new(anchor_rect.x, anchor_rect.y));
        let max_logical_h = (work.height / scale).max(220.0);
        let logical_h = state.logical_height.clamp(220.0, max_logical_h);

        let scroll_offset = if self.state_ptr.is_null() {
            0
        } else {
            // SAFETY: `self.state_ptr` is owned by `self` on the UI thread.
            unsafe { (*self.state_ptr).scroll_offset_px }
        };

        let Some((surface, layout)) =
            render_detail_surface_with_layout(state, logical_h, scale, scroll_offset)
        else {
            return;
        };

        let width_px = surface.width();
        let height_px = surface.height();

        if !self.state_ptr.is_null() {
            // SAFETY: `self.state_ptr` is owned by `self` on the UI thread.
            unsafe {
                let st = &mut *self.state_ptr;
                st.lock_btn = layout.lock_btn;
                st.tibo_btn = layout.tibo_btn;
                st.github_btn = layout.github_btn;
                st.settings_btn = layout.settings_btn;
                st.resize_grip = layout.resize_grip;
                st.max_scroll_px = layout.max_scroll_px;
                st.scroll_offset_px = st.scroll_offset_px.clamp(0, layout.max_scroll_px);
                st.last_render = Some(state.clone());
            }
        }

        let gap = 5.0 * scale;
        let desired_x = anchor_rect.x + anchor_rect.width - f64::from(width_px);
        let mut desired_y = anchor_rect.y + anchor_rect.height + gap;
        if desired_y + f64::from(height_px) > work.y + work.height {
            desired_y = anchor_rect.y - f64::from(height_px) - gap;
        }
        let clamped = work.clamp(
            desired_x,
            desired_y,
            f64::from(width_px),
            f64::from(height_px),
        );
        let (pos_x, pos_y) = (clamped.x.round() as i32, clamped.y.round() as i32);

        surface.present_to_layered_window(self.hwnd, pos_x, pos_y, 255);

        if !self.visible {
            // SAFETY: Showing our owned detail card without stealing focus.
            unsafe { ShowWindow(self.hwnd, SW_SHOWNOACTIVATE) };
            // SAFETY: Positioning detail card topmost without activating.
            unsafe {
                SetWindowPos(
                    self.hwnd,
                    HWND_TOPMOST,
                    pos_x,
                    pos_y,
                    0,
                    0,
                    SWP_NOACTIVATE | SWP_NOSIZE,
                )
            };
            self.visible = true;
            self.install_mouse_hook();
        }
        self.last_state = Some(state.clone());
    }

    fn install_mouse_hook(&self) {
        if HOOK_HANDLE.load(Ordering::Acquire) != 0 {
            return;
        }
        HOOK_TARGET_HWND.store(self.controller_hwnd as isize, Ordering::Release);
        // SAFETY: Installing a process-wide low-level mouse hook only while the detail popup is visible.
        let hook =
            unsafe { SetWindowsHookExW(WH_MOUSE_LL, Some(low_level_mouse_proc), null_mut(), 0) };
        if !hook.is_null() {
            HOOK_HANDLE.store(hook as isize, Ordering::Release);
        }
    }

    #[allow(clippy::unused_self)]
    fn uninstall_mouse_hook(&self) {
        let raw = HOOK_HANDLE.swap(0, Ordering::AcqRel);
        if raw != 0 {
            let hook = raw as HHOOK;
            // SAFETY: Unhooking the `WH_MOUSE_LL` handle installed by `install_mouse_hook`.
            let _ = unsafe { UnhookWindowsHookEx(hook) };
        }
    }
}

impl Drop for DetailWindow {
    fn drop(&mut self) {
        self.uninstall_mouse_hook();
        if !self.hwnd.is_null() {
            // SAFETY: Clearing user data before destroying detail HWND.
            unsafe { SetWindowLongPtrW(self.hwnd, GWLP_USERDATA, 0) };
            // SAFETY: Destroying owned detail HWND.
            unsafe { DestroyWindow(self.hwnd) };
            self.hwnd = null_mut();
        }
        if !self.state_ptr.is_null() {
            // SAFETY: Reclaiming boxed `DetailWindowState`.
            let _ = unsafe { Box::from_raw(self.state_ptr) };
            self.state_ptr = null_mut();
        }
    }
}

unsafe extern "system" fn low_level_mouse_proc(
    code: i32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if code >= 0 {
        let msg = u32::try_from(wparam).unwrap_or(0);
        if (msg == WM_LBUTTONDOWN || msg == WM_RBUTTONDOWN) && lparam != 0 {
            let target = HOOK_TARGET_HWND.load(Ordering::Acquire) as HWND;
            if !target.is_null() {
                // SAFETY: `lparam` points to an OS-provided `MSLLHOOKSTRUCT` for `WH_MOUSE_LL`.
                let info = unsafe { &*(lparam as *const MSLLHOOKSTRUCT) };
                let packed_x = u32::from(info.pt.x as u16) as usize;
                #[allow(clippy::cast_possible_wrap)]
                let packed_y = u32::from(info.pt.y as u16) as isize;
                // SAFETY: Posting outside-click coordinates asynchronously to our controller HWND.
                let _ = unsafe { PostMessageW(target, WM_OUTSIDE_MOUSE_DOWN, packed_x, packed_y) };
            }
        }
    }
    // SAFETY: Forwarding to the next hook in the Windows chain.
    unsafe { CallNextHookEx(null_mut(), code, wparam, lparam) }
}

struct DetailPaintLayout {
    lock_btn: UiRect,
    tibo_btn: UiRect,
    github_btn: UiRect,
    settings_btn: UiRect,
    resize_grip: UiRect,
    max_scroll_px: i32,
}

/// Renders the attached Detail Card to an off-screen `LayeredSurface` (used by live window and CI screenshots).
#[must_use]
pub fn render_detail_surface(
    state: &DetailRenderState,
    scale: f64,
    scroll_offset: i32,
) -> Option<LayeredSurface> {
    let logical_h = state.logical_height.max(220.0);
    render_detail_surface_with_layout(state, logical_h, scale, scroll_offset)
        .map(|(surface, _)| surface)
}

fn render_detail_surface_with_layout(
    state: &DetailRenderState,
    logical_h: f64,
    scale: f64,
    scroll_offset: i32,
) -> Option<(LayeredSurface, DetailPaintLayout)> {
    let width_px = (DETAIL_LOGICAL_WIDTH * scale).round() as i32;
    let height_px = (logical_h * scale).round() as i32;
    let mut surface = LayeredSurface::new(width_px, height_px)?;
    let layout = paint_detail_surface(
        &mut surface,
        state,
        scale,
        scroll_offset,
        DetailHoverTarget::None,
    );
    Some((surface, layout))
}

fn infer_row_icon(label: &str, idx: usize, total: usize) -> DetailRowIconKind {
    let lower = label.to_ascii_lowercase();
    if idx + 1 == total || lower.contains("updated") || label.contains("更新") {
        DetailRowIconKind::Refresh
    } else if lower.contains("credit") {
        DetailRowIconKind::Credits
    } else if lower.contains("bank")
        && (label.contains("到期")
            || lower.contains("expiry")
            || lower.contains("detail")
            || label.contains("详情")
            || label.contains("詳情")
            || label.chars().any(|c| c.is_ascii_digit()))
    {
        DetailRowIconKind::Bank
    } else if lower.contains("reset")
        || label.contains("重置")
        || label.contains("重設")
        || lower.contains("bank")
    {
        DetailRowIconKind::Clock
    } else {
        DetailRowIconKind::Plan
    }
}

fn paint_detail_surface(
    surface: &mut LayeredSurface,
    state: &DetailRenderState,
    scale: f64,
    scroll_offset: i32,
    hovered: DetailHoverTarget,
) -> DetailPaintLayout {
    let w = surface.width();
    let h = surface.height();
    let s = |v: f64| -> i32 { (v * scale).round() as i32 };
    let theme = UiTheme::for_mode(state.dark);

    let bg = theme.surface;
    let fg = theme.fg;
    let muted = theme.muted;
    let border = theme.detail_border;
    let track = theme.track;

    surface.fill_round_rect(0, 0, w, h, s(12.0), bg, 255);
    surface.stroke_round_rect(0, 0, w, h, s(12.0), border, 220);

    let cjk = state
        .content
        .as_ref()
        .is_some_and(|c| contains_cjk(&c.title));
    let font_title = create_ui_font_for_lang(s(18.0), true, false, cjk);
    let font_pct = create_ui_font_for_lang(s(28.0), true, false, cjk);
    let font_section = create_ui_font_for_lang(s(16.0), true, false, cjk);
    let font_label = create_ui_font_for_lang(s(14.0), false, true, cjk);
    let font_row_label = create_ui_font_for_lang(s(13.0), false, true, cjk);
    let font_body = create_ui_font_for_lang(s(13.0), false, false, cjk);
    let font_digits = create_ui_font_for_lang(s(16.0), false, true, cjk);
    let font_small = create_ui_font_for_lang(s(11.0), false, false, cjk);
    let font_tiny = create_ui_font_for_lang(s(10.0), false, false, cjk);

    let pad = s(16.0);
    let bar_w = w - pad * 2;
    let mut y = s(13.0);

    // Header: official circular QuotaBar logo PNG (theme-aware) + title + pin button + version badge.
    let logo_sz = s(28.0);
    if let Some(logo) = assets::quota_icon(state.dark).or_else(assets::application_logo) {
        surface.blit_rgba(logo, pad, y, logo_sz, logo_sz, true, 255);
    } else {
        surface.fill_circle(
            f64::from(pad + logo_sz / 2),
            f64::from(y + logo_sz / 2),
            f64::from(logo_sz) * 0.45,
            state.primary_accent,
            255,
        );
    }

    let badge_text_w = surface.measure_text_width(&state.version_badge, font_tiny);
    let badge_w = (badge_text_w + s(14.0)).max(s(44.0));
    let badge_h = s(20.0);
    let badge_x = w - pad - badge_w;
    let badge_y = y + (logo_sz - badge_h) / 2;
    let badge_border = if state.dark {
        RgbColor::new(98, 102, 114)
    } else {
        RgbColor::new(196, 200, 208)
    };
    surface.stroke_round_rect(
        badge_x,
        badge_y,
        badge_w,
        badge_h,
        s(9.0),
        badge_border,
        220,
    );
    surface.draw_text(
        &state.version_badge,
        badge_x,
        badge_y,
        badge_w,
        badge_h,
        font_tiny,
        muted,
        DT_CENTER | DT_VCENTER | DT_SINGLELINE,
    );

    let lock_btn = UiRect::new(
        badge_x - s(32.0),
        y + (logo_sz - s(24.0)) / 2,
        s(26.0),
        s(24.0),
    );
    let lock_hovered = hovered == DetailHoverTarget::Lock;
    let pin_fill = if state.locked || lock_hovered {
        if state.dark {
            RgbColor::new(64, 68, 78)
        } else {
            RgbColor::new(226, 230, 238)
        }
    } else if state.dark {
        RgbColor::new(44, 46, 54)
    } else {
        RgbColor::new(241, 243, 247)
    };
    surface.fill_round_rect(
        lock_btn.x,
        lock_btn.y,
        lock_btn.w,
        lock_btn.h,
        s(8.0),
        pin_fill,
        255,
    );
    surface.stroke_round_rect(
        lock_btn.x,
        lock_btn.y,
        lock_btn.w,
        lock_btn.h,
        s(8.0),
        badge_border,
        if lock_hovered { 220 } else { 140 },
    );
    draw_pin_icon(
        surface,
        lock_btn.x + s(5.0),
        lock_btn.y + s(4.0),
        s(16.0),
        state.locked,
        if state.locked || lock_hovered {
            fg
        } else {
            muted
        },
    );

    let Some(content) = &state.content else {
        // SAFETY: Deleting temporary fonts created above.
        unsafe { DeleteObject(font_title) };
        // SAFETY: Deleting temporary fonts created above.
        unsafe { DeleteObject(font_pct) };
        // SAFETY: Deleting temporary fonts created above.
        unsafe { DeleteObject(font_section) };
        // SAFETY: Deleting temporary fonts created above.
        unsafe { DeleteObject(font_label) };
        // SAFETY: Deleting temporary fonts created above.
        unsafe { DeleteObject(font_row_label) };
        // SAFETY: Deleting temporary fonts created above.
        unsafe { DeleteObject(font_body) };
        // SAFETY: Deleting temporary fonts created above.
        unsafe { DeleteObject(font_digits) };
        // SAFETY: Deleting temporary fonts created above.
        unsafe { DeleteObject(font_small) };
        // SAFETY: Deleting temporary fonts created above.
        unsafe { DeleteObject(font_tiny) };
        return DetailPaintLayout {
            lock_btn,
            tibo_btn: UiRect::empty(),
            github_btn: UiRect::empty(),
            settings_btn: UiRect::empty(),
            resize_grip: UiRect::empty(),
            max_scroll_px: 0,
        };
    };

    surface.draw_text(
        &content.title,
        pad + logo_sz + s(8.0),
        y,
        (lock_btn.x - pad - logo_sz - s(14.0)).max(60),
        logo_sz,
        font_title,
        fg,
        DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS,
    );
    y += logo_sz + s(9.0);

    // Primary & secondary quota progress bars (4-stop spectrum gradient!).
    for win in &content.quota_windows {
        let accent = vibrant_quota_accent(win.remaining_percent, state.dark);
        let rem_text = format!("{}%", win.remaining_percent);
        surface.draw_text(
            &win.label,
            pad,
            y,
            bar_w / 2,
            s(30.0),
            font_label,
            fg,
            DT_LEFT | DT_VCENTER | DT_SINGLELINE,
        );
        surface.draw_text(
            &rem_text,
            pad + bar_w / 2,
            y,
            bar_w / 2,
            s(30.0),
            font_pct,
            accent,
            DT_RIGHT | DT_VCENTER | DT_SINGLELINE,
        );
        y += s(32.0);
        let bar_h = s(5.0).max(4);
        surface.fill_spectrum_progress(pad, y, bar_w, bar_h, s(2.5), win.remaining_percent, track);
        y += bar_h + s(9.0);
    }

    surface.draw_hline(0, y, w, border, 150);
    y += s(9.0);

    // 7-day Token Usage bar chart with values above bars.
    if let Some(token_usage) = &content.token_usage {
        surface.draw_text(
            &token_usage.title,
            pad,
            y,
            bar_w / 2,
            s(22.0),
            font_section,
            fg,
            DT_LEFT | DT_VCENTER | DT_SINGLELINE,
        );
        surface.draw_text(
            &token_usage.total_label,
            pad + bar_w / 2,
            y,
            bar_w / 2,
            s(22.0),
            font_small,
            muted,
            DT_RIGHT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS,
        );
        y += s(28.0);

        let days = &token_usage.days;
        let max_bar_h = s(42.0);
        let value_h = s(14.0);
        let bar_top_base = y + value_h + s(4.0);
        let bar_bottom = bar_top_base + max_bar_h;
        let date_y = bar_bottom + s(5.0);

        if !days.is_empty() {
            let col_w = bar_w / i32::try_from(days.len()).unwrap_or(7).max(1);
            let max_tok = days.iter().map(|d| d.tokens).max().unwrap_or(1).max(1);
            for (idx, day) in days.iter().enumerate() {
                let cx = pad + i32::try_from(idx).unwrap_or(0) * col_w;
                let amount_text = QuotaLocalization::new(CodexDisplayLanguage::English)
                    .compact_token_count(day.tokens.max(0));
                let val_color = if day.is_current_day {
                    state.primary_accent
                } else {
                    muted
                };
                surface.draw_text(
                    &amount_text,
                    cx,
                    y,
                    col_w,
                    value_h,
                    font_tiny,
                    val_color,
                    DT_CENTER | DT_VCENTER | DT_SINGLELINE,
                );

                let bar_col_w = s(18.0).min(col_w - s(8.0)).max(s(8.0));
                let bx = cx + (col_w - bar_col_w) / 2;
                let bh = if day.tokens <= 0 {
                    s(2.0).max(2)
                } else {
                    ((f64::from(max_bar_h) * (day.tokens as f64) / (max_tok as f64)).round() as i32)
                        .clamp(s(4.0), max_bar_h)
                };
                let by = bar_bottom - bh;
                let bar_color = if day.is_current_day {
                    state.primary_accent
                } else {
                    border
                };
                surface.fill_round_rect(bx, by, bar_col_w, bh, s(3.0), bar_color, 255);
                surface.draw_text(
                    &day.label,
                    cx,
                    date_y,
                    col_w,
                    s(14.0),
                    font_tiny,
                    muted,
                    DT_CENTER | DT_VCENTER | DT_SINGLELINE,
                );
            }
        }
        y = date_y + s(20.0);
        surface.draw_hline(0, y, w, border, 150);
        y += s(6.0);
    }

    // Reserve footer + resize grip at the bottom.
    let footer_h = s(44.0);
    let grip_h = s(14.0);
    let footer_top = h - footer_h;
    let grip_top = footer_top - grip_h;
    let rows_bottom = grip_top - s(2.0);

    // Measure variable row heights (2-line countdown rows are taller than single-line rows).
    let row_heights: Vec<i32> = content
        .rows
        .iter()
        .map(|row| {
            if row.value_style == QuotaDetailRowValueStyle::ResetCountdown
                && row.value.contains(['(', '（'])
            {
                s(42.0)
            } else {
                s(31.0)
            }
        })
        .collect();
    let total_rows_h: i32 = row_heights.iter().sum();
    let viewport_h = (rows_bottom - y).max(0);
    let max_scroll_px = (total_rows_h - viewport_h).max(0);
    let clamped_scroll = scroll_offset.clamp(0, max_scroll_px);

    let icon_sz = s(15.0);
    let mut row_y = y - clamped_scroll;
    let total_rows = content.rows.len();
    for (idx, row) in content.rows.iter().enumerate() {
        let rh = row_heights[idx];
        if row_y + rh >= y && row_y <= rows_bottom {
            let icon_kind = infer_row_icon(&row.label, idx, total_rows);
            draw_detail_row_icon(
                surface,
                icon_kind,
                pad,
                row_y + (rh - icon_sz) / 2,
                icon_sz,
                muted,
            );
            let label_x = pad + icon_sz + s(8.0);
            let label_w = s(134.0);
            surface.draw_text(
                &row.label,
                label_x,
                row_y,
                label_w,
                rh,
                font_row_label,
                fg,
                DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS,
            );

            let val_x = label_x + label_w;
            let val_w = (w - pad - val_x).max(60);
            if row.value_style == QuotaDetailRowValueStyle::ResetCountdown {
                let accent = row
                    .accent_remaining_percent
                    .map_or(fg, |pct| vibrant_quota_accent(pct, state.dark));
                // Segment the full value first so `QuotaCountdownSegmenter` recognizes reset prefixes,
                // then lift a trailing parenthesized date segment onto line 2.
                let mut segments = QuotaCountdownSegmenter::segments(&row.value);
                let line2 = segments
                    .last()
                    .is_some_and(|seg| {
                        seg.role == QuotaCountdownSegmentRole::Plain
                            && seg.text.trim_start().starts_with(['(', '（'])
                    })
                    .then(|| segments.pop().map(|seg| seg.text.trim().to_owned()))
                    .flatten();
                let mut total_w = 0;
                let seg_widths: Vec<(i32, bool)> = segments
                    .iter()
                    .map(|seg| {
                        let is_digits = seg.role == QuotaCountdownSegmentRole::Digits;
                        let f = if is_digits { font_digits } else { font_small };
                        let sw = surface.measure_text_width(&seg.text, f);
                        total_w += sw;
                        (sw, is_digits)
                    })
                    .collect();
                let line1_y = if line2.is_some() {
                    row_y + s(3.0)
                } else {
                    row_y + (rh - s(20.0)) / 2
                };
                let mut cur_x = (w - pad - total_w).max(val_x);
                for (seg, (sw, is_digits)) in segments.iter().zip(seg_widths) {
                    let f = if is_digits { font_digits } else { font_small };
                    let col = if is_digits { accent } else { muted };
                    let y_nudge = if is_digits { 0 } else { s(2.0) };
                    surface.draw_text(
                        &seg.text,
                        cur_x,
                        line1_y + y_nudge,
                        sw + s(2.0),
                        s(20.0),
                        f,
                        col,
                        DT_LEFT | DT_VCENTER | DT_SINGLELINE,
                    );
                    cur_x += sw;
                }
                if let Some(date_line) = line2.as_deref() {
                    surface.draw_text(
                        date_line,
                        val_x,
                        row_y + s(23.0),
                        val_w,
                        s(16.0),
                        font_small,
                        muted,
                        DT_RIGHT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS,
                    );
                }
            } else {
                surface.draw_text(
                    &row.value,
                    val_x,
                    row_y,
                    val_w,
                    rh,
                    font_body,
                    fg,
                    DT_RIGHT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS,
                );
            }
            if idx + 1 < total_rows {
                surface.draw_hline(label_x, row_y + rh - 1, w - pad - label_x, border, 110);
            }
        }
        row_y += rh;
    }

    // Re-fill footer & resize grip background to cleanly clip scrolled rows (square top, rounded bottom).
    surface.fill_round_rect(
        1,
        grip_top,
        w - 2,
        (h - grip_top - s(12.0)).max(1),
        0,
        bg,
        255,
    );
    surface.fill_round_rect(1, h - s(24.0), w - 2, s(23.0), s(11.0), bg, 255);
    surface.stroke_round_rect(0, 0, w, h, s(12.0), border, 220);

    let resize_grip = UiRect::new(pad, grip_top, bar_w, grip_h);
    let grip_col = if hovered == DetailHoverTarget::ResizeGrip {
        fg
    } else {
        muted
    };
    surface.fill_round_rect(
        (w - s(22.0)) / 2,
        grip_top + s(5.0),
        s(22.0),
        s(3.0).max(2),
        s(2.0),
        grip_col,
        if hovered == DetailHoverTarget::ResizeGrip {
            235
        } else {
            180
        },
    );
    surface.draw_hline(0, footer_top, w, border, 150);

    // Footer: account avatar + name + Tibo X + GitHub + Settings gear.
    let fy = footer_top + s(9.0);
    let avatar_d = s(26.0);
    surface.fill_circle(
        f64::from(pad + avatar_d / 2),
        f64::from(fy + avatar_d / 2),
        f64::from(avatar_d) * 0.5,
        RgbColor::new(81, 93, 136),
        255,
    );
    surface.draw_text(
        &state.account_initial,
        pad,
        fy,
        avatar_d,
        avatar_d,
        font_label,
        RgbColor::new(255, 255, 255),
        DT_CENTER | DT_VCENTER | DT_SINGLELINE,
    );

    let settings_btn = UiRect::new(w - pad - s(24.0), fy, s(24.0), s(26.0));
    let github_btn = UiRect::new(settings_btn.x - s(72.0), fy, s(68.0), s(26.0));
    let tibo_btn = UiRect::new(github_btn.x - s(60.0), fy, s(56.0), s(26.0));

    surface.draw_text(
        &state.account_name,
        pad + avatar_d + s(8.0),
        fy,
        (tibo_btn.x - pad - avatar_d - s(12.0)).max(36),
        s(26.0),
        font_body,
        fg,
        DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS,
    );

    // Tibo (X logo + underlined Tibo ↗).
    let tibo_col = if hovered == DetailHoverTarget::Tibo {
        fg
    } else {
        muted
    };
    draw_x_logo(
        surface,
        tibo_btn.x + s(2.0),
        tibo_btn.y + s(7.0),
        s(12.0),
        fg,
    );
    let tibo_w = surface.measure_text_width("Tibo", font_small);
    surface.draw_text(
        "Tibo ↗",
        tibo_btn.x + s(17.0),
        tibo_btn.y,
        tibo_btn.w - s(17.0),
        tibo_btn.h,
        font_small,
        tibo_col,
        DT_LEFT | DT_VCENTER | DT_SINGLELINE,
    );
    surface.draw_hline(
        tibo_btn.x + s(17.0),
        tibo_btn.y + tibo_btn.h / 2 + s(7.0),
        tibo_w,
        tibo_col,
        if hovered == DetailHoverTarget::Tibo {
            220
        } else {
            160
        },
    );

    // GitHub (logo + underlined GitHub ↗).
    let gh_col = if hovered == DetailHoverTarget::GitHub {
        fg
    } else {
        muted
    };
    draw_github_logo(
        surface,
        github_btn.x + s(2.0),
        github_btn.y + s(6.0),
        s(14.0),
        gh_col,
    );
    let gh_w = surface.measure_text_width("GitHub", font_small);
    surface.draw_text(
        "GitHub ↗",
        github_btn.x + s(19.0),
        github_btn.y,
        github_btn.w - s(19.0),
        github_btn.h,
        font_small,
        gh_col,
        DT_LEFT | DT_VCENTER | DT_SINGLELINE,
    );
    surface.draw_hline(
        github_btn.x + s(19.0),
        github_btn.y + github_btn.h / 2 + s(7.0),
        gh_w,
        gh_col,
        if hovered == DetailHoverTarget::GitHub {
            220
        } else {
            160
        },
    );

    // Settings gear icon.
    let gear_hovered = hovered == DetailHoverTarget::Settings;
    if gear_hovered {
        surface.fill_round_rect(
            settings_btn.x,
            settings_btn.y,
            settings_btn.w,
            settings_btn.h,
            s(7.0),
            if state.dark {
                RgbColor::new(255, 255, 255)
            } else {
                RgbColor::new(15, 23, 42)
            },
            if state.dark { 28 } else { 18 },
        );
    }
    draw_gear_icon(
        surface,
        settings_btn.x + s(4.0),
        settings_btn.y + s(5.0),
        s(16.0),
        if gear_hovered { fg } else { muted },
    );

    // SAFETY: Deleting temporary fonts created above.
    unsafe { DeleteObject(font_title) };
    // SAFETY: Deleting temporary fonts created above.
    unsafe { DeleteObject(font_pct) };
    // SAFETY: Deleting temporary fonts created above.
    unsafe { DeleteObject(font_section) };
    // SAFETY: Deleting temporary fonts created above.
    unsafe { DeleteObject(font_label) };
    // SAFETY: Deleting temporary fonts created above.
    unsafe { DeleteObject(font_row_label) };
    // SAFETY: Deleting temporary fonts created above.
    unsafe { DeleteObject(font_body) };
    // SAFETY: Deleting temporary fonts created above.
    unsafe { DeleteObject(font_digits) };
    // SAFETY: Deleting temporary fonts created above.
    unsafe { DeleteObject(font_small) };
    // SAFETY: Deleting temporary fonts created above.
    unsafe { DeleteObject(font_tiny) };

    DetailPaintLayout {
        lock_btn,
        tibo_btn,
        github_btn,
        settings_btn,
        resize_grip,
        max_scroll_px,
    }
}

unsafe extern "system" fn detail_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    // SAFETY: Reading `GWLP_USERDATA` stored by `DetailWindow::new`.
    let ptr = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) } as *mut DetailWindowState;
    if ptr.is_null() {
        // SAFETY: Forwarding messages prior to state attachment.
        return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
    }
    // SAFETY: `ptr` remains valid while `DetailWindow` is alive on the UI thread.
    let state = unsafe { &mut *ptr };

    match msg {
        WM_LBUTTONDOWN => {
            let px = i32::from((lparam & 0xFFFF) as i16);
            let py = i32::from(((lparam >> 16) & 0xFFFF) as i16);
            if state.lock_btn.contains(px, py) {
                let _ = state.tx.send(AppCommand::ToggleDetailLock);
                return 0;
            }
            if state.tibo_btn.contains(px, py) {
                let _ = state.tx.send(AppCommand::OpenExternalUrl(
                    product_links::TIBO_PROFILE_URL.to_owned(),
                ));
                return 0;
            }
            if state.github_btn.contains(px, py) {
                let _ = state.tx.send(AppCommand::OpenExternalUrl(
                    product_links::REPOSITORY.to_owned(),
                ));
                return 0;
            }
            if state.settings_btn.contains(px, py) {
                let _ = state
                    .tx
                    .send(AppCommand::OpenSettings(Some(SettingsPage::Account)));
                return 0;
            }
            if state.resize_grip.contains(px, py) {
                state.resizing = true;
                state.resize_start_y = cursor_pos().y;
                state.resize_start_height = state
                    .last_render
                    .as_ref()
                    .map_or(580.0, |r| r.logical_height);
                // SAFETY: Capturing mouse while dragging bottom resize grip.
                unsafe { SetCapture(hwnd) };
                return 0;
            }
            0
        }
        WM_MOUSEMOVE => {
            if !state.tracking_leave {
                let mut tme = TRACKMOUSEEVENT {
                    cbSize: u32::try_from(size_of::<TRACKMOUSEEVENT>()).unwrap_or(0),
                    dwFlags: TME_LEAVE,
                    hwndTrack: hwnd,
                    dwHoverTime: 0,
                };
                // SAFETY: `tme` is a valid `TRACKMOUSEEVENT` for our owned detail popup.
                let _ = unsafe { TrackMouseEvent(&raw mut tme) };
                state.tracking_leave = true;
            }
            if state.resizing {
                let scale = dpi_scale_for_window(hwnd);
                let dy_dip = (cursor_pos().y - state.resize_start_y) / scale;
                let next_h = (state.resize_start_height + dy_dip).max(220.0);
                let _ = state.tx.send(AppCommand::DetailResizeHeight(next_h));
            } else {
                let px = i32::from((lparam & 0xFFFF) as i16);
                let py = i32::from(((lparam >> 16) & 0xFFFF) as i16);
                let next_hover = state.hit_test(px, py);
                if next_hover != state.hovered {
                    state.hovered = next_hover;
                    repaint_detail_in_place(hwnd, state);
                }
            }
            0
        }
        WM_MOUSELEAVE => {
            state.tracking_leave = false;
            if state.hovered != DetailHoverTarget::None {
                state.hovered = DetailHoverTarget::None;
                repaint_detail_in_place(hwnd, state);
            }
            0
        }
        WM_SETCURSOR => {
            let cursor_id = if state.resizing || state.hovered == DetailHoverTarget::ResizeGrip {
                IDC_SIZENS
            } else if state.hovered != DetailHoverTarget::None {
                IDC_HAND
            } else {
                IDC_ARROW
            };
            // SAFETY: Loading standard Win32 hand, resize, or arrow cursor.
            let cur = unsafe { LoadCursorW(null_mut(), cursor_id) };
            // SAFETY: Applying interactive cursor for the detail card.
            unsafe { SetCursor(cur) };
            1
        }
        WM_LBUTTONUP => {
            if state.resizing {
                state.resizing = false;
                // SAFETY: Releasing mouse capture after resize drag completes.
                unsafe { ReleaseCapture() };
            }
            0
        }
        WM_MOUSEWHEEL => {
            #[allow(clippy::cast_possible_wrap)]
            let delta = i32::from(((wparam >> 16) & 0xFFFF) as i16);
            let step = (36.0 * dpi_scale_for_window(hwnd)).round() as i32;
            let next = if delta > 0 {
                state.scroll_offset_px.saturating_sub(step)
            } else {
                state.scroll_offset_px.saturating_add(step)
            }
            .clamp(0, state.max_scroll_px);
            if next != state.scroll_offset_px {
                state.scroll_offset_px = next;
                repaint_detail_in_place(hwnd, state);
            }
            0
        }
        _ => {
            // SAFETY: Forwarding unhandled messages to default Win32 procedure.
            unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
        }
    }
}

fn repaint_detail_in_place(hwnd: HWND, state: &mut DetailWindowState) {
    if let (Some(render), Some(rect)) = (state.last_render.clone(), window_rect(hwnd)) {
        let scale = dpi_scale_for_window(hwnd);
        let w_px = rect.width.round() as i32;
        let h_px = rect.height.round() as i32;
        if let Some(mut surface) = LayeredSurface::new(w_px, h_px) {
            let layout = paint_detail_surface(
                &mut surface,
                &render,
                scale,
                state.scroll_offset_px,
                state.hovered,
            );
            state.lock_btn = layout.lock_btn;
            state.tibo_btn = layout.tibo_btn;
            state.github_btn = layout.github_btn;
            state.settings_btn = layout.settings_btn;
            state.resize_grip = layout.resize_grip;
            state.max_scroll_px = layout.max_scroll_px;
            surface.present_to_layered_window(
                hwnd,
                rect.x.round() as i32,
                rect.y.round() as i32,
                255,
            );
        }
    }
}
