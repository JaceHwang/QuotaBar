//! Attached Detail Card popup window (`WS_EX_LAYERED | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW
//! | WS_EX_TOPMOST`) displaying 5h/7d progress bars, 7-day token chart, countdowns, Bank credits,
//! bottom resize grip, footer links, and an on-demand outside-click low-level mouse hook.

use std::mem::{size_of, zeroed};
use std::ptr::null_mut;
use std::sync::atomic::{AtomicIsize, Ordering};
use std::sync::mpsc;

use quotabar_model::{Point, Rect, product_links};
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{
    DT_CENTER, DT_END_ELLIPSIS, DT_LEFT, DT_RIGHT, DT_SINGLELINE, DT_VCENTER, DeleteObject,
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{ReleaseCapture, SetCapture};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, CreateWindowExW, DefWindowProcW, DestroyWindow, GWLP_USERDATA,
    GetWindowLongPtrW, HHOOK, HWND_TOPMOST, IDC_ARROW, LoadCursorW, MSLLHOOKSTRUCT, PostMessageW,
    RegisterClassExW, SW_HIDE, SW_SHOWNOACTIVATE, SWP_NOACTIVATE, SWP_NOSIZE, SetWindowLongPtrW,
    SetWindowPos, SetWindowsHookExW, ShowWindow, UnhookWindowsHookEx, WH_MOUSE_LL, WM_LBUTTONDOWN,
    WM_LBUTTONUP, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_RBUTTONDOWN, WNDCLASSEXW, WS_EX_LAYERED,
    WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};

use crate::view_model::{AppCommand, DetailRenderState, RgbColor, SettingsPage};
use crate::win32::dib::LayeredSurface;
use crate::win32::platform::{
    create_ui_font, current_hinstance, cursor_pos, dpi_scale_for_window, to_wide, window_rect,
    work_area_for_point,
};

const DETAIL_CLASS: &str = "QuotaBarDetailWindow";
const DETAIL_LOGICAL_WIDTH: f64 = 360.0;

/// Custom message posted from the low-level mouse hook to the controller HWND.
pub const WM_OUTSIDE_MOUSE_DOWN: u32 = 0x8000 + 20;

static HOOK_TARGET_HWND: AtomicIsize = AtomicIsize::new(0);
static HOOK_HANDLE: AtomicIsize = AtomicIsize::new(0);

#[derive(Debug, Clone, Copy)]
struct HitRect {
    x: i32,
    y: i32,
    w: i32,
    h: i32,
}

impl HitRect {
    const fn empty() -> Self {
        Self {
            x: 0,
            y: 0,
            w: 0,
            h: 0,
        }
    }

    const fn contains(self, px: i32, py: i32) -> bool {
        self.w > 0
            && self.h > 0
            && px >= self.x
            && px <= self.x + self.w
            && py >= self.y
            && py <= self.y + self.h
    }
}

struct DetailWindowState {
    tx: mpsc::Sender<AppCommand>,
    lock_btn: HitRect,
    tibo_btn: HitRect,
    github_btn: HitRect,
    settings_btn: HitRect,
    resize_grip: HitRect,
    resizing: bool,
    resize_start_y: f64,
    resize_start_height: f64,
    scroll_offset_px: i32,
    max_scroll_px: i32,
}

/// Manages the native Win32 attached Detail Card popup and its on-demand outside-click hook.
pub struct DetailWindow {
    hwnd: HWND,
    controller_hwnd: HWND,
    state_ptr: *mut DetailWindowState,
    visible: bool,
    hook_installed: bool,
    last_state: Option<DetailRenderState>,
    last_anchor: Option<Rect>,
}

impl DetailWindow {
    /// Creates the hidden detail card popup window.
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
        // SAFETY: Loading standard arrow cursor.
        wc.hCursor = unsafe { LoadCursorW(null_mut(), IDC_ARROW) };
        // SAFETY: Registering our unique detail window class.
        let _ = unsafe { RegisterClassExW(&raw const wc) };

        let state = Box::new(DetailWindowState {
            tx,
            lock_btn: HitRect::empty(),
            tibo_btn: HitRect::empty(),
            github_btn: HitRect::empty(),
            settings_btn: HitRect::empty(),
            resize_grip: HitRect::empty(),
            resizing: false,
            resize_start_y: 0.0,
            resize_start_height: 580.0,
            scroll_offset_px: 0,
            max_scroll_px: 0,
        });
        let state_ptr = Box::into_raw(state);

        let title = to_wide("QuotaBar");
        // SAFETY: Creating a top-most, no-activate, layered detail popup HWND.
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
        if !hwnd.is_null() {
            // SAFETY: Storing `DetailWindowState` pointer in `GWLP_USERDATA`.
            unsafe { SetWindowLongPtrW(hwnd, GWLP_USERDATA, state_ptr as isize) };
        }

        Self {
            hwnd,
            controller_hwnd,
            state_ptr,
            visible: false,
            hook_installed: false,
            last_state: None,
            last_anchor: None,
        }
    }

    /// Underlying Win32 window handle.
    #[must_use]
    pub const fn hwnd(&self) -> HWND {
        self.hwnd
    }

    /// Whether the detail card is currently visible.
    #[must_use]
    pub const fn is_visible(&self) -> bool {
        self.visible
    }

    /// Renders `state` anchored to `anchor`, or hides the card when `!state.visible`.
    pub fn render(&mut self, state: &DetailRenderState, anchor: Option<Rect>) {
        if self.hwnd.is_null() {
            return;
        }
        if !state.visible || state.content.is_none() {
            self.hide();
            self.last_state = Some(state.clone());
            return;
        }
        let Some(anchor_rect) = anchor else {
            self.hide();
            return;
        };

        let scale = dpi_scale_for_window(self.hwnd);
        let work = work_area_for_point(Point::new(anchor_rect.x, anchor_rect.y));
        let max_logical_h = (work.height / scale).max(220.0);
        let logical_h = state.logical_height.clamp(220.0, max_logical_h);

        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let width_px = (DETAIL_LOGICAL_WIDTH * scale).round() as i32;
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let height_px = (logical_h * scale).round() as i32;

        let desired_x = anchor_rect.max_x() - f64::from(width_px);
        let mut desired_y = anchor_rect.max_y() + 5.0 * scale;
        if desired_y + f64::from(height_px) > work.y + work.height {
            desired_y = anchor_rect.y - f64::from(height_px) - 5.0 * scale;
        }
        let clamped = work.clamp(
            desired_x,
            desired_y,
            f64::from(width_px),
            f64::from(height_px),
        );
        #[allow(clippy::cast_possible_truncation)]
        let (pos_x, pos_y) = (clamped.x.round() as i32, clamped.y.round() as i32);

        let scroll_offset = if self.state_ptr.is_null() {
            0
        } else {
            // SAFETY: Reading UI-thread scroll state.
            unsafe { (*self.state_ptr).scroll_offset_px }
        };

        if let Some(mut surface) = LayeredSurface::new(width_px, height_px) {
            let layout = paint_detail_surface(&mut surface, state, scale, scroll_offset);
            if !self.state_ptr.is_null() {
                // SAFETY: Updating hit-test rectangles on the UI thread.
                let st = unsafe { &mut *self.state_ptr };
                st.lock_btn = layout.lock_btn;
                st.tibo_btn = layout.tibo_btn;
                st.github_btn = layout.github_btn;
                st.settings_btn = layout.settings_btn;
                st.resize_grip = layout.resize_grip;
                st.max_scroll_px = layout.max_scroll_px;
                st.scroll_offset_px = st.scroll_offset_px.clamp(0, layout.max_scroll_px);
                st.resize_start_height = logical_h;
            }
            surface.present_to_layered_window(self.hwnd, pos_x, pos_y, 255);
        }

        if !self.visible {
            // SAFETY: Showing the detail card without stealing keyboard focus.
            unsafe { ShowWindow(self.hwnd, SW_SHOWNOACTIVATE) };
            // SAFETY: Keeping detail card topmost.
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
            self.install_outside_hook();
        }
        self.last_state = Some(state.clone());
        self.last_anchor = Some(anchor_rect);
    }

    /// Re-renders using cached state (e.g. after mouse wheel scroll).
    pub fn redraw_cached(&mut self) {
        if let (Some(st), Some(anchor)) = (self.last_state.clone(), self.last_anchor) {
            self.render(&st, Some(anchor));
        }
    }

    /// Hides the detail card and immediately unhooks the global outside-click mouse hook.
    pub fn hide(&mut self) {
        if self.visible && !self.hwnd.is_null() {
            // SAFETY: Hiding our owned detail popup window.
            unsafe { ShowWindow(self.hwnd, SW_HIDE) };
            self.visible = false;
        }
        self.uninstall_outside_hook();
    }

    fn install_outside_hook(&mut self) {
        if self.hook_installed {
            return;
        }
        HOOK_TARGET_HWND.store(self.controller_hwnd as isize, Ordering::SeqCst);
        let hinst = current_hinstance();
        // SAFETY: Installing a low-level mouse hook only while the detail popup is visible.
        let hook = unsafe { SetWindowsHookExW(WH_MOUSE_LL, Some(outside_mouse_hook), hinst, 0) };
        if !hook.is_null() {
            HOOK_HANDLE.store(hook as isize, Ordering::SeqCst);
            self.hook_installed = true;
        }
    }

    fn uninstall_outside_hook(&mut self) {
        if !self.hook_installed {
            return;
        }
        let raw = HOOK_HANDLE.swap(0, Ordering::SeqCst);
        if raw != 0 {
            let hook = raw as HHOOK;
            // SAFETY: Unhooking the `HHOOK` previously installed by `SetWindowsHookExW`.
            let _ = unsafe { UnhookWindowsHookEx(hook) };
        }
        HOOK_TARGET_HWND.store(0, Ordering::SeqCst);
        self.hook_installed = false;
    }
}

impl Drop for DetailWindow {
    fn drop(&mut self) {
        self.uninstall_outside_hook();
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

struct DetailPaintLayout {
    lock_btn: HitRect,
    tibo_btn: HitRect,
    github_btn: HitRect,
    settings_btn: HitRect,
    resize_grip: HitRect,
    max_scroll_px: i32,
}

#[allow(clippy::too_many_lines)]
fn paint_detail_surface(
    surface: &mut LayeredSurface,
    state: &DetailRenderState,
    scale: f64,
    scroll_offset: i32,
) -> DetailPaintLayout {
    let w = surface.width();
    let h = surface.height();
    let s = |v: f64| -> i32 {
        #[allow(clippy::cast_possible_truncation)]
        let px = (v * scale).round() as i32;
        px
    };

    let bg = if state.dark {
        RgbColor::new(28, 30, 38)
    } else {
        RgbColor::new(255, 255, 255)
    };
    let fg = if state.dark {
        RgbColor::new(244, 246, 252)
    } else {
        RgbColor::new(18, 24, 38)
    };
    let muted = if state.dark {
        RgbColor::new(158, 168, 190)
    } else {
        RgbColor::new(98, 110, 132)
    };
    let border = if state.dark {
        RgbColor::new(62, 68, 84)
    } else {
        RgbColor::new(220, 226, 236)
    };
    let track = if state.dark {
        RgbColor::new(50, 56, 70)
    } else {
        RgbColor::new(232, 236, 244)
    };

    surface.fill_round_rect(0, 0, w, h, s(12.0), bg, 252);
    surface.stroke_round_rect(0, 0, w, h, s(12.0), border, 220);

    let font_title = create_ui_font(s(17.0), true, false);
    let font_pct = create_ui_font(s(24.0), true, false);
    let font_label = create_ui_font(s(13.0), false, true);
    let font_body = create_ui_font(s(12.0), false, false);
    let font_small = create_ui_font(s(10.0), false, false);

    let pad = s(16.0);
    let mut y = s(12.0);

    // Header: logo circle + title + lock button + version badge.
    surface.fill_circle(
        f64::from(pad + s(12.0)),
        f64::from(y + s(13.0)),
        11.0 * scale,
        state.primary_accent,
        255,
    );
    surface.fill_circle(
        f64::from(pad + s(12.0)),
        f64::from(y + s(13.0)),
        6.5 * scale,
        bg,
        255,
    );

    let badge_w = s(52.0);
    let badge_x = w - pad - badge_w;
    surface.stroke_round_rect(badge_x, y + s(4.0), badge_w, s(18.0), s(8.0), muted, 180);
    surface.draw_text(
        &state.version_badge,
        badge_x,
        y + s(4.0),
        badge_w,
        s(18.0),
        font_small,
        muted,
        DT_CENTER | DT_VCENTER | DT_SINGLELINE,
    );

    let lock_btn = HitRect {
        x: badge_x - s(32.0),
        y: y + s(1.0),
        w: s(26.0),
        h: s(24.0),
    };
    if state.locked {
        surface.fill_round_rect(
            lock_btn.x,
            lock_btn.y,
            lock_btn.w,
            lock_btn.h,
            s(6.0),
            track,
            255,
        );
    }
    surface.draw_text(
        if state.locked { "●" } else { "○" },
        lock_btn.x,
        lock_btn.y,
        lock_btn.w,
        lock_btn.h,
        font_body,
        if state.locked {
            state.primary_accent
        } else {
            muted
        },
        DT_CENTER | DT_VCENTER | DT_SINGLELINE,
    );

    let Some(content) = &state.content else {
        // SAFETY: Deleting temporary title font.
        unsafe { DeleteObject(font_title) };
        // SAFETY: Deleting temporary percentage font.
        unsafe { DeleteObject(font_pct) };
        // SAFETY: Deleting temporary label font.
        unsafe { DeleteObject(font_label) };
        // SAFETY: Deleting temporary body font.
        unsafe { DeleteObject(font_body) };
        // SAFETY: Deleting temporary small font.
        unsafe { DeleteObject(font_small) };
        return DetailPaintLayout {
            lock_btn,
            tibo_btn: HitRect::empty(),
            github_btn: HitRect::empty(),
            settings_btn: HitRect::empty(),
            resize_grip: HitRect::empty(),
            max_scroll_px: 0,
        };
    };

    surface.draw_text(
        &content.title,
        pad + s(30.0),
        y,
        (lock_btn.x - pad - s(36.0)).max(60),
        s(26.0),
        font_title,
        fg,
        DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS,
    );
    y += s(34.0);

    // Primary & secondary quota progress bars.
    let bar_w = w - pad * 2;
    for (idx, win) in content.quota_windows.iter().enumerate() {
        let accent = if idx == 0 {
            state.primary_accent
        } else {
            state.secondary_accent.unwrap_or(state.primary_accent)
        };
        let rem_text = format!("{}%", win.remaining_percent);
        surface.draw_text(
            &win.label,
            pad,
            y,
            bar_w / 2,
            s(28.0),
            font_label,
            fg,
            DT_LEFT | DT_VCENTER | DT_SINGLELINE,
        );
        surface.draw_text(
            &rem_text,
            pad + bar_w / 2,
            y,
            bar_w / 2,
            s(28.0),
            font_pct,
            accent,
            DT_RIGHT | DT_VCENTER | DT_SINGLELINE,
        );
        y += s(30.0);
        let bar_h = s(5.0);
        surface.fill_round_rect(pad, y, bar_w, bar_h, s(2.0), track, 255);
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let fill_w = (f64::from(bar_w) * (f64::from(win.remaining_percent.clamp(0, 100)) / 100.0))
            .round() as i32;
        if fill_w > 0 {
            surface.fill_round_rect(pad, y, fill_w.max(bar_h), bar_h, s(2.0), accent, 255);
        }
        y += s(12.0);
    }

    surface.draw_hline(pad, y, bar_w, border, 200);
    y += s(8.0);

    // 7-day Token Usage bar chart.
    if let Some(token_usage) = &content.token_usage {
        surface.draw_text(
            &token_usage.title,
            pad,
            y,
            bar_w / 2,
            s(20.0),
            font_label,
            fg,
            DT_LEFT | DT_VCENTER | DT_SINGLELINE,
        );
        surface.draw_text(
            &token_usage.total_label,
            pad + bar_w / 2,
            y,
            bar_w / 2,
            s(20.0),
            font_small,
            muted,
            DT_RIGHT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS,
        );
        y += s(24.0);

        let chart_h = s(62.0);
        let days = &token_usage.days;
        if !days.is_empty() {
            let col_w = bar_w / i32::try_from(days.len()).unwrap_or(7).max(1);
            let max_tok = days.iter().map(|d| d.tokens).max().unwrap_or(1).max(1);
            for (idx, day) in days.iter().enumerate() {
                let cx = pad + i32::try_from(idx).unwrap_or(0) * col_w;
                let bar_col_w = s(16.0).min(col_w - s(6.0));
                let bx = cx + (col_w - bar_col_w) / 2;
                #[allow(clippy::cast_precision_loss, clippy::cast_possible_truncation)]
                let bh = if day.tokens <= 0 {
                    s(2.0)
                } else {
                    ((f64::from(s(36.0)) * (day.tokens as f64) / (max_tok as f64)).round() as i32)
                        .clamp(s(4.0), s(36.0))
                };
                let by = y + s(40.0) - bh;
                let bar_color = if day.is_current_day {
                    state.primary_accent
                } else {
                    border
                };
                surface.fill_round_rect(bx, by, bar_col_w, bh, s(3.0), bar_color, 255);
                surface.draw_text(
                    &day.label,
                    cx,
                    y + s(44.0),
                    col_w,
                    s(14.0),
                    font_small,
                    muted,
                    DT_CENTER | DT_VCENTER | DT_SINGLELINE,
                );
            }
        }
        y += chart_h + s(4.0);
        surface.draw_hline(pad, y, bar_w, border, 200);
        y += s(6.0);
    }

    // Reserve footer + resize handle at the bottom.
    let footer_h = s(44.0);
    let grip_h = s(14.0);
    let footer_top = h - footer_h;
    let grip_top = footer_top - grip_h;
    let rows_bottom = grip_top - s(4.0);

    // Scrollable info rows.
    let row_step = s(30.0);
    let total_rows_h = i32::try_from(content.rows.len()).unwrap_or(0) * row_step;
    let viewport_h = (rows_bottom - y).max(0);
    let max_scroll_px = (total_rows_h - viewport_h).max(0);
    let clamped_scroll = scroll_offset.clamp(0, max_scroll_px);

    let mut row_y = y - clamped_scroll;
    for row in &content.rows {
        if row_y + row_step >= y && row_y <= rows_bottom {
            let label_w = s(128.0);
            surface.draw_text(
                &row.label,
                pad,
                row_y,
                label_w,
                row_step,
                font_body,
                fg,
                DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS,
            );
            surface.draw_text(
                &row.value,
                pad + label_w,
                row_y,
                bar_w - label_w,
                row_step,
                font_body,
                muted,
                DT_RIGHT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS,
            );
            surface.draw_hline(pad, row_y + row_step - 1, bar_w, border, 110);
        }
        row_y += row_step;
    }

    // Re-fill footer & resize grip background to cleanly clip scrolled rows.
    surface.fill_round_rect(1, grip_top, w - 2, h - grip_top - 1, s(8.0), bg, 255);
    let resize_grip = HitRect {
        x: pad,
        y: grip_top,
        w: bar_w,
        h: grip_h,
    };
    surface.fill_round_rect(
        (w - s(28.0)) / 2,
        grip_top + s(5.0),
        s(28.0),
        s(3.0),
        s(2.0),
        muted,
        180,
    );
    surface.draw_hline(pad, footer_top, bar_w, border, 200);

    // Footer: account avatar + name + Tibo + GitHub + Settings.
    let fy = footer_top + s(9.0);
    let avatar_d = s(24.0);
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

    let settings_btn = HitRect {
        x: w - pad - s(26.0),
        y: fy,
        w: s(26.0),
        h: s(24.0),
    };
    let github_btn = HitRect {
        x: settings_btn.x - s(52.0),
        y: fy,
        w: s(48.0),
        h: s(24.0),
    };
    let tibo_btn = HitRect {
        x: github_btn.x - s(42.0),
        y: fy,
        w: s(38.0),
        h: s(24.0),
    };

    surface.draw_text(
        &state.account_name,
        pad + avatar_d + s(8.0),
        fy,
        (tibo_btn.x - pad - avatar_d - s(12.0)).max(36),
        s(24.0),
        font_body,
        fg,
        DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS,
    );
    surface.draw_text(
        "X",
        tibo_btn.x,
        tibo_btn.y,
        tibo_btn.w,
        tibo_btn.h,
        font_small,
        muted,
        DT_CENTER | DT_VCENTER | DT_SINGLELINE,
    );
    surface.draw_text(
        "GitHub",
        github_btn.x,
        github_btn.y,
        github_btn.w,
        github_btn.h,
        font_small,
        muted,
        DT_CENTER | DT_VCENTER | DT_SINGLELINE,
    );
    surface.draw_text(
        "⚙",
        settings_btn.x,
        settings_btn.y,
        settings_btn.w,
        settings_btn.h,
        font_body,
        muted,
        DT_CENTER | DT_VCENTER | DT_SINGLELINE,
    );

    // SAFETY: Deleting temporary title font created above.
    unsafe { DeleteObject(font_title) };
    // SAFETY: Deleting temporary percentage font created above.
    unsafe { DeleteObject(font_pct) };
    // SAFETY: Deleting temporary label font created above.
    unsafe { DeleteObject(font_label) };
    // SAFETY: Deleting temporary body font created above.
    unsafe { DeleteObject(font_body) };
    // SAFETY: Deleting temporary small font created above.
    unsafe { DeleteObject(font_small) };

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
    // SAFETY: `ptr` is valid while `DetailWindow` is alive on the UI thread.
    let state = unsafe { &mut *ptr };

    match msg {
        WM_LBUTTONDOWN => {
            #[allow(clippy::cast_possible_truncation)]
            let px = i32::from((lparam & 0xFFFF) as i16);
            #[allow(clippy::cast_possible_truncation)]
            let py = i32::from(((lparam >> 16) & 0xFFFF) as i16);
            if state.lock_btn.contains(px, py) {
                let _ = state.tx.send(AppCommand::ToggleDetailLock);
            } else if state.tibo_btn.contains(px, py) {
                let _ = state.tx.send(AppCommand::OpenExternalUrl(
                    product_links::TIBO_PROFILE_URL.to_owned(),
                ));
            } else if state.github_btn.contains(px, py) {
                let _ = state.tx.send(AppCommand::OpenExternalUrl(
                    product_links::REPOSITORY.to_owned(),
                ));
            } else if state.settings_btn.contains(px, py) {
                let _ = state
                    .tx
                    .send(AppCommand::OpenSettings(Some(SettingsPage::Account)));
            } else if state.resize_grip.contains(px, py) {
                state.resizing = true;
                state.resize_start_y = cursor_pos().y;
                if let Some(r) = window_rect(hwnd) {
                    state.resize_start_height = r.height / dpi_scale_for_window(hwnd);
                }
                // SAFETY: Capturing mouse during vertical detail card resize.
                unsafe { SetCapture(hwnd) };
            }
            0
        }
        WM_MOUSEMOVE => {
            if state.resizing {
                let cur_y = cursor_pos().y;
                let dy = (cur_y - state.resize_start_y) / dpi_scale_for_window(hwnd);
                let next_h = (state.resize_start_height + dy).max(220.0);
                let _ = state.tx.send(AppCommand::DetailResizeHeight(next_h));
            }
            0
        }
        WM_LBUTTONUP => {
            if state.resizing {
                state.resizing = false;
                // SAFETY: Releasing mouse capture after resize.
                unsafe { ReleaseCapture() };
            }
            0
        }
        WM_MOUSEWHEEL => {
            #[allow(clippy::cast_possible_truncation, clippy::cast_possible_wrap)]
            let delta = i32::from(((wparam >> 16) & 0xFFFF) as i16);
            let step = if delta > 0 { -28 } else { 28 };
            state.scroll_offset_px = (state.scroll_offset_px + step).clamp(0, state.max_scroll_px);
            let _ = state
                .tx
                .send(AppCommand::DetailResizeHeight(state.resize_start_height));
            0
        }
        _ => {
            // SAFETY: Default window procedure for unhandled messages.
            unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
        }
    }
}

unsafe extern "system" fn outside_mouse_hook(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code >= 0 {
        let msg = u32::try_from(wparam).unwrap_or(0);
        if (msg == WM_LBUTTONDOWN || msg == WM_RBUTTONDOWN) && lparam != 0 {
            // SAFETY: `lparam` points to a valid `MSLLHOOKSTRUCT` when `code >= 0` in `WH_MOUSE_LL`.
            let info = unsafe { *(lparam as *const MSLLHOOKSTRUCT) };
            let target = HOOK_TARGET_HWND.load(Ordering::SeqCst) as HWND;
            if !target.is_null() {
                #[allow(clippy::cast_sign_loss)]
                let packed = ((info.pt.y as u32) << 16) | ((info.pt.x as u32) & 0xFFFF);
                // SAFETY: Posting non-blocking notification to our controller HWND.
                let _ = unsafe { PostMessageW(target, WM_OUTSIDE_MOUSE_DOWN, packed as WPARAM, 0) };
            }
        }
    }
    let hook = HOOK_HANDLE.load(Ordering::SeqCst) as HHOOK;
    // SAFETY: Passing hook event to the next hook in the chain.
    unsafe { CallNextHookEx(hook, code, wparam, lparam) }
}
