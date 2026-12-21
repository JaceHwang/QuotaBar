//! Custom-painted double-buffered Win32 Message Center window matching `MessageCenterWindow.cs`
//! and macOS `AppKit` `MessageCenterView.swift`.
//!
//! Uses O(1) virtualized viewport rendering over arbitrary-length message histories (10,000+ rows
//! render only the ~8 visible cards per frame), rounded card rows with unread shadows & blue
//! selection borders, rich right detail pane, tactile pill buttons, and dark/light theme parity.

#![allow(
    clippy::many_single_char_names,
    clippy::too_many_arguments,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::cast_precision_loss,
    clippy::cast_possible_wrap,
    clippy::similar_names,
    clippy::too_many_lines
)]

use std::mem::{size_of, zeroed};
use std::ptr::{null, null_mut};
use std::sync::mpsc;

use quotabar_model::{
    CodexDisplayLanguage, Point, QuotaLocalization, TimeZoneOffset, UtcTimestamp,
};
use quotabar_policy::{MessageCenterRecord, NotificationCategory, NotificationChannel};
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{
    BeginPaint, DT_CALCRECT, DT_CENTER, DT_END_ELLIPSIS, DT_LEFT, DT_SINGLELINE, DT_VCENTER,
    DT_WORDBREAK, DeleteObject, EndPaint, InvalidateRect, PAINTSTRUCT,
};
use windows_sys::Win32::UI::Controls::WM_MOUSELEAVE;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    TME_LEAVE, TRACKMOUSEEVENT, TrackMouseEvent, VK_DOWN, VK_RETURN, VK_UP,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, GWLP_USERDATA, GetClientRect,
    GetWindowLongPtrW, IDC_ARROW, IDC_HAND, LoadCursorW, MoveWindow, RegisterClassExW, SW_HIDE,
    SW_SHOW, SetCursor, SetForegroundWindow, SetWindowLongPtrW, SetWindowTextW, ShowWindow,
    WM_CLOSE, WM_ERASEBKGND, WM_KEYDOWN, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_MOUSEWHEEL,
    WM_PAINT, WM_SETCURSOR, WM_SIZE, WNDCLASSEXW, WS_OVERLAPPEDWINDOW,
};

use crate::assets;
use crate::theme::{TactileButtonState, TactileButtonVariant, UiTheme};
use crate::view_model::{AppCommand, RgbColor, scaled_top_level_bounds};
use crate::win32::dib::LayeredSurface;
use crate::win32::platform::{
    apply_dark_titlebar, create_ui_font_for_lang, current_hinstance, dpi_scale_for_window,
    load_app_icon, to_wide, work_area_for_point,
};
use crate::win32::widgets::{
    UiRect, draw_card, draw_message_category_icon, draw_slim_scrollbar, draw_tactile_button,
};

const MESSAGES_CLASS: &str = "QuotaBarMessageCenterWindow";

/// Renderable data snapshot for the Message Center (also used by CI screenshot verification).
#[derive(Debug, Clone)]
pub struct MessagesRenderData {
    /// Ordered local notification history records.
    pub records: Vec<MessageCenterRecord>,
    /// Current unread count.
    pub unread_count: usize,
    /// Current authentication epoch string.
    pub current_epoch: String,
    /// Optional storage error message.
    pub storage_error: Option<String>,
    /// Whether any messages are unpersisted in memory.
    pub has_unpersisted: bool,
    /// Active dark theme flag.
    pub dark: bool,
    /// Local timezone offset for timestamp formatting.
    pub tz: TimeZoneOffset,
    /// Active display language.
    pub language: CodexDisplayLanguage,
    /// Currently selected row index.
    pub selected_index: Option<usize>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum MsgHitTarget {
    None,
    AllRead,
    ClearRead,
    Retry,
    Back,
    OpenLatest,
    MarkRead,
    Delete,
    Row(usize),
}

struct MessagesLayout {
    all_read_btn: UiRect,
    all_read_enabled: bool,
    clear_read_btn: UiRect,
    clear_read_enabled: bool,
    retry_btn: UiRect,
    back_btn: UiRect,
    open_latest_btn: UiRect,
    mark_read_btn: UiRect,
    mark_read_enabled: bool,
    delete_btn: UiRect,
    list_pane: UiRect,
    detail_pane: UiRect,
    visible_rows: Vec<(usize, UiRect)>,
    list_max_scroll: i32,
}

impl MessagesLayout {
    fn empty() -> Self {
        Self {
            all_read_btn: UiRect::empty(),
            all_read_enabled: false,
            clear_read_btn: UiRect::empty(),
            clear_read_enabled: false,
            retry_btn: UiRect::empty(),
            back_btn: UiRect::empty(),
            open_latest_btn: UiRect::empty(),
            mark_read_btn: UiRect::empty(),
            mark_read_enabled: false,
            delete_btn: UiRect::empty(),
            list_pane: UiRect::empty(),
            detail_pane: UiRect::empty(),
            visible_rows: Vec::new(),
            list_max_scroll: 0,
        }
    }

    fn hit_test(&self, x: i32, y: i32) -> MsgHitTarget {
        if self.all_read_enabled && self.all_read_btn.contains(x, y) {
            return MsgHitTarget::AllRead;
        }
        if self.clear_read_enabled && self.clear_read_btn.contains(x, y) {
            return MsgHitTarget::ClearRead;
        }
        if self.retry_btn.contains(x, y) {
            return MsgHitTarget::Retry;
        }
        if self.back_btn.contains(x, y) {
            return MsgHitTarget::Back;
        }
        if self.open_latest_btn.contains(x, y) {
            return MsgHitTarget::OpenLatest;
        }
        if self.mark_read_enabled && self.mark_read_btn.contains(x, y) {
            return MsgHitTarget::MarkRead;
        }
        if self.delete_btn.contains(x, y) {
            return MsgHitTarget::Delete;
        }
        if self.list_pane.contains(x, y) {
            for &(idx, rect) in &self.visible_rows {
                if rect.contains(x, y) {
                    return MsgHitTarget::Row(idx);
                }
            }
        }
        MsgHitTarget::None
    }
}

struct MessagesWindowState {
    tx: mpsc::Sender<AppCommand>,
    data: MessagesRenderData,
    list_scroll_px: i32,
    showing_detail_compact: bool,
    hovered: MsgHitTarget,
    pressed: MsgHitTarget,
    tracking_leave: bool,
    layout: MessagesLayout,
}

/// Manages the native Win32 custom-painted Message Center window.
pub struct MessageCenterWindow {
    hwnd: HWND,
    state_ptr: *mut MessagesWindowState,
    visible: bool,
}

impl MessageCenterWindow {
    /// Creates the hidden Message Center window.
    #[must_use]
    pub fn new(tx: mpsc::Sender<AppCommand>) -> Self {
        let hinst = current_hinstance();
        let class_name = to_wide(MESSAGES_CLASS);

        // SAFETY: `WNDCLASSEXW` is a plain POD struct valid when zeroed.
        let mut wc: WNDCLASSEXW = unsafe { zeroed() };
        wc.cbSize = u32::try_from(size_of::<WNDCLASSEXW>()).unwrap_or(0);
        wc.lpfnWndProc = Some(messages_wnd_proc);
        wc.hInstance = hinst;
        wc.hIcon = load_app_icon(32);
        wc.hIconSm = load_app_icon(16);
        wc.lpszClassName = class_name.as_ptr();
        // SAFETY: Loading standard arrow cursor.
        wc.hCursor = unsafe { LoadCursorW(null_mut(), IDC_ARROW) };
        // SAFETY: Registering our unique message center window class.
        let _ = unsafe { RegisterClassExW(&raw const wc) };

        let title = to_wide("QuotaBar — Messages");
        // SAFETY: Creating the resizable Message Center top-level window.
        let hwnd = unsafe {
            CreateWindowExW(
                0,
                class_name.as_ptr(),
                title.as_ptr(),
                WS_OVERLAPPEDWINDOW,
                160,
                120,
                900,
                600,
                null_mut(),
                null_mut(),
                hinst,
                null_mut(),
            )
        };

        if !hwnd.is_null() {
            let scale = dpi_scale_for_window(hwnd);
            let (x, y, w, h) =
                scaled_top_level_bounds(work_area_for_point(Point::ZERO), 900.0, 600.0, scale);
            // SAFETY: Sizing the newly created Message Center window for monitor DPI.
            let _ = unsafe { MoveWindow(hwnd, x, y, w, h, 0) };
        }

        let state = Box::new(MessagesWindowState {
            tx,
            data: MessagesRenderData {
                records: Vec::new(),
                unread_count: 0,
                current_epoch: String::new(),
                storage_error: None,
                has_unpersisted: false,
                dark: false,
                tz: TimeZoneOffset::UTC,
                language: CodexDisplayLanguage::English,
                selected_index: None,
            },
            list_scroll_px: 0,
            showing_detail_compact: false,
            hovered: MsgHitTarget::None,
            pressed: MsgHitTarget::None,
            tracking_leave: false,
            layout: MessagesLayout::empty(),
        });
        let state_ptr = Box::into_raw(state);
        if !hwnd.is_null() {
            // SAFETY: Storing `MessagesWindowState` pointer in `GWLP_USERDATA`.
            unsafe { SetWindowLongPtrW(hwnd, GWLP_USERDATA, state_ptr as isize) };
        }

        Self {
            hwnd,
            state_ptr,
            visible: false,
        }
    }

    /// Shows and activates the Message Center window.
    pub fn show(&mut self) {
        if self.hwnd.is_null() {
            return;
        }
        // SAFETY: Showing our owned Message Center window.
        unsafe { ShowWindow(self.hwnd, SW_SHOW) };
        // SAFETY: Bringing window to foreground on explicit user open.
        let _ = unsafe { SetForegroundWindow(self.hwnd) };
        // SAFETY: Invalidating client area so the first frame paints immediately.
        unsafe { InvalidateRect(self.hwnd, null(), 0) };
        self.visible = true;
    }

    /// Whether the Message Center window is currently open.
    #[must_use]
    pub const fn is_visible(&self) -> bool {
        self.visible
    }

    /// Synchronizes records, unread count, localization, and repaints cleanly.
    pub fn refresh(
        &mut self,
        records: &[MessageCenterRecord],
        unread_count: usize,
        current_epoch: &str,
        storage_error: Option<&str>,
        has_unpersisted: bool,
        dark: bool,
        tz: TimeZoneOffset,
        copy: &QuotaLocalization,
    ) {
        if self.hwnd.is_null() || self.state_ptr.is_null() {
            return;
        }
        apply_dark_titlebar(self.hwnd, dark);

        let title = copy.text("Messages", "消息提醒", "訊息提醒");
        let wide_title = to_wide(&format!("QuotaBar — {title}"));
        // SAFETY: Updating top-level window caption.
        unsafe { SetWindowTextW(self.hwnd, wide_title.as_ptr()) };

        // SAFETY: `state_ptr` is owned by `self` and accessed only on the UI thread.
        let state = unsafe { &mut *self.state_ptr };
        let prev_key = state
            .data
            .selected_index
            .and_then(|i| state.data.records.get(i))
            .map(|r| r.key.clone());

        state.data.records = records.to_vec();
        state.data.unread_count = unread_count;
        current_epoch.clone_into(&mut state.data.current_epoch);
        state.data.storage_error = storage_error.map(str::to_owned);
        state.data.has_unpersisted = has_unpersisted;
        state.data.dark = dark;
        state.data.tz = tz;
        state.data.language = copy.language;
        state.data.selected_index = prev_key
            .and_then(|k| state.data.records.iter().position(|r| r.key == k))
            .or_else(|| (!state.data.records.is_empty()).then_some(0));

        // SAFETY: Triggering double-buffered repaint.
        unsafe { InvalidateRect(self.hwnd, null(), 0) };
    }

    /// Hides the Message Center window without destroying it.
    pub fn hide(&mut self) {
        if !self.hwnd.is_null() {
            // SAFETY: Hiding owned Message Center window.
            unsafe { ShowWindow(self.hwnd, SW_HIDE) };
            self.visible = false;
        }
    }
}

impl Drop for MessageCenterWindow {
    fn drop(&mut self) {
        if !self.hwnd.is_null() {
            // SAFETY: Clearing user data prior to destroying window.
            unsafe { SetWindowLongPtrW(self.hwnd, GWLP_USERDATA, 0) };
            // SAFETY: Destroying owned window.
            unsafe { DestroyWindow(self.hwnd) };
            self.hwnd = null_mut();
        }
        if !self.state_ptr.is_null() {
            // SAFETY: Reclaiming boxed state.
            let _ = unsafe { Box::from_raw(self.state_ptr) };
            self.state_ptr = null_mut();
        }
    }
}

/// Renders the Message Center window to an off-screen `LayeredSurface` for CI screenshot verification.
#[must_use]
pub fn render_messages_surface(
    data: &MessagesRenderData,
    logical_w: f64,
    logical_h: f64,
    scale: f64,
) -> Option<LayeredSurface> {
    let w_px = (logical_w * scale).round() as i32;
    let h_px = (logical_h * scale).round() as i32;
    let mut surface = LayeredSurface::new(w_px, h_px)?;
    let _ = paint_messages_surface(
        &mut surface,
        data,
        0,
        false,
        MsgHitTarget::None,
        MsgHitTarget::None,
        scale,
    );
    Some(surface)
}

fn btn_state(
    target: MsgHitTarget,
    enabled: bool,
    hovered: MsgHitTarget,
    pressed: MsgHitTarget,
) -> TactileButtonState {
    if !enabled {
        TactileButtonState::Disabled
    } else if pressed == target {
        TactileButtonState::Pressed
    } else if hovered == target {
        TactileButtonState::Hover
    } else {
        TactileButtonState::Normal
    }
}

fn paint_messages_surface(
    surface: &mut LayeredSurface,
    data: &MessagesRenderData,
    list_scroll_px: i32,
    showing_detail_compact: bool,
    hovered: MsgHitTarget,
    pressed: MsgHitTarget,
    scale: f64,
) -> MessagesLayout {
    let w = surface.width();
    let h = surface.height();
    let s = |v: f64| -> i32 { (v * scale).round() as i32 };
    let theme = UiTheme::for_mode(data.dark);
    let copy = QuotaLocalization::new(data.language);

    surface.clear(theme.surface.r, theme.surface.g, theme.surface.b, 255);

    let cjk = data.language != CodexDisplayLanguage::English;
    let font_brand = create_ui_font_for_lang(s(15.0), false, true, cjk);
    let font_heading = create_ui_font_for_lang(s(19.0), false, true, cjk);
    let font_title = create_ui_font_for_lang(s(18.0), true, false, cjk);
    let font_btn = create_ui_font_for_lang(s(13.5), false, true, cjk);
    let font_row_bold = create_ui_font_for_lang(s(13.5), false, true, cjk);
    let font_row_reg = create_ui_font_for_lang(s(13.5), false, false, cjk);
    let font_body = create_ui_font_for_lang(s(14.0), false, false, cjk);
    let font_sub = create_ui_font_for_lang(s(12.0), false, false, cjk);
    let font_small = create_ui_font_for_lang(s(11.0), false, false, cjk);

    let mut layout = MessagesLayout::empty();
    let pad = s(18.0);
    let mut y = s(16.0);

    // Header: theme-aware circular logo + QuotaBar on left, centered "消息提醒".
    let logo_sz = s(28.0);
    if let Some(logo) = assets::quota_icon(data.dark).or_else(assets::application_logo) {
        surface.blit_rgba(logo, pad, y, logo_sz, logo_sz, true, 255);
    }
    surface.draw_text(
        "QuotaBar",
        pad + logo_sz + s(8.0),
        y,
        s(140.0),
        logo_sz,
        font_brand,
        theme.fg,
        DT_LEFT | DT_VCENTER | DT_SINGLELINE,
    );
    surface.draw_text(
        copy.text("Messages", "消息提醒", "訊息提醒"),
        0,
        y,
        w,
        logo_sz,
        font_heading,
        theme.fg,
        DT_CENTER | DT_VCENTER | DT_SINGLELINE,
    );
    y += logo_sz + s(16.0);

    // Toolbar: Unread (N) on left; Mark all read + Clear read tactile buttons on right.
    let toolbar_h = s(36.0);
    let unread_label = format!(
        "{} ({})",
        copy.text("Unread", "未读", "未讀"),
        data.unread_count
    );
    surface.draw_text(
        &unread_label,
        pad,
        y,
        s(180.0),
        toolbar_h,
        font_sub,
        theme.muted,
        DT_LEFT | DT_VCENTER | DT_SINGLELINE,
    );

    let all_read_txt = copy.text("Mark all read", "全部已读", "全部已讀");
    let all_read_w = (surface.measure_text_width(all_read_txt, font_btn) + s(36.0)).max(s(100.0));
    let all_read_enabled = data.storage_error.is_none() && data.unread_count > 0;
    layout.all_read_btn = UiRect::new(w - pad - all_read_w, y, all_read_w, toolbar_h);
    layout.all_read_enabled = all_read_enabled;
    draw_tactile_button(
        surface,
        layout.all_read_btn,
        all_read_txt,
        font_btn,
        TactileButtonVariant::Primary,
        btn_state(MsgHitTarget::AllRead, all_read_enabled, hovered, pressed),
        data.dark,
        scale,
    );

    let has_read = data
        .records
        .iter()
        .any(|r| r.read_at_milliseconds.is_some());
    if has_read {
        let clear_txt = copy.text("Clear read", "清理已读", "清理已讀");
        let clear_w = (surface.measure_text_width(clear_txt, font_btn) + s(28.0)).max(s(90.0));
        let clear_enabled = data.storage_error.is_none();
        layout.clear_read_btn = UiRect::new(
            layout.all_read_btn.x - clear_w - s(10.0),
            y,
            clear_w,
            toolbar_h,
        );
        layout.clear_read_enabled = clear_enabled;
        draw_tactile_button(
            surface,
            layout.clear_read_btn,
            clear_txt,
            font_btn,
            TactileButtonVariant::Secondary,
            btn_state(MsgHitTarget::ClearRead, clear_enabled, hovered, pressed),
            data.dark,
            scale,
        );
    }

    y += toolbar_h + s(12.0);

    // Optional storage error banner.
    if let Some(err) = &data.storage_error {
        let err_h = s(44.0);
        let err_rect = UiRect::new(pad, y, w - pad * 2, err_h);
        draw_card(surface, err_rect, s(9.0), &theme);
        let retry_txt = copy.text("Retry storage", "重试存储", "重試儲存");
        let retry_w = (surface.measure_text_width(retry_txt, font_btn) + s(24.0)).max(s(96.0));
        layout.retry_btn = UiRect::new(
            err_rect.x + err_rect.w - retry_w - s(8.0),
            err_rect.y + s(6.0),
            retry_w,
            s(32.0),
        );
        let msg = format!(
            "{} {err}",
            copy.text(
                "Message storage unavailable. Original file preserved;",
                "消息存储不可用，原文件已保留；",
                "訊息儲存無法使用，原檔案已保留；"
            )
        );
        surface.draw_text(
            &msg,
            err_rect.x + s(12.0),
            err_rect.y,
            (layout.retry_btn.x - err_rect.x - s(20.0)).max(80),
            err_h,
            font_small,
            theme.fg,
            DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS,
        );
        draw_tactile_button(
            surface,
            layout.retry_btn,
            retry_txt,
            font_btn,
            TactileButtonVariant::Secondary,
            btn_state(MsgHitTarget::Retry, true, hovered, pressed),
            data.dark,
            scale,
        );
        y += err_h + s(10.0);
    }

    let compact = f64::from(w) / scale < 740.0;
    let show_detail_only = compact && showing_detail_compact && data.selected_index.is_some();
    if show_detail_only {
        let back_txt = copy.text("← Back to list", "← 返回列表", "← 返回清單");
        let back_w = (surface.measure_text_width(back_txt, font_btn) + s(24.0)).max(s(104.0));
        layout.back_btn = UiRect::new(pad, y, back_w, s(32.0));
        draw_tactile_button(
            surface,
            layout.back_btn,
            back_txt,
            font_btn,
            TactileButtonVariant::Secondary,
            btn_state(MsgHitTarget::Back, true, hovered, pressed),
            data.dark,
            scale,
        );
        y += s(40.0);
    }

    let footer_h = s(30.0);
    let body_top = y;
    let body_h = (h - body_top - footer_h - s(10.0)).max(s(140.0));
    let body_w = (w - pad * 2).max(s(240.0));

    let gap = s(12.0);
    let (list_rect, detail_rect) = if compact {
        if show_detail_only {
            (UiRect::empty(), UiRect::new(pad, body_top, body_w, body_h))
        } else {
            (UiRect::new(pad, body_top, body_w, body_h), UiRect::empty())
        }
    } else {
        let lw = (f64::from(body_w) * 0.38).round() as i32;
        let dw = (body_w - lw - gap).max(s(160.0));
        (
            UiRect::new(pad, body_top, lw, body_h),
            UiRect::new(pad + lw + gap, body_top, dw, body_h),
        )
    };
    layout.list_pane = list_rect;
    layout.detail_pane = detail_rect;

    // Left virtualized card list pane (O(1) visible-row loop!).
    if list_rect.w > 0 && list_rect.h > 0 {
        surface.fill_round_rect(
            list_rect.x,
            list_rect.y,
            list_rect.w,
            list_rect.h,
            s(4.0),
            theme.surface,
            255,
        );
        surface.stroke_round_rect(
            list_rect.x,
            list_rect.y,
            list_rect.w,
            list_rect.h,
            s(4.0),
            theme.card_border,
            theme.card_border_alpha + 24,
        );

        let card_h = s(76.0);
        let card_gap = s(8.0);
        let row_pitch = card_h + card_gap;
        let list_pad = s(8.0);
        let total_list_h =
            list_pad * 2 + i32::try_from(data.records.len()).unwrap_or(0) * row_pitch;
        layout.list_max_scroll = (total_list_h - list_rect.h).max(0);
        let scroll = list_scroll_px.clamp(0, layout.list_max_scroll);

        if data.records.is_empty() {
            surface.draw_text(
                copy.text("No messages yet", "暂无消息", "目前沒有訊息"),
                list_rect.x + s(16.0),
                list_rect.y + s(20.0),
                list_rect.w - s(32.0),
                s(30.0),
                font_sub,
                theme.muted,
                DT_LEFT | DT_VCENTER | DT_SINGLELINE,
            );
        } else {
            let first_vis = ((scroll - list_pad).max(0) / row_pitch.max(1)) as usize;
            let max_vis_count = (list_rect.h / row_pitch.max(1)) as usize + 3;
            let end_vis = (first_vis + max_vis_count).min(data.records.len());
            let card_w = list_rect.w
                - list_pad * 2
                - if layout.list_max_scroll > 0 {
                    s(8.0)
                } else {
                    0
                };

            for idx in first_vis..end_vis {
                let record = &data.records[idx];
                let cy = list_rect.y + list_pad + (idx as i32) * row_pitch - scroll;
                if cy + card_h < list_rect.y + 1 || cy > list_rect.y + list_rect.h - 1 {
                    continue;
                }
                // Clip cards neatly to the list container.
                let card_rect = UiRect::new(list_rect.x + list_pad, cy, card_w, card_h);
                if card_rect.y >= list_rect.y
                    && card_rect.y + card_rect.h <= list_rect.y + list_rect.h
                {
                    layout.visible_rows.push((idx, card_rect));
                    let is_unread = record.read_at_milliseconds.is_none();
                    let is_selected = data.selected_index == Some(idx);
                    let is_hover = hovered == MsgHitTarget::Row(idx);
                    let card_r = s(10.0);

                    if is_unread && !is_selected {
                        surface.draw_round_rect_shadow(
                            card_rect.x,
                            card_rect.y,
                            card_rect.w,
                            card_rect.h,
                            card_r,
                            s(1.0),
                            s(4.0),
                            22,
                        );
                    }
                    let card_fill = if is_selected {
                        theme.selected_card_bg
                    } else if is_unread {
                        theme.unread_card_bg
                    } else if is_hover {
                        if data.dark {
                            RgbColor::new(40, 42, 48)
                        } else {
                            RgbColor::new(248, 249, 252)
                        }
                    } else {
                        theme.surface
                    };
                    surface.fill_round_rect(
                        card_rect.x,
                        card_rect.y,
                        card_rect.w,
                        card_rect.h,
                        card_r,
                        card_fill,
                        255,
                    );
                    if is_selected {
                        surface.stroke_round_rect_thick(
                            card_rect.x,
                            card_rect.y,
                            card_rect.w,
                            card_rect.h,
                            card_r,
                            (1.6 * scale).max(1.2),
                            theme.selected_border,
                            255,
                        );
                    } else if is_unread {
                        surface.stroke_round_rect(
                            card_rect.x,
                            card_rect.y,
                            card_rect.w,
                            card_rect.h,
                            card_r,
                            theme.card_border,
                            28,
                        );
                    }

                    // Blue unread dot.
                    let dot_x = card_rect.x + s(12.0);
                    let mid_y = card_rect.y + card_rect.h / 2;
                    if is_unread {
                        surface.fill_circle(
                            f64::from(dot_x),
                            f64::from(mid_y),
                            3.2 * scale,
                            theme.unread_dot,
                            255,
                        );
                    }

                    // Category icon.
                    let icon_sz = s(18.0);
                    let icon_x = card_rect.x + s(22.0);
                    draw_message_category_icon(
                        surface,
                        record.category,
                        icon_x,
                        mid_y - icon_sz / 2,
                        icon_sz,
                        theme.unread_dot,
                    );

                    // Title + summary + timestamp.
                    let tx = icon_x + icon_sz + s(10.0);
                    let tw = (card_rect.x + card_rect.w - tx - s(10.0)).max(60);
                    let title_font = if is_unread {
                        font_row_bold
                    } else {
                        font_row_reg
                    };
                    surface.draw_text(
                        &record.title,
                        tx,
                        card_rect.y + s(10.0),
                        tw,
                        s(20.0),
                        title_font,
                        theme.fg,
                        DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS,
                    );
                    let summary = record.body.replace('\n', " ");
                    surface.draw_text(
                        &summary,
                        tx,
                        card_rect.y + s(32.0),
                        tw,
                        s(18.0),
                        font_small,
                        theme.muted,
                        DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS,
                    );
                    let ts =
                        UtcTimestamp::from_millis(record.created_at_milliseconds).to_civil(data.tz);
                    let date_str = format!(
                        "{:04}/{:02}/{:02} {:02}:{:02}",
                        ts.year, ts.month, ts.day, ts.hour, ts.minute
                    );
                    surface.draw_text(
                        &date_str,
                        tx,
                        card_rect.y + s(52.0),
                        tw,
                        s(16.0),
                        font_small,
                        theme.muted,
                        DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS,
                    );
                }
            }

            if layout.list_max_scroll > 0 {
                draw_slim_scrollbar(
                    surface,
                    list_rect.x + list_rect.w - s(8.0),
                    list_rect.y + s(6.0),
                    list_rect.h - s(12.0),
                    total_list_h,
                    scroll,
                    &theme,
                    scale,
                );
            }
        }
    }

    // Right detail pane.
    if detail_rect.w > 0 && detail_rect.h > 0 {
        surface.fill_round_rect(
            detail_rect.x,
            detail_rect.y,
            detail_rect.w,
            detail_rect.h,
            s(4.0),
            theme.surface,
            255,
        );
        surface.stroke_round_rect(
            detail_rect.x,
            detail_rect.y,
            detail_rect.w,
            detail_rect.h,
            s(4.0),
            theme.card_border,
            theme.card_border_alpha + 24,
        );

        let dx = detail_rect.x + s(24.0);
        let dw = (detail_rect.w - s(48.0)).max(120);
        let mut dy = detail_rect.y + s(22.0);

        if let Some(record) = data.selected_index.and_then(|i| data.records.get(i)) {
            surface.draw_text(
                &record.title,
                dx,
                dy,
                dw,
                s(28.0),
                font_title,
                theme.fg,
                DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS,
            );
            dy += s(36.0);

            let ts = UtcTimestamp::from_millis(record.created_at_milliseconds).to_civil(data.tz);
            let date_str = format!(
                "{:04}/{:02}/{:02} {:02}:{:02}",
                ts.year, ts.month, ts.day, ts.hour, ts.minute
            );
            let read_state = if record.read_at_milliseconds.is_none() {
                copy.text("Unread", "未读", "未讀")
            } else {
                copy.text("Read", "已读", "已讀")
            };
            surface.draw_text(
                &format!("{date_str} · {read_state}"),
                dx,
                dy,
                dw,
                s(20.0),
                font_sub,
                theme.muted,
                DT_LEFT | DT_VCENTER | DT_SINGLELINE,
            );
            dy += s(26.0);

            let cat_label = match record.category {
                NotificationCategory::QuotaExhausted => {
                    copy.text("Quota exhausted", "额度耗尽", "額度耗盡")
                }
                NotificationCategory::QuotaRecovered => {
                    copy.text("Quota recovered", "额度恢复", "額度恢復")
                }
                NotificationCategory::QuotaLow => copy.text("Quota low", "额度偏低", "額度偏低"),
                NotificationCategory::BankExpiring72h | NotificationCategory::BankExpiring24h => {
                    copy.text("Bank expiry", "Bank 到期提醒", "Bank 到期提醒")
                }
                NotificationCategory::UpdateAvailable => {
                    copy.text("Update available", "软件有新版本", "軟體有新版本")
                }
            };
            surface.draw_text(
                &format!("{}{cat_label}", copy.text("Category: ", "类别：", "類別：")),
                dx,
                dy,
                dw,
                s(20.0),
                font_sub,
                theme.muted,
                DT_LEFT | DT_VCENTER | DT_SINGLELINE,
            );
            dy += s(24.0);

            if let Some(epoch) = &record.key.epoch
                && epoch != &data.current_epoch
            {
                surface.draw_text(
                    copy.text(
                        "Earlier session · recorded quota snapshot",
                        "历史会话 · 以下为当时的额度记录",
                        "歷史工作階段 · 以下為當時的額度記錄",
                    ),
                    dx,
                    dy,
                    dw,
                    s(20.0),
                    font_sub,
                    theme.muted,
                    DT_LEFT | DT_VCENTER | DT_SINGLELINE,
                );
                dy += s(24.0);
            }

            let channels: Vec<&str> = record
                .channels
                .iter()
                .map(|c| match c {
                    NotificationChannel::Bubble => copy.text("Bubble", "气泡通知", "氣泡通知"),
                    NotificationChannel::System => copy.text("System", "系统通知", "系統通知"),
                    NotificationChannel::Mobile => copy.text("Mobile", "手机推送", "手機推播"),
                })
                .collect();
            surface.draw_text(
                &format!(
                    "{}{}",
                    copy.text("Configured channels: ", "提醒渠道：", "提醒管道："),
                    channels.join(" · ")
                ),
                dx,
                dy,
                dw,
                s(20.0),
                font_sub,
                theme.muted,
                DT_LEFT | DT_VCENTER | DT_SINGLELINE,
            );
            dy += s(30.0);

            // Body text (multi-line wrapped).
            let body_h = s(52.0);
            surface.draw_text(
                &record.body,
                dx,
                dy,
                dw,
                body_h,
                font_body,
                theme.fg,
                DT_LEFT | DT_WORDBREAK,
            );
            dy += s(44.0);

            surface.draw_text(
                copy.text(
                    "This is the message as recorded at the time. View current quota for the latest status.",
                    "以上为消息产生时的记录，最新状态请查看当前额度。",
                    "以上為訊息產生時的記錄，最新狀態請查看目前額度。",
                ),
                dx,
                dy,
                dw,
                s(26.0),
                font_small,
                theme.muted,
                DT_LEFT | DT_WORDBREAK,
            );
            dy += s(36.0);

            // Action buttons (Tactile Primary + Secondary).
            let btn_h = s(38.0);
            let latest_txt = if record.category == NotificationCategory::UpdateAvailable {
                copy.text("View update", "查看更新", "查看更新")
            } else {
                copy.text("View current quota", "查看当前额度", "查看目前額度")
            };
            let latest_w =
                (surface.measure_text_width(latest_txt, font_btn) + s(38.0)).max(s(132.0));
            layout.open_latest_btn = UiRect::new(dx, dy, latest_w, btn_h);
            draw_tactile_button(
                surface,
                layout.open_latest_btn,
                latest_txt,
                font_btn,
                TactileButtonVariant::Primary,
                btn_state(MsgHitTarget::OpenLatest, true, hovered, pressed),
                data.dark,
                scale,
            );
            dy += btn_h + s(12.0);

            let mark_txt = copy.text("Mark as read", "标为已读", "標為已讀");
            let mark_w = (surface.measure_text_width(mark_txt, font_btn) + s(38.0)).max(s(110.0));
            let mark_enabled =
                record.read_at_milliseconds.is_none() && data.storage_error.is_none();
            layout.mark_read_btn = UiRect::new(dx, dy, mark_w, btn_h);
            layout.mark_read_enabled = mark_enabled;
            draw_tactile_button(
                surface,
                layout.mark_read_btn,
                mark_txt,
                font_btn,
                TactileButtonVariant::Primary,
                btn_state(MsgHitTarget::MarkRead, mark_enabled, hovered, pressed),
                data.dark,
                scale,
            );

            let del_txt = copy.text("Delete", "删除", "刪除");
            let del_w = (surface.measure_text_width(del_txt, font_btn) + s(32.0)).max(s(84.0));
            layout.delete_btn = UiRect::new(dx + mark_w + s(10.0), dy, del_w, btn_h);
            draw_tactile_button(
                surface,
                layout.delete_btn,
                del_txt,
                font_btn,
                TactileButtonVariant::Secondary,
                btn_state(MsgHitTarget::Delete, true, hovered, pressed),
                data.dark,
                scale,
            );
        } else {
            surface.draw_text(
                copy.text(
                    "Select a message to view details",
                    "选择消息查看详情",
                    "選取訊息查看詳細內容",
                ),
                dx,
                dy,
                dw,
                s(26.0),
                font_body,
                theme.muted,
                DT_LEFT | DT_VCENTER | DT_SINGLELINE,
            );
        }
    }

    // Bottom local retention footer.
    let footer_text = if data.has_unpersisted {
        copy.text(
            "Some messages are temporary. Retry storage to save them.",
            "部分消息尚未保存，请重试存储。",
            "部分訊息尚未儲存，請重試儲存。",
        )
    } else {
        copy.text(
            "Saved locally · history is not automatically deleted",
            "保存在本机 · 历史消息不自动删除",
            "儲存在本機 · 歷史訊息不自動刪除",
        )
    };
    surface.draw_text(
        footer_text,
        pad,
        h - footer_h - s(4.0),
        w - pad * 2,
        footer_h,
        font_small,
        theme.muted,
        DT_LEFT | DT_VCENTER | DT_SINGLELINE,
    );

    // SAFETY: Deleting temporary GDI fonts created above.
    unsafe { DeleteObject(font_brand) };
    // SAFETY: Deleting temporary GDI fonts created above.
    unsafe { DeleteObject(font_heading) };
    // SAFETY: Deleting temporary GDI fonts created above.
    unsafe { DeleteObject(font_title) };
    // SAFETY: Deleting temporary GDI fonts created above.
    unsafe { DeleteObject(font_btn) };
    // SAFETY: Deleting temporary GDI fonts created above.
    unsafe { DeleteObject(font_row_bold) };
    // SAFETY: Deleting temporary GDI fonts created above.
    unsafe { DeleteObject(font_row_reg) };
    // SAFETY: Deleting temporary GDI fonts created above.
    unsafe { DeleteObject(font_body) };
    // SAFETY: Deleting temporary GDI fonts created above.
    unsafe { DeleteObject(font_sub) };
    // SAFETY: Deleting temporary GDI fonts created above.
    unsafe { DeleteObject(font_small) };

    layout
}

unsafe extern "system" fn messages_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    // SAFETY: Reading `GWLP_USERDATA` stored by `MessageCenterWindow::new`.
    let ptr = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) } as *mut MessagesWindowState;
    if ptr.is_null() {
        // SAFETY: Forwarding messages prior to state attachment.
        return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
    }
    // SAFETY: `ptr` remains valid while `MessageCenterWindow` is alive on the UI thread.
    let state = unsafe { &mut *ptr };

    match msg {
        WM_ERASEBKGND => 1,
        WM_PAINT => {
            // SAFETY: `PAINTSTRUCT` is a plain POD struct valid when zeroed.
            let mut ps: PAINTSTRUCT = unsafe { zeroed() };
            // SAFETY: Beginning paint on our owned window.
            let hdc = unsafe { BeginPaint(hwnd, &raw mut ps) };
            let mut rc = RECT {
                left: 0,
                top: 0,
                right: 0,
                bottom: 0,
            };
            // SAFETY: Querying client dimensions of our owned window.
            let _ = unsafe { GetClientRect(hwnd, &raw mut rc) };
            let w = (rc.right - rc.left).max(1);
            let h = (rc.bottom - rc.top).max(1);
            let scale = dpi_scale_for_window(hwnd);
            if let Some(mut surface) = LayeredSurface::new(w, h) {
                let layout = paint_messages_surface(
                    &mut surface,
                    &state.data,
                    state.list_scroll_px,
                    state.showing_detail_compact,
                    state.hovered,
                    state.pressed,
                    scale,
                );
                state.list_scroll_px = state.list_scroll_px.clamp(0, layout.list_max_scroll);
                state.layout = layout;
                surface.blit_to_hdc(hdc, 0, 0);
            }
            // SAFETY: Ending paint on our owned window.
            unsafe { EndPaint(hwnd, &raw const ps) };
            0
        }
        WM_SIZE => {
            // SAFETY: Invalidating window after resize.
            unsafe { InvalidateRect(hwnd, null(), 0) };
            0
        }
        WM_SETCURSOR => {
            if state.hovered != MsgHitTarget::None {
                // SAFETY: Loading standard hand cursor for interactive controls.
                let hand = unsafe { LoadCursorW(null_mut(), IDC_HAND) };
                // SAFETY: Applying hand cursor.
                unsafe { SetCursor(hand) };
                return 1;
            }
            // SAFETY: Default cursor handling for non-interactive areas.
            unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
        }
        WM_MOUSEMOVE => {
            if !state.tracking_leave {
                let mut tme = TRACKMOUSEEVENT {
                    cbSize: u32::try_from(size_of::<TRACKMOUSEEVENT>()).unwrap_or(0),
                    dwFlags: TME_LEAVE,
                    hwndTrack: hwnd,
                    dwHoverTime: 0,
                };
                // SAFETY: Registering mouse-leave tracking on our owned window.
                let _ = unsafe { TrackMouseEvent(&raw mut tme) };
                state.tracking_leave = true;
            }
            let x = i32::from((lparam & 0xFFFF) as i16);
            let y = i32::from(((lparam >> 16) & 0xFFFF) as i16);
            let next_hover = state.layout.hit_test(x, y);
            if next_hover != state.hovered {
                state.hovered = next_hover;
                // SAFETY: Repainting hover state change.
                unsafe { InvalidateRect(hwnd, null(), 0) };
            }
            0
        }
        WM_MOUSELEAVE => {
            state.tracking_leave = false;
            state.hovered = MsgHitTarget::None;
            state.pressed = MsgHitTarget::None;
            // SAFETY: Repainting after pointer leaves window.
            unsafe { InvalidateRect(hwnd, null(), 0) };
            0
        }
        WM_LBUTTONDOWN => {
            let x = i32::from((lparam & 0xFFFF) as i16);
            let y = i32::from(((lparam >> 16) & 0xFFFF) as i16);
            state.pressed = state.layout.hit_test(x, y);
            if state.pressed != MsgHitTarget::None {
                // SAFETY: Repainting pressed button state.
                unsafe { InvalidateRect(hwnd, null(), 0) };
            }
            0
        }
        WM_LBUTTONUP => {
            let x = i32::from((lparam & 0xFFFF) as i16);
            let y = i32::from(((lparam >> 16) & 0xFFFF) as i16);
            let target = state.layout.hit_test(x, y);
            let was_pressed = state.pressed;
            state.pressed = MsgHitTarget::None;
            if target == was_pressed {
                match target {
                    MsgHitTarget::AllRead => {
                        let _ = state.tx.send(AppCommand::MarkAllMessagesRead);
                    }
                    MsgHitTarget::ClearRead => {
                        let _ = state.tx.send(AppCommand::ClearReadMessages);
                    }
                    MsgHitTarget::Retry => {
                        let _ = state.tx.send(AppCommand::RetryMessageStorage);
                    }
                    MsgHitTarget::Back => {
                        state.showing_detail_compact = false;
                    }
                    MsgHitTarget::OpenLatest => {
                        if let Some(rec) = state
                            .data
                            .selected_index
                            .and_then(|i| state.data.records.get(i))
                        {
                            let _ = state
                                .tx
                                .send(AppCommand::OpenMessageLatest(rec.key.clone()));
                        }
                    }
                    MsgHitTarget::MarkRead => {
                        if let Some(rec) = state
                            .data
                            .selected_index
                            .and_then(|i| state.data.records.get(i))
                        {
                            let _ = state.tx.send(AppCommand::MarkMessageRead(rec.key.clone()));
                        }
                    }
                    MsgHitTarget::Delete => {
                        if let Some(rec) = state
                            .data
                            .selected_index
                            .and_then(|i| state.data.records.get(i))
                        {
                            let _ = state.tx.send(AppCommand::DeleteMessage(rec.key.clone()));
                        }
                    }
                    MsgHitTarget::Row(idx) => {
                        state.data.selected_index = Some(idx);
                        state.showing_detail_compact = true;
                        if let Some(rec) = state.data.records.get(idx) {
                            let _ = state.tx.send(AppCommand::MarkMessageRead(rec.key.clone()));
                        }
                    }
                    MsgHitTarget::None => {}
                }
            }
            // SAFETY: Repainting after button/card activation.
            unsafe { InvalidateRect(hwnd, null(), 0) };
            0
        }
        WM_MOUSEWHEEL => {
            let delta = i32::from(((wparam >> 16) & 0xFFFF) as i16);
            let step = (54.0 * dpi_scale_for_window(hwnd)).round() as i32;
            let next = if delta > 0 {
                state.list_scroll_px.saturating_sub(step)
            } else {
                state.list_scroll_px.saturating_add(step)
            }
            .clamp(0, state.layout.list_max_scroll);
            if next != state.list_scroll_px {
                state.list_scroll_px = next;
                // SAFETY: Repainting scrolled message list.
                unsafe { InvalidateRect(hwnd, null(), 0) };
            }
            0
        }
        WM_KEYDOWN => {
            let vk = u16::try_from(wparam).unwrap_or(0);
            if !state.data.records.is_empty() {
                if vk == VK_UP {
                    let next = state.data.selected_index.unwrap_or(0).saturating_sub(1);
                    state.data.selected_index = Some(next);
                    if let Some(rec) = state.data.records.get(next) {
                        let _ = state.tx.send(AppCommand::MarkMessageRead(rec.key.clone()));
                    }
                    // SAFETY: Repainting selection change.
                    unsafe { InvalidateRect(hwnd, null(), 0) };
                    return 0;
                } else if vk == VK_DOWN {
                    let cur = state.data.selected_index.unwrap_or(0);
                    let next = (cur + 1).min(state.data.records.len() - 1);
                    state.data.selected_index = Some(next);
                    if let Some(rec) = state.data.records.get(next) {
                        let _ = state.tx.send(AppCommand::MarkMessageRead(rec.key.clone()));
                    }
                    // SAFETY: Repainting selection change.
                    unsafe { InvalidateRect(hwnd, null(), 0) };
                    return 0;
                } else if vk == VK_RETURN
                    && let Some(idx) = state.data.selected_index
                    && let Some(rec) = state.data.records.get(idx)
                {
                    state.showing_detail_compact = true;
                    let _ = state.tx.send(AppCommand::MarkMessageRead(rec.key.clone()));
                    // SAFETY: Repainting selection activation.
                    unsafe { InvalidateRect(hwnd, null(), 0) };
                    return 0;
                }
            }
            // SAFETY: Default keyboard handling.
            unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
        }
        WM_CLOSE => {
            // SAFETY: Hiding Message Center window instead of destroying on close button.
            unsafe { ShowWindow(hwnd, SW_HIDE) };
            0
        }
        _ => {
            // SAFETY: Default window procedure for unhandled messages.
            unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
        }
    }
}

const _: u32 = DT_CALCRECT;
